//! User APCs end to end through the dispatcher (M9 Task 07, D245): queued
//! by `NtQueueApcThread`, run through the callback bridge on their own
//! thread at alertable waits only, oldest first, nested and reentrant; and
//! the thread alert of `NtAlertThread` and `NtTestAlert` (D246).
use super::*;
use std::sync::Weak;

const EVENT_ALL: u64 = 0x1F_0003;

/// The guest double: records each APC's arguments and acts on its context.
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

struct Caller(Arc<Apcs>);

impl Caller {
    fn raw(&self, rt: &Runtime<MockHost>, at: u64, call: RawCall) -> NtStatus {
        rt.mem.write(at, &call.to_bytes()).unwrap();
        match rt.dispatch(at) {
            GateResult::Return(s) => NtStatus(s),
            other => panic!("{other:?}"),
        }
    }
}

impl GuestCaller for Caller {
    fn call(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let a: [u64; 3] = frame.arguments().try_into().unwrap();
        self.0.log.lock().unwrap().push((entry, a));
        let Some(rt) = self.0.rt.get().and_then(Weak::upgrade) else { return Ok(GuestReturn::Returned(1)) };
        // Nested calls use their own scratch, below the outer RawCall.
        let at = self.0.page + 0x800 + 0x100 * self.0.nested.lock().unwrap().len() as u64;
        match a[0] {
            NEST => {
                rt.mem.write_u64(at + 0x80, 0).unwrap();
                let s = self.raw(&rt, at, RawCall::new(Sysno::NtDelayExecution, &[1, at + 0x80]));
                self.0.nested.lock().unwrap().push(s);
            }
            REQUEUE => {
                let q = RawCall::new(Sysno::NtQueueApcThread, &[u64::MAX - 1, entry, REQUEUE + 1, 0, 0]);
                let s = self.raw(&rt, at, q);
                self.0.nested.lock().unwrap().push(s);
            }
            TEST => {
                let s = self.raw(&rt, at, RawCall::new(Sysno::NtTestAlert, &[]));
                self.0.nested.lock().unwrap().push(s);
            }
            EXIT => return Ok(GuestReturn::Exited(0x42)),
            EXIT_THREAD => return Ok(GuestReturn::ThreadExited(0x43)),
            _ => {}
        }
        Ok(GuestReturn::Returned(0xDEAD_BEEF_0000_0001))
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
        assert_eq!(a.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, name, page + 0x400])), NtStatus::SUCCESS);
        a.base = a.rt.mem.read_u64(page + 0x400).unwrap();
        a.routine = lock(&a.rt.modules).get("fixdll.dll").unwrap().entry.unwrap();
        a.apcs.log.lock().unwrap().clear();
        let _ = a.apcs.rt.set(Arc::downgrade(&a.rt));
        a
    }

    fn call(&self, call: RawCall) -> GateResult {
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
        self.rt.mem.write(at, &(units.len() as u16).to_le_bytes()).unwrap();
        self.rt.mem.write(at + 2, &(units.len() as u16).to_le_bytes()).unwrap();
        self.rt.mem.write_u64(at + 8, at + 16).unwrap();
        self.rt.mem.write(at + 16, &units).unwrap();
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
            let _current =
                threads::enter(Current { gw: rt.main_gateway(), ctx: other, caller: Arc::new(Caller(theirs)), info });
            let at = rt.with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            });
            let at = at.unwrap();
            rt.mem.write(at, &RawCall::new(Sysno::NtWaitForSingleObject, &[e, 1, 0]).to_bytes()).unwrap();
            assert_eq!(rt.dispatch(at), GateResult::Return(NtStatus::USER_APC.to_raw()));
        });
    });
    assert_eq!(theirs.log.lock().unwrap().clone(), vec![(a.routine, [7, 8, 9])]);
    assert!(a.contexts().is_empty(), "never on the queueing thread");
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
