//! The exceptions msvcp140 throws, and the pieces they need (D169):
//!
//! - the `_X*` throwers, `_Throw_Cpp_error` and `ios_base::failure`, as
//!   objects of `vcruntime_exception.h`'s, `stdexcept`'s and
//!   `system_error`'s layouts in our frame, raised through vcruntime140's
//!   `_CxxThrowException` with the ThrowInfo graphs of `ptr`;
//! - their virtual functions and copy constructors;
//! - `generic_category()` and `iostream_category()` objects, whose
//!   `message()` returns a Microsoft-layout `std::string`;
//! - `_Syserror_map` and `_Winerror_map` (`crt::syserr`).

use core::ffi::CStr;

use crt::abi::{StdExceptionData, ThrowInfo};
use guest_common::atomic::Atomic;
use guest_common::field;
use guest_common::ptr::GuestSlice;
use nt_types::{NtStatus, Ptr, narrow, wide};

use crate::layout::{
    CategoryVtbl, ErrorCategory, ErrorCode, Exception, ExceptionVtbl, NewHandler, Obj, RegexError, StdString,
    SystemError,
};
use crate::ptr::{Function, GuestPtr, StaticObj, c_str, copy, strlen};
use crate::{alloc, imports, ptr};

const BAD_ALLOCATION: &CStr = c"bad allocation";
const UNKNOWN_ERROR: &CStr = c"unknown error";
const IOSTREAM_STREAM_ERROR: &CStr = c"iostream stream error";

/// `io_errc::stream`.
const IO_ERRC_STREAM: i32 = 1;
/// `error_category::_Addr` of the generic, iostream and system categories.
const GENERIC_ADDR: Ptr = 3;
const IOSTREAM_ADDR: Ptr = 5;
const SYSTEM_ADDR: Ptr = 7;

/// The category objects, constructed at attach.
static GENERIC_CATEGORY: StaticObj<ErrorCategory> = StaticObj::new();
static IOSTREAM_CATEGORY: StaticObj<ErrorCategory> = StaticObj::new();
static SYSTEM_CATEGORY: StaticObj<ErrorCategory> = StaticObj::new();

impl Obj<ErrorCategory> {
    fn construct(self, vt: GuestPtr<CategoryVtbl>, addr: Ptr) {
        field!(*self, ErrorCategory.vfptr).write(vt);
        field!(*self, ErrorCategory.addr).write(addr);
    }

    /// `error_category::operator==`.
    fn same_as(self, other: Obj<ErrorCategory>) -> bool {
        field!(*self, ErrorCategory.addr).read() == field!(*other, ErrorCategory.addr).read()
    }
}

/// The `errc` texts of `_Syserror_map`, NUL-terminated, built at attach,
/// and the address of each by `errc` value.
const TEXT_SPACE: usize = 3072;
const ERRC_MAX: usize = 141;
static TEXTS: StaticObj<[u8; TEXT_SPACE]> = StaticObj::new();
static TEXT_AT: [Atomic<GuestPtr<u8>>; ERRC_MAX] = [const { Atomic::zero() }; ERRC_MAX];

/// Build the category objects and the texts (process attach).
pub fn attach() {
    GENERIC_CATEGORY.obj().construct(ptr::vt_generic_category(), GENERIC_ADDR);
    IOSTREAM_CATEGORY.obj().construct(ptr::vt_iostream_category(), IOSTREAM_ADDR);
    SYSTEM_CATEGORY.obj().construct(ptr::vt_system_category(), SYSTEM_ADDR);
    let texts = TEXTS.obj().cast::<u8>();
    let mut at = 0usize;
    for &(v, name) in crt::syserr::ERRC {
        if at + name.len() + 1 > TEXT_SPACE || v as usize >= ERRC_MAX {
            break;
        }
        let mut b = [0u8; crt::syserr::MESSAGE_MAX];
        let n = crt::syserr::errc_message(v, &mut b);
        GuestSlice::new(texts.add(at), n).copy_from(&b[..n]);
        TEXT_AT[v as usize].store(texts.add(at));
        at += n + 1;
    }
}

/// `const char *_Syserror_map(int)`: the generic category's text (D169).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Syserror_map@std@@YAPEBDH@Z"))]
pub extern "C" fn syserror_map(e: i32) -> GuestPtr<u8> {
    match usize::try_from(e).ok().and_then(|e| TEXT_AT.get(e)).map(Atomic::load) {
        Some(text) if !text.is_null() => text,
        _ => c_str(UNKNOWN_ERROR),
    }
}

/// `int _Winerror_map(int)`: the generic condition of a Win32 error, or 0
/// (D169).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Winerror_map@std@@YAHH@Z"))]
pub extern "C" fn winerror_map(e: i32) -> i32 {
    crt::syserr::winerror_to_errc(e)
}

// ------------------------------------------------------------ throwing

/// Throw the object (an [`Exception`] or a [`SystemError`] in our frame).
fn throw<T>(mut obj: T, info: GuestPtr<ThrowInfo>) -> ! {
    imports::_CxxThrowException(GuestPtr::of(&mut obj).cast(), info);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `throw;`: rethrow the current exception.
pub fn rethrow() -> ! {
    imports::_CxxThrowException(GuestPtr::null(), GuestPtr::null());
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `__std_exception_data` `{what, do_free}`, its hole zero.
fn data(what: GuestPtr<u8>, do_free: u8) -> StdExceptionData {
    StdExceptionData { what: narrow(what.addr()), do_free, _pad0: [0; _] }
}

/// An `exception`, or a class of its layout, with vftable `vt`.
impl Exception {
    /// One with no message.
    fn new(vt: GuestPtr<ExceptionVtbl>) -> Exception {
        Exception::with_text(vt, GuestPtr::null())
    }

    /// One whose message is `text`, which stays where it is.
    fn with_text(vt: GuestPtr<ExceptionVtbl>, text: GuestPtr<u8>) -> Exception {
        Exception { vfptr: vt, data: data(text, 0) }
    }

    /// `exception(const char *msg)`: with a copy of `msg` of its own
    /// (`__std_exception_copy` of `{msg, true}`).
    fn with_copy(vt: GuestPtr<ExceptionVtbl>, msg: GuestPtr<u8>) -> Exception {
        let mut obj = Exception::new(vt);
        let mut from = data(msg, 1);
        imports::__std_exception_copy(GuestPtr::of(&mut from), GuestPtr::of(&mut obj.data));
        obj
    }
}

/// `{value, category}`, its hole zero.
fn error_code(value: i32, category: Obj<ErrorCategory>) -> ErrorCode {
    ErrorCode { myval: value, _pad0: [0; _], mycat: category }
}

/// `throw bad_alloc()`, which internal allocation failures use too.
pub fn bad_alloc() -> ! {
    throw(Exception::with_text(ptr::vt_bad_alloc(), c_str(BAD_ALLOCATION)), ptr::ti_bad_alloc())
}

/// `[[noreturn]] void _Xbad_alloc()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xbad_alloc@std@@YAXXZ"))]
pub extern "C" fn x_bad_alloc() -> ! {
    bad_alloc()
}

/// `[[noreturn]] void _Xlength_error(const char*)`: `length_error(msg)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xlength_error@std@@YAXPEBD@Z"))]
pub extern "C" fn x_length_error(msg: GuestPtr<u8>) -> ! {
    throw(Exception::with_copy(ptr::vt_length_error(), msg), ptr::ti_length_error())
}

/// `[[noreturn]] void _Xout_of_range(const char*)`: `out_of_range(msg)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xout_of_range@std@@YAXPEBD@Z"))]
pub extern "C" fn x_out_of_range(msg: GuestPtr<u8>) -> ! {
    throw(Exception::with_copy(ptr::vt_out_of_range(), msg), ptr::ti_out_of_range())
}

/// `[[noreturn]] void _Xinvalid_argument(const char*)` (D881):
/// `invalid_argument(msg)`, a `logic_error`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xinvalid_argument@std@@YAXPEBD@Z"))]
pub extern "C" fn x_invalid_argument(msg: GuestPtr<u8>) -> ! {
    throw(Exception::with_copy(ptr::vt_invalid_argument(), msg), ptr::ti_invalid_argument())
}

/// `throw runtime_error(msg)` (D881).
pub fn runtime_error(msg: &'static CStr) -> ! {
    throw(Exception::with_copy(ptr::vt_runtime_error(), c_str(msg)), ptr::ti_runtime_error())
}

/// `[[noreturn]] void _Xbad_function_call()`: `bad_function_call()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xbad_function_call@std@@YAXXZ"))]
pub extern "C" fn x_bad_function_call() -> ! {
    throw(Exception::new(ptr::vt_bad_function_call()), ptr::ti_bad_function_call())
}

/// `[[noreturn]] void _Throw_Cpp_error(int)`: `system_error` with the
/// generic condition `xthreads.h`'s code names; what() is the condition's
/// message twice, as `system_error(error_code, const char *)` joins the
/// two (D1177).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Throw_Cpp_error@std@@YAXH@Z"))]
pub extern "C" fn throw_cpp_error(code: i32) -> ! {
    // _DEVICE_OR_RESOURCE_BUSY .. _RESOURCE_UNAVAILABLE_TRY_AGAIN.
    const ERRC: [i32; 7] = [16, 22, 3, 12, 1, 36, 11];
    let Some(&e) = ERRC.get(code as usize) else { guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED) };
    let mut text = [0u8; crt::syserr::MESSAGE_MAX];
    let n = crt::syserr::errc_message(e, &mut text);
    let obj = SystemError {
        exception: described(ptr::vt_system_error(), &text[..n], &text[..n]),
        code: error_code(e, GENERIC_CATEGORY.obj()),
    };
    throw(obj, ptr::ti_system_error())
}

/// A `_System_error`, whose what() is `msg + ": " + message`.
fn described(vt: GuestPtr<ExceptionVtbl>, msg: &[u8], message: &[u8]) -> Exception {
    let mut text = [0u8; 2 * crt::syserr::MESSAGE_MAX + 3];
    let end = text.len() - 1;
    for (to, &c) in text[..end].iter_mut().zip(msg.iter().chain(b": ").chain(message)) {
        *to = c;
    }
    Exception::with_copy(vt, GuestPtr::of(&mut text).cast())
}

/// `throw ios_base::failure(msg)`: `system_error(io_errc::stream, msg)`,
/// whose what() is `msg + ": " + "iostream stream error"`.
pub fn failure(msg: &[u8]) -> ! {
    let obj = SystemError {
        exception: described(ptr::vt_failure(), msg, IOSTREAM_STREAM_ERROR.to_bytes()),
        code: error_code(IO_ERRC_STREAM, IOSTREAM_CATEGORY.obj()),
    };
    throw(obj, ptr::ti_failure())
}

// ------------------------------------------- the exceptions' functions

/// `~exception()` (the ThrowInfo's `pmfnUnwind`): free an owned message.
pub extern "C" fn exc_dtor(this: Obj<Exception>) {
    imports::__std_exception_destroy(field!(*this, Exception.data));
}

/// The scalar deleting destructor of every exception class here.
pub extern "C" fn exc_del(this: Obj<Exception>, flags: u32) -> Obj<Exception> {
    exc_dtor(this);
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// `exception::what()`: the message, or "Unknown exception".
pub extern "C" fn exc_what(this: Obj<Exception>) -> GuestPtr<u8> {
    match field!(*this, Exception.data).read().what {
        0 => c_str(c"Unknown exception"),
        what => GuestPtr::new(wide(what)),
    }
}

/// `bad_function_call::what()` (`functional`).
pub extern "C" fn bfc_what(_this: Obj<Exception>) -> GuestPtr<u8> {
    c_str(c"bad function call")
}

/// The copy constructors: `self`, not constructed yet, becomes an object
/// with vftable `vt` and what `src` holds.
impl Obj<Exception> {
    fn copy_construct(self, src: Obj<Exception>, vt: GuestPtr<ExceptionVtbl>) {
        field!(*self, Exception.vfptr).write(vt);
        // Both words of `__std_exception_data`, the hole included, as before.
        field!(*self, Exception.data).write(data(GuestPtr::null(), 0));
        imports::__std_exception_copy(field!(*src, Exception.data), field!(*self, Exception.data));
    }
}

impl Obj<SystemError> {
    fn copy_construct(self, src: Obj<SystemError>, vt: GuestPtr<ExceptionVtbl>) {
        self.base().copy_construct(src.base(), vt);
        field!(*self, SystemError.code).write(field!(*src, SystemError.code).read());
    }
}

impl Obj<RegexError> {
    fn copy_construct(self, src: Obj<RegexError>, vt: GuestPtr<ExceptionVtbl>) {
        self.base().copy_construct(src.base(), vt);
        field!(*self, RegexError.err).write(field!(*src, RegexError.err).read());
        field!(*self, RegexError._pad0).write([0; _]);
    }
}

/// `copies! { function: Class = vftable; … }`: the copy constructors that
/// the ThrowInfo graphs name.
macro_rules! copies {
    ($($name:ident: $class:ty = $vt:ident;)*) => {$(
        pub extern "C" fn $name(this: Obj<$class>, src: Obj<$class>) -> Obj<$class> {
            this.copy_construct(src, ptr::$vt());
            this
        }
    )*};
}

copies! {
    copy_exception: Exception = vt_exception;
    copy_bad_alloc: Exception = vt_bad_alloc;
    copy_logic_error: Exception = vt_logic_error;
    copy_length_error: Exception = vt_length_error;
    copy_out_of_range: Exception = vt_out_of_range;
    copy_invalid_argument: Exception = vt_invalid_argument;
    copy_bad_function_call: Exception = vt_bad_function_call;
    copy_runtime_error: Exception = vt_runtime_error;
    copy_system_error_base: SystemError = vt_system_error_base;
    copy_system_error: SystemError = vt_system_error;
    copy_failure: SystemError = vt_failure;
    copy_future_error: SystemError = vt_future_error;
    copy_bad_exception: Exception = vt_bad_exception;
    copy_regex_error: RegexError = vt_regex_error;
    copy_overflow_error: Exception = vt_overflow_error;
}

/// The vftable entry of our TypeDescriptors' `type_info`: never called,
/// since TypeDescriptors are never destroyed.
pub extern "C" fn type_info_del(_this: GuestPtr<u8>, _flags: u32) -> GuestPtr<u8> {
    guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED)
}

// ------------------------------------------------------- the categories

/// A `std::string` at `ret` (`xstring`): the text of `s` (`n` bytes) in
/// the 16-byte buffer, or in a `malloc` block of capacity `n | 15`.
fn make_string(ret: GuestPtr<StdString>, s: GuestPtr<u8>, n: usize) -> GuestPtr<StdString> {
    let bx = field!(ret, StdString.bx);
    let (text, capacity) = if n < 16 {
        (bx.cast::<u8>(), 15)
    } else {
        let Some(p) = alloc::block::<u8>((n | 15) + 1) else { bad_alloc() };
        (p, n | 15)
    };
    copy(text, s, n);
    text.add(n).write(0);
    if n >= 16 {
        // `_Bx` holds the pointer.
        bx.cast::<GuestPtr<u8>>().write(text);
    }
    field!(ret, StdString.mysize).write(n as Ptr);
    field!(ret, StdString.myres).write(capacity as Ptr);
    ret
}

/// The categories are static objects: nothing to free.
pub extern "C" fn cat_del(this: Obj<ErrorCategory>, _flags: u32) -> Obj<ErrorCategory> {
    this
}

pub extern "C" fn generic_name(_this: Obj<ErrorCategory>) -> GuestPtr<u8> {
    c_str(c"generic")
}

pub extern "C" fn iostream_name(_this: Obj<ErrorCategory>) -> GuestPtr<u8> {
    c_str(c"iostream")
}

fn message_string(ret: GuestPtr<StdString>, text: GuestPtr<u8>) -> GuestPtr<StdString> {
    make_string(ret, text, strlen(text))
}

/// `string message(int) const`: `_Syserror_map`'s text.
pub extern "C" fn generic_message(_this: Obj<ErrorCategory>, ret: GuestPtr<StdString>, e: i32) -> GuestPtr<StdString> {
    message_string(ret, syserror_map(e))
}

/// The iostream category's `message`: "iostream stream error" for
/// `io_errc::stream`, the generic text otherwise.
pub extern "C" fn iostream_message(_this: Obj<ErrorCategory>, ret: GuestPtr<StdString>, e: i32) -> GuestPtr<StdString> {
    message_string(ret, if e == IO_ERRC_STREAM { c_str(IOSTREAM_STREAM_ERROR) } else { syserror_map(e) })
}

/// `error_condition default_error_condition(int) const`: `{e, *this}`.
pub extern "C" fn cat_condition(this: Obj<ErrorCategory>, ret: GuestPtr<ErrorCode>, e: i32) -> GuestPtr<ErrorCode> {
    // The whole `error_condition`, its hole zero, as before.
    ret.write(error_code(e, this));
    ret
}

/// `bool equivalent(const error_code&, int) const`.
pub extern "C" fn cat_equiv_code(this: Obj<ErrorCategory>, code: GuestPtr<ErrorCode>, e: i32) -> bool {
    this.same_as(field!(code, ErrorCode.mycat).read()) && field!(code, ErrorCode.myval).read() == e
}

/// `bool equivalent(int, const error_condition&) const`:
/// `default_error_condition(e) == cond`.
pub extern "C" fn cat_equiv_cond(this: Obj<ErrorCategory>, e: i32, cond: GuestPtr<ErrorCode>) -> bool {
    let mut c = error_code(0, Obj::null());
    field!(this.vtbl(), CategoryVtbl.default_error_condition).read().call(this, (GuestPtr::of(&mut c), e));
    c.myval == field!(cond, ErrorCode.myval).read() && c.mycat.same_as(field!(cond, ErrorCode.mycat).read())
}

/// The handler `std::get_new_handler` returns (D796). msvcp140's own
/// `set_new_handler` would store it; that export is not provided yet, so
/// it stays NULL and a program that never set one sees none, as Learn's
/// "get_new_handler" (the current `new_handler`) requires.
static NEW_HANDLER: Atomic<GuestPtr<NewHandler>> = Atomic::zero();

/// `new_handler get_new_handler() noexcept` (D796).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?get_new_handler@std@@YAP6AXXZXZ"))]
pub extern "C" fn get_new_handler() -> Function<NewHandler> {
    Function::new(NEW_HANDLER.load().addr())
}

/// `bool uncaught_exception() noexcept` (D796), Learn "uncaught_exception":
/// true only while a thrown exception is being processed; vcruntime140's
/// `__uncaught_exception()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?uncaught_exception@std@@YA_NXZ"))]
pub extern "C" fn uncaught_exception() -> bool {
    imports::__uncaught_exception() != 0
}

/// `int uncaught_exceptions() noexcept` (C++17): how many exceptions are
/// being processed. minwine's frame handler tells only whether one is
/// (`__uncaught_exception`), so this answers 0 or 1; a second exception
/// thrown while another unwinds is not counted.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?uncaught_exceptions@std@@YAHXZ"))]
pub extern "C" fn uncaught_exceptions() -> i32 {
    i32::from(imports::__uncaught_exception() != 0)
}

// ------------------------------------------------------------ D906

/// `_Future_error_map`'s texts, by `future_errc` (1 to 4).
static FUTURE_TEXTS: [&CStr; 4] =
    [c"broken promise", c"future already retrieved", c"promise already satisfied", c"no state"];
/// `regex_error::_Stringify`'s texts, by `error_type` (0 to 14).
static REGEX_TEXTS: [&CStr; 15] = [
    c"regex_error(error_collate): The expression contained an invalid collating element name.",
    c"regex_error(error_ctype): The expression contained an invalid character class name.",
    c"regex_error(error_escape): The expression contained an invalid escaped character, or a trailing escape.",
    c"regex_error(error_backref): The expression contained an invalid back reference.",
    c"regex_error(error_brack): The expression contained mismatched [ and ].",
    c"regex_error(error_paren): The expression contained mismatched ( and ).",
    c"regex_error(error_brace): The expression contained mismatched { and }.",
    c"regex_error(error_badbrace): The expression contained an invalid range in a {} expression.",
    c"regex_error(error_range): The expression contained an invalid character range, such as [b-a] in most encodings.",
    c"regex_error(error_space): There was insufficient memory to convert the expression into a finite state machine.",
    c"regex_error(error_badrepeat): One of *?+{ was not preceded by a valid regular expression.",
    c"regex_error(error_complexity): The complexity of an attempted match against a regular expression exceeded a pre-set level.",
    c"regex_error(error_stack): There was insufficient memory to determine whether the regular expression could match the specified character sequence.",
    c"regex_error(error_parse)",
    c"regex_error(error_syntax)",
];

/// `system_category().name()`: "system".
pub extern "C" fn system_name(_this: Obj<ErrorCategory>) -> GuestPtr<u8> {
    c_str(c"system")
}

/// The system message of Win32 error `e` (`FormatMessageA` from the
/// system, inserts ignored) into `buf` without its trailing white space;
/// its length, 0 if there is none.
fn system_text(e: i32, buf: &mut [u8; 512]) -> usize {
    const FROM_SYSTEM: u32 = 0x1000;
    const IGNORE_INSERTS: u32 = 0x200;
    let (flags, size) = (FROM_SYSTEM | IGNORE_INSERTS, buf.len() as u32);
    let to = GuestPtr::of(buf).cast();
    let n = imports::FormatMessageA(flags, GuestPtr::null(), e as u32, 0, to, size, GuestPtr::null());
    let mut n = (n as usize).min(buf.len() - 1);
    while n > 0 && matches!(buf[n - 1], b' ' | b'\t' | b'\r' | b'\n') {
        n -= 1;
    }
    buf[n] = 0;
    n
}

/// `system_category().message(e)`: the system's text for the Win32 error,
/// or "unknown error" (the STL's `_System_error_message`).
pub extern "C" fn system_message(_this: Obj<ErrorCategory>, ret: GuestPtr<StdString>, e: i32) -> GuestPtr<StdString> {
    let mut buf = [0u8; 512];
    let n = system_text(e, &mut buf);
    if n == 0 {
        return message_string(ret, c_str(UNKNOWN_ERROR));
    }
    make_string(ret, GuestPtr::of(&mut buf).cast(), n)
}

/// `system_category().default_error_condition(e)`: the generic condition
/// `_Winerror_map` names, else `{e, system_category()}`.
pub extern "C" fn system_condition(this: Obj<ErrorCategory>, ret: GuestPtr<ErrorCode>, e: i32) -> GuestPtr<ErrorCode> {
    let g = winerror_map(e);
    ret.write(if g != 0 { error_code(g, GENERIC_CATEGORY.obj()) } else { error_code(e, this) });
    ret
}

/// `[[noreturn]] void _XGetLastError()`: `system_error(error_code(
/// GetLastError(), system_category()))`, whose `what()` is the
/// category's message (the STL's `xonce.cpp`).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_XGetLastError@std@@YAXXZ"))]
pub extern "C" fn x_get_last_error() -> ! {
    let e = imports::RtlGetLastWin32Error() as i32;
    let mut buf = [0u8; 512];
    let n = system_text(e, &mut buf);
    let text = if n == 0 { c_str(UNKNOWN_ERROR) } else { GuestPtr::of(&mut buf).cast() };
    let obj = SystemError {
        exception: Exception::with_copy(ptr::vt_system_error(), text),
        code: error_code(e, SYSTEM_CATEGORY.obj()),
    };
    throw(obj, ptr::ti_system_error())
}

/// `[[noreturn]] void _Throw_future_error(const error_code &)`:
/// `future_error(code)`, a `logic_error` whose `what()` is
/// `_Future_error_map`'s text for the code's value (empty for another).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Throw_future_error@std@@YAXAEBVerror_code@1@@Z"))]
pub extern "C" fn throw_future_error(code: GuestPtr<ErrorCode>) -> ! {
    let code = code.read();
    let text = match code.myval {
        v @ 1..=4 => FUTURE_TEXTS[v as usize - 1],
        _ => c"",
    };
    let exception = Exception::with_text(ptr::vt_future_error(), c_str(text));
    throw(SystemError { exception, code }, ptr::ti_future_error())
}

/// `[[noreturn]] void _Xregex_error(regex_constants::error_type)`:
/// `regex_error(code)`, a `runtime_error` with `_Stringify(code)`'s text.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xregex_error@std@@YAXW4error_type@regex_constants@1@@Z"))]
pub extern "C" fn x_regex_error(code: i32) -> ! {
    let text = REGEX_TEXTS.get(code as u32 as usize).copied().unwrap_or(c"regex_error");
    let exception = Exception::with_copy(ptr::vt_regex_error(), c_str(text));
    throw(RegexError { exception, err: code, _pad0: [0; _] }, ptr::ti_regex_error())
}

/// `throw bad_exception()` (`rethrow_exception` of a null pointer).
pub fn bad_exception() -> ! {
    throw(Exception::with_text(ptr::vt_bad_exception(), c_str(c"bad exception")), ptr::ti_bad_exception())
}

/// `bad_alloc`'s message, for the `exception_ptr` an allocation failure
/// gives.
pub fn bad_allocation_text() -> GuestPtr<u8> {
    c_str(BAD_ALLOCATION)
}

// ------------------------------------------------------------ D911

/// `[[noreturn]] void _Xoverflow_error(const char *)`:
/// `overflow_error(msg)`, a `runtime_error`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xoverflow_error@std@@YAXPEBD@Z"))]
pub extern "C" fn x_overflow_error(msg: GuestPtr<u8>) -> ! {
    throw(Exception::with_copy(ptr::vt_overflow_error(), msg), ptr::ti_overflow_error())
}
