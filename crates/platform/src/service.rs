//! Owned commands for the original-main SDL loop (D231–D232).
//!
//! Lock order: the one queue mutex protects admission/completion only. It is
//! never held during native work, guest execution, detach, or a caller wait.
//! A timeout/drop cancels a waiter; a running command owns all its data.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak, mpsc};
use std::time::Duration;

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
    /// Window frames GDI draws into (D337), and the windows whose frame
    /// changed since the owner last presented it.
    frames: BTreeMap<u64, crate::video::SharedFrame>,
    presents: BTreeSet<u64>,
}
#[derive(Debug)]
struct Shared {
    generation: u64,
    state: Mutex<State>,
    wake: Condvar,
    /// Called (outside the state lock) after window events were queued:
    /// the runtime moves them to the windows' message queues at once.
    waker: Mutex<Option<WakerSlot>>,
}

/// How long a frame may stay dirty before the owner presents it unasked
/// (D426): longer than a slow redraw takes, short enough for a program that
/// never retrieves messages.
pub const STALE: Duration = Duration::from_millis(100);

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
        lock(&self.shared.state).frames.insert(id, frame);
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
            self.shared.wake.notify_one();
        }
    }

    /// Call `waker` whenever the owner queues window events.
    pub fn set_waker(&self, waker: Waker) {
        *lock(&self.shared.waker) = Some(WakerSlot(waker));
    }
    pub fn drain_window_events(&self) -> Vec<crate::video::WindowEvent> {
        lock(&self.shared.state).events.drain(..).collect()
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
        self.shared.wake.notify_one();
        Ok(Pending { id, shared: Arc::downgrade(&self.shared), answer: rx })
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
        self.shared.wake.notify_all();
    }
}

/// Safe injection point for deterministic lifecycle/race tests. Production
/// implements it with the non-Send sys SDL owner, never a guest callback.
pub trait Backend {
    fn tid(&self) -> u32;
    fn initialize_video(&mut self) -> Result<String, String>;
    fn pump(&mut self);
    fn shutdown(&mut self);
    fn window(&mut self, _command: crate::video::Command) -> Result<Vec<u8>, String> {
        Err("window backend unavailable".into())
    }
    fn window_events(&mut self) -> Vec<crate::video::WindowEvent> {
        Vec::new()
    }
    /// Copy `frame`'s dirty part to window `id` and show it.
    fn present(&mut self, _id: u64, _frame: &crate::video::Frame) -> Result<(), String> {
        Err("window backend unavailable".into())
    }
}

#[derive(Debug)]
pub struct SdlBackend {
    owner: sys::sdl::Owner,
}
impl SdlBackend {
    pub fn new() -> Result<Self, String> {
        Ok(Self { owner: sys::sdl::Owner::new()? })
    }
}
impl Backend for SdlBackend {
    fn window(&mut self, command: crate::video::Command) -> Result<Vec<u8>, String> {
        command.run(&mut self.owner)
    }
    fn window_events(&mut self) -> Vec<crate::video::WindowEvent> {
        self.owner.drain_window_events()
    }
    fn present(&mut self, id: u64, f: &crate::video::Frame) -> Result<(), String> {
        let d = f.dirty.unwrap_or([0, 0, f.width as i32, f.height as i32]);
        match &f.shape {
            // A layered or shaped window's alpha channel (D443).
            Some(s) => self.owner.present(id, f.width, f.height, &s.argb(f), d, f.fit, true),
            None => self.owner.present(id, f.width, f.height, &f.pixels, d, f.fit, false),
        }
    }
    fn tid(&self) -> u32 {
        sys::thread::gettid()
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        self.owner.initialize_video()
    }
    fn pump(&mut self) {
        self.owner.pump();
    }
    fn shutdown(&mut self) {
        self.owner.shutdown();
    }
}

#[derive(Debug)]
pub struct Owner<B: Backend> {
    client: Client,
    backend: B,
    video: bool,
    pumps: u64,
}
impl<B: Backend> Owner<B> {
    pub fn new(backend: B) -> (Self, Client) {
        let generation = GENERATION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .expect("platform generation exhausted");
        let shared = Arc::new(Shared {
            generation,
            state: Mutex::new(State {
                phase: Phase::Running,
                next: 1,
                queue: VecDeque::new(),
                pending: BTreeMap::new(),
                events: VecDeque::new(),
                frames: BTreeMap::new(),
                presents: BTreeSet::new(),
            }),
            wake: Condvar::new(),
            waker: Mutex::new(None),
        });
        let client = Client { shared };
        (Self { client: client.clone(), backend, video: false, pumps: 0 }, client)
    }

    /// Run on the original main thread. No polling or SDL calls before video;
    /// once active pump at least every 8 ms while command/stop wakes are immediate.
    pub fn run(&mut self, detach_workers: impl FnOnce()) {
        loop {
            let job = {
                let mut state = lock(&self.client.shared.state);
                while state.phase == Phase::Running && state.queue.is_empty() && state.presents.is_empty() {
                    if self.video {
                        let (next, _) = self
                            .client
                            .shared
                            .wake
                            .wait_timeout(state, Duration::from_millis(8))
                            .unwrap_or_else(|p| p.into_inner());
                        state = next;
                        break;
                    }
                    state = self.client.shared.wake.wait(state).unwrap_or_else(|p| p.into_inner());
                }
                if state.phase != Phase::Running {
                    break;
                }
                state.queue.pop_front()
            };
            if let Some(Job { id, command }) = job {
                // A window shown presents its whole frame (after SDL's
                // show, which waits for the compositor's configure).
                let shown = match &command {
                    Command::Window(crate::video::Command::Show { id, visible: true, .. }) => Some(*id),
                    _ => None,
                };
                let payload = match command {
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
                };
                if let (Some(w), Ok(_)) = (shown, &payload) {
                    self.present_frame(w, true);
                }
                // Finish a first pump before acknowledging init, for observable
                // owner identity/pump evidence and no init-to-pump wait cycle.
                if self.video {
                    self.pump_events();
                }
                let answer =
                    payload.map(|payload| Completion { id, owner_tid: self.backend.tid(), pumps: self.pumps, payload });
                let tx = lock(&self.client.shared.state).pending.remove(&id);
                if let Some(tx) = tx {
                    let _ = tx.send(answer);
                }
            } else if self.video {
                self.pump_events();
            }
            self.present_pending();
        }
        detach_workers();
        lock(&self.client.shared.state).phase = Phase::WorkersDetached;
        self.backend.shutdown();
        self.video = false;
        lock(&self.client.shared.state).phase = Phase::ObjectsDestroyed;
        lock(&self.client.shared.state).phase = Phase::Stopped;
    }
}
impl<B: Backend> Owner<B> {
    /// Present the frames that asked for it, then those dirty for
    /// [`STALE`] without a finished redraw asking (D426).
    fn present_pending(&mut self) {
        let ids = std::mem::take(&mut lock(&self.client.shared.state).presents);
        for id in ids {
            self.present_frame(id, false);
        }
        if !self.video {
            return;
        }
        let frames: Vec<(u64, crate::video::SharedFrame)> =
            lock(&self.client.shared.state).frames.iter().map(|(id, f)| (*id, f.clone())).collect();
        for (id, f) in frames {
            if lock(&f).stale(STALE) {
                self.present_frame(id, false);
            }
        }
    }

    /// Present window `id`'s frame (all of it when `all`). Failures are
    /// window events for the runtime to log.
    fn present_frame(&mut self, id: u64, all: bool) {
        let Some(frame) = lock(&self.client.shared.state).frames.get(&id).cloned() else { return };
        let mut f = lock(&frame);
        if all {
            f.mark_all();
        }
        if f.dirty.is_none() {
            return;
        }
        let r = self.backend.present(id, &f);
        f.clean();
        drop(f);
        if let Err(e) = r {
            lock(&self.client.shared.state).events.push_back(crate::video::WindowEvent::Error(id, e));
        }
    }

    /// Pump the native events, queue the window events, wake the runtime.
    /// An exposed window is presented again here (D337).
    fn pump_events(&mut self) {
        self.backend.pump();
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
        drop(state);
        self.pumps += 1;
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
            fn present(&mut self, id: u64, f: &crate::video::Frame) -> Result<(), String> {
                lock(&self.presents).push((id, f.dirty.expect("only dirty frames are presented")));
                Ok(())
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
            fn present(&mut self, id: u64, _: &crate::video::Frame) -> Result<(), String> {
                lock(&self.0).push((id, std::time::Instant::now()));
                Ok(())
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
