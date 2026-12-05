//! The runtime's side of console control events (D654 items 2 and 4): the
//! thread made at `CtrlRoutine`, the ignore bit read from the process
//! parameters, the default handling, and the child's group and flags.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use guest_mem::GuestMemory;
use nt_layer::{NtLayer, Roots, Streams, SystemInfo, Vfs};
use nt_types::layout::create_process as cp;

use super::*;
use crate::testing::{MockHost, VmMemory};
use crate::vm::{MemType, Protect, Vm};

struct Fixture {
    rt: Arc<Runtime<MockHost>>,
    gateway: Arc<gateway::InProcessGateway>,
    dir: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A runtime over a mock VA space, without a console (the tests make the
/// console they deliver from, so that the test process keeps its own
/// SIGINT and SIGHUP actions).
fn fixture(name: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("minwine-ctrl-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let vfs = Vfs::new(&Roots { drive_c: &dir, system32: Some(&dir), work: Some(&dir) }).unwrap();
    let nt = NtLayer::new(
        Streams::new(Box::new(std::io::empty()), Box::new(std::io::sink()), Box::new(std::io::sink())),
        vfs,
        SystemInfo { number_of_processors: 1, physical_pages: 1 },
    );
    let ctx = nt.startup_info().main_thread;
    let vm = Arc::new(Mutex::new(Vm::new(MockHost::default(), 0x1_0000, 0x4000_0000)));
    let mem: Arc<dyn GuestMemory> = Arc::new(VmMemory(vm.clone()));
    let gateway = Arc::new(gateway::InProcessGateway::new(nt, mem, nt_abi::Limits::default()));
    let rt = Runtime::new_in_process(vm, gateway.clone(), ctx);
    Fixture { rt, gateway, dir }
}

/// A PEB whose process parameters' `ConsoleFlags` is `flags`.
fn peb_with_flags(rt: &Runtime<MockHost>, flags: u32) {
    let base = rt.with_vm(|vm| {
        let b = vm.reserve(None, 0x10000, MemType::Private, Protect::ReadWrite).unwrap();
        vm.commit(b, 0x10000, Protect::ReadWrite).unwrap();
        b
    });
    let params = GuestPtr::<RtlUserProcessParameters>::new(base + 0x1000);
    rt.mem.write_pod(field!(GuestPtr::<Peb>::new(base), Peb.process_parameters), &params.addr()).unwrap();
    rt.mem.write_pod(field!(params, RtlUserProcessParameters.console_flags), &flags).unwrap();
    *lock(&rt.peb) = base;
}

#[test]
fn the_ignore_bit_is_read_from_the_process_parameters() {
    let f = fixture("ignore");
    assert!(!f.rt.ignores_ctrl_c(), "no PEB yet");
    peb_with_flags(&f.rt, 0x6);
    assert!(!f.rt.ignores_ctrl_c(), "bit 0 only (r1's pseudoconsole child shows 0x6)");
    peb_with_flags(&f.rt, RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C);
    assert!(f.rt.ignores_ctrl_c());
}

#[test]
fn an_event_starts_a_new_thread_at_the_routine_and_closes_its_handle() {
    let f = fixture("thread");
    f.rt.thread_start.store(0x10000, Ordering::Relaxed);
    f.rt.default_stack.store(0x10000, Ordering::Relaxed);
    let before = f.gateway.with_nt_layer(|nt| nt.handles().len());
    let seen = Arc::new(Mutex::new(None));
    let s = seen.clone();
    let made = f.rt.start_host_thread_with(0x7FF0_1000, u64::from(ctrl_event::BREAK), move |_, job| {
        *s.lock().unwrap() = Some((job.start, job.argument));
        // The host thread is not run here: the registration stays.
        std::thread::Builder::new().spawn(|| {})
    });
    assert_eq!(made, Ok(()));
    // `NtCreateThreadEx`'s path: RtlUserThreadStart(CtrlRoutine, event).
    assert_eq!(*seen.lock().unwrap(), Some((0x7FF0_1000, u64::from(ctrl_event::BREAK))));
    assert_eq!(f.gateway.with_nt_layer(|nt| nt.handles().len()), before, "the host's handle is closed");
    assert_eq!(f.gateway.with_nt_layer(|nt| nt.threads_mut().live()), 2, "a new thread");
    // No thread start yet (ntdll not loaded): no thread.
    f.rt.thread_start.store(0, Ordering::Relaxed);
    assert_eq!(
        f.rt.start_host_thread_with(0x7FF0_1000, 0, |_, _| panic!("must not spawn")),
        Err(NtStatus::NOT_SUPPORTED)
    );
    assert!(f.rt.ctrl_thread_with(0x7FF0_1000, 0, returns_soon).is_none());
}

#[test]
fn without_a_routine_the_default_handler_ends_the_process() {
    let f = fixture("default");
    let pty = sys::tty::open_pty().unwrap();
    let console = Console::create(pty.slave, &[], 8).unwrap();
    assert_eq!(console.routine(), 0);
    // `CTRL_C_EVENT` while ignored: nothing (`gen-c-ignored-calls n=0`).
    peb_with_flags(&f.rt, RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C);
    f.rt.deliver_ctrl(&console, ctrl_event::C);
    // `CTRL_BREAK_EVENT` still ends it, with STATUS_CONTROL_C_EXIT (r1
    // `grand-group-exit 0xc000013a`).
    f.rt.deliver_ctrl(&console, ctrl_event::BREAK);
    assert_eq!(f.rt.wait_for_end().unwrap(), NtStatus::CONTROL_C_EXIT.to_raw());
}

#[test]
fn a_child_gets_its_group_and_initial_console_flags() {
    use crate::launch::{console_group, initial_console_flags};
    const IGN: u32 = RtlUserProcessParameters::CONSOLE_IGNORE_CTRL_C;
    // r1 `grand-group-params consoleflags=0x1`; `grand-nohandler-params 0x0`.
    assert_eq!(initial_console_flags(cp::CREATE_NEW_PROCESS_GROUP, false, true), IGN);
    assert_eq!(initial_console_flags(cp::CREATE_SUSPENDED, false, true), 0);
    // D662 item 1 (r4 `ctrl-inherit-grand-ign-{zero,group,newconsole}-params
    // consoleflags=0x1`): every child inherits the creator's bit.
    assert_eq!(initial_console_flags(0, true, true), IGN);
    assert_eq!(initial_console_flags(cp::CREATE_NEW_PROCESS_GROUP, true, true), IGN);
    assert_eq!(initial_console_flags(cp::CREATE_NEW_CONSOLE, true, false), IGN);
    // `grand-clr-zero-params consoleflags=0x0`: cleared in the creator.
    assert_eq!(initial_console_flags(0, false, true), 0);
    // D662 item 2 (r4 `newconsole-group-grand-with-group-params 0x0`): a
    // new group with a new console does not set it.
    assert_eq!(initial_console_flags(cp::CREATE_NEW_CONSOLE | cp::CREATE_NEW_PROCESS_GROUP, false, false), 0);
    // A new group is the child's id; else its creator's group.
    assert_eq!(console_group(cp::CREATE_NEW_PROCESS_GROUP, 0x2C, 0), 0x2C);
    assert_eq!(console_group(0, 0x30, 0x2C), 0x2C);
    assert_eq!(console_group(0, 0x30, 0), 0);
    assert_eq!(crate::launch::check_flags(cp::CREATE_NEW_PROCESS_GROUP), Ok(()));
}

/// A `CtrlRoutine` thread whose chain returns after 300 ms.
fn returns_soon(
    _: Arc<Runtime<MockHost>>,
    _: crate::spawn::ThreadJob,
    ended: Box<dyn FnOnce() + Send>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        ended();
    })
}

/// A `CtrlRoutine` thread whose handler never returns.
fn never_returns(
    _: Arc<Runtime<MockHost>>,
    _: crate::spawn::ThreadJob,
    ended: Box<dyn FnOnce() + Send>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        ended();
    })
}

/// D654 item 3: after `CTRL_CLOSE_EVENT` the process ends when the chain
/// returns, or after 5 s, with `STATUS_CONTROL_C_EXIT`; a `CTRL_BREAK_EVENT`
/// whose chain returns leaves it running.
#[test]
fn close_ends_the_process_when_the_chain_returns_or_after_five_seconds() {
    let pty = sys::tty::open_pty().unwrap();
    let console = Console::create(pty.slave, &[], 8).unwrap();
    console.set_routine(0x7FF0_1000);
    for (name, spawn, least, most) in [
        ("close-soon", returns_soon as SpawnEnded<MockHost>, Duration::from_millis(250), Duration::from_secs(4)),
        ("close-hung", never_returns, CLOSE_TIMEOUT, CLOSE_TIMEOUT + Duration::from_secs(4)),
    ] {
        let f = fixture(name);
        f.rt.thread_start.store(0x10000, Ordering::Relaxed);
        f.rt.default_stack.store(0x10000, Ordering::Relaxed);
        // Ctrl-Break handled: the process goes on.
        f.rt.deliver_ctrl_with(&console, ctrl_event::BREAK, spawn);
        let t0 = Instant::now();
        f.rt.deliver_ctrl_with(&console, ctrl_event::CLOSE, spawn);
        let took = t0.elapsed();
        assert!(took >= least && took < most, "{name}: {took:?}");
        assert_eq!(f.rt.wait_for_end().unwrap(), NtStatus::CONTROL_C_EXIT.to_raw(), "{name}");
    }
}
