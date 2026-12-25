//! The entries of [`crate::exception`]'s members that `exports.def` exports
//! under their x64 names (D1230). The 32-bit DLL, whose names and calling
//! convention are others, does not have this module.

#[cfg(windows)]
use crate::exception;

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_exception64_default
minwine_exception64_default:
    jmp {default}
    .globl minwine_exception64_from_text
minwine_exception64_from_text:
    jmp {from_text}
    .globl minwine_exception64_from_static
minwine_exception64_from_static:
    jmp {from_static}
    .globl minwine_exception64_copy
minwine_exception64_copy:
    jmp {copy}
    .globl minwine_exception64_assign
minwine_exception64_assign:
    jmp {assign}
    .globl minwine_exception64_dtor
minwine_exception64_dtor:
    jmp {destroy}
    .globl minwine_exception64_what
minwine_exception64_what:
    jmp {what}
"#,
    default = sym exception::default,
    from_text = sym exception::from_text,
    from_static = sym exception::from_static,
    copy = sym exception::copy,
    assign = sym exception::assign,
    destroy = sym exception::destroy,
    what = sym exception::what,
);

// The C++ functions whose mangled names say how wide a pointer is (D1329).
#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine64_set_new_handler
minwine64_set_new_handler:
    jmp {set_new_handler}
    .globl minwine64_query_new_handler
minwine64_query_new_handler:
    jmp {query_new_handler}
    .globl minwine64_set_se_translator
minwine64_set_se_translator:
    jmp {set_se_translator}
"#,
    set_new_handler = sym crate::heap::set_new_handler,
    query_new_handler = sym crate::heap::query_new_handler,
    set_se_translator = sym crate::cxxeh::set_se_translator,
);
