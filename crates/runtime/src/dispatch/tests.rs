//! The dispatcher end to end, without native code: `RawCall`s placed in
//! guest memory over the mock host, routed to the VA manager, the module
//! loader or the broker.

use std::io::Write;
use std::path::PathBuf;

use gateway::InProcessGateway;
use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_abi::Limits;
use nt_layer::{NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::abi::{AnsiString, BuffPtr, ObjectAttributes, Plain, PsAttribute, PsAttributeList, UnicodeString};
use nt_types::layout::{GUEST_END, GUEST_START};

use super::*;
use crate::testing::{MockHost, VmMemory};
use crate::threads::{Current, ThreadInfo};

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

struct T {
    rt: Runtime<MockHost>,
    mem: Arc<VmMemory>,
    out: Capture,
    /// A committed read-write page for RawCalls and arguments.
    page: u64,
    dir: PathBuf,
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

impl T {
    fn new(name: &str) -> T {
        let dir = std::env::temp_dir().join(format!("minwine-dispatch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["system32", "app", "work", "Windows"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("system32/fixdll.dll"), fixture("fixdll.dll")).unwrap();
        std::fs::write(dir.join("app/appdll.dll"), fixture("fixdll.dll")).unwrap();

        let vm = Arc::new(Mutex::new(Vm::new(MockHost::default(), GUEST_START, GUEST_END)));
        let mem = Arc::new(VmMemory(vm.clone()));
        let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir.join("system32")), work: None }).unwrap();
        let out = Capture::default();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(out.clone()), Box::new(std::io::sink()));
        let b = NtLayer::new(streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let gw = Arc::new(InProcessGateway::new(b, mem.clone(), Limits::default()));
        let rt = Runtime::new(vm, gw, mem.clone(), CallCtx { pid: 1, tid: 1 });
        rt.with_modules(|m, _| m.set_application_path(r"C:\app\main.exe")).unwrap();
        let page = rt
            .with_vm(|vm| {
                let p = vm.reserve(None, 0x1_0000, MemType::Private, Protect::ReadWrite)?;
                vm.commit(p, 0x1_0000, Protect::ReadWrite).map(|()| p)
            })
            .unwrap();
        T { rt, mem, out, page, dir }
    }

    /// Place `call` in guest memory and dispatch it.
    fn call(&self, call: RawCall) -> GateResult {
        self.mem.write(self.page, &call.to_bytes()).unwrap();
        self.rt.dispatch(self.page)
    }

    fn status(&self, call: RawCall) -> NtStatus {
        match self.call(call) {
            GateResult::Return(s) => NtStatus(s),
            other => panic!("{other:?}"),
        }
    }

    /// A UNICODE_STRING (at +0x200) / ANSI_STRING (at +0x300) for `s`.
    fn unicode(&self, s: &str) -> u64 {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let at = self.page + 0x200;
        let (n, text) = (units.len() as u16, at + 16);
        let us = UnicodeString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.mem.write_pod(GuestPtr::new(at), &us).unwrap();
        self.mem.write(text, &units).unwrap();
        at
    }

    fn ansi(&self, s: &str) -> u64 {
        let at = self.page + 0x300;
        let (n, text) = (s.len() as u16, at + 16);
        let ansi = AnsiString { length: n, maximum_length: n, buffer: BuffPtr::new(text) };
        self.mem.write_pod(GuestPtr::new(at), &ansi).unwrap();
        self.mem.write(text, s.as_bytes()).unwrap();
        at
    }
}

#[test]
fn routes_broker_calls_and_process_exit() {
    let t = T::new("broker");
    let buf = t.page + 0x400;
    t.mem.write(buf, b"hi\n").unwrap();
    let w = RawCall::new(Sysno::NtWriteFile, &[Handle::STD_OUTPUT.0, 0, 0, 0, t.page + 0x500, buf, 3, 0, 0]);
    assert_eq!(t.status(w), NtStatus::SUCCESS);
    assert_eq!(&*t.out.0.lock().unwrap(), b"hi\n");
    let exit = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 7]);
    assert_eq!(t.call(exit), GateResult::Exit(7));
}

/// D687: `DLL_THREAD_ATTACH` goes through ntdll's init routine, the entry
/// first, when ntdll exports it; otherwise straight to the entry.
#[test]
fn thread_attach_calls_through_the_init_routine_when_known() {
    let (at, frame) = init_call(0, 0x1000, [0x2000, 2, 0]);
    assert_eq!((at, frame.arguments()), (0x1000, &[0x2000, 2, 0][..]));
    let (at, frame) = init_call(0x3000, 0x1000, [0x2000, 2, 0]);
    assert_eq!((at, frame.arguments()), (0x3000, &[0x1000, 0x2000, 2, 0][..]));
}

#[test]
fn routes_local_calls_to_the_va_manager() {
    let t = T::new("local");
    let (b, s) = (t.page + 0x400, t.page + 0x408);
    t.mem.write_u64(b, 0).unwrap();
    t.mem.write_u64(s, 0x3000).unwrap();
    let a = RawCall::new(Sysno::NtAllocateVirtualMemory, &[u64::MAX, b, 0, s, 0x3000, 4]);
    assert_eq!(t.status(a), NtStatus::SUCCESS);
    let base = t.mem.read_u64(b).unwrap();
    assert_eq!(t.rt.with_vm(|vm| vm.query(base).unwrap().region_size), 0x3000);
    // The new memory is guest memory at once.
    t.mem.write(base, b"x").unwrap();
}

#[test]
fn bad_records_fail_closed() {
    let t = T::new("bad");
    assert_eq!(t.rt.dispatch(0), GateResult::Return(NtStatus::ACCESS_VIOLATION.to_raw()));
    assert_eq!(t.rt.dispatch(t.page + 0x1_0000 - 8), GateResult::Return(NtStatus::ACCESS_VIOLATION.to_raw()));
    assert_eq!(t.rt.dispatch(u64::MAX - 4), GateResult::Return(NtStatus::ACCESS_VIOLATION.to_raw()));
    assert_eq!(t.status(RawCall { nr: 0, argc: 0, args: [0; 16] }), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.status(RawCall { nr: 0x8000_0000, argc: 3, args: [1; 16] }), NtStatus::NOT_IMPLEMENTED);
    let mut c = RawCall::new(Sysno::NtFreeVirtualMemory, &[u64::MAX, 0, 0, 0x8000]);
    c.argc = 16;
    assert_eq!(t.status(c), NtStatus::INVALID_PARAMETER);
}

#[test]
fn loader_calls() {
    let t = T::new("ldr");
    t.mock();
    let out = t.page + 0x400;
    let load = |name: &str| RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode(name), out]);
    assert_eq!(t.status(load("fixdll.dll")), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    assert_eq!(t.rt.with_vm(|vm| vm.query(base).unwrap().kind), Some(MemType::Image));
    assert_eq!(t.status(load(r"C:\Windows\System32\FIXDLL.DLL")), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u64(out).unwrap(), base, "loaded once");
    assert_eq!(t.status(load("missing.dll")), NtStatus::DLL_NOT_FOUND);
    assert_eq!(t.status(load(r"C:\app\fixdll.dll")), NtStatus::SUCCESS, "loaded already, by file name");
    assert_eq!(t.mem.read_u64(out).unwrap(), base);
    assert_eq!(t.status(load("appdll.dll")), NtStatus::SUCCESS, "from C:\\app (M4)");
    assert_eq!(t.status(load(r"..\appdll.dll")), NtStatus::DLL_NOT_FOUND, "relative paths are kernelbase's");

    let handle = |name: &str| RawCall::new(Sysno::LdrGetDllHandle, &[0, 0, t.unicode(name), out]);
    t.mem.write_u64(out, 0).unwrap();
    assert_eq!(t.status(handle("FixDll")), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u64(out).unwrap(), base);
    assert_eq!(t.status(handle("ntdll.dll")), NtStatus::DLL_NOT_FOUND, "not loaded in this test");

    let proc_by_name = |name: &str| RawCall::new(Sysno::LdrGetProcedureAddress, &[base, t.ansi(name), 0, out]);
    assert_eq!(t.status(proc_by_name("fix_add")), NtStatus::SUCCESS);
    let add = t.mem.read_u64(out).unwrap();
    assert!(add > base);
    assert_eq!(t.status(proc_by_name("nope")), NtStatus::ENTRYPOINT_NOT_FOUND);
    let by_ordinal = |o: u64| RawCall::new(Sysno::LdrGetProcedureAddress, &[base, 0, o, out]);
    assert_eq!(t.status(by_ordinal(1)), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u64(out).unwrap(), add);
    assert_eq!(t.status(by_ordinal(0x1_0001)), NtStatus::ORDINAL_NOT_FOUND);
    assert_eq!(t.status(RawCall::new(Sysno::LdrGetProcedureAddress, &[0x1234, 0, 1, out])), NtStatus::DLL_NOT_FOUND);
    // Outputs the guest cannot write.
    let c = RawCall::new(Sysno::LdrGetProcedureAddress, &[base, 0, 1, 0x7000_0000]);
    assert_eq!(t.status(c), NtStatus::ACCESS_VIOLATION);
}

/// Records guest calls and answers DllMain with `answer`.
#[derive(Default)]
struct Calls {
    log: Mutex<Vec<(u64, [u64; 3])>>,
    answer: Mutex<u32>,
    exit_on: Mutex<Option<u64>>,
}

struct Mock(Arc<Calls>);

impl GuestCaller for Mock {
    fn call(&self, entry: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let args: [u64; 3] = frame.arguments().try_into().unwrap();
        self.0.log.lock().unwrap().push((entry, args));
        if *self.0.exit_on.lock().unwrap() == Some(args[1]) {
            return Ok(GuestReturn::Exited(0x42));
        }
        Ok(GuestReturn::Returned(*self.0.answer.lock().unwrap() as u64))
    }
}

impl T {
    fn mock(&self) -> Arc<Calls> {
        let c = Arc::new(Calls { answer: Mutex::new(1), ..Calls::default() });
        self.rt.set_caller(Arc::new(Mock(c.clone())));
        lock(&self.rt.modules).end_process_start();
        c
    }
}

#[test]
fn load_dll_runs_tls_callbacks_then_dllmain() {
    let t = T::new("dllmain");
    let calls = t.mock();
    let out = t.page + 0x400;
    let load = RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out]);
    assert_eq!(t.status(load), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    let m = lock(&t.rt.modules).get("fixdll.dll").unwrap().clone();
    let log = calls.log.lock().unwrap().clone();
    let array = guest_mem::GuestPtr::<u64>::new(m.tls_callbacks.unwrap());
    let entry = |i: usize| t.mem.read_u64(array.add(i).addr()).unwrap();
    let callbacks = [entry(0), entry(1)];
    assert_eq!(entry(2), 0, "two callbacks");
    let expected: Vec<(u64, [u64; 3])> =
        callbacks.iter().map(|&cb| (cb, [base, 1, 0])).chain([(m.entry.unwrap(), [base, 1, 0])]).collect();
    assert_eq!(log, expected, "two TLS callbacks, then DllMain, all with lpReserved NULL");
    assert!(m.attached);
    // A second load calls nothing; two unloads detach once, in the same
    // order.
    assert_eq!(t.status(load), NtStatus::SUCCESS);
    assert_eq!(calls.log.lock().unwrap().len(), 3);
    let unload = RawCall::new(Sysno::LdrUnloadDll, &[base]);
    assert_eq!(t.status(unload), NtStatus::SUCCESS);
    assert_eq!(calls.log.lock().unwrap().len(), 3, "still referenced");
    assert_eq!(t.status(unload), NtStatus::SUCCESS);
    let log = calls.log.lock().unwrap()[3..].to_vec();
    assert_eq!(log.iter().map(|c| c.1[1]).collect::<Vec<_>>(), [0, 0, 0], "DLL_PROCESS_DETACH");
    assert_eq!(log.last().unwrap().0, m.entry.unwrap());
    assert_eq!(t.status(unload), NtStatus::DLL_NOT_FOUND, "gone");
    assert_eq!(t.rt.with_vm(|vm| vm.query(base).unwrap().state), crate::vm::State::Free);
}

/// D968: the TLS callback array is read entry by entry as the callbacks are
/// called, as Windows' loader does, not taken from the file at map time: an
/// entry that changed since (an IAT slot bound to an import) and an entry
/// added after the last one (by an earlier callback) are both called.
#[test]
fn tls_callbacks_are_read_from_memory_as_they_are_called() {
    let t = T::new("tlsread");
    let calls = t.mock();
    let out = t.page + 0x400;
    let load = RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out]);
    assert_eq!(t.status(load), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    let m = lock(&t.rt.modules).get("fixdll.dll").unwrap().clone();
    let array = m.tls_callbacks.unwrap();
    let second = t.mem.read_u64(guest_mem::GuestPtr::<u64>::new(array).add(1).addr()).unwrap();
    // Outside the image, as an import bound into the IAT would be.
    let (bound, added) = (0x7FF0_1234_5000u64, 0x7FF0_1234_6000u64);
    let page = array & !0xFFF;
    t.rt.with_vm(|vm| vm.protect(page, array + 32 - page, crate::vm::Protect::ReadWrite)).unwrap();
    let put = |at: u64, v: u64| t.rt.with_vm(|vm| vm.write(at, &v.to_le_bytes())).unwrap();
    put(array, bound);
    put(array + 16, added);
    put(array + 24, 0);
    calls.log.lock().unwrap().clear();
    assert_eq!(t.status(RawCall::new(Sysno::LdrUnloadDll, &[base])), NtStatus::SUCCESS);
    let log = calls.log.lock().unwrap().clone();
    let expected =
        vec![(bound, [base, 0, 0]), (second, [base, 0, 0]), (added, [base, 0, 0]), (m.entry.unwrap(), [base, 0, 0])];
    assert_eq!(log, expected, "the array as memory holds it now, then DllMain");
}

#[test]
fn a_failing_dllmain_unloads_and_an_exit_propagates() {
    let t = T::new("dllfail");
    let calls = t.mock();
    let out = t.page + 0x400;
    *calls.answer.lock().unwrap() = 0;
    let load = RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out]);
    assert_eq!(t.status(load), NtStatus::DLL_INIT_FAILED);
    let reasons: Vec<u64> = calls.log.lock().unwrap().iter().map(|c| c.1[1]).collect();
    assert_eq!(reasons, [1, 1, 1, 0], "the failed DllMain gets DLL_PROCESS_DETACH at once");
    assert!(lock(&t.rt.modules).get("fixdll.dll").is_none(), "unloaded again");
    // A DllMain that exits the process exits it.
    *calls.answer.lock().unwrap() = 1;
    *calls.exit_on.lock().unwrap() = Some(1);
    assert_eq!(t.call(load), GateResult::Exit(0x42));
}

#[test]
fn shutdown_detaches_once() {
    let t = T::new("shutdown");
    let calls = t.mock();
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out])), NtStatus::SUCCESS);
    calls.log.lock().unwrap().clear();
    assert_eq!(t.status(RawCall::new(Sysno::LdrShutdownProcess, &[])), NtStatus::SUCCESS);
    let reasons: Vec<u64> = calls.log.lock().unwrap().iter().map(|c| c.1[1]).collect();
    assert_eq!(reasons, [0, 0, 0]);
    assert_eq!(t.status(RawCall::new(Sysno::LdrShutdownProcess, &[])), NtStatus::SUCCESS);
    assert_eq!(calls.log.lock().unwrap().len(), 3, "only once");
    assert_eq!(
        t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("appdll.dll"), out])),
        NtStatus::DLL_INIT_FAILED,
        "no loads during shutdown"
    );
}

/// Frees `free` with `LdrUnloadDll` from every detach callback, as a DLL
/// whose TLS callback or `DllMain` calls `FreeLibrary` at exit.
struct Freeing {
    rt: std::sync::Weak<T>,
    free: Vec<u64>,
    log: Mutex<Vec<(u64, u64)>>,
}

impl GuestCaller for Freeing {
    fn call(&self, _: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let (base, reason) = (frame.arguments()[0], frame.arguments()[1]);
        let calls = {
            let mut log = self.log.lock().unwrap();
            log.push((base, reason));
            log.len()
        };
        // Past the six calls expected, an unload has detached again: stop.
        if calls > 6 {
            return Ok(GuestReturn::Returned(1));
        }
        let t = self.rt.upgrade().unwrap();
        for &b in &self.free {
            assert_eq!(t.status(RawCall::new(Sysno::LdrUnloadDll, &[b])), NtStatus::SUCCESS);
            assert_ne!(t.rt.with_vm(|vm| vm.query(b).unwrap().state), crate::vm::State::Free, "still mapped");
        }
        Ok(GuestReturn::Returned(1))
    }
}

/// D1077: `LdrUnloadDll` from a detach callback of process exit, of the
/// calling DLL and of another, unmaps nothing and detaches nothing twice.
#[test]
fn an_unload_during_shutdown_changes_nothing() {
    let t = Arc::new(T::new("exitfree"));
    t.mock();
    let out = t.page + 0x400;
    let bases = ["fixdll.dll", "appdll.dll"].map(|n| {
        assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode(n), out])), NtStatus::SUCCESS);
        t.mem.read_u64(out).unwrap()
    });
    let caller = Arc::new(Freeing { rt: Arc::downgrade(&t), free: bases.to_vec(), log: Mutex::default() });
    t.rt.set_caller(caller.clone());
    assert_eq!(t.status(RawCall::new(Sysno::LdrShutdownProcess, &[])), NtStatus::SUCCESS);
    // Two TLS callbacks and DllMain each, the last loaded first.
    let expected: Vec<(u64, u64)> = [[(bases[1], 0); 3], [(bases[0], 0); 3]].concat();
    assert_eq!(*caller.log.lock().unwrap(), expected);
}

/// A DLL whose detach takes a reference to itself and drops it, then ends
/// the process, as `ExitProcess` from its `DllMain` does.
struct Exiting {
    rt: std::sync::Weak<T>,
    log: Mutex<Vec<(u64, u64)>>,
}

impl GuestCaller for Exiting {
    fn call(&self, _: u64, frame: &Win64CallFrame) -> Result<GuestReturn, RunError> {
        let (base, reserved) = (frame.arguments()[0], frame.arguments()[2]);
        let calls = {
            let mut log = self.log.lock().unwrap();
            log.push((base, reserved));
            log.len()
        };
        // The first call is the unload's; the rest are the shutdown's.
        if calls > 1 {
            return Ok(GuestReturn::Returned(1));
        }
        let t = self.rt.upgrade().unwrap();
        for nr in [RawCall::new(Sysno::LdrAddRefDll, &[0, base]), RawCall::new(Sysno::LdrUnloadDll, &[base])] {
            assert_eq!(t.status(nr), NtStatus::SUCCESS);
        }
        assert_eq!(self.log.lock().unwrap().len(), 1, "its own free detaches nothing");
        assert_ne!(t.rt.with_vm(|vm| vm.query(base).unwrap().state), crate::vm::State::Free, "still mapped");
        assert_eq!(t.status(RawCall::new(Sysno::LdrShutdownProcess, &[])), NtStatus::SUCCESS);
        Ok(GuestReturn::Exited(9))
    }
}

/// D1078: a DLL whose detach has begun is not detached again, by a free of
/// itself or by the process exit it starts; the other DLLs are.
#[test]
fn an_exit_during_an_unload_detaches_once() {
    let t = Arc::new(T::new("unloadexit"));
    t.mock();
    let out = t.page + 0x400;
    let [other, dll] = ["appdll.dll", "fixdll.dll"].map(|n| {
        assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode(n), out])), NtStatus::SUCCESS);
        t.mem.read_u64(out).unwrap()
    });
    let caller = Arc::new(Exiting { rt: Arc::downgrade(&t), log: Mutex::default() });
    t.rt.set_caller(caller.clone());
    assert_eq!(t.call(RawCall::new(Sysno::LdrUnloadDll, &[dll])), GateResult::Exit(9));
    let bases: Vec<u64> = caller.log.lock().unwrap().iter().map(|c| c.0).collect();
    assert_eq!(bases, [dll, other, other, other], "the DLL once, then the other's callbacks and DllMain");
}

#[test]
fn loader_bookkeeping_calls() {
    let t = T::new("addref");
    t.mock();
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out])), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::LdrAddRefDll, &[0, base])), NtStatus::SUCCESS);
    assert_eq!(lock(&t.rt.modules).get("fixdll.dll").unwrap().refs, 2);
    assert_eq!(t.status(RawCall::new(Sysno::LdrAddRefDll, &[0, 0x1234])), NtStatus::DLL_NOT_FOUND);
    assert_eq!(t.status(RawCall::new(Sysno::LdrDisableThreadCalloutsForDll, &[base])), NtStatus::SUCCESS);
    assert_eq!(t.status(RawCall::new(Sysno::LdrDisableThreadCalloutsForDll, &[0])), NtStatus::DLL_NOT_FOUND);
    // DONT_RESOLVE_DLL_REFERENCES is refused.
    let characteristics = GuestPtr::<u32>::new(t.page + 0x480);
    t.mem.write_pod(characteristics, &2).unwrap();
    let c = RawCall::new(Sysno::LdrLoadDll, &[0, characteristics.addr(), t.unicode("appdll.dll"), out]);
    assert_eq!(t.status(c), NtStatus::NOT_SUPPORTED);
    // System32-only search does not see C:\app.
    let c = RawCall::new(Sysno::LdrLoadDll, &[0x801, 0, t.unicode("appdll.dll"), out]);
    assert_eq!(t.status(c), NtStatus::DLL_NOT_FOUND);
}

#[test]
fn thunks_terminate_and_time_calls_answer() {
    let t = T::new("thunk");
    assert_eq!(t.call(RawCall::new(Sysno::MinwineFailClosedThunk, &[99])), GateResult::Exit(0xC000_0002));
    nt_types::abi_struct! {
        #[layout(size = 16, no_padding)]
        /// `NtQueryPerformanceCounter`'s two outputs, side by side at
        /// `page + 0x400` (the test's own layout).
        #[repr(C)]
        struct Counter {
            counter: i64 = 0,
            frequency: i64 = 8,
        }
    }
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::NtQuerySystemTime, &[out])), NtStatus::SUCCESS);
    assert!(t.mem.read_u64(out).unwrap() > crate::clock::UNIX_EPOCH_AS_FILETIME);
    let frequency = field!(GuestPtr::<Counter>::new(out), Counter.frequency);
    assert_eq!(t.status(RawCall::new(Sysno::NtQueryPerformanceCounter, &[out, frequency.addr()])), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_pod(frequency).unwrap(), 10_000_000);
    let first = t.mem.read_u64(out).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1));
    assert_eq!(t.status(RawCall::new(Sysno::NtQueryPerformanceCounter, &[out, 0])), NtStatus::SUCCESS);
    assert!(t.mem.read_u64(out).unwrap() >= first + 10_000, "monotonic, 100 ns units");
    // Outputs the guest cannot write.
    assert_eq!(t.status(RawCall::new(Sysno::NtQuerySystemTime, &[0x7000_0000])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.status(RawCall::new(Sysno::NtFlushInstructionCache, &[u64::MAX, 0, 0])), NtStatus::SUCCESS);
    assert_eq!(t.status(RawCall::new(Sysno::NtFlushInstructionCache, &[8, 0, 0])), NtStatus::INVALID_HANDLE);
}

// ------------------------------------------------------------ threads (M6)

#[test]
fn the_loader_lock_calls_hand_out_cookies() {
    let t = T::new("loaderlock");
    let (disp, cookie) = (t.page + 0x400, t.page + 0x408);
    let lock = |flags: u64, d: u64, c: u64| RawCall::new(Sysno::LdrLockLoaderLock, &[flags, d, c]);
    let unlock = |c: u64| RawCall::new(Sysno::LdrUnlockLoaderLock, &[0, c]);
    assert_eq!(t.status(lock(0, disp, cookie)), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u32(disp).unwrap(), threads::LOCK_ACQUIRED);
    let c1 = t.mem.read_u64(cookie).unwrap();
    assert_eq!(c1, 1 << 16 | 1, "the owner and the level");
    assert_eq!(t.status(lock(LOCK_TRY_ONLY as u64, disp, cookie)), NtStatus::SUCCESS);
    let c2 = t.mem.read_u64(cookie).unwrap();
    assert_eq!((t.mem.read_u32(disp).unwrap(), c2), (threads::LOCK_ACQUIRED, 1 << 16 | 2), "re-entrant");
    assert_eq!(t.status(unlock(2 << 16 | 2)), NtStatus::INVALID_PARAMETER_2, "another thread's cookie");
    assert_eq!(t.status(unlock(1 << 16 | 3)), NtStatus::INVALID_PARAMETER_2, "a level not held");
    assert_eq!(t.status(unlock(c2)), NtStatus::SUCCESS);
    assert_eq!(t.status(unlock(c1)), NtStatus::SUCCESS);
    assert_eq!(t.status(unlock(c1)), NtStatus::INVALID_PARAMETER_2, "already released");
    assert_eq!(t.status(unlock(0)), NtStatus::SUCCESS, "a NULL cookie does nothing");
    // Held by another thread: a try fails without waiting.
    t.rt.loader.acquire(99);
    assert_eq!(t.status(lock(LOCK_TRY_ONLY as u64, disp, cookie)), NtStatus::SUCCESS);
    assert_eq!((t.mem.read_u32(disp).unwrap(), t.mem.read_u64(cookie).unwrap()), (threads::LOCK_NOT_ACQUIRED, 0));
    t.rt.loader.release(99);
    // Malicious arguments.
    assert_eq!(t.status(lock(4, disp, cookie)), NtStatus::INVALID_PARAMETER_1);
    assert_eq!(t.status(lock(LOCK_TRY_ONLY as u64, 0, cookie)), NtStatus::INVALID_PARAMETER_2);
    assert_eq!(t.status(lock(0, disp, 0)), NtStatus::INVALID_PARAMETER_3);
    assert_eq!(t.status(lock(0, disp + 1, cookie)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.status(lock(0, disp, 0x7000_0000)), NtStatus::ACCESS_VIOLATION, "an unmapped cookie");
    assert_eq!(t.status(unlock(1 << 16 | 1)), NtStatus::INVALID_PARAMETER_2, "and the lock is not held");
    assert_eq!(t.status(RawCall::new(Sysno::LdrUnlockLoaderLock, &[2, 0])), NtStatus::INVALID_PARAMETER_1);
}

/// Native run A36: a thread that asks for a reference to a DLL that another one is unloading waits
/// until that is over, and there is no such DLL then.
#[test]
fn a_module_that_another_thread_unloads_gets_no_reference() {
    let t = T::new("addref-leaving");
    t.mock();
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out])), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    let ask = RawCall::new(Sysno::LdrAddRefDll, &[0, base]);
    // An unload between its plan and its end, on thread 1.
    let loader = t.rt.loader.guard(1);
    let (_, names) = lock(&t.rt.modules).release(base).unwrap();
    assert_eq!(names, ["fixdll.dll"]);
    assert_eq!(t.status(ask), NtStatus::SUCCESS, "the detach itself may take one (D1078)");
    std::thread::scope(|scope| {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let (rt, at) = (&t.rt, t.page + 0x800);
        t.mem.write(at, &ask.to_bytes()).unwrap();
        scope.spawn(move || {
            let _attached = threads::enter(Current {
                gw: rt.main_gateway(),
                ctx: CallCtx { pid: 1, tid: 2 },
                caller: Arc::new(NoGuest),
                info: ThreadInfo::new(2, 0),
            });
            done_tx.send(rt.dispatch(at)).unwrap();
        });
        let early = done_rx.recv_timeout(Duration::from_millis(200));
        t.rt.with_modules(|m, env| m.finish_unload(env, &names));
        drop(loader);
        assert!(early.is_err(), "it answered {early:?} during the unload");
        let answer = done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(answer, GateResult::Return(s) if NtStatus(s) == NtStatus::DLL_NOT_FOUND), "{answer:?}");
    });
}

#[test]
fn alerts_wake_the_thread_they_name() {
    let t = T::new("alerts");
    let info = ThreadInfo::new(1, 0);
    t.rt.threads.add(info.clone());
    let _cur =
        threads::enter(Current { gw: t.rt.main_gateway(), ctx: t.rt.main_ctx(), caller: Arc::new(NoGuest), info });
    let time = t.page + 0x400;
    let wait = |timeout: u64| RawCall::new(Sysno::NtWaitForAlertByThreadId, &[0, timeout]);
    t.mem.write_u64(time, (-100_000i64) as u64).unwrap();
    let start = Instant::now();
    assert_eq!(t.status(wait(time)), NtStatus::TIMEOUT);
    assert!(start.elapsed() >= Duration::from_millis(10));
    assert_eq!(t.status(RawCall::new(Sysno::NtAlertThreadByThreadId, &[1])), NtStatus::SUCCESS);
    assert_eq!(t.status(wait(0)), NtStatus::ALERTED, "a pending alert, without a timeout");
    assert_eq!(t.status(wait(time)), NtStatus::TIMEOUT, "consumed");
    assert_eq!(t.status(RawCall::new(Sysno::NtAlertThreadByThreadId, &[999])), NtStatus::INVALID_CID);
    assert_eq!(t.status(RawCall::new(Sysno::NtAlertThreadByThreadId, &[1 << 32 | 1])), NtStatus::INVALID_CID);
    assert_eq!(t.status(wait(time + 2)), NtStatus::DATATYPE_MISALIGNMENT);
    // Another thread's alert wakes a waiter.
    let info2 = t.rt.threads.get(1).unwrap();
    let waker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(10));
        info2.alert();
    });
    assert_eq!(t.status(wait(0)), NtStatus::ALERTED);
    waker.join().unwrap();
}

#[test]
fn delay_and_yield() {
    let t = T::new("delay");
    let time = t.page + 0x400;
    t.mem.write_u64(time, (-200_000i64) as u64).unwrap();
    let start = Instant::now();
    assert_eq!(t.status(RawCall::new(Sysno::NtDelayExecution, &[0, time])), NtStatus::SUCCESS);
    assert!(start.elapsed() >= Duration::from_millis(20));
    t.mem.write_u64(time, 1).unwrap();
    let start = Instant::now();
    assert_eq!(
        t.status(RawCall::new(Sysno::NtDelayExecution, &[1, time])),
        NtStatus::SUCCESS,
        "alertable, in the past"
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    t.mem.write_u64(time, 0).unwrap();
    assert_eq!(t.status(RawCall::new(Sysno::NtDelayExecution, &[0, time])), NtStatus::SUCCESS);
    assert_eq!(t.status(RawCall::new(Sysno::NtDelayExecution, &[0, 0])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.status(RawCall::new(Sysno::NtDelayExecution, &[0, time + 2])), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.status(RawCall::new(Sysno::NtYieldExecution, &[])), NtStatus::SUCCESS);
    assert_eq!(t.status(RawCall::new(Sysno::LdrShutdownThread, &[])), NtStatus::SUCCESS, "not a guest thread");
}

#[test]
fn create_thread_checks_its_arguments() {
    let t = T::new("createthread");
    let out = t.page + 0x400;
    let create = |process: u64, flags: u64, oa: u64, attrs: u64| {
        RawCall::new(Sysno::NtCreateThreadEx, &[out, 0x1F_FFFF, oa, process, 0x1000, 0, flags, 0, 0, 0, attrs])
    };
    let me = Handle::CURRENT_PROCESS.0;
    assert_eq!(t.status(create(0, 0, 0, 0)), NtStatus::INVALID_HANDLE);
    assert_eq!(t.status(create(0x44, 0, 0, 0)), NtStatus::NOT_IMPLEMENTED, "another process");
    assert_eq!(t.status(create(me, 0x80, 0, 0)), NtStatus::INVALID_PARAMETER, "an unknown flag");
    assert_eq!(t.status(create(me, 0, 0, 0)), NtStatus::NOT_SUPPORTED, "a runtime that cannot start threads");
    let c = RawCall::new(Sysno::NtCreateThreadEx, &[0, 0, 0, me, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(t.status(c), NtStatus::ACCESS_VIOLATION);
    let c = RawCall::new(Sysno::NtCreateThreadEx, &[out, 0, 0, me, 0, 0, 0, 25, 0, 0, 0]);
    assert_eq!(t.status(c), NtStatus(0xC000_00F1), "a bad ZeroBits");
    // A name, and attributes it does not know.
    let oa = GuestPtr::<ObjectAttributes>::new(t.page + 0x500);
    let name = t.unicode("x");
    t.mem.write_pod(field!(oa, ObjectAttributes.length), &48).unwrap();
    t.mem.write_pod(field!(oa, ObjectAttributes.object_name), &name).unwrap();
    assert_eq!(t.status(create(me, 0, oa.addr(), 0)), NtStatus::OBJECT_NAME_INVALID);
    type List = PsAttributeList<1>;
    let list = GuestPtr::<List>::new(t.page + 0x600);
    let first = field!(list, List.attributes).cast::<PsAttribute>();
    t.mem.write_pod(field!(list, List.total_length), &(List::SIZE as u64)).unwrap();
    t.mem.write_pod(field!(first, PsAttribute.attribute), &0x2_0005).unwrap();
    assert_eq!(t.status(create(me, 0, 0, list.addr())), NtStatus::INVALID_PARAMETER);
    t.mem.write_pod(field!(list, List.total_length), &7).unwrap();
    assert_eq!(t.status(create(me, 0, 0, list.addr())), NtStatus::INVALID_PARAMETER, "a bad list size");
}

mod sections;

#[test]
fn registered_callbacks_enforce_thread_detach_and_module_lifetime() {
    let t = T::new("callback-context");
    let calls = t.mock();
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out])), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    let entry = lock(&t.rt.modules).get("fixdll.dll").unwrap().entry.unwrap();
    assert!(t.rt.register_callback(base, entry).is_err(), "unattached host thread");
    let info = ThreadInfo::new(1, 0);
    t.rt.threads.add(info.clone());
    let current = threads::enter(Current {
        gw: t.rt.main_gateway(),
        ctx: t.rt.main_ctx(),
        caller: Arc::new(Mock(calls.clone())),
        info,
    });
    assert!(t.rt.register_callback(base + 1, entry).is_err());
    assert!(t.rt.register_callback(base, base - 1).is_err());
    let callback = Arc::new(t.rt.register_callback(base, entry).unwrap());
    let args: Win64CallFrame = [0, 1, 0].into();
    assert_eq!(callback.invoke(&args).unwrap(), GuestReturn::Returned(1));
    let other = callback.clone();
    assert!(std::thread::spawn(move || other.invoke(&[0, 1, 0].into())).join().unwrap().is_err(), "wrong host thread");
    let before = calls.log.lock().unwrap().len();
    assert_eq!(t.status(RawCall::new(Sysno::LdrUnloadDll, &[base])), NtStatus::SUCCESS);
    assert_eq!(calls.log.lock().unwrap().len(), before, "process-lifetime callback pin keeps code mapped");
    callback.detach();
    assert!(callback.invoke(&args).is_err());
    let next = t.rt.register_callback(base, entry).unwrap();
    assert_ne!(callback.id(), next.id());
    t.rt.threads.detach_callbacks();
    assert!(next.invoke(&args).is_err());
    assert!(t.rt.register_callback(base, entry).is_err());
    drop(current);
    assert!(next.invoke(&args).is_err());
}

#[test]
fn callback_registration_waits_for_an_unload_to_finish() {
    let t = T::new("callback-unload-race");
    let calls = t.mock();
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::LdrLoadDll, &[0, 0, t.unicode("fixdll.dll"), out])), NtStatus::SUCCESS);
    let base = t.mem.read_u64(out).unwrap();
    let entry = lock(&t.rt.modules).get("fixdll.dll").unwrap().entry.unwrap();
    let _current = threads::enter(Current {
        gw: t.rt.main_gateway(),
        ctx: t.rt.main_ctx(),
        caller: Arc::new(Mock(calls.clone())),
        info: ThreadInfo::new(1, 0),
    });
    let loader = t.rt.loader.guard(1);
    std::thread::scope(|scope| {
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let rt = &t.rt;
        scope.spawn(move || {
            let _attached = threads::enter(Current {
                gw: rt.main_gateway(),
                ctx: CallCtx { pid: 1, tid: 2 },
                caller: Arc::new(Mock(calls)),
                info: ThreadInfo::new(2, 0),
            });
            started_tx.send(()).unwrap();
            let result = rt.register_callback(base, entry).map(|_| ());
            done_tx.send(result).unwrap();
        });
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(done_rx.try_recv().is_err(), "registration must wait for the loader");
        assert_eq!(t.status(RawCall::new(Sysno::LdrUnloadDll, &[base])), NtStatus::SUCCESS);
        drop(loader);
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(2)).unwrap(), Err(NtStatus::INVALID_PARAMETER));
    });
}

mod apc;
mod atoms;
mod audio;
mod dinput;
mod gamepad;
mod gdi_text;
mod uniscribe;
mod windows;
mod write_watch;
mod xaudio2;

/// D837: `MinwineExtension` through the dispatcher: a registered id gets
/// its block and its result is written; an id nothing is registered under,
/// a runtime with no table, and the retired `MinwineSteam` number 162 are
/// `STATUS_NOT_IMPLEMENTED`; a bad block pointer is an error status.
#[test]
fn extension_calls_reach_only_registered_extensions() {
    struct Echo;
    impl crate::extension::Extension for Echo {
        fn call(&self, c: &crate::extension::Call<'_>) -> Result<u64, NtStatus> {
            Ok(c.operation * 1000 + c.block.len() as u64)
        }
    }
    let t = T::new("extension");
    let (block, result) = (t.page + 0x400, t.page + 0x500);
    t.mem.write(block, &[1; 16]).unwrap();
    let ext = |id: u64, size: u64, block: u64| RawCall::new(Sysno::MinwineExtension, &[id, 4, block, size, result]);
    assert_eq!(t.status(ext(1, 16, block)), NtStatus::NOT_IMPLEMENTED, "no table yet");
    let mut table = crate::extension::Table::default();
    table.insert(1, Arc::new(Echo));
    t.rt.extensions.set(table).unwrap();
    assert_eq!(t.status(ext(1, 16, block)), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u64(result).unwrap(), 4016);
    assert_eq!(t.status(ext(2, 16, block)), NtStatus::NOT_IMPLEMENTED);
    assert_eq!(t.status(ext(1, 16, 0xdead_0000)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.status(ext(1, 16, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.status(ext(1, 4096, block)), NtStatus::INVALID_PARAMETER_4);
    let retired = RawCall { nr: 162, argc: 3, args: [0; 16] };
    assert_eq!(t.status(retired), NtStatus::NOT_IMPLEMENTED, "D787's MinwineSteam is retired");
}
