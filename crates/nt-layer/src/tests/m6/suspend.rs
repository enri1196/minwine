//! Threads that run, suspended, ended, read and changed by others (D1106).
//! A host thread with a park state in host code stands in for the guest
//! thread; `sys` tests what a stop does to guest code.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nt_types::abi::Context;
use sys::park::ParkState;

use super::*;

const CONTEXT: u64 = BUF + 0x1000;

/// A running thread of the test process and the host thread behind it.
struct Running {
    h: Handle,
    tid: u32,
    park: Arc<ParkState>,
    end: Arc<AtomicBool>,
    host: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    fn new(t: &mut T) -> Running {
        sys::park::install_handler().unwrap();
        let (_, h, tid) = t.create_thread(0);
        let park = Arc::new(ParkState::default());
        let start = Context { context_flags: Context::FULL, rip: 0x1000_0000, rcx: 7, ..Context::default() };
        park.set_start(&start);
        t.b.set_thread_park(tid, 0x7000, park.clone());
        // Whoever created it finds its TEB at once.
        assert_eq!(t.query_thread(h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), OK);
        assert_eq!(t.tbi().teb_base_address, 0x7000);
        let started = t.b.handle(&ctx(tid), NtRequest::ThreadStart { teb: 0x7000 });
        assert_eq!(started, NtReply::Status(NtStatus::SUCCESS));
        let end = Arc::new(AtomicBool::new(false));
        let (p, e, (tx, rx)) = (park.clone(), end.clone(), std::sync::mpsc::channel());
        let host = std::thread::spawn(move || {
            // The handler needs more than the stack std gives it.
            let _alt = sys::signals::install_fault_handlers().unwrap();
            let _g = sys::park::register(p);
            tx.send(()).unwrap();
            while !e.load(Ordering::Relaxed) {
                sleep(Duration::from_millis(1));
            }
        });
        rx.recv().unwrap();
        Running { h, tid, park, end, host: Some(host) }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end.store(true, Ordering::Relaxed);
        let r = self.host.take().map(std::thread::JoinHandle::join);
        assert!(std::thread::panicking() || matches!(r, None | Some(Ok(()))));
    }
}

impl T {
    /// `NtSuspendThread` or `NtResumeThread`: the status and the count
    /// before, 0xDEAD if none was written.
    fn suspend_count(&mut self, nr: Sysno, h: u64) -> (NtStatus, u32) {
        self.m.write_u32(PREV, 0xDEAD).unwrap();
        let s = self.call(RawCall::new(nr, &[h, PREV]));
        (s, self.m.read_u32(PREV).unwrap())
    }

    fn context(&mut self, nr: Sysno, h: Handle, c: &Context) -> (NtStatus, Context) {
        self.m.write_pod(GuestPtr::new(CONTEXT), c).unwrap();
        let s = self.call(RawCall::new(nr, &[h.0, CONTEXT]));
        (s, self.m.read_pod(GuestPtr::new(CONTEXT)).unwrap())
    }
}

use Sysno::{
    NtGetContextThread as Get, NtResumeThread as Resume, NtSetContextThread as Set, NtSuspendThread as Suspend,
    NtTerminateThread as Terminate,
};

const OK: NtStatus = NtStatus::SUCCESS;

#[test]
fn a_running_thread_is_suspended_and_resumed_by_count() {
    let mut t = T::new("suspendrunning");
    let r = Running::new(&mut t);
    assert_eq!(t.suspend_count(Suspend, r.h.0), (OK, 0));
    assert_eq!(t.suspend_count(Suspend, r.h.0), (OK, 1));
    assert_eq!(t.query_thread(r.h, th::SUSPEND_COUNT, 4), OK);
    assert_eq!(t.qbuf::<u32>(), 2);
    // Its wait takes nothing while it is suspended.
    let e = ok(t.event(0, false, true));
    let wait = RawCall::new(Sysno::NtWaitForSingleObject, &[e.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&ctx(r.tid), wait));
    assert_eq!(t.suspend_count(Resume, r.h.0), (OK, 2));
    sleep(Duration::from_millis(20));
    assert!(!waiter.is_finished(), "still suspended once");
    assert_eq!(t.suspend_count(Resume, r.h.0), (OK, 1));
    assert!(matches!(waiter.join().unwrap(), Unblocked::Reply(NtReply::Status(OK))));
    assert_eq!(t.suspend_count(Resume, r.h.0), (OK, 0));
    // The ceiling holds for it, too.
    for n in 0..0x7F {
        assert_eq!(t.suspend_count(Suspend, r.h.0), (OK, n));
    }
    assert_eq!(t.suspend_count(Suspend, r.h.0), (NtStatus::SUSPEND_COUNT_EXCEEDED, 0xDEAD));
}

#[test]
fn a_thread_suspends_itself_without_waiting_for_itself() {
    let mut t = T::new("suspendself");
    let r = Running::new(&mut t);
    assert_eq!(t.call_as(&ctx(r.tid), RawCall::new(Suspend, &[Handle::CURRENT_THREAD.0, 0])), OK);
    assert_eq!(t.suspend_count(Resume, r.h.0), (OK, 1));
}

#[test]
fn a_running_thread_is_ended_with_the_first_code() {
    let mut t = T::new("terminaterunning");
    let r = Running::new(&mut t);
    let never = ok(t.event(0, false, false));
    let wait = RawCall::new(Sysno::NtWaitForSingleObject, &[never.0, 0, 0]);
    let waiter = spawn_blocked(t.dispatch_as(&ctx(r.tid), wait));
    assert_eq!(t.suspend_count(Suspend, r.h.0), (OK, 0));
    assert_eq!(t.call(RawCall::new(Terminate, &[r.h.0, 5])), OK);
    assert!(matches!(waiter.join().unwrap(), Unblocked::Cancelled), "its wait ends");
    assert_eq!(r.park.killed(), Some(5));
    assert_eq!(t.call(RawCall::new(Terminate, &[r.h.0, 6])), OK, "ending already");
    assert_eq!(t.suspend_count(Suspend, r.h.0).0, NtStatus::THREAD_IS_TERMINATING);
    assert_eq!(t.poll(r.h), NtStatus::TIMEOUT, "not before it has left");
    let m = ok(t.mutant(0, false));
    assert_eq!(t.b.finish_killed_thread(12), None, "nobody ended the main thread");
    assert_eq!(t.b.finish_killed_thread(r.tid), Some(NtReply::ExitThread { exit_status: 5 }));
    assert_eq!(t.b.finish_killed_thread(r.tid), None);
    assert_eq!((t.poll(r.h), t.poll(m)), (NtStatus(0), NtStatus(0)));
    assert_eq!(t.query_thread(r.h, th::BASIC_INFORMATION, ThreadBasicInformation::SIZE as u64), OK);
    assert_eq!(t.tbi().exit_status, 5);
    // The last thread ends the process.
    let last = Running::new(&mut t);
    assert_eq!(t.exit_thread(12, 1), NtReply::ExitThread { exit_status: 1 });
    assert_eq!(t.call_as(&ctx(r.tid), RawCall::new(Terminate, &[last.h.0, 8])), OK);
    assert_eq!(t.b.finish_killed_thread(last.tid), Some(NtReply::ExitProcess { exit_status: 8 }));
}

#[test]
fn the_context_of_a_running_thread_is_read_and_changed() {
    let mut t = T::new("contextrunning");
    let r = Running::new(&mut t);
    let ask = |flags| Context { context_flags: flags, rbx: 0x55, ..Context::default() };
    let (s, c) = t.context(Get, r.h, &ask(Context::CONTROL | Context::EXCEPTION_REQUEST));
    assert_eq!((s, c.rip, c.rcx, c.rbx), (OK, 0x1000_0000, 0, 0x55), "only the parts asked for");
    assert_eq!(c.context_flags & Context::EXCEPTION_REPORTING, Context::EXCEPTION_REPORTING);
    let new = Context { context_flags: Context::INTEGER, rcx: 9, rip: 1, ..Context::default() };
    assert_eq!(t.context(Set, r.h, &new).0, OK);
    let (s, c) = t.context(Get, r.h, &ask(Context::FULL));
    assert_eq!((s, c.rip, c.rcx, c.context_flags), (OK, 0x1000_0000, 9, Context::FULL));
    // Registers no thread can have.
    let out = Context { context_flags: Context::CONTROL, rip: 0xFFFF_8000_0000_0000, ..Context::default() };
    assert_eq!(t.context(Set, r.h, &out).0, NtStatus::INVALID_PARAMETER);
    // Once it has gone there is none.
    assert_eq!(t.call(RawCall::new(Terminate, &[r.h.0, 1])), OK);
    t.b.finish_killed_thread(r.tid).unwrap();
    assert_eq!(t.context(Get, r.h, &ask(Context::FULL)).0, NtStatus::UNSUCCESSFUL);
    assert_eq!(t.context(Set, r.h, &new).0, NtStatus::UNSUCCESSFUL);
}

/// The registers of a 32-bit thread, in the form `nt-abi` gives the handlers
/// (D1190): the x86 parts are selected, and only of a marked flags word.
#[test]
fn the_context_of_a_32_bit_thread_has_x86_parts() {
    use nt_types::abi::Context32;
    let mut t = T::new("contextx86");
    let r = Running::new(&mut t);
    let start = Context { rip: 0x40_1000, rbp: 0x22, rcx: 7, rdi: 8, ..Context::default() }.as_x86();
    r.park.set_start(&start);
    let ask = |flags| Context { context_flags: Context::X86 | flags, rbx: 0x55, r8: 0x66, ..Context::default() };
    let (s, c) = t.context(Get, r.h, &ask(Context32::CONTROL));
    assert_eq!((s, c.rip, c.rbp, c.seg_cs), (OK, 0x40_1000, 0x22, 0x23));
    assert_eq!((c.rcx, c.rbx, c.r8), (0, 0x55, 0x66), "only the parts asked for");
    let new = Context { rip: 0x40_2000, rsp: 0x7000, rcx: 9, ..ask(Context32::INTEGER) };
    assert_eq!(t.context(Set, r.h, &new).0, OK);
    let new = Context { flt_save: Context::default().flt_save, mx_csr: 0, ..new };
    let new = Context { context_flags: Context::X86 | Context32::DEBUG_REGISTERS, ..new };
    assert_eq!(t.context(Set, r.h, &new).0, OK, "all debug registers zero");
    let (s, c) = t.context(Get, r.h, &ask(Context32::CONTROL | Context32::INTEGER));
    assert_eq!((s, c.rip, c.rcx, c.rbx, c.rdi), (OK, 0x40_1000, 9, 0x55, 0));
    assert_eq!(c.r8, 0x66, "x86 has none");
    // A kernel address, which a program may set (D1250): never watched, so any
    // host will do.
    let debug = Context { dr0: 0xC000_0000, dr6: 0xF, dr7: 0, ..ask(Context32::DEBUG_REGISTERS) };
    assert_eq!(t.context(Set, r.h, &debug).0, OK);
    let (s, c) = t.context(Get, r.h, &ask(Context32::DEBUG_REGISTERS | Context32::CONTROL));
    assert_eq!((s, c.dr0, c.dr6, c.dr7, c.rip), (OK, 0xC000_0000, 0xF, 0, 0x40_1000));
    // One that has exited (D1250).
    assert_eq!(t.exit_thread(r.tid, 1), NtReply::ExitThread { exit_status: 1 });
    assert_eq!(t.context(Get, r.h, &ask(Context32::CONTROL)).0, NtStatus::UNSUCCESSFUL);
    assert_eq!(t.context(Set, r.h, &ask(Context32::CONTROL)).0, NtStatus::THREAD_IS_TERMINATING);
    assert_eq!(t.context(Set, r.h, &Context { context_flags: Context::CONTROL, ..new }).0, NtStatus::UNSUCCESSFUL);
}

fn debug(dr0: u64, dr6: u64, dr7: u64) -> Context {
    Context { context_flags: Context::DEBUG_REGISTERS, dr0, dr6, dr7, ..Context::default() }
}

/// A kernel address in `Dr0`, enabled: the host is asked for nothing (D1656).
fn kernel() -> Context {
    debug(0xFFFF_F800_0000_0000, 0, 0x10001)
}

#[test]
fn the_debug_registers_of_a_thread_are_read_and_set() {
    let mut t = T::new("debugregisters");
    let r = Running::new(&mut t);
    let ask = Context { context_flags: Context::DEBUG_REGISTERS, rip: 0x55, ..Context::default() };
    let (s, c) = t.context(Get, r.h, &Context { dr0: 1, dr6: 1, dr7: 1, ..ask });
    assert_eq!((s, c.debug_registers(), c.rip), (OK, [0; 6], 0x55), "a thread starts with none");
    // Whether it runs or is suspended, the values are there at once.
    assert_eq!(t.context(Set, r.h, &kernel()).0, OK);
    assert_eq!(r.park.debug_registers().get(), kernel().debug_registers());
    assert_eq!(t.suspend_count(Suspend, r.h.0), (OK, 0));
    assert_eq!(t.context(Get, r.h, &ask).1.debug_registers(), kernel().debug_registers());
    let (s, c) = t.context(Get, r.h, &Context { context_flags: Context::ALL, ..ask });
    assert_eq!((s, c.rip, c.debug_registers()), (OK, 0x1000_0000, kernel().debug_registers()));
    // With other parts, and without: a part that is not named stays.
    let both = Context { context_flags: Context::DEBUG_REGISTERS | Context::INTEGER, rcx: 4, ..debug(7, 0, 0) };
    assert_eq!(t.context(Set, r.h, &both).0, OK);
    let control = Context { context_flags: Context::INTEGER, rcx: 5, ..kernel() };
    assert_eq!(t.context(Set, r.h, &control).0, OK);
    let (_, c) = t.context(Get, r.h, &Context { context_flags: Context::ALL, ..ask });
    assert_eq!((c.rcx, c.dr0, c.dr7), (5, 7, 0));
    assert_eq!(t.suspend_count(Resume, r.h.0), (OK, 1));
    // The calling thread's own.
    let own = |nr| RawCall::new(nr, &[Handle::CURRENT_THREAD.0, CONTEXT]);
    t.m.write_pod(GuestPtr::new(CONTEXT), &kernel()).unwrap();
    assert_eq!(t.call_as(&ctx(r.tid), own(Set)), OK);
    t.m.write_pod(GuestPtr::new(CONTEXT), &ask).unwrap();
    assert_eq!(t.call_as(&ctx(r.tid), own(Get)), OK);
    let c: Context = t.m.read_pod(GuestPtr::new(CONTEXT)).unwrap();
    assert_eq!(c.debug_registers(), kernel().debug_registers());
    // Nothing changes with registers it cannot go on with.
    let bad = Context { context_flags: Context::ALL, rip: u64::MAX, ..debug(1, 0, 0) };
    assert_eq!(t.context(Set, r.h, &bad).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(r.park.debug_registers().get(), kernel().debug_registers());
}

#[test]
fn a_breakpoint_is_set_or_refused_as_a_whole() {
    let mut t = T::new("debugbreakpoint");
    let r = Running::new(&mut t);
    let execute = debug(0x1000_0000, 0, 1);
    match t.context(Set, r.h, &execute).0 {
        OK => assert_eq!(r.park.debug_registers().get(), execute.debug_registers()),
        refused => {
            assert_eq!(refused, NtStatus::NOT_SUPPORTED);
            assert_eq!(r.park.debug_registers().get(), [0; 6]);
        }
    }
    assert_eq!(t.context(Set, r.h, &debug(0, 0, 0)).0, OK);
}

#[test]
fn a_thread_that_has_not_started_gets_debug_registers() {
    let mut t = T::new("debugstart");
    let (_, h, tid) = t.create_thread(1);
    let ask = Context { context_flags: Context::DEBUG_REGISTERS, ..Context::default() };
    // Without a context to start with the thread has no registers yet.
    assert_eq!(t.context(Set, h, &kernel()).0, NtStatus::NOT_IMPLEMENTED);
    let start = Context { context_flags: Context::FULL, rip: 0x1000_0000, ..Context::default() };
    t.b.set_start_context(tid, &start);
    assert_eq!(t.context(Set, h, &debug(0, 0, 0)).0, OK);
    assert_eq!(t.context(Get, h, &ask).1.debug_registers(), [0; 6]);
    let park = Arc::new(ParkState::default());
    t.b.set_thread_park(tid, 0x7000, park.clone());
    assert_eq!(t.context(Set, h, &kernel()).0, OK);
    assert_eq!(park.debug_registers().get(), kernel().debug_registers());
    let (s, c) = t.context(Get, h, &Context { context_flags: Context::ALL, ..ask });
    assert_eq!((s, c.rip, c.debug_registers()), (OK, 0x1000_0000, kernel().debug_registers()));
    assert_eq!(t.b.take_start_context(tid), None, "it starts where it was to");
}

#[test]
fn bad_arguments_for_debug_registers() {
    let mut t = T::new("debugbad");
    let mut r = Running::new(&mut t);
    for (nr, access) in [(Get, th::SET_CONTEXT), (Set, th::GET_CONTEXT)] {
        let weak = ok(t.open_thread(access, CTX.pid as u64, r.tid as u64));
        assert_eq!(t.context(nr, weak, &kernel()).0, NtStatus::ACCESS_DENIED, "{nr:?}");
        assert_eq!(t.context(nr, Handle::CURRENT_PROCESS, &kernel()).0, NtStatus::OBJECT_TYPE_MISMATCH);
        assert_eq!(t.context(nr, Handle(0x9998), &kernel()).0, NtStatus::INVALID_HANDLE);
        for (p, s) in [
            (0, NtStatus::ACCESS_VIOLATION),
            (CONTEXT + 8, NtStatus::DATATYPE_MISALIGNMENT),
            (BUF + 0x1_0000 - 0x400, NtStatus::ACCESS_VIOLATION),
        ] {
            assert_eq!(t.call(RawCall::new(nr, &[r.h.0, p])), s, "{nr:?} {p:#x}");
        }
    }
    assert_eq!(r.park.debug_registers().get(), [0; 6], "none of them set any");
    // Its host thread has gone, and the NT layer has yet to hear of it.
    r.end.store(true, Ordering::Relaxed);
    r.host.take().unwrap().join().unwrap();
    assert_eq!(t.context(Set, r.h, &kernel()).0, NtStatus::UNSUCCESSFUL);
    assert_eq!(t.exit_thread(r.tid, 1), NtReply::ExitThread { exit_status: 1 });
    assert_eq!(t.context(Set, r.h, &kernel()).0, NtStatus::UNSUCCESSFUL);
    assert_eq!(t.context(Get, r.h, &kernel()).0, NtStatus::UNSUCCESSFUL);
}

#[test]
fn bad_arguments_for_a_running_thread() {
    let mut t = T::new("suspendbad");
    let r = Running::new(&mut t);
    let full = Context { context_flags: Context::FULL, ..Context::default() };
    for (nr, access) in [
        (Get, th::GET_CONTEXT),
        (Set, th::SET_CONTEXT),
        (Suspend, th::SUSPEND_RESUME),
        (Resume, th::SUSPEND_RESUME),
        (Terminate, th::TERMINATE),
    ] {
        let context = matches!(nr, Get | Set);
        let second = if context { CONTEXT } else { 0 };
        t.m.write_pod(GuestPtr::new(CONTEXT), &full).unwrap();
        let weak = ok(t.open_thread(th::QUERY_INFORMATION, CTX.pid as u64, r.tid as u64));
        for (h, s) in [
            (weak.0, NtStatus::ACCESS_DENIED),
            (Handle::CURRENT_PROCESS.0, NtStatus::OBJECT_TYPE_MISMATCH),
            (0x9998, NtStatus::INVALID_HANDLE),
        ] {
            assert_eq!(t.call(RawCall::new(nr, &[h, second])), s, "{nr:?} {h:#x}");
        }
        // The access that is needed is enough.
        let own = ok(t.open_thread(access, CTX.pid as u64, r.tid as u64));
        if nr != Terminate {
            assert_eq!(t.call(RawCall::new(nr, &[own.0, second])), OK, "{nr:?}");
        }
        t.call(RawCall::new(Sysno::NtClose, &[own.0]));
        assert_eq!(t.call(RawCall::new(nr, &[own.0, second])), NtStatus::INVALID_HANDLE, "{nr:?} closed");
        if context {
            for (p, s) in [
                (0, NtStatus::ACCESS_VIOLATION),
                (CONTEXT + 8, NtStatus::DATATYPE_MISALIGNMENT),
                (BUF + 0x1_0000, NtStatus::ACCESS_VIOLATION),
                (BUF + 0x1_0000 - 0x400, NtStatus::ACCESS_VIOLATION),
            ] {
                assert_eq!(t.call(RawCall::new(nr, &[r.h.0, p])), s, "{nr:?} {p:#x}");
            }
        }
    }
}
