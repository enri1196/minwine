//! Stopping, reading and changing a thread that runs 32-bit code (D1190).

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nt_types::abi::{Context, Context32, TebBlock};

use super::*;
use crate::entry::{GuestReturn, StartReturn};
use crate::gate::{GateResult, install};
use crate::mm::{HostStack, Prot, map_fixed_noreplace, protect, unmap};
use crate::park::{ParkState, STOPPED, StopError, install_handler, register};

const DATA: u32 = 0x1000;
const TEB64: u32 = 0x2000;
const TEB32: u32 = 0x4000;
const LOW: u64 = 0x6000;
const STACK: u32 = 0x1_0000;
const STACK_SIZE: u32 = 0x1_0000;

const CONTROL: u32 = Context::X86 | Context32::CONTROL;
const INTEGER: u32 = Context::X86 | Context32::INTEGER;
const EXTENDED: u32 = Context::X86 | Context32::EXTENDED_REGISTERS;
const FLOATING: u32 = Context::X86 | Context32::FLOATING_POINT;

type Gate = Box<dyn Fn(u64) -> GateResult + Send>;

/// One 32-bit guest thread, as `crate::park::tests::Target` is a 64-bit one:
/// code at `at` called with the address of its data page.
struct Target {
    at: u32,
    state: Arc<ParkState>,
    thread: Option<JoinHandle<Option<GuestReturn>>>,
}

impl Target {
    /// `None` on a host that cannot run 32-bit code. With `start` the
    /// thread enters through [`enter_start32`] at EIP `at`, its data page in
    /// EBX, once `start` has a message.
    fn new(at: u32, code: &[u8], gate: Gate, start: Option<Receiver<()>>) -> Option<Target> {
        super::tests::page()?;
        install_handler().unwrap();
        map_fixed_noreplace(at.into(), LOW, Prot::RW).unwrap();
        map_fixed_noreplace((at + STACK).into(), STACK_SIZE.into(), Prot::RW).unwrap();
        super::tests::put(at, code);
        super::tests::put(at + TEB32 + 0x18, &(at + TEB32).to_le_bytes());
        protect(at.into(), 0x1000, Prot::RX).unwrap();
        let state = Arc::new(ParkState::default());
        let (s, (tx, rx)) = (state.clone(), channel());
        let thread = std::thread::spawn(move || {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            let host_fs = host_fs_base().unwrap();
            super::tests::put(at + TEB64 + 0x1938, &host_fs.to_le_bytes());
            let ldt = LdtEntry::new(at + TEB32, 0x2000).unwrap();
            ldt.use_on_this_thread();
            let host = HostStack::new(256 * 1024).unwrap();
            let _gate = install(&host, Rc::new(gate));
            crate::thread::set_gs_base((at + TEB64).into()).unwrap();
            let _park = register(s.clone());
            let top = at + STACK + STACK_SIZE;
            let r = match start {
                None => {
                    tx.send(()).unwrap();
                    Some(enter_guest32(at, top, &[at + DATA]).unwrap())
                }
                Some(go) => {
                    let c = Context {
                        context_flags: Context::X86 | Context32::ALL,
                        mx_csr: Context::DEFAULT_MXCSR,
                        rip: at.into(),
                        rbx: (at + DATA).into(),
                        rsp: (top - 0x100).into(),
                        ..Context::default()
                    };
                    s.set_start(&c);
                    tx.send(()).unwrap();
                    go.recv().unwrap();
                    match enter_start32(&c).unwrap() {
                        StartReturn::Ended(r) => Some(r),
                        StartReturn::Changed(change, flags) => {
                            let mut c = c;
                            c.copy_parts(&change, flags);
                            match enter_start32(&c).unwrap() {
                                StartReturn::Ended(r) => Some(r),
                                StartReturn::Changed(..) => None,
                            }
                        }
                    }
                }
            };
            assert_eq!(host_fs_base().unwrap(), host_fs, "the host's FS base is back");
            crate::thread::set_gs_base(0).unwrap();
            r
        });
        rx.recv().unwrap();
        Some(Target { at, state, thread: Some(thread) })
    }

    fn start(at: u32, code: &[u8], gate: Gate) -> Option<Target> {
        Target::new(at, code, gate, None)
    }

    fn word(&self, offset: u32) -> &AtomicU64 {
        // SAFETY: the target's data or TEB pages, mapped until `drop`, and
        // only accessed atomically by both sides.
        unsafe { &*(u64::from(self.at + offset) as *const AtomicU64) }
    }

    fn count(&self) -> u32 {
        self.word(DATA).load(Ordering::SeqCst) as u32
    }

    fn sum(&self) -> u32 {
        (self.word(DATA).load(Ordering::SeqCst) >> 32) as u32
    }

    fn wait_counting(&self) {
        let (from, t) = (self.count(), Instant::now());
        while self.count().wrapping_sub(from) < 10 {
            assert!(t.elapsed() < Duration::from_secs(10), "the 32-bit thread runs");
        }
    }

    fn join(&mut self) -> GuestReturn {
        self.thread.take().unwrap().join().unwrap().expect("one change")
    }

    fn at(&self, offset: u32) -> u64 {
        u64::from(self.at + offset)
    }

    fn top(&self) -> u64 {
        self.at(STACK + STACK_SIZE)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        if self.thread.is_some() {
            // A failed assertion: the thread still uses its memory.
            return;
        }
        unmap(self.at.into(), LOW).unwrap();
        unmap(self.at(STACK), STACK_SIZE.into()).unwrap();
    }
}

fn no_gate() -> Gate {
    Box::new(|_| GateResult::Return(0))
}

/// `mov ebx, 0x1111; mov ecx, [esp+4]; 1: lock inc dword [ecx]; jmp 1b;
/// mov eax, ebx; ret`: the loop spans offsets 9 to 14, and its way out is at
/// 14.
const LOOP: [u8; 17] = [0xBB, 0x11, 0x11, 0, 0, 0x8B, 0x4C, 0x24, 0x04, 0xF0, 0xFF, 0x01, 0xEB, 0xFB, 0x89, 0xD8, 0xC3];
const LOOP_OUT: u32 = 14;

#[test]
fn a_32_bit_thread_stops_where_it_is_and_goes_on_changed() {
    let at = 0x6200_0000;
    let Some(mut t) = Target::start(at, &LOOP, no_gate()) else { return };
    t.wait_counting();
    t.state.suspend();
    t.state.sync().unwrap();
    assert_eq!(t.state.state(), STOPPED);
    let n = t.count();
    let mut c = t.state.capture().unwrap();
    assert_eq!(c.context_flags, Context::X86 | Context32::ALL);
    assert!((t.at(9)..t.at(LOOP_OUT)).contains(&c.rip), "in the loop: {:#x}", c.rip);
    assert_eq!((c.rbx, c.rcx), (0x1111, t.at(DATA)));
    assert_eq!((c.seg_cs, c.seg_ss, c.seg_fs), (0x23, 0x2B, 0x53));
    assert!((t.at(STACK)..t.top()).contains(&c.rsp));
    std::thread::sleep(Duration::from_millis(5));
    assert_eq!(t.count(), n, "no 32-bit instruction runs");
    // Only the flagged parts change, and EBP is one of the control ones.
    (c.rip, c.rbx, c.rbp) = (t.at(LOOP_OUT), 0x2222, 0x77);
    t.state.change(&c, CONTROL).unwrap();
    assert_eq!(t.state.capture().map(|c| (c.rip, c.rbx, c.rbp)), Ok((t.at(LOOP_OUT), 0x1111, 0x77)));
    c.rbx = 0x3333;
    t.state.change(&c, INTEGER).unwrap();
    t.state.resume();
    assert_eq!(t.join(), GuestReturn::Returned(0x3333));
}

#[test]
fn a_running_32_bit_thread_answers_and_takes_floating_point_state() {
    let at = 0x6210_0000;
    let Some(mut t) = Target::start(at, &LOOP, no_gate()) else { return };
    t.wait_counting();
    let mut c = t.state.capture().unwrap();
    assert!((t.at(9)..t.at(LOOP_OUT)).contains(&c.rip));
    // Reserved MXCSR bits are masked; the x87 half and the SSE half are two
    // parts.
    c.flt_save.mx_csr = u32::MAX;
    c.set_xmm(3, 0x55);
    t.state.change(&c, EXTENDED).unwrap();
    t.wait_counting();
    let got = t.state.capture().unwrap();
    assert_eq!((got.mx_csr & 0x1F80, got.xmm(3)), (0x1F80, 0x55));
    c.flt_save.control_word = 0x37F;
    c.set_xmm(3, 0x66);
    t.state.change(&c, FLOATING).unwrap();
    let got = t.state.capture().unwrap();
    assert_eq!((got.flt_save.control_word, got.xmm(3)), (0x37F, 0x55));
    c.rip = t.at(LOOP_OUT);
    t.state.change(&c, CONTROL).unwrap();
    assert_eq!(t.join(), GuestReturn::Returned(0x1111));
}

/// `push ebx; push esi; mov ebx, 0x2222; mov esi, 0x3333; fld1; movd xmm6,
/// ebx; mov ecx, 7; call [PAGE]`, then `eax + ebx + xmm6 + st0` is returned.
/// The call returns to the offset given back.
fn gate_caller() -> (Vec<u8>, u32) {
    let mut c = vec![0x53, 0x56, 0xBB, 0x22, 0x22, 0, 0, 0xBE, 0x33, 0x33, 0, 0, 0xD9, 0xE8];
    c.extend([0x66, 0x0F, 0x6E, 0xF3, 0xB9, 7, 0, 0, 0, 0xFF, 0x15]);
    c.extend(super::tests::PAGE.to_le_bytes());
    let after = c.len() as u32;
    c.extend([0x01, 0xD8, 0x66, 0x0F, 0x7E, 0xF2, 0x01, 0xD0]);
    c.extend([0x83, 0xEC, 0x04, 0xDB, 0x1C, 0x24, 0x5A, 0x01, 0xD0, 0x5E, 0x5B, 0xC3]);
    (c, after)
}

/// A gate whose dispatcher says it is there and waits to be let go.
fn held_gate() -> (Gate, Receiver<()>, Sender<()>) {
    let ((in_tx, in_rx), (go_tx, go_rx)) = (channel(), channel::<()>());
    let gate = Box::new(move |call| {
        assert_eq!(call, 7);
        in_tx.send(()).unwrap();
        go_rx.recv().unwrap();
        GateResult::Return(0x10)
    });
    (gate, in_rx, go_tx)
}

#[test]
fn a_call_reports_its_registers_and_leaves_with_the_changed_ones() {
    let at = 0x6220_0000;
    let (code, after) = gate_caller();
    let (gate, inside, go) = held_gate();
    let Some(mut t) = Target::start(at, &code, gate) else { return };
    inside.recv().unwrap();
    t.state.suspend();
    t.state.sync().unwrap();
    let mut c = t.state.capture().unwrap();
    assert_eq!((c.rip, c.rbx, c.rsi), (t.at(after), 0x2222, 0x3333));
    assert_eq!((c.rax, c.rcx, c.rdx, c.xmm(6), c.xmm(0)), (0, 0, 0, 0x2222, 0));
    // The argument, the return address and two registers are on the stack.
    assert_eq!(c.rsp, t.top() - 16 - 4 - 8, "as after the call");
    assert_eq!(c.context_flags, Context::X86 | Context32::ALL | Context::SERVICE_ACTIVE);
    assert_eq!((c.flt_save.control_word, c.flt_save.tag_word), (Context::DEFAULT_FPU_CW, 0x80), "one x87 register");
    assert_eq!(c.flt_save.float_registers[0].to_u128() & ((1 << 80) - 1), 0x3FFF_8000_0000_0000_0000, "1.0");
    assert_eq!(c.mx_csr, Context::DEFAULT_MXCSR);
    // Changes are kept until the call returns, part by part, and read back
    // meanwhile. EAX is the call's result, and the x87 and SSE state stay the
    // call's (D1251).
    c.set_xmm(6, 0x4000);
    t.state.change(&c, EXTENDED).unwrap();
    assert_eq!(t.state.capture().unwrap().xmm(6), 0x4000);
    c.flt_save.float_registers[0].low |= 1 << 62; // 1.5, which FISTP rounds to 2
    t.state.change(&c, FLOATING).unwrap();
    go.send(()).unwrap();
    let begun = Instant::now();
    while t.state.state() != STOPPED {
        assert!(begun.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert_eq!(t.state.capture().map(|c| (c.rip, c.rbx, c.xmm(6))), Ok((t.at(after), 0x2222, 0x4000)));
    t.state.resume();
    assert_eq!(t.join(), GuestReturn::Returned(0x10 + 0x2222 + 0x2222 + 1));

    // EAX is the call's result at another address (past the `add eax, ebx`)
    // too.
    for (at, skip, sum) in [(0x6230_0000, 0, 0x10 + 0x300), (0x62B0_0000, 2, 0x10)] {
        let (gate, inside, go) = held_gate();
        let Some(mut t) = Target::start(at, &gate_caller().0, gate) else { return };
        inside.recv().unwrap();
        let mut c = t.state.capture().unwrap();
        (c.rax, c.rbx, c.rip) = (5, 0x300, c.rip + skip);
        t.state.change(&c, INTEGER | CONTROL).unwrap();
        go.send(()).unwrap();
        assert_eq!(t.join(), GuestReturn::Returned(sum + 0x2222 + 1));
    }
}

#[test]
fn a_32_bit_thread_ends_in_code_and_in_a_call() {
    let at = 0x6240_0000;
    let Some(mut t) = Target::start(at, &LOOP, no_gate()) else { return };
    t.wait_counting();
    t.state.kill(5);
    t.state.sync().unwrap();
    assert_eq!(t.join(), GuestReturn::ThreadExited(5));
    let (gate, inside, go) = held_gate();
    let Some(mut t) = Target::start(0x6250_0000, &gate_caller().0, gate) else { return };
    inside.recv().unwrap();
    // A change that waits does not bring an ended thread back.
    let c = t.state.capture().unwrap();
    t.state.change(&c, CONTROL).unwrap();
    t.state.kill(6);
    t.state.sync().unwrap();
    go.send(()).unwrap();
    assert_eq!(t.join(), GuestReturn::ThreadExited(6));

    // Nor when the thread is to finish a wait first: it goes back to it, and
    // ends there, which this code does not do (D1218).
    let (gate, inside, go) = held_gate();
    let Some(mut t) = Target::start(0x62C0_0000, &gate_caller().0, gate) else { return };
    inside.recv().unwrap();
    t.word(TEB32 + TebBlock::NO_STOP_32 as u32).store(1 << 32, Ordering::SeqCst);
    let mut c = t.state.capture().unwrap();
    (c.rip, c.rbx) = (t.at(0), 0x300);
    t.state.change(&c, CONTROL | INTEGER).unwrap();
    t.state.kill(6);
    t.state.sync().unwrap();
    go.send(()).unwrap();
    assert_eq!(t.join(), GuestReturn::Returned(0x10 + 0x2222 + 0x2222 + 1));
    assert_eq!(t.word(TEB32 + TebBlock::STOP_PENDING_32 as u32).load(Ordering::SeqCst) as u32, 1);
}

/// `mov ebx, [esp+4]; mov esi, [PAGE]; 1: lock inc dword [ebx]; mov ecx, 4000;
/// 2: dec ecx; jnz 2b; call esi; jmp 1b`, and at 0x80 `lock add [ebx+4], edi; jmp 1b`:
/// EDI, which a change of a thread in a call gives it (D1251).
fn calls() -> Vec<u8> {
    let mut c = vec![0x8B, 0x5C, 0x24, 0x04, 0x8B, 0x35];
    c.extend(super::tests::PAGE.to_le_bytes());
    c.extend([0xF0, 0xFF, 0x03, 0xB9, 0xA0, 0x0F, 0, 0, 0x49, 0x75, 0xFD, 0xFF, 0xD6, 0xEB, 0xF1]);
    c.resize(0x80, 0xCC);
    c.extend([0xF0, 0x01, 0x7B, 0x04, 0xEB, 0x84]);
    c
}

/// Let the thread run for a while that differs with `i`, so that the signals
/// land everywhere in its loop and in the gate.
fn run_on(i: u32) {
    for _ in 0..i.wrapping_mul(7919) % 400 {
        std::hint::spin_loop();
    }
}

/// In the loop of [`calls`] or on the 32-bit half of the transition page,
/// never in the gate. The
/// delay is longer than a signal takes, so that not every request is seen
/// first at the end of a call.
fn in_calls(t: &Target, c: &Context) -> bool {
    let entry = u64::from(super::tests::PAGE + ENTRY32_OFFSET);
    (t.at(0)..t.at(25)).contains(&c.rip) || (t.at(0x80)..t.at(0x86)).contains(&c.rip) || c.rip == entry
}

#[test]
fn a_stop_of_a_32_bit_thread_holds_wherever_it_lands() {
    let Some(mut t) = Target::start(0x6260_0000, &calls(), no_gate()) else { return };
    t.wait_counting();
    let mut seen = [0u32; 3];
    for i in 0..20_000u32 {
        run_on(i);
        t.state.suspend();
        t.state.sync().unwrap();
        let n = t.count();
        let c = t.state.capture().unwrap();
        assert!(in_calls(&t, &c), "32-bit registers: {:#x}", c.rip);
        assert_eq!((c.rbx, c.rsi & 0xFFFF_0000), (t.at(DATA), super::tests::PAGE.into()));
        seen[match c.rip.wrapping_sub(t.at(0)) {
            23 => 1,
            0..25 => 0,
            _ => 2,
        }] += 1;
        if i % 16 == 0 {
            // The same registers again change nothing.
            t.state.change(&c, CONTROL).unwrap();
        }
        assert_eq!(t.count(), n);
        t.state.resume();
        if i % 64 == 0 {
            t.wait_counting();
        }
    }
    eprintln!("stopped in the loop {}, in a call or right after it {}, on the page {}", seen[0], seen[1], seen[2]);
    assert!(seen[0] != 0 && seen[1] != 0, "both kinds of stop");
    t.state.kill(1);
    assert_eq!(t.join(), GuestReturn::ThreadExited(1));
}

#[test]
fn a_changed_eip_takes_effect_exactly_once() {
    let Some(mut t) = Target::start(0x6270_0000, &calls(), no_gate()) else { return };
    t.wait_counting();
    // ESP in the loop: below the argument and the return address.
    let esp = t.top() - 16 - 4;
    for i in 0..20_000u32 {
        // Stopped, or running on between the two requests.
        let stop = i % 3 != 0;
        run_on(i);
        if stop {
            t.state.suspend();
            t.state.sync().unwrap();
        }
        let mut c = t.state.capture().unwrap();
        assert!(in_calls(&t, &c));
        // The same change twice is one jump: nothing ran between them.
        (c.rip, c.rsp, c.rdi) = (t.at(0x80), esp, 1);
        let twice = stop && i % 2 == 0;
        for _ in 0..1 + u32::from(twice) {
            t.state.change(&c, CONTROL | INTEGER).unwrap();
        }
        if stop {
            let c = t.state.capture().unwrap();
            assert_eq!((c.rip, c.rsp, c.rdi), (t.at(0x80), esp, 1), "it reads back");
            assert_eq!(t.sum(), i);
            t.state.resume();
        }
        let begun = Instant::now();
        while t.sum() == i {
            assert!(begun.elapsed() < Duration::from_secs(10), "change {i} was lost");
            std::hint::spin_loop();
        }
        assert_eq!(t.sum(), i + 1);
    }
    t.state.kill(1);
    assert_eq!(t.join(), GuestReturn::ThreadExited(1));
}

#[test]
fn a_change_waits_for_the_end_of_a_guest_lock() {
    let Some(mut t) = Target::start(0x6280_0000, &calls(), no_gate()) else { return };
    t.wait_counting();
    let counts = TEB32 + TebBlock::NO_STOP_32 as u32;
    t.word(counts).store(1, Ordering::SeqCst);
    let mut c = t.state.capture().unwrap();
    (c.rip, c.rsp, c.rdi) = (t.at(0x80), t.top() - 16 - 4, 1);
    let s = t.state.clone();
    let changer = std::thread::spawn(move || s.change(&c, CONTROL | INTEGER));
    let pending = TEB32 + TebBlock::STOP_PENDING_32 as u32;
    while t.word(pending).load(Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    // It makes gate calls, as a waiter for a lock does, and none takes it.
    t.wait_counting();
    std::thread::sleep(Duration::from_millis(5));
    assert!(!changer.is_finished());
    assert_eq!(t.sum(), 0);
    t.word(counts).store(0, Ordering::SeqCst);
    assert_eq!(changer.join().unwrap(), Ok(()));
    t.wait_counting();
    assert_eq!(t.sum(), 1);
    // A wait it is taken out of no longer keeps it from ending.
    t.word(counts).store(1 << 32, Ordering::SeqCst);
    let begun = Instant::now();
    while t.word(counts).load(Ordering::SeqCst) != 0 {
        assert!(begun.elapsed() < Duration::from_secs(10));
        t.state.change(&c, CONTROL).unwrap();
    }
    t.state.kill(2);
    assert_eq!(t.join(), GuestReturn::ThreadExited(2));
}

#[test]
fn a_32_bit_start_takes_its_registers_and_a_change_of_them() {
    // `mov eax, ebx; add eax, edx; mov ecx, 7; call [PAGE]`, whose gate ends
    // the thread with EBX + EDX.
    let mut code = vec![0x8D, 0x0C, 0x13, 0xFF, 0x15]; // lea ecx, [ebx+edx]
    code.extend(super::tests::PAGE.to_le_bytes());
    for (at, change) in [(0x6290_0000u32, false), (0x62A0_0000, true)] {
        let gate = Box::new(|call| GateResult::ExitThread(call as u32));
        let (go, wait) = channel();
        let Some(mut t) = Target::new(at, &code, gate, Some(wait)) else { return };
        let mut c = t.state.capture().unwrap();
        assert_eq!((c.rip, c.rbx), (t.at(0), t.at(DATA)));
        if change {
            c.rdx = 9;
            t.state.change(&c, INTEGER).unwrap();
            assert_eq!(t.state.capture().unwrap().rdx, 9);
        }
        go.send(()).unwrap();
        assert_eq!(t.join(), GuestReturn::ThreadExited(at + DATA + if change { 9 } else { 0 }));
        assert_eq!(t.state.capture(), Err(StopError::Gone));
    }
}
