//! Operation 114's stream records, parsed from the bytes the guest DLL
//! gave: OPEN's answer record and STATUS's record,
//! `nt_types::window::audio`'s structs (D709), the one definition the
//! runtime writes them with.

use nt_types::abi::Plain;
use nt_types::window::audio::{self as sel, OpenRecord, StatusRecord};

/// OPEN's record: [`OpenRecord`]'s size.
pub const OPEN_SIZE: usize = sel::OPEN_SIZE;
/// STATUS's record: [`StatusRecord`]'s size.
pub const STATUS_SIZE: usize = sel::STATUS_SIZE;

/// STATUS's stream states.
pub const STATE_STOPPED: u32 = 0;
pub const STATE_RUNNING: u32 = 1;
pub const STATE_INVALIDATED: u32 = 2;

/// OPEN's record: the stream id and the capacity granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: u64,
    pub capacity: u32,
}

/// OPEN's record in `b`; `None` when it is short or names no stream.
pub fn opened(b: &[u8]) -> Option<Opened> {
    let r = OpenRecord::read_from(b)?;
    let o = Opened { id: r.id, capacity: r.capacity };
    (o.id != 0 && o.capacity != 0).then_some(o)
}

/// What the client half uses of a STATUS record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: u32,
    pub epoch: u64,
    pub capacity: u32,
    pub padding: u32,
    pub written: u64,
    /// Playback: frames PipeWire took, the position (D468).
    pub consumed: u64,
    /// Capture: frames handed to the guest since the last Reset.
    pub delivered: u64,
    /// Capture: frames PipeWire put into the stream since the last Reset,
    /// discarded ones included: the capture position (D488).
    pub captured: u64,
    /// The device's rate, when the record says the device format is known.
    pub device_rate: Option<u32>,
    /// The query's time, performance-counter units (100 ns, D475 item 9).
    pub query_time: u64,
}

impl Status {
    pub fn invalidated(&self) -> bool {
        self.state == STATE_INVALIDATED
    }
}

/// The STATUS record in `b`; `None` when it is short.
pub fn status(b: &[u8]) -> Option<Status> {
    let r = StatusRecord::read_from(b)?;
    let known = r.flags & sel::STATUS_FORMAT_KNOWN != 0;
    let rate = r.format.rate;
    Some(Status {
        state: r.state,
        epoch: r.epoch,
        capacity: r.capacity,
        padding: r.padding,
        written: r.written,
        consumed: r.consumed,
        delivered: r.delivered,
        captured: r.captured,
        device_rate: (known && rate != 0).then_some(rate),
        query_time: r.query_time,
    })
}
