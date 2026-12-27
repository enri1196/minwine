//! combase's guest-pointer boundary: guest_common's helpers, the guarded
//! caller that turns an exception in a cross-apartment call into
//! `RPC_E_SERVERFAULT` (D320), and RDRAND for `CoCreateGuid` (D318).

pub use guest_common::ptr::*;

#[cfg(windows)]
use crate::call::guard_handler;

// SAFETY: a `#[repr(transparent)]` `Ptr`: no padding, and any bits are a value.
unsafe impl Pod for crate::handle::HGlobal {}

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_com_call(u64 *args): args[0](args[1], ..., args[6]).
    // An exception leaving the call is caught by the frame's handler,
    // which unwinds to minwine_com_call_caught: args[7] becomes 1 and the
    // exception code is returned.
    .globl minwine_com_call
    .def minwine_com_call; .scl 2; .type 32; .endef
    .p2align 4
minwine_com_call:
    .seh_proc minwine_com_call
    .seh_handler {guard}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x30
    .seh_stackalloc 0x30
    .seh_endprologue
    mov rbx, rcx
    mov rax, [rbx + 40]
    mov [rsp + 0x20], rax
    mov rax, [rbx + 48]
    mov [rsp + 0x28], rax
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x30
    pop rbx
    ret
    .globl minwine_com_call_caught
minwine_com_call_caught:
    mov qword ptr [rbx + 56], 1
    add rsp, 0x30
    pop rbx
    ret
    .seh_endproc
"#,
    guard = sym guard_handler,
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_com_call(args: *mut [u64; 8]) -> u64;
    fn minwine_com_call_caught();
}

/// Call guest code `f(a[0], ..., a[5])`, each a pointer-sized argument
/// (marshal.rs's `guarded_wide` splits a 64-bit one on x86); `Err(code)` if an exception left
/// it (the frames it ran in were unwound).
pub fn guarded_call(f: u64, a: [u64; 6]) -> Result<u64, u32> {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        guarded_call32(guard_handler, f, a.map(nt_types::narrow))
    }
    #[cfg(all(windows, not(target_arch = "x86")))]
    {
        let mut args = [f, a[0], a[1], a[2], a[3], a[4], a[5], 0];
        // SAFETY: the stub calls `f` with the Win64 convention and six
        // arguments (two on the stack), restores RBX and RSP, and returns
        // normally or through its landing point; `f` is a method of an
        // interface the guest gave COM, called under the guest-pointer
        // contract.
        let r = unsafe { minwine_com_call(&mut args) };
        if args[7] != 0 { Err(r as u32) } else { Ok(r) }
    }
    #[cfg(not(windows))]
    {
        let _ = (f, a);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// Where the guarded caller's handler unwinds to.
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))]
pub fn caught_landing() -> u64 {
    #[cfg(windows)]
    {
        minwine_com_call_caught as unsafe extern "system" fn() as usize as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// 64 random bits from the processor's DRBG (as ucrtbase's `rand_s`,
/// D178); `None` if it keeps failing.
#[cfg(target_arch = "x86_64")]
pub fn rdrand64() -> Option<u64> {
    for _ in 0..16 {
        let v: u64;
        let ok: u8;
        // SAFETY: RDRAND writes a register and the carry flag only.
        unsafe {
            core::arch::asm!("rdrand {v}", "setc {ok}", v = out(reg) v, ok = out(reg_byte) ok, options(nomem, nostack));
        }
        if ok != 0 {
            return Some(v);
        }
    }
    None
}

/// i686 (D1127): 32-bit code has no 64-bit RDRAND, so two 32-bit draws.
#[cfg(target_arch = "x86")]
pub fn rdrand64() -> Option<u64> {
    Some(u64::from(rdrand32()?) | u64::from(rdrand32()?) << 32)
}

#[cfg(target_arch = "x86")]
fn rdrand32() -> Option<u32> {
    for _ in 0..16 {
        let v: u32;
        let ok: u8;
        // SAFETY: RDRAND writes a register and the carry flag only.
        unsafe {
            core::arch::asm!("rdrand {v}", "setc {ok}", v = out(reg) v, ok = out(reg_byte) ok, options(nomem, nostack));
        }
        if ok != 0 {
            return Some(v);
        }
    }
    None
}
