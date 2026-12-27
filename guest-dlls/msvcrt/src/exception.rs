//! The class `exception` msvcrt.dll exports, the base of the C++ exceptions of
//! programs built for the operating system's runtime (D1230): `{vftable,
//! const char *_m_what, int _m_doFree}`. The members' bodies are here;
//! `exception64` and `vc6` have the entries `exports.def` and
//! `exports32.def` export under the x64 and the x86 names.

use crt::abi::StdExceptionData;
use guest_common::field;
use guest_common::ptr::GuestPtr;
use guest_common::stdexcept;
use nt_types::Ptr;

use crate::{heap, ptr};

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 12)]
    /// `class exception`.
    #[repr(C)]
    struct Exception {
        vfptr: Ptr = 0 | 0,
        what: Ptr = 8 | 4,
        /// Whether `what` is the object's own copy.
        do_free: i32 = 16 | 8,
    }
}

const UNKNOWN: &core::ffi::CStr = c"Unknown exception";

/// The object at `this` with the message `what`, shared.
fn construct(this: Ptr, what: Ptr) -> u64 {
    let this = nt_types::wide(this);
    let e = GuestPtr::<Exception>::new(this);
    field!(e, Exception.vfptr).write(nt_types::narrow(ptr::exception_vftable()));
    field!(e, Exception.what).write(what);
    field!(e, Exception.do_free).write(0);
    this
}

/// `__std_exception_data` of the object at `this`: `what` and `do_free`.
fn message(this: Ptr) -> GuestPtr<StdExceptionData> {
    field!(GuestPtr::<Exception>::new(nt_types::wide(this)), Exception.what).cast()
}

/// `exception::exception()`.
pub extern "C" fn default(this: Ptr) -> u64 {
    construct(this, 0)
}

/// `exception::exception(const char *const &what)`: a copy of the text.
pub extern "C" fn from_text(this: Ptr, what: Ptr) -> u64 {
    let r = construct(this, GuestPtr::<Ptr>::new(nt_types::wide(what)).read());
    // The caller's text taken for the object's own is what gets a copy.
    field!(GuestPtr::<Exception>::new(r), Exception.do_free).write(1);
    stdexcept::copy(message(this), message(this), copy_of);
    r
}

/// `exception::exception(const char *const &what, int)`: the text itself.
pub extern "C" fn from_static(this: Ptr, what: Ptr, _: i32) -> u64 {
    construct(this, GuestPtr::<Ptr>::new(nt_types::wide(what)).read())
}

/// `exception::exception(const exception &from)`.
pub extern "C" fn copy(this: Ptr, from: Ptr) -> u64 {
    let r = construct(this, 0);
    stdexcept::copy(message(from), message(this), copy_of);
    r
}

/// `exception &exception::operator=(const exception &from)`.
pub extern "C" fn assign(this: Ptr, from: Ptr) -> u64 {
    if this != from {
        destroy(this);
        copy(this, from);
    }
    nt_types::wide(this)
}

/// `exception::~exception()`.
pub extern "C" fn destroy(this: Ptr) {
    let e = GuestPtr::<Exception>::new(nt_types::wide(this));
    field!(e, Exception.vfptr).write(nt_types::narrow(ptr::exception_vftable()));
    stdexcept::destroy(message(this), |what| heap::release(what.addr()));
}

/// `const char *exception::what() const`.
pub extern "C" fn what(this: Ptr) -> u64 {
    match field!(GuestPtr::<Exception>::new(nt_types::wide(this)), Exception.what).read() {
        0 => UNKNOWN.as_ptr() as u64,
        text => nt_types::wide(text),
    }
}

/// The destructor in the vftable, which `delete` calls: `flags` 1 frees the
/// memory, 2 says that `this` is an array, whose count is in the word before
/// it. The memory's address.
pub extern "C" fn delete(this: Ptr, flags: u32) -> u64 {
    let block = if flags & 2 == 0 {
        destroy(this);
        nt_types::wide(this)
    } else {
        let block = nt_types::wide(this) - size_of::<Ptr>() as u64;
        let first = GuestPtr::<Exception>::new(nt_types::wide(this));
        for i in (0..GuestPtr::<u32>::new(block).read() as usize).rev() {
            destroy(nt_types::narrow(first.add(i).addr()));
        }
        block
    };
    if flags & 1 != 0 {
        heap::release(block);
    }
    block
}

/// A block for a copied message.
fn copy_of(size: usize) -> GuestPtr<u8> {
    GuestPtr::new(heap::alloc(size as u64, false))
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
