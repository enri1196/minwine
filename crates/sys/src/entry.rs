//! Entering guest code: a Win64 call on the guest stack (plan §5 M2).

use std::fmt;

use crate::mm;

// `minwine_call_entry(entry, stack_top, a1, a2, a3, rearm) -> u64`, SysV ABI.
//
// Saves the host stack pointer in R12 (callee-saved under both ABIs) and in
// the thread's entry-frame slot, switches to the guest stack, leaves 32
// bytes of shadow space with RSP 16-byte aligned before the `call` (Win64),
// passes a1, a2 and a3 in RCX, RDX and R8 and calls `entry`. The guest's
// EAX comes back zero-extended. Every SysV callee-saved register (RBX,
// RBP, R12 to R15) is saved here: a guest that returns preserves them
// (Win64's set includes SysV's), but one that leaves through the exit
// path below abandons its frames without restoring anything.
//
// `minwine_exit_to_entry(result)` (SysV, from the gate on the host gate
// stack) abandons the guest frames: it restores RSP from the entry-frame
// slot and returns from `minwine_call_entry` with `result | 1 << 32` (the
// gate sets bit 33 for a thread exit). No Rust frame lies between the
// two, so nothing is skipped but guest code.
//
// The slot holds the previous value while a call is in progress, so calls
// nest (M4 calls DllMain from inside a gate call).
//
// The gate's host-stack slot (`minwine_gate_stack`, `crate::gate`) is saved
// in the frame too and restored on both ways out. With `rearm` set (R9),
// the slot is pointed just below this frame for the duration of the call,
// so the guest code may call the gate again: the nested gate call runs on
// the rest of the host gate stack (D52).
core::arch::global_asm!(
    ".section .tbss,\"awT\",@nobits",
    ".p2align 3",
    ".globl minwine_entry_frame",
    ".hidden minwine_entry_frame",
    ".type minwine_entry_frame,@object",
    ".size minwine_entry_frame,8",
    "minwine_entry_frame:",
    ".zero 8",
    ".text",
    ".p2align 4",
    ".globl minwine_call_entry",
    ".hidden minwine_call_entry",
    ".type minwine_call_entry,@function",
    "minwine_call_entry:",
    ".cfi_startproc",
    "push rbp",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset rbp, -16",
    "mov rbp, rsp",
    ".cfi_def_cfa_register rbp",
    "push rbx",
    ".cfi_offset rbx, -24",
    "push r12",
    ".cfi_offset r12, -32",
    "push r13",
    ".cfi_offset r13, -40",
    "push r14",
    ".cfi_offset r14, -48",
    "push r15",
    ".cfi_offset r15, -56",
    "mov rax, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "push qword ptr fs:[rax]",
    "mov r10, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "push qword ptr fs:[r10]",
    "mov qword ptr fs:[rax], rsp",
    "mov r12, rsp",
    "test r9, r9",
    "jz 3f",
    "lea r11, [rsp - 64]",
    "and r11, -16",
    "mov qword ptr fs:[r10], r11",
    "3:",
    "mov rax, rdi",
    "xchg rcx, rdx",
    "mov rsp, rsi",
    "sub rsp, 32",
    "call rax",
    "mov eax, eax",
    "mov rsp, r12",
    ".globl minwine_entry_epilogue",
    ".hidden minwine_entry_epilogue",
    "minwine_entry_epilogue:",
    "mov rcx, qword ptr [rip + minwine_gate_stack@GOTTPOFF]",
    "pop rdx",
    "mov qword ptr fs:[rcx], rdx",
    "mov rcx, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "pop rdx",
    "mov qword ptr fs:[rcx], rdx",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    ".cfi_def_cfa rsp, 8",
    "ret",
    ".cfi_endproc",
    ".size minwine_call_entry, .-minwine_call_entry",
    ".p2align 4",
    ".globl minwine_exit_to_entry",
    ".hidden minwine_exit_to_entry",
    ".type minwine_exit_to_entry,@function",
    "minwine_exit_to_entry:",
    "mov rcx, qword ptr [rip + minwine_entry_frame@GOTTPOFF]",
    "mov rax, qword ptr fs:[rcx]",
    "test rax, rax",
    "jz 2f",
    "mov rsp, rax",
    "mov rax, rdi",
    "bts rax, 32",
    "cld",
    "jmp minwine_entry_epilogue",
    "2:",
    "ud2",
    ".size minwine_exit_to_entry, .-minwine_exit_to_entry",
);

unsafe extern "sysv64" {
    fn minwine_call_entry(entry: u64, stack_top: u64, a1: u64, a2: u64, a3: u64, rearm: u64) -> u64;
}

/// How a call into guest code ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestReturn {
    /// The guest function returned this value (EAX).
    Returned(u32),
    /// The process exits with this code: `NtTerminateProcess`, or a panic
    /// in the gate (plan §4.2). The guest frames were abandoned.
    Exited(u32),
    /// This thread ended with this code (`NtTerminateThread`, M6); the
    /// process goes on. The guest frames were abandoned.
    ThreadExited(u32),
}

impl GuestReturn {
    fn from_raw(v: u64) -> GuestReturn {
        match v >> 32 & 3 {
            0 => GuestReturn::Returned(v as u32),
            1 => GuestReturn::Exited(v as u32),
            _ => GuestReturn::ThreadExited(v as u32),
        }
    }
}

/// Run `f` (a call into guest code) with the thread marked as outside host
/// Rust code; a thread asked to park does so first (D72).
fn in_guest<R>(f: impl FnOnce() -> R) -> R {
    crate::park::park_if_requested();
    let was_host = crate::park::set_in_host(false);
    let r = f();
    crate::park::set_in_host(was_host);
    r
}

/// Call guest code at `entry` as `extern "win64" fn(a1, a2, a3) -> u32`,
/// on the stack whose top is `stack_top`.
///
/// # Safety
///
/// This is the trust contract between the host and guest code:
///
/// 1. `entry` is the address of guest code, mapped executable inside the
///    claimed guest range ([`mm::claim_guest_range`]).
/// 2. `stack_top` is 16-byte aligned and is the top of committed, writable
///    guest memory inside the guest range, large enough for the guest's use.
///    No Rust object lives there.
/// 3. The guest code honours the Win64 ABI: it preserves RBX, RBP, RDI,
///    RSI, R12 to R15 and RSP, clears the direction flag, and returns with
///    `ret`, unless it leaves through the gate's exit path. It also leaves
///    host memory alone.
///
/// Clauses 1 and 2 can be checked, and [`enter_guest`] checks the address
/// ranges. Clause 3 cannot be: a guest that breaks it can corrupt this
/// process. Plan §2 (principle 1) accepts that. Everything in the guest
/// process is compatibility code, and the security boundary is the kernel
/// and the broker.
pub unsafe fn call_entry(entry: u64, stack_top: u64, args: [u64; 3]) -> GuestReturn {
    // SAFETY: the caller upholds the contract above, which is exactly what
    // `minwine_call_entry` needs.
    let v = in_guest(|| unsafe { minwine_call_entry(entry, stack_top, args[0], args[1], args[2], 0) });
    GuestReturn::from_raw(v)
}

/// [`call_entry`] from inside a gate call, with the gate re-armed below the
/// current host frame so the guest code can make gate calls of its own
/// (`crate::gate::call_nested`).
///
/// # Safety
///
/// As for [`call_entry`], and the caller runs on the host gate stack with
/// enough of it left below the current frame for the nested gate calls.
pub(crate) unsafe fn call_entry_rearmed(entry: u64, stack_top: u64, args: [u64; 3]) -> GuestReturn {
    // SAFETY: the caller upholds the contract above.
    let v = in_guest(|| unsafe { minwine_call_entry(entry, stack_top, args[0], args[1], args[2], 1) });
    GuestReturn::from_raw(v)
}

/// Why [`enter_guest`] refused to enter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryError {
    /// No guest range has been claimed.
    NoGuestRange,
    /// `entry` is not inside the guest range.
    EntryOutsideGuest(u64),
    /// `stack_top` is unaligned or not inside the guest range.
    BadStack(u64),
}

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntryError::NoGuestRange => f.write_str("no guest address range has been claimed"),
            EntryError::EntryOutsideGuest(a) => write!(f, "entry point {a:#x} is outside the guest range"),
            EntryError::BadStack(a) => write!(f, "guest stack top {a:#x} is unaligned or outside the guest range"),
        }
    }
}

impl std::error::Error for EntryError {}

/// The address clauses of [`call_entry`]'s contract: `entry` and the stack
/// (with its 32 bytes of shadow space) lie in the claimed guest range, and
/// the stack top is 16-byte aligned.
pub(crate) fn check_entry(entry: u64, stack_top: u64) -> Result<(), EntryError> {
    let (start, end) = mm::guest_range().ok_or(EntryError::NoGuestRange)?;
    if !(start..end).contains(&entry) {
        return Err(EntryError::EntryOutsideGuest(entry));
    }
    if !stack_top.is_multiple_of(16) || stack_top > end || stack_top < start + 32 {
        return Err(EntryError::BadStack(stack_top));
    }
    Ok(())
}

/// Check the address clauses of [`call_entry`]'s contract, then call it.
///
/// A guest page that is unmapped or has the wrong protection faults inside
/// the guest, and the fault handlers ([`crate::signals`]) report it. So
/// checking that both addresses lie in the guest range is enough to keep
/// guest execution away from host memory. The ABI clause remains a trust
/// assumption (see [`call_entry`]).
pub fn enter_guest(entry: u64, stack_top: u64, args: [u64; 3]) -> Result<GuestReturn, EntryError> {
    check_entry(entry, stack_top)?;
    // SAFETY: `entry` and `stack_top` lie in the claimed guest range, where
    // no Rust object lives, and the stack is 16-byte aligned (clauses 1 and
    // 2, as far as they can be checked; a bad mapping faults in the guest).
    // Clause 3 is the documented trust assumption of plan §2.
    Ok(unsafe { call_entry(entry, stack_top, args) })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mm::{Prot, map_fixed_noreplace, protect, unmap};

    /// `minwine_call_entry(entry, stack_top, 0, 0, 0, 0)` for a test that
    /// calls it from inline assembly to watch the callee-saved registers.
    pub(crate) extern "sysv64" fn call_entry_raw(entry: u64, stack_top: u64) -> u64 {
        // SAFETY: the calling test maps `entry` and the stack in the guest
        // range and installs a gate for the guest's call.
        unsafe { minwine_call_entry(entry, stack_top, 0, 0, 0, 0) }
    }

    /// Map `code` executable at `at` and a 64 KiB stack after it, run it on
    /// a fresh thread (GS is per thread) with GS at `gs`, and return the
    /// result.
    fn run(at: u64, code: &[u8], gs: u64, arg: u64) -> u32 {
        match run_with(at, code, gs, arg) {
            GuestReturn::Returned(v) => v,
            other => panic!("{other:?}"),
        }
    }

    pub(crate) fn run_with(at: u64, code: &[u8], gs: u64, arg: u64) -> GuestReturn {
        crate::mm::tests::claim();
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, code).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        let stack = at + 0x1_0000;
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || {
            crate::thread::set_gs_base(gs).unwrap();
            enter_guest(at, stack + 0x1_0000, [arg, 0, 0]).unwrap()
        })
        .join()
        .unwrap();
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
        r
    }

    #[test]
    fn passes_the_argument_in_rcx_and_returns_eax() {
        // mov eax, ecx; ret
        assert_eq!(run(0x2100_0000_0000, &[0x89, 0xC8, 0xC3], 0, 0x1234_5678), 0x1234_5678);
    }

    #[test]
    fn passes_three_arguments() {
        // lea rax, [rcx + rdx*2]; add rax, r8; ret
        let code = [0x48, 0x8D, 0x04, 0x51, 0x4C, 0x01, 0xC0, 0xC3];
        crate::mm::tests::claim();
        let (at, stack) = (0x2100_0040_0000, 0x2100_0041_0000);
        let _alt = crate::signals::install_fault_handlers().unwrap();
        map_fixed_noreplace(at, 0x1000, Prot::RW).unwrap();
        crate::guest_copy::GuestAccess::new().unwrap().write(at, &code).unwrap();
        protect(at, 0x1000, Prot::RX).unwrap();
        map_fixed_noreplace(stack, 0x1_0000, Prot::RW).unwrap();
        let r = std::thread::spawn(move || enter_guest(at, stack + 0x1_0000, [100, 10, 1]).unwrap()).join().unwrap();
        assert_eq!(r, GuestReturn::Returned(121));
        unmap(at, 0x1000).unwrap();
        unmap(stack, 0x1_0000).unwrap();
    }

    #[test]
    fn stack_is_win64_aligned_with_shadow_space() {
        // At entry RSP + 8 is 16-byte aligned, and the 32 bytes above the
        // return address (the shadow space) are writable:
        //   mov [rsp+8], rcx; mov [rsp+32], rcx   (home slots 1 and 4)
        //   lea rax, [rsp+8]; and eax, 15; ret
        let code = [
            0x48, 0x89, 0x4C, 0x24, 0x08, 0x48, 0x89, 0x4C, 0x24, 0x20, 0x48, 0x8D, 0x44, 0x24, 0x08, 0x83, 0xE0, 0x0F,
            0xC3,
        ];
        assert_eq!(run(0x2100_0010_0000, &code, 0, 7), 0);
    }

    #[test]
    fn guest_reads_gs() {
        crate::mm::tests::claim();
        let teb = 0x2100_0020_0000;
        map_fixed_noreplace(teb, 0x1000, Prot::RW).unwrap();
        {
            let _alt = crate::signals::install_fault_handlers().unwrap();
            crate::guest_copy::GuestAccess::new().unwrap().write(teb + 0x30, &0xABCD_u64.to_le_bytes()).unwrap();
        }
        // mov rax, gs:[0x30]; ret
        let code = [0x65, 0x48, 0x8B, 0x04, 0x25, 0x30, 0x00, 0x00, 0x00, 0xC3];
        assert_eq!(run(0x2100_0030_0000, &code, teb, 0), 0xABCD);
        unmap(teb, 0x1000).unwrap();
    }

    #[test]
    fn refuses_addresses_outside_the_guest_range() {
        crate::mm::tests::claim();
        let host = refuses_addresses_outside_the_guest_range as *const () as u64;
        let a = [0; 3];
        assert_eq!(enter_guest(host, 0x2000_0000_0000, a), Err(EntryError::EntryOutsideGuest(host)));
        assert_eq!(enter_guest(0x2000_0000_0000, 0x2000_0000_0008, a), Err(EntryError::BadStack(0x2000_0000_0008)));
        assert_eq!(enter_guest(0x2000_0000_0000, 0x4000_0000_0010, a), Err(EntryError::BadStack(0x4000_0000_0010)));
        assert_eq!(enter_guest(0x2000_0000_0000, 0x1_0010, a), Err(EntryError::BadStack(0x1_0010)));
    }
}
