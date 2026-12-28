//! The class `exception` msvcrt.dll exports, the base of the C++ exceptions of
//! programs built for the operating system's runtime (D1230): `{vftable,
//! const char *_m_what, int _m_doFree}`. The members' bodies are here;
//! `exception64` and `vc6` have the entries `exports.def` and
//! `exports32.def` export under the x64 and the x86 names.

use crt::abi::StdExceptionData;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use guest_common::stdexcept;

use crate::heap;
use crate::ptr::exception_vftable;

/// `exception::vftable`: two functions, called by the compilers' code only.
#[repr(C)]
pub struct Vftable([usize; 2]);

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 12)]
    /// `class exception`.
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

/// `exception::exception()`.
pub extern "C" fn default(this: GuestPtr<Exception>) -> GuestPtr<Exception> {
    construct(this, GuestPtr::null())
}

/// `exception::exception(const char *const &what)`: a copy of the text.
pub extern "C" fn from_text(this: GuestPtr<Exception>, what: GuestPtr<GuestPtr<u8>>) -> GuestPtr<Exception> {
    construct(this, what.read());
    // The caller's text taken for the object's own is what gets a copy.
    field!(this, Exception.do_free).write(1);
    stdexcept::copy(message(this), message(this), copy_of);
    this
}

/// `exception::exception(const char *const &what, int)`: the text itself.
pub extern "C" fn from_static(this: GuestPtr<Exception>, what: GuestPtr<GuestPtr<u8>>, _: i32) -> GuestPtr<Exception> {
    construct(this, what.read())
}

/// `exception::exception(const exception &from)`.
pub extern "C" fn copy(this: GuestPtr<Exception>, from: GuestPtr<Exception>) -> GuestPtr<Exception> {
    construct(this, GuestPtr::null());
    stdexcept::copy(message(from), message(this), copy_of);
    this
}

/// `exception &exception::operator=(const exception &from)`.
pub extern "C" fn assign(this: GuestPtr<Exception>, from: GuestPtr<Exception>) -> GuestPtr<Exception> {
    if this != from {
        destroy(this);
        copy(this, from);
    }
    this
}

/// `exception::~exception()`.
pub extern "C" fn destroy(this: GuestPtr<Exception>) {
    field!(this, Exception.vfptr).write(exception_vftable());
    stdexcept::destroy(message(this), heap::release);
}

/// `const char *exception::what() const`.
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
        let before = this.cast::<usize>().sub(1);
        let count = before.cast::<u32>().read() as usize;
        (0..count).rev().for_each(|i| destroy(this.add(i)));
        before.cast()
    };
    if flags & 1 != 0 {
        heap::release(block);
    }
    block
}

/// A block for a copied message.
fn copy_of(size: usize) -> GuestPtr<u8> {
    heap::alloc(size, false)
}

// `exception::vftable` (the destructor, `what`), after its run-time type
// information: the complete object locator, whose words are addresses on x86
// and RVAs on x64.
#[cfg(all(windows, target_arch = "x86"))]
core::arch::global_asm!(
    r#"
    .data
    .p2align 2
minwine_exception_type:
    .long _minwine_type_info_vftable, 0
    .asciz ".?AVexception@@"
    .p2align 2
minwine_exception_base:
    .long minwine_exception_type, 0, 0, -1, 0, 0
minwine_exception_bases:
    .long minwine_exception_base
minwine_exception_hierarchy:
    .long 0, 0, 1, minwine_exception_bases
minwine_exception_locator:
    .long 0, 0, 0, minwine_exception_type, minwine_exception_hierarchy
    // The word before the vftable.
    .long minwine_exception_locator
    .globl _minwine_exception_vftable
_minwine_exception_vftable:
    .long _minwine_exception_delete, _minwine_exception_what
    .text
"#
);
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    r#"
    .data
    .p2align 3
    .quad 0
minwine_exception_type_info_vftable:
    .quad 0
minwine_exception_type:
    .quad minwine_exception_type_info_vftable, 0
    .asciz ".?AVexception@@"
    .p2align 2
minwine_exception_base:
    .rva minwine_exception_type
    .long 0, 0, -1, 0, 0
minwine_exception_bases:
    .rva minwine_exception_base
minwine_exception_hierarchy:
    .long 0, 0, 1
    .rva minwine_exception_bases
minwine_exception_locator:
    .long 1, 0, 0
    .rva minwine_exception_type
    .rva minwine_exception_hierarchy
    .rva minwine_exception_locator
    .p2align 3
    .quad minwine_exception_locator
    .globl minwine_exception_vftable
minwine_exception_vftable:
    .quad {delete}, {what}
    .text
"#,
    delete = sym delete,
    what = sym what,
);
