//! Owned commands for the original-main SDL loop (D231–D232).
//!
//! Lock order: the one queue mutex protects admission/completion only. It is
//! never held during native work, guest execution, detach, or a caller wait.
//! A timeout/drop cancels a waiter; a running command owns all its data.
//! The audio part's mutex (D467) is a leaf: never held with the queue mutex,
//! across a backend call or while a waker runs.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak, mpsc};
use std::time::{Duration, Instant};

pub const MAX_PENDING: usize = 64;
pub const MAX_PAYLOAD: usize = 4096;
static GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CommandId {
    pub generation: u64,
    pub sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Identity(Vec<u8>),
    InitializeVideo,
    Window(crate::video::Command),
    /// The gamepad part (M9 Task 29, D454): no video needed.
    Gamepad(crate::gamepad::Command),
    /// The audio part (M9 Task 31, D467): no video needed.
    Audio(crate::audio::Command),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Stopping,
    QueueFull,
    PayloadTooLarge,
    StaleGeneration,
    Timeout,
    Native(String),
    IdExhausted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub id: CommandId,
    pub owner_tid: u32,
    pub pumps: u64,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Running,
    Stopping,
    WorkersDetached,
    ObjectsDestroyed,
    Stopped,
}

type Answer = Result<Completion, Error>;
#[derive(Debug)]
struct Job {
    id: CommandId,
    command: Command,
}
#[derive(Debug)]
struct State {
    phase: Phase,
    next: u64,
    queue: VecDeque<Job>,
    pending: BTreeMap<CommandId, mpsc::Sender<Answer>>,
    events: VecDeque<crate::video::WindowEvent>,
    /// Pad records for the runtime (D454).
    pads: VecDeque<crate::gamepad::PadEvent>,
    /// Window frames GDI draws into (D337), and the windows whose frame
    /// changed since the owner last presented it.
    frames: BTreeMap<u64, crate::video::SharedFrame>,
    presents: BTreeSet<u64>,
    /// The backend or a frame has something for the owner to look at.
    rung: bool,
}
#[derive(Debug)]
struct Shared {
    generation: u64,
    state: Mutex<State>,
    /// `state.events` may hold events: set under the state lock after a
    /// push, cleared under it by the drain, so a drain with nothing queued
    /// takes no lock (every message retrieval drains, D600).
    events_queued: AtomicBool,
    wake: Condvar,
    /// The owner sleeps, or is about to, with no frame dirty: the next one
    /// that becomes so rings.
    frames_clean: AtomicBool,
    /// The owner sleeps here instead of on `wake`, if one is given
    /// ([`Client::set_bell`]).
    bell: OnceLock<BellSlot>,
    /// Called (outside the state lock) after window events were queued:
    /// the runtime moves them to the windows' message queues at once.
    waker: Mutex<Option<WakerSlot>>,
    /// Called (outside the state lock) after every pump once the gamepad
    /// part is on: the runtime applies the pad records and sends again the
    /// vibrations SDL would end (D454).
    pad_waker: Mutex<Option<WakerSlot>>,
    /// The audio part's endpoint table, notifications and stream records
    /// (D467), written by the owner thread after each pump.
    audio: Mutex<crate::audio::Shared>,
    /// Called (outside every lock) after a pump that queued endpoint
    /// notifications or stream records (D467).
    audio_waker: Mutex<Option<WakerSlot>>,
}

/// How long a frame may stay dirty before the owner presents it unasked
/// (D426): longer than a slow redraw takes, short enough for a program that
/// never retrieves messages.
pub const STALE: Duration = Duration::from_millis(100);

/// How often SDL is asked for its events, which wake nobody (D454, D467).
const POLL: Duration = Duration::from_millis(8);

/// A doorbell other processes can ring too (D1326): the owner thread, the one
/// thread every process has with nothing to do, sleeps on it and serves whoever
/// rang.
pub trait Bell: Send + Sync {
    /// The bell's count now: a later [`Bell::ring`] changes it.
    fn seen(&self) -> u32;
    fn ring(&self);
    /// Sleep until the count is not `seen`, or for about `timeout`.
    fn wait(&self, seen: u32, timeout: Option<Duration>);
    /// Look for what another process asked. Called on the owner thread after
    /// every wake, with no lock held.
    fn serve(&self);
}

struct BellSlot(Arc<dyn Bell>);
impl std::fmt::Debug for BellSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Bell")
    }
}
impl Shared {
    fn wake_owner(&self) {
        match self.bell.get() {
            Some(b) => b.0.ring(),
            None => self.wake.notify_all(),
        }
    }

    /// Something other than a command waits for the owner.
    fn ring(&self) {
        lock(&self.state).rung = true;
        self.wake_owner();
    }

    /// A frame is dirty. Its caller holds the frame, so the owner either sees
    /// it when it looks at the frames or has said before that it does not.
    fn frame_dirty(&self) {
        if self.frames_clean.swap(false, Ordering::SeqCst) {
            self.ring();
        }
    }
}

/// What [`Client::set_waker`] installs.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
struct WakerSlot(Waker);
impl std::fmt::Debug for WakerSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

#[derive(Clone, Debug)]
pub struct Client {
    shared: Arc<Shared>,
}

#[derive(Debug)]
pub struct Pending {
    id: CommandId,
    shared: Weak<Shared>,
    answer: mpsc::Receiver<Answer>,
}

impl Pending {
    pub fn id(&self) -> CommandId {
        self.id
    }
    pub fn wait(self, timeout: Duration) -> Answer {
        self.answer.recv_timeout(timeout).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => Error::Timeout,
            mpsc::RecvTimeoutError::Disconnected => Error::Stopping,
        })?
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(s) = self.shared.upgrade() {
            let mut state = lock(&s.state);
            state.pending.remove(&self.id);
            state.queue.retain(|j| j.id != self.id);
        }
    }
}

impl Client {
    /// Give window `id` its frame: the owner presents it when it is shown,
    /// exposed or asked to.
    pub fn attach_frame(&self, id: u64, frame: crate::video::SharedFrame) {
        let owner = Arc::downgrade(&self.shared);
        lock(&frame).ring = Some(sys::window::Ring(Arc::new(move || {
            if let Some(owner) = owner.upgrade() {
                owner.frame_dirty();
            }
        })));
        lock(&self.shared.state).frames.insert(id, frame);
        // It may be dirty already.
        self.shared.frame_dirty();
    }

    pub fn detach_frame(&self, id: u64) {
        let mut s = lock(&self.shared.state);
        s.frames.remove(&id);
        s.presents.remove(&id);
    }

    /// Window `id`'s frame changed: present it soon, on the owner thread.
    /// Requests coalesce; nobody waits for them.
    pub fn present(&self, id: u64) {
        let mut s = lock(&self.shared.state);
        if s.phase == Phase::Running && s.frames.contains_key(&id) && s.presents.insert(id) {
            self.shared.wake_owner();
        }
    }

    /// Call `waker` whenever the owner queues window events.
    pub fn set_waker(&self, waker: Waker) {
        *lock(&self.shared.waker) = Some(WakerSlot(waker));
    }
    pub fn drain_window_events(&self) -> Vec<crate::video::WindowEvent> {
        if !self.shared.events_queued.load(Ordering::Acquire) {
            return Vec::new();
        }
        let mut state = lock(&self.shared.state);
        self.shared.events_queued.store(false, Ordering::Relaxed);
        state.events.drain(..).collect()
    }
    /// Call `waker` after every pump once the gamepad part is on.
    pub fn set_pad_waker(&self, waker: Waker) {
        *lock(&self.shared.pad_waker) = Some(WakerSlot(waker));
    }
    pub fn drain_pad_events(&self) -> Vec<crate::gamepad::PadEvent> {
        lock(&self.shared.state).pads.drain(..).collect()
    }
    /// The audio endpoint table now (D467): generation 0 and no endpoint
    /// before the audio part started or after a failed start.
    pub fn audio_endpoints(&self) -> crate::audio::Snapshot {
        lock(&self.shared.audio).snapshot()
    }
    /// The endpoint notifications since the last drain, and whether some
    /// were dropped (then re-list).
    pub fn drain_audio_notifications(&self) -> crate::audio::Drained {
        lock(&self.shared.audio).drain()
    }
    /// A notification (or a `lost` flag) waits for
    /// [`Client::drain_audio_notifications`]: the runtime's audio waker
    /// signals the guest's notification event then (D475).
    pub fn audio_notifications_pending(&self) -> bool {
        lock(&self.shared.audio).notifications_pending()
    }
    /// The audio service's instance id of active endpoint `guid` of
    /// `direction`: the key a fixed stream opens on, inside the platform only (D467).
    pub(crate) fn audio_instance(&self, direction: crate::audio::Direction, guid: &crate::audio::Guid) -> Option<u32> {
        lock(&self.shared.audio).instance(direction, guid)
    }
    /// The stream model's records since the last drain, and whether some
    /// were dropped ([`crate::audio::stream::StreamTable::apply_events`]).
    pub(crate) fn drain_audio_stream_events(&self) -> (bool, Vec<crate::audio::StreamEvent>) {
        lock(&self.shared.audio).drain_streams()
    }
    /// Why the connection to PipeWire broke, once after it did: the
    /// runtime's waker takes it, to log it.
    pub fn take_audio_server_lost(&self) -> Option<String> {
        lock(&self.shared.audio).take_server_lost()
    }
    /// Call `waker` after a pump that queued endpoint notifications or
    /// stream records. It runs on the owner thread with no lock held; the
    /// runtime's waker drains the notifications and calls
    /// [`crate::audio::stream::StreamTable::apply_events`].
    pub fn set_audio_waker(&self, waker: Waker) {
        *lock(&self.shared.audio_waker) = Some(WakerSlot(waker));
    }
    /// The owner sleeps on `bell`. Given once, before [`Owner::run`].
    pub fn set_bell(&self, bell: Arc<dyn Bell>) {
        let _ = self.shared.bell.set(BellSlot(bell));
    }
    pub fn generation(&self) -> u64 {
        self.shared.generation
    }
    pub fn phase(&self) -> Phase {
        lock(&self.shared.state).phase
    }

    pub fn submit(&self, generation: u64, command: Command) -> Result<Pending, Error> {
        if generation != self.generation() {
            return Err(Error::StaleGeneration);
        }
        if matches!(&command, Command::Identity(p) if p.len() > MAX_PAYLOAD) {
            return Err(Error::PayloadTooLarge);
        }
        if matches!(&command,Command::Window(crate::video::Command::Create{title,..} | crate::video::Command::Title{title,..}) if title.len()>MAX_PAYLOAD)
        {
            return Err(Error::PayloadTooLarge);
        }
        if too_large(&command) {
            return Err(Error::PayloadTooLarge);
        }
        let (tx, rx) = mpsc::channel();
        let mut state = lock(&self.shared.state);
        if state.phase != Phase::Running {
            return Err(Error::Stopping);
        }
        if state.pending.len() >= MAX_PENDING {
            return Err(Error::QueueFull);
        }
        let sequence = state.next;
        state.next = sequence.checked_add(1).ok_or(Error::IdExhausted)?;
        let id = CommandId { generation, sequence };
        state.pending.insert(id, tx);
        state.queue.push_back(Job { id, command });
        self.shared.wake_owner();
        Ok(Pending { id, shared: Arc::downgrade(&self.shared), answer: rx })
    }

    /// Queue `command` with nobody waiting for its answer (the owner thread
    /// itself may post). A failed gamepad command becomes a
    /// [`crate::gamepad::PadEvent::Error`].
    pub fn post(&self, generation: u64, command: Command) -> Result<(), Error> {
        if generation != self.generation() {
            return Err(Error::StaleGeneration);
        }
        if too_large(&command) {
            return Err(Error::PayloadTooLarge);
        }
        let mut state = lock(&self.shared.state);
        if state.phase != Phase::Running {
            return Err(Error::Stopping);
        }
        if state.queue.len() >= MAX_PENDING {
            return Err(Error::QueueFull);
        }
        let sequence = state.next;
        state.next = sequence.checked_add(1).ok_or(Error::IdExhausted)?;
        state.queue.push_back(Job { id: CommandId { generation, sequence }, command });
        self.shared.wake_owner();
        Ok(())
    }

    /// Linearization point: reject new commands, wake every pending caller.
    /// In-flight native work owns its payload and can safely finish late.
    pub fn stop(&self) {
        let mut state = lock(&self.shared.state);
        if state.phase != Phase::Running {
            return;
        }
        state.phase = Phase::Stopping;
        state.queue.clear();
        for (_, tx) in std::mem::take(&mut state.pending) {
            let _ = tx.send(Err(Error::Stopping));
        }
        self.shared.wake_owner();
    }
}

/// An audio start's stream name beyond its bound.
fn too_large(command: &Command) -> bool {
    matches!(command, Command::Audio(crate::audio::Command::Start { stream_name })
        if stream_name.len() > crate::audio::MAX_STREAM_NAME)
}

/// What gives a command's answer on a thread of its own: it may wait.
pub type Later = Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>;

/// Safe injection point for deterministic lifecycle/race tests. Production
/// implements it with the non-Send sys SDL owner, never a guest callback.
pub trait Backend {
    fn tid(&self) -> u32;
    fn initialize_video(&mut self) -> Result<String, String>;
    fn pump(&mut self);
    /// What ends the owner's sleep when a pump has something to do.
    fn set_ring(&mut self, _ring: sys::window::Ring) {}
    /// How long the owner may sleep before the next pump, with `video` or
    /// without, while presents of the windows `deferred` wait; `None` when the
    /// backend rings for all that happens.
    fn rest(&mut self, _video: bool, _deferred: &BTreeSet<u64>) -> Option<Duration> {
        Some(POLL)
    }
    fn shutdown(&mut self);
    fn window(&mut self, _command: crate::video::Command) -> Result<Vec<u8>, String> {
        Err("window backend unavailable".into())
    }
    /// Ask another program for its selection as `mime` and answer later;
    /// `None` when [`Backend::window`] is to do it, on this thread.
    fn read_clipboard(&mut self, _mime: &str) -> Option<Result<Later, String>> {
        None
    }
    fn window_events(&mut self) -> Vec<crate::video::WindowEvent> {
        Vec::new()
    }
    /// Copy `frame`'s dirty part to window `id` and show it; `Deferred`
    /// when the window has no free buffer yet (D1031) or its last present
    /// is not drawn yet (D1034).
    fn present(&mut self, _id: u64, _frame: &crate::video::Frame) -> Result<crate::video::Presented, String> {
        Err("window backend unavailable".into())
    }
    /// Window `id`'s last present is not drawn yet (its frame callback,
    /// D1034): a present now would be deferred, so the owner does not copy
    /// the frame for it.
    fn waiting(&mut self, _id: u64) -> bool {
        false
    }
    /// A gamepad command (D454); the payload is the command's.
    fn gamepad(&mut self, _command: crate::gamepad::Command) -> Result<Vec<u8>, String> {
        Err("gamepad backend unavailable".into())
    }
    fn pad_events(&mut self) -> Vec<crate::gamepad::PadEvent> {
        Vec::new()
    }
    /// A pad is open: the pump runs every 4 ms rather than 8 (D454).
    fn pads_open(&self) -> bool {
        false
    }
    /// An audio command (D467). A start answers the records of the
    /// endpoints present at start: each device as `Added`, in instance-id
    /// order per direction, then each direction's `DefaultChanged`.
    fn audio(&mut self, _command: crate::audio::Command) -> Result<Vec<crate::audio::AudioEvent>, String> {
        Err("audio backend unavailable".into())
    }
    /// The audio records of the pumps since the last call.
    fn audio_events(&mut self) -> Vec<crate::audio::AudioEvent> {
        Vec::new()
    }
    /// The audio part is on.
    fn audio_on(&self) -> bool {
        false
    }
    /// Stop the audio part: after [`Backend::shutdown`], in D232's
    /// `ObjectsDestroyed` phase, once nothing can hold a stream (D467).
    fn stop_audio(&mut self) {}
}

/// The host variable that chooses who makes the windows (D1648): `own` for
/// minwine itself, `sdl`, or nothing, for SDL.
pub const WINDOWS_VAR: &str = "MINWINE_WINDOWS";

#[derive(Debug)]
pub struct SdlBackend {
    owner: sys::sdl::Owner,
    /// minwine's own windows, in SDL's place ([`WINDOWS_VAR`]).
    own: Option<sys::wayland::Owner>,
    ring: Option<sys::window::Ring>,
    /// The started audio part (D1600).
    audio: Option<sys::audio::Audio>,
    /// The gamepad test script (D454), when one was given.
    script: Option<crate::gamepad::Script>,
    /// A followed script (D817): its file and the offset read up to.
    follow: Option<(std::fs::File, u64)>,
}
impl SdlBackend {
    pub fn new() -> Result<Self, String> {
        Ok(Self { owner: sys::sdl::Owner::new()?, own: None, ring: None, audio: None, script: None, follow: None })
    }

    /// With the windows [`WINDOWS_VAR`] asks for.
    pub fn from_env() -> Result<Self, String> {
        let mut b = Self::new()?;
        match std::env::var_os(WINDOWS_VAR) {
            Some(v) if v == "own" => b.own = Some(sys::wayland::Owner::new()),
            Some(v) if !v.is_empty() && v != "sdl" => {
                return Err(format!("{WINDOWS_VAR}={}: it is own or sdl", v.display()));
            }
            _ => {}
        }
        Ok(b)
    }

    /// What draws the titles where minwine draws the title bars (D1652).
    pub fn set_titler(&mut self, titler: sys::window::Titler) {
        if let Some(own) = &mut self.own {
            own.set_titler(titler);
        }
    }

    /// Apply the complete lines appended to a followed script since the
    /// last pump (D817); a failed line is logged.
    fn follow_script(&mut self) {
        use std::io::{Read, Seek, SeekFrom};
        let Some((file, at)) = self.follow.as_mut() else { return };
        let mut buf = Vec::new();
        if file.seek(SeekFrom::Start(*at)).is_err() || file.take(1 << 16).read_to_end(&mut buf).is_err() {
            return;
        }
        let (lines, taken) = crate::gamepad::follow_lines(&buf);
        *at += taken as u64;
        for (line, step) in lines {
            if let Err(e) = step.and_then(|s| self.owner.test_step(&s)) {
                eprintln!("minwine: gamepad-test FAIL {line} ({e})");
            }
        }
    }

    /// Apply the script's next step: its failed lines, one per line.
    fn script_step(&mut self) -> Vec<u8> {
        let Some(script) = self.script.as_mut() else { return Vec::new() };
        let mut failed = String::new();
        for (line, step) in script.next_step() {
            if let Err(e) = self.owner.test_step(&step) {
                failed.push_str(&format!("{line} ({e})\n"));
            }
        }
        failed.into_bytes()
    }
}
impl Backend for SdlBackend {
    fn gamepad(&mut self, command: crate::gamepad::Command) -> Result<Vec<u8>, String> {
        use crate::gamepad::Command as G;
        match command {
            G::Start { script } => {
                self.owner.start_gamepads()?;
                // A test script sees its own virtual pads only (D454).
                if script.is_some() {
                    self.owner.gamepads_virtual_only();
                }
                let mut failed = Vec::new();
                match script.map(|t| crate::gamepad::Script::parse(&t)) {
                    Some(Ok(s)) => {
                        // A followed script (D817): the file is read again
                        // from just after its `follow` line, at each pump.
                        if let Some(at) = s.follow() {
                            let file = std::env::var_os(crate::gamepad::TEST_SCRIPT_VAR).map(std::fs::File::open);
                            match file {
                                Some(Ok(f)) => self.follow = Some((f, at as u64)),
                                _ => failed = b"follow: the script file could not be opened again\n".to_vec(),
                            }
                        }
                        self.script = Some(s)
                    }
                    Some(Err(e)) => failed = format!("script: {e}\n").into_bytes(),
                    None => {}
                }
                failed.extend(self.script_step());
                Ok(failed)
            }
            G::Rumble { instance, low, high } => self.owner.rumble_pad(instance, low, high).map(|()| Vec::new()),
            G::TestStep => Ok(self.script_step()),
        }
    }
    fn pad_events(&mut self) -> Vec<crate::gamepad::PadEvent> {
        self.owner.drain_pad_events()
    }
    fn pads_open(&self) -> bool {
        self.owner.pads_open()
    }
    fn audio(&mut self, command: crate::audio::Command) -> Result<Vec<crate::audio::AudioEvent>, String> {
        use crate::audio::{AudioEvent, Command as A, Direction};
        match command {
            A::Start { stream_name } => {
                let audio = sys::audio::Audio::start(&stream_name, self.ring.clone())?;
                let mut records: Vec<_> = audio.devices().into_iter().map(AudioEvent::Added).collect();
                for direction in [Direction::Playback, Direction::Recording] {
                    records.push(AudioEvent::DefaultChanged { direction, name: audio.default_name(direction) });
                }
                self.audio = Some(audio);
                Ok(records)
            }
        }
    }
    fn audio_events(&mut self) -> Vec<crate::audio::AudioEvent> {
        self.audio.as_ref().map(sys::audio::Audio::drain_events).unwrap_or_default()
    }
    fn audio_on(&self) -> bool {
        self.audio.is_some()
    }
    fn stop_audio(&mut self) {
        self.audio = None;
    }
    fn window(&mut self, command: crate::video::Command) -> Result<Vec<u8>, String> {
        match &mut self.own {
            Some(own) => command.run_own(own),
            None => command.run(&mut self.owner),
        }
    }
    fn read_clipboard(&mut self, mime: &str) -> Option<Result<Later, String>> {
        let reading = self.own.as_mut()?.read_clipboard(mime);
        Some(reading.map(|r| Box::new(move || r.finish()) as Later))
    }
    fn window_events(&mut self) -> Vec<crate::video::WindowEvent> {
        match &mut self.own {
            Some(own) => own.drain_window_events(),
            None => self.owner.drain_window_events(),
        }
    }
    fn present(&mut self, id: u64, f: &crate::video::Frame) -> Result<crate::video::Presented, String> {
        let d = f.dirty.unwrap_or([0, 0, f.width as i32, f.height as i32]);
        let mut present = |pixels: &[u8], alpha| match &mut self.own {
            Some(own) => own.present(id, f.width, f.height, pixels, d, f.fit, alpha),
            None => self.owner.present(id, f.width, f.height, pixels, d, f.fit, alpha),
        };
        match &f.shape {
            // A layered or shaped window's alpha channel (D443).
            Some(s) => present(&s.argb(f), true),
            None => present(&f.pixels, false),
        }
    }
    fn waiting(&mut self, id: u64) -> bool {
        match &mut self.own {
            Some(own) => own.waiting(id),
            None => self.owner.waiting(id),
        }
    }
    fn tid(&self) -> u32 {
        sys::thread::gettid()
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        match &mut self.own {
            Some(own) => own.initialize_video(),
            None => self.owner.initialize_video(),
        }
    }
    fn pump(&mut self) {
        self.follow_script();
        if let Some(own) = &mut self.own {
            own.pump();
        }
        // The gamepads', and the windows' when they are SDL's.
        self.owner.pump();
    }
    fn set_ring(&mut self, ring: sys::window::Ring) {
        if let Some(own) = &mut self.own {
            own.set_ring(ring.clone());
        }
        self.ring = Some(ring);
    }
    fn rest(&mut self, video: bool, deferred: &BTreeSet<u64>) -> Option<Duration> {
        match &mut self.own {
            Some(own) => own.rest(deferred),
            None => video.then_some(POLL),
        }
    }
    fn shutdown(&mut self) {
        self.follow = None;
        if let Some(own) = &mut self.own {
            own.shutdown();
        }
        self.owner.shutdown();
        self.owner.stop_gamepads();
    }
}

/// The audio part's lifecycle on the owner thread (D467).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Audio {
    Off,
    On,
    /// The first start failed: every later start answers this, and SDL is
    /// not initialised again.
    Failed(String),
}

#[derive(Debug)]
pub struct Owner<B: Backend> {
    client: Client,
    backend: B,
    video: bool,
    /// The gamepad part is on (D454).
    gamepads: bool,
    audio: Audio,
    pumps: u64,
    /// The frame being presented: a copy, so the drawing thread never waits
    /// for the backend (D741).
    snapshot: crate::video::Frame,
    /// Windows whose last present waited for a buffer (D1031): presented
    /// again after the next pump, which reads the compositor's releases.
    deferred: BTreeSet<u64>,
    /// When a frame was presented last.
    presented: Option<Instant>,
}
impl<B: Backend> Owner<B> {
    pub fn new(backend: B) -> (Self, Client) {
        let generation = GENERATION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .expect("platform generation exhausted");
        let shared = Arc::new(Shared {
            generation,
            state: Mutex::new(State {
                phase: Phase::Running,
                next: 1,
                queue: VecDeque::new(),
                pending: BTreeMap::new(),
                events: VecDeque::new(),
                pads: VecDeque::new(),
                frames: BTreeMap::new(),
                presents: BTreeSet::new(),
                rung: false,
            }),
            events_queued: AtomicBool::new(false),
            wake: Condvar::new(),
            frames_clean: AtomicBool::new(false),
            bell: OnceLock::new(),
            waker: Mutex::new(None),
            pad_waker: Mutex::new(None),
            audio: Mutex::new(crate::audio::Shared::default()),
            audio_waker: Mutex::new(None),
        });
        let client = Client { shared };
        (
            Self {
                client: client.clone(),
                backend,
                video: false,
                gamepads: false,
                audio: Audio::Off,
                pumps: 0,
                snapshot: Default::default(),
                deferred: BTreeSet::new(),
                presented: None,
            },
            client,
        )
    }

    /// Run on the original main thread. It sleeps until a command, the stop,
    /// the backend's ring, a dirty frame or the bell ends its sleep, or until
    /// something is due ([`Owner::interval`]).
    pub fn run(&mut self, detach_workers: impl FnOnce()) {
        let shared = Arc::downgrade(&self.client.shared);
        self.backend.set_ring(sys::window::Ring(Arc::new(move || {
            if let Some(shared) = shared.upgrade() {
                shared.ring();
            }
        })));
        loop {
            let interval = self.interval();
            let bell = self.client.shared.bell.get().map(|b| b.0.clone());
            // The count first: whoever changes something after it rings.
            let mut seen = bell.as_ref().map_or(0, |b| b.seen());
            if let Some(bell) = &bell {
                bell.serve();
            }
            let job = {
                let mut state = lock(&self.client.shared.state);
                while state.phase == Phase::Running
                    && state.queue.is_empty()
                    && state.presents.is_empty()
                    && !state.rung
                {
                    if let Some(bell) = &bell {
                        drop(state);
                        bell.wait(seen, interval);
                        seen = bell.seen();
                        bell.serve();
                        state = lock(&self.client.shared.state);
                        if interval.is_some() {
                            break;
                        }
                        continue;
                    }
                    if let Some(interval) = interval {
                        let (next, _) =
                            self.client.shared.wake.wait_timeout(state, interval).unwrap_or_else(|p| p.into_inner());
                        state = next;
                        break;
                    }
                    state = self.client.shared.wake.wait(state).unwrap_or_else(|p| p.into_inner());
                }
                if state.phase != Phase::Running {
                    break;
                }
                state.rung = false;
                state.queue.pop_front()
            };
            if let Some(Job { id, command }) = job {
                let later = match &command {
                    Command::Window(crate::video::Command::ClipboardGet { mime }) => self.backend.read_clipboard(mime),
                    _ => None,
                };
                // A window shown presents its whole frame (after SDL's
                // show, which waits for the compositor's configure).
                let shown = match &command {
                    Command::Window(crate::video::Command::Show { id, visible: true, .. }) => Some(*id),
                    _ => None,
                };
                let gamepad = matches!(command, Command::Gamepad(_));
                let payload = match command {
                    _ if let Some(later) = later => match later.and_then(|l| self.answer_later(id, l)) {
                        Ok(()) => continue,
                        Err(e) => Err(Error::Native(e)),
                    },
                    Command::Identity(p) => Ok(p),
                    Command::Window(command) => self
                        .backend
                        .initialize_video()
                        .and_then(|_| {
                            self.video = true;
                            self.backend.window(command)
                        })
                        .map_err(Error::Native),
                    Command::InitializeVideo => self
                        .backend
                        .initialize_video()
                        .map(|driver| {
                            self.video = true;
                            driver.into_bytes()
                        })
                        .map_err(Error::Native),
                    Command::Gamepad(command) => {
                        let start = matches!(command, crate::gamepad::Command::Start { .. });
                        let r = self.backend.gamepad(command).map_err(Error::Native);
                        self.gamepads |= start && r.is_ok();
                        r
                    }
                    Command::Audio(command) => self.audio_command(command),
                };
                if let (Some(w), Ok(_)) = (shown, &payload) {
                    self.present_frame(w, true);
                }
                // Finish a first pump before acknowledging init, for observable
                // owner identity/pump evidence and no init-to-pump wait cycle
                // (and before a gamepad start or test step answers, D454,
                // or an audio start, D467).
                if self.active() {
                    self.pump_events();
                } else {
                    // What a backend that did not start has to say.
                    self.take_window_events();
                }
                let answer =
                    payload.map(|payload| Completion { id, owner_tid: self.backend.tid(), pumps: self.pumps, payload });
                let mut state = lock(&self.client.shared.state);
                match state.pending.remove(&id) {
                    Some(tx) => {
                        let _ = tx.send(answer);
                    }
                    // A posted gamepad command's failure goes to the runtime.
                    None => {
                        if let (true, Err(Error::Native(e))) = (gamepad, answer) {
                            state.pads.push_back(crate::gamepad::PadEvent::Error(e));
                        }
                    }
                }
            } else if self.active() {
                self.pump_events();
            }
            self.present_pending();
        }
        detach_workers();
        lock(&self.client.shared.state).phase = Phase::WorkersDetached;
        self.backend.shutdown();
        self.video = false;
        self.gamepads = false;
        // Last: the workers that could hold streams are detached and the
        // windows and pads are gone (D232 ObjectsDestroyed, D467).
        if self.audio == Audio::On {
            self.backend.stop_audio();
        }
        self.audio = Audio::Off;
        lock(&self.client.shared.state).phase = Phase::ObjectsDestroyed;
        lock(&self.client.shared.state).phase = Phase::Stopped;
    }
}
impl<B: Backend> Owner<B> {
    /// Answer command `id` with what `later` gives, from a thread that ends
    /// with it. Whoever waits may give up or be stopped meanwhile.
    fn answer_later(&self, id: CommandId, later: Later) -> Result<(), String> {
        let (shared, owner_tid, pumps) = (Arc::downgrade(&self.client.shared), self.backend.tid(), self.pumps);
        let answer = move || {
            let answer = later().map(|payload| Completion { id, owner_tid, pumps, payload }).map_err(Error::Native);
            let Some(shared) = shared.upgrade() else { return };
            let waits = lock(&shared.state).pending.remove(&id);
            if let Some(tx) = waits {
                let _ = tx.send(answer);
            }
        };
        std::thread::Builder::new().name("minwine-paste".into()).spawn(answer).map(drop).map_err(|e| e.to_string())
    }

    /// The audio part is on (D467).
    fn audio_on(&self) -> bool {
        self.audio == Audio::On && self.backend.audio_on()
    }

    /// Something may have events to pump.
    fn active(&self) -> bool {
        self.video || self.gamepads || self.audio_on()
    }

    /// How long the loop may sleep: forever before video, gamepads and audio.
    /// The gamepads are polled, every 4 ms while one is open, else every 8 ms
    /// (D454). Without them the backend and the frames say what is due.
    fn interval(&mut self) -> Option<Duration> {
        if self.gamepads {
            return Some(if self.backend.pads_open() { POLL / 2 } else { POLL });
        }
        if !self.active() {
            return None;
        }
        let rest = self.backend.rest(self.video, &self.deferred);
        if !self.video || rest.is_some_and(|r| r <= POLL) {
            return rest;
        }
        [rest, self.frames_rest()].into_iter().flatten().min()
    }

    /// How long until a frame may be [`STALE`]; `None` when none is dirty and
    /// the next that becomes so rings.
    fn frames_rest(&self) -> Option<Duration> {
        let shared = &self.client.shared;
        shared.frames_clean.store(true, Ordering::SeqCst);
        let frames: Vec<crate::video::SharedFrame> = {
            let state = lock(&shared.state);
            // What is due for a deferred one the backend knows.
            state.frames.iter().filter(|(id, _)| !self.deferred.contains(id)).map(|(_, f)| f.clone()).collect()
        };
        let now = Instant::now();
        let dirty = frames.iter().filter_map(|f| lock(f).dirty_since).min();
        // A program that draws all the time need not ring for every frame.
        let since = dirty.or(self.presented.filter(|&at| now.saturating_duration_since(at) < STALE))?;
        shared.frames_clean.store(false, Ordering::SeqCst);
        Some((since + STALE).saturating_duration_since(now))
    }

    /// An audio command. A start fills the table with the endpoints present
    /// at start (queueing no notification) before it answers; a failed
    /// start is remembered and answered again without the backend (D467).
    fn audio_command(&mut self, command: crate::audio::Command) -> Result<Vec<u8>, Error> {
        match command {
            crate::audio::Command::Start { .. } => match &self.audio {
                Audio::On => Ok(Vec::new()),
                Audio::Failed(e) => Err(Error::Native(e.clone())),
                Audio::Off => match self.backend.audio(command) {
                    Ok(records) => {
                        lock(&self.client.shared.audio).apply(records, false);
                        self.audio = Audio::On;
                        Ok(Vec::new())
                    }
                    Err(e) => {
                        self.audio = Audio::Failed(e.clone());
                        Err(Error::Native(e))
                    }
                },
            },
        }
    }

    /// Present the frames that asked for it, then those dirty for
    /// [`STALE`] without a finished redraw asking (D426).
    fn present_pending(&mut self) {
        let mut ids = std::mem::take(&mut lock(&self.client.shared.state).presents);
        ids.append(&mut self.deferred);
        for id in ids {
            self.present_frame(id, false);
        }
        if !self.video {
            return;
        }
        let frames: Vec<(u64, crate::video::SharedFrame)> =
            lock(&self.client.shared.state).frames.iter().map(|(id, f)| (*id, f.clone())).collect();
        for (id, f) in frames {
            // A present deferred just now waits for the next pump.
            if !self.deferred.contains(&id) && lock(&f).stale(STALE) {
                self.present_frame(id, false);
            }
        }
    }

    /// Present window `id`'s frame (all of it when `all`). Failures are
    /// window events for the runtime to log.
    fn present_frame(&mut self, id: u64, all: bool) {
        let Some(frame) = lock(&self.client.shared.state).frames.get(&id).cloned() else { return };
        // The compositor has not drawn the window's last present (D1034):
        // nothing is copied; the frame stays dirty, as it is, and is
        // presented again after the next pump, with what is drawn meanwhile.
        if self.backend.waiting(id) {
            if all {
                lock(&frame).mark_all();
            }
            self.deferred.insert(id);
            return;
        }
        let mut f = lock(&frame);
        if all {
            f.mark_all();
        }
        if f.dirty.is_none() {
            return;
        }
        // Presented from a copy, taken under the lock and presented after
        // it, so drawing goes on while the backend works (D741).
        let s = &mut self.snapshot;
        s.width = f.width;
        s.height = f.height;
        s.dirty = f.dirty;
        s.dirty_since = f.dirty_since;
        s.fit = f.fit;
        s.shape.clone_from(&f.shape);
        s.pixels.clear();
        s.pixels.extend_from_slice(&f.pixels);
        f.clean();
        drop(f);
        let r = self.backend.present(id, &self.snapshot);
        self.presented = Some(Instant::now());
        if let Ok(crate::video::Presented::Deferred) = r {
            // Not shown: the rectangle stays dirty, since its first mark,
            // with what was drawn meanwhile (D1031).
            if let Some(d) = self.snapshot.dirty {
                lock(&frame).defer(d, self.snapshot.dirty_since);
            }
            self.deferred.insert(id);
        }
        if let Err(e) = r {
            let mut state = lock(&self.client.shared.state);
            state.events.push_back(crate::video::WindowEvent::Error(id, e));
            self.client.shared.events_queued.store(true, Ordering::Release);
        }
    }

    /// Pump the native events, queue the window events, wake the runtime.
    /// An exposed window is presented again here (D337).
    fn pump_events(&mut self) {
        self.backend.pump();
        self.take_window_events();
        self.pumps += 1;
        if self.gamepads {
            let pads = self.backend.pad_events();
            let mut state = lock(&self.client.shared.state);
            for e in pads {
                if state.pads.len() < 4096 {
                    state.pads.push_back(e);
                }
            }
            drop(state);
            let waker = lock(&self.client.shared.pad_waker).clone();
            if let Some(w) = waker {
                (w.0)();
            }
        }
        if self.audio_on() {
            let records = self.backend.audio_events();
            let queued = !records.is_empty() && lock(&self.client.shared.audio).apply(records, true);
            if queued {
                let waker = lock(&self.client.shared.audio_waker).clone();
                if let Some(w) = waker {
                    (w.0)();
                }
            }
        }
    }

    /// Queue the backend's window events and wake the runtime.
    fn take_window_events(&mut self) {
        let mut events = self.backend.window_events();
        events.retain(|e| match e {
            crate::video::WindowEvent::Exposed(id) => {
                self.present_frame(*id, true);
                false
            }
            _ => true,
        });
        let queued = !events.is_empty();
        let mut state = lock(&self.client.shared.state);
        for e in events {
            if state.events.len() < 4096 {
                state.events.push_back(e);
            }
        }
        if !state.events.is_empty() {
            self.client.shared.events_queued.store(true, Ordering::Release);
        }
        drop(state);
        if queued {
            let waker = lock(&self.client.shared.waker).clone();
            if let Some(w) = waker {
                (w.0)();
            }
        }
    }
}
impl<B: Backend> Drop for Owner<B> {
    fn drop(&mut self) {
        self.client.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    #[derive(Default)]
    struct Mock {
        trace: Arc<Mutex<Vec<&'static str>>>,
    }
    impl Backend for Mock {
        fn tid(&self) -> u32 {
            123
        }
        fn initialize_video(&mut self) -> Result<String, String> {
            lock(&self.trace).push("init");
            Ok("mock".into())
        }
        fn pump(&mut self) {
            lock(&self.trace).push("pump");
        }
        fn shutdown(&mut self) {
            lock(&self.trace).push("destroy");
        }
    }
    #[test]
    fn late_video_and_shutdown_order() {
        let backend = Mock::default();
        let trace = backend.trace.clone();
        let (mut owner, client) = Owner::new(backend);
        let c = client.clone();
        let worker = std::thread::spawn(move || {
            let c2 = c.clone();
            std::thread::spawn(move || {
                let result =
                    c2.submit(c2.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(2)).unwrap();
                assert_eq!(result.owner_tid, 123);
                assert!(result.pumps > 0);
                assert_eq!(result.payload, b"mock");
            })
            .join()
            .unwrap();
            c.stop();
        });
        owner.run(|| lock(&trace).push("detach"));
        worker.join().unwrap();
        assert_eq!(client.phase(), Phase::Stopped);
        let t = lock(&trace);
        assert_eq!(t[0], "init");
        assert!(t.iter().position(|x| *x == "detach").unwrap() < t.iter().position(|x| *x == "destroy").unwrap());
    }
    /// A program that does not answer keeps nobody but its reader waiting.
    #[test]
    fn a_late_answer_holds_up_no_other_command() {
        struct Late(Option<mpsc::Receiver<Vec<u8>>>);
        impl Backend for Late {
            fn tid(&self) -> u32 {
                123
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {}
            fn shutdown(&mut self) {}
            fn read_clipboard(&mut self, _: &str) -> Option<Result<Later, String>> {
                let Some(rx) = self.0.take() else { return Some(Err("nothing there".into())) };
                Some(Ok(Box::new(move || rx.recv().map_err(|e| e.to_string()))))
            }
        }
        let (tx, rx) = mpsc::channel();
        let (mut owner, c) = Owner::new(Late(Some(rx)));
        let user = std::thread::spawn(move || {
            let ask = || {
                let get = crate::video::Command::ClipboardGet { mime: "text/plain".into() };
                c.submit(c.generation(), Command::Window(get)).unwrap()
            };
            let (soon, late) = (Duration::from_secs(10), ask());
            let other = c.submit(c.generation(), Command::Identity(vec![1])).unwrap().wait(soon);
            assert_eq!(other.unwrap().payload, [1]);
            assert_eq!(ask().wait(soon), Err(Error::Native("nothing there".into())));
            tx.send(vec![2]).unwrap();
            assert_eq!(late.wait(soon).unwrap().payload, [2]);
            c.stop();
        });
        owner.run(|| {});
        user.join().unwrap();
    }

    /// D1326: with a bell the owner sleeps on nothing else.
    #[test]
    fn a_bell_wakes_the_owner_for_commands_others_and_the_stop() {
        #[derive(Default)]
        struct Count {
            rung: Mutex<u32>,
            wake: Condvar,
            asked: AtomicBool,
            served: AtomicBool,
        }
        impl Bell for Count {
            fn seen(&self) -> u32 {
                *lock(&self.rung)
            }
            fn ring(&self) {
                *lock(&self.rung) += 1;
                self.wake.notify_all();
            }
            fn wait(&self, seen: u32, timeout: Option<Duration>) {
                assert_eq!(timeout, None, "nothing to pump");
                drop(self.wake.wait_while(lock(&self.rung), |n| *n == seen));
            }
            fn serve(&self) {
                if self.asked.swap(false, Ordering::SeqCst) {
                    self.served.store(true, Ordering::SeqCst);
                }
            }
        }
        let bell = Arc::new(Count::default());
        let (mut owner, c) = Owner::new(Mock::default());
        c.set_bell(bell.clone());
        let user = std::thread::spawn(move || {
            for i in 0..100u8 {
                let answer =
                    c.submit(c.generation(), Command::Identity(vec![i])).unwrap().wait(Duration::from_secs(10));
                assert_eq!(answer.unwrap().payload, [i]);
            }
            // As another process does: only the bell tells.
            bell.asked.store(true, Ordering::SeqCst);
            bell.ring();
            let start = std::time::Instant::now();
            while !bell.served.load(Ordering::SeqCst) {
                assert!(start.elapsed() < Duration::from_secs(10), "the owner serves who rang");
                std::thread::yield_now();
            }
            c.stop();
        });
        owner.run(|| {});
        user.join().unwrap();
    }

    #[test]
    fn bounded_owned_payloads_generations_timeout_and_cancel() {
        let (_owner, c) = Owner::new(Mock::default());
        assert!(matches!(c.submit(c.generation() + 1, Command::Identity(vec![])), Err(Error::StaleGeneration)));
        assert!(matches!(
            c.submit(c.generation(), Command::Identity(vec![0; MAX_PAYLOAD + 1])),
            Err(Error::PayloadTooLarge)
        ));
        let mut tickets = Vec::new();
        for _ in 0..MAX_PENDING {
            tickets.push(c.submit(c.generation(), Command::Identity(vec![7; MAX_PAYLOAD])).unwrap());
        }
        assert!(matches!(c.submit(c.generation(), Command::InitializeVideo), Err(Error::QueueFull)));
        drop(tickets.pop());
        let p = c.submit(c.generation(), Command::Identity(vec![1])).unwrap();
        assert_eq!(p.wait(Duration::ZERO), Err(Error::Timeout));
        assert_eq!(lock(&c.shared.state).pending.len(), MAX_PENDING - 1);
        c.stop();
        for p in tickets {
            assert_eq!(p.wait(Duration::ZERO), Err(Error::Stopping));
        }
    }
    #[test]
    fn timeout_and_stop_while_native_command_is_in_flight() {
        struct Slow {
            started: mpsc::Sender<()>,
            release: mpsc::Receiver<()>,
            fail: bool,
        }
        impl Backend for Slow {
            fn tid(&self) -> u32 {
                123
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                self.started.send(()).unwrap();
                self.release.recv_timeout(Duration::from_secs(2)).unwrap();
                if self.fail { Err("injected native failure".into()) } else { Ok("mock".into()) }
            }
            fn pump(&mut self) {}
            fn shutdown(&mut self) {}
        }
        for stop in [false, true] {
            let (started_tx, started_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let (mut owner, client) = Owner::new(Slow { started: started_tx, release: release_rx, fail: !stop });
            let pending = client.submit(client.generation(), Command::InitializeVideo).unwrap();
            let c = client.clone();
            let worker = std::thread::spawn(move || {
                started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                if stop {
                    c.stop();
                }
                assert_eq!(pending.wait(Duration::ZERO), Err(if stop { Error::Stopping } else { Error::Timeout }));
                assert!(lock(&c.shared.state).pending.is_empty());
                release_tx.send(()).unwrap();
                c.stop();
            });
            owner.run(|| {});
            worker.join().unwrap();
            assert_eq!(client.phase(), Phase::Stopped);
            assert!(lock(&client.shared.state).pending.is_empty());
        }
    }

    #[test]
    fn frames_present_on_show_on_request_coalesced_and_on_expose() {
        type Log = Arc<Mutex<Vec<(u64, [i32; 4])>>>;
        struct Frames {
            presents: Log,
            expose: bool,
        }
        impl Backend for Frames {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {}
            fn shutdown(&mut self) {}
            fn window(&mut self, _: crate::video::Command) -> Result<Vec<u8>, String> {
                Ok(Vec::new())
            }
            fn window_events(&mut self) -> Vec<crate::video::WindowEvent> {
                if std::mem::take(&mut self.expose) { vec![crate::video::WindowEvent::Exposed(7)] } else { Vec::new() }
            }
            fn present(&mut self, id: u64, f: &crate::video::Frame) -> Result<crate::video::Presented, String> {
                lock(&self.presents).push((id, f.dirty.expect("only dirty frames are presented")));
                Ok(crate::video::Presented::Shown)
            }
        }
        let presents = Arc::new(Mutex::new(Vec::new()));
        let (mut owner, c) = Owner::new(Frames { presents: presents.clone(), expose: false });
        let frame: crate::video::SharedFrame = Arc::new(Mutex::new(crate::video::Frame::new(4, 3)));
        c.attach_frame(7, frame.clone());
        let cc = c.clone();
        let f = frame.clone();
        let p = presents.clone();
        let worker = std::thread::spawn(move || {
            let show = crate::video::Command::Show { id: 7, visible: true, activate: true };
            cc.submit(cc.generation(), Command::Window(show)).unwrap().wait(Duration::from_secs(2)).unwrap();
            // Two changes before the owner looks: one present of their union.
            lock(&f).mark([0, 0, 1, 1]);
            lock(&f).mark([2, 1, 3, 3]);
            cc.present(7);
            cc.present(7);
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while lock(&p).len() < 2 && std::time::Instant::now() < deadline {
                std::thread::yield_now();
            }
            cc.detach_frame(7);
            cc.present(7);
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        let got = lock(&presents).clone();
        assert_eq!(got, vec![(7, [0, 0, 4, 3]), (7, [0, 0, 3, 3])]);
        assert!(lock(&frame).dirty.is_none());
        // An exposed window is presented whole again.
        let presents = Arc::new(Mutex::new(Vec::new()));
        let (mut owner, c) = Owner::new(Frames { presents: presents.clone(), expose: true });
        c.attach_frame(7, Arc::new(Mutex::new(crate::video::Frame::new(2, 2))));
        let cc = c.clone();
        let worker = std::thread::spawn(move || {
            cc.submit(cc.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(2)).unwrap();
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        assert_eq!(lock(&presents).first(), Some(&(7, [0, 0, 2, 2])));
    }

    /// D741: the backend presents a copy of the frame taken under its lock,
    /// with the frame unlocked meanwhile, so drawing never waits for it.
    #[test]
    fn a_frame_is_presented_from_a_copy_without_its_lock() {
        type Seen = Arc<Mutex<Vec<(bool, Vec<u8>, Option<[i32; 4]>, bool)>>>;
        struct Frames {
            frame: crate::video::SharedFrame,
            seen: Seen,
        }
        impl Backend for Frames {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {}
            fn shutdown(&mut self) {}
            fn present(&mut self, _: u64, f: &crate::video::Frame) -> Result<crate::video::Presented, String> {
                let unlocked = self.frame.try_lock().is_ok();
                lock(&self.seen).push((unlocked, f.pixels.clone(), f.dirty, f.fit));
                Ok(crate::video::Presented::Shown)
            }
        }
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let frame: crate::video::SharedFrame = Arc::new(Mutex::new(crate::video::Frame::new(2, 1)));
        let (mut owner, c) = Owner::new(Frames { frame: frame.clone(), seen: seen.clone() });
        c.attach_frame(7, frame.clone());
        let cc = c.clone();
        let s = seen.clone();
        let worker = std::thread::spawn(move || {
            cc.submit(cc.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(2)).unwrap();
            {
                let mut f = lock(&frame);
                f.pixels.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
                f.fit = true;
                f.mark([1, 0, 2, 1]);
            }
            cc.present(7);
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while lock(&s).is_empty() && std::time::Instant::now() < deadline {
                std::thread::yield_now();
            }
            assert!(lock(&frame).dirty.is_none(), "cleaned when copied");
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        assert_eq!(*lock(&seen), vec![(true, vec![1, 2, 3, 4, 5, 6, 7, 8], Some([1, 0, 2, 1]), true)]);
    }

    /// D426: a frame drawn without a present request is presented once it
    /// has been dirty for [`STALE`], and not before.
    #[test]
    fn a_frame_nobody_asks_for_is_presented_when_stale() {
        type Log = Arc<Mutex<Vec<(u64, std::time::Instant)>>>;
        struct Frames(Log);
        impl Backend for Frames {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {}
            fn shutdown(&mut self) {}
            fn present(&mut self, id: u64, _: &crate::video::Frame) -> Result<crate::video::Presented, String> {
                lock(&self.0).push((id, std::time::Instant::now()));
                Ok(crate::video::Presented::Shown)
            }
        }
        let presents: Log = Arc::new(Mutex::new(Vec::new()));
        let (mut owner, c) = Owner::new(Frames(presents.clone()));
        let frame: crate::video::SharedFrame = Arc::new(Mutex::new(crate::video::Frame::new(4, 3)));
        c.attach_frame(7, frame.clone());
        let cc = c.clone();
        let p = presents.clone();
        let marked = Arc::new(Mutex::new(None));
        let m = marked.clone();
        let worker = std::thread::spawn(move || {
            cc.submit(cc.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(2)).unwrap();
            lock(&frame).mark([0, 0, 1, 1]);
            *lock(&m) = Some(std::time::Instant::now());
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while lock(&p).is_empty() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        let got = lock(&presents).clone();
        assert_eq!(got.len(), 1, "one present, unasked");
        let at = lock(&marked).expect("marked");
        assert!(got[0].1.duration_since(at) >= STALE - Duration::from_millis(1), "not before it is stale");
    }

    /// A backend that rings is pumped when it does and when something is due,
    /// and a frame that nobody asks for still ends the owner's sleep (D426).
    #[test]
    fn an_owner_with_a_ring_sleeps_until_something_happens() {
        #[derive(Default)]
        struct Seen {
            ring: Option<sys::window::Ring>,
            pumps: u32,
            presents: Vec<Instant>,
        }
        struct Rings(Arc<Mutex<Seen>>);
        impl Backend for Rings {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {
                lock(&self.0).pumps += 1;
            }
            fn set_ring(&mut self, ring: sys::window::Ring) {
                lock(&self.0).ring = Some(ring);
            }
            fn rest(&mut self, _: bool, _: &BTreeSet<u64>) -> Option<Duration> {
                None
            }
            fn shutdown(&mut self) {}
            fn present(&mut self, _: u64, _: &crate::video::Frame) -> Result<crate::video::Presented, String> {
                lock(&self.0).presents.push(Instant::now());
                Ok(crate::video::Presented::Shown)
            }
        }
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (mut owner, c) = Owner::new(Rings(seen.clone()));
        let frame: crate::video::SharedFrame = Arc::new(Mutex::new(crate::video::Frame::new(4, 3)));
        c.attach_frame(7, frame.clone());
        let user = std::thread::spawn(move || {
            let wait_for = |what: &dyn Fn(&Seen) -> bool| {
                let end = Instant::now() + Duration::from_secs(10);
                while !what(&lock(&seen)) {
                    assert!(Instant::now() < end);
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            c.submit(c.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(10)).unwrap();
            // Asleep for good.
            std::thread::sleep(STALE);
            let before = lock(&seen).pumps;
            std::thread::sleep(STALE);
            assert_eq!(lock(&seen).pumps, before, "nothing happens");
            let ring = lock(&seen).ring.clone().unwrap();
            (ring.0)();
            wait_for(&|s| s.pumps > before);
            // The second is drawn while the first keeps the owner awake.
            for n in 1..=2 {
                let marked = Instant::now();
                lock(&frame).mark([0, 0, 1, 1]);
                wait_for(&|s| s.presents.len() == n);
                assert!(lock(&seen).presents[n - 1] - marked >= STALE);
            }
            // A new size is told of too.
            std::thread::sleep(STALE * 2);
            lock(&frame).resize(5, 5);
            wait_for(&|s| s.presents.len() == 3);
            c.stop();
        });
        owner.run(|| {});
        user.join().unwrap();
    }

    /// D1034: while the backend waits for the window's last present to be
    /// drawn, the owner copies nothing and presents nothing; the frame stays
    /// dirty and is presented after a later pump, with what was drawn
    /// meanwhile.
    #[test]
    fn a_window_waiting_for_its_frame_is_not_copied_until_it_is_drawn() {
        type Log = Arc<Mutex<Vec<([i32; 4], u64)>>>;
        struct Frames {
            log: Log,
            pumps: u64,
            asked: u64,
        }
        impl Backend for Frames {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {
                self.pumps += 1;
            }
            fn shutdown(&mut self) {}
            fn waiting(&mut self, _: u64) -> bool {
                self.asked += 1;
                // Drawn after the third pump.
                self.pumps < 3
            }
            fn present(&mut self, _: u64, f: &crate::video::Frame) -> Result<crate::video::Presented, String> {
                lock(&self.log).push((f.dirty.expect("dirty"), self.pumps));
                Ok(crate::video::Presented::Shown)
            }
        }
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let (mut owner, c) = Owner::new(Frames { log: log.clone(), pumps: 0, asked: 0 });
        let frame: crate::video::SharedFrame = Arc::new(Mutex::new(crate::video::Frame::new(4, 3)));
        c.attach_frame(7, frame.clone());
        let cc = c.clone();
        let l = log.clone();
        let f = frame.clone();
        let worker = std::thread::spawn(move || {
            cc.submit(cc.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(2)).unwrap();
            lock(&f).mark([0, 0, 1, 1]);
            cc.present(7);
            lock(&f).mark([2, 2, 3, 3]);
            cc.present(7);
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while lock(&l).is_empty() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        let got = lock(&log).clone();
        assert_eq!(got.len(), 1, "one present, once drawn: {got:?}");
        assert!(got[0].1 >= 3, "not before the backend stopped waiting: {got:?}");
        assert_eq!(got[0].0, [0, 0, 3, 3], "everything drawn while it waited");
        assert!(owner.backend.asked >= 2, "asked at each retry");
        assert!(lock(&frame).dirty.is_none(), "clean once shown");
    }

    /// D1031: a present the backend defers keeps its rectangle dirty and is
    /// presented again after the next pump, once per pump, not in a loop.
    #[test]
    fn a_deferred_present_is_presented_again_after_the_next_pump() {
        type Log = Arc<Mutex<Vec<([i32; 4], u64, bool)>>>;
        struct Frames {
            log: Log,
            pumps: u64,
            defer: u32,
        }
        impl Backend for Frames {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                Ok("mock".into())
            }
            fn pump(&mut self) {
                self.pumps += 1;
            }
            fn shutdown(&mut self) {}
            fn present(&mut self, _: u64, f: &crate::video::Frame) -> Result<crate::video::Presented, String> {
                let deferred = self.defer > 0;
                self.defer = self.defer.saturating_sub(1);
                lock(&self.log).push((f.dirty.expect("dirty"), self.pumps, deferred));
                Ok(if deferred { crate::video::Presented::Deferred } else { crate::video::Presented::Shown })
            }
        }
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let (mut owner, c) = Owner::new(Frames { log: log.clone(), pumps: 0, defer: 2 });
        let frame: crate::video::SharedFrame = Arc::new(Mutex::new(crate::video::Frame::new(4, 3)));
        c.attach_frame(7, frame.clone());
        let cc = c.clone();
        let l = log.clone();
        let f = frame.clone();
        let worker = std::thread::spawn(move || {
            cc.submit(cc.generation(), Command::InitializeVideo).unwrap().wait(Duration::from_secs(2)).unwrap();
            lock(&f).mark([0, 0, 1, 1]);
            cc.present(7);
            // Drawn while the present waits: presented with it.
            while lock(&l).is_empty() {
                std::thread::sleep(Duration::from_millis(1));
            }
            lock(&f).mark([2, 2, 3, 3]);
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while !lock(&l).iter().any(|e| !e.2) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        let got = lock(&log).clone();
        assert_eq!(got.len(), 3, "two deferred presents, then the shown one: {got:?}");
        assert!(got[0].2 && got[1].2 && !got[2].2);
        assert_eq!(got[0].0, [0, 0, 1, 1]);
        assert_eq!(got[2].0, [0, 0, 3, 3], "the waiting rectangle and what was drawn since");
        assert!(got[0].1 < got[1].1 && got[1].1 < got[2].1, "each retry after another pump: {got:?}");
        assert!(lock(&frame).dirty.is_none(), "clean once shown");
    }

    /// D454: the gamepad part starts on demand without video, answers after
    /// a first pump, pumps every 4 ms with a pad open (8 ms without), gives
    /// the pad records to the pad waker, reports a posted command's failure
    /// and stops with the owner; a failed start pumps nothing.
    #[test]
    fn gamepads_start_on_demand_pump_and_stop() {
        use crate::gamepad::{Command as G, PadEvent, PadInfo, PadPower, PadState};
        type Trace = Arc<Mutex<Vec<(String, std::time::Instant)>>>;
        struct Pads {
            trace: Trace,
            fail_start: bool,
            open: bool,
            pending: Vec<PadEvent>,
        }
        impl Pads {
            fn note(&self, what: &str) {
                lock(&self.trace).push((what.to_string(), std::time::Instant::now()));
            }
        }
        impl Backend for Pads {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                self.note("video");
                Ok("mock".into())
            }
            fn pump(&mut self) {
                self.note("pump");
            }
            fn shutdown(&mut self) {
                self.note("destroy");
            }
            fn gamepad(&mut self, c: G) -> Result<Vec<u8>, String> {
                self.note(&format!("{c:?}"));
                match c {
                    G::Start { .. } if self.fail_start => Err("no joystick support".into()),
                    G::Start { .. } => {
                        self.open = true;
                        let info = PadInfo {
                            instance: 9,
                            name: "pad".into(),
                            vendor: 1,
                            product: 2,
                            version: 3,
                            wireless: false,
                            rumble: true,
                            power: PadPower::Wired,
                            path: None,
                            serial: None,
                        };
                        self.pending.push(PadEvent::Added(info, PadState::default()));
                        Ok(Vec::new())
                    }
                    G::Rumble { .. } => Err("rumble refused".into()),
                    G::TestStep => Ok(b"line (failed)\n".to_vec()),
                }
            }
            fn pad_events(&mut self) -> Vec<PadEvent> {
                std::mem::take(&mut self.pending)
            }
            fn pads_open(&self) -> bool {
                self.open
            }
        }
        // A failed start: an error answer, no gamepad part, no pumping.
        let trace: Trace = Arc::default();
        let (mut owner, c) = Owner::new(Pads { trace: trace.clone(), fail_start: true, open: false, pending: vec![] });
        let cc = c.clone();
        let worker = std::thread::spawn(move || {
            let r = cc.submit(cc.generation(), Command::Gamepad(G::Start { script: None })).unwrap();
            assert_eq!(r.wait(Duration::from_secs(2)), Err(Error::Native("no joystick support".into())));
            std::thread::sleep(Duration::from_millis(30));
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        let names: Vec<String> = lock(&trace).iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names, ["Start { script: None }", "destroy"]);
        // A start: answered after a pump, records to the waker, the cadence.
        let trace: Trace = Arc::default();
        let (mut owner, c) = Owner::new(Pads { trace: trace.clone(), fail_start: false, open: false, pending: vec![] });
        let woken = Arc::new(AtomicU64::new(0));
        let w = woken.clone();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (cw, sw) = (c.clone(), seen.clone());
        c.set_pad_waker(Arc::new(move || {
            w.fetch_add(1, Ordering::Relaxed);
            lock(&sw).extend(cw.drain_pad_events());
        }));
        let cc = c.clone();
        let (s, t) = (seen.clone(), trace.clone());
        let worker = std::thread::spawn(move || {
            let script = Some("sync".to_string());
            let done =
                cc.submit(cc.generation(), Command::Gamepad(G::Start { script })).unwrap().wait(Duration::from_secs(2));
            assert!(done.unwrap().pumps > 0, "answered after a pump");
            assert!(matches!(lock(&s).as_slice(), [PadEvent::Added(i, _)] if i.instance == 9), "applied by then");
            let step = cc.submit(cc.generation(), Command::Gamepad(G::TestStep)).unwrap();
            assert_eq!(step.wait(Duration::from_secs(2)).unwrap().payload, b"line (failed)\n");
            // A posted command's failure reaches the pad records.
            cc.post(cc.generation(), Command::Gamepad(G::Rumble { instance: 9, low: 1, high: 1 })).unwrap();
            assert_eq!(cc.post(cc.generation() + 1, Command::Gamepad(G::TestStep)), Err(Error::StaleGeneration));
            let start = std::time::Instant::now();
            std::thread::sleep(Duration::from_millis(200));
            let pumps = lock(&t).iter().filter(|(n, at)| n == "pump" && *at >= start).count();
            assert!((10..=80).contains(&pumps), "pumped about every 4 ms with a pad open: {pumps} in 200 ms");
            cc.stop();
            assert_eq!(cc.post(cc.generation(), Command::Gamepad(G::TestStep)), Err(Error::Stopping));
        });
        owner.run(|| {});
        worker.join().unwrap();
        assert!(woken.load(Ordering::Relaxed) > 20, "the pad waker runs after every pump");
        assert!(lock(&seen).contains(&PadEvent::Error("rumble refused".into())));
        let names: Vec<String> = lock(&trace).iter().map(|(n, _)| n.clone()).collect();
        assert!(!names.contains(&"video".to_string()), "no video for gamepads");
        assert_eq!(names.last().map(String::as_str), Some("destroy"));
        let start = names.iter().position(|n| n.starts_with("Start")).unwrap();
        assert_eq!(names[start + 1], "pump");
        // The cadence itself.
        let (mut owner, _c) =
            Owner::new(Pads { trace: Arc::default(), fail_start: false, open: false, pending: vec![] });
        assert_eq!(owner.interval(), None, "no polling before video or gamepads");
        owner.gamepads = true;
        assert_eq!(owner.interval(), Some(Duration::from_millis(8)));
        owner.backend.open = true;
        assert_eq!(owner.interval(), Some(Duration::from_millis(4)));
        owner.gamepads = false;
        owner.video = true;
        assert_eq!(owner.interval(), Some(Duration::from_millis(8)), "pads count only with the gamepad part");
    }

    /// D467: the audio part starts on demand without video, fills the
    /// endpoint table before it answers (after a first pump), turns later
    /// records into notifications for the audio waker, pumps every 8 ms
    /// (4 ms while a pad is open) and stops last, after the workers are
    /// detached and the other parts destroyed; a failed start is answered
    /// again without the backend and leaves the table empty.
    #[test]
    fn audio_starts_on_demand_notifies_and_stops_last() {
        use crate::audio::{AudioDevice, AudioEvent, Change, Command as A, DeviceFormat, Direction, State};
        type Trace = Arc<Mutex<Vec<String>>>;
        type Records = Arc<Mutex<Vec<AudioEvent>>>;
        struct Sound {
            trace: Trace,
            fail: bool,
            on: bool,
            pads: bool,
            records: Records,
        }
        impl Backend for Sound {
            fn tid(&self) -> u32 {
                1
            }
            fn initialize_video(&mut self) -> Result<String, String> {
                lock(&self.trace).push("video".into());
                Ok("mock".into())
            }
            fn pump(&mut self) {
                lock(&self.trace).push("pump".into());
            }
            fn shutdown(&mut self) {
                lock(&self.trace).push("destroy".into());
            }
            fn audio(&mut self, c: A) -> Result<Vec<AudioEvent>, String> {
                lock(&self.trace).push(format!("{c:?}"));
                if self.fail {
                    return Err("no PipeWire".into());
                }
                self.on = true;
                Ok(vec![
                    AudioEvent::Added(dev(2, Direction::Playback, "sink")),
                    AudioEvent::Added(dev(4, Direction::Recording, "mic")),
                    AudioEvent::DefaultChanged { direction: Direction::Playback, name: Some("sink".into()) },
                    AudioEvent::DefaultChanged { direction: Direction::Recording, name: Some("mic".into()) },
                ])
            }
            fn audio_events(&mut self) -> Vec<AudioEvent> {
                std::mem::take(&mut *lock(&self.records))
            }
            fn audio_on(&self) -> bool {
                self.on
            }
            fn pads_open(&self) -> bool {
                self.pads
            }
            fn stop_audio(&mut self) {
                lock(&self.trace).push("stop audio".into());
                self.on = false;
            }
        }
        fn dev(instance: u32, direction: Direction, name: &str) -> AudioDevice {
            let format = DeviceFormat { format: None, channels: 2, freq: 44100, sample_frames: 1024 };
            AudioDevice { instance, direction, name: name.into(), format }
        }
        let start = || Command::Audio(A::Start { stream_name: "game.exe".into() });
        let names = |t: &Trace| lock(t).clone();

        // A failed start: the same failure twice, the backend asked once,
        // no table, no pumping, nothing to stop.
        let trace: Trace = Arc::default();
        let sound = Sound { trace: trace.clone(), fail: true, on: false, pads: false, records: Arc::default() };
        let (mut owner, c) = Owner::new(sound);
        let cc = c.clone();
        let worker = std::thread::spawn(move || {
            for _ in 0..2 {
                let r = cc.submit(cc.generation(), start()).unwrap().wait(Duration::from_secs(2));
                assert_eq!(r, Err(Error::Native("no PipeWire".into())));
            }
            assert_eq!(cc.audio_endpoints(), crate::audio::Snapshot::default(), "the table stays empty");
            cc.stop();
        });
        owner.run(|| {});
        worker.join().unwrap();
        assert_eq!(names(&trace), ["Start { stream_name: \"game.exe\" }", "destroy"]);

        // A start, records, notifications, the waker and the order of stop.
        let trace: Trace = Arc::default();
        let records: Records = Arc::default();
        let sound = Sound { trace: trace.clone(), fail: false, on: false, pads: false, records: records.clone() };
        let (mut owner, c) = Owner::new(sound);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (cw, sw) = (c.clone(), seen.clone());
        c.set_audio_waker(Arc::new(move || {
            // No lock is held while the waker runs: it reads the table.
            let generation = cw.audio_endpoints().generation;
            assert!(cw.audio_notifications_pending(), "the waker ran for a notification");
            let d = cw.drain_audio_notifications();
            assert!(!cw.audio_notifications_pending());
            assert!(d.notifications.iter().all(|n| n.generation <= generation));
            lock(&sw).extend(d.notifications);
        }));
        let cc = c.clone();
        let worker = std::thread::spawn(move || {
            let long = Command::Audio(A::Start { stream_name: "x".repeat(crate::audio::MAX_STREAM_NAME + 1) });
            assert!(matches!(cc.submit(cc.generation(), long.clone()), Err(Error::PayloadTooLarge)));
            assert_eq!(cc.post(cc.generation(), long), Err(Error::PayloadTooLarge));
            let done = cc.submit(cc.generation(), start()).unwrap().wait(Duration::from_secs(2)).unwrap();
            assert!(done.pumps > 0, "answered after a pump");
            // The endpoints present at start are there, with no notification.
            let snap = cc.audio_endpoints();
            assert_eq!(snap.generation, 4);
            assert_eq!(snap.endpoints.len(), 2);
            assert!(snap.endpoints.iter().all(|e| e.state == State::Active && e.default));
            assert_eq!(cc.drain_audio_notifications(), crate::audio::Drained::default());
            let sink = snap.endpoints[0].guid;
            // Later records: notifications through the waker, after a pump.
            let wait_for = |n: usize| {
                let end = std::time::Instant::now() + Duration::from_secs(2);
                while lock(&seen).len() < n && std::time::Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(1));
                }
                lock(&seen).clone()
            };
            lock(&records).push(AudioEvent::Removed { instance: 2, direction: Direction::Playback });
            let got = wait_for(2);
            assert_eq!(got[0].change, Change::Removed(sink));
            assert_eq!(got[1].change, Change::DefaultChanged(None));
            lock(&records).push(AudioEvent::Added(dev(9, Direction::Playback, "sink")));
            let got = wait_for(4);
            assert_eq!(got[2].change, Change::Added(sink), "the same endpoint again");
            assert_eq!(got[3].change, Change::DefaultChanged(Some(sink)));
            assert_eq!(cc.audio_endpoints().generation, got[3].generation);
            // A second start answers at once.
            cc.submit(cc.generation(), start()).unwrap().wait(Duration::from_secs(2)).unwrap();
            cc.stop();
        });
        owner.run(|| lock(&trace).push("detach".into()));
        worker.join().unwrap();
        let t = names(&trace);
        assert!(!t.contains(&"video".to_string()), "no video for audio");
        assert_eq!(t.iter().filter(|n| n.starts_with("Start")).count(), 1, "one backend start");
        let at = |what: &str| t.iter().position(|n| n == what).unwrap();
        assert_eq!(t[at("Start { stream_name: \"game.exe\" }") + 1], "pump");
        assert!(at("detach") < at("destroy") && at("destroy") < at("stop audio"), "audio stops last: {t:?}");
        assert_eq!(t.last().map(String::as_str), Some("stop audio"));
        assert_eq!(c.phase(), Phase::Stopped);

        // The cadence.
        let sound = Sound { trace: Arc::default(), fail: false, on: false, pads: false, records: Arc::default() };
        let (mut owner, _c) = Owner::new(sound);
        assert_eq!(owner.interval(), None, "no polling before a part is on");
        owner.audio = Audio::On;
        assert_eq!(owner.interval(), None, "the backend's part is off");
        owner.backend.on = true;
        assert_eq!(owner.interval(), Some(Duration::from_millis(8)), "8 ms with audio on");
        owner.gamepads = true;
        assert_eq!(owner.interval(), Some(Duration::from_millis(8)));
        owner.backend.pads = true;
        assert_eq!(owner.interval(), Some(Duration::from_millis(4)), "an open pad wins");
        owner.backend.pads = false;
        owner.audio = Audio::Failed("no PipeWire".into());
        owner.gamepads = false;
        assert_eq!(owner.interval(), None, "a failed start pumps nothing");
    }

    #[test]
    fn simultaneous_quit_pending_commands_and_no_display_startup() {
        for _ in 0..100 {
            let backend = Mock::default();
            let trace = backend.trace.clone();
            let (mut owner, c) = Owner::new(backend);
            let gate = Arc::new(Barrier::new(2));
            let g = gate.clone();
            let cc = c.clone();
            let worker = std::thread::spawn(move || {
                g.wait();
                let p = cc.submit(cc.generation(), Command::Identity(vec![9]));
                cc.stop();
                if let Ok(p) = p {
                    let _ = p.wait(Duration::from_secs(1));
                }
            });
            gate.wait();
            owner.run(|| {});
            worker.join().unwrap();
            assert_eq!(c.phase(), Phase::Stopped);
            assert_eq!(*lock(&trace), vec!["destroy"]);
            assert!(matches!(c.submit(c.generation(), Command::InitializeVideo), Err(Error::Stopping)));
        }
    }
}
