//! What programs of the 32-bit compilers that used msvcrt.dll as their C
//! runtime (Visual C++ 6 and its kin) import besides the C library (D1150):
//! `_EH_prolog`, the pointers to `_fmode` and `_commode`, `_adjust_fdiv`, and
//! `type_info`'s vftable and destructor, and the x86 entries of the class
//! `exception` (D1230). `exports32.def` forwards the rest to
//! ucrtbase and ntdll. Only the i686 DLL has this module.

use core::sync::atomic::AtomicI32;

use guest_common::atomic::variable;
use guest_common::ptr::GuestPtr;

/// `int *__p__fmode(void)`.
#[unsafe(no_mangle)]
pub extern "C" fn __p__fmode() -> GuestPtr<i32> {
    variable(&crate::lowio::_fmode)
}

/// `int *__p__commode(void)`.
#[unsafe(no_mangle)]
pub extern "C" fn __p__commode() -> GuestPtr<i32> {
    variable(&crate::startup::_commode)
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

// The C++ functions whose mangled names say how wide a pointer is (D1329).
cxx_name!("minwine_set_new_handler", crate::heap::set_new_handler);
cxx_name!("minwine_query_new_handler", crate::heap::query_new_handler);
cxx_name!("minwine_set_se_translator", crate::cxxeh::set_se_translator);

/// An entry of a member function (`__thiscall`: `this` in ECX, the callee
/// takes the arguments off the stack) that calls the C function `$to` with
/// `this` and the arguments.
#[cfg(windows)]
macro_rules! member {
    ($name:literal, $args:literal, $to:path) => {
        core::arch::global_asm!(
            concat!(".globl _", $name),
            concat!(".def _", $name, "; .scl 2; .type 32; .endef"),
            concat!("_", $name, ":"),
            ".rept {args}",
            "push dword ptr [esp + 4 * {args}]",
            ".endr",
            "push ecx",
            "call {to}",
            "add esp, 4 * {args} + 4",
            "ret 4 * {args}",
            args = const $args,
            to = sym $to,
        );
    };
}

#[cfg(windows)]
mod members {
    use crate::exception;

    member!("minwine_exception_default", 0, exception::default);
    member!("minwine_exception_from_text", 1, exception::from_text);
    member!("minwine_exception_from_static", 2, exception::from_static);
    member!("minwine_exception_copy", 1, exception::copy);
    member!("minwine_exception_assign", 1, exception::assign);
    member!("minwine_exception_dtor", 0, exception::destroy);
    member!("minwine_exception_what", 0, exception::what);
    member!("minwine_exception_delete", 1, exception::delete);
}
