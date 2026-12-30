use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nt_types::layout::HOST_CALL_FRAME;

use super::*;
use crate::entry::{GuestReturn, StartReturn, enter_guest, enter_start};
use crate::gate::GateResult;
use crate::mm::{HostStack, Prot, map_fixed_noreplace, protect, unmap};

fn wait_for(s: &ParkState, want: u32) -> bool {
    let t = Instant::now();
    while s.state() != want {
        if t.elapsed() > Duration::from_secs(10) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

#[test]
fn host_code_parks_when_it_leaves() {
    install_handler().unwrap();
    let s = Arc::new(ParkState::default());
    let s2 = s.clone();
    let (tx, rx) = channel();
    // Detached: a parked thread never ends.
    std::thread::spawn(move || {
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let _g = register(s2.clone());
        tx.send(crate::thread::gettid()).unwrap();
        // Host code: the signal only flags it.
        while !s2.requested() {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(s2.state(), RUNNING);
        leave(false, Place::Enter);
        unreachable!();
    });
    let tid = rx.recv().unwrap();
    s.request();
    signal_thread(tid).unwrap();
    assert!(wait_for(&s, PARKED));
}

#[test]
fn code_outside_host_rust_parks_in_the_handler() {
    install_handler().unwrap();
    let s = Arc::new(ParkState::default());
    let s2 = s.clone();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let _g = register(s2);
        set_in_host(false);
        tx.send(crate::thread::gettid()).unwrap();
        // Stands in for guest code: a loop the signal interrupts.
        loop {
            std::hint::spin_loop();
        }
    });
    let tid = rx.recv().unwrap();
    s.request();
    signal_thread(tid).unwrap();
    assert!(wait_for(&s, PARKED));
    // The broker state never overrides a park.
    s.set_in_broker(false);
    assert_eq!(s.state(), PARKED);
}

// ------------------------------------------------- suspend, end, read, change

/// One guest thread: code at `at`, a data page after it, a 64 KiB stack,
/// and a page that stands in for its TEB.
struct Target {
    at: u64,
    state: Arc<ParkState>,
    thread: Option<JoinHandle<GuestReturn>>,
}

const DATA: u64 = 0x1000;
const TEB: u64 = 0x2000;
const STACK: u64 = 0x1_0000;
const STACK_SIZE: u64 = 0x1_0000;

type Gate = Box<dyn Fn(u64) -> GateResult + Send>;

impl Target {
    fn start(at: u64, code: &[u8], args: [u64; 3], gate: Gate) -> Target {
        crate::mm::tests::claim();
        install_handler().unwrap();
        map_fixed_noreplace(at, 0x4000, Prot::RW).unwrap();
        map_fixed_noreplace(at + STACK, STACK_SIZE, Prot::RW).unwrap();
        {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            crate::guest_copy::GuestAccess::new().unwrap().write(at, code).unwrap();
        }
        protect(at, 0x1000, Prot::RX).unwrap();
        let state = Arc::new(ParkState::default());
        let (s, (tx, rx)) = (state.clone(), channel());
        let thread = std::thread::spawn(move || {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            let host = HostStack::new(256 * 1024).unwrap();
            let _gate = crate::gate::install(&host, Rc::new(gate));
            crate::thread::set_gs_base(at + TEB).unwrap();
            let _park = register(s);
            tx.send(()).unwrap();
            let r = enter_guest(at, at + STACK + STACK_SIZE, args).unwrap();
            crate::thread::set_gs_base(0).unwrap();
            r
        });
        rx.recv().unwrap();
        Target { at, state, thread: Some(thread) }
    }

    fn word(&self, offset: u64) -> &AtomicU64 {
        // SAFETY: the target's data or TEB page, mapped until `drop`, and
        // only accessed atomically by both sides.
        unsafe { &*((self.at + offset) as *const AtomicU64) }
    }

    fn count(&self) -> u64 {
        self.word(DATA).load(Ordering::SeqCst)
    }

    fn wait_counting(&self) {
        let (from, t) = (self.count(), Instant::now());
        while self.count() < from + 10 {
            assert!(t.elapsed() < Duration::from_secs(10), "the guest thread runs");
        }
    }

    fn assert_stopped(&self) {
        let n = self.count();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(self.count(), n, "no guest instruction runs");
    }

    fn join(&mut self) -> GuestReturn {
        self.thread.take().unwrap().join().unwrap()
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if self.thread.is_some() {
            // A failed assertion: the thread still uses its memory.
            return;
        }
        unmap(self.at, 0x4000).unwrap();
        unmap(self.at + STACK, STACK_SIZE).unwrap();
    }
}

fn no_gate() -> Gate {
    Box::new(|_| GateResult::Return(0))
}

/// `mov rbx, 0x1111; 1: lock inc qword [rcx]; jmp 1b; mov eax, ebx; ret`:
/// the loop spans offsets 7 to 13, and its way out is at 13.
const LOOP: [u8; 16] = [0x48, 0xC7, 0xC3, 0x11, 0x11, 0, 0, 0xF0, 0x48, 0xFF, 0x01, 0xEB, 0xFA, 0x89, 0xD8, 0xC3];
const LOOP_OUT: u64 = 13;

#[test]
fn guest_code_stops_where_it_is_and_goes_on_changed() {
    let at = 0x2500_0000_0000;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    t.state.suspend();
    t.state.sync().unwrap();
    assert_eq!(t.state.state(), STOPPED);
    t.assert_stopped();
    let mut c = t.state.capture().unwrap();
    assert!((at + 7..at + LOOP_OUT).contains(&c.rip), "in the loop");
    assert_eq!((c.rbx, c.rcx), (0x1111, at + DATA));
    assert!((at + STACK..at + STACK + STACK_SIZE).contains(&c.rsp));
    assert_eq!(c.context_flags & Context::SERVICE_ACTIVE, 0);
    // A resume lets it go on, and the next stop is a new one.
    t.state.resume();
    t.wait_counting();
    t.state.suspend();
    t.state.sync().unwrap();
    t.assert_stopped();
    // Only the flagged parts change; the change shows at once.
    c.rip = at + LOOP_OUT;
    c.rsp = t.state.capture().unwrap().rsp;
    c.rbx = 0x2222;
    t.state.change(&c, Context::CONTROL).unwrap();
    assert_eq!(t.state.capture().map(|c| (c.rip, c.rbx)), Ok((at + LOOP_OUT, 0x1111)));
    c.rbx = 0x3333;
    t.state.change(&c, Context::INTEGER).unwrap();
    t.state.resume();
    assert_eq!(t.join(), GuestReturn::Returned(0x3333));
    assert_eq!(t.state.state(), GONE);
    assert_eq!(t.state.capture(), Err(StopError::Gone));
}

#[test]
fn a_running_thread_answers_and_runs_on() {
    let at = 0x2500_0010_0000;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    let mut c = t.state.capture().unwrap();
    assert!((at + 7..at + LOOP_OUT).contains(&c.rip));
    t.wait_counting();
    // The floating-point state goes in too, reserved MXCSR bits masked.
    c.mx_csr = u32::MAX;
    t.state.change(&c, Context::FLOATING_POINT).unwrap();
    t.wait_counting();
    assert_eq!(t.state.capture().unwrap().mx_csr & 0x1F80, 0x1F80);
    c.rip = at + LOOP_OUT;
    t.state.change(&c, Context::CONTROL).unwrap();
    assert_eq!(t.join(), GuestReturn::Returned(0x1111));
}

#[test]
fn a_kill_ends_guest_code_running_or_stopped() {
    for (at, stop) in [(0x2500_0020_0000, false), (0x2500_0030_0000, true)] {
        let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
        t.wait_counting();
        if stop {
            t.state.suspend();
            t.state.sync().unwrap();
        }
        t.state.kill(0xC000_0005);
        t.state.kill(9);
        assert!(matches!(t.state.sync(), Ok(()) | Err(StopError::Gone)));
        assert_eq!(t.join(), GuestReturn::ThreadExited(0xC000_0005), "the first code");
    }
}

/// `push rbx; sub rsp, 32; mov rbx, 0x2222; movq xmm6, rbx; mov rcx, 7;
/// mov rax, gate; call rax`, then `eax + ebx + xmm6 + r9d` is returned. The
/// call returns to the address given back.
fn gate_caller() -> (Vec<u8>, u64) {
    let mut c = vec![0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0xC7, 0xC3, 0x22, 0x22, 0, 0];
    c.extend([0x66, 0x48, 0x0F, 0x6E, 0xF3, 0x48, 0xC7, 0xC1, 7, 0, 0, 0, 0x48, 0xB8]);
    c.extend(crate::gate::gate_entry_address().to_le_bytes());
    c.extend([0xFF, 0xD0]);
    let after = c.len() as u64;
    c.extend([0x01, 0xD8, 0x66, 0x48, 0x0F, 0x7E, 0xF2, 0x01, 0xD0, 0x44, 0x01, 0xC8]);
    c.extend([0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3]);
    (c, after)
}

/// A gate whose dispatcher says it is there and waits to be let go.
fn held_gate() -> (Gate, Receiver<()>, Sender<()>) {
    let ((in_tx, in_rx), (go_tx, go_rx)) = (channel(), channel::<()>());
    let gate = Box::new(move |call| {
        assert_eq!(call, 7);
        in_tx.send(()).unwrap();
        // The signals interrupt no host wait for good.
        go_rx.recv().unwrap();
        GateResult::Return(0x10)
    });
    (gate, in_rx, go_tx)
}

#[test]
fn host_code_runs_on_and_stops_as_it_leaves() {
    let at = 0x2500_0040_0000;
    let (code, after) = gate_caller();
    let (gate, inside, go) = held_gate();
    let mut t = Target::start(at, &code, [0; 3], gate);
    inside.recv().unwrap();
    t.state.suspend();
    t.state.sync().unwrap();
    assert_eq!(t.state.state(), RUNNING, "never stopped in host code");
    let mut c = t.state.capture().unwrap();
    assert_eq!((c.rip, c.rbx, c.xmm(6)), (at + after, 0x2222, 0x2222));
    assert_eq!(c.rsp, at + STACK + STACK_SIZE - HOST_CALL_FRAME - 8 - 8 - 32, "as after the call");
    assert_ne!(c.context_flags & Context::SERVICE_ACTIVE, 0);
    // A change is kept until the call returns, and read back meanwhile;
    // RAX stays the call's result where the thread goes on after the call.
    c.set_xmm(6, 0x4000);
    t.state.change(&c, Context::FLOATING_POINT).unwrap();
    assert_eq!(t.state.capture().unwrap().xmm(6), 0x4000);
    go.send(()).unwrap();
    assert!(wait_for(&t.state, STOPPED));
    c.rbx = 0x300;
    c.r9 = 0x2_0000;
    c.rax = 5;
    t.state.change(&c, Context::INTEGER).unwrap();
    assert_eq!(t.state.capture().map(|c| (c.rip, c.rbx, c.r9)), Ok((at + after, 0x300, 0x2_0000)));
    t.state.resume();
    assert_eq!(t.join(), GuestReturn::Returned(0x300 + 0x4000 + 0x2_0000 + 0x10));
}

#[test]
fn a_kill_in_host_code_ends_the_thread_as_it_leaves() {
    let at = 0x2500_0050_0000;
    let (gate, inside, go) = held_gate();
    let mut t = Target::start(at, &gate_caller().0, [0; 3], gate);
    inside.recv().unwrap();
    t.state.kill(77);
    t.state.sync().unwrap();
    assert_eq!(t.state.killed(), Some(77));
    assert_eq!(t.state.state(), RUNNING);
    go.send(()).unwrap();
    assert_eq!(t.join(), GuestReturn::ThreadExited(77));
}

/// `sub rsp, 40; mov rbx, rdx; mov rsi, rcx; 1: lock inc qword [rbx];
/// call rsi; jmp 1b`: RCX is the gate, RDX the counter.
const CALLS: [u8; 18] =
    [0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xD3, 0x48, 0x89, 0xCE, 0xF0, 0x48, 0xFF, 0x03, 0xFF, 0xD6, 0xEB, 0xF8];

#[test]
fn a_stop_holds_wherever_it_lands() {
    let at = 0x2500_0060_0000;
    let gate = Box::new(|_| GateResult::Return(0));
    let mut t = Target::start(at, &CALLS, [crate::gate::gate_entry_address(), at + DATA, 0], gate);
    t.wait_counting();
    for i in 0..20_000u32 {
        t.state.suspend();
        t.state.sync().unwrap();
        let n = t.count();
        let c = t.state.capture().unwrap();
        assert!((at..at + 18).contains(&c.rip), "guest registers");
        assert_eq!((c.rbx, c.rsi), (at + DATA, crate::gate::gate_entry_address()));
        if i % 16 == 0 {
            // The same registers again change nothing.
            t.state.change(&c, Context::CONTROL).unwrap();
        }
        assert_eq!(t.count(), n);
        t.state.resume();
        if i % 64 == 0 {
            t.wait_counting();
        }
    }
    t.state.kill(1);
    assert_eq!(t.join(), GuestReturn::ThreadExited(1));
}

/// A thread sent out of a call to code that makes no call answers whatever
/// comes at that moment: nothing it does later would (D1194).
#[test]
fn a_thread_sent_out_of_a_call_answers_at_once() {
    let at = 0x2500_00C0_0000;
    let mut both = CALLS.to_vec();
    both.resize(0x100, 0xCC);
    // `1: lock inc qword [rbx]; jmp 1b`
    both.extend([0xF0, 0x48, 0xFF, 0x03, 0xEB, 0xFA]);
    let args = [crate::gate::gate_entry_address(), at + DATA, 0];
    let mut t = Target::start(at, &both, args, Box::new(|_| GateResult::Return(0)));
    t.wait_counting();
    let mut c = t.state.capture().unwrap();
    // Between `mov rsi, rcx` and the loop's first instruction.
    let calls = at + 10;
    for i in 0..30_000u32 {
        (c.rip, c.rsp) = (at + 0x100, at + STACK + STACK_SIZE - 48);
        t.state.change(&c, Context::CONTROL).unwrap();
        for _ in 0..i % 512 {
            std::hint::spin_loop();
        }
        t.state.suspend();
        t.state.sync().unwrap();
        c.rip = calls;
        t.state.change(&c, Context::CONTROL).unwrap();
        t.state.resume();
        if i % 16 == 0 {
            t.wait_counting();
        }
    }
    t.state.kill(1);
    assert_eq!(t.join(), GuestReturn::ThreadExited(1));
}

#[test]
fn a_nested_callback_stops_and_ends_with_every_level() {
    let at = 0x2500_0070_0000;
    let (code, _) = gate_caller();
    let mut both = code;
    both.resize(0x100, 0xCC);
    both.extend(LOOP);
    let dropped = Arc::new(AtomicBool::new(false));
    struct Held(Arc<AtomicBool>);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let d = dropped.clone();
    let gate = Box::new(move |_| {
        // What a dispatcher holds below a callback is dropped on the way.
        let _held = Held(d.clone());
        match crate::gate::call_nested(at + 0x100, [at + DATA, 0, 0]).unwrap() {
            GuestReturn::ThreadExited(code) => GateResult::ExitThread(code),
            other => panic!("{other:?}"),
        }
    });
    let mut t = Target::start(at, &both, [0; 3], gate);
    t.wait_counting();
    t.state.suspend();
    t.state.sync().unwrap();
    t.assert_stopped();
    let c = t.state.capture().unwrap();
    assert!((at + 0x107..at + 0x10D).contains(&c.rip), "the innermost guest code");
    t.state.kill(5);
    assert_eq!(t.join(), GuestReturn::ThreadExited(5));
    assert!(dropped.load(Ordering::SeqCst));
}

#[test]
fn a_guest_lock_or_wait_node_puts_a_stop_off() {
    let at = 0x2500_0080_0000;
    let counts = TEB + offset_of!(TebBlock, no_stop) as u64;
    let pending = TEB + offset_of!(TebBlock, stop_pending) as u64;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    // `no_kill`: suspended, but ended only when the node is gone.
    t.word(counts).store(1 << 32, Ordering::SeqCst);
    t.state.suspend();
    t.state.sync().unwrap();
    t.assert_stopped();
    t.state.resume();
    t.state.kill(3);
    t.state.sync().unwrap();
    t.wait_counting();
    assert_eq!(t.word(pending).load(Ordering::SeqCst), 1);
    t.word(counts).store(0, Ordering::SeqCst);
    // The guest would enter the gate now; any signal does the same here.
    signal_thread(t.state.tid.load(Ordering::SeqCst)).unwrap();
    assert_eq!(t.join(), GuestReturn::ThreadExited(3));

    // Sent somewhere else, the thread need not come back to give it up
    // (D1218).
    let at = 0x2500_00D0_0000;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    t.word(counts).store(1 << 32, Ordering::SeqCst);
    let mut c = t.state.capture().unwrap();
    (c.rip, c.rsp) = (at + 7, c.rsp - 64);
    t.state.change(&c, Context::CONTROL).unwrap();
    assert_eq!(t.word(counts).load(Ordering::SeqCst), 0);
    t.state.kill(6);
    assert!(matches!(t.state.sync(), Ok(()) | Err(StopError::Gone)));
    assert_eq!(t.join(), GuestReturn::ThreadExited(6));

    let at = 0x2500_0090_0000;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    t.word(counts).store(1, Ordering::SeqCst);
    t.state.suspend();
    let s = t.state.clone();
    let waiter = std::thread::spawn(move || s.sync());
    while t.word(pending).load(Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    t.wait_counting();
    assert!(!waiter.is_finished(), "still inside the lock");
    t.word(counts).store(0, Ordering::SeqCst);
    signal_thread(t.state.tid.load(Ordering::SeqCst)).unwrap();
    assert_eq!(waiter.join().unwrap(), Ok(()));
    t.assert_stopped();
    t.state.kill(4);
    assert_eq!(t.join(), GuestReturn::ThreadExited(4));
}

/// A thread that is to finish its wait and end goes back to that wait,
/// whatever change came before (D1218): the change would skip the end.
#[test]
fn a_kill_that_waits_for_the_guest_drops_a_change() {
    let at = 0x2500_00E0_0000;
    let (gate, inside, go) = held_gate();
    // Without the `add eax, r9d`: R9 is volatile, and only a change that is
    // carried out gives it a value.
    let (mut code, after) = gate_caller();
    let add = after as usize + 9;
    assert_eq!(code[add..add + 3], [0x44, 0x01, 0xC8]);
    code[add..add + 3].copy_from_slice(&[0x0F, 0x1F, 0x00]);
    let mut t = Target::start(at, &code, [0; 3], gate);
    inside.recv().unwrap();
    t.word(TEB + offset_of!(TebBlock, no_stop) as u64).store(1 << 32, Ordering::SeqCst);
    let mut c = t.state.capture().unwrap();
    (c.rip, c.rbx) = (at, 0x300);
    t.state.change(&c, Context::CONTROL | Context::INTEGER).unwrap();
    t.state.kill(6);
    t.state.sync().unwrap();
    go.send(()).unwrap();
    // This code does not enter the gate to end, as ntdll's does.
    assert_eq!(t.join(), GuestReturn::Returned(0x10 + 0x2222 + 0x2222));
    assert_eq!(t.word(TEB + offset_of!(TebBlock, stop_pending) as u64).load(Ordering::SeqCst), 1);
}

#[test]
fn a_process_exit_parks_a_suspended_thread() {
    let at = 0x2500_00A0_0000;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    t.state.suspend();
    t.state.sync().unwrap();
    t.state.request();
    assert!(wait_for(&t.state, PARKED));
    assert_eq!(t.state.capture(), Err(StopError::Gone));
    // It never ends: its memory stays mapped.
    std::mem::forget(t.thread.take());
    std::mem::forget(t);
}

#[test]
fn a_thread_that_has_not_reached_its_start() {
    let at = 0x2500_00B0_0000;
    crate::mm::tests::claim();
    install_handler().unwrap();
    let state = Arc::new(ParkState::default());
    let s = state.clone();
    let ((tx, rx), (go_tx, go_rx)) = (channel(), channel::<()>());
    let thread = std::thread::spawn(move || {
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let _park = register(s.clone());
        tx.send(()).unwrap();
        go_rx.recv().unwrap();
        s.set_start(&Context { context_flags: Context::ALL, rcx: 1, rip: at, ..Context::default() });
        tx.send(()).unwrap();
        go_rx.recv().unwrap();
        // The changed registers come back for the caller to place.
        match enter_start(at, at + 0x1000, [0; 3]).unwrap() {
            StartReturn::Changed(c, flags) => (c.rcx, flags),
            other => panic!("{other:?}"),
        }
    });
    rx.recv().unwrap();
    assert_eq!(state.capture(), Err(StopError::Refused), "no registers yet");
    assert_eq!(state.change(&Context::default(), Context::INTEGER), Err(StopError::Refused));
    go_tx.send(()).unwrap();
    rx.recv().unwrap();
    let mut c = state.capture().unwrap();
    assert_eq!((c.rcx, c.rip), (1, at));
    c.rcx = 9;
    state.change(&c, Context::INTEGER).unwrap();
    assert_eq!(state.capture().unwrap().rcx, 9);
    go_tx.send(()).unwrap();
    assert_eq!(thread.join().unwrap(), (9, Context::INTEGER));
}

/// A debug event's hold and the program's suspension (D1326) are apart: the
/// thread runs once neither is left.
#[test]
fn a_held_thread_runs_when_neither_a_hold_nor_a_suspension_is_left() {
    let at = 0x2500_00F0_0000;
    let mut t = Target::start(at, &LOOP, [at + DATA, 0, 0], no_gate());
    t.wait_counting();
    assert!(t.state.hold());
    t.state.sync().unwrap();
    assert_eq!(t.state.state(), STOPPED);
    // What a debugger does with a held thread.
    let mut c = t.state.capture().unwrap();
    c.rbx = 0x2222;
    t.state.change(&c, Context::INTEGER).unwrap();
    t.state.suspend();
    t.state.sync().unwrap();
    t.state.resume();
    t.assert_stopped();
    t.state.suspend();
    t.state.sync().unwrap();
    t.state.release();
    t.assert_stopped();
    t.state.resume();
    t.wait_counting();
    // An end does not wait for the event.
    assert!(t.state.hold());
    t.state.sync().unwrap();
    assert_eq!(t.state.capture().unwrap().rbx, 0x2222);
    t.state.kill(8);
    assert_eq!(t.join(), GuestReturn::ThreadExited(8));
}

/// There is nobody to wait for yet; the hold stays until it is released.
#[test]
fn a_hold_before_the_thread_is_there_is_not_waited_for() {
    let s = ParkState::default();
    assert!(!s.hold());
    assert_eq!(s.request.load(Ordering::SeqCst), HOLD);
    s.release();
    assert_eq!(s.request.load(Ordering::SeqCst), 0);
}

#[test]
fn a_reply_put_off_sleeps_until_the_thread_is_resumed_or_ended() {
    ParkState::default().sleep_while_suspended();
    for end in [ParkState::resume as fn(&ParkState), |s| s.kill(1), ParkState::request] {
        let s = Arc::new(ParkState::default());
        s.suspend_self();
        let s2 = s.clone();
        let sleeper = std::thread::spawn(move || s2.sleep_while_suspended());
        std::thread::sleep(Duration::from_millis(5));
        assert!(!sleeper.is_finished());
        end(&s);
        sleeper.join().unwrap();
    }
}
