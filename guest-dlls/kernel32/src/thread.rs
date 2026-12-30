//! `BaseThreadInitThunk` (D1642): the function that calls the first function
//! of every thread, and so the caller that a program finds there.

// `void BaseThreadInitThunk(DWORD LdrReserved, LPTHREAD_START_ROUTINE
// lpStartAddress, LPVOID lpParameter)`, `__fastcall` in a 32-bit program:
// call the start routine, or the program's entry point, and end the thread with
// its result. ntdll's `RtlUserThreadStart` calls it, inside its `__except`. Its
// parameters are not documented (phnt has these).
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    r#"
    .text
    .globl BaseThreadInitThunk
    .def BaseThreadInitThunk; .scl 2; .type 32; .endef
    .p2align 4
BaseThreadInitThunk:
    .seh_proc BaseThreadInitThunk
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rcx, r8
    call rdx
    mov ecx, eax
    call qword ptr [rip + __imp_RtlExitUserThread]
    ud2
    .seh_endproc

    // rustc exports only Rust items (D12).
    .section .drectve,"yni"
    .ascii " -export:BaseThreadInitThunk"
"#
);

#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .text
    .globl _BaseThreadInitThunk
    .globl _BaseThreadInitThunk@4
    .def _BaseThreadInitThunk; .scl 2; .type 32; .endef
    .def _BaseThreadInitThunk@4; .scl 2; .type 32; .endef
    .p2align 4
_BaseThreadInitThunk:
_BaseThreadInitThunk@4:
    push ebp
    mov ebp, esp
    push dword ptr [ebp + 8]
    call edx
    push eax
    call dword ptr [__imp__RtlExitUserThread]
    ud2

    .section .drectve,"yni"
    .ascii " -export:BaseThreadInitThunk"
"#
);
