//! The SDL owner's audio part and the audio stream handle (M9 Task 31,
//! D467, D468, D469): SDL's audio subsystem on the original main thread,
//! started on demand without video, its device events turned into owned
//! records, and a `Send + Sync` stream handle that runtime threads use
//! directly. No SDL pointer leaves `sys`.
//!
//! Threads (D467):
//! - the original main thread ([`Owner::start_audio`], the pump,
//!   [`Owner::stop_audio`]) initializes and quits the subsystem and turns its
//!   events into [`AudioEvent`]s;
//! - any runtime thread opens, feeds, reads, pauses and closes an
//!   [`AudioStream`]. Every SDL function the handle calls is documented by
//!   SDL 3.4.20 as safe from any thread; `SDL_UnlockAudioStream`, the one
//!   audio function that is not, is never called;
//! - SDL's device threads run only the stream callback, which touches the
//!   handle's atomics and its eventfd and nothing else (D468).
//!
//! SDL instance ids appear in these records as opaque `u32` keys for the
//! platform's endpoint table. They are never guest-visible (D467).

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_int, c_void};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard};

use sdl3_sys::audio::{self as au, SDL_AudioDeviceID, SDL_AudioFormat, SDL_AudioSpec, SDL_AudioStream};
use sdl3_sys::events::SDL_Event;

use super::{Owner, c_string, default_signals, last_error};

/// The audio subsystem's generation while it is up, 0 while it is down.
/// A stream records the generation it was opened in and calls SDL only
/// while the gate still holds it: `SDL_QuitSubSystem(SDL_INIT_AUDIO)`
/// destroys every stream that still exists (`SDL_QuitAudio`), so a handle
/// that outlived the subsystem must not touch its pointer again. The quit
/// happens under the write lock, so no stream call is in flight then.
static GATE: RwLock<u64> = RwLock::new(0);
/// The last generation handed out.
static GENERATIONS: AtomicU64 = AtomicU64::new(0);

fn gate() -> RwLockReadGuard<'static, u64> {
    GATE.read().unwrap_or_else(PoisonError::into_inner)
}

/// A device's direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Playback,
    Recording,
}

impl Direction {
    fn from_recording(recording: bool) -> Self {
        if recording { Self::Recording } else { Self::Playback }
    }

    fn index(self) -> usize {
        match self {
            Self::Playback => 0,
            Self::Recording => 1,
        }
    }

    /// SDL's "the default device" id for this direction.
    fn default_id(self) -> SDL_AudioDeviceID {
        match self {
            Self::Playback => au::SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK,
            Self::Recording => au::SDL_AUDIO_DEVICE_DEFAULT_RECORDING,
        }
    }
}

/// The sample formats a stream's guest side may have (D468; 24-bit packed
/// samples are widened by the platform's copy before they reach SDL).
/// Native-endian (little-endian on x86-64), as SDL's unsuffixed names.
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

    /// SDL's `SDL_AudioFormat` value.
    pub fn sdl(self) -> u32 {
        self.to_sdl().0
    }

    fn to_sdl(self) -> SDL_AudioFormat {
        match self {
            Self::U8 => au::SDL_AUDIO_U8,
            Self::S8 => au::SDL_AUDIO_S8,
            Self::S16 => au::SDL_AUDIO_S16,
            Self::S32 => au::SDL_AUDIO_S32,
            Self::F32 => au::SDL_AUDIO_F32,
        }
    }

    /// The format of an `SDL_AudioFormat` value, `None` for one outside
    /// this set (a big-endian format, say).
    pub fn from_sdl(v: u32) -> Option<Self> {
        [Self::U8, Self::S8, Self::S16, Self::S32, Self::F32].into_iter().find(|f| f.sdl() == v)
    }
}

/// A stream's guest-side format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StreamSpec {
    pub format: SampleFormat,
    /// 1 to 8, SDL's channel layouts.
    pub channels: u32,
    /// Frames per second, at least 1.
    pub freq: u32,
}

/// The most channels SDL lays out (its channel layouts end at 7.1).
pub const MAX_CHANNELS: u32 = 8;

impl StreamSpec {
    /// Bytes per frame.
    pub fn frame_bytes(&self) -> u32 {
        self.format.bytes() * self.channels
    }

    fn check(&self) -> Result<(), String> {
        if !(1..=MAX_CHANNELS).contains(&self.channels) {
            return Err(format!("{} channels: SDL takes 1 to {MAX_CHANNELS}", self.channels));
        }
        if self.freq == 0 || i32::try_from(self.freq).is_err() {
            return Err(format!("sample rate {}", self.freq));
        }
        Ok(())
    }

    fn to_sdl(self) -> SDL_AudioSpec {
        SDL_AudioSpec { format: self.format.to_sdl(), channels: self.channels as c_int, freq: self.freq as c_int }
    }
}

/// SDL's choice of format for a device (`SDL_GetAudioDeviceFormat`). It is
/// SDL's, not a measurement of the server or the hardware (D467: the
/// Task 31 spike saw 44100 Hz reported for a 48000 Hz graph).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeviceFormat {
    /// SDL's `SDL_AudioFormat` value.
    pub sdl_format: u32,
    /// The same, when it is one of [`SampleFormat`]'s.
    pub format: Option<SampleFormat>,
    pub channels: u32,
    pub freq: u32,
    /// SDL's device buffer, in sample frames.
    pub sample_frames: u32,
}

impl DeviceFormat {
    fn from_sdl(spec: &SDL_AudioSpec, frames: c_int) -> Self {
        Self {
            sdl_format: spec.format.0,
            format: SampleFormat::from_sdl(spec.format.0),
            channels: u32::try_from(spec.channels).unwrap_or(0),
            freq: u32::try_from(spec.freq).unwrap_or(0),
            sample_frames: u32::try_from(frames).unwrap_or(0),
        }
    }

    /// The format SDL reports for `devid` (physical, logical or a default
    /// id), `None` when SDL knows no such device.
    fn query(devid: SDL_AudioDeviceID) -> Option<Self> {
        let mut spec = SDL_AudioSpec::default();
        let mut frames: c_int = 0;
        // SAFETY: valid output pointers for the call; SDL documents this
        // function as safe from any thread.
        if unsafe { au::SDL_GetAudioDeviceFormat(devid, &mut spec, &mut frames) } {
            Some(Self::from_sdl(&spec, frames))
        } else {
            None
        }
    }
}

/// SDL's device buffer, in sample frames: 10 ms at 48000 Hz, Windows'
/// shared-mode engine period at its default mix rate (D939). Each SDL
/// callback is one engine period for mmdevapi (D483 item 5), so WASAPI's
/// events come every 10 ms, as on Windows.
pub const DEVICE_SAMPLE_FRAMES: u32 = 480;
/// [`DEVICE_SAMPLE_FRAMES`] as `SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES` takes it.
const DEVICE_SAMPLE_FRAMES_HINT: &CStr = c"480";

/// One physical device as SDL lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    /// SDL's instance id: a key for the platform's table only, never a
    /// guest identity (D467). A device that comes back has a new one.
    pub instance: u32,
    pub direction: Direction,
    /// The name SDL reports (PipeWire's node description).
    pub name: String,
    pub format: DeviceFormat,
}

/// An owned audio record from a pump.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioEvent {
    /// A physical device appeared (not reported for the devices present
    /// at [`Owner::start_audio`], which [`Owner::audio_devices`] lists).
    Added(AudioDevice),
    /// A physical device went.
    Removed { instance: u32, direction: Direction },
    /// SDL changed a physical device's format; `None` when it went before
    /// it could be read.
    FormatChanged { instance: u32, direction: Direction, format: Option<DeviceFormat> },
    /// The default device of `direction` is now the one named `name`
    /// (`None`: no default). SDL raises no event for this; the pump reads
    /// the name each time (D467).
    DefaultChanged { direction: Direction, name: Option<String> },
    /// The device under stream `key` ([`AudioStream::key`]) went: SDL's
    /// removal of that stream's logical device. SDL sends it for a stream
    /// opened on a fixed device, never for one following the default,
    /// which SDL migrates instead.
    StreamDeviceLost { key: u32, direction: Direction },
    /// The device under stream `key` changed format (a migration of a
    /// following stream, or the device's own change); SDL converts to it.
    StreamFormatChanged { key: u32, direction: Direction },
}

/// The audio part's state on the owner thread.
#[derive(Debug)]
pub(super) struct Part {
    driver: String,
    /// The physical devices present, by instance id.
    known: BTreeMap<u32, Direction>,
    /// The default device names as last read, per direction.
    defaults: [Option<String>; 2],
    events: Vec<AudioEvent>,
}

/// The physical devices SDL lists for `direction`, in instance-id order
/// (arrival order). A device that goes while it is read is left out.
fn devices(direction: Direction) -> Vec<AudioDevice> {
    let mut n: c_int = 0;
    let list = match direction {
        // SAFETY: a valid count pointer; SDL allocates the array.
        Direction::Playback => unsafe { au::SDL_GetAudioPlaybackDevices(&mut n) },
        // SAFETY: as above.
        Direction::Recording => unsafe { au::SDL_GetAudioRecordingDevices(&mut n) },
    };
    if list.is_null() {
        return Vec::new();
    }
    // SAFETY: SDL returned `n` initialized ids at `list`, freed below.
    let mut ids = unsafe { std::slice::from_raw_parts(list, n.max(0) as usize) }.to_vec();
    // SAFETY: the array SDL allocated above, no longer used.
    unsafe { sdl3_sys::stdinc::SDL_free(list.cast()) };
    ids.sort_by_key(|d| d.0);
    ids.into_iter().filter_map(|d| device(d, direction)).collect()
}

/// Physical device `devid`'s record, `None` when SDL no longer knows it.
fn device(devid: SDL_AudioDeviceID, direction: Direction) -> Option<AudioDevice> {
    if !au::SDL_IsAudioDevicePhysical(devid) {
        return None;
    }
    let name = device_name(devid)?;
    let format = DeviceFormat::query(devid)?;
    Some(AudioDevice { instance: devid.0, direction, name, format })
}

/// SDL's name for `devid` (a default id gives the current default's).
fn device_name(devid: SDL_AudioDeviceID) -> Option<String> {
    // SAFETY: any id is valid input; SDL returns a persistent string or
    // null, copied at once.
    let p = unsafe { au::SDL_GetAudioDeviceName(devid) };
    (!p.is_null()).then(|| c_string(p))
}

impl Owner {
    /// Start the audio part (D467) with SDL's PipeWire driver and no
    /// fallback; again, the driver name. `stream_name` names the streams in
    /// mixers (`SDL_HINT_AUDIO_DEVICE_STREAM_NAME`). The devices present
    /// at start are recorded: [`Owner::audio_devices`] lists them and the
    /// pump reports only changes from them.
    pub fn start_audio(&mut self, stream_name: &str) -> Result<String, String> {
        if let Some(part) = &self.audio {
            return Ok(part.driver.clone());
        }
        // SAFETY: only the process-main owner initializes SDL for this run.
        unsafe { sdl3_sys::main::SDL_SetMainReady() };
        default_signals()?;
        // SAFETY: static valid C strings, copied by SDL.
        if !unsafe { sdl3_sys::hints::SDL_SetHint(sdl3_sys::hints::SDL_HINT_AUDIO_DRIVER, c"pipewire".as_ptr()) } {
            return Err(format!("SDL_SetHint failed: {}", last_error()));
        }
        // Windows' shared-mode engine period, 10 ms, as SDL's device buffer
        // (D939). The hint is read when SDL adds or opens a physical device,
        // so it is set before the subsystem lists any. SDL refuses it only
        // when `SDL_AUDIO_DEVICE_SAMPLE_FRAMES` is in the environment: the
        // user's figure then stands, and mmdevapi reports whatever buffer
        // SDL took (D483 item 5).
        // SAFETY: a static hint name and a static valid C string, copied by SDL.
        let _ = unsafe {
            sdl3_sys::hints::SDL_SetHint(
                sdl3_sys::hints::SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES,
                DEVICE_SAMPLE_FRAMES_HINT.as_ptr(),
            )
        };
        let name = CString::new(stream_name.replace('\0', "")).map_err(|_| "NUL in stream name")?;
        // SAFETY: a static hint name and a valid C string, copied by SDL.
        if !unsafe { sdl3_sys::hints::SDL_SetHint(sdl3_sys::hints::SDL_HINT_AUDIO_DEVICE_STREAM_NAME, name.as_ptr()) } {
            return Err(format!("SDL_SetHint failed: {}", last_error()));
        }
        let mut gate = GATE.write().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: owner thread, no pointer arguments; audio is on demand.
        if !unsafe { sdl3_sys::init::SDL_InitSubSystem(sdl3_sys::init::SDL_INIT_AUDIO) } {
            return Err(last_error());
        }
        // SAFETY: the subsystem was just initialized; a static string or null.
        let driver = c_string(unsafe { au::SDL_GetCurrentAudioDriver() });
        if driver != "pipewire" {
            // SAFETY: quit exactly the subsystem initialized above.
            unsafe { sdl3_sys::init::SDL_QuitSubSystem(sdl3_sys::init::SDL_INIT_AUDIO) };
            return Err(format!("required PipeWire SDL audio driver, got {driver:?}"));
        }
        *gate = GENERATIONS.fetch_add(1, Ordering::Relaxed) + 1;
        drop(gate);
        let mut part =
            Part { driver: driver.clone(), known: BTreeMap::new(), defaults: [None, None], events: Vec::new() };
        for direction in [Direction::Playback, Direction::Recording] {
            for d in devices(direction) {
                part.known.insert(d.instance, direction);
            }
            part.defaults[direction.index()] = device_name(direction.default_id());
        }
        self.audio = Some(part);
        Ok(driver)
    }

    /// Is the audio part on?
    pub fn audio_started(&self) -> bool {
        self.audio.is_some()
    }

    /// The physical devices SDL lists now, playback then recording, each in
    /// instance-id order; empty while the part is off.
    pub fn audio_devices(&self) -> Vec<AudioDevice> {
        if self.audio.is_none() {
            return Vec::new();
        }
        let mut out = devices(Direction::Playback);
        out.extend(devices(Direction::Recording));
        out
    }

    /// The name of the default device of `direction` as the last pump (or
    /// the start) read it.
    pub fn audio_default(&self, direction: Direction) -> Option<String> {
        self.audio.as_ref().and_then(|p| p.defaults[direction.index()].clone())
    }

    /// The audio records of the pumps since the last drain.
    pub fn drain_audio_events(&mut self) -> Vec<AudioEvent> {
        self.audio.as_mut().map(|p| std::mem::take(&mut p.events)).unwrap_or_default()
    }

    /// SDL's audio device events as owned records: `true` when `event` was one.
    pub(super) fn audio_event(&mut self, kind: u32, event: &SDL_Event) -> bool {
        use sdl3_sys::events::*;
        let Some(part) = self.audio.as_mut() else { return false };
        if kind != SDL_EVENT_AUDIO_DEVICE_ADDED.0
            && kind != SDL_EVENT_AUDIO_DEVICE_REMOVED.0
            && kind != SDL_EVENT_AUDIO_DEVICE_FORMAT_CHANGED.0
        {
            return false;
        }
        // SAFETY: the types above identify an SDL_AudioDeviceEvent.
        let a = unsafe { event.adevice };
        let direction = Direction::from_recording(a.recording);
        let physical = au::SDL_IsAudioDevicePhysical(a.which);
        let which = a.which.0;
        if kind == SDL_EVENT_AUDIO_DEVICE_ADDED.0 {
            // SDL announces physical devices only; the ones present at start
            // were listed then.
            if physical
                && !part.known.contains_key(&which)
                && let Some(d) = device(a.which, direction)
            {
                part.known.insert(which, direction);
                part.events.push(AudioEvent::Added(d));
            }
        } else if kind == SDL_EVENT_AUDIO_DEVICE_REMOVED.0 {
            if !physical {
                part.events.push(AudioEvent::StreamDeviceLost { key: which, direction });
            } else if part.known.remove(&which).is_some() {
                part.events.push(AudioEvent::Removed { instance: which, direction });
            }
        } else if !physical {
            part.events.push(AudioEvent::StreamFormatChanged { key: which, direction });
        } else if part.known.contains_key(&which) {
            let format = DeviceFormat::query(a.which);
            part.events.push(AudioEvent::FormatChanged { instance: which, direction, format });
        }
        true
    }

    /// After a poll: the default device names, read because SDL raises no
    /// event when they change (D467).
    pub(super) fn audio_polled(&mut self) {
        let Some(part) = self.audio.as_mut() else { return };
        for direction in [Direction::Playback, Direction::Recording] {
            let name = device_name(direction.default_id());
            let last = &mut part.defaults[direction.index()];
            if *last != name {
                last.clone_from(&name);
                part.events.push(AudioEvent::DefaultChanged { direction, name });
            }
        }
    }

    /// Quit the audio subsystem (D232's `ObjectsDestroyed` phase). The
    /// platform closes every stream first (D469: `stop_platform` before the
    /// quit). A stream still open here is destroyed by SDL, and its handle
    /// then fails every call and touches no SDL state when dropped.
    pub fn stop_audio(&mut self) {
        let Some(part) = self.audio.take() else { return };
        let mut gate = GATE.write().unwrap_or_else(PoisonError::into_inner);
        *gate = 0;
        // SAFETY: quit exactly the subsystem `start_audio` initialized; no
        // stream call is in flight (the gate's write lock), and SDL's
        // device threads, joined here, run only callbacks that take no lock
        // of ours.
        unsafe { sdl3_sys::init::SDL_QuitSubSystem(sdl3_sys::init::SDL_INIT_AUDIO) };
        drop(gate);
        drop(part);
    }
}

/// Which device a stream opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The default of the stream's direction: SDL moves the stream when
    /// the default changes (a *following* stream, D468).
    Default,
    /// Physical device `instance` ([`AudioDevice::instance`]): a *fixed*
    /// stream, lost with its device.
    Device(u32),
}

/// A snapshot of a stream's callback counters (D468).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamCounters {
    /// Callbacks run.
    pub callbacks: u64,
    /// Playback: frames SDL asked for that the stream had (an upper bound,
    /// SDL's request may overestimate a little). Capture: frames SDL put.
    pub frames: u64,
    /// Playback callbacks that asked for more than the stream could give
    /// while it was running and had been written to: exact.
    pub underflows: u64,
    /// The frames those callbacks were short: an upper bound.
    pub silent_frames: u64,
    /// `CLOCK_MONOTONIC` of the latest callback, in ns; 0 before the first.
    pub last_callback_ns: u64,
}

/// The block the callback shares with its handle: atomics and the eventfd
/// only. Freed only after the callback is detached and the stream
/// destroyed (the handle holds the last reference then).
#[derive(Debug)]
struct Shared {
    /// The stream's logical device is resumed.
    running: AtomicBool,
    /// Data was put since the open or the last clear.
    written: AtomicBool,
    callbacks: AtomicU64,
    frames: AtomicU64,
    underflows: AtomicU64,
    silent_frames: AtomicU64,
    last_callback_ns: AtomicU64,
    /// Bytes per frame of the guest side (both callbacks count in it).
    frame_bytes: u64,
    /// Non-blocking, close-on-exec; written once per callback (D469).
    wake: OwnedFd,
}

impl Shared {
    /// A playback request of `total` bytes (the guest side's), of which
    /// SDL found `additional` missing, with `queued` bytes queued. The
    /// shortfall is SDL's own `additional` (which also counts frames held
    /// back for the resampler) or, by D468's rule, what the request exceeds
    /// the queue by, whichever is larger. Allocates nothing, takes no lock,
    /// cannot panic.
    fn on_playback(&self, additional: i64, total: i64, queued: i64) {
        let total = total.max(0);
        let short = additional.max(total.saturating_sub(queued.max(0))).clamp(0, total);
        let fb = self.frame_bytes.max(1);
        let taken = (total - short) as u64 / fb;
        self.frames.fetch_add(taken, Ordering::Relaxed);
        if short > 0 && self.running.load(Ordering::Relaxed) && self.written.load(Ordering::Relaxed) {
            self.underflows.fetch_add(1, Ordering::Relaxed);
            self.silent_frames.fetch_add((short as u64).div_ceil(fb), Ordering::Relaxed);
        }
        self.called();
    }

    /// A capture delivery of `added` bytes (the guest side's).
    fn on_capture(&self, added: i64) {
        self.frames.fetch_add(added.max(0) as u64 / self.frame_bytes.max(1), Ordering::Relaxed);
        self.called();
    }

    fn called(&self) {
        self.last_callback_ns.store(crate::timer::monotonic_ns(), Ordering::Relaxed);
        self.callbacks.fetch_add(1, Ordering::Release);
        // A full counter (EAGAIN) already wakes the reader; nothing else
        // can fail on a valid eventfd.
        let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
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

/// SDL's get-callback of a playback stream, on SDL's device thread with
/// the stream lock held (D468).
unsafe extern "C" fn playback_callback(
    userdata: *mut c_void,
    stream: *mut SDL_AudioStream,
    additional: c_int,
    total: c_int,
) {
    // SAFETY: `userdata` is the handle's `Shared`, kept alive by the handle
    // until this callback is detached (which waits for a running call, as
    // SDL documents) and the stream destroyed.
    let shared = unsafe { &*userdata.cast::<Shared>() };
    // SAFETY: SDL's live stream; its lock is recursive and already held.
    let queued = unsafe { au::SDL_GetAudioStreamQueued(stream) };
    shared.on_playback(i64::from(additional), i64::from(total), i64::from(queued));
}

/// SDL's put-callback of a capture stream, as above.
unsafe extern "C" fn capture_callback(
    userdata: *mut c_void,
    _stream: *mut SDL_AudioStream,
    additional: c_int,
    _total: c_int,
) {
    // SAFETY: as in `playback_callback`.
    let shared = unsafe { &*userdata.cast::<Shared>() };
    shared.on_capture(i64::from(additional));
}

/// One guest stream: one SDL logical device with one bound SDL audio
/// stream (D468). Usable from any thread; every call goes to an SDL
/// function documented as safe from any thread. It works while the audio
/// subsystem it was opened in is up; the platform closes it before
/// [`Owner::stop_audio`], and after a stop every call fails.
pub struct AudioStream {
    stream: *mut SDL_AudioStream,
    /// The logical device: never leaves `sys` except as [`AudioStream::key`].
    device: SDL_AudioDeviceID,
    direction: Direction,
    spec: StreamSpec,
    generation: u64,
    shared: Arc<Shared>,
}

// SAFETY: the handle owns its SDL stream and logical device; the pointer is
// never handed out. Every SDL function it calls is documented by SDL 3.4.20
// as safe from any thread (the stream's own mutex serializes them), and the
// pointer stays valid for the handle's life: it is destroyed only by the
// handle's drop, or by SDL's audio quit, which happens under the gate's
// write lock and makes every later call a no-op. `Shared` is atomics and an
// fd.
unsafe impl Send for AudioStream {}
// SAFETY: as for `Send`: shared calls take `&self` and SDL serializes them
// on the stream's mutex.
unsafe impl Sync for AudioStream {}

impl std::fmt::Debug for AudioStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioStream")
            .field("key", &self.device.0)
            .field("direction", &self.direction)
            .field("spec", &self.spec)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

impl AudioStream {
    /// Open a stream: a new logical device on `target`, an SDL stream with
    /// `spec` on the guest side and the device's format on the other, the
    /// optional channel map on the guest side (one entry per channel, SDL's
    /// meaning), bound, with its callback, paused. Anything made is undone
    /// on a failure.
    pub fn open(
        direction: Direction,
        target: Target,
        spec: StreamSpec,
        channel_map: Option<&[i32]>,
    ) -> Result<Self, String> {
        spec.check()?;
        if let Some(m) = channel_map
            && m.len() != spec.channels as usize
        {
            return Err(format!("a channel map of {} for {} channels", m.len(), spec.channels));
        }
        let gate = gate();
        let generation = *gate;
        if generation == 0 {
            return Err("audio is not started".into());
        }
        let devid = match target {
            Target::Default => direction.default_id(),
            Target::Device(id) => {
                let id = SDL_AudioDeviceID(id);
                let playback = au::SDL_IsAudioDevicePlayback(id);
                if !au::SDL_IsAudioDevicePhysical(id) || playback != (direction == Direction::Playback) {
                    return Err("not a physical device of that direction".into());
                }
                id
            }
        };
        let wake = crate::notify::wake_eventfd().map_err(|e| format!("eventfd: {e}"))?;
        let shared = Arc::new(Shared {
            running: AtomicBool::new(false),
            written: AtomicBool::new(false),
            callbacks: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            underflows: AtomicU64::new(0),
            silent_frames: AtomicU64::new(0),
            last_callback_ns: AtomicU64::new(0),
            frame_bytes: u64::from(spec.frame_bytes()),
            wake,
        });
        // The stream's own format as SDL's hint (D473): a physical device
        // not yet open opens in it, so equal rates need no resampling in SDL
        // and nothing is held back; an open device keeps its format and SDL
        // converts (D468).
        let hint = spec.to_sdl();
        // SAFETY: a device id and a valid spec, read by SDL during the call;
        // safe from any thread.
        let device = unsafe { au::SDL_OpenAudioDevice(devid, &hint) };
        if device.0 == 0 {
            return Err(last_error());
        }
        let close_device = |e: String| {
            // SAFETY: the logical device opened above, closed once, here.
            unsafe { au::SDL_CloseAudioDevice(device) };
            e
        };
        // Paused before anything is bound: no callback runs until a resume.
        // SAFETY: the logical device opened above.
        if !unsafe { au::SDL_PauseAudioDevice(device) } {
            return Err(close_device(last_error()));
        }
        let Some(dev) = DeviceFormat::query(device) else { return Err(close_device(last_error())) };
        let device_spec = SDL_AudioSpec {
            format: SDL_AudioFormat(dev.sdl_format),
            channels: dev.channels as c_int,
            freq: dev.freq as c_int,
        };
        let guest = spec.to_sdl();
        let (src, dst) = match direction {
            Direction::Playback => (&guest, &device_spec),
            Direction::Recording => (&device_spec, &guest),
        };
        // SAFETY: valid specs, copied by SDL.
        let stream = unsafe { au::SDL_CreateAudioStream(src, dst) };
        if stream.is_null() {
            return Err(close_device(last_error()));
        }
        let this = Self { stream, device, direction, spec, generation, shared };
        // From here a failure drops `this`, which undoes everything. The
        // gate is released first: drop takes it again, and a read lock taken
        // twice on one thread can deadlock behind a waiting writer.
        let fail = |this: Self, gate: RwLockReadGuard<'static, u64>| {
            let e = last_error();
            drop(gate);
            drop(this);
            Err(e)
        };
        if let Some(m) = channel_map {
            let ok = match direction {
                // SAFETY: the stream made above; `m` has `channels` entries
                // and is copied by SDL.
                Direction::Playback => unsafe {
                    au::SDL_SetAudioStreamInputChannelMap(this.stream, m.as_ptr(), m.len() as c_int)
                },
                // SAFETY: as above.
                Direction::Recording => unsafe {
                    au::SDL_SetAudioStreamOutputChannelMap(this.stream, m.as_ptr(), m.len() as c_int)
                },
            };
            if !ok {
                return fail(this, gate);
            }
        }
        let userdata = Arc::as_ptr(&this.shared).cast_mut().cast::<c_void>();
        let ok = match direction {
            // SAFETY: the stream made above; `userdata` outlives the
            // callback (see `playback_callback`).
            Direction::Playback => unsafe {
                au::SDL_SetAudioStreamGetCallback(this.stream, Some(playback_callback), userdata)
            },
            // SAFETY: as above.
            Direction::Recording => unsafe {
                au::SDL_SetAudioStreamPutCallback(this.stream, Some(capture_callback), userdata)
            },
        };
        if !ok {
            return fail(this, gate);
        }
        // SAFETY: the open logical device and the unbound stream made above.
        if !unsafe { au::SDL_BindAudioStream(this.device, this.stream) } {
            return fail(this, gate);
        }
        drop(gate);
        Ok(this)
    }

    /// The gate's read lock while this stream's subsystem is up.
    fn live(&self) -> Result<RwLockReadGuard<'static, u64>, String> {
        let g = gate();
        if *g == self.generation { Ok(g) } else { Err("the audio subsystem stopped".into()) }
    }

    fn sdl_bool(ok: bool) -> Result<(), String> {
        if ok { Ok(()) } else { Err(last_error()) }
    }

    fn sdl_count(n: c_int) -> Result<usize, String> {
        usize::try_from(n).map_err(|_| last_error())
    }

    /// An opaque key for [`AudioEvent::StreamDeviceLost`] and
    /// [`AudioEvent::StreamFormatChanged`]; never guest-visible.
    pub fn key(&self) -> u32 {
        self.device.0
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    pub fn spec(&self) -> StreamSpec {
        self.spec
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

    /// Queue `bytes` (whole frames of the guest format) on a playback
    /// stream (`SDL_PutAudioStreamData`).
    pub fn put(&self, bytes: &[u8]) -> Result<(), String> {
        if self.direction != Direction::Playback {
            return Err("put on a capture stream".into());
        }
        if !bytes.len().is_multiple_of(self.spec.frame_bytes() as usize) {
            return Err("not whole frames".into());
        }
        let len = c_int::try_from(bytes.len()).map_err(|_| "too much data at once")?;
        let _live = self.live()?;
        // SAFETY: a live stream; `bytes` is readable for `len` bytes and
        // copied by SDL before the call returns.
        Self::sdl_bool(unsafe { au::SDL_PutAudioStreamData(self.stream, bytes.as_ptr().cast(), len) })?;
        self.shared.written.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Take up to `out.len()` bytes (whole frames) of a capture stream's
    /// data (`SDL_GetAudioStreamData`): the bytes taken.
    pub fn get(&self, out: &mut [u8]) -> Result<usize, String> {
        if self.direction != Direction::Recording {
            return Err("get on a playback stream".into());
        }
        let fb = self.spec.frame_bytes() as usize;
        let max = out.len().min(c_int::MAX as usize);
        let len = (max - max % fb) as c_int;
        let _live = self.live()?;
        // SAFETY: a live stream; `out` is writable for `len` bytes.
        Self::sdl_count(unsafe { au::SDL_GetAudioStreamData(self.stream, out.as_mut_ptr().cast(), len) })
    }

    /// Bytes queued in the stream, in its input format
    /// (`SDL_GetAudioStreamQueued`): for playback, the guest's frames not
    /// yet taken by SDL's device thread (D468's padding).
    pub fn queued_bytes(&self) -> Result<usize, String> {
        let _live = self.live()?;
        // SAFETY: a live stream.
        Self::sdl_count(unsafe { au::SDL_GetAudioStreamQueued(self.stream) })
    }

    /// Bytes ready to get, in the stream's output format
    /// (`SDL_GetAudioStreamAvailable`): for capture, the guest's frames.
    pub fn available_bytes(&self) -> Result<usize, String> {
        let _live = self.live()?;
        // SAFETY: a live stream.
        Self::sdl_count(unsafe { au::SDL_GetAudioStreamAvailable(self.stream) })
    }

    /// Make the frames SDL keeps back for its resampler available to the
    /// device (`SDL_FlushAudioStream`), so a drained playback stream's queue
    /// can reach 0 (D473). Data put after a flush may start with a gap; the
    /// platform flushes only a stream that already ran dry.
    pub fn flush(&self) -> Result<(), String> {
        let _live = self.live()?;
        // SAFETY: a live stream.
        Self::sdl_bool(unsafe { au::SDL_FlushAudioStream(self.stream) })
    }

    /// Drop everything queued (`SDL_ClearAudioStream`); a playback stream
    /// counts underflows again only once written to.
    pub fn clear(&self) -> Result<(), String> {
        let _live = self.live()?;
        // SAFETY: a live stream.
        Self::sdl_bool(unsafe { au::SDL_ClearAudioStream(self.stream) })?;
        self.shared.written.store(false, Ordering::Relaxed);
        Ok(())
    }

    /// Pause this stream's logical device (no other stream's).
    pub fn pause(&self) -> Result<(), String> {
        let _live = self.live()?;
        self.shared.running.store(false, Ordering::Relaxed);
        // SAFETY: a live stream, bound to its logical device.
        Self::sdl_bool(unsafe { au::SDL_PauseAudioStreamDevice(self.stream) })
    }

    /// Resume this stream's logical device.
    pub fn resume(&self) -> Result<(), String> {
        let _live = self.live()?;
        self.shared.running.store(true, Ordering::Relaxed);
        // SAFETY: a live stream, bound to its logical device.
        let r = Self::sdl_bool(unsafe { au::SDL_ResumeAudioStreamDevice(self.stream) });
        if r.is_err() {
            self.shared.running.store(false, Ordering::Relaxed);
        }
        r
    }

    /// Is the stream's logical device resumed?
    pub fn running(&self) -> bool {
        self.shared.running.load(Ordering::Relaxed)
    }

    /// SDL's scalar gain on the stream (`SDL_SetAudioStreamGain`, 1.0 is
    /// unchanged).
    pub fn set_gain(&self, gain: f32) -> Result<(), String> {
        let _live = self.live()?;
        // SAFETY: a live stream.
        Self::sdl_bool(unsafe { au::SDL_SetAudioStreamGain(self.stream, gain) })
    }

    /// SDL's format of the device under the stream now (it changes when a
    /// following stream migrates).
    pub fn device_format(&self) -> Result<DeviceFormat, String> {
        let _live = self.live()?;
        DeviceFormat::query(self.device).ok_or_else(last_error)
    }

    /// Close: the same as dropping the handle.
    pub fn close(self) {
        drop(self);
    }
}

impl Drop for AudioStream {
    fn drop(&mut self) {
        let Ok(_live) = self.live() else {
            // SDL's audio quit destroyed the stream and its device already;
            // no callback runs any more.
            return;
        };
        // Detach first: this takes the stream lock, so a callback in
        // progress finishes before `shared` can go (D468).
        let _ = match self.direction {
            // SAFETY: a live stream; a null callback turns it off.
            Direction::Playback => unsafe {
                au::SDL_SetAudioStreamGetCallback(self.stream, None, std::ptr::null_mut())
            },
            // SAFETY: as above.
            Direction::Recording => unsafe {
                au::SDL_SetAudioStreamPutCallback(self.stream, None, std::ptr::null_mut())
            },
        };
        // SAFETY: the stream this handle made, destroyed once, here (it is
        // unbound from its device by SDL).
        unsafe { au::SDL_DestroyAudioStream(self.stream) };
        // SAFETY: the logical device this handle opened, closed once, here.
        unsafe { au::SDL_CloseAudioDevice(self.device) };
        // `shared` drops after this, with no callback left to use it.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(frame_bytes: u64) -> Shared {
        Shared {
            running: AtomicBool::new(false),
            written: AtomicBool::new(false),
            callbacks: AtomicU64::new(0),
            frames: AtomicU64::new(0),
            underflows: AtomicU64::new(0),
            silent_frames: AtomicU64::new(0),
            last_callback_ns: AtomicU64::new(0),
            frame_bytes,
            wake: crate::notify::wake_eventfd().expect("eventfd"),
        }
    }

    #[test]
    fn the_device_buffer_is_windows_engine_period() {
        // 10 ms at 48000 Hz (D939), and the hint spells the same number.
        assert_eq!(DEVICE_SAMPLE_FRAMES * 100, 48_000);
        assert_eq!(DEVICE_SAMPLE_FRAMES_HINT.to_str().unwrap().parse::<u32>().unwrap(), DEVICE_SAMPLE_FRAMES);
    }

    #[test]
    fn sample_formats_round_trip_through_sdl_values() {
        for f in [SampleFormat::U8, SampleFormat::S8, SampleFormat::S16, SampleFormat::S32, SampleFormat::F32] {
            assert_eq!(SampleFormat::from_sdl(f.sdl()), Some(f));
        }
        assert_eq!(SampleFormat::S16.sdl(), 0x8010, "native little-endian");
        assert_eq!(SampleFormat::F32.sdl(), 0x8120);
        assert_eq!(SampleFormat::from_sdl(au::SDL_AUDIO_S16BE.0), None);
        let s = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 };
        assert_eq!(s.frame_bytes(), 8);
        assert_eq!(StreamSpec { format: SampleFormat::S16, channels: 6, freq: 44100 }.frame_bytes(), 12);
    }

    #[test]
    fn specs_outside_sdl_s_range_are_refused() {
        let ok = StreamSpec { format: SampleFormat::U8, channels: 1, freq: 8000 };
        assert!(ok.check().is_ok());
        assert!(StreamSpec { channels: 0, ..ok }.check().is_err());
        assert!(StreamSpec { channels: 9, ..ok }.check().is_err());
        assert!(StreamSpec { freq: 0, ..ok }.check().is_err());
        assert!(StreamSpec { freq: u32::MAX, ..ok }.check().is_err());
    }

    #[test]
    fn an_underflow_counts_only_while_running_and_written() {
        let s = shared(8);
        // Not running, not written: frames counted, no underflow.
        s.on_playback(800, 800, 0);
        assert_eq!(s.counters().underflows, 0);
        s.running.store(true, Ordering::Relaxed);
        s.on_playback(800, 800, 0);
        assert_eq!(s.counters().underflows, 0, "never written");
        s.written.store(true, Ordering::Relaxed);
        // A full request is no underflow.
        s.on_playback(0, 800, 4000);
        let c = s.counters();
        assert_eq!((c.underflows, c.silent_frames, c.frames), (0, 0, 100));
        // 30 frames short by the queue.
        s.on_playback(0, 800, 560);
        let c = s.counters();
        assert_eq!((c.underflows, c.silent_frames, c.frames), (1, 30, 170));
        // SDL's own shortfall (resampler hold-back) counts too.
        s.on_playback(16, 800, 800);
        let c = s.counters();
        assert_eq!((c.underflows, c.silent_frames, c.frames), (2, 32, 268));
        assert_eq!(c.callbacks, 5);
        assert!(c.last_callback_ns > 0);
        assert_eq!(crate::notify::drain(&s.wake).unwrap(), 5, "one eventfd write per callback");
    }

    #[test]
    fn odd_callback_amounts_cannot_panic() {
        let s = shared(4);
        s.running.store(true, Ordering::Relaxed);
        s.written.store(true, Ordering::Relaxed);
        s.on_playback(-5, -1, -9);
        s.on_playback(i64::from(c_int::MAX), i64::from(c_int::MAX), 0);
        s.on_playback(10, 2, 100);
        s.on_capture(-3);
        s.on_capture(i64::from(c_int::MAX));
        let c = s.counters();
        assert_eq!(c.callbacks, 5);
        assert_eq!(c.underflows, 2);
    }

    #[test]
    fn capture_counts_frames_put() {
        let s = shared(4);
        s.on_capture(4096);
        s.on_capture(0);
        let c = s.counters();
        assert_eq!((c.frames, c.callbacks, c.underflows), (1024, 2, 0));
    }

    #[test]
    fn a_stream_cannot_open_before_audio_starts() {
        let spec = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 };
        let e = AudioStream::open(Direction::Playback, Target::Default, spec, None).unwrap_err();
        assert_eq!(e, "audio is not started");
        let e = AudioStream::open(Direction::Playback, Target::Default, spec, Some(&[0])).unwrap_err();
        assert!(e.contains("channel map"), "{e}");
    }
}
