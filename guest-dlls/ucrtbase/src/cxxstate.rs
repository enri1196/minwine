//! The C++ runtime's other names in ucrtbase (D1271): what vcruntime140
//! exports too, over ucrtbase's own exception block and state (D913), and
//! the thread's `set_unexpected` and `_set_se_translator` handlers.

use core::ffi::c_void;

use crt::abi::TypeDescriptor;
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::ptr::{FnPtr, GuestPtr};
use guest_common::typeinfo::TypeInfoData;
use nt_types::abi::{ExceptionPointers, ExceptionRecord};
use vcruntime_eh::state::{ThreadState, UnexpectedHandler};
use vcruntime_eh::{Context, Raised, SeTranslator, rtti};

use crate::cxxeh::Ucrt;
use crate::errno::{self, Ptd};
use crate::exit;

/// The calling thread's exception state, ucrtbase's own.
pub(crate) fn state() -> ThreadState {
    ThreadState::of::<Ucrt>()
}

/// `void **__current_exception(void)`: where the thread's current exception
/// record pointer is, vcruntime140's (D168) for ucrtbase's own handler.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception() -> GuestPtr<GuestPtr<ExceptionRecord>> {
    state().current_slot()
}

/// `void **__current_exception_context(void)`: where its context pointer is.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception_context() -> GuestPtr<GuestPtr<Context>> {
    state().context_slot()
}

/// `int *__processing_throw(void)`: where the thread's count of exceptions
/// between their throw and their handler is, which `__uncaught_exceptions`
/// reads. The count is a zero-extended 64-bit word whose low half this names.
#[unsafe(no_mangle)]
pub extern "C" fn __processing_throw() -> GuestPtr<i32> {
    state().uncaught_slot()
}

/// `int __uncaught_exceptions(void)`: vcruntime140's (D796), over ucrtbase's
/// count.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exceptions() -> i32 {
    __processing_throw().read()
}

/// `void **__pxcptinfoptrs(void)`: where the `EXCEPTION_POINTERS` of the
/// exception whose signal handler runs are (`_pxcptinfoptrs`, Learn
/// "signal"); NULL outside one.
#[unsafe(no_mangle)]
pub extern "C" fn __pxcptinfoptrs() -> GuestPtr<GuestPtr<ExceptionPointers>> {
    field!(errno::ptd(), Ptd.exception_pointers)
}

/// `size_t __std_type_info_hash(const __std_type_info_data *data)`:
/// vcruntime140's (D772).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_hash(data: GuestPtr<TypeInfoData>) -> usize {
    rtti::hash(data)
}

/// `int __std_type_info_compare(const __std_type_info_data *lhs, const
/// __std_type_info_data *rhs)`: vcruntime140's (D772).
#[unsafe(no_mangle)]
pub extern "C" fn __std_type_info_compare(lhs: GuestPtr<TypeInfoData>, rhs: GuestPtr<TypeInfoData>) -> i32 {
    rtti::compare(lhs, rhs)
}

/// `PVOID __RTDynamicCast(PVOID inptr, LONG VfDelta, PVOID SrcType, PVOID
/// TargetType, BOOL isReference)`: vcruntime140's (D772), with its limit: a
/// failed reference cast ends the process.
#[unsafe(no_mangle)]
pub extern "C" fn __RTDynamicCast(
    object: GuestPtr<c_void>,
    vf_delta: i32,
    source: GuestPtr<TypeDescriptor>,
    target: GuestPtr<TypeDescriptor>,
    is_reference: i32,
) -> GuestPtr<c_void> {
    rtti::dynamic_cast(object, vf_delta, source, target, is_reference != 0)
}

/// `PVOID __RTtypeid(PVOID inptr)`: vcruntime140's (D907), with its limit:
/// NULL ends the process.
#[unsafe(no_mangle)]
pub extern "C" fn __RTtypeid(object: GuestPtr<c_void>) -> GuestPtr<TypeDescriptor> {
    rtti::type_id(object)
}

/// `PVOID __RTCastToVoid(PVOID inptr)`: `dynamic_cast<void *>`, the complete
/// object of the polymorphic sub-object at `inptr`; NULL for NULL.
#[unsafe(no_mangle)]
pub extern "C" fn __RTCastToVoid(object: GuestPtr<c_void>) -> GuestPtr<c_void> {
    rtti::cast_to_void(object)
}

/// `int _is_exception_typeof(const type_info &type, struct
/// _EXCEPTION_POINTERS *ep)` (`eh.h`): 1 when the C++ exception `ep` is for
/// has `type` among the types a handler could catch it as, else 0. An
/// exception that is not a C++ one ends the process as `terminate` does
/// (native run 51923981536, D1402); so do a NULL `ep` and a `throw;`
/// (inferred).
#[unsafe(no_mangle)]
pub extern "C" fn _is_exception_typeof(
    type_info: GuestPtr<TypeDescriptor>,
    pointers: GuestPtr<ExceptionPointers>,
) -> i32 {
    if pointers.is_null() {
        exit::terminate();
    }
    let record = field!(pointers, ExceptionPointers.exception_record).read();
    let record = GuestPtr::new(nt_types::wide(record)); // raw-address: a plain field of EXCEPTION_POINTERS
    match vcruntime_eh::is_type_of(Raised::at(record), type_info) {
        Some(found) => found.into(),
        None => exit::terminate(),
    }
}

/// `_purecall_handler` (`stdlib.h`).
pub type PurecallHandler = extern "C" fn();

/// `_set_purecall_handler`'s handler; NULL for the default. One per process
/// (Learn "_get_purecall_handler, _set_purecall_handler").
static PURECALL_HANDLER: Atomic<FnPtr<PurecallHandler>> = Atomic::zero();

/// `_purecall_handler _set_purecall_handler(_purecall_handler function)`:
/// the handler `_purecall` runs before it ends the process; the previous one
/// is returned, NULL restores the default.
#[unsafe(no_mangle)]
pub extern "C" fn _set_purecall_handler(function: FnPtr<PurecallHandler>) -> FnPtr<PurecallHandler> {
    PURECALL_HANDLER.swap(function)
}

/// `_purecall_handler _get_purecall_handler(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _get_purecall_handler() -> FnPtr<PurecallHandler> {
    PURECALL_HANDLER.load()
}

/// Run the purecall handler, if one is set. It may leave by an exception or
/// a `longjmp`.
pub(crate) fn run_purecall_handler() {
    if let Some(handler) = PURECALL_HANDLER.load().get() {
        handler.call(());
    }
}

/// `unexpected_handler set_unexpected(unexpected_handler func)`: the calling
/// thread's handler (Learn `set_unexpected`), the previous one returned.
#[unsafe(no_mangle)]
pub extern "C" fn set_unexpected(handler: FnPtr<UnexpectedHandler>) -> FnPtr<UnexpectedHandler> {
    state().replace_unexpected(handler)
}

/// `unexpected_handler _get_unexpected(void)`: the default one where none is
/// set, which is not NULL (native run 51923981536, D1402). That it ends in
/// `terminate`, Learn's default of `unexpected`, is inferred.
#[unsafe(no_mangle)]
pub extern "C" fn _get_unexpected() -> FnPtr<UnexpectedHandler> {
    let handler = state().unexpected();
    if !handler.is_null() {
        return handler;
    }
    // `terminate` itself, which does not return: another type than the handler's.
    FnPtr::new(exit::terminate as extern "C" fn() -> ! as usize as u64) // raw-address: a function of another type
}

/// `void unexpected(void)`: the thread's `set_unexpected` handler, then
/// `terminate` (Learn "unexpected (CRT)").
#[unsafe(no_mangle)]
pub extern "C" fn unexpected() -> ! {
    if let Some(handler) = state().unexpected().get() {
        handler.call(());
    }
    exit::terminate()
}

/// `_se_translator_function _set_se_translator(_se_translator_function)`:
/// the calling thread's function that ucrtbase's `__CxxFrameHandler3` calls
/// for a structured exception that reaches a `try` block compiled with
/// `/EHa` (Learn "_set_se_translator": "each new thread has its own
/// translator function"); the previous one is returned.
#[unsafe(no_mangle)]
pub extern "C" fn _set_se_translator(function: FnPtr<SeTranslator>) -> FnPtr<SeTranslator> {
    let slot = field!(errno::ptd(), Ptd.se_translator);
    let old = slot.read();
    slot.write(function);
    old
}

/// The calling thread's translator, NULL for none.
pub(crate) fn se_translator() -> FnPtr<SeTranslator> {
    field!(errno::ptd(), Ptd.se_translator).read()
}
