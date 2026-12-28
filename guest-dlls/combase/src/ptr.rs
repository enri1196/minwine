//! combase's guest-pointer boundary: guest_common's helpers, the guarded
//! caller that turns an exception in a cross-apartment call into
//! `RPC_E_SERVERFAULT` (D320), and RDRAND for `CoCreateGuid` (D318).

pub use guest_common::ptr::*;

#[cfg(windows)]
use crate::call::guard_handler;

// SAFETY: `#[repr(transparent)]` integers: no padding, and any bits are a value.
unsafe impl Pod for crate::handle::HGlobal {}
// SAFETY: as above.
unsafe impl Pod for crate::handle::ClassCookie {}
// SAFETY: as above.
unsafe impl Pod for crate::apt::Apt {}

/// `BSTRBLOB`.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct BstrBlob {
    pub len: u32,
    pub data: GuestPtr<u8>,
}

const _: () = assert!(size_of::<BstrBlob>() as u64 == com::propvariant::BLOB);

// SAFETY: a `#[repr(C)]` integer and address: every bit pattern is a value.
unsafe impl Pod for BstrBlob {}

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_com_call(void (*f)(void *), void *arg, u32 *caught): f(arg).
    // An exception leaving the call is caught by the frame's handler, which
    // unwinds to minwine_com_call_caught: *caught becomes 1 and the exception
    // code is returned.
    .globl minwine_com_call
    .def minwine_com_call; .scl 2; .type 32; .endef
    .p2align 4
minwine_com_call:
    .seh_proc minwine_com_call
    .seh_handler {guard}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, r8
    mov rax, rcx
    mov rcx, rdx
    call rax
    nop
    add rsp, 0x20
    pop rbx
    ret
    .globl minwine_com_call_caught
minwine_com_call_caught:
    mov dword ptr [rbx], 1
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc
"#,
    guard = sym guard_handler,
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_com_call(f: u64, arg: u64, caught: *mut u32) -> u64;
    fn minwine_com_call_caught();
}

/// What `f` gives, or the code of an exception that left it: `f` calls the
/// program, whose frames are then unwound, and Rust's in between with them.
/// Nothing in those frames is dropped, so `f` owns nothing: it calls a method
/// with arguments that it was given.
pub fn guarded<R>(f: impl FnOnce() -> R) -> Result<R, u32> {
    struct Work<F, R> {
        f: Option<F>,
        result: Option<R>,
    }
    extern "system" fn run<F: FnOnce() -> R, R>(work: *mut Work<F, R>) {
        // SAFETY: the `Work` of the call of `guarded` that waits for this one;
        // it is reached by this pointer alone until the call is over.
        let work = unsafe { &mut *work };
        work.result = work.f.take().map(|f| f());
    }
    fn address<F: FnOnce() -> R, R>(_: &Work<F, R>) -> u64 {
        run::<F, R> as extern "system" fn(*mut Work<F, R>) as usize as u64
    }
    let mut work = Work { f: Some(f), result: None };
    let code = call_guarded(address(&work), addr_of(&mut work));
    match (code, work.result) {
        (None, Some(r)) => Ok(r),
        (code, _) => Err(code.unwrap_or_default()),
    }
}

/// `f(arg)`; the code of an exception that left it.
fn call_guarded(f: u64, arg: u64) -> Option<u32> {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        guarded_call32(guard_handler, f, [nt_types::narrow(arg)]).err()
    }
    #[cfg(all(windows, not(target_arch = "x86")))]
    {
        let mut caught = 0;
        // SAFETY: the stub calls `f`, a `run` above, with its one argument,
        // restores RBX and RSP, and returns normally or through its landing
        // point.
        let code = unsafe { minwine_com_call(f, arg, &mut caught) };
        (caught != 0).then_some(code as u32)
    }
    #[cfg(not(windows))]
    {
        let _ = (f, arg);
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
