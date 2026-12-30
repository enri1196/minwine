//! The entries of the member functions (`__thiscall`: `this` in ECX, the callee
//! takes the arguments off the stack), which call the C functions of the other
//! modules with `this` and the arguments.

use crate::{exception, typeinfo};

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

member!("minwine_std_exception_default", 0, exception::default);
member!("minwine_std_exception_from_text", 1, exception::from_text);
member!("minwine_std_exception_from_static", 2, exception::from_static);
member!("minwine_std_exception_copy", 1, exception::copy);
member!("minwine_std_exception_assign", 1, exception::assign);
member!("minwine_std_exception_dtor", 0, exception::destroy);
member!("minwine_std_exception_what", 0, exception::what);
member!("minwine_std_exception_delete", 1, exception::delete);
member!("minwine_type_info_forget", 0, typeinfo::forget);
