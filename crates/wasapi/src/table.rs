//! Operation 114's ENDPOINTS and NOTIFICATIONS records, parsed from the
//! bytes the guest DLL copied: `nt_types::window::audio`'s structs (D709),
//! the one definition the runtime writes them with.

use core::mem::offset_of;

use nt_types::abi::Plain;
use nt_types::window::audio::{self as sel, EndpointRecord, EndpointsHeader, NotificationRecord};

use crate::device::{self, Flow};
use crate::guid::Guid;

/// ENDPOINTS' header: [`EndpointsHeader`]'s size.
pub const HEADER: usize = sel::ENDPOINTS_HEADER;
/// An endpoint record: [`EndpointRecord`]'s size.
pub const ENDPOINT: usize = sel::ENDPOINT_SIZE;
/// The name's offset in an endpoint record, and its units with the NUL.
pub const NAME: usize = sel::ENDPOINT_NAME;
pub const NAME_UNITS: usize = sel::NAME_UNITS;
/// A notification record: [`NotificationRecord`]'s size.
pub const NOTIFICATION: usize = sel::NOTIFICATION_SIZE;
/// The most records one ENDPOINTS or NOTIFICATIONS call copies.
pub const MAX_RECORDS: usize = sel::MAX_RECORDS;

/// NOTIFICATIONS' kinds (D467).
pub const KIND_ADDED: u32 = sel::KIND_ADDED;
pub const KIND_REMOVED: u32 = sel::KIND_REMOVED;
pub const KIND_DEFAULT_CHANGED: u32 = sel::KIND_DEFAULT_CHANGED;
pub const KIND_FORMAT_CHANGED: u32 = sel::KIND_FORMAT_CHANGED;

/// The field of type `T` at `offset` in `b`; `None` past its end.
fn field<T: Plain>(b: &[u8], offset: usize) -> Option<T> {
    T::read_from(b.get(offset..)?)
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
    let h = EndpointsHeader::read_from(b)?;
    Some(Header { generation: h.generation, total: h.total, written: h.written })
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
/// a record's fixed part (everything before the name) or the direction is
/// neither 0 nor 1.
pub fn endpoint(b: &[u8]) -> Option<Endpoint> {
    if b.len() < NAME {
        return None;
    }
    let guid: nt_types::abi::Guid = field(b, offset_of!(EndpointRecord, guid))?;
    Some(Endpoint {
        guid: guid.to_bytes(),
        flow: Flow::from_direction(field(b, offset_of!(EndpointRecord, direction))?)?,
        state: device::state_of(field(b, offset_of!(EndpointRecord, state))?),
        is_default: field::<u32>(b, offset_of!(EndpointRecord, default))? != 0,
        name_len: field(b, offset_of!(EndpointRecord, name_len))?,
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
    let r: sel::DeviceFormat = field(b, offset_of!(EndpointRecord, format))?;
    let f = DeviceFormat { channels: r.channels, rate: r.rate, buffer_frames: r.buffer_frames };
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
    let r = NotificationRecord::read_from(b)?;
    Some(Note {
        generation: r.generation,
        flow: Flow::from_direction(r.direction)?,
        kind: r.kind,
        guid: r.guid.to_bytes(),
        channels: if r.kind == KIND_FORMAT_CHANGED { r.format.channels } else { 0 },
    })
}
