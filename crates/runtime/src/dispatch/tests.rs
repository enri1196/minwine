//! The dispatcher end to end, without native code: `RawCall`s placed in
//! guest memory over the mock host, routed to the VA manager, the module
//! loader or the broker.

use std::io::Write;
use std::path::PathBuf;

use broker::{AllowAll, Broker, Roots, Streams, SystemInfo, Vfs};
use gateway::InProcessGateway;
use guest_mem::GuestMemoryExt;
use nt_abi::Limits;
use nt_types::layout::{GUEST_END, GUEST_START};

use super::*;
use crate::testing::{MockHost, VmMemory};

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
        for d in ["system32", "app", "work"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("system32/fixdll.dll"), fixture("fixdll.dll")).unwrap();
        std::fs::write(dir.join("app/appdll.dll"), fixture("fixdll.dll")).unwrap();

        let vm = Arc::new(Mutex::new(Vm::new(MockHost::default(), GUEST_START, GUEST_END)));
        let mem = Arc::new(VmMemory(vm.clone()));
        let vfs = Vfs::new(&Roots { system32: &dir.join("system32"), app: &dir.join("app"), work: &dir.join("work") })
            .unwrap();
        let out = Capture::default();
        let streams = Streams::new(Box::new(std::io::empty()), Box::new(out.clone()), Box::new(std::io::sink()));
        let b =
            Broker::new(Box::new(AllowAll), streams, vfs, SystemInfo { number_of_processors: 1, physical_pages: 1 });
        let gw = Arc::new(InProcessGateway::new(b, mem.clone(), Limits::default()));
        let rt = Runtime::new(vm, gw, mem.clone(), CallCtx { pid: 1, tid: 1 });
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
        self.mem.write(at, &(units.len() as u16).to_le_bytes()).unwrap();
        self.mem.write(at + 2, &(units.len() as u16).to_le_bytes()).unwrap();
        self.mem.write_u64(at + 8, at + 16).unwrap();
        self.mem.write(at + 16, &units).unwrap();
        at
    }

    fn ansi(&self, s: &str) -> u64 {
        let at = self.page + 0x300;
        self.mem.write(at, &(s.len() as u16).to_le_bytes()).unwrap();
        self.mem.write(at + 2, &(s.len() as u16).to_le_bytes()).unwrap();
        self.mem.write_u64(at + 8, at + 16).unwrap();
        self.mem.write(at + 16, s.as_bytes()).unwrap();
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
    assert_eq!(t.status(proc_by_name("nope")), NtStatus::PROCEDURE_NOT_FOUND);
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
    fn call(&self, entry: u64, args: [u64; 3]) -> Result<GuestReturn, RunError> {
        self.0.log.lock().unwrap().push((entry, args));
        if *self.0.exit_on.lock().unwrap() == Some(args[1]) {
            return Ok(GuestReturn::Exited(0x42));
        }
        Ok(GuestReturn::Returned(*self.0.answer.lock().unwrap()))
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
    let expected: Vec<(u64, [u64; 3])> =
        m.tls_callbacks.iter().map(|&cb| (cb, [base, 1, 0])).chain([(m.entry.unwrap(), [base, 1, 0])]).collect();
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
    t.mem.write_u32(t.page + 0x480, 2).unwrap();
    let c = RawCall::new(Sysno::LdrLoadDll, &[0, t.page + 0x480, t.unicode("appdll.dll"), out]);
    assert_eq!(t.status(c), NtStatus::NOT_SUPPORTED);
    // System32-only search does not see C:\app.
    let c = RawCall::new(Sysno::LdrLoadDll, &[0x801, 0, t.unicode("appdll.dll"), out]);
    assert_eq!(t.status(c), NtStatus::DLL_NOT_FOUND);
}

#[test]
fn thunks_terminate_and_time_calls_answer() {
    let t = T::new("thunk");
    assert_eq!(t.call(RawCall::new(Sysno::MinwineFailClosedThunk, &[99])), GateResult::Exit(0xC000_0002));
    let out = t.page + 0x400;
    assert_eq!(t.status(RawCall::new(Sysno::NtQuerySystemTime, &[out])), NtStatus::SUCCESS);
    assert!(t.mem.read_u64(out).unwrap() > crate::clock::UNIX_EPOCH_AS_FILETIME);
    assert_eq!(t.status(RawCall::new(Sysno::NtQueryPerformanceCounter, &[out, out + 8])), NtStatus::SUCCESS);
    assert_eq!(t.mem.read_u64(out + 8).unwrap(), 10_000_000);
    let first = t.mem.read_u64(out).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1));
    assert_eq!(t.status(RawCall::new(Sysno::NtQueryPerformanceCounter, &[out, 0])), NtStatus::SUCCESS);
    assert!(t.mem.read_u64(out).unwrap() >= first + 10_000, "monotonic, 100 ns units");
    // Outputs the guest cannot write.
    assert_eq!(t.status(RawCall::new(Sysno::NtQuerySystemTime, &[0x7000_0000])), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.status(RawCall::new(Sysno::NtFlushInstructionCache, &[u64::MAX, 0, 0])), NtStatus::SUCCESS);
    assert_eq!(t.status(RawCall::new(Sysno::NtFlushInstructionCache, &[8, 0, 0])), NtStatus::INVALID_HANDLE);
}
