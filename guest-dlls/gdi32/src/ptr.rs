//! gdi32's guest-pointer boundary: guest_common's helpers, and the frame
//! `wglSwapBuffers` runs under.

pub use guest_common::ptr::*;

#[cfg(all(windows, not(target_arch = "x86")))]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_gdi32_call_finally(u64 f, u64 a): f(a) under a frame whose
    // handler runs when the frame is unwound.
    .globl minwine_gdi32_call_finally
    .def minwine_gdi32_call_finally; .scl 2; .type 32; .endef
    .p2align 4
minwine_gdi32_call_finally:
    .seh_proc minwine_gdi32_call_finally
    .seh_handler {unwound}, @unwind
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    call rax
    nop
    add rsp, 0x28
    ret
    .seh_endproc
"#,
    unwound = sym crate::swap::unwound,
);

#[cfg(all(windows, not(target_arch = "x86")))]
unsafe extern "system" {
    fn minwine_gdi32_call_finally(f: u64, a: u64) -> u64;
}

/// `f(a)`, with [`crate::swap::unwound`] called when an exception leaves it.
pub fn call1_finally(f: u64, a: u64) -> u64 {
    #[cfg(all(windows, target_arch = "x86"))]
    {
        // `unwound` never ends the call, so there is no `Err`.
        guarded_call32(crate::swap::unwound, f, [nt_types::narrow(a)]).unwrap_or_default()
    }
    #[cfg(all(windows, not(target_arch = "x86")))]
    {
        // SAFETY: the stub calls `f` with the Win64 convention and one
        // register argument and returns normally or is unwound; `f` is an
        // export of the loaded `opengl32.dll`, called under the guest-pointer
        // contract.
        unsafe { minwine_gdi32_call_finally(f, a) }
    }
    #[cfg(not(windows))]
    {
        let _ = (f, a);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}
