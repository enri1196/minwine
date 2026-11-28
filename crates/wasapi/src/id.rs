//! Endpoint ID strings (D480 item 1). Microsoft documents the string as
//! opaque, its format undefined (IMMDevice::GetId), so the format is
//! minwine's: `{0.0.0.00000000}.{guid}` for playback and
//! `{0.0.1.00000000}.{guid}` for capture, the GUID in lower case. The shape
//! and the case are to check against a native run with an endpoint
//! (`render-id`, `capture-id`; runs r1 and r2 had none, D507).

use crate::device::Flow;
use crate::guid::Guid;

const RENDER: &[u8; 17] = b"{0.0.0.00000000}.";
const CAPTURE: &[u8; 17] = b"{0.0.1.00000000}.";
/// The prefix's length in units.
const PREFIX: usize = 17;
/// `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`.
pub const GUID_TEXT: usize = 38;
/// An ID's length in UTF-16 units, without its NUL.
pub const UNITS: usize = PREFIX + GUID_TEXT;

const HEX: &[u8; 16] = b"0123456789abcdef";
/// The order in which a GUID's 16 bytes appear in its text.
const ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];

fn prefix(flow: Flow) -> &'static [u8; 17] {
    match flow {
        Flow::Render => RENDER,
        Flow::Capture => CAPTURE,
    }
}

/// The ID of the endpoint `guid` of `flow`, with its NUL.
pub fn format(flow: Flow, guid: &Guid) -> [u16; UNITS + 1] {
    let mut d = [0u16; UNITS + 1];
    for (o, &c) in d.iter_mut().zip(prefix(flow).iter()) {
        *o = u16::from(c);
    }
    d[PREFIX..PREFIX + GUID_TEXT].copy_from_slice(&guid_text(guid));
    d
}

/// `guid` as `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`, lower case, without
/// a NUL (the endpoint IDs' GUID, and the session identifiers', D489 item
/// 6).
pub fn guid_text(guid: &Guid) -> [u16; GUID_TEXT] {
    let mut d = [0u16; GUID_TEXT];
    d[0] = u16::from(b'{');
    let mut n = 1;
    for (i, &b) in ORDER.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            d[n] = u16::from(b'-');
            n += 1;
        }
        d[n] = u16::from(HEX[usize::from(guid[b] >> 4)]);
        d[n + 1] = u16::from(HEX[usize::from(guid[b] & 15)]);
        n += 2;
    }
    d[n] = u16::from(b'}');
    d
}

fn hex(c: u16) -> Option<u8> {
    match c {
        0x30..=0x39 => Some((c - 0x30) as u8),
        0x41..=0x46 => Some((c - 0x41 + 10) as u8),
        0x61..=0x66 => Some((c - 0x61 + 10) as u8),
        _ => None,
    }
}

/// Parse `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` (38 units, the hex
/// digits in either case) at the start of `at`; what follows is not read.
/// Units are read in order, so the parse never reads past a shorter
/// string's NUL (ActivateAudioInterfaceAsync's paths, D493 item 6).
pub fn parse_guid(at: impl Fn(usize) -> u16) -> Option<Guid> {
    if at(0) != u16::from(b'{') {
        return None;
    }
    let mut guid = [0u8; 16];
    let mut pos = 1;
    for (i, &b) in ORDER.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            if at(pos) != u16::from(b'-') {
                return None;
            }
            pos += 1;
        }
        let hi = hex(at(pos))?;
        let lo = hex(at(pos + 1))?;
        guid[b] = hi << 4 | lo;
        pos += 2;
    }
    (at(pos) == u16::from(b'}')).then_some(guid)
}

/// Parse an ID: `at(i)` is its i-th unit. Units are read in order and the
/// parse stops at the first one that does not fit, so it never reads past
/// a shorter string's NUL. `None` for anything but exactly [`format`]'s
/// shape, the GUID's hex digits in either case (to check, r2
/// `getdevice-*`).
pub fn parse(at: impl Fn(usize) -> u16) -> Option<(Flow, Guid)> {
    let flow = if (0..PREFIX).all(|i| at(i) == u16::from(RENDER[i])) {
        Flow::Render
    } else if (0..PREFIX).all(|i| at(i) == u16::from(CAPTURE[i])) {
        Flow::Capture
    } else {
        return None;
    };
    let g = |i: usize| at(PREFIX + i);
    if g(0) != u16::from(b'{') {
        return None;
    }
    let mut guid = [0u8; 16];
    let mut pos = 1;
    for (i, &b) in ORDER.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            if g(pos) != u16::from(b'-') {
                return None;
            }
            pos += 1;
        }
        let hi = hex(g(pos))?;
        let lo = hex(g(pos + 1))?;
        guid[b] = hi << 4 | lo;
        pos += 2;
    }
    (g(pos) == u16::from(b'}') && g(pos + 1) == 0).then_some((flow, guid))
}

/// `IMMDeviceEnumerator::GetDevice`'s reading of an ID (D507): a string
/// that is not an endpoint ID's shape (`bogus`, an empty string) is
/// `E_INVALIDARG`, as Windows answers it (native runs r1 and r2
/// `getdevice-bogus`; run r2's `m9_mmdevice` for the empty string); a
/// well-formed ID is then looked up, and one that names no endpoint is
/// `E_NOTFOUND` (`getdevice-shape-unknown`). Which other texts Windows
/// counts as malformed is to check; minwine's shape is [`parse`]'s.
pub fn parse_for_get_device(at: impl Fn(usize) -> u16) -> Result<(Flow, Guid), u32> {
    parse(at).ok_or(crate::hr::E_INVALIDARG)
}
