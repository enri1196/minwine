//! User APCs end to end through the dispatcher (M9 Task 07, D245): queued
//! by `NtQueueApcThread`, taken by their own thread after an alertable call
//! with `MinwineNextUserApc` and called by ntdll (D249, modelled here by
//! [`Apcs::ntdll`]), oldest first, nested and reentrant; an APC that raises
//! lets the rest run while the exception unwinds (D251); and the thread
//! alert of `NtAlertThread` and `NtTestAlert` (D246).
use super::*;
use nt_types::abi::{IoStatusBlock, UserApcRecord};
use std::sync::Weak;

const EVENT_ALL: u64 = 0x1F_0003;

nt_types::abi_struct! {
    #[layout(size = 0x100, no_padding)]
    /// A nested call's scratch (the tests' own layout): the `RawCall`, then
    /// `NtDelayExecution`'s interval. One per nesting level, from
    /// `page + 0x800`.
    #[repr(C)]
    struct Nested {
        call: [u8; 0xE0] = 0,
        interval: i64 = 0xE0,
        _rest: [u8; 0x18] = 0xE8,
    }
}

/// The guest double: records each APC's arguments and acts on its context.
/// It runs a routine either from ntdll's delivery loop after an alertable
/// call ([`Apcs::ntdll`], D249) or through the callback bridge at the
/// thread's start ([`Caller`]).
#[derive(Default)]
struct Apcs {
    rt: OnceLock<Weak<Runtime<MockHost>>>,
    /// A scratch page for the RawCalls a routine makes itself.
    page: u64,
    log: Mutex<Vec<(u64, [u64; 3])>>,
    /// What a nested call returned.
    nested: Mutex<Vec<NtStatus>>,
}

/// Contexts with a meaning for [`Apcs`].
const NEST: u64 = 100; // an alertable SleepEx(0) inside the routine
const REQUEUE: u64 = 200; // queues the APC with context REQUEUE + 1 to itself
const EXIT: u64 = 300; // ExitProcess(0x42)
const EXIT_THREAD: u64 = 400; // ExitThread(0x43)
const TEST: u64 = 500; // NtTestAlert inside the routine (D246)
const RAISE: u64 = 600; // raises an exception the routine does not handle (D249)
/// Logged (with routine 0) when RAISE's own `__finally` runs.
const FINALLY: u64 = 601;

/// How a routine of the double ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    Returned,
    /// It left through the gate's exit (`ExitProcess`, `ExitThread`).
    Gate(GateResult),
    /// An exception it did not handle: the guest unwinds past ntdll's
    /// delivery loop to a handler around the wait (D249).
    Raised,
}

impl Apcs {
    /// The routine at `entry`, as the guest would run it.
    fn routine(&self, entry: u64, a: [u64; 3]) -> Ended {
        self.log.lock().unwrap().push((entry, a));
        let Some(rt) = self.rt.get().and_then(Weak::upgrade) else { return Ended::Returned };
        // Nested calls use their own scratch, below the outer RawCall.
        let nested = GuestPtr::<Nested>::new(self.page + 0x800).add(self.nested.lock().unwrap().len());
        let at = field!(nested, Nested.call).addr();
        let gate = |call: RawCall| {
            rt.mem.write(at, &call.to_bytes()).unwrap();
            rt.dispatch(at)
        };
        let end = match a[0] {
            NEST => {
                let interval = field!(nested, Nested.interval);
                rt.mem.write_pod(interval, &0).unwrap();
                self.ntdll(&rt, at, RawCall::new(Sysno::NtDelayExecution, &[1, interval.addr()]))
            }
            REQUEUE => {
                Ended::Gate(gate(RawCall::new(Sysno::NtQueueApcThread, &[u64::MAX - 1, entry, REQUEUE + 1, 0, 0])))
            }
            TEST => self.ntdll(&rt, at, RawCall::new(Sysno::NtTestAlert, &[])),
            EXIT => return Ended::Gate(gate(RawCall::new(Sysno::NtTerminateProcess, &[u64::MAX, 0x42]))),
            // The test's only thread: a real NtTerminateThread would end the
            // process, so this models the gate's thread exit.
            EXIT_THREAD => return Ended::Gate(GateResult::ExitThread(0x43)),
            // Its `__finally`, which the unwind runs first, as it leaves the
            // routine (the search phase is not modelled).
            RAISE => {
                self.log.lock().unwrap().push((0, [FINALLY, 0, 0]));
                return Ended::Raised;
            }
            _ => return Ended::Returned,
        };
        match end {
            Ended::Gate(GateResult::Return(s)) => {
                self.nested.lock().unwrap().push(NtStatus(s));
                Ended::Returned
            }
            other => other,
        }
    }

    /// ntdll's stub (D249): the gate call at `at`; then, after an alertable
    /// wait or delay that returned `STATUS_USER_APC`, or `NtTestAlert`
    /// that returned `STATUS_SUCCESS`, take each queued APC with
    /// `MinwineNextUserApc` and run it, until none is left.
    fn ntdll(&self, rt: &Runtime<MockHost>, at: u64, call: RawCall) -> Ended {
        rt.mem.write(at, &call.to_bytes()).unwrap();
        let r = rt.dispatch(at);
        let deliver = match Sysno::from_raw(call.nr) {
            Some(Sysno::NtTestAlert) => r == GateResult::Return(NtStatus::SUCCESS.to_raw()),
            _ => r == GateResult::Return(NtStatus::USER_APC.to_raw()),
        };
        if deliver && let Some(end) = self.deliver(rt, at) {
            return end;
        }
        Ended::Gate(r)
    }

    /// ntdll's delivery loop: take and run each queued APC, each in the APC
    /// dispatch frame. `None` when none is left; else how a routine ended
    /// it. An exception a routine does not handle unwinds the dispatch
    /// frame, whose unwind handler runs this loop again (D251): the APCs
    /// still queued run before the handler around the wait.
    fn deliver(&self, rt: &Runtime<MockHost>, at: u64) -> Option<Ended> {
        let record = at + 0xC0;
        loop {
            rt.mem.write(at, &RawCall::new(Sysno::MinwineNextUserApc, &[record]).to_bytes()).unwrap();
            match rt.dispatch(at) {
                GateResult::Return(s) if s == NtStatus::SUCCESS.to_raw() => {}
                GateResult::Return(s) if s == NtStatus::NO_MORE_ENTRIES.to_raw() => return None,
                other => return Some(Ended::Gate(other)),
            }
            let v = rt.mem.read_pod(GuestPtr::<UserApcRecord>::new(record)).unwrap();
            match self.routine(v.routine, [v.context, v.argument1, v.argument2]) {
                Ended::Returned => {}
                Ended::Raised => {
                    return Some(match self.deliver(rt, at) {
                        Some(Ended::Gate(g)) => Ended::Gate(g),
                        _ => Ended::Raised,
                    });
                }
                other => return Some(other),
            }
        }
    }
}

/// The callback bridge's caller: the thread-start delivery (D245) and
/// `DllMain`.
struct Caller(Arc<Apcs>);

impl GuestCaller for Caller {
    fn call(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let a: [u64; 3] = frame.arguments().try_into().unwrap();
        Ok(match self.0.routine(entry, a) {
            Ended::Gate(GateResult::Exit(code)) => GuestReturn::Exited(code),
            Ended::Gate(GateResult::ExitThread(code)) => GuestReturn::ThreadExited(code),
            // At the bridge's host boundary the exception ends the process
            // with its code (D79).
            Ended::Raised => GuestReturn::Exited(0xE042_4200),
            _ => GuestReturn::Returned(0xDEAD_BEEF_0000_0001),
        })
    }
}

struct A {
    rt: Arc<Runtime<MockHost>>,
    gw: Arc<InProcessGateway>,
    page: u64,
    apcs: Arc<Apcs>,
    /// A routine inside a dynamically loaded image.
    routine: u64,
    base: u64,
    _current: threads::CurrentGuard,
    dir: PathBuf,
}

impl Drop for A {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl A {
    fn new(name: &str) -> A {
        let dir = std::env::temp_dir().join(format!("minwine-apc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["system32", "app", "work", "Windows"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("system32/fixdll.dll"), fixture("fixdll.dll")).unwrap();
        let vm = Arc::new(Mutex::new(Vm::new(MockHost::default(), GUEST_START, GUEST_END)));
        let mem = Arc::new(VmMemory(vm.clone()));
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir.join("system32")), work: None }).unwrap();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink()));
        let b = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let ctx = CallCtx { pid: b.process_id() as u32, tid: b.main_thread_id() as u32 };
        let gw = Arc::new(InProcessGateway::new(b, mem, Limits::default()));
        let rt = Runtime::new_in_process(vm, gw.clone(), ctx);
        rt.with_modules(|m, _| m.set_application_path(r"C:\app\main.exe")).unwrap();
        lock(&rt.modules).end_process_start();
        let page = rt
            .with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            })
            .unwrap();
        let apcs = Arc::new(Apcs { page, ..Apcs::default() });
        let info = ThreadInfo::new(ctx.tid, 0);
        rt.threads.add(info.clone());
        let current =
            threads::enter(Current { gw: rt.main_gateway(), ctx, caller: Arc::new(Caller(apcs.clone())), info });
        let mut a = A { rt, gw, page, apcs, routine: 0, base: 0, _current: current, dir };
        // DllMain answers TRUE through the double.
        let name = a.unicode("fixdll.dll");
        // The module handle's output.
        let handle = GuestPtr::<u64>::new(page + 0x400);
        assert_eq!(a.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, name, handle.addr()])), NtStatus::SUCCESS);
        a.base = a.rt.mem.read_pod(handle).unwrap();
        a.routine = lock(&a.rt.modules).get("fixdll.dll").unwrap().entry.unwrap();
        a.apcs.log.lock().unwrap().clear();
        let _ = a.apcs.rt.set(Arc::downgrade(&a.rt));
        a
    }

    /// A call through ntdll's stub, which runs the APCs an alertable call
    /// left queued (D249).
    fn call(&self, call: RawCall) -> GateResult {
        match self.apcs.ntdll(&self.rt, self.page, call) {
            Ended::Gate(r) => r,
            other => panic!("{other:?}"),
        }
    }

    /// The gate call alone, as a guest without ntdll's stub would make it.
    fn gate(&self, call: RawCall) -> GateResult {
        self.rt.mem.write(self.page, &call.to_bytes()).unwrap();
        self.rt.dispatch(self.page)
    }

    fn status(&self, call: RawCall) -> NtStatus {
        match self.call(call) {
            GateResult::Return(s) => NtStatus(s),
            other => panic!("{other:?}"),
        }
    }

    fn unicode(&self, s: &str) -> u64 {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let at = self.page + 0x200;
        let (n, text) = (units.len() as u16, at + 16);
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.rt.mem.write_pod(GuestPtr::new(at), &us).unwrap();
        self.rt.mem.write(text, &units).unwrap();
        at
    }

    fn queue(&self, thread: u64, routine: u64, context: u64) -> NtStatus {
        self.status(RawCall::new(Sysno::NtQueueApcThread, &[thread, routine, context, context + 1, context + 2]))
    }

    fn event(&self) -> u64 {
        let out = self.page + 0x500;
        let c = RawCall::new(Sysno::NtCreateEvent, &[out, EVENT_ALL, 0, 0, 0]);
        assert_eq!(self.status(c), NtStatus::SUCCESS);
        self.rt.mem.read_u64(out).unwrap()
    }

    /// A `LARGE_INTEGER` at a fixed scratch slot.
    fn time(&self, t: i64) -> u64 {
        let at = self.page + 0x600;
        self.rt.mem.write_u64(at, t as u64).unwrap();
        at
    }

    fn contexts(&self) -> Vec<u64> {
        self.apcs.log.lock().unwrap().iter().map(|(_, a)| a[0]).collect()
    }
}

const SELF: u64 = u64::MAX - 1;

#[test]
fn apcs_run_oldest_first_and_only_at_alertable_waits() {
    let a = A::new("fifo");
    let e = a.event();
    for n in [1, 2] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    let zero = a.time(0);
    // Non-alertable waits and delays never run them.
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 0, zero])), NtStatus::TIMEOUT);
    let ms = a.time(-10_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[0, ms])), NtStatus::SUCCESS);
    assert!(a.contexts().is_empty());
    // An alertable wait runs both, in order, with their arguments, and
    // returns STATUS_USER_APC (WAIT_IO_COMPLETION).
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0])), NtStatus::USER_APC);
    let log = a.apcs.log.lock().unwrap().clone();
    assert_eq!(log, vec![(a.routine, [1, 2, 3]), (a.routine, [2, 3, 4])]);
    let zero = a.time(0);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, zero])), NtStatus::TIMEOUT, "none left");
    // The other alertable calls.
    let ms = a.time(-10_000);
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, ms])), NtStatus::SUCCESS, "nothing queued");
    assert_eq!(a.queue(SELF, a.routine, 3), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(i64::MIN)])), NtStatus::USER_APC);
    assert_eq!(a.queue(SELF, a.routine, 4), NtStatus::SUCCESS);
    let list = a.page + 0x700;
    a.rt.mem.write_u64(list, e).unwrap();
    let many = RawCall::new(Sysno::NtWaitForMultipleObjects, &[1, list, 1, 1, 0]);
    assert_eq!(a.status(many), NtStatus::USER_APC);
    assert_eq!(a.queue(SELF, a.routine, 5), NtStatus::SUCCESS);
    let s = a.event();
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[s, e, 1, 0]);
    assert_eq!(a.status(saw), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![1, 2, 3, 4, 5]);
}

impl A {
    fn create(&self, nr: Sysno, args: &[u64]) -> u64 {
        let out = self.page + 0x500;
        let mut all = vec![out];
        all.extend_from_slice(args);
        assert_eq!(self.status(RawCall::new(nr, &all)), NtStatus::SUCCESS);
        self.rt.mem.read_u64(out).unwrap()
    }

    /// A non-alertable zero-timeout wait.
    fn poll(&self, h: u64) -> NtStatus {
        let zero = self.time(0);
        self.status(RawCall::new(Sysno::NtWaitForSingleObject, &[h, 0, zero]))
    }
}

/// A pending APC wins over a signalled object (D247, Windows' order, which
/// the native `m9_apc` run showed): every alertable wait runs the APC and
/// returns `STATUS_USER_APC`, and the object is not consumed.
#[test]
fn a_pending_apc_runs_before_a_signalled_object_is_taken() {
    let a = A::new("apc-first");
    // The native observation: a set event, one APC queued.
    let s = a.event();
    assert_eq!(a.status(RawCall::new(Sysno::NtSetEvent, &[s, 0])), NtStatus::SUCCESS);
    assert_eq!(a.queue(SELF, a.routine, 1), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[s, 1, 0])), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![1]);
    assert_eq!(a.poll(s), NtStatus(0), "the event is still set");
    // An auto-reset event, a semaphore and a mutex, through each wait.
    let auto = a.create(Sysno::NtCreateEvent, &[EVENT_ALL, 0, 1, 1]);
    let sem = a.create(Sysno::NtCreateSemaphore, &[EVENT_ALL, 0, 1, 1]);
    let mutex = a.create(Sysno::NtCreateMutant, &[0x1F_0001, 0, 0]);
    let list = a.page + 0x700;
    let mut n = 1;
    for o in [auto, sem, mutex] {
        a.rt.mem.write_u64(list, o).unwrap();
        let waits = [
            RawCall::new(Sysno::NtWaitForSingleObject, &[o, 1, 0]),
            RawCall::new(Sysno::NtWaitForMultipleObjects, &[1, list, 1, 1, 0]),
            RawCall::new(Sysno::NtWaitForMultipleObjects, &[1, list, 0, 1, 0]),
        ];
        for w in waits {
            n += 1;
            assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
            assert_eq!(a.status(w), NtStatus::USER_APC, "{o:#x}: {:?}", w.nr);
            assert_eq!(a.contexts().last(), Some(&n));
        }
        assert_eq!(a.poll(o), NtStatus(0), "{o:#x} not consumed");
        if o != mutex {
            assert_eq!(a.poll(o), NtStatus::TIMEOUT, "{o:#x} taken once");
        }
    }
    // Signal-and-wait: the signal is kept (a released mutex stays
    // released), the waited object is not taken.
    let target = a.create(Sysno::NtCreateEvent, &[EVENT_ALL, 0, 1, 1]);
    n += 1;
    assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    let saw = RawCall::new(Sysno::NtSignalAndWaitForSingleObject, &[mutex, target, 1, 0]);
    assert_eq!(a.status(saw), NtStatus::USER_APC);
    assert_eq!(a.contexts().last(), Some(&n));
    let m = a.gw.with_nt_layer(|nt| nt.engine().has_user_apcs(a.rt.ctx.tid));
    assert!(!m, "no APC mark left");
    assert_eq!(a.poll(target), NtStatus(0), "not taken");
    // An alertable delay runs it too (it waits for no object).
    n += 1;
    assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(i64::MIN)])), NtStatus::USER_APC);
    // With none queued, an alertable wait takes the object.
    assert_eq!(a.status(RawCall::new(Sysno::NtSetEvent, &[auto, 0])), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[auto, 1, 0])), NtStatus(0));
    assert_eq!(a.contexts().len() as u64, n);
}

#[test]
fn queueing_checks_the_routine_and_pins_its_image() {
    let a = A::new("pin");
    assert!(!lock(&a.rt.modules).get("fixdll.dll").unwrap().pinned);
    assert_eq!(a.queue(SELF, 0xdead_0000, 1), NtStatus::NOT_SUPPORTED, "outside every image");
    assert_eq!(a.queue(SELF, 0, 1), NtStatus::NOT_SUPPORTED, "NULL");
    assert_eq!(a.queue(SELF, a.base - 1, 1), NtStatus::NOT_SUPPORTED);
    assert_eq!(a.queue(0x7770, a.routine, 1), NtStatus::INVALID_HANDLE);
    assert_eq!(a.queue(Handle::CURRENT_PROCESS.0, a.routine, 1), NtStatus::OBJECT_TYPE_MISMATCH);
    let e = a.event();
    assert_eq!(a.queue(e, a.routine, 1), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(a.queue(SELF, a.routine, 1), NtStatus::SUCCESS);
    assert!(lock(&a.rt.modules).get("fixdll.dll").unwrap().pinned, "pinned while queued (D232)");
    assert_eq!(a.status(RawCall::new(Sysno::LdrUnloadDll, &[a.base])), NtStatus::SUCCESS);
    assert!(lock(&a.rt.modules).get("fixdll.dll").is_some(), "still mapped");
    // Every routine queued so far was in the image; the one queued runs.
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![1]);
}

#[test]
fn nested_and_reentrant_delivery() {
    let a = A::new("nested");
    // The first APC waits alertably: the two queued after it run inside it.
    for n in [NEST, 1, 2] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![NEST, 1, 2]);
    assert_eq!(*a.apcs.nested.lock().unwrap(), vec![NtStatus::USER_APC], "the nested wait ran them");
    // An APC queued by a running APC runs in the same delivery.
    a.apcs.log.lock().unwrap().clear();
    a.apcs.nested.lock().unwrap().clear();
    assert_eq!(a.queue(SELF, a.routine, REQUEUE), NtStatus::SUCCESS);
    let e = a.event();
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0])), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![REQUEUE, REQUEUE + 1]);
    assert_eq!(*a.apcs.nested.lock().unwrap(), vec![NtStatus::SUCCESS]);
    // A nested wait with nothing left is an ordinary wait.
    a.apcs.log.lock().unwrap().clear();
    a.apcs.nested.lock().unwrap().clear();
    assert_eq!(a.queue(SELF, a.routine, NEST), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), NtStatus::USER_APC);
    assert_eq!(*a.apcs.nested.lock().unwrap(), vec![NtStatus::SUCCESS]);
}

#[test]
fn an_apc_that_ends_its_thread_or_the_process_ends_the_wait() {
    let a = A::new("exit");
    for n in [EXIT_THREAD, 1] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.call(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), GateResult::ExitThread(0x43));
    assert_eq!(a.contexts(), vec![EXIT_THREAD], "nothing after the exit");
    let b = A::new("exit-process");
    assert_eq!(b.queue(SELF, b.routine, EXIT), NtStatus::SUCCESS);
    let e = b.event();
    assert_eq!(b.call(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0])), GateResult::Exit(0x42));
}

#[test]
fn apcs_run_only_on_their_own_thread() {
    let a = A::new("owner");
    let r = a.gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
    let other = CallCtx { pid: a.rt.ctx.pid, tid: r.tid };
    assert_eq!(a.gw.start_thread(other, 0x7000), Completion::Return(NtStatus::SUCCESS));
    assert_eq!(a.queue(r.handle.0, a.routine, 7), NtStatus::SUCCESS);
    // This thread's alertable wait neither runs nor sees it.
    let e = a.event();
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, a.time(0)])), NtStatus::TIMEOUT);
    assert!(a.contexts().is_empty());
    // The target thread runs it, through its own caller.
    let theirs = Arc::new(Apcs { page: a.page + 0x4000, ..Apcs::default() });
    std::thread::scope(|s| {
        let (rt, theirs) = (&a.rt, theirs.clone());
        s.spawn(move || {
            let info = ThreadInfo::new(other.tid, 0);
            rt.threads.add(info.clone());
            let caller = Arc::new(Caller(theirs.clone()));
            let _current = threads::enter(Current { gw: rt.main_gateway(), ctx: other, caller, info });
            let at = rt.with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            });
            let at = at.unwrap();
            let wait = RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0]);
            assert_eq!(theirs.ntdll(rt, at, wait), Ended::Gate(GateResult::Return(NtStatus::USER_APC.to_raw())));
        });
    });
    assert_eq!(theirs.log.lock().unwrap().clone(), vec![(a.routine, [7, 8, 9])]);
    assert!(a.contexts().is_empty(), "never on the queueing thread");
}

// ------------------------------------------------ ntdll calls the APCs (D249)

impl A {
    /// `MinwineNextUserApc` into the record at `record`, without ntdll.
    fn next(&self, record: u64) -> NtStatus {
        match self.gate(RawCall::new(Sysno::MinwineNextUserApc, &[record])) {
            GateResult::Return(s) => NtStatus(s),
            other => panic!("{other:?}"),
        }
    }

    fn record(&self, record: u64) -> [u64; 4] {
        let r = self.rt.mem.read_pod(GuestPtr::<UserApcRecord>::new(record)).unwrap();
        [r.routine, r.context, r.argument1, r.argument2]
    }
}

/// The gate call of an alertable wait, a delay or `NtTestAlert` runs no
/// APC itself: it ends with them queued, and `MinwineNextUserApc` hands
/// them to the calling thread one at a time, oldest first, with their
/// routine and arguments.
#[test]
fn the_gate_leaves_the_apcs_for_ntdll_to_call() {
    let a = A::new("ntdll-calls");
    let e = a.event();
    let record = a.page + 0x900;
    for (n, call) in [
        RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0]),
        RawCall::new(Sysno::NtDelayExecution, &[1, a.time(i64::MIN)]),
        RawCall::new(Sysno::NtTestAlert, &[]),
    ]
    .into_iter()
    .enumerate()
    {
        let n = 10 * n as u64;
        for k in [n + 1, n + 2] {
            assert_eq!(a.queue(SELF, a.routine, k), NtStatus::SUCCESS);
        }
        let expect = if call.nr == Sysno::NtTestAlert as u32 { NtStatus::SUCCESS } else { NtStatus::USER_APC };
        assert_eq!(a.gate(call), GateResult::Return(expect.to_raw()), "{n}");
        assert!(a.contexts().is_empty(), "the runtime called none");
        for k in [n + 1, n + 2] {
            assert_eq!(a.next(record), NtStatus::SUCCESS);
            assert_eq!(a.record(record), [a.routine, k, k + 1, k + 2]);
        }
        assert_eq!(a.next(record), NtStatus::NO_MORE_ENTRIES);
        let zero = a.time(0);
        let poll = RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, zero]);
        assert_eq!(a.gate(poll), GateResult::Return(NtStatus::TIMEOUT.to_raw()), "no stale alert");
    }
    // Nothing queued: no record is written, and no APC is reported.
    a.rt.mem.write_u64(record, 0x5555).unwrap();
    assert_eq!(a.next(record), NtStatus::NO_MORE_ENTRIES);
    assert_eq!(a.gate(RawCall::new(Sysno::NtTestAlert, &[])), GateResult::Return(NtStatus::SUCCESS.to_raw()));
}

/// The record must be writable before an APC is taken: a bad pointer loses
/// none. The decoder refuses NULL and a misaligned record.
#[test]
fn next_user_apc_checks_its_record_first() {
    let a = A::new("next-record");
    assert_eq!(a.queue(SELF, a.routine, 1), NtStatus::SUCCESS);
    assert_eq!(a.next(0), NtStatus::ACCESS_VIOLATION);
    assert_eq!(a.next(a.page + 0x904), NtStatus::DATATYPE_MISALIGNMENT);
    // Unmapped and read-only memory: STATUS_ACCESS_VIOLATION.
    let ro =
        a.rt.with_vm(|vm| {
            let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadOnly)?;
            vm.commit(p, 0x1000, Protect::ReadOnly).map(|()| p)
        })
        .unwrap();
    assert_eq!(a.next(ro), NtStatus::ACCESS_VIOLATION, "read-only");
    assert_eq!(a.next(ro + 0x2000), NtStatus::ACCESS_VIOLATION, "reserved, not committed");
    assert_eq!(a.next(GUEST_END - 0x10), NtStatus::ACCESS_VIOLATION, "unmapped");
    // The APC is still queued: the next good call takes it.
    assert_eq!(a.next(a.page + 0x900), NtStatus::SUCCESS);
    assert_eq!(a.record(a.page + 0x900)[1], 1);
    assert_eq!(a.next(a.page + 0x900), NtStatus::NO_MORE_ENTRIES);
}

/// An APC that raises an exception it does not handle (D249, D251): the
/// guest unwinds ntdll's loop to the handler around the wait. The APCs still
/// queued run while it unwinds, once each, oldest first, after the raising
/// routine's own `__finally` and before that handler (the test, which goes
/// on when `ntdll` returns). The wait does not return; nothing is left
/// queued or pending, so a later alertable `SleepEx(0)` (an alertable delay
/// of 0) runs nothing and returns `STATUS_SUCCESS`, and `NtTestAlert` too.
#[test]
fn an_apc_that_raises_lets_the_rest_run_while_it_unwinds() {
    let a = A::new("raise");
    let e = a.event();
    let nothing_left = |what: &str| {
        let m = a.gw.with_nt_layer(|nt| nt.engine().has_user_apcs(a.rt.ctx.tid));
        assert!(!m, "{what}: no APC mark left");
        let n = a.contexts().len();
        assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), NtStatus::SUCCESS, "{what}");
        let zero = a.time(0);
        assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, zero])), NtStatus::TIMEOUT, "{what}");
        assert_eq!(a.test_alert(), NtStatus::SUCCESS, "{what}");
        assert_eq!(a.contexts().len(), n, "{what}: nothing ran afterwards");
    };
    for n in [RAISE, 1, 2] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    let infinite = RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0]);
    assert_eq!(a.apcs.ntdll(&a.rt, a.page, infinite), Ended::Raised);
    assert_eq!(a.contexts(), vec![RAISE, FINALLY, 1, 2], "the rest ran during the unwind, once each");
    nothing_left("wait");
    // The same from an alertable delay and from NtTestAlert.
    for n in [RAISE, 3] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    let delay = RawCall::new(Sysno::NtDelayExecution, &[1, a.time(i64::MIN)]);
    assert_eq!(a.apcs.ntdll(&a.rt, a.page, delay), Ended::Raised);
    assert_eq!(a.contexts()[4..], [RAISE, FINALLY, 3]);
    nothing_left("delay");
    for n in [RAISE, 4] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.apcs.ntdll(&a.rt, a.page, RawCall::new(Sysno::NtTestAlert, &[])), Ended::Raised);
    assert_eq!(a.contexts()[7..], [RAISE, FINALLY, 4]);
    nothing_left("NtTestAlert");
    // A remaining APC that raises too: its own dispatch frame runs the rest.
    for n in [RAISE, RAISE, 5] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.apcs.ntdll(&a.rt, a.page, delay), Ended::Raised);
    assert_eq!(a.contexts()[10..], [RAISE, FINALLY, RAISE, FINALLY, 5]);
    nothing_left("raised twice");
    // Raised inside a nested alertable wait: it leaves the nested loop, whose
    // dispatch frame runs APC 6, then the routine that waited and the outer
    // dispatch frame, which finds nothing left.
    for n in [NEST, RAISE, 6] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.apcs.ntdll(&a.rt, a.page, RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), Ended::Raised);
    assert_eq!(a.contexts()[15..], [NEST, RAISE, FINALLY, 6]);
    nothing_left("nested");
}

/// Without an exception, delivery is unchanged (D251): a wait runs the APCs
/// queued when it ended and those they queue, and the gate call itself runs
/// none (the unwind delivery is ntdll's, in guest code).
#[test]
fn delivery_without_an_exception_is_unchanged() {
    let a = A::new("no-raise");
    for n in [1, REQUEUE, 2] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    let delay = RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)]);
    assert_eq!(a.gate(delay), GateResult::Return(NtStatus::USER_APC.to_raw()));
    assert!(a.contexts().is_empty(), "the runtime called none");
    assert_eq!(a.apcs.deliver(&a.rt, a.page), None);
    assert_eq!(a.contexts(), vec![1, REQUEUE, 2, REQUEUE + 1]);
    assert!(!a.contexts().contains(&FINALLY));
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), NtStatus::SUCCESS);
}

/// An APC that ends the process from inside ntdll's loop: the real
/// `NtTerminateProcess`, so the wait never returns and nothing else runs.
#[test]
fn exit_process_inside_an_apc_ends_the_wait() {
    let a = A::new("exit-real");
    for n in [EXIT, 1] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.call(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), GateResult::Exit(0x42));
    assert_eq!(a.contexts(), vec![EXIT]);
}

// ------------------------------------------------ NtTestAlert and NtAlertThread (D246)

impl A {
    fn test_alert(&self) -> NtStatus {
        self.status(RawCall::new(Sysno::NtTestAlert, &[]))
    }

    fn alert(&self, thread: u64) -> NtStatus {
        self.status(RawCall::new(Sysno::NtAlertThread, &[thread]))
    }
}

#[test]
fn nt_test_alert_reports_the_alert_or_runs_the_apcs() {
    let a = A::new("test-alert");
    // Neither: STATUS_SUCCESS.
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    // An alert: taken once.
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.test_alert(), NtStatus::ALERTED);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "consumed");
    // APCs: they run here, on this thread, oldest first, and the call
    // returns STATUS_SUCCESS, as on native Windows (D248).
    for n in [1, 2] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    assert_eq!(a.apcs.log.lock().unwrap().clone(), vec![(a.routine, [1, 2, 3]), (a.routine, [2, 3, 4])]);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "none left");
    // Both: the alert first, the APC stays queued for the next call.
    assert_eq!(a.queue(SELF, a.routine, 3), NtStatus::SUCCESS);
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.test_alert(), NtStatus::ALERTED);
    assert_eq!(a.contexts(), vec![1, 2], "not run by the call that reported the alert");
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    assert_eq!(a.contexts(), vec![1, 2, 3]);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    // Inside an APC, NtTestAlert runs the APCs queued after it (nested).
    a.apcs.log.lock().unwrap().clear();
    for n in [TEST, 4] {
        assert_eq!(a.queue(SELF, a.routine, n), NtStatus::SUCCESS);
    }
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    assert_eq!(a.contexts(), vec![TEST, 4]);
    assert_eq!(*a.apcs.nested.lock().unwrap(), vec![NtStatus::SUCCESS]);
    // An APC that ends the thread ends the call.
    assert_eq!(a.queue(SELF, a.routine, EXIT_THREAD), NtStatus::SUCCESS);
    assert_eq!(a.call(RawCall::new(Sysno::NtTestAlert, &[])), GateResult::ExitThread(0x43));
}

/// The `alert` family of `m9_apc` as the native Windows r2 run observed it
/// (`docs/m9-evidence/task07-r2-windows/m9_apc-stdout.txt`, D248):
/// `NtTestAlert` that ran a queued APC returns `STATUS_SUCCESS`, also right
/// after a call that consumed the alert, and runs each APC once.
#[test]
fn nt_test_alert_after_the_alert_runs_the_apc_and_returns_success() {
    let a = A::new("test-alert-native");
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "alert nothing pending");
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS, "alert self");
    assert_eq!(a.test_alert(), NtStatus::ALERTED, "alert test");
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "alert consumed");
    // alert apcs: one APC, no alert.
    assert_eq!(a.queue(SELF, a.routine, 9), NtStatus::SUCCESS);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "alert apcs");
    assert_eq!(a.apcs.log.lock().unwrap().clone(), vec![(a.routine, [9, 10, 11])]);
    // alert both: the alert is reported and consumed, the APC stays queued.
    assert_eq!(a.queue(SELF, a.routine, 10), NtStatus::SUCCESS);
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.test_alert(), NtStatus::ALERTED, "alert both");
    assert_eq!(a.contexts(), vec![9]);
    // alert then the apc: the APC runs, once, and the call returns 0.
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "alert then the apc");
    assert_eq!(a.contexts(), vec![9, 10]);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    assert_eq!(a.contexts(), vec![9, 10], "each APC runs once");
}

#[test]
fn an_alertable_wait_reports_the_alert_before_the_apcs() {
    let a = A::new("wait-alert");
    let e = a.event();
    // An alert alone ends an alertable wait or delay with STATUS_ALERTED;
    // a non-alertable one never sees it.
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 0, a.time(0)])), NtStatus::TIMEOUT);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0])), NtStatus::ALERTED);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, a.time(0)])), NtStatus::TIMEOUT);
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(i64::MIN)])), NtStatus::ALERTED);
    // With an APC queued too: STATUS_ALERTED first, then the APC at the next one.
    assert_eq!(a.queue(SELF, a.routine, 1), NtStatus::SUCCESS);
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0])), NtStatus::ALERTED);
    assert!(a.contexts().is_empty());
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0])), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![1]);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS);
    // A signaled object still wins over the alert, which waits (D243).
    let s = a.event();
    assert_eq!(a.status(RawCall::new(Sysno::NtSetEvent, &[s, 0])), NtStatus::SUCCESS);
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[s, 1, 0])), NtStatus(0));
    assert_eq!(a.test_alert(), NtStatus::ALERTED);
    // An alert and an APC with the object signalled: the APC ends the wait
    // before the object is tried (D247), then the alert is reported first
    // (D246); the object stays set and the APC runs at the next wait.
    assert_eq!(a.status(RawCall::new(Sysno::NtSetEvent, &[s, 0])), NtStatus::SUCCESS);
    assert_eq!(a.queue(SELF, a.routine, 2), NtStatus::SUCCESS);
    assert_eq!(a.alert(SELF), NtStatus::SUCCESS);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[s, 1, 0])), NtStatus::ALERTED);
    assert_eq!(a.contexts(), vec![1]);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[s, 1, 0])), NtStatus::USER_APC);
    assert_eq!(a.contexts(), vec![1, 2]);
    assert_eq!(a.status(RawCall::new(Sysno::NtWaitForSingleObject, &[s, 1, 0])), NtStatus(0), "then the object");
    // Bad handles, as the NT layer checks them.
    assert_eq!(a.alert(0x7770), NtStatus::INVALID_HANDLE);
    assert_eq!(a.alert(e), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(a.alert(Handle::CURRENT_PROCESS.0), NtStatus::OBJECT_TYPE_MISMATCH);
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "nothing alerted");
}

#[test]
fn nt_alert_thread_wakes_another_threads_alertable_wait() {
    let a = A::new("alert-other");
    let r = a.gw.with_nt_layer(|nt| nt.register_thread(0x1F_FFFF, 0, 0, 0)).unwrap();
    let other = CallCtx { pid: a.rt.ctx.pid, tid: r.tid };
    assert_eq!(a.gw.start_thread(other, 0x7000), Completion::Return(NtStatus::SUCCESS));
    let e = a.event();
    let theirs = Arc::new(Apcs { page: a.page + 0x4000, ..Apcs::default() });
    std::thread::scope(|s| {
        let (rt, theirs) = (&a.rt, theirs.clone());
        let waiter = s.spawn(move || {
            let info = ThreadInfo::new(other.tid, 0);
            rt.threads.add(info.clone());
            let _current =
                threads::enter(Current { gw: rt.main_gateway(), ctx: other, caller: Arc::new(Caller(theirs)), info });
            let at = rt.with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            });
            let at = at.unwrap();
            rt.mem.write(at, &RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0]).to_bytes()).unwrap();
            let first = rt.dispatch(at);
            rt.mem.write(at, &RawCall::new(Sysno::NtTestAlert, &[]).to_bytes()).unwrap();
            (first, rt.dispatch(at))
        });
        std::thread::sleep(std::time::Duration::from_millis(20));
        // Blocked or not yet waiting, the wait ends with STATUS_ALERTED.
        assert_eq!(a.alert(r.handle.0), NtStatus::SUCCESS);
        let (first, then) = waiter.join().unwrap();
        assert_eq!(first, GateResult::Return(NtStatus::ALERTED.to_raw()));
        assert_eq!(then, GateResult::Return(NtStatus::SUCCESS.to_raw()), "consumed by the wait");
    });
    assert_eq!(a.test_alert(), NtStatus::SUCCESS, "never the alerting thread's");
    assert!(theirs.log.lock().unwrap().is_empty());
}

#[test]
fn a_thread_without_an_nt_thread_object_has_no_alert() {
    let a = A::new("stranger");
    let e = a.event();
    std::thread::scope(|s| {
        let rt = &a.rt;
        s.spawn(move || {
            let stranger = CallCtx { pid: rt.ctx.pid, tid: 9999 };
            let info = ThreadInfo::new(stranger.tid, 0);
            let _current = threads::enter(Current {
                gw: rt.main_gateway(),
                ctx: stranger,
                caller: Arc::new(Caller(Arc::default())),
                info,
            });
            let at = rt.with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            });
            let at = at.unwrap();
            let run = |c: RawCall| {
                rt.mem.write(at, &c.to_bytes()).unwrap();
                rt.dispatch(at)
            };
            assert_eq!(run(RawCall::new(Sysno::NtTestAlert, &[])), GateResult::Return(NtStatus::SUCCESS.to_raw()));
            // No queue to take from (D249).
            let next = RawCall::new(Sysno::MinwineNextUserApc, &[at + 0x100]);
            assert_eq!(run(next), GateResult::Return(NtStatus::NO_MORE_ENTRIES.to_raw()));
            assert_eq!(
                run(RawCall::new(Sysno::NtAlertThread, &[SELF])),
                GateResult::Return(NtStatus::THREAD_IS_TERMINATING.to_raw())
            );
            // Its handles are checked as anyone's.
            assert_eq!(
                run(RawCall::new(Sysno::NtAlertThread, &[e])),
                GateResult::Return(NtStatus::OBJECT_TYPE_MISMATCH.to_raw())
            );
        });
    });
}

/// `MinwineUserApcFrame` (D252): ntdll enters a frame per delivery loop and
/// leaves it when the loop ends (or in the unwind handler). A frame still on
/// the stack after an unhandled exception is what the thread-start handler
/// looks for, so the count must follow the enters and leaves exactly.
#[test]
fn user_apc_frames_count_the_dispatch_frames_on_the_stack() {
    let a = A::new("apc-frames");
    let frame = |action: u64| a.status(RawCall::new(Sysno::MinwineUserApcFrame, &[action]));
    // 0 leaves, 1 enters, 2 asks; any other action is refused.
    assert_eq!(frame(2), NtStatus::NO_MORE_ENTRIES, "no frame yet");
    assert_eq!(frame(1), NtStatus::SUCCESS);
    assert_eq!(frame(1), NtStatus::SUCCESS, "a loop inside a loop");
    assert_eq!(frame(2), NtStatus::SUCCESS);
    assert_eq!(frame(0), NtStatus::SUCCESS, "the inner loop ends");
    assert_eq!(frame(2), NtStatus::SUCCESS, "the outer one is still on the stack");
    assert_eq!(frame(0), NtStatus::SUCCESS);
    assert_eq!(frame(2), NtStatus::NO_MORE_ENTRIES);
    // A leave with no frame entered does not go below zero.
    assert_eq!(frame(0), NtStatus::SUCCESS);
    assert_eq!(frame(2), NtStatus::NO_MORE_ENTRIES);
    assert_eq!(frame(3), NtStatus::INVALID_PARAMETER);
}

mod timers;

#[test]
fn a_write_apc_routine_is_checked_pinned_and_run_by_its_thread() {
    // D255: NtWriteFile's ApcRoutine follows NtQueueApcThread's rule (D250);
    // the APC is ApcRoutine(ApcContext, IoStatusBlock, 0) on the caller.
    let a = A::new("io-apc");
    let (buf, iosb) = (a.page + 0x700, a.page + 0x800);
    a.rt.mem.write(buf, b"x").unwrap();
    let write = |routine: u64, context: u64| {
        RawCall::new(Sysno::NtWriteFile, &[Handle::STD_OUTPUT.0, 0, routine, context, iosb, buf, 1, 0, 0])
    };
    assert_eq!(a.status(write(0xdead_0000, 7)), NtStatus::NOT_SUPPORTED, "outside every image");
    assert!(!lock(&a.rt.modules).get("fixdll.dll").unwrap().pinned);
    assert_eq!(a.status(write(a.routine, 7)), NtStatus::SUCCESS);
    assert!(lock(&a.rt.modules).get("fixdll.dll").unwrap().pinned, "pinned for the queued routine");
    let information = field!(GuestPtr::<IoStatusBlock>::new(iosb), IoStatusBlock.information);
    assert_eq!(a.rt.mem.read_pod(information).unwrap(), 1, "the IOSB before the APC can run");
    assert!(a.contexts().is_empty(), "the synchronous call does not run it");
    assert_eq!(a.status(RawCall::new(Sysno::NtDelayExecution, &[1, a.time(0)])), NtStatus::USER_APC);
    let log = a.apcs.log.lock().unwrap().clone();
    assert_eq!(log.iter().map(|(_, args)| (args[0], args[1], args[2])).collect::<Vec<_>>(), vec![(7, iosb, 0)]);
}
