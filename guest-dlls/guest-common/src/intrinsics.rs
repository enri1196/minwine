//! Symbols the linker needs that rustc must not export.
//!
//! `core` calls `memcpy` and friends, and on `x86_64-pc-windows-gnu` they
//! normally come from msvcrt.dll, which would make every guest DLL import
//! msvcrt (and ntdll must import nothing). The sysroot's compiler_builtins
//! is built without its `mem` feature, so we provide them here.
//!
//! Win64 ABI: arguments in RCX, RDX, R8; RDI and RSI are callee-saved, so
//! functions using `rep movs/stos` save them, with SEH unwind directives.
//! The direction flag is clear on entry and exit.
//!
//! Only assembled for Windows targets; a host `cargo check` skips it.

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text

    // DLL entry point: nothing to initialise yet. Per-DLL initialisation
    // (kernelbase process parameters, DLL_THREAD_ATTACH work) arrives in M4.
    .globl DllMainCRTStartup
    .def DllMainCRTStartup; .scl 2; .type 32; .endef
DllMainCRTStartup:
    mov eax, 1
    ret

    .globl memcpy
    .def memcpy; .scl 2; .type 32; .endef
    .seh_proc memcpy
memcpy:
    push rdi
    .seh_pushreg rdi
    push rsi
    .seh_pushreg rsi
    .seh_endprologue
    mov rax, rcx
    mov rdi, rcx
    mov rsi, rdx
    mov rcx, r8
    rep movsb
    pop rsi
    pop rdi
    ret
    .seh_endproc

    .globl memmove
    .def memmove; .scl 2; .type 32; .endef
    .seh_proc memmove
memmove:
    push rdi
    .seh_pushreg rdi
    push rsi
    .seh_pushreg rsi
    .seh_endprologue
    mov rax, rcx
    mov rdi, rcx
    mov rsi, rdx
    mov rcx, r8
    // Copy backwards when dst lies inside (src, src + n).
    cmp rdi, rsi
    jbe 2f
    lea rdx, [rsi + rcx]
    cmp rdi, rdx
    jae 2f
    lea rsi, [rsi + rcx - 1]
    lea rdi, [rdi + rcx - 1]
    std
    rep movsb
    cld
    jmp 3f
2:
    rep movsb
3:
    pop rsi
    pop rdi
    ret
    .seh_endproc

    .globl memset
    .def memset; .scl 2; .type 32; .endef
    .seh_proc memset
memset:
    push rdi
    .seh_pushreg rdi
    .seh_endprologue
    mov r9, rcx
    mov rdi, rcx
    mov eax, edx
    mov rcx, r8
    rep stosb
    mov rax, r9
    pop rdi
    ret
    .seh_endproc

    // Leaf functions without a frame need no unwind info.
    .globl memcmp
    .def memcmp; .scl 2; .type 32; .endef
memcmp:
    xor eax, eax
    test r8, r8
    jz 5f
4:
    movzx eax, byte ptr [rcx]
    movzx r9d, byte ptr [rdx]
    sub eax, r9d
    jnz 5f
    inc rcx
    inc rdx
    dec r8
    jnz 4b
5:
    ret

    .globl bcmp
    .def bcmp; .scl 2; .type 32; .endef
bcmp:
    jmp memcmp

    .globl strlen
    .def strlen; .scl 2; .type 32; .endef
strlen:
    mov rax, rcx
6:
    cmp byte ptr [rax], 0
    je 7f
    inc rax
    jmp 6b
7:
    sub rax, rcx
    ret

    // core is precompiled with unwinding; with panic=abort these are never
    // reached, but the linker needs them. Trap if they ever are.
    .globl rust_eh_personality
    .def rust_eh_personality; .scl 2; .type 32; .endef
rust_eh_personality:
    ud2

    .globl _Unwind_Resume
    .def _Unwind_Resume; .scl 2; .type 32; .endef
_Unwind_Resume:
    ud2
"#
);
