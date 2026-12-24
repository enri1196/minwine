//! What programs of the 32-bit compilers that used msvcrt.dll as their C
//! runtime (Visual C++ 6 and its kin) import besides the C library (D1132):
//! `_EH_prolog`, the pointers to `_fmode` and `_commode`, `_adjust_fdiv`, and
//! `type_info`'s vftable and destructor. `exports32.def` forwards the rest to
//! ucrtbase and ntdll. Only the i686 DLL has this module.

use core::sync::atomic::AtomicI32;

/// `int *__p__fmode(void)`.
#[unsafe(no_mangle)]
pub extern "C" fn __p__fmode() -> u64 {
    crate::lowio::_fmode.as_ptr() as u64
}

/// `int *__p__commode(void)`.
#[unsafe(no_mangle)]
pub extern "C" fn __p__commode() -> u64 {
    crate::startup::_commode.as_ptr() as u64
}

/// `_adjust_fdiv` (`int`): whether the processor has the Pentium's FDIV
/// flaw, which the startup code copies: 0.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _adjust_fdiv: AtomicI32 = AtomicI32::new(0);

// `_EH_prolog`: the prologue of a function with C++ exception handling,
// called with its handler in EAX. It pushes the registration `{next, handler,
// state = -1}`, links it, and makes EBP the frame with the caller's saved
// just above the registration, where the return address was.
//
// `type_info::vftable`, which every type descriptor of a program points at:
// its one slot is the deleting destructor, which nothing calls for the
// compiler's static objects.
//
// `type_info::~type_info` (thiscall, no arguments): nothing to destroy.
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl __EH_prolog
    .def __EH_prolog; .scl 2; .type 32; .endef
    .p2align 4
__EH_prolog:
    push -1
    push eax
    mov eax, dword ptr fs:[0]
    push eax
    mov eax, dword ptr [esp + 12]
    mov dword ptr fs:[0], esp
    mov dword ptr [esp + 12], ebp
    lea ebp, [esp + 12]
    push eax
    ret

    .globl _minwine_type_info_dtor
    .def _minwine_type_info_dtor; .scl 2; .type 32; .endef
_minwine_type_info_dtor:
    ret

    .data
    .globl _minwine_type_info_vftable
    .p2align 2
_minwine_type_info_vftable:
    .long 0, 0

    .section .drectve,"yni"
    .ascii " -export:_EH_prolog"
    .text
"#
);
