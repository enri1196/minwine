//! Operation 114's stream records, as `docs/abi.md` ("M9 audio service")
//! lays them out: OPEN's answer record and STATUS's record. The guest DLL
//! checks the sizes against `nt_types::window::audio`'s at compile time.

/// OPEN's record.
pub const OPEN_SIZE: usize = 24;
/// STATUS's record.
pub const STATUS_SIZE: usize = 136;

/// STATUS's stream states.
pub const STATE_STOPPED: u32 = 0;
pub const STATE_RUNNING: u32 = 1;
pub const STATE_INVALIDATED: u32 = 2;

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from(u32_at(b, o)) | u64::from(u32_at(b, o + 4)) << 32
}

/// OPEN's record: the stream id and the capacity granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: u64,
    pub capacity: u32,
}

/// OPEN's record in `b`; `None` when it is short or names no stream.
pub fn opened(b: &[u8]) -> Option<Opened> {
    if b.len() < OPEN_SIZE {
        return None;
    }
    let o = Opened { id: u64_at(b, 0), capacity: u32_at(b, 8) };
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
    /// Playback: frames SDL took, the position (D468).
    pub consumed: u64,
    /// Capture: frames handed to the guest since the last Reset.
    pub delivered: u64,
    /// Capture: frames SDL put into the stream since the last Reset,
    /// discarded ones included: the capture position (D488).
    pub captured: u64,
    /// SDL's device rate, when the record says the device format is known.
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
    if b.len() < STATUS_SIZE {
        return None;
    }
    let known = u32_at(b, 60) & 1 != 0;
    let rate = u32_at(b, 72);
    Some(Status {
        state: u32_at(b, 4),
        epoch: u64_at(b, 8),
        capacity: u32_at(b, 16),
        padding: u32_at(b, 20),
        written: u64_at(b, 24),
        consumed: u64_at(b, 32),
        delivered: u64_at(b, 40),
        captured: u64_at(b, 48),
        device_rate: (known && rate != 0).then_some(rate),
        query_time: u64_at(b, 88),
    })
}
