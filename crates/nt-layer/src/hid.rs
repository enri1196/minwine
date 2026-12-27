//! HID collections (M11, D940-D943): the host's hidraw devices as Windows'
//! HID top-level collections, which `hid.dll` and `setupapi.dll` reach as
//! files named by `GUID_DEVINTERFACE_HID` interface paths.
//!
//! - Every hidraw device the user can open is listed (the user's call,
//!   2026-12-16, D940); one collection per top-level collection of its
//!   report descriptor (`hid-descriptor`).
//! - Documented (Learn, `hidclass.h`, `hidsdi.h`): the `IOCTL_HID_*` codes,
//!   `HID_COLLECTION_INFORMATION`, one report per `ReadFile` with the report
//!   ID first (0 for a collection without IDs), a buffer of at least
//!   `InputReportByteLength`/`OutputReportByteLength`, the input buffer
//!   range 2 to 512 (default 32), and the keyboard and mouse collections the
//!   system opens for itself.
//! - Inferred (published device listings, hidclass behaviour as tools
//!   report it, ReactOS read for behaviour only): the interface path and
//!   instance id forms, the hardware ids, the statuses of a short buffer
//!   (`STATUS_INVALID_BUFFER_SIZE`), of a report ID the collection lacks
//!   (`STATUS_INVALID_PARAMETER`), of a code it does not serve
//!   (`STATUS_INVALID_DEVICE_REQUEST`), a read padded to
//!   `InputReportByteLength`, and the serial string of a Bluetooth device
//!   (its address, without separators). D942 lists them.
//! - XInput twins (the user's call, 2026-12-16, D943): a pad leaves XInput
//!   while the process holds its collection open with read access
//!   ([`Twins`]).
//!
//! The scripted device ([`Scripted`], D944) replaces the host's devices for
//! tests; its file ([`ScriptFile`]) may change while they run (D1359).

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use hid_descriptor as hd;
use nt_abi::{NtReply, NtRequest, Output};
use nt_types::NtStatus;
use nt_types::file::access as acc;
use nt_types::hid::{self as types, ioctl, record};

use crate::files::{Prepared, ReadResult};
use crate::handles::{FileObject, Object};
use crate::{CallCtx, NtLayer, pending};

/// The host variable naming a scripted device's file (D944).
pub const SCRIPT_VAR: &str = "MINWINE_TEST_HID";

/// The most an IOCTL's output may be (minwine's bound; a report is at most
/// a few KiB).
pub const MAX_TRANSFER: u32 = 64 << 10;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

// ------------------------------------------------------------ devices

/// What identifies a device's HID function to the XInput twin rule (D943):
/// its sysfs directory, else its vendor, product and serial.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TwinKey {
    pub sysfs: Option<String>,
    pub vendor: u16,
    pub product: u16,
    pub serial: Option<String>,
}

/// A serial compared without case and separators.
fn plain_serial(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

impl TwinKey {
    /// How well `self` (a pad) and `dev` (a device) match: 2 by sysfs
    /// directory, 1 by vendor, product and serial, 0 by vendor and product
    /// alone (which counts only when unique); `None` when they differ.
    fn level(&self, dev: &TwinKey) -> Option<u8> {
        if let (Some(a), Some(b)) = (&self.sysfs, &dev.sysfs) {
            return (a == b).then_some(2);
        }
        if self.vendor != dev.vendor || self.product != dev.product {
            return None;
        }
        match (&self.serial, &dev.serial) {
            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => (plain_serial(a) == plain_serial(b)).then_some(1),
            _ => Some(0),
        }
    }
}

/// One host HID device (one hidraw node).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// The backend's name for it (a device node, a script's device number).
    pub node: String,
    /// Linux's `BUS_*` (3 USB, 5 Bluetooth).
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    /// A USB device's interface number, when it is not 0 (`MI_xx`).
    pub interface: Option<u8>,
    pub manufacturer: Option<String>,
    pub product_string: Option<String>,
    pub serial: Option<String>,
    pub descriptor: Vec<u8>,
    /// What the instance id is hashed from (`HID_PHYS` and `HID_UNIQ`):
    /// stable across runs, never shown.
    pub stable: String,
    pub twin: TwinKey,
}

/// A device's reports besides the input reports its file reads.
pub trait Port: Send + Sync + std::fmt::Debug {
    /// An output report, its ID first.
    fn write(&self, file: &File, report: &[u8]) -> io::Result<usize>;
    /// Get (`get`) or set a feature report, its ID in `buf[0]`.
    fn feature(&self, file: &File, get: bool, buf: &mut [u8]) -> io::Result<usize>;
    /// Get an input report (`get`) or set an output report on the control
    /// channel.
    fn report(&self, file: &File, get: bool, buf: &mut [u8]) -> io::Result<usize>;
    /// String descriptor `index`, if the device gives it.
    fn indexed_string(&self, _index: u32) -> Option<String> {
        None
    }
    /// Is the device gone, though its file still reads as waiting? (A
    /// hidraw node reports its removal itself.)
    fn gone(&self) -> bool {
        false
    }
}

/// Where the devices come from: the host's hidraw nodes, a script, or a
/// test's fake.
pub trait Backend: Send + Sync + std::fmt::Debug {
    fn devices(&self) -> Vec<Device>;
    /// Open `d` for the access asked; the file reads its input reports (one
    /// per read, nonblocking, the ID first for a device with IDs).
    fn open(&self, d: &Device, read: bool, write: bool) -> io::Result<(File, Box<dyn Port>)>;
}

/// The host's hidraw devices ([`sys::hidraw`]).
#[derive(Debug, Default)]
pub struct HostBackend;

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

fn host_device(i: sys::hidraw::DeviceInfo) -> Device {
    // `usb-0000:00:14.0-2/input3`: interface 3.
    let interface = (i.bus == 3)
        .then(|| i.phys.rsplit_once("/input").and_then(|(_, n)| n.parse::<u8>().ok()))
        .flatten()
        .filter(|&n| n != 0);
    let serial = non_empty(i.usb_serial).or_else(|| non_empty(Some(plain_serial(&i.uniq))));
    Device {
        node: i.dev.to_string_lossy().into_owned(),
        bus: i.bus,
        vendor: i.vendor,
        product: i.product,
        version: i.version,
        interface,
        manufacturer: non_empty(i.usb_manufacturer),
        product_string: non_empty(i.usb_product).or_else(|| non_empty(Some(i.name))),
        serial: serial.clone(),
        descriptor: i.descriptor,
        stable: format!("{}|{}", i.phys, i.uniq),
        twin: TwinKey {
            sysfs: Some(i.sysfs.to_string_lossy().into_owned()),
            vendor: i.vendor,
            product: i.product,
            serial,
        },
    }
}

impl Backend for HostBackend {
    fn devices(&self) -> Vec<Device> {
        sys::hidraw::enumerate().into_iter().map(host_device).collect()
    }

    fn open(&self, d: &Device, read: bool, write: bool) -> io::Result<(File, Box<dyn Port>)> {
        let f = sys::hidraw::open(std::path::Path::new(&d.node), read, write)?;
        Ok((f, Box::new(HostPort)))
    }
}

#[derive(Debug)]
struct HostPort;

impl Port for HostPort {
    fn write(&self, file: &File, report: &[u8]) -> io::Result<usize> {
        (&*file).write(report)
    }

    fn feature(&self, file: &File, get: bool, buf: &mut [u8]) -> io::Result<usize> {
        if get { sys::hidraw::get_feature(&file, buf) } else { sys::hidraw::set_feature(&file, buf) }
    }

    fn report(&self, file: &File, get: bool, buf: &mut [u8]) -> io::Result<usize> {
        if get { sys::hidraw::get_input(&file, buf) } else { sys::hidraw::set_output(&file, buf) }
    }
}

// ------------------------------------------------------------ the script

/// A scripted device (D944): `MINWINE_TEST_HID` names a file of these
/// lines, which replace the host's devices.
///
/// ```text
/// device                 # starts a device
/// bus 3                  # 3 USB, 5 Bluetooth
/// vendor 054c            # hexadecimal, as are product and version
/// product 0ce6
/// version 0100
/// interface 3            # a USB interface number (MI_03)
/// manufacturer <text>
/// product-string <text>
/// serial <text>
/// phys <text>            # what the instance id is hashed from
/// descriptor <hex bytes> # may repeat; appended
/// feature <hex bytes>    # a feature report, its ID first; SET replaces it
/// input <hex bytes>      # queued at each open, as hidraw reads them
/// string <index> <text>  # an indexed string
/// unplug                 # gone: queued input reads, then not connected
/// ```
#[derive(Clone, Debug, Default)]
pub struct Scripted {
    devices: Vec<ScriptDevice>,
}

#[derive(Clone, Debug, Default)]
struct ScriptDevice {
    device: Option<Device>,
    features: Vec<Vec<u8>>,
    inputs: Vec<Vec<u8>>,
    strings: Vec<(u32, String)>,
    unplug: bool,
}

fn hex_bytes(s: &str) -> Result<Vec<u8>, String> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).map_err(|_| format!("bad byte {b:?}"))).collect()
}

impl Scripted {
    /// Parse a script; an error names its line.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Scripted::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let (key, rest) = line.split_once(' ').map_or((line, ""), |(k, r)| (k, r.trim()));
            let err = |e: String| format!("line {}: {e}", n + 1);
            if key == "device" {
                let i = out.devices.len();
                out.devices.push(ScriptDevice {
                    device: Some(Device {
                        node: format!("script{i}"),
                        bus: 3,
                        vendor: 0,
                        product: 0,
                        version: 0,
                        interface: None,
                        manufacturer: None,
                        product_string: None,
                        serial: None,
                        descriptor: Vec::new(),
                        stable: format!("scripted{i}"),
                        twin: TwinKey::default(),
                    }),
                    ..ScriptDevice::default()
                });
                continue;
            }
            let Some(s) = out.devices.last_mut() else { return Err(err("no device line yet".into())) };
            let d = s.device.as_mut().expect("made by its device line");
            let hex16 = |v: &str| u16::from_str_radix(v, 16).map_err(|_| err(format!("bad number {v:?}")));
            match key {
                "bus" => d.bus = rest.parse().map_err(|_| err(format!("bad bus {rest:?}")))?,
                "vendor" => d.vendor = hex16(rest)?,
                "product" => d.product = hex16(rest)?,
                "version" => d.version = hex16(rest)?,
                "interface" => d.interface = Some(rest.parse().map_err(|_| err(format!("bad interface {rest:?}")))?),
                "manufacturer" => d.manufacturer = Some(rest.to_string()),
                "product-string" => d.product_string = Some(rest.to_string()),
                "serial" => d.serial = Some(rest.to_string()),
                "phys" => d.stable = rest.to_string(),
                "descriptor" => d.descriptor.extend(hex_bytes(rest).map_err(err)?),
                "feature" => s.features.push(hex_bytes(rest).map_err(err)?),
                "input" => s.inputs.push(hex_bytes(rest).map_err(err)?),
                "string" => {
                    let (i, t) = rest.split_once(' ').unwrap_or((rest, ""));
                    s.strings.push((i.parse().map_err(|_| err(format!("bad index {i:?}")))?, t.to_string()));
                }
                "unplug" => s.unplug = true,
                _ => return Err(err(format!("unknown key {key:?}"))),
            }
            d.twin = TwinKey { sysfs: None, vendor: d.vendor, product: d.product, serial: d.serial.clone() };
        }
        Ok(out)
    }
}

impl Backend for Scripted {
    fn devices(&self) -> Vec<Device> {
        self.devices.iter().filter_map(|s| s.device.clone()).collect()
    }

    fn open(&self, d: &Device, _read: bool, _write: bool) -> io::Result<(File, Box<dyn Port>)> {
        let s = self
            .devices
            .iter()
            .find(|s| s.device.as_ref().is_some_and(|x| x.node == d.node))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        let (ours, peer) = UnixDatagram::pair()?;
        for r in &s.inputs {
            peer.send(r)?;
        }
        ours.set_nonblocking(true)?;
        let port = ScriptPort {
            peer: Mutex::new((!s.unplug).then_some(peer)),
            features: Mutex::new(s.features.clone()),
            inputs: s.inputs.clone(),
            strings: s.strings.clone(),
            gone: AtomicBool::new(s.unplug),
        };
        Ok((File::from(std::os::fd::OwnedFd::from(ours)), Box::new(port)))
    }
}

/// The file of a script, read again whenever the devices are listed, so that a
/// test plugs and unplugs by changing it (D1359). One that cannot be read or
/// parsed then changes nothing.
#[derive(Debug)]
pub struct ScriptFile {
    path: PathBuf,
    last: Mutex<Scripted>,
}

impl ScriptFile {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let first = Self::read(&path)?;
        Ok(ScriptFile { path, last: Mutex::new(first) })
    }

    fn read(path: &std::path::Path) -> Result<Scripted, String> {
        Scripted::parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
    }
}

impl Backend for ScriptFile {
    fn devices(&self) -> Vec<Device> {
        let mut last = lock(&self.last);
        if let Ok(now) = Self::read(&self.path) {
            *last = now;
        }
        last.devices()
    }

    fn open(&self, d: &Device, read: bool, write: bool) -> io::Result<(File, Box<dyn Port>)> {
        lock(&self.last).open(d, read, write)
    }
}

#[derive(Debug)]
struct ScriptPort {
    /// Kept so that reads wait rather than end; dropped when unplugged.
    peer: Mutex<Option<UnixDatagram>>,
    features: Mutex<Vec<Vec<u8>>>,
    inputs: Vec<Vec<u8>>,
    strings: Vec<(u32, String)>,
    gone: AtomicBool,
}

impl ScriptPort {
    fn check(&self) -> io::Result<()> {
        if self.gone.load(Ordering::Relaxed) { Err(io::Error::from_raw_os_error(19)) } else { Ok(()) }
    }
}

/// A device that refuses a report (USB's stall).
fn stall() -> io::Error {
    io::Error::from_raw_os_error(32)
}

impl Port for ScriptPort {
    fn write(&self, _: &File, report: &[u8]) -> io::Result<usize> {
        self.check()?;
        Ok(report.len())
    }

    fn feature(&self, _: &File, get: bool, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        let mut features = lock(&self.features);
        let f = features.iter_mut().find(|f| f.first() == buf.first()).ok_or_else(stall)?;
        if get {
            let n = f.len().min(buf.len());
            buf[..n].copy_from_slice(&f[..n]);
            Ok(n)
        } else {
            *f = buf.to_vec();
            Ok(buf.len())
        }
    }

    fn report(&self, _: &File, get: bool, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        if !get {
            return Ok(buf.len());
        }
        let r = self.inputs.iter().find(|r| r.first() == buf.first()).ok_or_else(stall)?;
        let n = r.len().min(buf.len());
        buf[..n].copy_from_slice(&r[..n]);
        Ok(n)
    }

    fn indexed_string(&self, index: u32) -> Option<String> {
        self.strings.iter().find(|(i, _)| *i == index).map(|(_, s)| s.clone())
    }

    fn gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

impl Drop for ScriptPort {
    fn drop(&mut self) {
        lock(&self.peer).take();
    }
}

// ------------------------------------------------------------ collections

/// One top-level collection of a device: what Windows lists and opens.
#[derive(Debug)]
pub struct Collection {
    pub device: Device,
    /// Its number on the device, from 0, and how many the device has.
    pub index: u16,
    pub count: u16,
    pub parsed: hd::Collection,
    /// `IOCTL_HID_GET_COLLECTION_DESCRIPTOR`'s blob.
    pub preparsed: Vec<u8>,
    /// The interface name, lower case, without `\\?\`:
    /// `hid#vid_054c&pid_0ce6&mi_03#7&1a2b3c4d&0&0000#{4d1e55b2-...}`.
    pub path: String,
    /// `HID\VID_054C&PID_0CE6&MI_03\7&1A2B3C4D&0&0000`.
    pub instance: String,
    pub hardware_ids: Vec<String>,
    pub compatible_ids: Vec<String>,
}

/// FNV-1a: the instance id's hash of a device's stable identity (inferred
/// form, D942; Windows' own value is the PnP manager's).
fn stable_hash(s: &str) -> u32 {
    s.bytes().fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// `HID_DEVICE_SYSTEM_*` of a top-level collection's usage (inferred).
fn system_tag(page: u16, usage: u16) -> Option<&'static str> {
    match (page, usage) {
        (1, 4 | 5) => Some("GAME"),
        (1, 6 | 7) => Some("KEYBOARD"),
        (1, 2) => Some("MOUSE"),
        (1, 0x80) => Some("CONTROL"),
        (0x0C, 1) => Some("CONSUMER"),
        _ => None,
    }
}

/// The collections of `d`; none when its descriptor does not parse.
pub fn collections(d: &Device) -> Vec<Collection> {
    let Ok(tlcs) = hd::parse(&d.descriptor) else { return Vec::new() };
    let count = tlcs.len() as u16;
    let bt = d.bus == 5;
    let hash = stable_hash(&d.stable);
    tlcs.into_iter()
        .enumerate()
        .map(|(i, parsed)| {
            let index = i as u16;
            let mut base = if bt {
                format!("{{00001124-0000-1000-8000-00805F9B34FB}}_VID&0002{:04X}_PID&{:04X}", d.vendor, d.product)
            } else {
                format!("VID_{:04X}&PID_{:04X}", d.vendor, d.product)
            };
            if let Some(mi) = d.interface {
                base += &format!("&MI_{mi:02X}");
            }
            let col = if count > 1 { format!("&COL{:02X}", index + 1) } else { String::new() };
            let tail = format!("{}&{hash:08X}&0&{index:04X}", if bt { 9 } else { 7 });
            let path = format!("hid#{}{}#{}#{}", base, col, tail, types::INTERFACE_GUID).to_ascii_lowercase();
            let instance = format!("HID\\{base}{col}\\{tail}");
            let (page, usage) = (parsed.usage_page, parsed.usage);
            let rev = if bt {
                format!("HID\\{{00001124-0000-1000-8000-00805F9B34FB}}_VID&0002{:04X}_PID&{:04X}", d.vendor, d.product)
            } else {
                format!("HID\\VID_{:04X}&PID_{:04X}", d.vendor, d.product)
            };
            let mi = d.interface.map(|m| format!("&MI_{m:02X}")).unwrap_or_default();
            let col_id = if count > 1 { format!("&Col{:02X}", index + 1) } else { String::new() };
            let up = format!("UP:{page:04X}_U:{usage:04X}");
            let mut hardware_ids = vec![
                format!("{rev}&REV_{:04X}{mi}{col_id}", d.version),
                format!("{rev}{mi}{col_id}"),
                format!("HID\\VID_{:04X}&{up}", d.vendor),
            ];
            if let Some(t) = system_tag(page, usage) {
                hardware_ids.push(format!("HID_DEVICE_SYSTEM_{t}"));
            }
            hardware_ids.push(format!("HID_DEVICE_{up}"));
            hardware_ids.push("HID_DEVICE".to_string());
            let preparsed = parsed.preparsed();
            Collection {
                device: d.clone(),
                index,
                count,
                parsed,
                preparsed,
                path,
                instance,
                hardware_ids,
                compatible_ids: Vec::new(),
            }
        })
        .collect()
}

/// The collections the system opens for itself (Learn: "HID Clients
/// Supported in Windows"): keyboards and mice, which an application opens
/// only without read or write access.
fn system_exclusive(c: &hd::Collection) -> bool {
    matches!((c.usage_page, c.usage), (1, 2 | 6 | 7))
}

// ------------------------------------------------------------ twins

type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

/// The XInput twin rule (D943, the user's call of 2026-12-16): a pad
/// leaves XInput (only XInput) while the process holds its HID collection
/// open with read access, and returns when the last such handle closes.
/// Pads match devices by sysfs directory, else vendor, product and serial,
/// else vendor and product when that is unique.
#[derive(Default)]
pub struct Twins {
    state: Mutex<TwinState>,
    log: Mutex<Option<LogSink>>,
}

#[derive(Debug, Default)]
struct TwinState {
    /// Devices with reading handles, and how many.
    open: Vec<(TwinKey, u32)>,
    /// The connected pads: (platform key, identity).
    pads: Vec<(u32, TwinKey)>,
    hidden: Vec<u32>,
}

impl std::fmt::Debug for Twins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Twins").field("state", &*lock(&self.state)).finish()
    }
}

impl TwinState {
    /// The pads hidden now.
    fn compute(&self) -> Vec<u32> {
        let mut out = Vec::new();
        for (dev, _) in &self.open {
            let levels: Vec<(u32, u8)> = self.pads.iter().filter_map(|(k, p)| p.level(dev).map(|l| (*k, l))).collect();
            let Some(best) = levels.iter().map(|x| x.1).max() else { continue };
            let at_best: Vec<u32> = levels.iter().filter(|x| x.1 == best).map(|x| x.0).collect();
            // By vendor and product alone only when one pad and one device
            // of that kind exist.
            if best == 0
                && (at_best.len() != 1
                    || self.open.iter().filter(|(d, _)| d.vendor == dev.vendor && d.product == dev.product).count()
                        != 1)
            {
                continue;
            }
            out.extend(at_best);
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

impl Twins {
    /// Where the hidden/returned lines go (`Runtime::log`).
    pub fn set_log(&self, sink: LogSink) {
        *lock(&self.log) = Some(sink);
    }

    fn update(&self, f: impl FnOnce(&mut TwinState)) {
        let lines = {
            let mut st = lock(&self.state);
            f(&mut st);
            let now = st.compute();
            let pad = |st: &TwinState, k: u32| {
                st.pads.iter().find(|p| p.0 == k).map(|p| format!("{:04x}:{:04x}", p.1.vendor, p.1.product))
            };
            let mut lines = Vec::new();
            for &k in now.iter().filter(|k| !st.hidden.contains(k)) {
                if let Some(p) = pad(&st, k) {
                    lines.push(format!("xinput: pad {p} hidden while its HID collection is open for reading (D943)"));
                }
            }
            for &k in st.hidden.iter().filter(|k| !now.contains(k)) {
                if let Some(p) = pad(&st, k) {
                    lines.push(format!("xinput: pad {p} returned: its HID collection's reading handles closed (D943)"));
                }
            }
            st.hidden = now;
            lines
        };
        let sink = lock(&self.log).clone();
        if let Some(sink) = sink {
            for l in lines {
                sink(&l);
            }
        }
    }

    /// A pad connected.
    pub fn pad_added(&self, key: u32, twin: TwinKey) {
        self.update(|st| {
            st.pads.retain(|p| p.0 != key);
            st.pads.push((key, twin));
        });
    }

    /// A pad went (no line: it is gone from XInput either way).
    pub fn pad_removed(&self, key: u32) {
        let mut st = lock(&self.state);
        st.pads.retain(|p| p.0 != key);
        st.hidden.retain(|&k| k != key);
    }

    /// Is pad `key` out of XInput now?
    pub fn hidden(&self, key: u32) -> bool {
        lock(&self.state).hidden.contains(&key)
    }

    pub(crate) fn opened(&self, dev: &TwinKey) {
        self.update(|st| match st.open.iter_mut().find(|d| d.0 == *dev) {
            Some(d) => d.1 += 1,
            None => st.open.push((dev.clone(), 1)),
        });
    }

    pub(crate) fn closed(&self, dev: &TwinKey) {
        self.update(|st| {
            if let Some(i) = st.open.iter().position(|d| d.0 == *dev) {
                st.open[i].1 -= 1;
                if st.open[i].1 == 0 {
                    st.open.remove(i);
                }
            }
        });
    }
}

/// A reading handle's part in the twin rule: dropped with its file object.
#[derive(Debug)]
struct Reader {
    twins: Arc<Twins>,
    key: TwinKey,
}

impl Reader {
    fn new(twins: Arc<Twins>, key: TwinKey) -> Self {
        twins.opened(&key);
        Reader { twins, key }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.twins.closed(&self.key);
    }
}

// ------------------------------------------------------------ the registry

/// The process's HID state: the backend, the collections last listed, the
/// twin rule.
#[derive(Debug, Default)]
pub struct Hid {
    backend: Mutex<Option<Arc<dyn Backend>>>,
    list: Mutex<Vec<Arc<Collection>>>,
    twins: Arc<Twins>,
}

impl Hid {
    pub fn set_backend(&self, b: Arc<dyn Backend>) {
        *lock(&self.backend) = Some(b);
        lock(&self.list).clear();
    }

    pub fn twins(&self) -> Arc<Twins> {
        self.twins.clone()
    }

    fn backend(&self) -> Option<Arc<dyn Backend>> {
        lock(&self.backend).clone()
    }

    /// List the collections again.
    fn refresh(&self) -> Vec<Arc<Collection>> {
        let list: Vec<Arc<Collection>> = self
            .backend()
            .map(|b| b.devices().iter().flat_map(collections).map(Arc::new).collect())
            .unwrap_or_default();
        *lock(&self.list) = list.clone();
        list
    }

    fn list(&self) -> Vec<Arc<Collection>> {
        let l = lock(&self.list).clone();
        if l.is_empty() { self.refresh() } else { l }
    }

    /// The collection whose interface name is `name` (lower case), listing
    /// again if the last list lacks it.
    fn find(&self, name: &str) -> Option<Arc<Collection>> {
        let hit = |l: &[Arc<Collection>]| l.iter().find(|c| c.path == name).cloned();
        hit(&self.list()).or_else(|| hit(&self.refresh()))
    }
}

/// A HID collection's file object part.
#[derive(Debug)]
pub struct HidEnd {
    pub collection: Arc<Collection>,
    port: Box<dyn Port>,
    /// `IOCTL_HID_{GET,SET}_NUM_DEVICE_INPUT_BUFFERS`' value.
    buffers: AtomicU32,
    _reader: Option<Reader>,
}

/// Is `name` (`\??\` stripped) a HID interface name?
pub fn is_interface_name(name: &str) -> bool {
    name.len() > 4 && name[..4].eq_ignore_ascii_case("hid#")
}

fn host_status(e: &io::Error) -> NtStatus {
    match e.raw_os_error() {
        Some(19 | 6 | 108) => NtStatus::DEVICE_NOT_CONNECTED,
        Some(13 | 1 | 9) => NtStatus::ACCESS_DENIED,
        _ if e.kind() == io::ErrorKind::NotFound => NtStatus::DEVICE_NOT_CONNECTED,
        _ if e.kind() == io::ErrorKind::PermissionDenied => NtStatus::ACCESS_DENIED,
        _ => NtStatus::UNSUCCESSFUL,
    }
}

/// `NtCreateFile`/`NtOpenFile` of collection `name` (lower case): its
/// device's file and the end, for `create_file` to make the file object.
/// Access 0 opens for the information IOCTLs (Learn); a keyboard or mouse
/// collection refuses read and write access (inferred status).
pub(crate) fn open(b: &NtLayer, name: &str, access: u32) -> Result<(File, HidEnd), NtStatus> {
    let c = b.hid.find(name).ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let read = access & acc::FILE_READ_DATA != 0;
    let write = access & (acc::FILE_WRITE_DATA | acc::FILE_APPEND_DATA) != 0;
    if (read || write) && system_exclusive(&c.parsed) {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let backend = b.hid.backend().ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
    let (file, port) = backend.open(&c.device, read, write).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => NtStatus::OBJECT_NAME_NOT_FOUND,
        _ => host_status(&e),
    })?;
    let reader = read.then(|| Reader::new(b.hid.twins(), c.device.twin.clone()));
    let end = HidEnd { collection: c, port, buffers: AtomicU32::new(types::DEFAULT_INPUT_BUFFERS), _reader: reader };
    Ok((file, end))
}

/// The UTF-16 of `s` at `at` in `out`, at most `units - 1` units and a NUL.
fn put_text(out: &mut [u8], at: usize, units: usize, s: &str) {
    for (i, u) in s.encode_utf16().take(units - 1).enumerate() {
        out[at + 2 * i..at + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
    }
}

/// A `MULTI_SZ` of `list` at `at`: whole strings that fit, two NULs after.
fn put_multi(out: &mut [u8], at: usize, units: usize, list: &[String]) {
    let mut n = 0;
    for s in list {
        let len = s.encode_utf16().count();
        if n + len + 2 > units {
            break;
        }
        put_text(out, at + 2 * n, len + 1, s);
        n += len + 1;
    }
}

fn record_of(c: &Collection) -> Vec<u8> {
    let mut out = vec![0u8; record::SIZE];
    let d = &c.device;
    let put16 = |out: &mut Vec<u8>, at: usize, v: u16| out[at..at + 2].copy_from_slice(&v.to_le_bytes());
    put16(&mut out, record::VENDOR, d.vendor);
    put16(&mut out, record::PRODUCT, d.product);
    put16(&mut out, record::VERSION, d.version);
    put16(&mut out, record::USAGE_PAGE, c.parsed.usage_page);
    put16(&mut out, record::USAGE, c.parsed.usage);
    put16(&mut out, record::BUS, d.bus);
    put16(&mut out, record::COLLECTION, if c.count > 1 { c.index + 1 } else { 0 });
    put_text(&mut out, record::PATH, record::PATH_UNITS, &format!("\\\\?\\{}", c.path));
    put_text(&mut out, record::INSTANCE, record::INSTANCE_UNITS, &c.instance);
    put_multi(&mut out, record::HARDWARE_IDS, record::HARDWARE_IDS_UNITS, &c.hardware_ids);
    put_multi(&mut out, record::COMPATIBLE_IDS, record::COMPATIBLE_IDS_UNITS, &c.compatible_ids);
    out
}

/// `MinwineHidDevice(Index, Record, Length)` (D942): index 0 lists again.
pub(crate) fn device_record(b: &NtLayer, index: u32, at: u64, length: u32) -> Result<NtReply, NtStatus> {
    if (length as usize) < record::SIZE {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let list = if index == 0 { b.hid.refresh() } else { b.hid.list() };
    let c = list.get(index as usize).ok_or(NtStatus::NO_MORE_ENTRIES)?;
    if at == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok(NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::new(at, record_of(c))] })
}

// ------------------------------------------------------------ reads and writes

/// Is `object` a HID collection's file?
pub(crate) fn end_of(object: &Object) -> Option<&Arc<FileObject>> {
    match object {
        Object::File(f) if f.hid.is_some() => Some(f),
        _ => None,
    }
}

/// What fails before a read or write begins: a collection without such
/// reports, a read buffer shorter than `InputReportByteLength` (Learn; the
/// status inferred). A write is checked against the report it names, in
/// [`write`] (D946).
pub(crate) fn fails_at_once(f: &FileObject, is_write: bool, length: usize) -> Option<NtStatus> {
    let h = f.hid.as_ref()?;
    let kind = if is_write { hd::OUTPUT } else { hd::INPUT };
    let want = h.collection.parsed.lengths[kind as usize] as usize;
    if want == 0 {
        return Some(NtStatus::INVALID_DEVICE_REQUEST);
    }
    (!is_write && length < want).then_some(NtStatus::INVALID_BUFFER_SIZE)
}

/// Would a read find a report now? Consumes nothing.
pub(crate) fn ready(f: &FileObject) -> bool {
    sys::socket::readable(&f.file, Some(0)).unwrap_or(false)
}

/// A read that never blocks: one of this collection's input reports, the
/// report ID first (0 added for a collection without IDs), padded to
/// `InputReportByteLength`; `None` when it has to wait. Reports of the
/// device's other collections are skipped.
pub(crate) fn read_now(f: &FileObject, length: usize) -> Option<Result<(NtStatus, Vec<u8>), NtStatus>> {
    let h = f.hid.as_ref()?;
    let p = &h.collection.parsed;
    let want = p.lengths[hd::INPUT as usize] as usize;
    let at = usize::from(!p.numbered);
    loop {
        let mut buf = vec![0u8; want + 64];
        match (&f.file).read(&mut buf[at..]) {
            Ok(0) => return Some(Err(NtStatus::DEVICE_NOT_CONNECTED)),
            Ok(n) => {
                if p.numbered && !p.has_report(hd::INPUT, buf[0]) {
                    continue;
                }
                buf.truncate((at + n).max(want).min(length));
                return Some(Ok((NtStatus::SUCCESS, buf)));
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock) => {
                return if h.port.gone() { Some(Err(NtStatus::DEVICE_NOT_CONNECTED)) } else { None };
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted) => continue,
            Err(e) => return Some(Err(host_status(&e))),
        }
    }
}

/// A read on the blocking executor: it waits for a report.
pub(crate) fn read(f: &FileObject, length: usize) -> Result<ReadResult, NtStatus> {
    loop {
        match read_now(f, length) {
            Some(Ok((_, data))) => return Ok(ReadResult::Data(data)),
            Some(Err(e)) => return Err(e),
            None => {
                let _ = sys::socket::readable(&f.file, None);
            }
        }
    }
}

/// A write: the output report its first byte names, cut to that report's
/// length. A buffer may be as long as `OutputReportByteLength` (the
/// longest report) or only as long as the report it names; shorter than
/// that report is `STATUS_INVALID_BUFFER_SIZE` (D946).
pub(crate) fn write(f: &FileObject, data: &[u8]) -> Result<usize, NtStatus> {
    let h = f.hid.as_ref().expect("a HID end");
    let id = *data.first().ok_or(NtStatus::INVALID_BUFFER_SIZE)?;
    let n = h.collection.parsed.report_length(hd::OUTPUT, id).ok_or(NtStatus::INVALID_PARAMETER)? as usize;
    if data.len() < n {
        return Err(NtStatus::INVALID_BUFFER_SIZE);
    }
    let report = &data[..n];
    for _ in 0..1000 {
        match h.port.write(&f.file, report) {
            Ok(_) => return Ok(data.len()),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(e) => return Err(host_status(&e)),
        }
    }
    Err(NtStatus::IO_TIMEOUT)
}

// ------------------------------------------------------------ IOCTLs

/// The codes a collection serves.
fn served(code: u32) -> bool {
    matches!(
        code,
        ioctl::GET_COLLECTION_INFORMATION
            | ioctl::GET_COLLECTION_DESCRIPTOR
            | ioctl::GET_FEATURE
            | ioctl::SET_FEATURE
            | ioctl::GET_INPUT_REPORT
            | ioctl::SET_OUTPUT_REPORT
            | ioctl::GET_MANUFACTURER_STRING
            | ioctl::GET_PRODUCT_STRING
            | ioctl::GET_SERIALNUMBER_STRING
            | ioctl::GET_INDEXED_STRING
            | ioctl::GET_NUM_DEVICE_INPUT_BUFFERS
            | ioctl::SET_NUM_DEVICE_INPUT_BUFFERS
            | ioctl::FLUSH_QUEUE
    )
}

/// Is `req` an `NtDeviceIoControlFile` of a HID collection's handle?
pub(crate) fn serves(b: &NtLayer, req: &NtRequest) -> bool {
    let NtRequest::DeviceIoControlFile { file, .. } = req else { return false };
    !file.is_pseudo() && b.handles.get(*file).is_ok_and(|e| end_of(&e.object).is_some())
}

/// `NtDeviceIoControlFile` of a collection (D942): checked under the lock,
/// then run on the blocking executor (a device may take a while to answer
/// a report request) and published as a read's data.
pub(crate) fn prepare(b: &mut NtLayer, ctx: &CallCtx, req: NtRequest) -> Result<Prepared, NtStatus> {
    let NtRequest::DeviceIoControlFile {
        file, notify, io_status, code, input, output, output_length, output_data, ..
    } = req
    else {
        unreachable!("only NtDeviceIoControlFile")
    };
    let e = b.handles.get(file)?;
    let (object, access) = (e.object.clone(), e.access);
    if !served(code) {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    if output.addr() == 0 && output_length != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if output_length > MAX_TRANSFER {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let (data, length) = match code {
        ioctl::GET_FEATURE | ioctl::GET_INPUT_REPORT => (output_data, output_length as usize),
        // METHOD_IN_DIRECT: the report is the output buffer's (hidsdi), or
        // the input's when a caller passes it there.
        ioctl::SET_FEATURE | ioctl::SET_OUTPUT_REPORT => (if output_data.is_empty() { input } else { output_data }, 0),
        _ => (input, output_length as usize),
    };
    let event = crate::files::event_of(b, notify)?;
    let mode = crate::files::mode_of(&object);
    let (apc, port) = crate::files::apc_and_port(&object, notify, mode)?;
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode,
        operation: pending::Operation::Control { code, input: data, length, source: None },
        io_status: io_status.addr(),
        buffer: output.addr(),
        event,
        apc,
        port,
        cancellable: false,
    })?;
    let job = b.submit_request(id);
    Ok(Prepared::Block(crate::files::job_op(b, object, access, job)))
}

/// A string IOCTL's answer: UTF-16 with its NUL, cut to the output.
fn string_answer(s: Option<String>, length: usize) -> Result<(NtStatus, u64, Vec<u8>), NtStatus> {
    let s = s.ok_or(NtStatus::INVALID_DEVICE_REQUEST)?;
    let mut data: Vec<u8> = s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    data.truncate(length & !1);
    Ok((NtStatus::SUCCESS, data.len() as u64, data))
}

/// Run a checked IOCTL without the NT-layer lock.
pub(crate) fn execute(f: &FileObject, code: u32, input: &[u8], length: usize) -> (pending::IoResult, Vec<u8>) {
    let h = f.hid.as_ref().expect("a HID end");
    let c = &h.collection;
    let d = &c.device;
    let r = (|| match code {
        ioctl::GET_COLLECTION_INFORMATION => {
            if length < types::COLLECTION_INFORMATION_SIZE {
                return Err(NtStatus::INVALID_BUFFER_SIZE);
            }
            let mut out = Vec::with_capacity(types::COLLECTION_INFORMATION_SIZE);
            out.extend((c.preparsed.len() as u32).to_le_bytes());
            out.extend([0, 0]);
            for v in [d.vendor, d.product, d.version] {
                out.extend(v.to_le_bytes());
            }
            Ok((NtStatus::SUCCESS, out.len() as u64, out))
        }
        ioctl::GET_COLLECTION_DESCRIPTOR => {
            if length < c.preparsed.len() {
                return Err(NtStatus::INVALID_BUFFER_SIZE);
            }
            Ok((NtStatus::SUCCESS, c.preparsed.len() as u64, c.preparsed.clone()))
        }
        ioctl::GET_FEATURE | ioctl::GET_INPUT_REPORT => {
            let feature = code == ioctl::GET_FEATURE;
            let kind = if feature { hd::FEATURE } else { hd::INPUT };
            let id = *input.first().ok_or(NtStatus::INVALID_BUFFER_SIZE)?;
            let want = c.parsed.report_length(kind, id).ok_or(NtStatus::INVALID_PARAMETER)? as usize;
            if length < want {
                return Err(NtStatus::INVALID_BUFFER_SIZE);
            }
            let mut buf = vec![0u8; want];
            buf[0] = id;
            let r =
                if feature { h.port.feature(&f.file, true, &mut buf) } else { h.port.report(&f.file, true, &mut buf) };
            r.map_err(|e| host_status(&e))?;
            Ok((NtStatus::SUCCESS, want as u64, buf))
        }
        ioctl::SET_FEATURE | ioctl::SET_OUTPUT_REPORT => {
            let feature = code == ioctl::SET_FEATURE;
            let kind = if feature { hd::FEATURE } else { hd::OUTPUT };
            let id = *input.first().ok_or(NtStatus::INVALID_BUFFER_SIZE)?;
            let want = c.parsed.report_length(kind, id).ok_or(NtStatus::INVALID_PARAMETER)? as usize;
            if input.len() < want {
                return Err(NtStatus::INVALID_BUFFER_SIZE);
            }
            let mut buf = input[..want].to_vec();
            let r = if feature {
                h.port.feature(&f.file, false, &mut buf)
            } else {
                h.port.report(&f.file, false, &mut buf)
            };
            r.map_err(|e| host_status(&e))?;
            Ok((NtStatus::SUCCESS, 0, Vec::new()))
        }
        ioctl::GET_MANUFACTURER_STRING => string_answer(d.manufacturer.clone(), length),
        ioctl::GET_PRODUCT_STRING => string_answer(d.product_string.clone(), length),
        ioctl::GET_SERIALNUMBER_STRING => string_answer(d.serial.clone(), length),
        ioctl::GET_INDEXED_STRING => {
            let i = input.get(..4).ok_or(NtStatus::INVALID_PARAMETER)?;
            string_answer(h.port.indexed_string(u32::from_le_bytes(i.try_into().expect("4 bytes"))), length)
        }
        ioctl::GET_NUM_DEVICE_INPUT_BUFFERS => {
            if length < 4 {
                return Err(NtStatus::INVALID_BUFFER_SIZE);
            }
            Ok((NtStatus::SUCCESS, 4, h.buffers.load(Ordering::Relaxed).to_le_bytes().to_vec()))
        }
        ioctl::SET_NUM_DEVICE_INPUT_BUFFERS => {
            let v = input.get(..4).ok_or(NtStatus::INVALID_BUFFER_SIZE)?;
            let v = u32::from_le_bytes(v.try_into().expect("4 bytes"));
            if !(types::MIN_INPUT_BUFFERS..=types::MAX_INPUT_BUFFERS).contains(&v) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            h.buffers.store(v, Ordering::Relaxed);
            Ok((NtStatus::SUCCESS, 0, Vec::new()))
        }
        ioctl::FLUSH_QUEUE => {
            let mut buf = [0u8; 4096];
            while (&f.file).read(&mut buf).is_ok_and(|n| n > 0) {}
            Ok((NtStatus::SUCCESS, 0, Vec::new()))
        }
        _ => Err(NtStatus::INVALID_DEVICE_REQUEST),
    })();
    match r {
        Ok((status, information, data)) => (Ok((status, information)), data),
        Err(s) => (Err(s), Vec::new()),
    }
}
