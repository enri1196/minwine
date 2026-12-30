//! The process's instrumentation callback (`ProcessInstrumentationCallback`,
//! D990).
//!
//! Windows calls it at every return from a system call to user mode: the
//! thread resumes at the callback with R10 the address it would have
//! returned to, RCX the callback's address and RAX the status, and the
//! callback ends with `jmp r10` (native run 50495258775: a callback set
//! with either form of the information ran on each of ten `NtClose` calls,
//! and on none once cleared). Here a system call is a gate call: the
//! callback runs when an ntdll stub returns from its gate call
//! ([`after_call`]), with R10 an address in ntdll, as a stub's `ret` after
//! `syscall` is on Windows; and when a raw `syscall` returns to the code that
//! issued it (`rawsys.rs`), with R10 the address after that `syscall`. A
//! stub's call made for a raw `syscall` does not run it twice: the thread's
//! `TebBlock.raw_syscall_resume` is set from the raw entry to its exit.
//!
//! Not covered (no counterpart here yet): exception dispatch, the context
//! restores of `NtContinue` and unwinds, user APC delivery (the callback
//! runs before an alertable wait's APCs here), a new thread's start, and the
//! gate calls other DLLs make directly.
//!
//! In a 32-bit program the callback is 32-bit code (D1192), entered with EAX
//! the status, ECX the address to go on at (`jmp ecx`) and ESP at the return
//! address of ntdll's stub. There are no raw system calls. The register is the
//! one public write-ups name for x86. That is not Windows Server 2025's way: a
//! callback that ends with `jmp ecx` ran into a stack overflow in native run
//! 51756426351, and where it is to go on there is not known yet (D1253).

use core::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(target_arch = "x86"))]
use guest_common::field;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::TebBlock;
use nt_types::{NtStatus, Sysno};

use crate::ptr;
#[cfg(not(target_arch = "x86"))]
use crate::ptr::GuestPtr;

/// The callback's address; 0 for none. `rawsys.rs` reads it by symbol.
pub(crate) static CALLBACK: AtomicU64 = AtomicU64::new(0);

/// Install `callback` (0 removes it), after the NT layer accepted it.
pub(crate) fn set(callback: u64) {
    CALLBACK.store(callback, Ordering::Release);
}

/// A stub's return from its gate call `nr` with `status`: through the
/// callback when one is set and `nr` is a system call (an `Nt*` call, not a
/// loader or private one), unless the call serves a raw `syscall`, whose own
/// exit runs it.
#[inline]
pub(crate) fn after_call(nr: Sysno, status: NtStatus) -> NtStatus {
    let callback = CALLBACK.load(Ordering::Acquire);
    if callback == 0 { status } else { through(nr, status, callback) }
}

#[cold]
fn through(nr: Sysno, status: NtStatus, callback: u64) -> NtStatus {
    if !nr.desc().name.starts_with("Nt") {
        return status;
    }
    #[cfg(not(target_arch = "x86"))]
    if field!(GuestPtr::<TebBlock>::new(ptr::teb()), TebBlock.raw_syscall_resume).read() != 0 {
        return status;
    }
    NtStatus(ptr::instrumentation_return(status.to_raw(), callback))
}

// minwine_instrumentation_return(Status, Callback): return `Status` through
// `Callback`, as Windows' system call exit does: EAX the status, RCX the
// callback, R10 where the callback goes on (`jmp r10`), a `ret` to the stub
// with the stack as it was. A leaf: the callback runs with RSP at this
// function's return address.
#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_instrumentation_return
    .def minwine_instrumentation_return; .scl 2; .type 32; .endef
    .p2align 4
minwine_instrumentation_return:
    mov eax, ecx
    mov rcx, rdx
    lea r10, [rip + 1f]
    jmp rdx
1:
    ret
    "#
);

// The same in 32-bit code (cdecl): EAX the status, ECX where the callback goes
// on. EDX, which a call may change, holds the callback.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _minwine_instrumentation_return
    .p2align 4
_minwine_instrumentation_return:
    mov eax, [esp + 4]
    mov edx, [esp + 8]
    mov ecx, offset _minwine_instrumentation_resume
    jmp edx
_minwine_instrumentation_resume:
    ret
    "#
);
