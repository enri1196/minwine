//! Host HID devices through Linux's hidraw (D940): the devices the user
//! can open, from sysfs (`/sys/class/hidraw/*/device`: `uevent`'s
//! `HID_ID`, `HID_NAME`, `HID_PHYS`, `HID_UNIQ`, and `report_descriptor`),
//! and the device node's reports: one input report per `read`, an output
//! report per `write`, feature, input and output reports through the
//! `HIDIOCGFEATURE`/`HIDIOCSFEATURE`/`HIDIOCGINPUT`/`HIDIOCSOUTPUT` ioctls
//! (`linux/hidraw.h`). Probing never changes a device.

use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};

use rustix::fs::{Access, Mode, OFlags};
use rustix::ioctl::{Direction, Ioctl, IoctlOutput, Opcode, opcode};

/// One hidraw device the user can open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// `hidrawN`.
    pub node: String,
    /// `/dev/hidrawN`.
    pub dev: PathBuf,
    /// The HID device's sysfs directory, canonical: what identifies the
    /// physical device's HID function across its device nodes.
    pub sysfs: PathBuf,
    /// `BUS_*` (3 USB, 5 Bluetooth), vendor and product (`HID_ID`).
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    /// The device's version: its input devices' `id/version`, else a USB
    /// parent's `bcdDevice`, else 0.
    pub version: u16,
    /// `HID_NAME`, `HID_PHYS`, `HID_UNIQ`.
    pub name: String,
    pub phys: String,
    pub uniq: String,
    /// A USB parent's string descriptors (`manufacturer`, `product`,
    /// `serial`), when it has them.
    pub usb_manufacturer: Option<String>,
    pub usb_product: Option<String>,
    pub usb_serial: Option<String>,
    pub descriptor: Vec<u8>,
    /// The user may read, and write, the device node.
    pub readable: bool,
    pub writable: bool,
}

fn read_trim(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim_end_matches(['\n', '\0']).to_string())
}

/// `HID_ID=BBBB:VVVVVVVV:PPPPPPPP`'s three numbers.
fn hid_id(v: &str) -> Option<(u16, u16, u16)> {
    let mut it = v.split(':').map(|p| u32::from_str_radix(p, 16).ok());
    Some((it.next()?? as u16, it.next()?? as u16, it.next()?? as u16))
}

/// A sysfs `uevent`'s `KEY=value` lines.
fn uevent(text: &str, key: &str) -> String {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).unwrap_or_default().to_string()
}

/// The device `hid` (a HID device's sysfs directory) as a [`DeviceInfo`]
/// for its node `node`, if its identity reads.
fn info(node: &str, hid: &Path) -> Option<DeviceInfo> {
    let ev = std::fs::read_to_string(hid.join("uevent")).ok()?;
    let (bus, vendor, product) = hid_id(&uevent(&ev, "HID_ID"))?;
    let descriptor = std::fs::read(hid.join("report_descriptor")).ok()?;
    let dev = PathBuf::from("/dev").join(node);
    let readable = rustix::fs::access(&dev, Access::READ_OK).is_ok();
    let writable = rustix::fs::access(&dev, Access::WRITE_OK).is_ok();
    let mut version = std::fs::read_dir(hid.join("input"))
        .ok()
        .and_then(|d| d.flatten().find_map(|e| read_trim(&e.path().join("id/version"))))
        .and_then(|v| u16::from_str_radix(&v, 16).ok());
    // A USB device's strings and version, a few levels up.
    let mut usb = (None, None, None);
    let mut at = hid.parent();
    for _ in 0..3 {
        let Some(d) = at else { break };
        if d.join("idVendor").exists() {
            usb = (read_trim(&d.join("manufacturer")), read_trim(&d.join("product")), read_trim(&d.join("serial")));
            if version.is_none() {
                version = read_trim(&d.join("bcdDevice")).and_then(|v| u16::from_str_radix(&v, 16).ok());
            }
            break;
        }
        at = d.parent();
    }
    Some(DeviceInfo {
        node: node.to_string(),
        dev,
        sysfs: hid.to_path_buf(),
        bus,
        vendor,
        product,
        version: version.unwrap_or(0),
        name: uevent(&ev, "HID_NAME"),
        phys: uevent(&ev, "HID_PHYS"),
        uniq: uevent(&ev, "HID_UNIQ"),
        usb_manufacturer: usb.0,
        usb_product: usb.1,
        usb_serial: usb.2,
        descriptor,
        readable,
        writable,
    })
}

/// The hidraw devices the user can open (read or write), by node number.
/// A device whose node the user may neither read nor write is left out.
pub fn enumerate() -> Vec<DeviceInfo> {
    let Ok(dir) = std::fs::read_dir("/sys/class/hidraw") else { return Vec::new() };
    let mut out: Vec<(u32, DeviceInfo)> = dir
        .flatten()
        .filter_map(|e| {
            let node = e.file_name().to_str()?.to_string();
            let n = node.strip_prefix("hidraw")?.parse::<u32>().ok()?;
            let hid = std::fs::canonicalize(e.path().join("device")).ok()?;
            let i = info(&node, &hid)?;
            (i.readable || i.writable).then_some((n, i))
        })
        .collect();
    out.sort_by_key(|(n, _)| *n);
    out.into_iter().map(|(_, i)| i).collect()
}

/// The HID device's sysfs directory behind a device node: a hidraw node
/// (`/dev/hidrawN`), or an input node (`/dev/input/eventN`, `jsN`) whose
/// input device a HID device made. `None` for anything else.
pub fn hid_dir_of(node: &Path) -> Option<PathBuf> {
    let name = node.file_name()?.to_str()?;
    let hid = if name.starts_with("hidraw") && node.parent() == Some(Path::new("/dev")) {
        std::fs::canonicalize(Path::new("/sys/class/hidraw").join(name).join("device")).ok()?
    } else if node.parent() == Some(Path::new("/dev/input")) {
        // eventN/device is the input device; its device the HID device.
        std::fs::canonicalize(Path::new("/sys/class/input").join(name).join("device/device")).ok()?
    } else {
        return None;
    };
    hid.join("report_descriptor").exists().then_some(hid)
}

/// Open the device node, nonblocking, for the access asked; neither asks
/// for read, and then for write, whichever the node grants.
pub fn open(dev: &Path, read: bool, write: bool) -> io::Result<File> {
    let base = OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOCTTY;
    let modes: &[OFlags] = match (read, write) {
        (true, true) => &[OFlags::RDWR],
        (true, false) => &[OFlags::RDONLY],
        (false, true) => &[OFlags::WRONLY],
        (false, false) => &[OFlags::RDWR, OFlags::RDONLY, OFlags::WRONLY],
    };
    let mut last = io::Error::from(io::ErrorKind::PermissionDenied);
    for &m in modes {
        match rustix::fs::open(dev, base | m, Mode::empty()) {
            Ok(fd) => return Ok(File::from(fd)),
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

/// hidraw's ioctl group (`'H'`) and the most a sized request's `_IOC`
/// size field holds.
const GROUP: u8 = b'H';
const MAX_SIZE: usize = (1 << 14) - 1;

/// A sized hidraw request over a caller's buffer.
struct Sized<'a> {
    op: Opcode,
    buf: &'a mut [u8],
}

// SAFETY: `as_ptr` points at the exclusively borrowed buffer, whose length
// is the size the opcode encodes (`request` builds both from it); the
// kernel reads and writes at most that many bytes; the result is the raw
// return value (a byte count).
unsafe impl Ioctl for Sized<'_> {
    type Output = IoctlOutput;
    const IS_MUTATING: bool = true;

    fn opcode(&self) -> Opcode {
        self.op
    }

    fn as_ptr(&mut self) -> *mut core::ffi::c_void {
        self.buf.as_mut_ptr().cast()
    }

    unsafe fn output_from_ptr(out: IoctlOutput, _: *mut core::ffi::c_void) -> rustix::io::Result<IoctlOutput> {
        Ok(out)
    }
}

/// `ioctl(fd, _IOC(READ|WRITE, 'H', nr, len), buf)`: the byte count the
/// kernel answers. `buf[0]` is the report ID (0 for a device without
/// report IDs), in and out.
fn request(fd: &impl AsFd, nr: u8, buf: &mut [u8]) -> io::Result<usize> {
    if buf.is_empty() || buf.len() > MAX_SIZE {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let op = opcode::from_components(Direction::ReadWrite, GROUP, nr, buf.len());
    // SAFETY: `Sized` passes the buffer whose length the opcode encodes; the
    // kernel copies at most that many bytes in and out.
    let n = unsafe { rustix::ioctl::ioctl(fd, Sized { op, buf }) }?;
    Ok(n as usize)
}

/// `HIDIOCGFEATURE(len)`: feature report `buf[0]` into `buf`.
pub fn get_feature(fd: &impl AsFd, buf: &mut [u8]) -> io::Result<usize> {
    request(fd, 0x07, buf)
}

/// `HIDIOCSFEATURE(len)`: send feature report `buf`.
pub fn set_feature(fd: &impl AsFd, buf: &mut [u8]) -> io::Result<usize> {
    request(fd, 0x06, buf)
}

/// `HIDIOCGINPUT(len)` (Linux 5.11): input report `buf[0]` on request.
pub fn get_input(fd: &impl AsFd, buf: &mut [u8]) -> io::Result<usize> {
    request(fd, 0x0A, buf)
}

/// `HIDIOCSOUTPUT(len)` (Linux 5.11): send output report `buf` on the
/// control channel.
pub fn set_output(fd: &impl AsFd, buf: &mut [u8]) -> io::Result<usize> {
    request(fd, 0x0B, buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uevent_identities_parse() {
        assert_eq!(hid_id("0005:0000054C:00000CE6"), Some((5, 0x054C, 0x0CE6)));
        assert_eq!(hid_id("0003:00001B1C"), None);
        let ev = "DRIVER=x\nHID_ID=0003:0000045E:0000028E\nHID_NAME=Pad\n";
        assert_eq!(uevent(ev, "HID_NAME"), "Pad");
        assert_eq!(uevent(ev, "HID_UNIQ"), "");
    }

    #[test]
    fn request_numbers_are_linux_hidraw_h() {
        // HIDIOCGFEATURE(64) and HIDIOCSFEATURE(64).
        assert_eq!(opcode::from_components(Direction::ReadWrite, GROUP, 0x07, 64) as u64, 0xC040_4807);
        assert_eq!(opcode::from_components(Direction::ReadWrite, GROUP, 0x06, 64) as u64, 0xC040_4806);
    }

    #[test]
    fn a_node_that_is_no_hid_device_has_no_directory() {
        assert_eq!(hid_dir_of(Path::new("/dev/null")), None);
        assert_eq!(hid_dir_of(Path::new("/dev/input/nosuch")), None);
        // Whatever the host has: each listed device names its own directory.
        for d in enumerate() {
            assert_eq!(hid_dir_of(&d.dev), Some(d.sysfs.clone()), "{}", d.node);
        }
    }

    #[test]
    fn requests_refuse_an_empty_or_oversized_buffer() {
        let f = File::open("/dev/null").unwrap();
        assert!(get_feature(&f, &mut []).is_err());
        assert!(get_feature(&f, &mut vec![0; MAX_SIZE + 1]).is_err());
        // /dev/null takes no hidraw request.
        assert!(get_feature(&f, &mut [0; 8]).is_err());
    }
}
