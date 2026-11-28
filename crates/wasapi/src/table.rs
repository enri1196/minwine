//! Operation 114's ENDPOINTS and NOTIFICATIONS records, as `docs/abi.md`
//! ("M9 audio service") lays them out: little-endian, at these offsets.
//! The guest DLL checks these sizes against `nt_types::window::audio`'s at
//! compile time.

use crate::device::{self, Flow};
use crate::guid::Guid;

/// ENDPOINTS' header: u64 generation, u32 total, u32 records written.
pub const HEADER: usize = 16;
/// An endpoint record.
pub const ENDPOINT: usize = 560;
/// The name's offset in an endpoint record, and its units with the NUL.
pub const NAME: usize = 48;
pub const NAME_UNITS: usize = 256;
/// A notification record.
pub const NOTIFICATION: usize = 48;
/// The most records one ENDPOINTS or NOTIFICATIONS call copies.
pub const MAX_RECORDS: usize = 64;

/// NOTIFICATIONS' kinds (D467).
pub const KIND_ADDED: u32 = 1;
pub const KIND_REMOVED: u32 = 2;
pub const KIND_DEFAULT_CHANGED: u32 = 3;
pub const KIND_FORMAT_CHANGED: u32 = 4;

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from(u32_at(b, o)) | u64::from(u32_at(b, o + 4)) << 32
}

fn guid_at(b: &[u8], o: usize) -> Guid {
    let mut g = [0u8; 16];
    g.copy_from_slice(&b[o..o + 16]);
    g
}

/// ENDPOINTS' header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub generation: u64,
    pub total: u32,
    pub written: u32,
}

/// The header in `b`, or `None` if `b` is shorter than one.
pub fn header(b: &[u8]) -> Option<Header> {
    (b.len() >= HEADER).then(|| Header { generation: u64_at(b, 0), total: u32_at(b, 8), written: u32_at(b, 12) })
}

/// What the device half uses of an endpoint record (the name is read from
/// [`NAME`] when needed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub guid: Guid,
    pub flow: Flow,
    /// `DEVICE_STATE_ACTIVE` or `DEVICE_STATE_NOTPRESENT` (D480 item 2).
    pub state: u32,
    pub is_default: bool,
    /// The name's full length in UTF-16 units (it may be cut in the record).
    pub name_len: u32,
}

/// The endpoint record at the start of `b`; `None` if `b` is shorter than
/// a record's fixed part or the direction is neither 0 nor 1.
pub fn endpoint(b: &[u8]) -> Option<Endpoint> {
    if b.len() < NAME {
        return None;
    }
    Some(Endpoint {
        guid: guid_at(b, 0),
        flow: Flow::from_direction(u32_at(b, 16))?,
        state: device::state_of(u32_at(b, 20)),
        is_default: u32_at(b, 24) != 0,
        name_len: u32_at(b, 28),
    })
}

/// SDL's device format in an endpoint record (offset 32), labelled SDL's
/// choice (D467): what the client half derives its periods and the mix
/// format's channel count from (D483 item 5, D484 item 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceFormat {
    pub channels: u32,
    pub rate: u32,
    /// SDL's device buffer, in the device's frames.
    pub buffer_frames: u32,
}

/// SDL's device format in the endpoint record at the start of `b`; `None`
/// when `b` is short or SDL reported no rate or buffer.
pub fn device_format(b: &[u8]) -> Option<DeviceFormat> {
    if b.len() < NAME {
        return None;
    }
    let f = DeviceFormat { channels: u32_at(b, 36), rate: u32_at(b, 40), buffer_frames: u32_at(b, 44) };
    (f.rate != 0 && f.buffer_frames != 0).then_some(f)
}

/// A notification record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub generation: u64,
    pub flow: Flow,
    pub kind: u32,
    /// All zero for "no default".
    pub guid: Guid,
    /// A format change's SDL channel count (offset 36), else 0.
    pub channels: u32,
}

impl Note {
    pub fn no_endpoint(&self) -> bool {
        self.guid == [0; 16]
    }
}

/// The notification record at the start of `b`; `None` if `b` is short or
/// the direction is neither 0 nor 1.
pub fn note(b: &[u8]) -> Option<Note> {
    if b.len() < NOTIFICATION {
        return None;
    }
    Some(Note {
        generation: u64_at(b, 0),
        flow: Flow::from_direction(u32_at(b, 8))?,
        kind: u32_at(b, 12),
        guid: guid_at(b, 16),
        channels: if u32_at(b, 12) == KIND_FORMAT_CHANGED { u32_at(b, 36) } else { 0 },
    })
}
