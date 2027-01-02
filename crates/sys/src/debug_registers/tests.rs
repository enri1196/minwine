use std::rc::Rc;
use std::sync::Arc;

use core::mem::offset_of;

use nt_types::abi::TebBlock;

use std::os::fd::AsRawFd;

use super::*;
use crate::entry::{GuestReturn, enter_guest};
use crate::gate::GateResult;
use crate::guest_copy::GuestAccess;
use crate::mm::{HostStack, Prot, map_fixed_noreplace, protect, unmap};
use crate::park::ParkState;

/// `Dr7` of slot `n` alone: enabled, of type `kind` and length code `len`.
fn control(n: usize, kind: u64, len: u64) -> u64 {
    1 << (2 * n) | kind << (16 + 4 * n) | len << (18 + 4 * n)
}

const BYTE: u64 = 0;
const WORD: u64 = 1;
const QUAD: u64 = 2;
const DWORD: u64 = 3;

/// Registers with `address` in slot `n`.
fn one(n: usize, address: u64, kind: u64, len: u64) -> [u64; 6] {
    let mut dr = [0; 6];
    dr[n] = address;
    dr[DR7] = control(n, kind, len);
    dr
}

/// False on a host that gives this user no hardware breakpoint: nothing but the
/// registers' values can be tested there.
fn host_has_breakpoints() -> bool {
    let probe = DebugRegisters::default().set(one(0, 0x1000, 0, BYTE));
    if let Err(e) = &probe {
        eprintln!("skipped: {:?}", e.report());
    }
    probe.is_ok()
}

#[test]
fn a_slot_is_read_as_the_processor_reads_it() {
    let at = 0x1_2345_6787;
    for n in 0..4 {
        let of = |kind, len| Watch::of(&one(n, at, kind, len), n);
        let data = |kind, address, len| Some(Watch { kind, address, len });
        for (len, address, bytes) in [(BYTE, at, 1), (WORD, at - 1, 2), (DWORD, at - 3, 4), (QUAD, at - 7, 8)] {
            assert_eq!(of(1, len), data(WRITE, address, bytes), "slot {n}");
            assert_eq!(of(3, len), data(READ_WRITE, address, bytes), "slot {n}");
            assert_eq!(of(2, len), None, "an I/O port");
            assert_eq!(of(0, len), data(EXECUTE, at, 8), "the instruction is where it is");
        }
        // Either enable bit enables it, and no other slot's does.
        let mut dr = one(n, at, 0, BYTE);
        dr[DR7] = 2 << (2 * n);
        assert!(Watch::of(&dr, n).is_some(), "the global bit");
        dr[DR7] = 0xFF & !(3 << (2 * n));
        assert_eq!(Watch::of(&dr, n), None, "slot {n} is off");
    }
}

#[test]
fn an_address_no_program_has_anything_at_is_not_watched() {
    for at in [0xFFFF_F800_0000_0000, 0xFFFF_8000_0000_0000, 0x0000_8000_0000_0000, USER_END, u64::MAX] {
        for kind in [0, 1, 3] {
            assert_eq!(Watch::of(&one(0, at, kind, BYTE), 0), None, "{at:#x}");
        }
    }
    assert!(Watch::of(&one(0, 0, 0, BYTE), 0).is_some(), "NULL is an address like others");
}

#[test]
fn one_hit_tells_which_slots_it_met() {
    let w = |kind, address, len| Watch { kind, address, len };
    assert!(w(WRITE, 0x10, 4).meets(&w(WRITE, 0x10, 4)));
    assert!(w(WRITE, 0x14, 1).meets(&w(READ_WRITE, 0x10, 8)));
    assert!(!w(READ_WRITE, 0x10, 4).meets(&w(WRITE, 0x10, 4)), "it may have been a read");
    assert!(!w(WRITE, 0x10, 8).meets(&w(WRITE, 0x10, 4)), "it may have been the other half");
    assert!(w(EXECUTE, 0x10, 8).meets(&w(EXECUTE, 0x10, 8)));
    assert!(!w(EXECUTE, 0x10, 8).meets(&w(READ_WRITE, 0x10, 8)));
}

#[test]
fn values_without_a_breakpoint_need_no_host() {
    let d = DebugRegisters::default();
    assert_eq!(d.get(), [0; 6]);
    // Addresses without an enable bit, an I/O breakpoint, a kernel address.
    for dr in [[1, 2, 3, 4, 0xF, 0], one(1, 0x60, 2, BYTE), one(2, 0xFFFF_F800_0000_0000, 1, QUAD)] {
        d.set(dr).unwrap();
        assert_eq!(d.get(), dr);
    }
    // Nothing is hit that is not watched.
    assert_eq!(d.hit(2, 0xFFFF_F800_0000_0000), None);
    assert_eq!(d.hit(0, 0), None);
    assert_eq!(d.hit(4, 0), None);
    assert_eq!(d.hit(u64::MAX, 0), None);
}

#[test]
fn a_hit_and_a_step_say_what_dr6_is() {
    if !host_has_breakpoints() {
        return;
    }
    let d = DebugRegisters::default();
    assert_eq!(d.stepped(), SINGLE_STEP);
    assert_eq!(d.get(), [0; 6], "a thread that only steps has no debug registers");
    let mut dr = one(0, 0x1000, 1, DWORD);
    dr[3] = 0x1003;
    dr[DR7] |= control(3, 3, BYTE);
    d.set(dr).unwrap();
    assert_eq!(d.hit(0, 0x1000), Some(1));
    assert_eq!(d.get()[DR6], 1);
    assert_eq!(d.hit(3, 0x1003), Some(8), "a read does not meet slot 0");
    assert_eq!(d.hit(0, 0x1004), None, "the slot watches something else by now");
    assert_eq!(d.get()[DR6], 8);
    assert_eq!(d.stepped(), SINGLE_STEP);
    assert_eq!(d.get()[DR6], SINGLE_STEP);
}

fn is_open(fd: i32) -> bool {
    // SAFETY: `F_GETFD` only asks; any number will do.
    unsafe { libc::fcntl(fd, libc::F_GETFD) != -1 }
}

#[test]
fn a_breakpoint_lives_as_long_as_its_slot_and_its_thread() {
    if !host_has_breakpoints() {
        return;
    }
    let d = DebugRegisters::default();
    d.set(one(0, 0x1000, 1, BYTE)).unwrap();
    assert!(d.events().is_empty(), "no thread yet");
    d.attach(crate::thread::gettid(), None).unwrap();
    let first = d.events();
    assert_eq!(first.len(), 1);
    // Another slot leaves the first one's alone.
    let mut two = one(0, 0x1000, 1, BYTE);
    two[2] = 0x2000;
    two[DR7] |= control(2, 0, BYTE);
    d.set(two).unwrap();
    let both = d.events();
    assert_eq!((both.len(), both[0]), (2, first[0]));
    d.set([0; 6]).unwrap();
    assert!(d.events().is_empty());
    d.set(two).unwrap();
    let last = d.events();
    d.detach();
    // No other test's descriptor may have taken a number in the meantime, so
    // only what these registers say of themselves is certain.
    assert!(d.events().is_empty() && last.len() == 2);
    assert!(matches!(d.set(one(0, 0x1000, 1, BYTE)), Err(SetError::Gone)));
    assert_eq!(SetError::Gone.report(), (NtStatus::THREAD_IS_TERMINATING, None));
}

#[test]
fn a_refusal_leaves_the_registers_as_they_were() {
    if !host_has_breakpoints() {
        return;
    }
    let tid = crate::thread::gettid();
    let d = DebugRegisters::default();
    let old = one(1, 0x1000, 1, BYTE);
    d.set(old).unwrap();
    d.attach(tid, None).unwrap();
    // Somebody else has the other three.
    let other = Watch { kind: WRITE, address: 0x3000, len: 1 };
    let taken = [0, 1, 2].map(|n| other.open(0, n, 0).unwrap());
    assert!(taken.iter().all(|fd| is_open(fd.as_raw_fd())));
    let mut more = one(1, 0x2000, 0, BYTE);
    more[0] = 0x5000;
    more[DR7] |= control(0, 1, BYTE);
    let refused = d.set(more).unwrap_err();
    assert!(matches!(&refused, SetError::Host(e) if e.raw_os_error() == Some(libc::ENOSPC)));
    let (status, why) = refused.report();
    assert_eq!(status, NtStatus::NOT_SUPPORTED);
    assert!(why.unwrap().contains("something else on the host"));
    assert_eq!(d.get(), old);
    assert_eq!(d.events().len(), 1, "and its breakpoint is back");
    drop(taken);
    d.set(more).unwrap();
    assert_eq!(d.events().len(), 2);
}

#[test]
fn a_refusal_names_its_cause() {
    let line = |e| SetError::Host(io::Error::from_raw_os_error(e)).report();
    for (e, says) in
        [(libc::EACCES, "perf_event_paranoid"), (libc::EPERM, "perf_event_paranoid"), (libc::ENOSYS, "seccomp")]
    {
        let (status, why) = line(e);
        assert_eq!(status, NtStatus::NOT_SUPPORTED);
        assert!(why.unwrap().contains(says), "{e}");
    }
}

// ------------------------------------------------------------- in guest code

const DATA: u64 = 0x1000;
const TEB: u64 = 0x2000;
const DISPATCHER: u64 = 0x4000;
const STACK: u64 = 0x1_0000;
const STACK_SIZE: u64 = 0x1_0000;

/// The word the guest code writes.
const WATCHED: u64 = DATA + 0x100;
/// What the guest code returns if nothing stops it.
const DONE: GuestReturn = GuestReturn::Returned(0x77);

/// Guest code, called with the data page in RCX, and the offsets of its
/// `nop` and of the instructions after the write and after the read.
const CODE: [u8; 27] = [
    0x48, 0x89, 0x21, // mov [rcx], rsp
    0x90, // nop
    0x89, 0x81, 0x00, 0x01, 0x00, 0x00, // mov [rcx + 0x100], eax
    0x8B, 0x81, 0x00, 0x01, 0x00, 0x00, // mov eax, [rcx + 0x100]
    0xB8, 0x77, 0x00, 0x00, 0x00, // mov eax, 0x77
    0xC3, // ret
    0x90, 0x90, 0x90, 0x90, 0x90,
];
const NOP: u64 = 3;
const WRITTEN: u64 = 10;
const READ: u64 = 16;

/// The exception dispatcher at [`DISPATCHER`]: it ends the guest call with
/// `ExceptionAddress << 32`, the `CONTEXT`'s RF, and its `Dr6`; 0xBAD below the
/// address for another exception than `STATUS_SINGLE_STEP`.
fn dispatcher(data: u64) -> Vec<u8> {
    let mut c = vec![
        0x48, 0x8B, 0x84, 0x24, 0x00, 0x05, 0x00, 0x00, // mov rax, [rsp + 0x500] (ExceptionAddress)
        0x48, 0xC1, 0xE0, 0x20, // shl rax, 32
        0x8B, 0x4C, 0x24, 0x68, // mov ecx, [rsp + 0x68] (Dr6)
        0x8B, 0x54, 0x24, 0x44, // mov edx, [rsp + 0x44] (EFlags)
        0x81, 0xE2, 0x00, 0x00, 0x01, 0x00, // and edx, 0x10000
        0x09, 0xD1, // or ecx, edx
        0x48, 0x09, 0xC8, // or rax, rcx
        0x8B, 0x8C, 0x24, 0xF0, 0x04, 0x00, 0x00, // mov ecx, [rsp + 0x4F0] (ExceptionCode)
        0x81, 0xF9, 0x04, 0x00, 0x00, 0x80, // cmp ecx, 0x80000004
        0x74, 0x05, // je 1f
        0xB8, 0xAD, 0x0B, 0x00, 0x00, // mov eax, 0xBAD
        0x49, 0xB8, // 1: mov r8, data
    ];
    c.extend(data.to_le_bytes());
    c.extend([0x49, 0x8B, 0x20, 0xC3]); // mov rsp, [r8]; ret
    c
}

/// Run `code` at `at` on a thread with the debug registers `dr`, with the
/// exception dispatcher armed or not, and a gate that writes the watched word.
/// The flag in the TEB is as it should be.
fn run(at: u64, code: &[u8], dr: [u64; 6], armed: bool) -> GuestReturn {
    crate::mm::tests::claim();
    map_fixed_noreplace(at, 0x5000, Prot::RW).unwrap();
    map_fixed_noreplace(at + STACK, STACK_SIZE, Prot::RW).unwrap();
    let _alt = crate::signals::install_fault_handlers().unwrap();
    let memory = GuestAccess::new().unwrap();
    memory.write(at, code).unwrap();
    memory.write(at + DISPATCHER, &dispatcher(at + DATA)).unwrap();
    protect(at, 0x1000, Prot::RX).unwrap();
    protect(at + DISPATCHER, 0x1000, Prot::RX).unwrap();
    let r = std::thread::spawn(move || {
        let _alt = crate::signals::install_fault_handlers().unwrap();
        let host = HostStack::new(256 * 1024).unwrap();
        let gate = move |_| {
            GuestAccess::new().unwrap().write(at + WATCHED, &[1; 8]).unwrap();
            GateResult::Return(0)
        };
        let _gate = crate::gate::install(&host, Rc::new(gate));
        crate::thread::set_gs_base(at + TEB).unwrap();
        let state = Arc::new(ParkState::default());
        // What a thread gets before it starts is there when it does.
        state.debug_registers().set(dr).unwrap();
        let park = crate::park::register(state.clone());
        let flag = || {
            let mut w = [0; 8];
            let word = at + TEB + offset_of!(TebBlock, debug_registers) as u64;
            GuestAccess::new().unwrap().read(word, &mut w).unwrap();
            u64::from_le_bytes(w)
        };
        assert_eq!(flag(), u64::from(dr != [0; 6]));
        let _armed = armed.then(|| crate::signals::arm(at + DISPATCHER, 0, 0));
        let r = enter_guest(at, at + STACK + STACK_SIZE, [at + DATA, 0, 0]).unwrap();
        state.debug_registers().set([0; 6]).unwrap();
        assert_eq!(flag(), 0);
        drop(park);
        crate::thread::set_gs_base(0).unwrap();
        r
    })
    .join()
    .unwrap();
    unmap(at, 0x5000).unwrap();
    unmap(at + STACK, STACK_SIZE).unwrap();
    r
}

const RF: u64 = 0x1_0000;

#[test]
fn a_hit_in_guest_code_is_a_single_step_exception() {
    if !host_has_breakpoints() {
        return;
    }
    let at = 0x2600_0000_0000;
    let hit = |offset: u64, low: u64| GuestReturn::Returned((at + offset) << 32 | low);
    assert_eq!(run(at, &CODE, [0; 6], true), DONE);
    // Before the instruction, which RF lets run; after the access.
    assert_eq!(run(at, &CODE, one(3, at + NOP, 0, BYTE), true), hit(NOP, RF | 8));
    assert_eq!(run(at, &CODE, one(0, at + WATCHED, 1, DWORD), true), hit(WRITTEN, 1));
    assert_eq!(run(at, &CODE, one(2, at + WATCHED + 3, 3, BYTE), true), hit(WRITTEN, 4));
    // The write ends the run first, so the read is that of other code.
    let mut reads = CODE;
    reads[4..10].fill(0x90);
    assert_eq!(run(at, &reads, one(1, at + WATCHED, 3, QUAD), true), hit(READ, 2));
    assert_eq!(run(at, &reads, one(1, at + WATCHED, 1, QUAD), true), DONE, "a read is no write");
    // Two slots on one access are one exception with both bits.
    let mut two = one(0, at + WATCHED, 1, DWORD);
    two[1] = at + WATCHED;
    two[DR7] |= control(1, 1, DWORD);
    assert_eq!(run(at, &CODE, two, true), hit(WRITTEN, 3));
}

#[test]
fn a_hit_that_is_not_the_programs_is_passed_over() {
    if !host_has_breakpoints() {
        return;
    }
    let at = 0x2600_0010_0000;
    // No exception dispatcher: the thread is not that far yet.
    assert_eq!(run(at, &CODE, one(0, at + NOP, 0, BYTE), false), DONE);
    assert_eq!(run(at, &CODE, one(0, at + WATCHED, 1, DWORD), false), DONE);
    // `sub rsp, 40; mov rax, gate; call rax; add rsp, 40; mov eax, 0x77; ret`:
    // the host's own code writes the watched word.
    let mut call = vec![0x48, 0x83, 0xEC, 0x28, 0x48, 0xB8];
    call.extend(crate::gate::gate_entry_address().to_le_bytes());
    call.extend([0xFF, 0xD0, 0x48, 0x83, 0xC4, 0x28, 0xB8, 0x77, 0, 0, 0, 0xC3]);
    assert_eq!(run(at, &call, one(0, at + WATCHED, 1, QUAD), true), DONE);
}

#[test]
fn another_thread_sets_them_while_the_code_runs() {
    if !host_has_breakpoints() {
        return;
    }
    let d = Arc::new(DebugRegisters::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let theirs = d.clone();
    let thread = std::thread::spawn(move || {
        theirs.attach(crate::thread::gettid(), None).unwrap();
        tx.send(()).unwrap();
        wait.recv().unwrap();
        theirs.detach();
    });
    rx.recv().unwrap();
    let dr = one(0, 0x1000, 1, BYTE);
    d.set(dr).unwrap();
    assert_eq!((d.get(), d.events().len()), (dr, 1));
    go.send(()).unwrap();
    thread.join().unwrap();
    assert!(matches!(d.set([0; 6]), Err(SetError::Gone)));
}
