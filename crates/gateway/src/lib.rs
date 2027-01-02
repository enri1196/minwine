//! The gateway: the default NT decode/dispatch/copy-out adapter (plan §4).
//!
//! RawCall decoding copies guest arguments into owned requests. The shared
//! NT layer dispatches them on the calling host thread, releasing its mutex
//! for blocking operations before copying the reply back to guest memory.

use std::sync::{Arc, Mutex, MutexGuard};

use guest_mem::GuestMemory;
use nt_abi::{Limits, NtReply, NtRequest};
use nt_layer::{Handled, NtLayer, Unblocked};
use nt_types::{NtStatus, RawCall};

pub use nt_layer::CallCtx;

/// What the guest runtime must do after a call.
///
/// Refines plan §4.1 (`-> NtStatus`): process exit has to be carried out by
/// the guest runtime (it owns the threads), so the gateway reports it
/// explicitly instead of encoding it in a status value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// Return this status to the guest in RAX.
    Return(NtStatus),
    /// Exit the guest process with this code. Never returns to guest code.
    ExitProcess(u32),
    /// End the calling thread with this code (M6, D71). Never returns to
    /// guest code.
    ExitThread(u32),
    /// The call was cancelled or is not served because the process is
    /// exiting (D72): the thread must park and never run guest code again.
    Park,
}

/// Internal NT dispatch adapter. Adding a call never changes this trait.
pub trait NtGateway: Send + Sync {
    /// `ctx` is the runtime's host thread identity, never guest call data.
    fn call(&self, ctx: CallCtx, call: &RawCall) -> Completion;
}

/// The registry watcher (D306, D870): sleep on the store's change counter,
/// then catch up and publish what another process's commit completed. Ends
/// when the NT layer is gone.
fn registry_watcher(nt: std::sync::Weak<Mutex<NtLayer>>, mem: Arc<dyn GuestMemory>, store: Arc<registry::Store>) {
    // Read before the first look: a commit after it wakes the wait below.
    let mut seen = store.change_counter();
    let mut looked = None;
    loop {
        let alive = watch_pass(&store, &mut looked, |_| {
            let nt = nt.upgrade()?;
            let mut b = nt.lock().unwrap_or_else(|p| p.into_inner());
            let reached = b.poll_registry();
            b.publish_registry(&mut GuestCopy(&*mem));
            Some(reached)
        });
        if !alive || nt.strong_count() == 0 {
            return;
        }
        store.wait_change(seen, std::time::Duration::from_secs(1));
        seen = store.change_counter();
    }
}

/// One look of the registry watcher (D870, D873): catch the store's hives
/// up with no NT-layer lock held, then run `locked` (the lock, the delivery
/// and the publication) only if a hive's sequence differs from what the
/// last `locked` delivered up to; `locked` gets the sequences caught up to.
/// A catch-up may wait for another process's checkpoint; the delivery
/// under the lock then usually finds every hive fresh. `looked` keeps what
/// `locked` returns, the sequences the delivery reached, so a hive it left
/// behind is looked at again by the next pass. False if `locked` found the
/// NT layer gone (`None`).
fn watch_pass(
    store: &registry::Store,
    looked: &mut Option<[Option<u64>; 3]>,
    locked: impl FnOnce(&[Option<u64>; 3]) -> Option<[Option<u64>; 3]>,
) -> bool {
    let now = registry::HiveKind::ALL.map(|k| store.hive(k).sequence().ok());
    if *looked == Some(now) {
        return true;
    }
    match locked(&now) {
        Some(reached) => {
            *looked = Some(reached);
            true
        }
        None => false,
    }
}

/// Guarded guest copies for a request's publication (D255).
struct GuestCopy<'a>(&'a dyn GuestMemory);

impl nt_layer::pending::CopyOut for GuestCopy<'_> {
    fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), nt_layer::pending::CopyFault> {
        self.0.write(addr, data).map_err(|_| nt_layer::pending::CopyFault)
    }

    fn write_parts(&mut self, parts: &[(u64, &[u8])]) -> Result<(), nt_layer::pending::CopyFault> {
        self.0.write_parts(parts).map_err(|_| nt_layer::pending::CopyFault)
    }
}

/// The NT layer runs in the same process, on the calling thread's
/// host stack (plan §4.3, concurrency model).
pub struct InProcessGateway {
    // One lock for the NT layer; blocking calls run outside it (D69). An
    // `Arc`, so the registry watcher thread can hold it weakly (D306).
    nt_layer: Arc<Mutex<NtLayer>>,
    /// The NT layer's byte-range locks, for synchronous transfers (D312).
    locks: Arc<nt_layer::locks::Locks>,
    mem: Arc<dyn GuestMemory>,
    limits: Limits,
    /// The registry watcher thread has been started (D306).
    watcher: std::sync::atomic::AtomicBool,
    /// Whom the NT layer serves, readable without its lock (D323).
    serving: Arc<nt_layer::Serving>,
}

impl std::fmt::Debug for InProcessGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InProcessGateway").field("limits", &self.limits).finish_non_exhaustive()
    }
}

impl InProcessGateway {
    pub fn new(mut nt_layer: NtLayer, mem: Arc<dyn GuestMemory>, limits: Limits) -> Self {
        // One round size for decode and the NT layer's staging (D985).
        nt_layer.set_io_round(limits.max_io_len);
        Self {
            locks: nt_layer.locks_table(),
            serving: nt_layer.serving(),
            nt_layer: Arc::new(Mutex::new(nt_layer)),
            mem,
            limits,
            watcher: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// After a dispatch, under the NT-layer lock: publish the registry
    /// notifications it completed (D306), and start the watcher thread the
    /// first time a notification is armed.
    fn after_dispatch(&self, b: &mut NtLayer) {
        b.publish_registry(&mut GuestCopy(&*self.mem));
        if !self.watcher.load(std::sync::atomic::Ordering::Relaxed)
            && let Some(store) = b.registry_watch()
            && !self.watcher.swap(true, std::sync::atomic::Ordering::AcqRel)
        {
            let nt = Arc::downgrade(&self.nt_layer);
            let mem = self.mem.clone();
            let _ = std::thread::Builder::new().name("minwine-registry".into()).spawn(move || {
                registry_watcher(nt, mem, store);
            });
        }
    }

    /// The NT layer, locked. A poisoned lock means a handler panicked
    /// earlier; the gate has already terminated the
    /// guest then (plan §4.2), and the state is only read on the way out.
    fn lock(&self) -> MutexGuard<'_, NtLayer> {
        self.nt_layer.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Run a decoded request to its reply, blocking without the NT-layer lock
    /// where it must; `None` if the thread must park (D72).
    fn run(&self, ctx: &CallCtx, mut req: NtRequest) -> Option<NtReply> {
        loop {
            // A read or write the executor takes wakes it after the lock is
            // released: the wake is a system call (D869).
            let transfer = matches!(
                req,
                NtRequest::ReadFile { .. } | NtRequest::WriteFile { .. } | NtRequest::DeviceIoControlFile { .. }
            );
            let handled = {
                let mut b = self.lock();
                if !b.serves(ctx.tid) {
                    return None;
                }
                let h = if transfer {
                    nt_layer::pending::with_deferred_wake(|| b.dispatch(ctx, req))
                } else {
                    b.dispatch(ctx, req)
                };
                self.after_dispatch(&mut b);
                h
            };
            if transfer {
                nt_layer::pending::wake_deferred();
            }
            match handled {
                Handled::Reply(r) => return Some(r),
                // A waited request (D361) that must wait is handed to the
                // executor under the NT-layer lock, taken again for it.
                Handled::Block(op) => match op.run_with(&mut |h| self.lock().hand_off(ctx, h), &*self.mem) {
                    Unblocked::Reply(r) => {
                        // A synchronous operation may finish after shutdown.
                        // Its resolved resources stay alive, but its thread
                        // must not resume guest code or copy a late reply out.
                        // A bare status copies nothing out: the shutdown
                        // check needs no NT-layer lock, which a woken waiter
                        // would otherwise take on every wake-up (D323).
                        if matches!(r, NtReply::Status(_)) {
                            return self.serving.serves(ctx.tid).then_some(r);
                        }
                        return self.lock().serves(ctx.tid).then_some(r);
                    }
                    Unblocked::Retry(r) => req = r,
                    Unblocked::Cancelled => return None,
                    Unblocked::Finish(f) => {
                        // Relock: the work left for the NT-layer lock, unless
                        // the process stopped serving the thread meanwhile.
                        let mut b = self.lock();
                        return b.serves(ctx.tid).then(|| b.finish(ctx, f));
                    }
                    Unblocked::Io(c) => {
                        // A read or write request's publication (D255): the
                        // guest copies, then the event and the APC, all under
                        // the NT-layer lock, so a shutdown committed under the
                        // same lock is never followed by a guest write.
                        let mut b = self.lock();
                        let mut out = GuestCopy(&*self.mem);
                        return b.complete_io(ctx, c, &mut out).map(NtReply::Status);
                    }
                    Unblocked::Transfer(t) => {
                        // A synchronous transfer (D312), published the same way.
                        let mut b = self.lock();
                        let mut out = GuestCopy(&*self.mem);
                        let r = b.complete_transfer(ctx, t, &mut out).map(NtReply::Status);
                        return r;
                    }
                },
            }
        }
    }

    /// An asynchronous executor's terminal completion of a request whose
    /// call already returned `STATUS_PENDING` (D257): published under the
    /// NT-layer lock with guarded guest copies, in D255's order (data,
    /// `IO_STATUS_BLOCK`, event, APC), then retired. A stale or repeated
    /// completion is refused and writes nothing.
    pub fn complete_request(
        &self,
        c: nt_layer::pending::Completion,
    ) -> Result<nt_layer::pending::Report, nt_layer::pending::IoError> {
        let mut b = self.lock();
        let mut out = GuestCopy(&*self.mem);
        b.complete_request(c, &mut out)
    }

    /// A round of a transfer longer than one round that an executor runs
    /// (D985): `copy` with guest memory, under the NT-layer lock, while
    /// request `id` is live and its process serves its initiator. A fault is
    /// `STATUS_ACCESS_VIOLATION`; a request no longer served is refused with
    /// what [`NtLayer::io_round`] says.
    pub fn transfer_round(
        &self,
        id: nt_layer::pending::RequestId,
        copy: &mut dyn FnMut(&dyn GuestMemory) -> Result<(), guest_mem::MemError>,
    ) -> Result<(), NtStatus> {
        let b = self.lock();
        b.io_round(id)?;
        copy(&*self.mem).map_err(|_| NtStatus::ACCESS_VIOLATION)
    }

    /// A cancel operation's own completion (D257): `found` if the executor
    /// reached the operation. Never ends the request.
    pub fn cancel_completed(
        &self,
        ticket: nt_layer::pending::CancelTicket,
        found: bool,
    ) -> Result<bool, nt_layer::pending::IoError> {
        self.lock().cancel_completed(ticket, found)
    }

    /// Access NT state for typed host setup, supervision and tests (D93).
    pub fn with_nt_layer<R>(&self, f: impl FnOnce(&mut NtLayer) -> R) -> R {
        f(&mut self.lock())
    }

    /// The same adapter the runtime uses for typed in-process setup (D93).
    pub fn memory(&self) -> Arc<dyn GuestMemory> {
        self.mem.clone()
    }

    /// Host thread setup; a suspended start still waits outside the NT lock.
    pub fn start_thread(&self, ctx: CallCtx, teb: u64) -> Completion {
        match self.run(&ctx, NtRequest::ThreadStart { teb }) {
            Some(NtReply::Status(s)) => Completion::Return(s),
            Some(NtReply::ExitThread { exit_status }) => Completion::ExitThread(exit_status),
            None => Completion::Park,
            _ => Completion::Return(NtStatus::INTERNAL_ERROR),
        }
    }
}

thread_local! {
    /// The calling thread's write staging for fast transfers (D312).
    static WRITE_BUFFER: std::cell::Cell<Vec<u8>> = const { std::cell::Cell::new(Vec::new()) };
}

/// The largest write staging a thread keeps.
const WRITE_BUFFER_KEEP: usize = 64 * 1024;

impl InProcessGateway {
    /// A synchronous file transfer with nothing to notify (D312): the
    /// handle resolved and checked under the lock, the host I/O without it,
    /// the outcome published under it again, as the ordinary path does, but
    /// with no request decoded, recorded or dispatched. `None` before
    /// anything happened sends the call down the ordinary path.
    fn fast_transfer(&self, ctx: &CallCtx, call: &RawCall) -> Option<Completion> {
        let t = nt_abi::decode_transfer(call, &self.limits)?;
        // The offset and a write's data (in the thread's staging, kept
        // between calls up to WRITE_BUFFER_KEEP bytes), in one batch: a
        // write's first round, whose later ones the transfer copies in as
        // it runs (D985).
        let mut data = if t.write { WRITE_BUFFER.take() } else { Vec::new() };
        data.clear();
        data.resize(if t.write { t.length.min(t.round) } else { 0 }, 0);
        let mut offset = [0u8; 8];
        let offset_len = if t.byte_offset_ptr == 0 { 0 } else { 8 };
        let mut parts = [(t.byte_offset_ptr, &mut offset[..offset_len]), (t.buffer, &mut data[..])];
        let copied = self.mem.read_parts(&mut parts).is_ok();
        let byte_offset = (offset_len != 0).then(|| i64::from_le_bytes(offset));
        let io = if copied { self.lock().fast_io(ctx, &t, byte_offset) } else { None };
        let outcome = io.map(|io| io.run(&data, &self.locks, &*self.mem));
        if t.write && data.capacity() <= WRITE_BUFFER_KEEP {
            WRITE_BUFFER.set(data);
        }
        // Bound before the lock: a call that goes down the ordinary path
        // must not take the NT-layer lock again here for nothing.
        let outcome = outcome?;
        let status = self.lock().complete_transfer(ctx, outcome, &mut GuestCopy(&*self.mem));
        Some(status.map_or(Completion::Park, Completion::Return))
    }
}

impl NtGateway for InProcessGateway {
    fn call(&self, ctx: CallCtx, call: &RawCall) -> Completion {
        if let Some(done) = self.fast_transfer(&ctx, call) {
            return done;
        }
        let req = match nt_abi::decode(call, &*self.mem, &self.limits) {
            Ok(r) => r,
            Err(s) => return Completion::Return(s),
        };
        let Some(reply) = self.run(&ctx, req) else { return Completion::Park };
        match reply {
            NtReply::ExitProcess { exit_status } => return Completion::ExitProcess(exit_status),
            NtReply::ExitThread { exit_status } => return Completion::ExitThread(exit_status),
            _ => {}
        }
        let done = nt_abi::complete(&reply, &*self.mem);
        if let Some(h) = done.orphan {
            // The guest never received the handle.
            self.lock().close_orphan(h);
        }
        Completion::Return(done.status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use guest_mem::{GuestMemoryExt, GuestPtr, VecMemory, field};
    use nt_layer::{Roots, STD_OUTPUT, Streams, SystemInfo, Vfs};
    use nt_types::abi::{BuffPtr, IoStatusBlock, ObjectAttributes, UnicodeString};
    use nt_types::{Handle, Sysno};
    use std::io::Write;
    use std::path::PathBuf;

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);
    impl Write for Capture {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    const BUF: u64 = 0x40_0000;
    const IOSB: u64 = 0x50_0000;
    const OA: u64 = 0x60_0000;

    fn setup(name: &str) -> (InProcessGateway, Arc<VecMemory>, Capture, PathBuf) {
        setup_with(name, Limits::default())
    }

    /// [`setup`] with the decode bounds `limits`.
    fn setup_with(name: &str, limits: Limits) -> (InProcessGateway, Arc<VecMemory>, Capture, PathBuf) {
        let dir = std::env::temp_dir().join(format!("minwine-gateway-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
        let out = Capture::default();
        let nt_layer = NtLayer::new(
            Streams::new(Box::new(std::io::empty()), Box::new(out.clone()), Box::new(std::io::sink())),
            vfs,
            SystemInfo { number_of_processors: 1, physical_pages: 1 },
        );
        let mem = Arc::new(VecMemory::new());
        mem.map_bytes(BUF, b"hello from the guest\n");
        mem.map(IOSB, 16);
        mem.map(OA, 0x200);
        let gw = InProcessGateway::new(nt_layer, mem.clone(), limits);
        (gw, mem, out, dir)
    }

    /// The main thread of the broker `setup` makes.
    const CTX: CallCtx = CallCtx { pid: 8, tid: 12 };

    /// An `OBJECT_ATTRIBUTES` at `OA` naming `name` (UTF-16LE bytes): its
    /// `UNICODE_STRING` at `OA + 0x80`, the text at `OA + 0x100`.
    fn put_oa(mem: &VecMemory, name: &[u8]) {
        let (us, text) = (OA + 0x80, OA + 0x100);
        mem.write_pod(GuestPtr::new(OA), &ObjectAttributes::new(us, 0)).unwrap();
        let n = name.len() as u16;
        mem.write_pod(GuestPtr::new(us), &UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) })
            .unwrap();
        mem.write(text, name).unwrap();
    }

    /// `IO_STATUS_BLOCK.Information` at `IOSB`.
    fn information(mem: &VecMemory) -> u64 {
        mem.read_pod(field!(GuestPtr::<IoStatusBlock>::new(IOSB), IoStatusBlock.information)).unwrap()
    }

    #[test]
    fn write_then_exit_end_to_end() {
        let (gw, mem, out, dir) = setup("write");
        let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, BUF, 21, 0, 0]);
        assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(&*out.0.lock().unwrap(), b"hello from the guest\n");
        assert_eq!(information(&mem), 21, "IO_STATUS_BLOCK.Information");

        let t = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 42]);
        assert_eq!(gw.call(CTX, &t), Completion::ExitProcess(42));
        assert_eq!(gw.with_nt_layer(|b| b.exit_status()), Some(42));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn decode_errors_reach_the_guest() {
        let (gw, _, out, dir) = setup("decode");
        let w = RawCall::new(Sysno::NtWriteFile, &[STD_OUTPUT.0, 0, 0, 0, IOSB, 0xdead_0000, 4, 0, 0]);
        assert_eq!(gw.call(CTX, &w), Completion::Return(NtStatus::ACCESS_VIOLATION));
        assert!(out.0.lock().unwrap().is_empty(), "nothing written on a decode failure");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_undeliverable_handle_is_closed() {
        let (gw, mem, _, dir) = setup("orphan");
        let name: Vec<u8> = "\\??\\C:\\work\\f".encode_utf16().flat_map(u16::to_le_bytes).collect();
        put_oa(&mem, &name);
        // The handle output lies in a page the guest cannot write.
        let c = RawCall::new(Sysno::NtCreateFile, &[0x7000_0000, 0xC010_0000, OA, IOSB, 0, 0, 0, 3, 0x20, 0, 0]);
        assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::ACCESS_VIOLATION));
        assert_eq!(gw.with_nt_layer(|b| b.handles().len()), 3, "only the std handles remain");
        assert!(dir.join("f").is_file(), "the file itself was created, as on Windows");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_blocking_wait_runs_without_the_nt_layer_lock_and_parks_at_exit() {
        let (gw, mem, _, dir) = setup("blocking");
        let gw = Arc::new(gw);
        let (out, zero) = (OA, OA + 0x10);
        mem.write_u64(zero, 0).unwrap();
        let c = RawCall::new(Sysno::NtCreateEvent, &[out, 0x1F_0003, 0, 0, 0]);
        assert_eq!(gw.call(CTX, &c), Completion::Return(NtStatus::SUCCESS));
        let e = mem.read_u64(out).unwrap();
        let registration = gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
        let other = CallCtx { pid: 8, tid: registration.tid };
        assert_eq!(gw.start_thread(other, 0x7000), Completion::Return(NtStatus::SUCCESS));
        // The other thread blocks; the main thread's calls still go through.
        let g = gw.clone();
        let waiter = std::thread::spawn(move || g.call(other, &RawCall::new(Sysno::NtWaitForSingleObject, &[e, 0, 0])));
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!waiter.is_finished());
        assert_eq!(gw.call(CTX, &RawCall::new(Sysno::NtSetEvent, &[e, 0])), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(waiter.join().unwrap(), Completion::Return(NtStatus(0)));
        // After NtTerminateProcess(NULL), the other thread parks.
        assert_eq!(gw.call(CTX, &RawCall::new(Sysno::NtResetEvent, &[e, 0])), Completion::Return(NtStatus::SUCCESS));
        let g = gw.clone();
        let waiter = std::thread::spawn(move || g.call(other, &RawCall::new(Sysno::NtWaitForSingleObject, &[e, 0, 0])));
        std::thread::sleep(std::time::Duration::from_millis(20));
        let t = RawCall::new(Sysno::NtTerminateProcess, &[0, 1]);
        assert_eq!(gw.call(CTX, &t), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(waiter.join().unwrap(), Completion::Park, "its wait was cancelled");
        let close = RawCall::new(Sysno::NtClose, &[e]);
        assert_eq!(gw.call(other, &close), Completion::Park, "and it is no longer served");
        let exit = RawCall::new(Sysno::NtTerminateThread, &[Handle::CURRENT_THREAD.0, 4]);
        assert_eq!(gw.call(CTX, &exit), Completion::ExitProcess(4), "the exiting thread is the last one");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn setup_reads_the_client_ids() {
        let (gw, _, _, dir) = setup("ids");
        assert_eq!(gw.with_nt_layer(|b| (b.process_id(), b.main_thread_id())), (8, 12));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn typed_start_gates_release_the_nt_lock_and_cancel_at_process_exit() {
        use nt_types::sync::thread as th;
        use std::sync::mpsc;
        use std::time::Duration;

        let (gateway, _, _, dir) = setup("typed-start");
        let gateway = Arc::new(gateway);
        let start = |g: &Arc<InProcessGateway>, tid| {
            let g = g.clone();
            let (send, recv) = mpsc::channel();
            let join = std::thread::spawn(move || {
                let result = g.start_thread(CallCtx { pid: CTX.pid, tid }, 0x7000);
                send.send(result).unwrap();
            });
            (recv, join)
        };
        let a = gateway.with_nt_layer(|nt| nt.register_thread(th::ALL_ACCESS, 0, th::CREATE_SUSPENDED, 0)).unwrap();
        let (reply, worker) = start(&gateway, a.tid);
        assert!(matches!(reply.recv_timeout(Duration::from_millis(20)), Err(mpsc::RecvTimeoutError::Timeout)));
        let resume = RawCall::new(Sysno::NtResumeThread, &[a.handle.0, 0]);
        assert_eq!(gateway.call(CTX, &resume), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(reply.recv_timeout(Duration::from_secs(5)).unwrap(), Completion::Return(NtStatus::SUCCESS));
        worker.join().unwrap();
        assert_eq!(
            gateway.start_thread(CallCtx { pid: CTX.pid, tid: a.tid }, 0x8000),
            Completion::Return(NtStatus::ACCESS_DENIED)
        );

        let b = gateway.with_nt_layer(|nt| nt.register_thread(th::ALL_ACCESS, 0, th::CREATE_SUSPENDED, 0)).unwrap();
        let (reply, worker) = start(&gateway, b.tid);
        assert!(matches!(reply.recv_timeout(Duration::from_millis(20)), Err(mpsc::RecvTimeoutError::Timeout)));
        let end_others = RawCall::new(Sysno::NtTerminateProcess, &[0, 0xC1234500]);
        assert_eq!(gateway.call(CTX, &end_others), Completion::Return(NtStatus::SUCCESS));
        assert_eq!(reply.recv_timeout(Duration::from_secs(5)).unwrap(), Completion::Park);
        worker.join().unwrap();
        assert_eq!(gateway.with_nt_layer(|nt| nt.register_thread(0, 0, 0, 0)), Err(NtStatus::PROCESS_IS_TERMINATING));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// D870: the watcher takes the NT-layer lock for its first look and for
    /// another process's commit, never for a wake that changed nothing, and
    /// the hives are caught up before the lock.
    #[test]
    fn the_watcher_locks_only_when_a_hive_moved() {
        use registry::{HiveKind, Store};
        let dir = std::env::temp_dir().join(format!("minwine-gateway-{}-watch", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let here = Store::open(&dir, "it").unwrap();
        let other = Store::open(&dir, "it").unwrap();
        let mut looked = None;
        let mut locks = Vec::new();
        // The delivery under the lock reaches what was caught up to.
        let mut pass = |looked: &mut Option<_>| {
            watch_pass(&here, looked, |now| {
                locks.push(now[HiveKind::User as usize]);
                Some(*now)
            })
        };
        assert!(pass(&mut looked), "the first look");
        assert!(pass(&mut looked), "nothing moved");
        let name: Vec<u16> = "Watched".encode_utf16().collect();
        let value: Vec<u16> = "v".encode_utf16().collect();
        other
            .hive(HiveKind::User)
            .write(|t| {
                let (k, _) = t.create_key(registry::ROOT, &name, None, 0)?;
                t.set_value(k, &value, 4, &1u32.to_le_bytes())
            })
            .unwrap();
        let committed = other.hive(HiveKind::User).sequence().unwrap();
        assert!(pass(&mut looked), "another process committed");
        assert!(pass(&mut looked), "nothing moved again");
        assert_eq!(locks.len(), 2, "{locks:?}");
        assert_eq!(locks[1], Some(committed), "caught up before the lock");
        assert!(!watch_pass(&here, &mut None, |_| None), "the NT layer is gone");
        drop((here, other));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// D873: a hive the delivery under the lock left behind (its sequence
    /// could not be read there) is looked at again: the next pass locks,
    /// though the watcher's own catch-up saw nothing new.
    #[test]
    fn a_hive_the_locked_delivery_left_behind_locks_again() {
        use registry::{HiveKind, Store};
        let dir = std::env::temp_dir().join(format!("minwine-gateway-{}-behind", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let here = Store::open(&dir, "it").unwrap();
        let other = Store::open(&dir, "it").unwrap();
        let mut looked = None;
        let user = HiveKind::User as usize;
        assert!(watch_pass(&here, &mut looked, |now| Some(*now)), "the first look");
        let name: Vec<u16> = "Behind".encode_utf16().collect();
        other.hive(HiveKind::User).write(|t| t.create_key(registry::ROOT, &name, None, 0).map(|_| ())).unwrap();
        let committed = other.hive(HiveKind::User).sequence().unwrap();
        // The delivery could not read the user hive: it stays behind.
        let mut locks = 0;
        assert!(watch_pass(&here, &mut looked, |now| {
            locks += 1;
            assert_eq!(now[user], Some(committed), "caught up before the lock");
            let mut reached = *now;
            reached[user] = None;
            Some(reached)
        }));
        // Nothing new outside the lock, yet the next pass locks again, and
        // that delivery reaches the commit.
        assert!(watch_pass(&here, &mut looked, |now| {
            locks += 1;
            Some(*now)
        }));
        assert!(watch_pass(&here, &mut looked, |now| {
            locks += 1;
            Some(*now)
        }));
        assert_eq!(locks, 2, "the hive left behind locks once more, then nothing moved");
        assert_eq!(looked.map(|l| l[user]), Some(Some(committed)));
        drop((here, other));
        std::fs::remove_dir_all(dir).unwrap();
    }
    mod apc;
    mod io;
    mod requests;
    mod timers;
    mod transfer;
    mod waits;
}
