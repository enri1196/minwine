//! user32's guest-pointer boundary: guest_common's helpers and the guarded
//! callers of window and timer procedures (D329, D330): the only `unsafe`
//! of user32 besides its imports.

pub use guest_common::ptr::*;

// SAFETY: `#[repr(C)]`: two `u64`s and eight `u32`/`i32`s, 48 bytes with
// no implicit padding (combo.rs asserts it); every bit pattern of each
// field is a value.
unsafe impl Pod for crate::combo::State {}

// SAFETY: `#[repr(C, packed(4))]`: `u64`s and `u32`/`i32`s, 84 bytes with
// no padding (listbox.rs asserts it); every bit pattern of each field is
// a value, and GuestPtr reads and writes it unaligned, forming no
// reference to a field.
unsafe impl Pod for crate::listbox::Block {}

// SAFETY: `#[repr(C)]`: two `u64`s, a `u32` and an `i32`, 24 bytes with no
// implicit padding (listbox.rs asserts it); every bit pattern of each
// field is a value.
unsafe impl Pod for crate::listbox::Item {}

#[cfg(windows)]
use crate::proc::{fatal_handler, swallow_handler};

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_user32_call_fatal(u64 *args) and
    // u64 minwine_user32_call_swallow(u64 *args): args[0](args[1], ...,
    // args[4]) under a frame whose handler applies the policy. The
    // swallowing handler unwinds to minwine_user32_caught: args[5]
    // becomes 1 and the exception code is returned.
    .globl minwine_user32_call_fatal
    .def minwine_user32_call_fatal; .scl 2; .type 32; .endef
    .p2align 4
minwine_user32_call_fatal:
    .seh_proc minwine_user32_call_fatal
    .seh_handler {fatal}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, rcx
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc

    .globl minwine_user32_call_swallow
    .def minwine_user32_call_swallow; .scl 2; .type 32; .endef
    .p2align 4
minwine_user32_call_swallow:
    .seh_proc minwine_user32_call_swallow
    .seh_handler {swallow}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, rcx
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x20
    pop rbx
    ret
    .globl minwine_user32_caught
minwine_user32_caught:
    mov qword ptr [rbx + 40], 1
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc
"#,
    fatal = sym fatal_handler,
    swallow = sym swallow_handler,
);

#[cfg(windows)]
unsafe extern "system" {
    fn minwine_user32_call_fatal(args: *mut [u64; 6]) -> u64;
    fn minwine_user32_call_swallow(args: *mut [u64; 6]) -> u64;
    fn minwine_user32_caught();
}

/// Call guest code `f(a, b, c, d)` under the fatal (an exception ends the
/// process) or the swallowing frame: `None` if an exception left it and
/// was swallowed (its frames unwound).
pub fn guarded_call4(fatal: bool, f: u64, a: u64, b: u64, c: u64, d: u64) -> Option<u64> {
    #[cfg(windows)]
    {
        let mut args = [f, a, b, c, d, 0];
        // SAFETY: the stubs call `f` with the Win64 convention and four
        // register arguments, restore RBX and RSP, and return normally or
        // through their landing point; `f` is a window or timer procedure
        // the program registered, called under the guest-pointer contract.
        let r = unsafe {
            if fatal { minwine_user32_call_fatal(&mut args) } else { minwine_user32_call_swallow(&mut args) }
        };
        if args[5] != 0 { None } else { Some(r) }
    }
    #[cfg(not(windows))]
    {
        let _ = (fatal, f, a, b, c, d);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
}

/// Where the swallowing handler unwinds to.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn caught_landing() -> u64 {
    #[cfg(windows)]
    {
        minwine_user32_caught as unsafe extern "system" fn() as usize as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

// wsprintfW (M9 Task 26, D387): a C variadic function. Its arguments after
// the format are where the x64 convention puts them, the four register
// arguments spilled to their home slots first, so the third argument's
// home slot starts the list wvsprintfW reads.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl wsprintfW
    .def wsprintfW; .scl 2; .type 32; .endef
    .p2align 4
wsprintfW:
    mov [rsp + 8], rcx
    mov [rsp + 16], rdx
    mov [rsp + 24], r8
    mov [rsp + 32], r9
    lea r8, [rsp + 24]
    jmp {target}

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:wsprintfW"
"#,
    target = sym crate::text::wvsprintfW,
);
