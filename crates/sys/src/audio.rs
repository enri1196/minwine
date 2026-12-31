//! Audio on PipeWire (D1600, for D467 to D469): the audio part, its devices
//! and defaults as owned records, and a `Send + Sync` stream handle that
//! runtime threads use directly. No PipeWire object leaves `sys`.
//!
//! Threads:
//! - the owner thread starts and stops the part ([`Audio`]) and drains its
//!   records;
//! - one thread, `minwine-audio` ([`server`]), owns every PipeWire object:
//!   the connection, the device listing and the streams;
//! - any runtime thread opens, feeds, reads, pauses and closes an
//!   [`AudioStream`]. Its samples go through a [`ring`], so feeding and
//!   reading never wait for the thread above;
//! - PipeWire's realtime data thread runs the streams' process callbacks,
//!   which touch a stream's ring, atomics and eventfd and nothing else.
//!
//! Device instances are minwine's own numbers, in order of arrival: opaque
//! keys for the platform's endpoint table, never guest-visible (D467).

mod ring;
mod server;

use std::collections::BTreeMap;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use pipewire as pw;

use ring::Ring;
pub use server::probe;

/// The longest a start waits for PipeWire's device listing.
const START: Duration = Duration::from_secs(10);
/// The longest an open waits for PipeWire to run the stream.
const OPEN: Duration = Duration::from_secs(5);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A device's direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Playback,
    Recording,
}

impl Direction {
    fn index(self) -> usize {
        match self {
            Self::Playback => 0,
            Self::Recording => 1,
        }
    }
}

/// The sample formats a stream's guest side may have (D468; 24-bit packed
/// samples are widened by the platform's copy before they reach `sys`).
/// Little-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SampleFormat {
    U8,
    S8,
    S16,
    S32,
    F32,
}

impl SampleFormat {
    /// Bytes per sample.
    pub fn bytes(self) -> u32 {
        match self {
            Self::U8 | Self::S8 => 1,
            Self::S16 => 2,
            Self::S32 | Self::F32 => 4,
        }
    }

    /// The number the audio bridge's records carry (`docs/abi.md`): the
    /// sample's bits, 0x100 for float, 0x8000 for signed.
    pub fn code(self) -> u32 {
        match self {
            Self::U8 => 0x0008,
            Self::S8 => 0x8008,
            Self::S16 => 0x8010,
            Self::S32 => 0x8020,
            Self::F32 => 0x8120,
        }
    }

    /// The byte a silent sample repeats (8-bit PCM is unsigned).
    pub fn silence(self) -> u8 {
        if self == Self::U8 { 0x80 } else { 0 }
    }

    /// Multiply one `sample` ([`Self::bytes`] long) by `k`, saturating
    /// integers.
    pub fn scale(self, sample: &mut [u8], k: f32) {
        match (self, sample) {
            (Self::U8, [s]) => *s = ((f32::from(*s) - 128.0) * k + 128.0).round().clamp(0.0, 255.0) as u8,
            (Self::S8, [s]) => *s = (f32::from(*s as i8) * k).round().clamp(-128.0, 127.0) as i8 as u8,
            (Self::S16, s @ [_, _]) => {
                let v = f32::from(i16::from_le_bytes([s[0], s[1]])) * k;
                s.copy_from_slice(&(v.round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
            }
            (Self::S32, s @ [_, _, _, _]) => {
                let v = f64::from(i32::from_le_bytes([s[0], s[1], s[2], s[3]])) * f64::from(k);
                let v = v.round().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
                s.copy_from_slice(&v.to_le_bytes());
            }
            (Self::F32, s @ [_, _, _, _]) => {
                let v = f32::from_le_bytes([s[0], s[1], s[2], s[3]]) * k;
                s.copy_from_slice(&v.to_le_bytes());
            }
            _ => {}
        }
    }
}

/// A channel's place around the listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Position {
    Mono,
    FrontLeft,
    FrontRight,
    FrontCenter,
    LowFrequency,
    BackLeft,
    BackRight,
    BackCenter,
    SideLeft,
    SideRight,
}

/// A stream's guest-side format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StreamSpec {
    pub format: SampleFormat,
    /// 1 to [`MAX_CHANNELS`].
    pub channels: u32,
    /// Frames per second, at least 1.
    pub freq: u32,
}

/// The most channels a stream has (D468).
pub const MAX_CHANNELS: u32 = 8;

/// The frames of one engine period, 10 ms, at `freq`: Windows' shared-mode
/// period (D939), rounded up as mmdevapi rounds it (D483 item 5).
pub fn period_frames(freq: u32) -> u32 {
    freq.div_ceil(100)
}

impl StreamSpec {
    /// Bytes per frame.
    pub fn frame_bytes(&self) -> u32 {
        self.format.bytes() * self.channels
    }

    /// The bytes one playback callback takes.
    fn period_bytes(&self) -> usize {
        period_frames(self.freq) as usize * self.frame_bytes() as usize
    }

    /// The ring's length: 2.5 s, more than the 2 s the platform ever queues
    /// (D468), so a capture stream that is read late fills past its
    /// capacity and is seen to have lost data.
    fn ring_bytes(&self) -> usize {
        self.freq as usize * 5 / 2 * self.frame_bytes() as usize
    }

    fn check(&self) -> Result<(), String> {
        if !(1..=MAX_CHANNELS).contains(&self.channels) {
            return Err(format!("{} channels: 1 to {MAX_CHANNELS}", self.channels));
        }
        if self.freq == 0 || i32::try_from(self.freq).is_err() {
            return Err(format!("sample rate {}", self.freq));
        }
        Ok(())
    }
}

/// A device's format as PipeWire gives it, and the engine period on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceFormat {
    /// `None` when it is none of [`SampleFormat`]'s.
    pub format: Option<SampleFormat>,
    pub channels: u32,
    pub freq: u32,
    /// The engine period, in the device's frames ([`period_frames`]).
    pub sample_frames: u32,
}

/// One device: a PipeWire sink or source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    /// A key for the platform's table only, never a guest identity (D467).
    /// A device that comes back has a new one.
    pub instance: u32,
    pub direction: Direction,
    /// PipeWire's node description.
    pub name: String,
    pub format: DeviceFormat,
}

/// A change since the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioEvent {
    /// A device appeared (not reported for the devices present at
    /// [`Audio::start`], which [`Audio::devices`] lists).
    Added(AudioDevice),
    /// A device went.
    Removed { instance: u32, direction: Direction },
    /// A device's format changed.
    FormatChanged { instance: u32, direction: Direction, format: DeviceFormat },
    /// The default device of `direction` is now the one named `name`
    /// (`None`: no default).
    DefaultChanged { direction: Direction, name: Option<String> },
    /// PipeWire ended stream `key` ([`AudioStream::key`]): the fixed device
    /// under it went, or PipeWire itself. It comes before the device's own
    /// removal.
    StreamDeviceLost { key: u32, direction: Direction },
    /// The connection to PipeWire broke, for this reason: the streams' and
    /// devices' ends follow, and every later open fails.
    ServerLost(String),
}

/// Which device a stream opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The default of the stream's direction: the session manager moves the
    /// stream when the default changes (a *following* stream, D468).
    Default,
    /// Device `instance` ([`AudioDevice::instance`]): a *fixed* stream, lost
    /// with its device.
    Device(u32),
}

/// A snapshot of a stream's callback counters (D468).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamCounters {
    /// Callbacks run while the stream was.
    pub callbacks: u64,
    /// Playback: frames taken from the stream. Capture: frames received.
    pub frames: u64,
    /// Playback callbacks that found less than a period while the stream was
    /// running and had been written to.
    pub underflows: u64,
    /// The frames those callbacks were short.
    pub silent_frames: u64,
    /// `CLOCK_MONOTONIC` of the latest callback, in ns; 0 before the first.
    pub last_callback_ns: u64,
}

/// A device as the streams and the lists see it.
#[derive(Debug)]
struct Listed {
    device: AudioDevice,
    /// PipeWire's name for it in `target.object`.
    target: String,
}

/// The devices and the changes to them, written by the audio thread.
#[derive(Debug, Default)]
struct Table {
    /// By instance.
    devices: BTreeMap<u32, Listed>,
    /// The default device of each direction.
    defaults: [Option<u32>; 2],
    events: Vec<AudioEvent>,
}

impl Table {
    fn default(&self, direction: Direction) -> Option<&Listed> {
        self.devices.get(&self.defaults[direction.index()]?)
    }

    fn default_name(&self, direction: Direction) -> Option<String> {
        self.default(direction).map(|l| l.device.name.clone())
    }
}

/// What the other threads ask of the audio thread.
enum Command {
    Open {
        key: u32,
        /// `target.object` of a fixed stream's device.
        fixed: Option<(u32, String)>,
        shared: Arc<Shared>,
        positions: Vec<Position>,
        opened: mpsc::SyncSender<Result<(), String>>,
    },
    /// Run the stream's node.
    Resume(u32),
    /// The stream paused: its node may stop in a while.
    Pause(u32),
    Close(u32),
    Stop,
}

/// A started part's side that streams hold.
struct Link {
    commands: pw::channel::Sender<Command>,
    /// Told of new events.
    ring: Option<crate::window::Ring>,
    table: Mutex<Table>,
    keys: AtomicU32,
    /// Until the part stops: a stream that outlives it fails every call.
    up: AtomicBool,
}

impl Link {
    fn send(&self, command: Command) -> Result<(), String> {
        if !self.up.load(Ordering::Acquire) {
            return Err(STOPPED.into());
        }
        self.commands.send(command).map_err(|_| STOPPED.into())
    }
}

const STOPPED: &str = "the audio part stopped";

/// The part streams open on, while it is up.
static CURRENT: RwLock<Option<Arc<Link>>> = RwLock::new(None);

/// The started audio part (D467). Dropping it stops it.
pub struct Audio {
    link: Arc<Link>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audio").field("table", &self.link.table).finish_non_exhaustive()
    }
}

impl Audio {
    /// Connect to PipeWire and list its devices. `stream_name` names the
    /// streams in mixers. `ring` is called when [`Audio::drain_events`] has
    /// something. One part at a time.
    pub fn start(stream_name: &str, ring: Option<crate::window::Ring>) -> Result<Self, String> {
        if CURRENT.read().unwrap_or_else(PoisonError::into_inner).is_some() {
            return Err("audio is already started".into());
        }
        let (commands, receiver) = pw::channel::channel();
        let link = Arc::new(Link {
            commands,
            ring,
            table: Mutex::default(),
            keys: AtomicU32::new(0),
            up: AtomicBool::new(true),
        });
        let (ready, listed) = mpsc::sync_channel(1);
        let name = stream_name.replace('\0', "");
        let its = link.clone();
        let thread = std::thread::Builder::new()
            .name("minwine-audio".into())
            .spawn(move || server::run(&its, receiver, &name, &ready))
            .map_err(|e| format!("the audio thread: {e}"))?;
        let this = Self { link, thread: Some(thread) };
        match listed.recv_timeout(START) {
            Ok(r) => r?,
            Err(RecvTimeoutError::Timeout) => return Err("PipeWire did not list its devices in time".into()),
            Err(RecvTimeoutError::Disconnected) => return Err("the audio thread ended".into()),
        }
        *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = Some(this.link.clone());
        Ok(this)
    }

    /// The devices now, playback then recording, each in order of arrival.
    pub fn devices(&self) -> Vec<AudioDevice> {
        let table = lock(&self.link.table);
        let mut out: Vec<_> = table.devices.values().map(|l| l.device.clone()).collect();
        out.sort_by_key(|d| (d.direction, d.instance));
        out
    }

    /// The name of the default device of `direction`.
    pub fn default_name(&self, direction: Direction) -> Option<String> {
        lock(&self.link.table).default_name(direction)
    }

    /// The changes since the start or the last drain.
    pub fn drain_events(&self) -> Vec<AudioEvent> {
        std::mem::take(&mut lock(&self.link.table).events)
    }
}

/// Stop (D232's `ObjectsDestroyed` phase). The platform closes every stream
/// first (D469); one still open ends here, and its handle then fails every
/// call.
impl Drop for Audio {
    fn drop(&mut self) {
        let mut current = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        // A part that failed to start was never the current one.
        if current.as_ref().is_some_and(|c| Arc::ptr_eq(c, &self.link)) {
            *current = None;
        }
        drop(current);
        let _ = self.link.send(Command::Stop);
        self.link.up.store(false, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What a stream's handle and its process callback share.
#[derive(Debug)]
struct Shared {
    spec: StreamSpec,
    direction: Direction,
    ring: Ring,
    /// Resumed: the callback moves data and counts.
    running: AtomicBool,
    /// The callback is using the ring. With `running` it lets [`Self::hold`]
    /// keep the callback out without the callback ever waiting.
    busy: AtomicBool,
    /// Data was put since the open or the last clear.
    written: AtomicBool,
    /// The scalar gain, as `f32` bits.
    gain: AtomicU32,
    callbacks: AtomicU64,
    frames: AtomicU64,
    underflows: AtomicU64,
    silent_frames: AtomicU64,
    last_callback_ns: AtomicU64,
    /// Non-blocking, close-on-exec; written once per callback (D469).
    wake: OwnedFd,
}

impl Shared {
    fn new(spec: StreamSpec, direction: Direction) -> Result<Self, String> {
        Ok(Self {
            spec,
            direction,
            ring: Ring::new(spec.ring_bytes()).ok_or("no memory for the stream's queue")?,
            running: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            written: AtomicBool::new(false),
            gain: AtomicU32::new(1f32.to_bits()),
            callbacks: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            underflows: AtomicU64::new(0),
            silent_frames: AtomicU64::new(0),
            last_callback_ns: AtomicU64::new(0),
            wake: crate::notify::wake_eventfd().map_err(|e| format!("eventfd: {e}"))?,
        })
    }

    /// The process callback of a playback stream: fill `out` (whole frames)
    /// with the next queued frames and silence. Allocates nothing, takes no
    /// lock, cannot panic.
    fn play(&self, out: &mut [u8]) {
        self.busy.store(true, Ordering::SeqCst);
        let running = self.running.load(Ordering::SeqCst);
        // SAFETY: the one consumer: PipeWire runs a stream's process callback
        // on one thread at a time, and `hold` keeps `clear` away while
        // `busy` is set and `running` was read true.
        let got = if running { unsafe { self.ring.pop(out) } } else { 0 };
        self.busy.store(false, Ordering::SeqCst);
        let (data, rest) = out.split_at_mut(got);
        rest.fill(self.spec.format.silence());
        if !running {
            return;
        }
        self.apply_gain(data);
        let frame = self.spec.frame_bytes() as usize;
        self.frames.fetch_add((data.len() / frame) as u64, Ordering::Relaxed);
        if !rest.is_empty() && self.written.load(Ordering::Relaxed) {
            self.underflows.fetch_add(1, Ordering::Relaxed);
            self.silent_frames.fetch_add((rest.len() / frame) as u64, Ordering::Relaxed);
        }
        self.called();
    }

    /// The process callback of a capture stream: queue `data` (whole
    /// frames). What a full ring cannot take is lost; the platform sees the
    /// ring past the stream's capacity and reports the gap.
    fn record(&self, data: &[u8]) {
        self.busy.store(true, Ordering::SeqCst);
        let running = self.running.load(Ordering::SeqCst);
        if running {
            // SAFETY: the one producer, as in `play`.
            unsafe { self.ring.push(data) };
        }
        self.busy.store(false, Ordering::SeqCst);
        if running {
            self.frames.fetch_add((data.len() / self.spec.frame_bytes() as usize) as u64, Ordering::Relaxed);
            self.called();
        }
    }

    fn called(&self) {
        self.last_callback_ns.store(crate::timer::monotonic_ns(), Ordering::Relaxed);
        self.callbacks.fetch_add(1, Ordering::Release);
        // A full counter (EAGAIN) already wakes the reader; nothing else
        // can fail on a valid eventfd.
        let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
    }

    /// Stop the callback from using the ring, and wait for one that is: at
    /// most the copy of one period. Whether the stream was running.
    fn hold(&self) -> bool {
        let was = self.running.swap(false, Ordering::SeqCst);
        while self.busy.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        was
    }

    fn apply_gain(&self, data: &mut [u8]) {
        let k = f32::from_bits(self.gain.load(Ordering::Relaxed));
        if k != 1.0 {
            let format = self.spec.format;
            for s in data.chunks_exact_mut(format.bytes() as usize) {
                format.scale(s, k);
            }
        }
    }

    fn counters(&self) -> StreamCounters {
        StreamCounters {
            callbacks: self.callbacks.load(Ordering::Acquire),
            frames: self.frames.load(Ordering::Relaxed),
            underflows: self.underflows.load(Ordering::Relaxed),
            silent_frames: self.silent_frames.load(Ordering::Relaxed),
            last_callback_ns: self.last_callback_ns.load(Ordering::Relaxed),
        }
    }
}

/// One guest stream: one PipeWire stream (D468). Usable from any thread. The
/// platform closes it before the audio part stops; after a stop every call
/// fails.
pub struct AudioStream {
    key: u32,
    /// The instance of a fixed stream's device.
    fixed: Option<u32>,
    link: Arc<Link>,
    shared: Arc<Shared>,
    /// Held by every call that uses the ring or `running`: the guest's side
    /// is one side.
    side: Mutex<()>,
}

impl std::fmt::Debug for AudioStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioStream")
            .field("key", &self.key)
            .field("fixed", &self.fixed)
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

impl AudioStream {
    /// Open a paused stream of `spec` on `target`, its channels at
    /// `positions` (one per channel), and wait until PipeWire runs it.
    pub fn open(
        direction: Direction,
        target: Target,
        spec: StreamSpec,
        positions: &[Position],
    ) -> Result<Self, String> {
        spec.check()?;
        if positions.len() != spec.channels as usize {
            return Err(format!("{} positions for {} channels", positions.len(), spec.channels));
        }
        let link = CURRENT.read().unwrap_or_else(PoisonError::into_inner).clone().ok_or("audio is not started")?;
        let fixed = {
            let table = lock(&link.table);
            match target {
                Target::Default => {
                    table.default(direction).ok_or("no default device of that direction")?;
                    None
                }
                Target::Device(i) => {
                    let listed = table.devices.get(&i).filter(|l| l.device.direction == direction);
                    Some((i, listed.ok_or("no device of that direction")?.target.clone()))
                }
            }
        };
        let shared = Arc::new(Shared::new(spec, direction)?);
        let key = link.keys.fetch_add(1, Ordering::Relaxed) + 1;
        let (opened, answer) = mpsc::sync_channel(1);
        let instance = fixed.as_ref().map(|f| f.0);
        // From here a failure drops `this`, which closes the stream.
        let this = Self { key, fixed: instance, link, shared, side: Mutex::new(()) };
        let shared = this.shared.clone();
        this.link.send(Command::Open { key, fixed, shared, positions: positions.to_vec(), opened })?;
        match answer.recv_timeout(OPEN) {
            Ok(r) => r.map(|()| this),
            Err(RecvTimeoutError::Timeout) => Err("PipeWire did not run the stream in time".into()),
            Err(RecvTimeoutError::Disconnected) => Err(STOPPED.into()),
        }
    }

    /// The guest's side of the ring, while the part is up.
    fn side(&self) -> Result<MutexGuard<'_, ()>, String> {
        if self.link.up.load(Ordering::Acquire) { Ok(lock(&self.side)) } else { Err(STOPPED.into()) }
    }

    /// An opaque key for [`AudioEvent::StreamDeviceLost`]; never
    /// guest-visible.
    pub fn key(&self) -> u32 {
        self.key
    }

    pub fn direction(&self) -> Direction {
        self.shared.direction
    }

    pub fn spec(&self) -> StreamSpec {
        self.shared.spec
    }

    /// The eventfd the callback writes (non-blocking, close-on-exec), for
    /// the runtime's relay (D469).
    pub fn wake_fd(&self) -> BorrowedFd<'_> {
        self.shared.wake.as_fd()
    }

    /// Read and reset the eventfd's count (0 when nothing ran since).
    pub fn drain_wakes(&self) -> Result<u64, String> {
        crate::notify::drain(&self.shared.wake).map_err(|e| e.to_string())
    }

    /// The callback counters now.
    pub fn counters(&self) -> StreamCounters {
        self.shared.counters()
    }

    /// Queue `bytes` (whole frames) on a playback stream: all of them, or
    /// none and an error.
    pub fn put(&self, bytes: &[u8]) -> Result<(), String> {
        let spec = self.shared.spec;
        if self.shared.direction != Direction::Playback {
            return Err("put on a capture stream".into());
        }
        if !bytes.len().is_multiple_of(spec.frame_bytes() as usize) {
            return Err("not whole frames".into());
        }
        let _side = self.side()?;
        if bytes.len() > spec.ring_bytes() - self.shared.ring.queued() {
            return Err("the stream's queue is full".into());
        }
        // SAFETY: the producer's side is held.
        unsafe { self.shared.ring.push(bytes) };
        self.shared.written.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Take up to `out.len()` bytes (whole frames) of a capture stream's
    /// data: the bytes taken.
    pub fn get(&self, out: &mut [u8]) -> Result<usize, String> {
        if self.shared.direction != Direction::Recording {
            return Err("get on a playback stream".into());
        }
        let len = out.len() - out.len() % self.shared.spec.frame_bytes() as usize;
        let _side = self.side()?;
        // SAFETY: the consumer's side is held.
        let got = unsafe { self.shared.ring.pop(&mut out[..len]) };
        self.shared.apply_gain(&mut out[..got]);
        Ok(got)
    }

    /// The bytes queued: for playback, the guest's frames the callback has
    /// not taken yet (D468's padding); for capture, those ready to get.
    pub fn queued_bytes(&self) -> Result<usize, String> {
        let _side = self.side()?;
        Ok(self.shared.ring.queued())
    }

    /// Drop everything queued; a playback stream counts underflows again
    /// only once written to. What the callback took still plays.
    pub fn clear(&self) -> Result<(), String> {
        let _side = self.side()?;
        let was = self.shared.hold();
        // SAFETY: the guest's side is held, and `hold` keeps the callback
        // out of the ring until `running` is set again.
        unsafe { self.shared.ring.clear() };
        self.shared.written.store(false, Ordering::Relaxed);
        self.shared.running.store(was, Ordering::SeqCst);
        Ok(())
    }

    /// Pause: no frame moves after this returns, and no callback is counted.
    pub fn pause(&self) -> Result<(), String> {
        let _side = self.side()?;
        self.shared.hold();
        self.link.send(Command::Pause(self.key))
    }

    pub fn resume(&self) -> Result<(), String> {
        let _side = self.side()?;
        self.link.send(Command::Resume(self.key))?;
        self.shared.running.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Is the stream resumed?
    pub fn running(&self) -> bool {
        self.shared.running.load(Ordering::Relaxed)
    }

    /// Scale the stream's samples (1.0: unchanged), those queued included.
    pub fn set_gain(&self, gain: f32) -> Result<(), String> {
        let _side = self.side()?;
        self.shared.gain.store(gain.to_bits(), Ordering::Relaxed);
        Ok(())
    }

    /// The format of the device under the stream now (it changes when a
    /// following stream moves).
    pub fn device_format(&self) -> Result<DeviceFormat, String> {
        let _side = self.side()?;
        let table = lock(&self.link.table);
        let listed = match self.fixed {
            Some(i) => table.devices.get(&i),
            None => table.default(self.shared.direction),
        };
        listed.map(|l| l.device.format).ok_or_else(|| "the stream has no device".into())
    }

    /// Close: the same as dropping the handle.
    pub fn close(self) {
        drop(self);
    }
}

impl Drop for AudioStream {
    fn drop(&mut self) {
        let _ = self.link.send(Command::Close(self.key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S16: StreamSpec = StreamSpec { format: SampleFormat::S16, channels: 2, freq: 48000 };

    fn shared(direction: Direction, spec: StreamSpec) -> Shared {
        Shared::new(spec, direction).unwrap()
    }

    fn push(s: &Shared, bytes: &[u8]) {
        // SAFETY: one thread.
        assert_eq!(unsafe { s.ring.push(bytes) }, bytes.len());
        s.written.store(true, Ordering::Relaxed);
    }

    #[test]
    fn a_period_is_ten_milliseconds_rounded_up() {
        for (freq, frames) in [(48_000, 480), (44_100, 441), (22_050, 221), (96_000, 960), (1000, 10)] {
            assert_eq!(period_frames(freq), frames);
        }
        assert_eq!(S16.period_bytes(), 1920);
        assert_eq!(S16.ring_bytes() % S16.frame_bytes() as usize, 0);
    }

    #[test]
    fn specs_out_of_range_are_refused() {
        let ok = StreamSpec { format: SampleFormat::U8, channels: 1, freq: 8000 };
        assert!(ok.check().is_ok());
        assert!(StreamSpec { channels: 0, ..ok }.check().is_err());
        assert!(StreamSpec { channels: 9, ..ok }.check().is_err());
        assert!(StreamSpec { freq: 0, ..ok }.check().is_err());
        assert!(StreamSpec { freq: u32::MAX, ..ok }.check().is_err());
    }

    #[test]
    fn an_underflow_counts_only_while_running_and_written() {
        let s = shared(Direction::Playback, S16);
        let mut out = [1u8; 400];
        s.play(&mut out);
        assert_eq!(out, [0; 400], "paused: silence");
        assert_eq!(s.counters(), StreamCounters::default(), "paused: no callback");
        s.running.store(true, Ordering::Relaxed);
        s.play(&mut out);
        assert_eq!((s.counters().callbacks, s.counters().underflows), (1, 0), "never written");
        push(&s, &[7; 400]);
        s.play(&mut out);
        let c = s.counters();
        assert_eq!((out, c.frames, c.underflows, c.silent_frames), ([7; 400], 100, 0, 0));
        // 30 frames short.
        push(&s, &[7; 280]);
        s.play(&mut out);
        let c = s.counters();
        assert_eq!((c.frames, c.underflows, c.silent_frames), (170, 1, 30));
        assert!(out[..280].iter().all(|b| *b == 7) && out[280..].iter().all(|b| *b == 0));
        assert_eq!(s.ring.queued(), 0, "the last frames go too");
        assert!(c.last_callback_ns > 0);
        assert_eq!(crate::notify::drain(&s.wake).unwrap(), c.callbacks, "one eventfd write per callback");
    }

    #[test]
    fn a_held_stream_keeps_its_data_and_plays_silence() {
        let s = shared(Direction::Playback, S16);
        s.running.store(true, Ordering::Relaxed);
        push(&s, &[7; 400]);
        assert!(s.hold());
        assert!(!s.hold(), "already held");
        let mut out = [1u8; 400];
        s.play(&mut out);
        assert_eq!((out, s.ring.queued()), ([0; 400], 400));
        let eight = shared(Direction::Playback, StreamSpec { format: SampleFormat::U8, ..S16 });
        eight.play(&mut out);
        assert_eq!(out, [0x80; 400], "unsigned silence");
    }

    #[test]
    fn capture_counts_what_arrives_while_running() {
        let s = shared(Direction::Recording, S16);
        s.record(&[1; 400]);
        assert_eq!((s.ring.queued(), s.counters().frames), (0, 0));
        s.running.store(true, Ordering::Relaxed);
        s.record(&[1; 400]);
        s.record(&[]);
        assert_eq!((s.ring.queued(), s.counters().frames, s.counters().callbacks), (400, 100, 2));
        // Past the ring's end the rest is lost, not the callback.
        s.record(&vec![1; S16.ring_bytes()]);
        assert_eq!(s.ring.queued(), S16.ring_bytes());
    }

    #[test]
    fn gain_scales_each_format() {
        let half = |f: SampleFormat, mut bytes: Vec<u8>| {
            f.scale(&mut bytes, 0.5);
            bytes
        };
        assert_eq!(half(SampleFormat::U8, vec![228]), [178]);
        assert_eq!(half(SampleFormat::S8, vec![-100i8 as u8]), [-50i8 as u8]);
        assert_eq!(half(SampleFormat::S16, (-30000i16).to_le_bytes().into()), (-15000i16).to_le_bytes());
        assert_eq!(half(SampleFormat::S32, i32::MIN.to_le_bytes().into()), (i32::MIN / 2).to_le_bytes());
        assert_eq!(half(SampleFormat::F32, 0.5f32.to_le_bytes().into()), 0.25f32.to_le_bytes());
        let mut loud = 30000i16.to_le_bytes();
        SampleFormat::S16.scale(&mut loud, 2.0);
        assert_eq!(loud, i16::MAX.to_le_bytes(), "integers saturate");
        let s = shared(Direction::Playback, S16);
        s.running.store(true, Ordering::Relaxed);
        s.gain.store(0.5f32.to_bits(), Ordering::Relaxed);
        push(&s, &1000i16.to_le_bytes().repeat(2));
        let mut out = [0; 4];
        s.play(&mut out);
        assert_eq!(out[..2], 500i16.to_le_bytes());
    }

    #[test]
    fn a_stream_cannot_open_before_audio_starts() {
        let both = [Position::FrontLeft, Position::FrontRight];
        let e = AudioStream::open(Direction::Playback, Target::Default, S16, &both).unwrap_err();
        assert_eq!(e, "audio is not started");
        let e = AudioStream::open(Direction::Playback, Target::Default, S16, &[Position::Mono]).unwrap_err();
        assert!(e.contains("1 positions for 2 channels"), "{e}");
    }
}
