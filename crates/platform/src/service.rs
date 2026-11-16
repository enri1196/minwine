//! Owned commands for the original-main SDL loop (D231–D232).
//!
//! Lock order: the one queue mutex protects admission/completion only. It is
//! never held during native work, guest execution, detach, or a caller wait.
//! A timeout/drop cancels a waiter; a running command owns all its data.

use std::collections::{BTreeMap, VecDeque};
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
        if matches!(&command,Command::Window(crate::video::Command::Create{title,..}) if title.len()>MAX_PAYLOAD) {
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
                while state.phase == Phase::Running && state.queue.is_empty() {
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
    /// Pump the native events, queue the window events, wake the runtime.
    fn pump_events(&mut self) {
        self.backend.pump();
        let events = self.backend.window_events();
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
