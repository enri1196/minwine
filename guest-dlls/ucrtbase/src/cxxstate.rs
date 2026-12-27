//! The C++ runtime's other names in ucrtbase (D1271): what vcruntime140
//! exports too, over ucrtbase's own exception block and state (D913), and
//! the thread's `set_unexpected` and `_set_se_translator` handlers.

use core::sync::atomic::{AtomicU64, Ordering};

use crt::abi::ThreadExceptionBlock;
use crt::cxxeh::rtti::Arch;
use crt::cxxeh::{Mem, rtti};
use guest_common::field;
use guest_common::ptr::{GuestPtr, cdecl, copy, read_ptr};
use nt_types::Ptr;

use crate::errno::{self, Ptd};

/// The program's memory, under the guest-pointer contract (D14).
struct Guest;

impl Mem for Guest {
    fn read(&self, addr: u64, buf: &mut [u8]) -> bool {
        copy(buf.as_mut_ptr() as u64, addr, buf.len() as u64);
        true
    }
}

fn block() -> GuestPtr<ThreadExceptionBlock> {
    GuestPtr::new(errno::cxx_block())
}

/// `void **__current_exception(void)`: where the thread's current exception
/// record pointer is, vcruntime140's (D168) for ucrtbase's own handler.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception() -> u64 {
    block().addr()
}

/// `void **__current_exception_context(void)`: where its context pointer is.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception_context() -> u64 {
    field!(block(), ThreadExceptionBlock.context).addr()
}

/// `int *__processing_throw(void)`: where the thread's count of exceptions
/// between their throw and their handler is, which `__uncaught_exceptions`
/// reads. The count is a zero-extended 64-bit word whose low half this names.
#[unsafe(no_mangle)]
pub extern "C" fn __processing_throw() -> u64 {
    field!(block(), ThreadExceptionBlock.unwinding).addr()
}

/// `int __uncaught_exceptions(void)`: vcruntime140's (D796), over ucrtbase's
/// count.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exceptions() -> i32 {
    GuestPtr::<i32>::new(__processing_throw()).read()
}

/// `void **__pxcptinfoptrs(void)`: where the `EXCEPTION_POINTERS` of the
/// exception whose signal handler runs are (`_pxcptinfoptrs`, Learn
/// "signal"); NULL outside one.
#[unsafe(no_mangle)]
pub extern "C" fn __pxcptinfoptrs() -> u64 {
    field!(errno::ptd(), Ptd.exception_pointers).addr()
}

/// `size_t __std_type_info_hash(const __std_type_info_data *data)`:
/// vcruntime140's (D772).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_hash(data: Ptr) -> u64 {
    rtti::type_info_hash(&Guest, Arch::OWN, nt_types::wide(data)).unwrap_or_else(vcruntime_eh::bad)
}

/// `int __std_type_info_compare(const __std_type_info_data *lhs, const
/// __std_type_info_data *rhs)`: vcruntime140's (D772).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_compare(lhs: Ptr, rhs: Ptr) -> i32 {
    rtti::type_info_compare(&Guest, Arch::OWN, nt_types::wide(lhs), nt_types::wide(rhs))
        .unwrap_or_else(vcruntime_eh::bad)
}

/// What cannot be raised yet ends the process visibly (`limit rtti-throw`,
/// D772): `std::bad_cast`, `std::bad_typeid`.
fn throw_unsupported() -> ! {
    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
}

/// `PVOID __RTDynamicCast(PVOID inptr, LONG VfDelta, PVOID SrcType, PVOID
/// TargetType, BOOL isReference)`: vcruntime140's (D772), with its limit: a
/// failed reference cast ends the process.
#[unsafe(no_mangle)]
pub extern "C" fn __RTDynamicCast(inptr: Ptr, vf_delta: i32, src: Ptr, target: Ptr, is_reference: i32) -> u64 {
    let inptr = nt_types::wide(inptr);
    if inptr == 0 {
        return 0;
    }
    let found = rtti::dynamic_cast(&Guest, Arch::OWN, inptr, vf_delta, nt_types::wide(src), nt_types::wide(target))
        .unwrap_or_else(vcruntime_eh::bad);
    match found {
        Some(p) => p,
        None if is_reference != 0 => throw_unsupported(),
        None => 0,
    }
}

/// `PVOID __RTtypeid(PVOID inptr)`: vcruntime140's (D907), with its limit:
/// NULL ends the process.
#[unsafe(no_mangle)]
pub extern "C" fn __RTtypeid(inptr: Ptr) -> u64 {
    let inptr = nt_types::wide(inptr);
    if inptr == 0 {
        throw_unsupported();
    }
    rtti::type_id(&Guest, Arch::OWN, inptr).unwrap_or_else(vcruntime_eh::bad)
}

/// `PVOID __RTCastToVoid(PVOID inptr)`: `dynamic_cast<void *>`, the complete
/// object of the polymorphic sub-object at `inptr`; NULL for NULL.
#[unsafe(no_mangle)]
pub extern "C" fn __RTCastToVoid(inptr: Ptr) -> u64 {
    let inptr = nt_types::wide(inptr);
    if inptr == 0 {
        return 0;
    }
    rtti::cast_to_void(&Guest, Arch::OWN, inptr).unwrap_or_else(vcruntime_eh::bad)
}

/// `int _is_exception_typeof(const type_info &type, struct
/// _EXCEPTION_POINTERS *ep)` (`eh.h`): 1 when the C++ exception `ep` is for
/// has `type` among the types a handler could catch it as, else 0. An
/// exception that is not a C++ one ends the process as `terminate` does
/// (native run 51923981536, D1402); so do a NULL `ep` and a `throw;`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn _is_exception_typeof(type_info: Ptr, pointers: Ptr) -> i32 {
    let pointers = nt_types::wide(pointers);
    if pointers == 0 {
        crate::exit::terminate();
    }
    // `EXCEPTION_POINTERS.ExceptionRecord`, its first pointer.
    match vcruntime_eh::is_type_of(read_ptr(pointers), nt_types::wide(type_info)) {
        Some(found) => found.into(),
        None => crate::exit::terminate(),
    }
}

/// `_set_purecall_handler`'s handler; 0 for the default. One per process
/// (Learn "_get_purecall_handler, _set_purecall_handler").
static PURECALL_HANDLER: AtomicU64 = AtomicU64::new(0);

/// `_purecall_handler _set_purecall_handler(_purecall_handler function)`:
/// the handler `_purecall` runs before it ends the process; the previous one
/// is returned, NULL restores the default.
#[unsafe(no_mangle)]
pub extern "C" fn _set_purecall_handler(function: Ptr) -> u64 {
    PURECALL_HANDLER.swap(nt_types::wide(function), Ordering::AcqRel)
}

/// `_purecall_handler _get_purecall_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_purecall_handler() -> u64 {
    PURECALL_HANDLER.load(Ordering::Acquire)
}

/// Run the purecall handler, if one is set. It may leave by an exception or
/// a `longjmp`.
pub(crate) fn run_purecall_handler() {
    let handler = _get_purecall_handler();
    if handler != 0 {
        cdecl::call0(handler);
    }
}

/// `unexpected_handler set_unexpected(unexpected_handler func)`: the calling
/// thread's handler (Learn `set_unexpected`), the previous one returned.
#[unsafe(no_mangle)]
pub extern "C" fn set_unexpected(func: Ptr) -> u64 {
    let slot = field!(block(), ThreadExceptionBlock.unexpected);
    let old = slot.read();
    slot.write(nt_types::wide(func));
    old
}

/// `unexpected_handler _get_unexpected(void)`: the default one where none is
/// set, which is not NULL (native run 51923981536, D1402). That it is
/// `terminate`, Learn's default of `unexpected`, is inferred.
#[unsafe(no_mangle)]
pub extern "C" fn _get_unexpected() -> u64 {
    match field!(block(), ThreadExceptionBlock.unexpected).read() {
        0 => crate::exit::terminate as extern "C" fn() -> ! as usize as u64,
        handler => handler,
    }
}

/// `void unexpected(void)`: the thread's `set_unexpected` handler, then
/// `terminate` (Learn "unexpected (CRT)").
#[unsafe(no_mangle)]
pub extern "C" fn unexpected() -> ! {
    let handler = field!(block(), ThreadExceptionBlock.unexpected).read();
    if handler != 0 {
        cdecl::call0(handler);
    }
    crate::exit::terminate()
}

/// `_se_translator_function _set_se_translator(_se_translator_function)`:
/// the calling thread's function that ucrtbase's `__CxxFrameHandler3` calls
/// for a structured exception that reaches a `try` block compiled with
/// `/EHa` (Learn "_set_se_translator": "each new thread has its own
/// translator function"); the previous one is returned.
#[unsafe(no_mangle)]
pub extern "C" fn _set_se_translator(function: Ptr) -> u64 {
    let slot = field!(errno::ptd(), Ptd.se_translator);
    let old = slot.read();
    slot.write(nt_types::wide(function));
    old
}

/// The calling thread's translator, 0 for none.
pub(crate) fn se_translator() -> u64 {
    field!(errno::ptd(), Ptd.se_translator).read()
}
