//! The stream model (M9 Task 31, D468 as amended by D473): a process's
//! table of at most [`MAX_STREAMS`] guest audio streams over SDL streams,
//! with Windows' buffer model (an endpoint buffer the engine reads, padding,
//! a position, packet flags) in the units SDL can measure.
//!
//! **Where it lives.** The runtime holds one [`StreamTable`] per process and
//! calls it from the audio bridge's selectors (D469: OPEN, CLOSE,
//! START_STREAM, STOP_STREAM, RESET, WRITE, READ, STATUS, GAIN, FORMAT) on
//! the calling thread, from the relay's wake handler ([`StreamTable::on_wake`])
//! on the reactor thread, and from the service's audio waker
//! ([`StreamTable::apply_events`]) on the owner thread.
//!
//! **Locking.** The table's slot lock is held only to look a stream up, to
//! insert or to remove one, and to set a stream's event flags; never across
//! an SDL call. Each stream has its own lock, held across that stream's SDL
//! calls on a runtime or reactor thread; SDL's device thread never takes it
//! (the callback touches atomics and an eventfd only, D468). The endpoint
//! table's lock (`service`) is taken only to resolve a fixed endpoint or to
//! drain the stream records, and released before any SDL call. No lock is
//! held while another of these is taken, except the slot lock around a
//! flag store.
//!
//! **Device events.** The owner thread queues `sys`'s stream records and the
//! net default changes as [`super::StreamEvent`]s; the service's audio waker
//! calls [`StreamTable::apply_events`], which drains them and marks streams:
//! - `DeviceLost{key}`: that stream is *invalidated* (D467): only status and
//!   close work after it;
//! - `FormatChanged{key}` of a following stream, and a `DefaultChanged` of
//!   its direction: the stream is *rerouted* (SDL moved it; its format,
//!   counters and epoch stay).
//!
//! The waker never takes a stream's lock: it sets atomics the stream reads on
//! its next call. It answers which streams changed, so the runtime can
//! signal their events.
//!
//! **The clock** is in the stream's own frames (D468): `written`, `consumed`
//! (`written - padding`, the position: monotonic between Resets, frozen while
//! stopped), `delivered` and `captured` for capture. Padding is SDL's queued
//! bytes divided by SDL's frame size (D473: 24-bit packed samples are
//! widened before SDL sees them). Nothing here measures a latency.
//!
//! **Closing drains (D531).** A playback stream whose callback ran within
//! its drain time (twice SDL's device buffer, at most [`MAX_DRAIN`]) leaves
//! its slot at once, has SDL's queue cleared (the frames the engine has not
//! read go, as at Windows' `Release`) and keeps its SDL stream and logical
//! device until the deadline, so what SDL already took still plays: SDL's
//! PipeWire backend destroys its stream undrained when the last logical
//! device closes. A host thread, running only while a stream drains and
//! woken when one is added, destroys each at its deadline with no list lock
//! held across SDL; `close_all` waits at most [`MAX_DRAIN`] in all, then for
//! any drop in progress.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sys::sdl::audio::{AudioStream, StreamCounters, StreamSpec, Target};

use super::format::{self, FormatError, Layout, WaveFormat};
use super::{DeviceFormat, Direction, Guid, StreamEvent};

/// The streams a process may hold open (D468).
pub const MAX_STREAMS: usize = 64;

/// The longest capacity, in seconds at the stream's rate (D468).
pub const MAX_SECONDS: u32 = 2;

/// The longest a closed playback stream drains, and the longest
/// [`StreamTable::close_all`] waits (D531): SDL's own bound for its threaded
/// backends.
pub const MAX_DRAIN: Duration = Duration::from_millis(100);

/// The calls the model makes on one SDL stream: `sys`'s [`AudioStream`] in
/// production, a mock with explicit device steps in tests (D468).
pub trait StreamBackend: Send + 'static {
    /// Queue whole frames of the stream's SDL-side format (playback).
    fn put(&self, bytes: &[u8]) -> Result<(), String>;
    /// Take up to `out.len()` bytes of whole frames (capture): the bytes.
    fn get(&self, out: &mut [u8]) -> Result<usize, String>;
    /// `SDL_GetAudioStreamQueued`, in the stream's input format.
    fn queued_bytes(&self) -> Result<usize, String>;
    /// `SDL_GetAudioStreamAvailable`, in the stream's output format.
    fn available_bytes(&self) -> Result<usize, String>;
    fn clear(&self) -> Result<(), String>;
    /// `SDL_FlushAudioStream` (D473).
    fn flush(&self) -> Result<(), String>;
    fn pause(&self) -> Result<(), String>;
    fn resume(&self) -> Result<(), String>;
    fn set_gain(&self, gain: f32) -> Result<(), String>;
    /// SDL's format of the device under the stream now.
    fn device_format(&self) -> Result<DeviceFormat, String>;
    fn counters(&self) -> StreamCounters;
    /// Read and reset the callback's eventfd count.
    fn drain_wakes(&self) -> Result<u64, String>;
    /// The key `sys`'s stream records name this stream by.
    fn key(&self) -> u32;
    /// `CLOCK_MONOTONIC` now, in ns.
    fn now_ns(&self) -> u64;
}

impl StreamBackend for AudioStream {
    fn put(&self, bytes: &[u8]) -> Result<(), String> {
        AudioStream::put(self, bytes)
    }
    fn get(&self, out: &mut [u8]) -> Result<usize, String> {
        AudioStream::get(self, out)
    }
    fn queued_bytes(&self) -> Result<usize, String> {
        AudioStream::queued_bytes(self)
    }
    fn available_bytes(&self) -> Result<usize, String> {
        AudioStream::available_bytes(self)
    }
    fn clear(&self) -> Result<(), String> {
        AudioStream::clear(self)
    }
    fn flush(&self) -> Result<(), String> {
        AudioStream::flush(self)
    }
    fn pause(&self) -> Result<(), String> {
        AudioStream::pause(self)
    }
    fn resume(&self) -> Result<(), String> {
        AudioStream::resume(self)
    }
    fn set_gain(&self, gain: f32) -> Result<(), String> {
        AudioStream::set_gain(self, gain)
    }
    fn device_format(&self) -> Result<DeviceFormat, String> {
        AudioStream::device_format(self)
    }
    fn counters(&self) -> StreamCounters {
        AudioStream::counters(self)
    }
    fn drain_wakes(&self) -> Result<u64, String> {
        AudioStream::drain_wakes(self)
    }
    fn key(&self) -> u32 {
        AudioStream::key(self)
    }
    fn now_ns(&self) -> u64 {
        sys::timer::monotonic_ns()
    }
}

/// A stream's identity: a slot and that slot's generation, so a closed
/// stream's id never names a new stream (D468).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamId {
    slot: u8,
    generation: u64,
}

/// The highest generation a slot reaches; the slot is retired after it.
const MAX_GENERATION: u64 = (1 << 56) - 1;

impl StreamId {
    /// The id as the bridge carries it: the generation (from 1) above the
    /// slot's 8 bits. Never 0.
    pub fn to_raw(self) -> u64 {
        (self.generation << 8) | u64::from(self.slot)
    }

    /// An id from its raw form; `None` for a value no stream ever has.
    pub fn from_raw(raw: u64) -> Option<Self> {
        let slot = (raw & 0xFF) as u8;
        let generation = raw >> 8;
        (usize::from(slot) < MAX_STREAMS && generation != 0).then_some(Self { slot, generation })
    }
}

/// Which endpoint a stream opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    /// The default of the stream's direction: a *following* stream, which
    /// SDL moves when the default changes.
    Default,
    /// A *fixed* stream on the endpoint with this GUID (D467), invalidated
    /// when its device goes.
    Fixed(Guid),
}

/// What OPEN gives (D468, D469).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpenRequest {
    pub direction: Direction,
    pub endpoint: Endpoint,
    pub format: WaveFormat,
    /// The capacity in frames. Below the minimum (one SDL device buffer at
    /// the stream's rate) it is raised to it, as Windows'
    /// `IAudioClient::Initialize` allocates "a buffer that is at least this
    /// large"; above [`MAX_SECONDS`] at the stream's rate it is refused.
    /// 0 asks for the minimum.
    pub capacity: u32,
}

/// An opened stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: StreamId,
    /// The capacity granted, in frames.
    pub capacity: u32,
}

/// A stream's state (D468).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamState {
    /// Opened, or after Stop or Reset: SDL's logical device paused, the
    /// queued data kept.
    Stopped,
    Running,
    /// The fixed endpoint went (D467): only status and close work.
    Invalidated,
}

/// What a stream's event should say, from [`StreamTable::apply_events`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamChange {
    /// The stream is now [`StreamState::Invalidated`].
    Invalidated,
    /// SDL moved the following stream to another device (D467).
    Rerouted,
}

/// One stream's change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamNotice {
    pub id: StreamId,
    pub change: StreamChange,
}

/// Why a stream call failed. Every refusal changes no state, except that a
/// refused write counts an overflow.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamError {
    /// No open stream has this id (closed, never opened, or a stale
    /// generation).
    BadId,
    /// [`MAX_STREAMS`] are open.
    TooMany,
    /// A playback call on a capture stream or the reverse.
    WrongDirection,
    /// The fixed endpoint went; only status and close work.
    Invalidated,
    /// Reset while running.
    NotStopped,
    /// The fixed endpoint is unknown or absent.
    NoEndpoint,
    Format(FormatError),
    /// The capacity asked for exceeds `max` frames, or the minimum (one SDL
    /// device buffer) exceeds it.
    Capacity {
        requested: u32,
        min: u32,
        max: u32,
    },
    /// A write of `frames` with `padding` of `capacity` queued: refused
    /// whole, counted as an overflow (D468; Task 32 answers
    /// `AUDCLNT_E_BUFFER_TOO_LARGE`).
    WouldOverflow {
        frames: u32,
        padding: u32,
        capacity: u32,
    },
    /// A gain or factor that is not finite and non-negative, or factors not
    /// one per channel.
    BadGain,
    /// The staging buffer could not be allocated.
    NoMemory,
    /// SDL refused.
    Backend(String),
}

impl fmt::Display for StreamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadId => f.write_str("no such stream"),
            Self::TooMany => write!(f, "{MAX_STREAMS} streams are open"),
            Self::WrongDirection => f.write_str("the call does not fit the stream's direction"),
            Self::Invalidated => f.write_str("the stream's endpoint went"),
            Self::NotStopped => f.write_str("the stream is running"),
            Self::NoEndpoint => f.write_str("no such active endpoint"),
            Self::Format(e) => write!(f, "format refused: {e}"),
            Self::Capacity { requested, min, max } => {
                write!(f, "capacity {requested} frames: the stream takes {min} to {max}")
            }
            Self::WouldOverflow { frames, padding, capacity } => {
                write!(f, "a write of {frames} frames with {padding} of {capacity} queued would overflow")
            }
            Self::BadGain => f.write_str("a gain must be finite and non-negative, one factor per channel"),
            Self::NoMemory => f.write_str("no memory for the staging buffer"),
            Self::Backend(e) => write!(f, "SDL: {e}"),
        }
    }
}

impl std::error::Error for StreamError {}

/// A write's or a read's failure: the stream's, or the caller's copy.
#[derive(Clone, Debug, PartialEq)]
pub enum DataError<E> {
    Stream(StreamError),
    /// The caller's fill or sink failed (D92's guarded copy, say).
    Copy(E),
}

impl<E> From<StreamError> for DataError<E> {
    fn from(e: StreamError) -> Self {
        Self::Stream(e)
    }
}

/// What a read gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadResult {
    pub frames: u32,
    /// Data was discarded before these frames (Windows'
    /// `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY`); reported once.
    pub discontinuity: bool,
}

/// What the relay's wake handler did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct WakeOutcome {
    /// Signal the guest's event: a callback ran since the last wake, or the
    /// stream was found invalidated.
    pub signal: bool,
    /// A drained playback stream was flushed (D473).
    pub flushed: bool,
    /// Capture frames discarded as overflow.
    pub trimmed: u64,
}

/// STATUS (D468, D469): a snapshot in the stream's own frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamStatus {
    pub direction: Direction,
    pub state: StreamState,
    /// Starts at 0 and grows by one per Reset; every count below belongs to
    /// it.
    pub epoch: u64,
    pub capacity: u32,
    /// Playback: frames written and not yet taken by SDL's device thread.
    /// Capture: frames ready to read.
    pub padding: u32,
    /// Playback: frames accepted from the guest since the last Reset.
    pub written: u64,
    /// Playback: `written - padding`, the position. Monotonic between
    /// Resets, frozen while stopped. Frames SDL took, not frames played.
    pub consumed: u64,
    /// Capture: frames handed to the guest since the last Reset.
    pub delivered: u64,
    /// Capture: frames SDL put since the last Reset, discarded ones
    /// included.
    pub captured: u64,
    /// SDL's choice of format for the device under the stream now, `None`
    /// when SDL no longer reports one.
    pub device_format: Option<DeviceFormat>,
    /// SDL's device buffer, in the device's frames ([`DeviceFormat`]'s
    /// `sample_frames`); SDL's buffer only, no latency.
    pub device_buffer_frames: u32,
    /// `CLOCK_MONOTONIC` ns of the latest callback, 0 before the first.
    pub last_callback_ns: u64,
    /// `CLOCK_MONOTONIC` ns of this query.
    pub query_ns: u64,
    /// Playback callbacks that found the stream short while running and
    /// written to: exact. Cumulative over the stream's life.
    pub underflows: u64,
    /// The frames those callbacks were short: an **upper bound** (SDL's
    /// request may overestimate a little).
    pub silent_frames: u64,
    /// Writes refused as would-overflow.
    pub overflows: u64,
    /// Capture trims (and lost reads) that set the discontinuity flag.
    pub discontinuities: u64,
    /// Times SDL moved a following stream.
    pub reroutes: u64,
}

/// The flags the audio waker sets without the stream's lock.
#[derive(Debug, Default)]
struct Flags {
    lost: AtomicBool,
    reroutes: AtomicU64,
}

/// One stream. Its lock is held across its SDL calls.
#[derive(Debug)]
struct Stream<B> {
    backend: B,
    direction: Direction,
    layout: Layout,
    capacity: u32,
    state: StreamState,
    epoch: u64,
    /// Allocated once at open: `capacity` frames of the larger of the
    /// guest's and SDL's frame sizes.
    staging: Vec<u8>,
    written: u64,
    /// The last position reported (keeps it monotonic).
    consumed: u64,
    /// The position while stopped.
    frozen: Option<u64>,
    delivered: u64,
    /// The callback's frame count at the last Reset (capture).
    captured_base: u64,
    overflows: u64,
    discontinuities: u64,
    /// Data was discarded since the last read that returned frames.
    discontinuity: bool,
    /// The callback's underflow count at the last wake (D473's rule).
    underflows_seen: u64,
    /// One factor per channel, when any is not 1.
    factors: Option<[f32; format::MAX_CHANNELS as usize]>,
    flags: Arc<Flags>,
}

/// A slot's open stream.
#[derive(Debug)]
struct Entry<B> {
    generation: u64,
    key: u32,
    direction: Direction,
    /// The endpoint and SDL instance of a fixed stream.
    fixed: Option<(Guid, u32)>,
    flags: Arc<Flags>,
    stream: Arc<Mutex<Stream<B>>>,
}

#[derive(Debug)]
struct Slots<B> {
    entries: Vec<Option<Entry<B>>>,
    /// Each slot's last generation handed out.
    generations: Vec<u64>,
}

/// Closed playback streams waiting for their drain deadline (D531): at
/// most [`MAX_STREAMS`].
#[derive(Debug)]
struct Drains<B> {
    list: Mutex<DrainList<B>>,
    /// Wakes the drain thread when a stream is added (it may be due
    /// earlier than the thread's next deadline).
    added: Condvar,
    /// Held across the drop of entries taken out of the list, so
    /// [`StreamTable::close_all`] can wait for a drop in progress before
    /// SDL's audio quits. Lock order: `reaping` before `list`, never the
    /// reverse.
    reaping: Mutex<()>,
}

#[derive(Debug)]
struct DrainList<B> {
    entries: Vec<(Instant, Arc<Mutex<Stream<B>>>)>,
    /// The drain thread runs (it ends when the list empties).
    thread: bool,
}

impl<B: StreamBackend> Drains<B> {
    /// Take the entries due at `now` out of the list, for the caller to
    /// drop outside the lock.
    fn due(&self, now: Instant) -> Vec<Arc<Mutex<Stream<B>>>> {
        let mut l = lock(&self.list);
        let (due, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut l.entries).into_iter().partition(|(t, _)| *t <= now);
        l.entries = keep;
        due.into_iter().map(|(_, s)| s).collect()
    }

    /// Drop the entries due at `now`, holding `reaping` across the drop:
    /// how many went.
    fn reap(&self, now: Instant) -> usize {
        let _reaping = lock(&self.reaping);
        let due = self.due(now);
        let n = due.len();
        drop(due);
        n
    }

    /// The drain thread: destroy each stream at its deadline, waking early
    /// when a stream is added; end when none is left.
    fn run(&self) {
        loop {
            self.reap(Instant::now());
            let l = lock(&self.list);
            let Some(next) = l.entries.iter().map(|(t, _)| *t).min() else {
                let mut l = l;
                l.thread = false;
                return;
            };
            let wait = next.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                drop(self.added.wait_timeout(l, wait).unwrap_or_else(PoisonError::into_inner));
            }
        }
    }
}

/// A process's streams (D468): at most [`MAX_STREAMS`], each one SDL
/// logical device with one bound SDL stream.
#[derive(Debug)]
pub struct StreamTable<B = AudioStream> {
    slots: Mutex<Slots<B>>,
    drains: Arc<Drains<B>>,
    /// Start the drain thread (the mock tests reap by hand instead).
    drain_thread: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<B: StreamBackend> Default for StreamTable<B> {
    fn default() -> Self {
        Self::new()
    }
}

/// `ceil(frames * to / from)`, saturating; `frames` when `from` is 0.
fn convert_frames(frames: u32, from: u32, to: u32) -> u32 {
    if from == 0 {
        return frames;
    }
    let v = (u64::from(frames) * u64::from(to)).div_ceil(u64::from(from));
    u32::try_from(v).unwrap_or(u32::MAX)
}

impl<B: StreamBackend> StreamTable<B> {
    pub fn new() -> Self {
        Self {
            slots: Mutex::new(Slots {
                entries: (0..MAX_STREAMS).map(|_| None).collect(),
                generations: vec![0; MAX_STREAMS],
            }),
            drains: Arc::new(Drains {
                list: Mutex::new(DrainList { entries: Vec::new(), thread: false }),
                added: Condvar::new(),
                reaping: Mutex::new(()),
            }),
            drain_thread: true,
        }
    }

    /// A table whose drained streams go only through [`Self::reap_drained`]
    /// and [`Self::close_all`] (deterministic tests).
    #[cfg(test)]
    fn without_drain_thread() -> Self {
        Self { drain_thread: false, ..Self::new() }
    }

    /// The streams open now.
    pub fn len(&self) -> usize {
        lock(&self.slots).entries.iter().filter(|e| e.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Open a stream: check the format, resolve a fixed endpoint through
    /// `instance_of` (no lock held after it answers), open the SDL stream
    /// through `opener` (paused), settle the capacity, allocate the staging
    /// buffer and take a slot. [`StreamTable::open`] is this over SDL; the
    /// runtime's tests call it with a mock backend.
    pub fn open_with(
        &self,
        request: &OpenRequest,
        instance_of: impl FnOnce(Direction, &Guid) -> Option<u32>,
        opener: impl FnOnce(Direction, Target, StreamSpec, Option<&[i32]>) -> Result<B, String>,
    ) -> Result<Opened, StreamError> {
        let layout = format::check(&request.format).map_err(StreamError::Format)?;
        let rate = layout.spec.freq;
        let max = rate.saturating_mul(MAX_SECONDS);
        if request.capacity > max {
            return Err(StreamError::Capacity { requested: request.capacity, min: 0, max });
        }
        if self.len() >= MAX_STREAMS {
            return Err(StreamError::TooMany);
        }
        let direction = request.direction;
        let (target, fixed) = match request.endpoint {
            Endpoint::Default => (Target::Default, None),
            Endpoint::Fixed(guid) => {
                let instance = instance_of(direction, &guid).ok_or(StreamError::NoEndpoint)?;
                (Target::Device(instance), Some((guid, instance)))
            }
        };
        let map = layout.channel_map(direction);
        let backend = opener(direction, target, layout.spec, map.as_deref()).map_err(StreamError::Backend)?;
        // From here a failure drops `backend`, which closes the SDL stream.
        let device = backend.device_format().map_err(StreamError::Backend)?;
        let min = convert_frames(device.sample_frames, device.freq, rate).max(1);
        if min > max {
            return Err(StreamError::Capacity { requested: request.capacity, min, max });
        }
        let capacity = request.capacity.max(min);
        let frame = layout.guest_frame_bytes.max(layout.sdl_frame_bytes) as usize;
        let size = (capacity as usize).checked_mul(frame).ok_or(StreamError::NoMemory)?;
        let mut staging = Vec::new();
        staging.try_reserve_exact(size).map_err(|_| StreamError::NoMemory)?;
        staging.resize(size, 0);
        let counters = backend.counters();
        let flags = Arc::new(Flags::default());
        let key = backend.key();
        let stream = Stream {
            backend,
            direction,
            layout,
            capacity,
            state: StreamState::Stopped,
            epoch: 0,
            staging,
            written: 0,
            consumed: 0,
            frozen: Some(0),
            delivered: 0,
            captured_base: counters.frames,
            overflows: 0,
            discontinuities: 0,
            discontinuity: false,
            underflows_seen: counters.underflows,
            factors: None,
            flags: flags.clone(),
        };
        let mut slots = lock(&self.slots);
        let Slots { entries, generations } = &mut *slots;
        let free = (0..MAX_STREAMS).find(|&i| entries[i].is_none() && generations[i] < MAX_GENERATION);
        let Some(slot) = free else {
            drop(slots);
            return Err(StreamError::TooMany);
        };
        generations[slot] += 1;
        let generation = generations[slot];
        entries[slot] = Some(Entry { generation, key, direction, fixed, flags, stream: Arc::new(Mutex::new(stream)) });
        Ok(Opened { id: StreamId { slot: slot as u8, generation }, capacity })
    }

    fn stream(&self, id: StreamId) -> Result<Arc<Mutex<Stream<B>>>, StreamError> {
        let slots = lock(&self.slots);
        match slots.entries.get(usize::from(id.slot)) {
            Some(Some(e)) if e.generation == id.generation => Ok(e.stream.clone()),
            _ => Err(StreamError::BadId),
        }
    }

    fn with<T>(&self, id: StreamId, f: impl FnOnce(&mut Stream<B>) -> T) -> Result<T, StreamError> {
        let s = self.stream(id)?;
        let mut g = lock(&s);
        Ok(f(&mut g))
    }

    /// Close: free the slot, then (outside the slot lock) drop the SDL
    /// stream, which detaches its callback first (`sys`), or, for a
    /// playback stream that ran within its drain time, clear its queue and
    /// keep it until its deadline (D531). A wake handler still holding the
    /// stream drops it when it finishes.
    pub fn close(&self, id: StreamId) -> Result<(), StreamError> {
        let entry = {
            let mut slots = lock(&self.slots);
            let e = slots.entries.get_mut(usize::from(id.slot)).ok_or(StreamError::BadId)?;
            if !e.as_ref().is_some_and(|e| e.generation == id.generation) {
                return Err(StreamError::BadId);
            }
            e.take()
        };
        if let Some(e) = entry {
            self.retire(e.stream);
        }
        Ok(())
    }

    /// A closed stream: drained (D531) or dropped now, outside every lock.
    fn retire(&self, stream: Arc<Mutex<Stream<B>>>) {
        let Some(wait) = lock(&stream).drain_time() else {
            drop(stream);
            return;
        };
        let rejected = {
            let mut l = lock(&self.drains.list);
            if l.entries.len() >= MAX_STREAMS {
                Some(stream)
            } else {
                l.entries.push((Instant::now() + wait, stream));
                self.drains.added.notify_one();
                if self.drain_thread && !l.thread {
                    let d = Arc::clone(&self.drains);
                    l.thread =
                        std::thread::Builder::new().name("minwine-audio-drain".into()).spawn(move || d.run()).is_ok();
                    // No thread: nothing would destroy it; it goes now.
                    if !l.thread { l.entries.pop().map(|(_, s)| s) } else { None }
                } else {
                    None
                }
            }
        };
        drop(rejected);
    }

    /// Destroy the drained streams due at `now` (D531): how many went.
    pub fn reap_drained(&self, now: Instant) -> usize {
        self.drains.reap(now)
    }

    /// The closed streams still draining (D531).
    pub fn draining(&self) -> usize {
        lock(&self.drains.list).entries.len()
    }

    /// Close every stream (`stop_platform`, before SDL's audio quits): the
    /// playback streams that ran and the streams still draining get the
    /// rest of their drain time, at most [`MAX_DRAIN`] in all (D531); then
    /// everything is dropped, and a drop in progress on the drain thread is
    /// waited for.
    pub fn close_all(&self) {
        let entries: Vec<_> = lock(&self.slots).entries.iter_mut().filter_map(Option::take).collect();
        let now = Instant::now();
        let mut until = now;
        for e in &entries {
            if let Some(d) = lock(&e.stream).drain_time() {
                until = until.max(now + d);
            }
        }
        let draining = std::mem::take(&mut lock(&self.drains.list).entries);
        if let Some(t) = draining.iter().map(|(t, _)| *t).max() {
            until = until.max(t);
        }
        let wait = until.saturating_duration_since(now).min(MAX_DRAIN);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        drop(entries);
        drop(draining);
        // A drop the drain thread (or `reap_drained`) started on entries it
        // had already taken out of the list ends before this returns, so
        // SDL's audio never quits under it. `list` is not held here.
        drop(lock(&self.drains.reaping));
    }

    /// Start (`SDL_ResumeAudioStreamDevice`): true when it was stopped.
    pub fn start(&self, id: StreamId) -> Result<bool, StreamError> {
        self.with(id, |s| s.start())?
    }

    /// Stop: pause, keep the queued data, freeze the position. True when it
    /// was running.
    pub fn stop(&self, id: StreamId) -> Result<bool, StreamError> {
        self.with(id, |s| s.stop())?
    }

    /// Reset, only when stopped: clear SDL's queue, zero `written`,
    /// `consumed`, `delivered` and `captured`, start a new epoch.
    pub fn reset(&self, id: StreamId) -> Result<(), StreamError> {
        self.with(id, |s| s.reset())?
    }

    /// Write `frames` of the guest's format: `fill` copies them into the
    /// staging buffer (exactly `frames` guest frames, the one copy); then
    /// 24-bit samples are widened, the per-channel factors applied and the
    /// frames put. Refused whole, before `fill` runs, when `frames` exceeds
    /// `capacity - padding`. A failed `fill` changes no state.
    pub fn write<E>(
        &self,
        id: StreamId,
        frames: u32,
        fill: impl FnOnce(&mut [u8]) -> Result<(), E>,
    ) -> Result<(), DataError<E>> {
        self.with(id, |s| s.write(frames, Some(fill)))?
    }

    /// A silent write (`AUDCLNT_BUFFERFLAGS_SILENT`): reads nothing, puts
    /// `frames` of silence, under the same backpressure.
    pub fn write_silent(&self, id: StreamId, frames: u32) -> Result<(), StreamError> {
        let r = self.with(id, |s| s.write(frames, None::<fn(&mut [u8]) -> Result<(), ()>>))?;
        r.map_err(|e| match e {
            DataError::Stream(e) => e,
            DataError::Copy(()) => unreachable!("a silent write has no copy"),
        })
    }

    /// Read up to `max_frames` (at most the capacity) of a capture stream:
    /// `sink` gets them in the guest's format. It is not called when no
    /// frame is ready. When `sink` fails the frames are lost, and the next
    /// read reports a discontinuity.
    pub fn read<E>(
        &self,
        id: StreamId,
        max_frames: u32,
        sink: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<ReadResult, DataError<E>> {
        self.with(id, |s| s.read(max_frames, sink))?
    }

    /// STATUS: allowed in every state.
    pub fn status(&self, id: StreamId) -> Result<StreamStatus, StreamError> {
        self.with(id, |s| s.status())?
    }

    /// GAIN: SDL's scalar gain, and optional per-channel factors (one per
    /// channel) applied by the copy. `None` drops the factors.
    pub fn set_gain(&self, id: StreamId, gain: f32, factors: Option<&[f32]>) -> Result<(), StreamError> {
        self.with(id, |s| s.set_gain(gain, factors))?
    }

    /// The relay's wake handler (D469), on the reactor thread: drain the
    /// eventfd; trim a capture stream past its capacity (a discontinuity);
    /// flush a running playback stream whose callback counted an underflow
    /// since the last wake while frames are still queued (D473). Holds no
    /// lock but the stream's.
    pub fn on_wake(&self, id: StreamId) -> Result<WakeOutcome, StreamError> {
        self.with(id, |s| s.on_wake())?
    }

    /// Apply `sys`'s stream records and the default changes (see the module
    /// docs). `lost` says records were dropped: then each fixed stream whose
    /// SDL instance `active` no longer confirms is invalidated. Takes only
    /// the slot lock; never a stream's, never SDL.
    pub(crate) fn apply_stream_events(
        &self,
        lost: bool,
        events: &[StreamEvent],
        active: impl Fn(&Guid, u32) -> bool,
    ) -> Vec<StreamNotice> {
        let slots = lock(&self.slots);
        let mut out: Vec<StreamNotice> = Vec::new();
        let mut note = |id: StreamId, change: StreamChange| {
            if !out.contains(&StreamNotice { id, change }) {
                out.push(StreamNotice { id, change });
            }
        };
        for (slot, e) in slots.entries.iter().enumerate() {
            let Some(e) = e else { continue };
            let id = StreamId { slot: slot as u8, generation: e.generation };
            let mut lose = lost && e.fixed.is_some_and(|(g, i)| !active(&g, i));
            for ev in events {
                match *ev {
                    StreamEvent::DeviceLost { key, .. } if key == e.key => lose = true,
                    StreamEvent::FormatChanged { key, .. } if key == e.key && e.fixed.is_none() => {
                        e.flags.reroutes.fetch_add(1, Ordering::Relaxed);
                        note(id, StreamChange::Rerouted);
                    }
                    StreamEvent::DefaultChanged { direction } if direction == e.direction && e.fixed.is_none() => {
                        e.flags.reroutes.fetch_add(1, Ordering::Relaxed);
                        note(id, StreamChange::Rerouted);
                    }
                    _ => {}
                }
            }
            if lose && !e.flags.lost.swap(true, Ordering::AcqRel) {
                note(id, StreamChange::Invalidated);
            }
        }
        out
    }

    /// The audio waker's call: drain the service's stream records and apply
    /// them. The endpoint table's lock is released before the slot lock is
    /// taken.
    pub fn apply_events(&self, client: &crate::service::Client) -> Vec<StreamNotice> {
        let (lost, events) = client.drain_audio_stream_events();
        let snapshot = lost.then(|| client.audio_endpoints());
        self.apply_stream_events(lost, &events, |guid, instance| {
            snapshot
                .as_ref()
                .is_some_and(|s| s.endpoints.iter().any(|e| e.guid == *guid && e.instance == Some(instance)))
        })
    }
}

impl StreamTable<AudioStream> {
    /// OPEN on SDL: a fixed endpoint resolves through the service's endpoint
    /// table (its lock released before SDL is called).
    pub fn open(&self, client: &crate::service::Client, request: &OpenRequest) -> Result<Opened, StreamError> {
        self.open_with(request, |d, g| client.audio_instance(d, g), AudioStream::open)
    }

    /// A duplicate of the stream's eventfd, for the relay's watch (D469).
    pub fn wake_fd(&self, id: StreamId) -> Result<std::os::fd::OwnedFd, StreamError> {
        self.with(id, |s| s.backend.wake_fd().try_clone_to_owned().map_err(|e| StreamError::Backend(e.to_string())))?
    }
}

/// A finite, non-negative gain.
fn good_gain(g: f32) -> bool {
    g.is_finite() && g >= 0.0
}

impl<B: StreamBackend> Stream<B> {
    /// Fail a call that needs a live stream; notice a loss the waker set.
    fn live(&mut self) -> Result<(), StreamError> {
        if self.flags.lost.load(Ordering::Acquire) {
            self.state = StreamState::Invalidated;
        }
        if self.state == StreamState::Invalidated { Err(StreamError::Invalidated) } else { Ok(()) }
    }

    fn sdl<T>(r: Result<T, String>) -> Result<T, StreamError> {
        r.map_err(StreamError::Backend)
    }

    fn start(&mut self) -> Result<bool, StreamError> {
        self.live()?;
        if self.state == StreamState::Running {
            return Ok(false);
        }
        Self::sdl(self.backend.resume())?;
        self.state = StreamState::Running;
        self.frozen = None;
        Ok(true)
    }

    /// D531: a closing playback stream's drain time, its queue cleared
    /// first; `None` to destroy it at once (capture, invalidated, no
    /// callback within the drain time, or SDL refused).
    fn drain_time(&mut self) -> Option<Duration> {
        if self.direction != Direction::Playback || self.live().is_err() {
            return None;
        }
        let dev = self.backend.device_format().ok()?;
        if dev.freq == 0 {
            return None;
        }
        let max = u64::try_from(MAX_DRAIN.as_nanos()).unwrap_or(u64::MAX);
        let ns = (2 * u64::from(dev.sample_frames) * 1_000_000_000 / u64::from(dev.freq)).min(max);
        let last = self.backend.counters().last_callback_ns;
        if ns == 0 || last == 0 || self.backend.now_ns().saturating_sub(last) >= ns {
            return None;
        }
        self.backend.clear().ok()?;
        Some(Duration::from_nanos(ns))
    }

    fn stop(&mut self) -> Result<bool, StreamError> {
        self.live()?;
        if self.state == StreamState::Stopped {
            return Ok(false);
        }
        Self::sdl(self.backend.pause())?;
        self.state = StreamState::Stopped;
        // The position stops here (after the pause, so no callback moves it).
        let c = match self.padding() {
            Ok(padding) => self.position(padding),
            Err(_) => self.consumed,
        };
        self.frozen = Some(c);
        Ok(true)
    }

    fn reset(&mut self) -> Result<(), StreamError> {
        self.live()?;
        if self.state != StreamState::Stopped {
            return Err(StreamError::NotStopped);
        }
        Self::sdl(self.backend.clear())?;
        let c = self.backend.counters();
        self.written = 0;
        self.consumed = 0;
        self.frozen = Some(0);
        self.delivered = 0;
        self.captured_base = c.frames;
        self.underflows_seen = c.underflows;
        self.discontinuity = false;
        self.epoch += 1;
        Ok(())
    }

    /// Frames SDL holds: queued (playback, input side) or available
    /// (capture, output side), in SDL's frames (D473).
    fn padding(&self) -> Result<u64, StreamError> {
        let bytes = match self.direction {
            Direction::Playback => Self::sdl(self.backend.queued_bytes())?,
            Direction::Recording => Self::sdl(self.backend.available_bytes())?,
        };
        Ok(bytes as u64 / u64::from(self.layout.sdl_frame_bytes))
    }

    /// `written - padding`, never below the last answer; frozen while
    /// stopped.
    fn position(&mut self, padding: u64) -> u64 {
        if let Some(f) = self.frozen {
            return f;
        }
        self.consumed = self.written.saturating_sub(padding).max(self.consumed);
        self.consumed
    }

    fn write<E, F: FnOnce(&mut [u8]) -> Result<(), E>>(
        &mut self,
        frames: u32,
        fill: Option<F>,
    ) -> Result<(), DataError<E>> {
        self.live()?;
        if self.direction != Direction::Playback {
            return Err(StreamError::WrongDirection.into());
        }
        let padding = self.padding()?;
        let room = u64::from(self.capacity).saturating_sub(padding);
        if u64::from(frames) > room {
            self.overflows += 1;
            return Err(StreamError::WouldOverflow {
                frames,
                padding: u32::try_from(padding).unwrap_or(u32::MAX),
                capacity: self.capacity,
            }
            .into());
        }
        if frames == 0 {
            return Ok(());
        }
        let n = frames as usize;
        let l = self.layout;
        let (guest, sdl) = (n * l.guest_frame_bytes as usize, n * l.sdl_frame_bytes as usize);
        let buf = &mut self.staging[..guest.max(sdl)];
        match fill {
            Some(fill) => {
                fill(&mut buf[..guest]).map_err(DataError::Copy)?;
                if l.packed24 {
                    format::widen24(buf, n * l.spec.channels as usize);
                }
                if let Some(f) = &self.factors {
                    format::apply_factors(&mut buf[..sdl], l.spec.format, &f[..l.spec.channels as usize]);
                }
            }
            None => buf[..sdl].fill(format::silence(l.spec.format)),
        }
        Self::sdl(self.backend.put(&buf[..sdl]))?;
        self.written += u64::from(frames);
        Ok(())
    }

    fn read<E>(
        &mut self,
        max_frames: u32,
        sink: impl FnOnce(&[u8]) -> Result<(), E>,
    ) -> Result<ReadResult, DataError<E>> {
        self.live()?;
        if self.direction != Direction::Recording {
            return Err(StreamError::WrongDirection.into());
        }
        let l = self.layout;
        let n = max_frames.min(self.capacity) as usize;
        let got = Self::sdl(self.backend.get(&mut self.staging[..n * l.sdl_frame_bytes as usize]))?;
        let frames = got / l.sdl_frame_bytes as usize;
        if frames == 0 {
            return Ok(ReadResult { frames: 0, discontinuity: false });
        }
        let sdl = frames * l.sdl_frame_bytes as usize;
        if let Some(f) = &self.factors {
            format::apply_factors(&mut self.staging[..sdl], l.spec.format, &f[..l.spec.channels as usize]);
        }
        if l.packed24 {
            format::narrow24(&mut self.staging, frames * l.spec.channels as usize);
        }
        let guest = frames * l.guest_frame_bytes as usize;
        if let Err(e) = sink(&self.staging[..guest]) {
            // The frames left SDL and reached no one.
            self.discontinuity = true;
            self.discontinuities += 1;
            return Err(DataError::Copy(e));
        }
        self.delivered += frames as u64;
        Ok(ReadResult { frames: frames as u32, discontinuity: std::mem::take(&mut self.discontinuity) })
    }

    fn set_gain(&mut self, gain: f32, factors: Option<&[f32]>) -> Result<(), StreamError> {
        self.live()?;
        let channels = self.layout.spec.channels as usize;
        if !good_gain(gain) {
            return Err(StreamError::BadGain);
        }
        let factors = match factors {
            None => None,
            Some(f) if f.len() == channels && f.iter().all(|&k| good_gain(k)) => {
                let mut a = [1.0; format::MAX_CHANNELS as usize];
                a[..channels].copy_from_slice(f);
                f.iter().any(|&k| k != 1.0).then_some(a)
            }
            Some(_) => return Err(StreamError::BadGain),
        };
        Self::sdl(self.backend.set_gain(gain))?;
        self.factors = factors;
        Ok(())
    }

    fn status(&mut self) -> Result<StreamStatus, StreamError> {
        let _ = self.live();
        let padding = self.padding()?;
        let consumed = match self.direction {
            Direction::Playback => self.position(padding),
            Direction::Recording => 0,
        };
        let c = self.backend.counters();
        let device_format = self.backend.device_format().ok();
        Ok(StreamStatus {
            direction: self.direction,
            state: self.state,
            epoch: self.epoch,
            capacity: self.capacity,
            padding: u32::try_from(padding).unwrap_or(u32::MAX),
            written: if self.direction == Direction::Playback { self.written } else { 0 },
            consumed,
            delivered: self.delivered,
            captured: match self.direction {
                Direction::Recording => c.frames.saturating_sub(self.captured_base),
                Direction::Playback => 0,
            },
            device_format,
            device_buffer_frames: device_format.map_or(0, |d| d.sample_frames),
            last_callback_ns: c.last_callback_ns,
            query_ns: self.backend.now_ns(),
            underflows: c.underflows,
            silent_frames: c.silent_frames,
            overflows: self.overflows,
            discontinuities: self.discontinuities,
            reroutes: self.flags.reroutes.load(Ordering::Relaxed),
        })
    }

    fn on_wake(&mut self) -> Result<WakeOutcome, StreamError> {
        let wakes = Self::sdl(self.backend.drain_wakes())?;
        let mut out = WakeOutcome { signal: wakes > 0, ..WakeOutcome::default() };
        let was = self.state;
        if self.live().is_err() {
            out.signal |= was != StreamState::Invalidated;
            return Ok(out);
        }
        match self.direction {
            Direction::Playback => {
                let underflows = self.backend.counters().underflows;
                let ran_dry = underflows > self.underflows_seen;
                self.underflows_seen = underflows;
                if ran_dry && self.state == StreamState::Running && Self::sdl(self.backend.queued_bytes())? > 0 {
                    Self::sdl(self.backend.flush())?;
                    out.flushed = true;
                }
            }
            Direction::Recording => {
                let fb = self.layout.sdl_frame_bytes as usize;
                let mut excess = self.padding()?.saturating_sub(u64::from(self.capacity));
                if excess > 0 {
                    self.discontinuity = true;
                    self.discontinuities += 1;
                }
                // The oldest frames first, a staging buffer at a time.
                while excess > 0 {
                    let n = excess.min(u64::from(self.capacity)) as usize;
                    let got = Self::sdl(self.backend.get(&mut self.staging[..n * fb]))? / fb;
                    if got == 0 {
                        break;
                    }
                    out.trimmed += got as u64;
                    excess -= got as u64;
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
