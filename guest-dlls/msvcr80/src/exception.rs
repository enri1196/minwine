//! The class `std::exception` of Visual C++ 2005: `{vftable, const char
//! *_m_what, int _m_doFree}`, as msvcrt.dll's class `exception` (D1230) but for
//! its name.

use crt::abi::StdExceptionData;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::stdexcept;

use crate::imports::{free, malloc};
use crate::ptr::exception_vftable;

/// `std::exception::vftable`: two functions, called by the compilers' code only.
#[repr(C)]
pub struct Vftable([usize; 2]);

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 12)]
    /// `class std::exception`.
    #[repr(C)]
    pub struct Exception {
        vfptr: GuestPtr<Vftable> = 0 | 0,
        what: GuestPtr<u8> = 8 | 4,
        /// Whether `what` is the object's own copy.
        do_free: i32 = 16 | 8,
    }
}

/// The object at `this` with the message `what`, shared.
fn construct(this: GuestPtr<Exception>, what: GuestPtr<u8>) -> GuestPtr<Exception> {
    field!(this, Exception.vfptr).write(exception_vftable());
    field!(this, Exception.what).write(what);
    field!(this, Exception.do_free).write(0);
    this
}

/// `__std_exception_data` of the object: `what` and `do_free`.
fn message(this: GuestPtr<Exception>) -> GuestPtr<StdExceptionData> {
    field!(this, Exception.what).cast()
}

/// `exception()`.
pub extern "C" fn default(this: GuestPtr<Exception>) -> GuestPtr<Exception> {
    construct(this, GuestPtr::null())
}

/// `exception(const char *const &what)`: a copy of the text.
pub extern "C" fn from_text(this: GuestPtr<Exception>, what: GuestPtr<GuestPtr<u8>>) -> GuestPtr<Exception> {
    construct(this, what.read());
    // The caller's text taken for the object's own is what gets a copy.
    field!(this, Exception.do_free).write(1);
    stdexcept::copy(message(this), message(this), malloc);
    this
}

/// `exception(const char *const &what, int)`: the text itself.
pub extern "C" fn from_static(this: GuestPtr<Exception>, what: GuestPtr<GuestPtr<u8>>, _: i32) -> GuestPtr<Exception> {
    construct(this, what.read())
}

/// `exception(const exception &from)`.
pub extern "C" fn copy(this: GuestPtr<Exception>, from: GuestPtr<Exception>) -> GuestPtr<Exception> {
    construct(this, GuestPtr::null());
    stdexcept::copy(message(from), message(this), malloc);
    this
}

/// `exception &operator=(const exception &from)`.
pub extern "C" fn assign(this: GuestPtr<Exception>, from: GuestPtr<Exception>) -> GuestPtr<Exception> {
    if this != from {
        destroy(this);
        copy(this, from);
    }
    this
}

/// `~exception()`.
pub extern "C" fn destroy(this: GuestPtr<Exception>) {
    field!(this, Exception.vfptr).write(exception_vftable());
    stdexcept::destroy(message(this), free);
}

/// `const char *what() const`.
pub extern "C" fn what(this: GuestPtr<Exception>) -> GuestPtr<u8> {
    let what = field!(this, Exception.what).read();
    if what.is_null() { ptr::start_of(b"Unknown exception\0") } else { what }
}

/// The destructor in the vftable, which `delete` calls: `flags` 1 frees the
/// memory, 2 says that `this` is an array, whose count is in the word before
/// it. The memory's address.
pub extern "C" fn delete(this: GuestPtr<Exception>, flags: u32) -> GuestPtr<u8> {
    let block = if flags & 2 == 0 {
        destroy(this);
        this.cast()
    } else {
        let before = this.cast::<u32>().sub(1);
        (0..before.read() as usize).rev().for_each(|i| destroy(this.add(i)));
        before.cast()
    };
    if flags & 1 != 0 {
        free(block);
    }
    block
}

// The vftable (the destructor, `what`), after its run-time type information.
core::arch::global_asm!(
    r#"
    .data
    .p2align 2
minwine_type_info_vftable:
    .long 0, 0
minwine_std_exception_type:
    .long minwine_type_info_vftable, 0
    .asciz ".?AVexception@std@@"
    .p2align 2
minwine_std_exception_base:
    .long minwine_std_exception_type, 0, 0, -1, 0, 0
minwine_std_exception_bases:
    .long minwine_std_exception_base
minwine_std_exception_hierarchy:
    .long 0, 0, 1, minwine_std_exception_bases
minwine_std_exception_locator:
    .long 0, 0, 0, minwine_std_exception_type, minwine_std_exception_hierarchy
    // The word before the vftable.
    .long minwine_std_exception_locator
    .globl _minwine_std_exception_vftable
_minwine_std_exception_vftable:
    .long _minwine_std_exception_delete, _minwine_std_exception_what
    .text
"#
);
