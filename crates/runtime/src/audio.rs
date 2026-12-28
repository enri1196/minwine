//! Window-bridge operation 114, AUDIO (M9 Task 31, D469 as amended by
//! D475): the guest audio DLLs' private `audio-service-bridge` to the
//! audio service (D467, D468) over PipeWire (D1420). Like GAMEPAD (112) and
//! DINPUT (113) it gives the calling thread no message queue.
//!
//! **The process's state** ([`AudioState`]) is made at the first call: the
//! stream table (`platform::audio::stream::StreamTable`, at most 64
//! streams), each stream's event and relay watch, the NOTIFY event and the
//! process's queue of endpoint notifications. The platform's audio part
//! starts at the first START, ENDPOINTS, NOTIFICATIONS, NOTIFY, FORMAT or
//! OPEN (D475 item 3); a failed start is logged once as
//! `restriction audio-unavailable: <error>` (D472 item 3). A connection that
//! breaks later is logged the same way, by the next call (D1420).
//!
//! **Threads** (D467's table):
//! - a guest thread in the operation: every selector, its guest copies (one
//!   per selector, D468) and the stream's backend calls, under the stream's
//!   own lock (`platform`);
//! - the reactor thread: the relay ([`Relay`]), a background watch (D298)
//!   on each stream's eventfd that runs the stream's wake handler and
//!   signals its event;
//! - the original main thread: the audio waker ([`AudioState::wake`]), after
//!   a pump that queued records, with no lock held. It applies the stream
//!   records (only the table's slot lock, never the backend) and signals the events
//!   of the streams they changed and the NOTIFY event.
//!
//! **Locks.** `inner` (events and watch keys) is a leaf: it is held only to
//! read or change those, never across a backend call, a guest copy or a
//! signal. `notes` (the notification queue) is held across its own guest
//! copy, so a record leaves the queue only once it was copied; nothing else
//! takes it.
//!
//! **Answers** (D475): the value's low 32 bits are the NTSTATUS; START_STREAM,
//! STOP_STREAM, WRITE, READ, ENDPOINTS, NOTIFICATIONS and FORMAT put a count
//! or a flag in the high 32 bits. The Win32 error is always 0.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_layer::pending::{Executor, Readable};
use nt_layer::sync::SyncBackend;
use nt_types::NtStatus;
use nt_types::abi::Plain;
use nt_types::window::audio::{
    self as sel, EndpointRecord, EndpointsHeader, NotificationRecord, OpenRecord, StatusRecord,
};
use platform::audio::format::{FormatError, FormatTag, WaveFormat};
use platform::audio::stream::{
    DataError, Endpoint, OpenRequest, Opened, StreamBackend, StreamError, StreamId, StreamState, StreamStatus,
    StreamTable,
};
use platform::audio::{Change, DeviceFormat, Direction, Guid, Notification, State};
use platform::service::{Client, Command};
use sys::audio::AudioStream;
use sys::uring::Holder;

use crate::{
    Runtime,
    dispatch::{blocked, lock},
    vm::Host,
};

type R = std::result::Result<u64, u32>;

/// What a stream's or the NOTIFY event's signal does: `NtSetEvent` on the
/// event object the guest named (the object is kept, not the handle,
/// D469).
pub(crate) type Signal = Arc<dyn Fn() + Send + Sync>;

/// A selector's answer: `Ok` carries the high half (the status is
/// success), `Err` the whole value.
type Answer = Result<u64, u64>;

fn fail(s: NtStatus) -> u64 {
    u64::from(s.to_raw())
}

fn fail_with(s: NtStatus, high: u32) -> u64 {
    u64::from(s.to_raw()) | u64::from(high) << 32
}

/// How the process's streams are opened and watched: over PipeWire in
/// production, over a mock backend in tests.
pub(crate) trait Streams: StreamBackend + Sized {
    fn open(table: &StreamTable<Self>, client: &Client, request: &OpenRequest) -> Result<Opened, StreamError>;
    /// The stream's eventfd, for the relay's watch.
    fn wake_fd(table: &StreamTable<Self>, id: StreamId) -> Result<Holder, StreamError>;
}

impl Streams for AudioStream {
    fn open(table: &StreamTable<Self>, client: &Client, request: &OpenRequest) -> Result<Opened, StreamError> {
        table.open(client, request)
    }
    fn wake_fd(table: &StreamTable<Self>, id: StreamId) -> Result<Holder, StreamError> {
        table.wake_fd(id).map(|fd| Arc::new(fd) as Holder)
    }
}

/// What a selector needs from the runtime.
pub(crate) struct Env<'a> {
    pub mem: &'a dyn GuestMemory,
    /// The started audio part's client; `None` when it could not start.
    pub client: Option<&'a Client>,
    /// An event handle (EVENT_MODIFY_STATE) as its signal, or the status
    /// `NtSetEvent` would give.
    pub event: &'a dyn Fn(u64) -> Result<Signal, NtStatus>,
    /// A `CLOCK_MONOTONIC` ns time as the performance counter's value.
    pub qpc: &'a dyn Fn(u64) -> u64,
    pub log: &'a dyn Fn(&str),
}

/// A stream's runtime side.
struct Meta {
    /// Given at OPEN, replaced or cleared by EVENT (D478).
    signal: Option<Signal>,
    /// The relay's watch key.
    watch: Option<u64>,
}

#[derive(Default)]
struct Inner {
    /// By raw stream id.
    streams: HashMap<u64, Meta>,
    notify: Option<Signal>,
}

/// The process's endpoint notifications, moved from the platform's queue
/// (D475 item 6).
#[derive(Default)]
struct Notes {
    queue: VecDeque<Notification>,
    lost: bool,
}

/// The process's audio state (see the module docs).
pub(crate) struct AudioState<B: StreamBackend = AudioStream> {
    table: StreamTable<B>,
    executor: Option<Arc<dyn Executor>>,
    inner: Mutex<Inner>,
    notes: Mutex<Notes>,
    /// Why the connection to PipeWire broke, and whether that was logged.
    server_lost: OnceLock<String>,
    server_lost_logged: AtomicBool,
    me: Weak<Self>,
}

/// The relay (D469, D475 item 7): the reactor's background watch on one
/// stream's eventfd.
struct Relay<B: StreamBackend> {
    state: Weak<AudioState<B>>,
    id: StreamId,
}

impl<B: Streams> Readable for Relay<B> {
    fn readable(&self) -> bool {
        let Some(state) = self.state.upgrade() else { return false };
        match state.table.on_wake(self.id) {
            Ok(outcome) => {
                if outcome.signal {
                    state.signal(self.id);
                }
                true
            }
            // Closed: the watch ends (a wake already being handled).
            Err(StreamError::BadId) => false,
            // The eventfd was drained before the backend refused: keep watching.
            Err(_) => true,
        }
    }
}

fn direction(v: u64) -> Result<Direction, u64> {
    match v {
        0 => Ok(Direction::Playback),
        1 => Ok(Direction::Recording),
        _ => Err(fail(NtStatus::INVALID_PARAMETER)),
    }
}

fn direction_code(d: Direction) -> u32 {
    match d {
        Direction::Playback => 0,
        Direction::Recording => 1,
    }
}

/// FORMAT's and OPEN's `[tag, bits, valid bits, channels, rate, mask]`.
fn wave_format(a: &[u64]) -> Result<WaveFormat, u64> {
    let bad = || fail(NtStatus::INVALID_PARAMETER);
    let tag = match a[0] {
        sel::TAG_PCM => FormatTag::Pcm,
        sel::TAG_FLOAT => FormatTag::Float,
        _ => return Err(fail_with(NtStatus::NOT_SUPPORTED, sel::REASON_ENCODING)),
    };
    let channel_mask = match a[5] {
        sel::NO_MASK => None,
        m => Some(u32::try_from(m).map_err(|_| bad())?),
    };
    Ok(WaveFormat {
        tag,
        bits_per_sample: u16::try_from(a[1]).map_err(|_| bad())?,
        valid_bits: u16::try_from(a[2]).map_err(|_| bad())?,
        channels: u16::try_from(a[3]).map_err(|_| bad())?,
        rate: u32::try_from(a[4]).map_err(|_| bad())?,
        channel_mask,
    })
}

fn reason(e: &FormatError) -> u32 {
    match e {
        FormatError::Encoding { .. } => sel::REASON_ENCODING,
        FormatError::Channels(_) => sel::REASON_CHANNELS,
        FormatError::Rate(_) => sel::REASON_RATE,
        FormatError::MaskTooFew { .. } => sel::REASON_MASK_TOO_FEW,
        FormatError::Speaker { .. } => sel::REASON_SPEAKER,
        FormatError::SamePlace { .. } => sel::REASON_SAME_PLACE,
    }
}

/// `guid*`: 0 for the default endpoint. The program's `GUID`, read whole
/// (`nt_types::abi::Guid`, Windows' layout), as platform's.
fn endpoint(mem: &dyn GuestMemory, at: u64) -> Result<Endpoint, u64> {
    if at == 0 {
        return Ok(Endpoint::Default);
    }
    let g = mem.read_pod(GuestPtr::<nt_types::abi::Guid>::new(at)).map_err(|_| fail(NtStatus::ACCESS_VIOLATION))?;
    Ok(Endpoint::Fixed(Guid { data1: g.data1, data2: g.data2, data3: g.data3, data4: g.data4 }))
}

fn stream_id(v: u64) -> Result<StreamId, u64> {
    StreamId::from_raw(v).ok_or(fail(NtStatus::INVALID_HANDLE))
}

/// A platform GUID as the records hold it (Windows' layout).
fn record_guid(g: &Guid) -> nt_types::abi::Guid {
    nt_types::abi::Guid::from_bytes(g.to_bytes())
}

/// A device format as the records hold it (0: a sample format of its own).
fn record_format(f: &DeviceFormat) -> sel::DeviceFormat {
    let sample_format = f.format.map_or(0, |s| s.code());
    sel::DeviceFormat { sample_format, channels: f.channels, rate: f.freq, buffer_frames: f.sample_frames }
}

/// One endpoint record (D475 item 5, D709).
fn endpoint_record(e: &platform::audio::Endpoint) -> EndpointRecord {
    let units: Vec<u16> = e.name.encode_utf16().collect();
    let mut r = EndpointRecord {
        guid: record_guid(&e.guid),
        direction: direction_code(e.direction),
        state: u32::from(e.state == State::Absent),
        default: u32::from(e.default),
        name_len: units.len() as u32,
        format: record_format(&e.device_format),
        ..EndpointRecord::ZERO
    };
    // At most 255 units and the NUL, never half a surrogate pair.
    let mut n = units.len().min(sel::NAME_UNITS - 1);
    if n < units.len() && (0xDC00..0xE000).contains(&units[n]) {
        n -= 1;
    }
    r.name[..n].copy_from_slice(&units[..n]);
    r
}

/// One notification record (D475 item 6, D709).
fn notification_record(n: &Notification) -> NotificationRecord {
    let (kind, guid, format) = match &n.change {
        Change::Added(g) => (sel::KIND_ADDED, Some(*g), None),
        Change::Removed(g) => (sel::KIND_REMOVED, Some(*g), None),
        Change::DefaultChanged(g) => (sel::KIND_DEFAULT_CHANGED, *g, None),
        Change::FormatChanged(g, f) => (sel::KIND_FORMAT_CHANGED, Some(*g), Some(*f)),
    };
    NotificationRecord {
        generation: n.generation,
        direction: direction_code(n.direction),
        kind,
        guid: guid.as_ref().map(record_guid).unwrap_or_default(),
        format: format.as_ref().map(record_format).unwrap_or_default(),
    }
}

/// OPEN's record (D709).
fn open_record(id: u64, capacity: u32, min: u32, max: u32) -> OpenRecord {
    OpenRecord { id, capacity, min, max, _reserved: 0 }
}

/// STATUS's record (D709).
fn status_record(s: &StreamStatus, qpc: &dyn Fn(u64) -> u64) -> StatusRecord {
    StatusRecord {
        direction: direction_code(s.direction),
        state: match s.state {
            StreamState::Stopped => 0,
            StreamState::Running => 1,
            StreamState::Invalidated => 2,
        },
        epoch: s.epoch,
        capacity: s.capacity,
        padding: s.padding,
        written: s.written,
        consumed: s.consumed,
        delivered: s.delivered,
        captured: s.captured,
        device_buffer_frames: s.device_buffer_frames,
        flags: if s.device_format.is_some() { sel::STATUS_FORMAT_KNOWN } else { 0 },
        format: s.device_format.as_ref().map(record_format).unwrap_or_default(),
        // No callback yet: 0 stays 0 (D475 item 9).
        last_callback: if s.last_callback_ns == 0 { 0 } else { qpc(s.last_callback_ns) },
        query_time: qpc(s.query_ns),
        underflows: s.underflows,
        silent_frames: s.silent_frames,
        overflows: s.overflows,
        discontinuities: s.discontinuities,
        reroutes: s.reroutes,
    }
}

impl<B: Streams> AudioState<B> {
    pub(crate) fn new(executor: Option<Arc<dyn Executor>>) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            table: StreamTable::new(),
            executor,
            inner: Mutex::default(),
            notes: Mutex::default(),
            server_lost: OnceLock::new(),
            server_lost_logged: AtomicBool::new(false),
            me: me.clone(),
        })
    }

    /// Operation 114's value for `a` (D475 item 1).
    pub(crate) fn call(&self, a: &[u64; 12], env: &Env) -> u64 {
        if let Some(e) = self.server_lost.get()
            && !self.server_lost_logged.swap(true, Ordering::Relaxed)
        {
            (env.log)(&format!("restriction {}: {e}", platform::audio::UNAVAILABLE));
        }
        let r = match a[0] {
            sel::START => match env.client {
                Some(_) => Ok(0),
                None => Err(fail(NtStatus::DEVICE_NOT_CONNECTED)),
            },
            sel::ENDPOINTS => self.endpoints(a, env),
            sel::NOTIFICATIONS => self.notifications(a, env),
            sel::NOTIFY => self.set_notify(a[1], env),
            sel::FORMAT => self.format(a, env),
            sel::OPEN => self.open(a, env),
            sel::CLOSE => stream_id(a[1]).and_then(|id| self.close(id).map(|()| 0).map_err(|e| self.status(&e, env))),
            sel::START_STREAM => stream_id(a[1])
                .and_then(|id| self.table.start(id).map(|c| u64::from(c) << 32).map_err(|e| self.status(&e, env))),
            sel::STOP_STREAM => stream_id(a[1])
                .and_then(|id| self.table.stop(id).map(|c| u64::from(c) << 32).map_err(|e| self.status(&e, env))),
            sel::RESET => {
                stream_id(a[1]).and_then(|id| self.table.reset(id).map(|()| 0).map_err(|e| self.status(&e, env)))
            }
            sel::WRITE => self.write(a, env),
            sel::READ => self.read(a, env),
            sel::STATUS => self.stream_status(a, env),
            sel::GAIN => self.gain(a, env),
            sel::EVENT => self.set_event(a, env),
            _ => Err(fail(NtStatus::NOT_IMPLEMENTED)),
        };
        r.unwrap_or_else(|v| v)
    }

    /// A stream error as its status (D475 item 2).
    fn status(&self, e: &StreamError, env: &Env) -> u64 {
        fail(match e {
            StreamError::BadId => NtStatus::INVALID_HANDLE,
            StreamError::TooMany => NtStatus::INSUFFICIENT_RESOURCES,
            StreamError::WrongDirection => NtStatus::INVALID_DEVICE_REQUEST,
            StreamError::Invalidated => NtStatus::DEVICE_REMOVED,
            StreamError::NotStopped => NtStatus::INVALID_DEVICE_STATE,
            StreamError::NoEndpoint => NtStatus::NO_SUCH_DEVICE,
            StreamError::Format(f) => return fail_with(NtStatus::NOT_SUPPORTED, reason(f)),
            StreamError::Capacity { .. } => NtStatus::INVALID_BUFFER_SIZE,
            StreamError::WouldOverflow { padding, .. } => return fail_with(NtStatus::BUFFER_TOO_SMALL, *padding),
            StreamError::BadGain => NtStatus::INVALID_PARAMETER,
            StreamError::NoMemory => NtStatus::NO_MEMORY,
            StreamError::Backend(m) => {
                (env.log)(&format!("audio: PipeWire: {m}"));
                NtStatus::IO_DEVICE_ERROR
            }
        })
    }

    fn data_status<E>(&self, e: &DataError<E>, env: &Env) -> u64 {
        match e {
            DataError::Stream(e) => self.status(e, env),
            DataError::Copy(_) => fail(NtStatus::ACCESS_VIOLATION),
        }
    }

    /// Signal stream `id`'s event, if it has one (no lock held across it).
    fn signal(&self, id: StreamId) {
        let s = lock(&self.inner).streams.get(&id.to_raw()).and_then(|m| m.signal.clone());
        if let Some(s) = s {
            s();
        }
    }

    /// The audio waker (D474 item 5, D475 item 6), on the owner thread with
    /// no lock held: apply the stream records, signal the events of the
    /// streams they changed, and the NOTIFY event when a notification
    /// waits.
    pub(crate) fn wake(&self, client: &Client) {
        // The log needs a guest thread: the next call writes it.
        if let Some(e) = client.take_audio_server_lost() {
            let _ = self.server_lost.set(e);
        }
        for n in self.table.apply_events(client) {
            self.signal(n.id);
        }
        if client.audio_notifications_pending() {
            let s = lock(&self.inner).notify.clone();
            if let Some(s) = s {
                s();
            }
        }
    }

    /// `[out*, first, count]`.
    fn endpoints(&self, a: &[u64; 12], env: &Env) -> Answer {
        let snapshot = env.client.map(Client::audio_endpoints).unwrap_or_default();
        let first = usize::try_from(a[2]).unwrap_or(usize::MAX);
        let count = usize::try_from(a[3]).unwrap_or(usize::MAX).min(sel::MAX_RECORDS);
        let page: Vec<_> = snapshot.endpoints.iter().skip(first).take(count).collect();
        let header = EndpointsHeader {
            generation: snapshot.generation,
            total: snapshot.endpoints.len() as u32,
            written: page.len() as u32,
        };
        let mut b = vec![0u8; sel::ENDPOINTS_HEADER + page.len() * sel::ENDPOINT_SIZE];
        header.write_to(&mut b);
        for (i, e) in page.iter().enumerate() {
            endpoint_record(e).write_to(&mut b[sel::ENDPOINTS_HEADER + i * sel::ENDPOINT_SIZE..]);
        }
        env.mem.write(a[1], &b).map_err(|_| fail(NtStatus::ACCESS_VIOLATION))?;
        Ok((page.len() as u64) << 32)
    }

    /// `[out*, count]` (D475 item 6).
    fn notifications(&self, a: &[u64; 12], env: &Env) -> Answer {
        let count = usize::try_from(a[2]).unwrap_or(usize::MAX).min(sel::MAX_RECORDS);
        let mut notes = lock(&self.notes);
        if let Some(c) = env.client {
            let drained = c.drain_audio_notifications();
            notes.lost |= drained.lost;
            for n in drained.notifications {
                if notes.queue.len() >= sel::MAX_RECORDS {
                    notes.queue.pop_front();
                    notes.lost = true;
                }
                notes.queue.push_back(n);
            }
        }
        let n = count.min(notes.queue.len());
        if n > 0 {
            let mut b = vec![0u8; n * sel::NOTIFICATION_SIZE];
            for (i, r) in notes.queue.iter().take(n).enumerate() {
                notification_record(r).write_to(&mut b[i * sel::NOTIFICATION_SIZE..]);
            }
            env.mem.write(a[1], &b).map_err(|_| fail(NtStatus::ACCESS_VIOLATION))?;
            notes.queue.drain(..n);
        }
        let lost = std::mem::take(&mut notes.lost);
        Ok((n as u64) << 32 | if lost { sel::LOST } else { 0 })
    }

    /// `[event handle]`: 0 clears.
    fn set_notify(&self, handle: u64, env: &Env) -> Answer {
        let signal = match handle {
            0 => None,
            h => Some((env.event)(h).map_err(fail)?),
        };
        lock(&self.inner).notify = signal;
        Ok(0)
    }

    /// `[id, event handle]` (D478): the event stream `id`'s relay and the
    /// audio waker signal from now on; 0 clears it. A stale id answers
    /// before the handle is looked at, a refused handle changes nothing, and
    /// every stream state is allowed. Only `inner` is taken (never the
    /// stream's lock or the backend); a wake already past its read of `inner` may
    /// still signal the previous event once.
    fn set_event(&self, a: &[u64; 12], env: &Env) -> Answer {
        let raw = stream_id(a[1])?.to_raw();
        let stale = || fail(NtStatus::INVALID_HANDLE);
        if !lock(&self.inner).streams.contains_key(&raw) {
            return Err(stale());
        }
        let signal = match a[2] {
            0 => None,
            h => Some((env.event)(h).map_err(fail)?),
        };
        // A CLOSE in between: the id is stale now.
        let _previous = {
            let mut inner = lock(&self.inner);
            let meta = inner.streams.get_mut(&raw).ok_or_else(stale)?;
            std::mem::replace(&mut meta.signal, signal)
        };
        Ok(0)
    }

    /// `[direction, guid*, tag, bits, valid, channels, rate, mask]`: the
    /// endpoint must be active (or a default exist), then the format must
    /// be in D468's set; no "closest" format is named.
    fn format(&self, a: &[u64; 12], env: &Env) -> Answer {
        let direction = direction(a[1])?;
        let format = wave_format(&a[3..9])?;
        let endpoint = endpoint(env.mem, a[2])?;
        let snapshot = env.client.map(Client::audio_endpoints).unwrap_or_default();
        let found = snapshot.endpoints.iter().any(|e| {
            e.direction == direction
                && e.state == State::Active
                && match endpoint {
                    Endpoint::Default => e.default,
                    Endpoint::Fixed(g) => e.guid == g,
                }
        });
        if !found {
            return Err(fail(NtStatus::NO_SUCH_DEVICE));
        }
        platform::audio::format::check(&format).map(|_| 0).map_err(|e| fail_with(NtStatus::NOT_SUPPORTED, reason(&e)))
    }

    /// `[direction, guid*, tag, bits, valid, channels, rate, mask, capacity,
    /// event handle, out*]`.
    fn open(&self, a: &[u64; 12], env: &Env) -> Answer {
        let direction = direction(a[1])?;
        let format = wave_format(&a[3..9])?;
        let capacity = u32::try_from(a[9]).map_err(|_| fail(NtStatus::INVALID_PARAMETER))?;
        let out = a[11];
        if out == 0 {
            return Err(fail(NtStatus::ACCESS_VIOLATION));
        }
        let endpoint = endpoint(env.mem, a[2])?;
        let signal = match a[10] {
            0 => None,
            h => Some((env.event)(h).map_err(fail)?),
        };
        let Some(client) = env.client else { return Err(fail(NtStatus::NO_SUCH_DEVICE)) };
        let request = OpenRequest { direction, endpoint, format, capacity };
        let opened = match B::open(&self.table, client, &request) {
            Ok(o) => o,
            Err(StreamError::Capacity { requested, min, max }) => {
                let r = open_record(0, requested, min, max);
                env.mem.write_pod(GuestPtr::new(out), &r).map_err(|_| fail(NtStatus::ACCESS_VIOLATION))?;
                return Err(fail(NtStatus::INVALID_BUFFER_SIZE));
            }
            Err(e) => return Err(self.status(&e, env)),
        };
        if let Err(s) = self.arm(opened.id, signal) {
            let _ = self.table.close(opened.id);
            return Err(fail(s));
        }
        let r = open_record(opened.id.to_raw(), opened.capacity, 0, 0);
        if env.mem.write_pod(GuestPtr::new(out), &r).is_err() {
            let _ = self.close(opened.id);
            return Err(fail(NtStatus::ACCESS_VIOLATION));
        }
        Ok(0)
    }

    /// Start stream `id`'s relay (D475 item 7).
    fn arm(&self, id: StreamId, signal: Option<Signal>) -> Result<(), NtStatus> {
        let Some(executor) = &self.executor else { return Err(NtStatus::INSUFFICIENT_RESOURCES) };
        let fd = B::wake_fd(&self.table, id).map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        let raw = id.to_raw();
        lock(&self.inner).streams.insert(raw, Meta { signal, watch: None });
        let relay: Arc<dyn Readable> = Arc::new(Relay { state: self.me.clone(), id });
        match executor.watch(fd, relay) {
            Ok(key) => {
                if let Some(m) = lock(&self.inner).streams.get_mut(&raw) {
                    m.watch = Some(key);
                }
                Ok(())
            }
            Err(_) => {
                lock(&self.inner).streams.remove(&raw);
                Err(NtStatus::INSUFFICIENT_RESOURCES)
            }
        }
    }

    /// CLOSE: the watch ends, then the stream closes.
    fn close(&self, id: StreamId) -> Result<(), StreamError> {
        let meta = lock(&self.inner).streams.remove(&id.to_raw());
        if let (Some(Meta { watch: Some(key), .. }), Some(e)) = (meta, &self.executor) {
            e.unwatch(key);
        }
        self.table.close(id)
    }

    /// At the process's end, before the platform stops (D469): every watch
    /// ends and every stream closes.
    pub(crate) fn close_all(&self) {
        let metas: Vec<Meta> = {
            let mut inner = lock(&self.inner);
            inner.notify = None;
            inner.streams.drain().map(|(_, m)| m).collect()
        };
        if let Some(e) = &self.executor {
            for key in metas.iter().filter_map(|m| m.watch) {
                e.unwatch(key);
            }
        }
        self.table.close_all();
    }

    /// `[id, data*, frames, flags]`.
    fn write(&self, a: &[u64; 12], env: &Env) -> Answer {
        let id = stream_id(a[1])?;
        let frames = u32::try_from(a[3]).map_err(|_| fail(NtStatus::INVALID_PARAMETER))?;
        if a[4] & !sel::SILENT != 0 {
            return Err(fail(NtStatus::INVALID_PARAMETER));
        }
        if a[4] & sel::SILENT != 0 {
            return self.table.write_silent(id, frames).map(|()| 0).map_err(|e| self.status(&e, env));
        }
        let data = a[2];
        self.table.write(id, frames, |buf| env.mem.read(data, buf)).map(|()| 0).map_err(|e| self.data_status(&e, env))
    }

    /// `[id, out*, max frames]`.
    fn read(&self, a: &[u64; 12], env: &Env) -> Answer {
        let id = stream_id(a[1])?;
        let max = u32::try_from(a[3]).map_err(|_| fail(NtStatus::INVALID_PARAMETER))?;
        let out = a[2];
        if out == 0 && max > 0 {
            return Err(fail(NtStatus::ACCESS_VIOLATION));
        }
        let r = self.table.read(id, max, |bytes| env.mem.write(out, bytes)).map_err(|e| self.data_status(&e, env))?;
        Ok(u64::from(r.frames) << 32 | if r.discontinuity { sel::DISCONTINUITY } else { 0 })
    }

    /// `[id, out*]`.
    fn stream_status(&self, a: &[u64; 12], env: &Env) -> Answer {
        let id = stream_id(a[1])?;
        if a[2] == 0 {
            return Err(fail(NtStatus::ACCESS_VIOLATION));
        }
        let s = self.table.status(id).map_err(|e| self.status(&e, env))?;
        env.mem
            .write_pod(GuestPtr::new(a[2]), &status_record(&s, env.qpc))
            .map_err(|_| fail(NtStatus::ACCESS_VIOLATION))?;
        Ok(0)
    }

    /// `[id, gain, factors*, count]`.
    fn gain(&self, a: &[u64; 12], env: &Env) -> Answer {
        let id = stream_id(a[1])?;
        let gain = f32::from_bits(u32::try_from(a[2]).map_err(|_| fail(NtStatus::INVALID_PARAMETER))?);
        let count = usize::try_from(a[4]).unwrap_or(usize::MAX);
        if count > sel::MAX_FACTORS {
            return Err(fail(NtStatus::INVALID_PARAMETER));
        }
        let factors = match count {
            0 => None,
            n => {
                let mut b = [0u8; 4 * sel::MAX_FACTORS];
                env.mem.read(a[3], &mut b[..4 * n]).map_err(|_| fail(NtStatus::ACCESS_VIOLATION))?;
                let mut f = [0f32; sel::MAX_FACTORS];
                for (i, v) in f[..n].iter_mut().enumerate() {
                    *v = f32::from_le_bytes(b[4 * i..4 * i + 4].try_into().expect("4 bytes"));
                }
                Some((f, n))
            }
        };
        self.table
            .set_gain(id, gain, factors.as_ref().map(|(f, n)| &f[..*n]))
            .map(|()| 0)
            .map_err(|e| self.status(&e, env))
    }
}

/// A start failure as the restriction's text.
fn describe(e: &platform::service::Error) -> String {
    match e {
        platform::service::Error::Native(m) => m.clone(),
        other => format!("{other:?}"),
    }
}

impl<H: Host> Runtime<H> {
    /// Operation 114; `None` for another operation.
    pub(crate) fn audio_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        (operation == nt_types::window::AUDIO).then(|| Ok(self.audio_op(&a)))
    }

    fn audio_op(&self, a: &[u64; 12]) -> u64 {
        let state = self.audio_state();
        let starts =
            matches!(a[0], sel::START | sel::ENDPOINTS | sel::NOTIFICATIONS | sel::NOTIFY | sel::FORMAT | sel::OPEN);
        let available = if starts { self.ensure_audio() } else { self.audio_start.get() == Some(&true) };
        let client = if available { self.platform.get() } else { None };
        let time = self.time();
        let qpc = |ns: u64| time.qpc_at_monotonic_ns(ns);
        let event = |h: u64| self.audio_event(h);
        let log = |m: &str| self.log(m);
        let env = Env { mem: &*self.mem, client, event: &event, qpc: &qpc, log: &log };
        state.call(a, &env)
    }

    /// The process's audio state, made at the first call (D475 item 3).
    fn audio_state(&self) -> Arc<AudioState> {
        self.audio.get_or_init(|| AudioState::new(self.io.as_ref().map(|r| r.executor()))).clone()
    }

    /// An event handle as a signal: the event object it names, kept
    /// (D469, as DirectInput keeps it, D463).
    fn audio_event(&self, h: u64) -> Result<Signal, NtStatus> {
        let Some(g) = &self.in_process else { return Err(NtStatus::INVALID_HANDLE) };
        g.with_nt_layer(|nt| {
            let event = nt.event_object(nt_types::Handle(h))?;
            let engine = nt.engine().clone();
            Ok(Arc::new(move || {
                let _ = engine.set_event(&event);
            }) as Signal)
        })
    }

    /// The platform's audio part, started once by the first call that
    /// needs it (D467, D475 item 3): false when there is none.
    fn ensure_audio(&self) -> bool {
        *self.audio_start.get_or_init(|| self.start_audio())
    }

    /// Start the platform's audio part, once: false when there is none,
    /// logged once as a restriction (D472 item 3).
    fn start_audio(&self) -> bool {
        let Some(c) = self.platform.get() else {
            self.log(&format!("restriction {}: no platform service", platform::audio::UNAVAILABLE));
            return false;
        };
        let (state, client) = (self.audio_state(), c.clone());
        c.set_audio_waker(Arc::new(move || state.wake(&client)));
        let stream_name = self.audio_stream_name();
        let result = c
            .submit(c.generation(), Command::Audio(platform::audio::Command::Start { stream_name }))
            .and_then(|p| blocked(|| p.wait(Duration::from_secs(10))));
        match result {
            Ok(_) => true,
            Err(e) => {
                self.log(&format!("restriction {}: {}", platform::audio::UNAVAILABLE, describe(&e)));
                false
            }
        }
    }

    /// The guest executable's base name, which mixers show (D467), within
    /// the start command's bound.
    fn audio_stream_name(&self) -> String {
        let modules = lock(&self.modules);
        let exe = modules.loaded().iter().find(|m| m.is_exe).map(|m| m.path.clone());
        let mut name = exe.as_deref().and_then(|p| p.rsplit('\\').next()).unwrap_or("minwine").to_string();
        let mut end = name.len().min(platform::audio::MAX_STREAM_NAME);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name
    }

    /// At the process's end, before the platform stops (D469): every
    /// stream's watch ends and every stream closes.
    pub(crate) fn stop_audio(&self) {
        if let Some(a) = self.audio.get() {
            a.close_all();
        }
    }
}

#[cfg(test)]
#[path = "audio_tests.rs"]
mod tests;
