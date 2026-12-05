//! The platform's audio part (M9 Task 31, D467): the `Audio` command, the
//! endpoint table with stable GUIDs and generations, and the process's
//! endpoint notifications. SDL runs in `sys`; this module is safe Rust.
//!
//! **Endpoints.** One record per physical SDL device per direction. A
//! record's identity is its [`Guid`] ([`endpoint_guid`]): a name-based UUID
//! (version 5, SHA-1, RFC 9562) over the direction, the name SDL reports and
//! the device's *occurrence* among the active devices with that direction
//! and name. A removed device stays in the table as [`State::Absent`]; a
//! device that comes back (a new SDL instance id) with the same direction,
//! name and occurrence is the same endpoint again, as Windows gives a
//! replugged device its endpoint ID back. Nothing is persisted across
//! processes.
//!
//! **Occurrence.** A device that arrives takes the lowest occurrence, from
//! 0, that no *active* endpoint with its direction and name holds. The
//! devices present at start arrive in SDL's instance-id order, so there it is
//! D467's "place among the present devices with the same direction and name,
//! in instance-id order"; later arrivals have higher instance ids, so it is
//! that place again unless a same-named device left in between, and then the
//! newcomer takes the freed occurrence (and the GUID of the device that
//! left) rather than the occurrence of a device still active.
//!
//! **Defaults.** SDL gives the default device of a direction only by name.
//! The default endpoint is the active endpoint of that direction with that
//! name; with several of the same name, the one with the lowest occurrence.
//! That choice is a guess SDL cannot settle: it may name the other device.
//! The default is resolved again after every pump, so a removal or an
//! arrival that changes which endpoint the name means is a default change.
//!
//! **Generations and notifications.** Every change to the table bumps its
//! generation. Each change after the start also queues one [`Notification`]
//! carrying the generation it produced; the queue holds
//! [`MAX_NOTIFICATIONS`] and drops the oldest on overflow, setting a `lost`
//! flag that tells the reader to re-list ([`Drained`]). The endpoints present
//! at start are in the table before the start answers and queue nothing.
//!
//! **Streams.** [`format`] checks a guest format against D468's set and
//! does the copy's sample work; [`stream`] is the stream model (D468 as
//! amended by D473), which the runtime holds per process. The owner thread
//! queues the stream records below ([`StreamEvent`]) for it.
//!
//! **Locking.** The table, the queue and the stream records sit behind one
//! mutex in the service's shared block. The owner thread takes it only to
//! apply a pump's records, never across an SDL call, a backend call or a
//! waker; readers take it only to copy out. It is a leaf lock: nothing else
//! is locked while it is held.

use std::collections::VecDeque;
use std::fmt;

pub mod format;
pub mod stream;

pub use sys::sdl::audio::{AudioDevice, AudioEvent, DeviceFormat, Direction, SampleFormat};

/// The longest stream name a `Start` takes, in bytes (the guest
/// executable's base name; like other owned payloads, D231).
pub const MAX_STREAM_NAME: usize = crate::service::MAX_PAYLOAD;

/// The restriction a failed start is reported under (D467). The platform
/// has no log: the runtime logs `restriction audio-unavailable: <error>`
/// once per process, from the first failed answer.
pub const UNAVAILABLE: &str = "audio-unavailable";

/// The endpoint notifications a process keeps (D467).
pub const MAX_NOTIFICATIONS: usize = 64;

/// The stream records kept for the stream model before it drains them.
pub const MAX_STREAM_EVENTS: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Start the audio part (D467): SDL's PipeWire driver, the streams
    /// named `stream_name` in mixers (the guest executable's base name, at
    /// most [`MAX_STREAM_NAME`] bytes). The answer comes after the endpoints
    /// present at start are in the table and a first pump. A start after a
    /// success answers at once (the first name stands); a start after a
    /// failure answers that failure again without touching SDL.
    Start { stream_name: String },
}

/// A Windows `GUID`, by its fields.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl Guid {
    /// The GUID of a UUID's 16 bytes in RFC 9562's (big-endian) order:
    /// Data1, Data2 and Data3 are the UUID's first three fields, Data4 its
    /// last eight bytes as they are.
    pub fn from_uuid(b: [u8; 16]) -> Self {
        let mut data4 = [0; 8];
        data4.copy_from_slice(&b[8..]);
        Self {
            data1: u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
            data2: u16::from_be_bytes([b[4], b[5]]), // byte-offset: RFC 9562's UUID fields
            data3: u16::from_be_bytes([b[6], b[7]]), // byte-offset: RFC 9562's UUID fields
            data4,
        }
    }

    /// The 16 bytes of the `GUID` structure in Windows' memory (x86-64:
    /// Data1 to Data3 little-endian). Its own codec: platform may not
    /// depend on nt-types (`check-platform-deps`).
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut b = [0; 16];
        b[0..4].copy_from_slice(&self.data1.to_le_bytes()); // byte-offset: GUID's bytes; platform has no nt-types
        b[4..6].copy_from_slice(&self.data2.to_le_bytes()); // byte-offset: GUID's bytes; platform has no nt-types
        b[6..8].copy_from_slice(&self.data3.to_le_bytes()); // byte-offset: GUID's bytes; platform has no nt-types
        b[8..].copy_from_slice(&self.data4);
        b
    }
}

/// `Guid(xxxxxxxx-...)`.
impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Guid({self})")
    }
}

/// `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`, lowercase, no braces.
impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = &self.data4;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            self.data1, self.data2, self.data3, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
        )
    }
}

/// SHA-1 (FIPS 180-4 §6.1) of `data`. Original code for name-based UUIDs
/// only; SHA-1 is no security measure here.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let (blocks, rest) = data.as_chunks::<64>();
    for b in blocks {
        sha1_block(&mut h, b);
    }
    // The padding: 0x80, zeros, then the message length in bits, big-endian,
    // ending a block (one more block when the rest leaves no room).
    let mut tail = [0u8; 128];
    tail[..rest.len()].copy_from_slice(rest);
    tail[rest.len()] = 0x80;
    let end = if rest.len() < 56 { 64 } else { 128 };
    let bits = (data.len() as u64).wrapping_mul(8);
    tail[end - 8..end].copy_from_slice(&bits.to_be_bytes()); // byte-offset: SHA-1's length in the last block
    for b in tail[..end].as_chunks::<64>().0 {
        sha1_block(&mut h, b);
    }
    let mut out = [0; 20];
    for (o, v) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        o.copy_from_slice(&v.to_be_bytes());
    }
    out
}

/// One 64-byte block into the state `h`.
fn sha1_block(h: &mut [u32; 5], block: &[u8; 64]) {
    let mut w = [0u32; 80];
    for (wi, &b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *wi = u32::from_be_bytes(b);
    }
    for t in 16..80 {
        w[t] = (w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *h;
    for (t, wt) in w.iter().enumerate() {
        let (f, k) = match t {
            0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
            20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
            40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
            _ => (b ^ c ^ d, 0xCA62_C1D6),
        };
        let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wt);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = temp;
    }
    for (hv, v) in h.iter_mut().zip([a, b, c, d, e]) {
        *hv = hv.wrapping_add(v);
    }
}

/// A version-5 UUID (RFC 9562 §5.5): SHA-1 over the namespace's 16 bytes
/// (RFC order) then `name`; its first 16 bytes with the version (5) and
/// the variant (10xx) set. RFC order.
pub fn uuid_v5(namespace: &[u8; 16], name: &[u8]) -> [u8; 16] {
    let mut input = Vec::with_capacity(16 + name.len());
    input.extend_from_slice(namespace);
    input.extend_from_slice(name);
    let hash = sha1(&input);
    let mut u = [0; 16];
    u.copy_from_slice(&hash[..16]);
    u[6] = (u[6] & 0x0F) | 0x50;
    u[8] = (u[8] & 0x3F) | 0x80;
    u
}

/// minwine's namespace for endpoint GUIDs: `34187a81-641e-4a37-8855-b14b89202ce0`,
/// a random version-4 UUID drawn once on 2026-11-27, in RFC order. It must
/// never change: every endpoint GUID derives from it.
pub const ENDPOINT_NAMESPACE: [u8; 16] =
    [0x34, 0x18, 0x7a, 0x81, 0x64, 0x1e, 0x4a, 0x37, 0x88, 0x55, 0xb1, 0x4b, 0x89, 0x20, 0x2c, 0xe0];

/// The canonical name an endpoint GUID hashes (D467), exactly:
///
/// ```text
/// direction ++ 0x00 ++ name ++ 0x00 ++ occurrence
/// ```
///
/// - `direction` is the ASCII bytes `playback` or `recording`;
/// - `name` is SDL's device name, its UTF-8 bytes as SDL reports them, not
///   normalised (an SDL name is a C string, so it has no NUL);
/// - `occurrence` is the occurrence in ASCII decimal, no sign, no leading
///   zeros (`0`, `1`, ... `10`).
///
/// For example the second playback device named `Speakers` hashes the 18
/// bytes `playback\0Speakers\01`.
pub fn canonical_name(direction: Direction, name: &str, occurrence: u32) -> Vec<u8> {
    let tag: &[u8] = match direction {
        Direction::Playback => b"playback",
        Direction::Recording => b"recording",
    };
    let mut v = Vec::with_capacity(tag.len() + name.len() + 12);
    v.extend_from_slice(tag);
    v.push(0);
    v.extend_from_slice(name.as_bytes());
    v.push(0);
    v.extend_from_slice(occurrence.to_string().as_bytes());
    v
}

/// An endpoint's stable GUID: [`uuid_v5`] under [`ENDPOINT_NAMESPACE`] of
/// [`canonical_name`], as a [`Guid`] ([`Guid::from_uuid`]).
pub fn endpoint_guid(direction: Direction, name: &str, occurrence: u32) -> Guid {
    Guid::from_uuid(uuid_v5(&ENDPOINT_NAMESPACE, &canonical_name(direction, name, occurrence)))
}

/// Whether SDL lists an endpoint's device now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    /// Removed; kept so a guest's identity for it still resolves (D467).
    Absent,
}

/// One endpoint (D467).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub guid: Guid,
    pub direction: Direction,
    /// The name SDL reports (PipeWire's node description).
    pub name: String,
    /// Its place among the active endpoints of its direction and name.
    pub occurrence: u32,
    pub state: State,
    /// The current default of its direction.
    pub default: bool,
    /// **SDL's choice** of format for the device (`SDL_GetAudioDeviceFormat`),
    /// as last reported; not a measurement of the server or the hardware.
    pub sdl_format: DeviceFormat,
    /// SDL's instance id while active: a key for opening a fixed stream,
    /// inside the platform only, never guest-visible (D467).
    instance: Option<u32>,
}

/// The endpoint table at one generation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// 0 before the audio part started.
    pub generation: u64,
    /// In order of first arrival.
    pub endpoints: Vec<Endpoint>,
}

/// What changed, for [`Notification`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Added(Guid),
    Removed(Guid),
    /// The new default, `None` for none.
    DefaultChanged(Option<Guid>),
    /// SDL's new choice of format for the endpoint's device.
    FormatChanged(Guid, DeviceFormat),
}

/// One endpoint notification (D467).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// The table's generation this change produced.
    pub generation: u64,
    pub direction: Direction,
    pub change: Change,
}

/// What a drain of the notifications returns.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drained {
    /// Notifications were dropped since the last drain: re-list.
    pub lost: bool,
    pub notifications: Vec<Notification>,
}

/// A record for the stream model ([`stream::StreamTable::apply_events`]),
/// not an endpoint notification: `sys`'s stream-keyed records (`key` is
/// `sys`'s `AudioStream::key`) and the net default changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// The fixed device under stream `key` went (it comes before the
    /// device's own removal in the same pump).
    DeviceLost { key: u32, direction: Direction },
    /// The device under stream `key` changed format, or a following
    /// stream moved to a device of another format.
    FormatChanged { key: u32, direction: Direction },
    /// The default endpoint of `direction` changed in a pump (the same net
    /// change a [`Change::DefaultChanged`] notification reports). SDL moves
    /// the following streams of that direction, with a `FormatChanged`
    /// record only when the format differs (Task 31 spike), so this is how
    /// the model learns of every such move.
    DefaultChanged { direction: Direction },
}

fn index(d: Direction) -> usize {
    match d {
        Direction::Playback => 0,
        Direction::Recording => 1,
    }
}

/// The table, the notification queue and the stream records: the audio
/// part's shared state, behind the service's audio mutex.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    generation: u64,
    endpoints: Vec<Endpoint>,
    /// The default device names SDL last gave, per direction.
    default_names: [Option<String>; 2],
    queue: VecDeque<Notification>,
    lost: bool,
    streams: VecDeque<StreamEvent>,
    streams_lost: bool,
}

impl Shared {
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot { generation: self.generation, endpoints: self.endpoints.clone() }
    }

    pub(crate) fn drain(&mut self) -> Drained {
        Drained { lost: std::mem::take(&mut self.lost), notifications: self.queue.drain(..).collect() }
    }

    /// A notification or a `lost` flag waits for the next drain.
    pub(crate) fn notifications_pending(&self) -> bool {
        self.lost || !self.queue.is_empty()
    }

    /// The stream records since the last drain, and whether some were
    /// dropped (then every stream's device should be checked).
    pub(crate) fn drain_streams(&mut self) -> (bool, Vec<StreamEvent>) {
        (std::mem::take(&mut self.streams_lost), self.streams.drain(..).collect())
    }

    /// The SDL instance id of active endpoint `guid` of `direction`: the
    /// key that opens a fixed stream on it (D467).
    pub(crate) fn instance(&self, direction: Direction, guid: &Guid) -> Option<u32> {
        self.endpoints.iter().find(|e| e.direction == direction && e.guid == *guid).and_then(|e| e.instance)
    }

    /// Apply one start's or one pump's records. At start (`notify` false)
    /// changes bump the generation but queue nothing. True when a
    /// notification or a stream record was queued.
    pub(crate) fn apply(&mut self, records: Vec<AudioEvent>, notify: bool) -> bool {
        let before = [self.default_guid(Direction::Playback), self.default_guid(Direction::Recording)];
        let mut queued = false;
        for r in records {
            match r {
                AudioEvent::Added(d) => {
                    let direction = d.direction;
                    if let Some(guid) = self.add(d) {
                        queued |= self.changed(notify, direction, Change::Added(guid));
                    }
                }
                AudioEvent::Removed { instance, direction } => {
                    if let Some(guid) = self.remove(direction, instance) {
                        queued |= self.changed(notify, direction, Change::Removed(guid));
                    }
                }
                AudioEvent::FormatChanged { instance, direction, format: Some(format) } => {
                    let e =
                        self.endpoints.iter_mut().find(|e| e.direction == direction && e.instance == Some(instance));
                    if let Some(e) = e {
                        e.sdl_format = format;
                        let guid = e.guid;
                        queued |= self.changed(notify, direction, Change::FormatChanged(guid, format));
                    }
                }
                // The device went before its format could be read: its
                // removal follows.
                AudioEvent::FormatChanged { format: None, .. } => {}
                AudioEvent::DefaultChanged { direction, name } => self.default_names[index(direction)] = name,
                AudioEvent::StreamDeviceLost { key, direction } => {
                    queued |= self.stream(StreamEvent::DeviceLost { key, direction });
                }
                AudioEvent::StreamFormatChanged { key, direction } => {
                    queued |= self.stream(StreamEvent::FormatChanged { key, direction });
                }
            }
        }
        for (direction, before) in [Direction::Playback, Direction::Recording].into_iter().zip(before) {
            let now = self.resolve_default(direction);
            if now != before {
                queued |= self.changed(notify, direction, Change::DefaultChanged(now));
                if notify {
                    queued |= self.stream(StreamEvent::DefaultChanged { direction });
                }
            }
        }
        queued
    }

    /// A device arrives: the endpoint it is, made active. `None` when its
    /// instance is already active (listed at start and announced too).
    fn add(&mut self, d: AudioDevice) -> Option<Guid> {
        if self.endpoints.iter().any(|e| e.instance == Some(d.instance)) {
            return None;
        }
        let taken = |o: u32| {
            self.endpoints.iter().any(|e| {
                e.direction == d.direction && e.name == d.name && e.state == State::Active && e.occurrence == o
            })
        };
        let occurrence = (0..).find(|o| !taken(*o)).unwrap_or(u32::MAX);
        let guid = endpoint_guid(d.direction, &d.name, occurrence);
        match self.endpoints.iter_mut().find(|e| e.guid == guid) {
            Some(e) => {
                e.state = State::Active;
                e.instance = Some(d.instance);
                e.sdl_format = d.format;
            }
            None => self.endpoints.push(Endpoint {
                guid,
                direction: d.direction,
                name: d.name,
                occurrence,
                state: State::Active,
                default: false,
                sdl_format: d.format,
                instance: Some(d.instance),
            }),
        }
        Some(guid)
    }

    /// A device goes: its endpoint, now absent.
    fn remove(&mut self, direction: Direction, instance: u32) -> Option<Guid> {
        let e = self.endpoints.iter_mut().find(|e| e.direction == direction && e.instance == Some(instance))?;
        e.state = State::Absent;
        e.instance = None;
        Some(e.guid)
    }

    fn default_guid(&self, direction: Direction) -> Option<Guid> {
        self.endpoints.iter().find(|e| e.direction == direction && e.default).map(|e| e.guid)
    }

    /// Point the default flags of `direction` at the active endpoint named
    /// as SDL's default, the lowest occurrence among same-named ones.
    fn resolve_default(&mut self, direction: Direction) -> Option<Guid> {
        let name = self.default_names[index(direction)].clone();
        let chosen = name.and_then(|n| {
            self.endpoints
                .iter()
                .filter(|e| e.direction == direction && e.state == State::Active && e.name == n)
                .min_by_key(|e| e.occurrence)
                .map(|e| e.guid)
        });
        for e in self.endpoints.iter_mut().filter(|e| e.direction == direction) {
            e.default = Some(e.guid) == chosen;
        }
        chosen
    }

    /// A table change: a new generation, and a notification unless at start.
    fn changed(&mut self, notify: bool, direction: Direction, change: Change) -> bool {
        self.generation += 1;
        if !notify {
            return false;
        }
        if self.queue.len() >= MAX_NOTIFICATIONS {
            self.queue.pop_front();
            self.lost = true;
        }
        self.queue.push_back(Notification { generation: self.generation, direction, change });
        true
    }

    fn stream(&mut self, e: StreamEvent) -> bool {
        if self.streams.len() >= MAX_STREAM_EVENTS {
            self.streams.pop_front();
            self.streams_lost = true;
        }
        self.streams.push_back(e);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|v| format!("{v:02x}")).collect()
    }

    #[test]
    fn sha1_matches_the_published_vectors() {
        // FIPS 180 / RFC 3174 test vectors.
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            hex(&sha1(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        assert_eq!(hex(&sha1(&vec![b'a'; 1_000_000])), "34aa973cd4c4daa4f61eeb2bdbad27316534016f");
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        // The padding's edges (values from coreutils' sha1sum).
        for (n, want) in [
            (55, "c1c8bbdc22796e28c0e15163d20899b65621d65a"),
            (56, "c2db330f6083854c99d4b5bfb6e8f29f201be699"),
            (63, "03f09f5b158a7a8cdad920bddc29b81c18a551f5"),
            (64, "0098ba824b5c16427bd7a1122a5a442a25ec644d"),
            (119, "ee971065aaa017e0632a8ca6c77bb3bf8b1dfc56"),
        ] {
            assert_eq!(hex(&sha1(&vec![b'a'; n])), want, "{n} bytes");
        }
    }

    #[test]
    fn uuid_v5_matches_rfc_9562() {
        // RFC 9562 appendix A.4: the DNS namespace and "www.example.com".
        let dns = [0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8];
        let u = uuid_v5(&dns, b"www.example.com");
        let g = Guid::from_uuid(u);
        assert_eq!(g.to_string(), "2ed6657d-e927-568b-95e1-2665a8aea6a2");
        assert_eq!((g.data1, g.data2, g.data3), (0x2ed6_657d, 0xe927, 0x568b));
        assert_eq!(g.data4, [0x95, 0xe1, 0x26, 0x65, 0xa8, 0xae, 0xa6, 0xa2]);
        assert_eq!(&g.to_bytes()[..8], &[0x7d, 0x65, 0xd6, 0x2e, 0x27, 0xe9, 0x8b, 0x56], "Windows' memory layout");
        assert_eq!(Guid::from_uuid(ENDPOINT_NAMESPACE).to_string(), "34187a81-641e-4a37-8855-b14b89202ce0");
    }

    #[test]
    fn the_canonical_name_and_guid_are_fixed() {
        assert_eq!(canonical_name(Direction::Playback, "Speakers", 1), b"playback\0Speakers\x001");
        assert_eq!(canonical_name(Direction::Recording, "Mic", 10), b"recording\0Mic\x0010");
        let g = endpoint_guid(Direction::Playback, "minwine test sink", 0);
        assert_eq!(g, endpoint_guid(Direction::Playback, "minwine test sink", 0), "deterministic");
        assert_ne!(g, endpoint_guid(Direction::Recording, "minwine test sink", 0), "the direction counts");
        assert_ne!(g, endpoint_guid(Direction::Playback, "minwine test sink", 1), "the occurrence counts");
        assert_eq!(g.data3 >> 12, 5, "version 5");
        assert_eq!(g.data4[0] >> 6, 0b10, "RFC variant");
        // Pinned: a change to the encoding or the namespace breaks it.
        assert_eq!(g, Guid::from_uuid(uuid_v5(&ENDPOINT_NAMESPACE, b"playback\0minwine test sink\x000")));
    }

    fn fmt(freq: u32) -> DeviceFormat {
        DeviceFormat { sdl_format: 0x8010, format: Some(SampleFormat::S16), channels: 2, freq, sample_frames: 1024 }
    }

    fn dev(instance: u32, direction: Direction, name: &str) -> AudioDevice {
        AudioDevice { instance, direction, name: name.into(), format: fmt(44100) }
    }

    fn started() -> Shared {
        let mut s = Shared::default();
        let queued = s.apply(
            vec![
                AudioEvent::Added(dev(2, Direction::Playback, "sink")),
                AudioEvent::Added(dev(3, Direction::Playback, "twin")),
                AudioEvent::Added(dev(5, Direction::Playback, "twin")),
                AudioEvent::Added(dev(4, Direction::Recording, "mic")),
                AudioEvent::DefaultChanged { direction: Direction::Playback, name: Some("sink".into()) },
                AudioEvent::DefaultChanged { direction: Direction::Recording, name: Some("mic".into()) },
            ],
            false,
        );
        assert!(!queued, "the start queues nothing");
        s
    }

    fn guid(s: &Shared, instance: u32) -> Guid {
        s.endpoints.iter().find(|e| e.instance == Some(instance)).unwrap().guid
    }

    #[test]
    fn the_table_at_start_with_occurrences_and_defaults() {
        let s = started();
        let snap = s.snapshot();
        assert_eq!(snap.generation, 6, "four endpoints and two defaults");
        assert_eq!(snap.endpoints.len(), 4);
        let twins: Vec<_> = snap.endpoints.iter().filter(|e| e.name == "twin").collect();
        assert_eq!((twins[0].occurrence, twins[1].occurrence), (0, 1));
        assert_eq!(twins[0].instance, Some(3), "instance-id order");
        assert_ne!(twins[0].guid, twins[1].guid);
        assert_eq!(twins[1].guid, endpoint_guid(Direction::Playback, "twin", 1));
        let sink = &snap.endpoints[0];
        assert!(sink.default && sink.state == State::Active);
        assert_eq!(sink.sdl_format.freq, 44100);
        assert_eq!(snap.endpoints.iter().filter(|e| e.default).count(), 2, "one per direction");
        assert_eq!(s.instance(Direction::Playback, &sink.guid), Some(2));
        assert_eq!(s.instance(Direction::Recording, &sink.guid), None, "the direction counts");
        assert!(Shared::default().snapshot().endpoints.is_empty());
    }

    #[test]
    fn removal_absence_and_a_replug_keep_the_guid() {
        let mut s = started();
        let sink = guid(&s, 2);
        let g0 = s.generation;
        assert!(s.apply(vec![AudioEvent::Removed { instance: 2, direction: Direction::Playback }], true));
        let d = s.drain();
        assert!(!d.lost);
        assert_eq!(
            d.notifications,
            [
                Notification { generation: g0 + 1, direction: Direction::Playback, change: Change::Removed(sink) },
                Notification {
                    generation: g0 + 2,
                    direction: Direction::Playback,
                    change: Change::DefaultChanged(None)
                },
            ],
            "the default's name now means no active endpoint"
        );
        let e = s.snapshot().endpoints.into_iter().find(|e| e.guid == sink).unwrap();
        assert_eq!((e.state, e.default, e.instance), (State::Absent, false, None), "absent, kept");
        assert_eq!(s.instance(Direction::Playback, &sink), None);
        // A stale removal changes nothing.
        assert!(!s.apply(vec![AudioEvent::Removed { instance: 2, direction: Direction::Playback }], true));
        assert_eq!(s.generation, g0 + 2);
        // It comes back with a new instance id: the same endpoint, default again.
        let mut back = dev(9, Direction::Playback, "sink");
        back.format = fmt(48000);
        assert!(s.apply(vec![AudioEvent::Added(back)], true));
        let d = s.drain().notifications;
        assert_eq!(d[0].change, Change::Added(sink));
        assert_eq!(d[1].change, Change::DefaultChanged(Some(sink)));
        assert_eq!(d[1].generation, g0 + 4);
        let snap = s.snapshot();
        assert_eq!(snap.endpoints.len(), 4, "no new record");
        assert_eq!(snap.endpoints[0].sdl_format.freq, 48000);
        assert_eq!(s.instance(Direction::Playback, &sink), Some(9));
        // A device announced although listed at start is not added twice.
        assert!(!s.apply(vec![AudioEvent::Added(dev(9, Direction::Playback, "sink"))], true));
    }

    #[test]
    fn same_named_devices_take_the_lowest_free_occurrence() {
        let mut s = started();
        let (t0, t1) = (guid(&s, 3), guid(&s, 5));
        // The first twin goes; the next twin to arrive takes occurrence 0,
        // never the second twin's.
        s.apply(vec![AudioEvent::Removed { instance: 3, direction: Direction::Playback }], true);
        s.apply(vec![AudioEvent::Added(dev(7, Direction::Playback, "twin"))], true);
        assert_eq!(guid(&s, 7), t0);
        assert_eq!(guid(&s, 5), t1);
        // A third twin is a new endpoint, occurrence 2.
        s.apply(vec![AudioEvent::Added(dev(8, Direction::Playback, "twin"))], true);
        assert_eq!(guid(&s, 8), endpoint_guid(Direction::Playback, "twin", 2));
        assert_eq!(s.snapshot().endpoints.len(), 5);
        // Same name, other direction: its own occurrences.
        s.apply(vec![AudioEvent::Added(dev(10, Direction::Recording, "twin"))], true);
        assert_eq!(guid(&s, 10), endpoint_guid(Direction::Recording, "twin", 0));
    }

    #[test]
    fn default_changes_resolve_by_name_to_the_lowest_occurrence() {
        let mut s = started();
        let set = |name: Option<&str>| AudioEvent::DefaultChanged {
            direction: Direction::Playback,
            name: name.map(str::to_string),
        };
        assert!(s.apply(vec![set(Some("twin"))], true));
        let n = s.drain().notifications;
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].change, Change::DefaultChanged(Some(guid(&s, 3))), "occurrence 0 of two");
        assert_eq!(n[0].generation, s.generation);
        // The same name again: nothing.
        assert!(!s.apply(vec![set(Some("twin"))], true));
        // Occurrence 0 goes: the name now means occurrence 1.
        s.apply(vec![AudioEvent::Removed { instance: 3, direction: Direction::Playback }], true);
        let n = s.drain().notifications;
        assert_eq!(n[1].change, Change::DefaultChanged(Some(guid(&s, 5))));
        // A name SDL lists nothing for, then none: both are "no default".
        assert!(s.apply(vec![set(Some("elsewhere"))], true));
        assert_eq!(s.drain().notifications[0].change, Change::DefaultChanged(None));
        assert!(!s.apply(vec![set(None)], true), "still none");
        // Two moves in one pump: one notification, the last.
        s.apply(vec![set(Some("sink")), set(Some("twin"))], true);
        let n = s.drain().notifications;
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].change, Change::DefaultChanged(Some(guid(&s, 5))));
        let snap = s.snapshot();
        assert_eq!(snap.endpoints.iter().filter(|e| e.default && e.direction == Direction::Playback).count(), 1);
    }

    #[test]
    fn a_format_change_updates_sdl_s_choice() {
        let mut s = started();
        let g0 = s.generation;
        let f = fmt(48000);
        assert!(s.apply(
            vec![AudioEvent::FormatChanged { instance: 4, direction: Direction::Recording, format: Some(f) }],
            true
        ));
        let mic = guid(&s, 4);
        assert_eq!(
            s.drain().notifications,
            [Notification {
                generation: g0 + 1,
                direction: Direction::Recording,
                change: Change::FormatChanged(mic, f)
            }]
        );
        assert_eq!(s.snapshot().endpoints.iter().find(|e| e.guid == mic).unwrap().sdl_format, f);
        // Unreadable (the device went) or unknown: nothing.
        assert!(!s.apply(
            vec![
                AudioEvent::FormatChanged { instance: 4, direction: Direction::Recording, format: None },
                AudioEvent::FormatChanged { instance: 99, direction: Direction::Recording, format: Some(f) },
            ],
            true
        ));
        assert_eq!(s.generation, g0 + 1);
    }

    #[test]
    fn the_queue_drops_the_oldest_and_reports_lost() {
        let mut s = started();
        for i in 0..(MAX_NOTIFICATIONS as u32 + 3) {
            let f = fmt(1000 + i);
            s.apply(
                vec![AudioEvent::FormatChanged { instance: 2, direction: Direction::Playback, format: Some(f) }],
                true,
            );
        }
        let last = s.generation;
        let d = s.drain();
        assert!(d.lost);
        assert_eq!(d.notifications.len(), MAX_NOTIFICATIONS);
        assert_eq!(d.notifications.first().unwrap().generation, last - MAX_NOTIFICATIONS as u64 + 1, "oldest dropped");
        assert_eq!(d.notifications.last().unwrap().generation, last);
        assert_eq!(s.drain(), Drained::default(), "the flag clears with the drain");
    }

    #[test]
    fn a_net_default_change_is_a_stream_record_too() {
        let mut s = started();
        assert_eq!(s.drain_streams(), (false, vec![]), "the start queues no stream record");
        let set = |name: &str| AudioEvent::DefaultChanged { direction: Direction::Playback, name: Some(name.into()) };
        assert!(s.apply(vec![set("twin")], true));
        assert_eq!(s.drain_streams(), (false, vec![StreamEvent::DefaultChanged { direction: Direction::Playback }]));
        // The same default again, or a move and back in one pump: none.
        s.apply(vec![set("twin")], true);
        s.apply(vec![set("sink"), set("twin")], true);
        assert_eq!(s.drain_streams(), (false, vec![]));
    }

    #[test]
    fn stream_records_are_kept_apart() {
        let mut s = started();
        let g0 = s.generation;
        assert!(s.apply(
            vec![
                AudioEvent::StreamDeviceLost { key: 40, direction: Direction::Playback },
                AudioEvent::Removed { instance: 5, direction: Direction::Playback },
                AudioEvent::StreamFormatChanged { key: 41, direction: Direction::Playback },
            ],
            true
        ));
        assert_eq!(s.generation, g0 + 1, "stream records change no endpoint");
        assert_eq!(s.drain().notifications.len(), 1);
        assert_eq!(
            s.drain_streams(),
            (
                false,
                vec![
                    StreamEvent::DeviceLost { key: 40, direction: Direction::Playback },
                    StreamEvent::FormatChanged { key: 41, direction: Direction::Playback },
                ]
            )
        );
        for k in 0..(MAX_STREAM_EVENTS as u32 + 1) {
            s.apply(vec![AudioEvent::StreamFormatChanged { key: k, direction: Direction::Recording }], true);
        }
        let (lost, records) = s.drain_streams();
        assert!(lost);
        assert_eq!(records.len(), MAX_STREAM_EVENTS);
        assert_eq!(records[0], StreamEvent::FormatChanged { key: 1, direction: Direction::Recording });
    }
}
