//! The CCD display configuration (D764): `GetDisplayConfigBufferSizes`,
//! `QueryDisplayConfig` and `DisplayConfigGetDeviceInfo`, answered from
//! what `EnumDisplayDevicesW` and `EnumDisplaySettingsW` report, and the
//! target names from the monitor devices (D825).
//!
//! The layouts are Learn's (`wingdi.h`). Each display minwine has (one
//! adapter `\\.\DISPLAYn` with one monitor) is one active path: source
//! `n - 1`, target `0x100 + n - 1` (minwine's numbering; Windows' target
//! ids are the driver's), both on the one adapter of
//! `nt_types::window::ADAPTER_LUID`, and two modes, the target's then the
//! source's. Inferred, and probed by `m10_dxvk_imports`: the order of the
//! modes, the errors of a wrong adapter, id or size, and what Windows
//! reports without an EDID.

use crate::old::geometry::{EnumDisplayDevicesW, EnumDisplaySettingsW};
use crate::old::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::{DevModeW, DisplayConfigDeviceInfoHeader, DisplayDeviceW};
use nt_types::window::{ADAPTER_LUID, monitor_device as md};

const ERROR_SUCCESS: i32 = 0;
const ERROR_INVALID_PARAMETER: i32 = 87;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
const ERROR_NOT_SUPPORTED: i32 = 50;

const QDC_ALL_PATHS: u32 = 1;
const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
const QDC_DATABASE_CURRENT: u32 = 4;
/// `QDC_VIRTUAL_MODE_AWARE`, `QDC_INCLUDE_HMD`,
/// `QDC_VIRTUAL_REFRESH_RATE_AWARE`: accepted. No path sets
/// `DISPLAYCONFIG_PATH_SUPPORT_VIRTUAL_MODE`, so every path keeps the plain
/// `modeInfoIdx` form, which Learn allows.
const QDC_OPTIONAL: u32 = 0x10 | 0x20 | 0x40;

/// `sizeof(DISPLAYCONFIG_PATH_INFO)`, `sizeof(DISPLAYCONFIG_MODE_INFO)`.
const PATH_SIZE: u64 = 72;
const MODE_SIZE: u64 = 64;

/// `DISPLAYCONFIG_DEVICE_INFO_TYPE`s and their packets' sizes.
const GET_SOURCE_NAME: u32 = 1;
const GET_TARGET_NAME: u32 = 2;
const GET_ADAPTER_NAME: u32 = 4;
const SOURCE_NAME_SIZE: u32 = 84;
const TARGET_NAME_SIZE: u32 = 420;
const ADAPTER_NAME_SIZE: u32 = 276;

const TARGET_BASE: u32 = 0x100;
const MAX_DISPLAYS: usize = 16;

/// One display: its device number, GDI name and output name, and its
/// current mode.
#[derive(Clone, Copy)]
struct Display {
    n: u32,
    gdi: [u16; 32],
    output: [u16; 128],
    width: u32,
    height: u32,
    hz: u32,
    bpp: u32,
    x: i32,
    y: i32,
    /// Its monitor device's record (D825), when the host has one.
    device: Option<[u8; md::SIZE]>,
}

/// The monitor device record of display `n` (D825).
fn monitor_device(n: u32) -> Option<[u8; md::SIZE]> {
    let mut b = [0u8; md::SIZE];
    for i in 0..MAX_DISPLAYS as u64 {
        if crate::old::call(nt_types::window::MONITOR_DEVICE, &[i, ptr::addr_of(&mut b)]) == 0 {
            return None;
        }
        if field32(&b, md::NUMBER) == n {
            return Some(b);
        }
    }
    None
}

fn field32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// A record's UTF-16 text field of `units` units.
fn units<const N: usize>(b: &[u8], at: usize) -> [u16; N] {
    let mut out = [0u16; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u16::from_le_bytes([b[at + 2 * i], b[at + 2 * i + 1]]);
    }
    out
}

impl Display {
    /// The output technology: the monitor device's, else from the output's
    /// name.
    fn technology(&self) -> u32 {
        match self.device {
            Some(b) if field32(&b, md::TECHNOLOGY) != 0xFFFF_FFFF => field32(&b, md::TECHNOLOGY),
            _ => technology(&self.output),
        }
    }
}

/// The displays attached to the desktop, in `EnumDisplayDevicesW`'s order.
fn displays(list: &mut [Option<Display>; MAX_DISPLAYS]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while count < MAX_DISPLAYS {
        let mut dd = DisplayDeviceW { cb: size_of::<DisplayDeviceW>() as u32, ..DisplayDeviceW::default() };
        if EnumDisplayDevicesW(0, i, nt_types::narrow(ptr::addr_of(&mut dd)), 0) == 0 {
            break;
        }
        i += 1;
        if dd.state_flags & 1 == 0 {
            continue;
        }
        let gdi = dd.device_name;
        let n = number(&gdi).max(1);
        let mut mon = DisplayDeviceW { cb: size_of::<DisplayDeviceW>() as u32, ..DisplayDeviceW::default() };
        let output = if EnumDisplayDevicesW(
            nt_types::narrow(gdi.as_ptr() as u64),
            0,
            nt_types::narrow(ptr::addr_of(&mut mon)),
            0,
        ) != 0
        {
            mon.device_string
        } else {
            [0; 128]
        };
        let mut dm = DevModeW { size: size_of::<DevModeW>() as u16, ..DevModeW::default() };
        if EnumDisplaySettingsW(
            nt_types::narrow(gdi.as_ptr() as u64),
            u32::MAX,
            nt_types::narrow(ptr::addr_of(&mut dm)),
        ) == 0
        {
            continue;
        }
        list[count] = Some(Display {
            n,
            gdi,
            output,
            width: dm.pels_width,
            height: dm.pels_height,
            hz: dm.display_frequency.max(1),
            bpp: dm.bits_per_pel,
            x: dm.position.x,
            y: dm.position.y,
            device: monitor_device(n),
        });
        count += 1;
    }
    count
}

/// `n` of `\\.\DISPLAYn`.
fn number(name: &[u16]) -> u32 {
    name.iter()
        .skip(11)
        .take_while(|&&c| (u16::from(b'0')..=u16::from(b'9')).contains(&c))
        .fold(0u32, |v, &c| v.saturating_mul(10).saturating_add(u32::from(c - u16::from(b'0'))))
}

/// The flags each call takes: one of the three query kinds, plus the
/// optional bits.
fn kind(flags: u32) -> Option<u32> {
    let k = flags & !QDC_OPTIONAL;
    matches!(k, QDC_ALL_PATHS | QDC_ONLY_ACTIVE_PATHS | QDC_DATABASE_CURRENT).then_some(k)
}

/// `LONG GetDisplayConfigBufferSizes(UINT32 flags, UINT32
/// *numPathArrayElements, UINT32 *numModeInfoArrayElements)`: one path and
/// two modes per display. `QDC_ALL_PATHS` lists the active paths only
/// (minwine has no inactive targets).
#[unsafe(no_mangle)]
pub extern "system" fn GetDisplayConfigBufferSizes(flags: u32, paths: Ptr, modes: Ptr) -> i32 {
    let paths = nt_types::wide(paths);
    let modes = nt_types::wide(modes);
    if kind(flags).is_none() || paths == 0 || modes == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let mut list = [None; MAX_DISPLAYS];
    let n = displays(&mut list) as u32;
    ptr::write_u32(paths, n);
    ptr::write_u32(modes, 2 * n);
    ERROR_SUCCESS
}

/// `DISPLAYCONFIG_OUTPUT_TECHNOLOGY` from the output's connector name
/// (`DP-1`, `eDP-1`, `HDMI-A-1`, ...), the last word of its description
/// (`Contoso - Contoso 4K - DP-1`); `OTHER` when it tells nothing.
fn technology(output: &[u16]) -> u32 {
    let end = output.iter().position(|&u| u == 0).unwrap_or(output.len());
    let start = output[..end].iter().rposition(|&u| u == u16::from(b' ')).map_or(0, |i| i + 1);
    let output = &output[start..end];
    let starts = |p: &[u8]| output.len() >= p.len() && output.iter().zip(p).all(|(&a, &b)| a == u16::from(b));
    if starts(b"eDP") {
        11
    } else if starts(b"DP") {
        10
    } else if starts(b"HDMI") {
        5
    } else if starts(b"DVI") {
        4
    } else if starts(b"VGA") {
        0
    } else if starts(b"LVDS") {
        6
    } else {
        0xFFFF_FFFF
    }
}

/// The `GUID_DEVINTERFACE_MONITOR` device path of a monitor device
/// instance: `\\?\` and the instance id with `#` for `\`, then `#` and
/// the interface class (Learn's `EDD_GET_DEVICE_INTERFACE_NAME` form).
fn device_path(instance: &[u16; 128]) -> [u16; 128] {
    let mut out = [0u16; 128];
    let mut n = 0;
    let mut put = |u: u16| {
        if n < 127 {
            out[n] = u;
            n += 1;
        }
    };
    for b in br"\\?\".iter() {
        put(u16::from(*b));
    }
    for &u in instance.iter().take_while(|&&u| u != 0) {
        put(if u == u16::from(b'\\') { u16::from(b'#') } else { u });
    }
    put(u16::from(b'#'));
    for b in md::INTERFACE_GUID.bytes() {
        put(u16::from(b));
    }
    out
}

/// A little-endian packet being filled.
struct Packet<const N: usize>([u8; N]);

impl<const N: usize> Packet<N> {
    fn u32(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn text(&mut self, at: usize, units: usize, s: &[u16]) {
        for (i, &u) in s.iter().take_while(|&&u| u != 0).take(units - 1).enumerate() {
            self.0[at + 2 * i..at + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
    }
}

fn path(d: &Display, index: u32) -> Packet<72> {
    let mut p = Packet([0; 72]);
    // sourceInfo: adapterId, id, modeInfoIdx, DISPLAYCONFIG_SOURCE_IN_USE.
    p.u64(0, ADAPTER_LUID);
    p.u32(8, d.n - 1);
    p.u32(12, 2 * index + 1);
    p.u32(16, 1);
    // targetInfo: adapterId, id, modeInfoIdx, outputTechnology, rotation
    // and scaling IDENTITY, refreshRate, PROGRESSIVE, targetAvailable,
    // DISPLAYCONFIG_TARGET_IN_USE.
    p.u64(20, ADAPTER_LUID);
    p.u32(28, TARGET_BASE + d.n - 1);
    p.u32(32, 2 * index);
    p.u32(36, d.technology());
    p.u32(40, 1);
    p.u32(44, 1);
    p.u32(48, d.hz);
    p.u32(52, 1);
    p.u32(56, 1);
    p.u32(60, 1);
    p.u32(64, 1);
    // DISPLAYCONFIG_PATH_ACTIVE.
    p.u32(68, 1);
    p
}

fn target_mode(d: &Display) -> Packet<64> {
    let mut m = Packet([0; 64]);
    m.u32(0, 2);
    m.u32(4, TARGET_BASE + d.n - 1);
    m.u64(8, ADAPTER_LUID);
    // DISPLAYCONFIG_VIDEO_SIGNAL_INFO, the total size the active size.
    let (w, h, hz) = (u64::from(d.width), u64::from(d.height), u64::from(d.hz));
    m.u64(16, w * h * hz);
    m.u32(24, (h * hz).min(u64::from(u32::MAX)) as u32);
    m.u32(28, 1);
    m.u32(32, d.hz);
    m.u32(36, 1);
    m.u32(40, d.width);
    m.u32(44, d.height);
    m.u32(48, d.width);
    m.u32(52, d.height);
    // videoStandard D3DKMDT_VSS_OTHER, vSyncFreqDivider 1; PROGRESSIVE.
    m.u32(56, 255 | 1 << 16);
    m.u32(60, 1);
    m
}

fn source_mode(d: &Display) -> Packet<64> {
    let mut m = Packet([0; 64]);
    m.u32(0, 1);
    m.u32(4, d.n - 1);
    m.u64(8, ADAPTER_LUID);
    m.u32(16, d.width);
    m.u32(20, d.height);
    m.u32(
        24,
        match d.bpp {
            8 => 1,
            16 => 2,
            24 => 3,
            _ => 4,
        },
    );
    m.u32(28, d.x as u32);
    m.u32(32, d.y as u32);
    m
}

/// `LONG QueryDisplayConfig(UINT32 flags, UINT32 *numPathArrayElements,
/// DISPLAYCONFIG_PATH_INFO *pathArray, UINT32 *numModeInfoArrayElements,
/// DISPLAYCONFIG_MODE_INFO *modeInfoArray, DISPLAYCONFIG_TOPOLOGY_ID
/// *currentTopologyId)`: the topology id only with `QDC_DATABASE_CURRENT`
/// (Learn), internal for one display and extend for more;
/// `ERROR_INSUFFICIENT_BUFFER` when an array is short.
#[unsafe(no_mangle)]
pub extern "system" fn QueryDisplayConfig(
    flags: u32,
    num_paths: Ptr,
    paths: Ptr,
    num_modes: Ptr,
    modes: Ptr,
    topology: Ptr,
) -> i32 {
    let num_paths = nt_types::wide(num_paths);
    let paths = nt_types::wide(paths);
    let num_modes = nt_types::wide(num_modes);
    let modes = nt_types::wide(modes);
    let topology = nt_types::wide(topology);
    let Some(k) = kind(flags) else { return ERROR_INVALID_PARAMETER };
    if num_paths == 0 || paths == 0 || num_modes == 0 || modes == 0 || (k == QDC_DATABASE_CURRENT) != (topology != 0) {
        return ERROR_INVALID_PARAMETER;
    }
    let mut list = [None; MAX_DISPLAYS];
    let n = displays(&mut list);
    if (ptr::read_u32(num_paths) as usize) < n || (ptr::read_u32(num_modes) as usize) < 2 * n {
        return ERROR_INSUFFICIENT_BUFFER;
    }
    for (i, d) in list.iter().flatten().enumerate() {
        let at = i as u64;
        ptr::write_bytes(GuestPtr::new(paths + at * PATH_SIZE), &path(d, i as u32).0);
        ptr::write_bytes(GuestPtr::new(modes + 2 * at * MODE_SIZE), &target_mode(d).0);
        ptr::write_bytes(GuestPtr::new(modes + (2 * at + 1) * MODE_SIZE), &source_mode(d).0);
    }
    ptr::write_u32(num_paths, n as u32);
    ptr::write_u32(num_modes, 2 * n as u32);
    if topology != 0 {
        ptr::write_u32(topology, if n > 1 { 4 } else { 1 });
    }
    ERROR_SUCCESS
}

/// `LONG DisplayConfigGetDeviceInfo(DISPLAYCONFIG_DEVICE_INFO_HEADER
/// *requestPacket)`: the source's GDI name, the target's (its output's name
/// as the friendly name, or its monitor device's EDID ids, EDID name and
/// device path (D825)), and the adapter's (its description; minwine's adapter
/// has no device path; the header's id is not looked at). Another type is `ERROR_NOT_SUPPORTED`; a short
/// packet, another adapter or an unknown id `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn DisplayConfigGetDeviceInfo(packet: Ptr) -> i32 {
    let packet = nt_types::wide(packet);
    if packet == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let header = GuestPtr::<DisplayConfigDeviceInfoHeader>::new(packet).read();
    let (kind, size, adapter, id) = (header.kind, header.size, header.adapter_id.to_u64(), header.id);
    let need = match kind {
        GET_SOURCE_NAME => SOURCE_NAME_SIZE,
        GET_TARGET_NAME => TARGET_NAME_SIZE,
        GET_ADAPTER_NAME => ADAPTER_NAME_SIZE,
        _ => return ERROR_NOT_SUPPORTED,
    };
    if size < need || adapter != ADAPTER_LUID {
        return ERROR_INVALID_PARAMETER;
    }
    let mut list = [None; MAX_DISPLAYS];
    displays(&mut list);
    let find = |want: u32| {
        list.iter().flatten().find(|d| d.n - 1 + (if kind == GET_TARGET_NAME { TARGET_BASE } else { 0 }) == want)
    };
    match kind {
        GET_SOURCE_NAME => {
            let Some(d) = find(id) else { return ERROR_INVALID_PARAMETER };
            let mut p = Packet([0; 64]);
            p.text(0, 32, &d.gdi);
            ptr::write_bytes(GuestPtr::new(packet + 20), &p.0);
        }
        GET_TARGET_NAME => {
            let Some(d) = find(id) else { return ERROR_INVALID_PARAMETER };
            let mut p = Packet([0; 400]);
            // flags, outputTechnology, the EDID ids, connectorInstance, the
            // friendly name and the monitor's device path (D825).
            p.u32(4, d.technology());
            match d.device {
                Some(b) => {
                    let flags = field32(&b, md::FLAGS);
                    p.u32(0, flags);
                    p.0[8..12].copy_from_slice(&b[md::MANUFACTURER..md::MANUFACTURER + 4]);
                    p.u32(12, field32(&b, md::CONNECTOR_INSTANCE));
                    if flags & md::FRIENDLY_NAME_FROM_EDID != 0 {
                        p.text(16, 64, &units::<64>(&b, md::NAME));
                    } else {
                        p.text(16, 64, &d.output);
                    }
                    p.text(144, 128, &device_path(&units::<128>(&b, md::INSTANCE)));
                }
                None => p.text(16, 64, &d.output),
            }
            ptr::write_bytes(GuestPtr::new(packet + 20), &p.0);
        }
        _ => {
            let mut dd = DisplayDeviceW { cb: size_of::<DisplayDeviceW>() as u32, ..DisplayDeviceW::default() };
            EnumDisplayDevicesW(0, 0, nt_types::narrow(ptr::addr_of(&mut dd)), 0);
            let mut p = Packet([0; 256]);
            p.text(0, 128, &dd.device_string);
            ptr::write_bytes(GuestPtr::new(packet + 20), &p.0);
        }
    }
    ERROR_SUCCESS
}
