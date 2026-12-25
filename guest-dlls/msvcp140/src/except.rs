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

use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crt::abi::StdExceptionData;
use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice, addr_of, copy, strlen, write_ptr};
use nt_types::{NtStatus, narrow, wide};

use crate::layout::{CategorySlot, ErrorCategory, ErrorCode, Exception, RegexError, Slot, StdString, SystemError, vfn};
use crate::{imports, ptr};

static BAD_ALLOCATION: &[u8] = b"bad allocation\0";
static UNKNOWN_EXCEPTION: &[u8] = b"Unknown exception\0";
static BAD_FUNCTION_CALL: &[u8] = b"bad function call\0";
static UNKNOWN_ERROR: &[u8] = b"unknown error\0";
static IOSTREAM_STREAM_ERROR: &[u8] = b"iostream stream error\0";
static GENERIC: &[u8] = b"generic\0";
static IOSTREAM: &[u8] = b"iostream\0";

/// `io_errc::stream`.
const IO_ERRC_STREAM: i32 = 1;
/// `error_category::_Addr` of the generic and iostream categories.
const GENERIC_ADDR: u64 = 3;
const IOSTREAM_ADDR: u64 = 5;

/// The category objects, in atomic words of `error_category`'s size and
/// alignment.
const CATEGORY_WORDS: usize = size_of::<ErrorCategory>() / 8;
const _: () = assert!(size_of::<[AtomicU64; CATEGORY_WORDS]>() == size_of::<ErrorCategory>());
static GENERIC_CATEGORY: [AtomicU64; CATEGORY_WORDS] = [const { AtomicU64::new(0) }; CATEGORY_WORDS];
static IOSTREAM_CATEGORY: [AtomicU64; CATEGORY_WORDS] = [const { AtomicU64::new(0) }; CATEGORY_WORDS];

fn category(c: u64) -> GuestPtr<ErrorCategory> {
    GuestPtr::new(c)
}

/// The `errc` texts of `_Syserror_map`, NUL-terminated, built at attach,
/// and the address of each by `errc` value.
const TEXT_SPACE: usize = 3072;
const ERRC_MAX: usize = 141;
static TEXTS: [AtomicU8; TEXT_SPACE] = [const { AtomicU8::new(0) }; TEXT_SPACE];
static TEXT_AT: [AtomicU64; ERRC_MAX] = [const { AtomicU64::new(0) }; ERRC_MAX];

/// Build the category objects and the texts (process attach).
pub fn attach() {
    let g = category(GENERIC_CATEGORY.as_ptr() as u64);
    field!(g, ErrorCategory.vfptr).put(ptr::vt_generic_category());
    field!(g, ErrorCategory.addr).put(GENERIC_ADDR);
    let i = category(IOSTREAM_CATEGORY.as_ptr() as u64);
    field!(i, ErrorCategory.vfptr).put(ptr::vt_iostream_category());
    field!(i, ErrorCategory.addr).put(IOSTREAM_ADDR);
    let base = TEXTS.as_ptr() as u64;
    let mut at = 0usize;
    for &(v, name) in crt::syserr::ERRC {
        if at + name.len() + 1 > TEXT_SPACE || v as usize >= ERRC_MAX {
            break;
        }
        let mut b = [0u8; crt::syserr::MESSAGE_MAX];
        let n = crt::syserr::errc_message(v, &mut b);
        for (k, &c) in b[..n].iter().enumerate() {
            TEXTS[at + k].store(c, Ordering::Relaxed);
        }
        TEXT_AT[v as usize].store(base + at as u64, Ordering::Relaxed);
        at += n + 1;
    }
}

fn sz(s: &'static [u8]) -> u64 {
    s.as_ptr() as u64
}

/// `const char *_Syserror_map(int)`: the generic category's text (D169).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Syserror_map@std@@YAPEBDH@Z"))]
pub extern "C" fn syserror_map(e: i32) -> u64 {
    if e > 0 && (e as usize) < ERRC_MAX {
        let a = TEXT_AT[e as usize].load(Ordering::Relaxed);
        if a != 0 {
            return a;
        }
    }
    sz(UNKNOWN_ERROR)
}

/// `int _Winerror_map(int)`: the generic condition of a Win32 error, or 0
/// (D169).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Winerror_map@std@@YAHH@Z"))]
pub extern "C" fn winerror_map(e: i32) -> i32 {
    crt::syserr::winerror_to_errc(e)
}

// ------------------------------------------------------------ throwing

/// Throw the object (an [`Exception`] or a [`SystemError`] in our frame).
fn throw<T>(obj: &mut T, info: u64) -> ! {
    imports::_CxxThrowException(addr_of(obj), info);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `throw;`: rethrow the current exception.
pub fn rethrow() -> ! {
    imports::_CxxThrowException(0, 0);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `__std_exception_data` `{what, do_free}`, its hole zero.
fn data(what: u64, do_free: u8) -> StdExceptionData {
    StdExceptionData { what: narrow(what), do_free, _pad0: [0; _] }
}

/// An `exception` (or a class of its layout) with vftable `vt` and no
/// message yet.
fn exception(vt: u64) -> Exception {
    Exception { vfptr: narrow(vt), data: data(0, 0) }
}

/// `{value, category}`, its hole zero.
fn error_code(value: i32, category: u64) -> ErrorCode {
    ErrorCode { myval: value, _pad0: [0; _], mycat: narrow(category) }
}

/// A `system_error` with vftable `vt`, code `e` of `category`, and no
/// message yet.
fn system_error(vt: u64, e: i32, category: u64) -> SystemError {
    SystemError { exception: exception(vt), code: error_code(e, category) }
}

/// `exception(const char *msg)`: an owned copy of `msg`
/// (`__std_exception_copy` of `{msg, true}`).
fn owned_message(obj: &mut Exception, msg: u64) {
    let mut from = data(msg, 1);
    obj.data = data(0, 0);
    imports::__std_exception_copy(addr_of(&mut from), addr_of(&mut obj.data));
}

/// `throw bad_alloc()`, which internal allocation failures use too.
pub fn bad_alloc() -> ! {
    let mut obj = Exception { vfptr: narrow(ptr::vt_bad_alloc()), data: data(sz(BAD_ALLOCATION), 0) };
    throw(&mut obj, ptr::ti_bad_alloc())
}

/// `[[noreturn]] void _Xbad_alloc()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xbad_alloc@std@@YAXXZ"))]
pub extern "C" fn x_bad_alloc() -> ! {
    bad_alloc()
}

/// `[[noreturn]] void _Xlength_error(const char*)`: `length_error(msg)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xlength_error@std@@YAXPEBD@Z"))]
pub extern "C" fn x_length_error(msg: u64) -> ! {
    let mut obj = exception(ptr::vt_length_error());
    owned_message(&mut obj, msg);
    throw(&mut obj, ptr::ti_length_error())
}

/// `[[noreturn]] void _Xout_of_range(const char*)`: `out_of_range(msg)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xout_of_range@std@@YAXPEBD@Z"))]
pub extern "C" fn x_out_of_range(msg: u64) -> ! {
    let mut obj = exception(ptr::vt_out_of_range());
    owned_message(&mut obj, msg);
    throw(&mut obj, ptr::ti_out_of_range())
}

/// `[[noreturn]] void _Xinvalid_argument(const char*)` (D881):
/// `invalid_argument(msg)`, a `logic_error`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xinvalid_argument@std@@YAXPEBD@Z"))]
pub extern "C" fn x_invalid_argument(msg: u64) -> ! {
    let mut obj = exception(ptr::vt_invalid_argument());
    owned_message(&mut obj, msg);
    throw(&mut obj, ptr::ti_invalid_argument())
}

/// `throw runtime_error(msg)` (D881), `msg` NUL-terminated.
pub fn runtime_error(msg: &'static [u8]) -> ! {
    let mut obj = exception(ptr::vt_runtime_error());
    owned_message(&mut obj, sz(msg));
    throw(&mut obj, ptr::ti_runtime_error())
}

/// `[[noreturn]] void _Xbad_function_call()`: `bad_function_call()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xbad_function_call@std@@YAXXZ"))]
pub extern "C" fn x_bad_function_call() -> ! {
    let mut obj = exception(ptr::vt_bad_function_call());
    throw(&mut obj, ptr::ti_bad_function_call())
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
    let mut obj = system_error(ptr::vt_system_error(), e, GENERIC_CATEGORY.as_ptr() as u64);
    let mut text = [0u8; crt::syserr::MESSAGE_MAX];
    let n = crt::syserr::errc_message(e, &mut text);
    described(&mut obj.exception, &text[..n], &text[..n]);
    throw(&mut obj, ptr::ti_system_error())
}

/// `_System_error`'s what(): `msg + ": " + message`.
fn described(obj: &mut Exception, msg: &[u8], message: &[u8]) {
    let mut text = [0u8; 2 * crt::syserr::MESSAGE_MAX + 3];
    let end = text.len() - 1;
    for (to, &c) in text[..end].iter_mut().zip(msg.iter().chain(b": ").chain(message)) {
        *to = c;
    }
    owned_message(obj, addr_of(&mut text));
}

/// `throw ios_base::failure(msg)`: `system_error(io_errc::stream, msg)`,
/// whose what() is `msg + ": " + "iostream stream error"`.
pub fn failure(msg: &[u8]) -> ! {
    let tail = &IOSTREAM_STREAM_ERROR[..IOSTREAM_STREAM_ERROR.len() - 1];
    let mut obj = system_error(ptr::vt_failure(), IO_ERRC_STREAM, IOSTREAM_CATEGORY.as_ptr() as u64);
    described(&mut obj.exception, msg, tail);
    throw(&mut obj, ptr::ti_failure())
}

// ------------------------------------------- the exceptions' functions

/// `~exception()` (the ThrowInfo's `pmfnUnwind`): free an owned message.
pub extern "C" fn exc_dtor(this: u64) {
    imports::__std_exception_destroy(field!(GuestPtr::<Exception>::new(this), Exception.data).addr());
}

/// The scalar deleting destructor of every exception class here.
pub extern "C" fn exc_del(this: u64, flags: u32) -> u64 {
    exc_dtor(this);
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `exception::what()`: the message, or "Unknown exception".
pub extern "C" fn exc_what(this: u64) -> u64 {
    let w = field!(field!(GuestPtr::<Exception>::new(this), Exception.data), StdExceptionData.what).get();
    if w != 0 { w } else { sz(UNKNOWN_EXCEPTION) }
}

/// `bad_function_call::what()` (`functional`).
pub extern "C" fn bfc_what(_this: u64) -> u64 {
    sz(BAD_FUNCTION_CALL)
}

fn copy_into(dst: u64, src: u64, vt: u64, system: bool) -> u64 {
    let (d, s) = (GuestPtr::<Exception>::new(dst), GuestPtr::<Exception>::new(src));
    field!(d, Exception.vfptr).put(vt);
    // Both words of `__std_exception_data`, the hole included, as before.
    field!(d, Exception.data).write(data(0, 0));
    imports::__std_exception_copy(field!(s, Exception.data).addr(), field!(d, Exception.data).addr());
    if system {
        let (d, s) = (d.cast::<SystemError>(), s.cast::<SystemError>());
        field!(d, SystemError.code).write(field!(s, SystemError.code).read());
    }
    dst
}

pub extern "C" fn copy_exception(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_exception(), false)
}
pub extern "C" fn copy_bad_alloc(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_bad_alloc(), false)
}
pub extern "C" fn copy_logic_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_logic_error(), false)
}
pub extern "C" fn copy_length_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_length_error(), false)
}
pub extern "C" fn copy_out_of_range(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_out_of_range(), false)
}
pub extern "C" fn copy_invalid_argument(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_invalid_argument(), false)
}
pub extern "C" fn copy_bad_function_call(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_bad_function_call(), false)
}
pub extern "C" fn copy_runtime_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_runtime_error(), false)
}
pub extern "C" fn copy_system_error_base(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_system_error_base(), true)
}
pub extern "C" fn copy_system_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_system_error(), true)
}
pub extern "C" fn copy_failure(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_failure(), true)
}

/// The vftable entry of our TypeDescriptors' `type_info`: never called,
/// since TypeDescriptors are never destroyed.
pub extern "C" fn type_info_del(_this: u64, _flags: u32) -> u64 {
    guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED)
}

// ------------------------------------------------------- the categories

/// A `std::string` at `ret` (`xstring`): the text of `s` (`n` bytes) in
/// the 16-byte buffer, or in a `malloc` block of capacity `n | 15`.
fn make_string(ret: u64, s: u64, n: u64) -> u64 {
    let r = GuestPtr::<StdString>::new(ret);
    let bx = field!(r, StdString.bx);
    if n < 16 {
        copy(bx.addr(), s, n);
        GuestSlice::from(bx).set(n as usize, 0);
        field!(r, StdString.mysize).put(n);
        field!(r, StdString.myres).put(15);
        return ret;
    }
    let cap = n | 15;
    let p = wide(imports::malloc(cap + 1));
    if p == 0 {
        bad_alloc();
    }
    copy(p, s, n);
    GuestPtr::<u8>::new(p).add(n as usize).write(0);
    // `_Bx` holds the pointer.
    write_ptr(bx.addr(), p);
    field!(r, StdString.mysize).put(n);
    field!(r, StdString.myres).put(cap);
    ret
}

/// The categories are static objects: nothing to free.
pub extern "C" fn cat_del(this: u64, _flags: u32) -> u64 {
    this
}

pub extern "C" fn generic_name(_this: u64) -> u64 {
    sz(GENERIC)
}

pub extern "C" fn iostream_name(_this: u64) -> u64 {
    sz(IOSTREAM)
}

fn message_string(ret: u64, text: u64) -> u64 {
    make_string(ret, text, strlen(text) as u64)
}

/// `string message(int) const`: `_Syserror_map`'s text.
pub extern "C" fn generic_message(_this: u64, ret: u64, e: i32) -> u64 {
    message_string(ret, syserror_map(e))
}

/// The iostream category's `message`: "iostream stream error" for
/// `io_errc::stream`, the generic text otherwise.
pub extern "C" fn iostream_message(_this: u64, ret: u64, e: i32) -> u64 {
    let t = if e == IO_ERRC_STREAM { sz(IOSTREAM_STREAM_ERROR) } else { syserror_map(e) };
    message_string(ret, t)
}

/// `error_condition default_error_condition(int) const`: `{e, *this}`.
pub extern "C" fn cat_condition(this: u64, ret: u64, e: i32) -> u64 {
    // The whole `error_condition`, its hole zero, as before.
    GuestPtr::<ErrorCode>::new(ret).write(error_code(e, this));
    ret
}

fn same_category(a: u64, b: u64) -> bool {
    field!(category(a), ErrorCategory.addr).get() == field!(category(b), ErrorCategory.addr).get()
}

/// `bool equivalent(const error_code&, int) const`.
pub extern "C" fn cat_equiv_code(this: u64, code: u64, e: i32) -> u8 {
    let code = GuestPtr::<ErrorCode>::new(code);
    u8::from(same_category(this, field!(code, ErrorCode.mycat).get()) && field!(code, ErrorCode.myval).read() == e)
}

/// `bool equivalent(int, const error_condition&) const`:
/// `default_error_condition(e) == cond`.
pub extern "C" fn cat_equiv_cond(this: u64, e: i32, cond: u64) -> u8 {
    let mut c = ErrorCode::default();
    ptr::member_ret_int(vfn(this, CategorySlot::DefaultErrorCondition), this, narrow(addr_of(&mut c)), e);
    let cond = GuestPtr::<ErrorCode>::new(cond);
    u8::from(
        c.myval == field!(cond, ErrorCode.myval).read()
            && same_category(wide(c.mycat), field!(cond, ErrorCode.mycat).get()),
    )
}

/// The handler `std::get_new_handler` returns (D796). msvcp140's own
/// `set_new_handler` would store it; that export is not provided yet, so
/// it stays NULL and a program that never set one sees none, as Learn's
/// "get_new_handler" (the current `new_handler`) requires.
static NEW_HANDLER: AtomicU64 = AtomicU64::new(0);

/// `new_handler get_new_handler() noexcept` (D796).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?get_new_handler@std@@YAP6AXXZXZ"))]
pub extern "C" fn get_new_handler() -> u64 {
    NEW_HANDLER.load(Ordering::Acquire)
}

/// `bool uncaught_exception() noexcept` (D796), Learn "uncaught_exception":
/// true only while a thrown exception is being processed; vcruntime140's
/// `__uncaught_exception()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?uncaught_exception@std@@YA_NXZ"))]
pub extern "C" fn uncaught_exception() -> u8 {
    u8::from(imports::__uncaught_exception() != 0)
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

static EMPTY: &[u8] = b"\0";
static BAD_EXCEPTION: &[u8] = b"bad exception\0";
static SYSTEM: &[u8] = b"system\0";
/// `_Future_error_map`'s texts, by `future_errc` (1 to 4).
static FUTURE_TEXTS: [&[u8]; 4] =
    [b"broken promise\0", b"future already retrieved\0", b"promise already satisfied\0", b"no state\0"];
/// `regex_error::_Stringify`'s texts, by `error_type` (0 to 14).
static REGEX_TEXTS: [&[u8]; 15] = [
    b"regex_error(error_collate): The expression contained an invalid collating element name.\0",
    b"regex_error(error_ctype): The expression contained an invalid character class name.\0",
    b"regex_error(error_escape): The expression contained an invalid escaped character, or a trailing escape.\0",
    b"regex_error(error_backref): The expression contained an invalid back reference.\0",
    b"regex_error(error_brack): The expression contained mismatched [ and ].\0",
    b"regex_error(error_paren): The expression contained mismatched ( and ).\0",
    b"regex_error(error_brace): The expression contained mismatched { and }.\0",
    b"regex_error(error_badbrace): The expression contained an invalid range in a {} expression.\0",
    b"regex_error(error_range): The expression contained an invalid character range, such as [b-a] in most encodings.\0",
    b"regex_error(error_space): There was insufficient memory to convert the expression into a finite state machine.\0",
    b"regex_error(error_badrepeat): One of *?+{ was not preceded by a valid regular expression.\0",
    b"regex_error(error_complexity): The complexity of an attempted match against a regular expression exceeded a pre-set level.\0",
    b"regex_error(error_stack): There was insufficient memory to determine whether the regular expression could match the specified character sequence.\0",
    b"regex_error(error_parse)\0",
    b"regex_error(error_syntax)\0",
];
static REGEX_DEFAULT: &[u8] = b"regex_error\0";

/// `error_category::_Addr` of the system category.
const SYSTEM_ADDR: u64 = 7;
static SYSTEM_CATEGORY: [AtomicU64; CATEGORY_WORDS] = [const { AtomicU64::new(0) }; CATEGORY_WORDS];

/// The system category's object, built on first use (its vftable is ours).
fn system_category() -> u64 {
    let s = category(SYSTEM_CATEGORY.as_ptr() as u64);
    if field!(s, ErrorCategory.vfptr).get() == 0 {
        field!(s, ErrorCategory.addr).put(SYSTEM_ADDR);
        field!(s, ErrorCategory.vfptr).put(ptr::vt_system_category());
    }
    s.addr()
}

/// `system_category().name()`: "system".
pub extern "C" fn system_name(_this: u64) -> u64 {
    sz(SYSTEM)
}

/// The system message of Win32 error `e` (`FormatMessageA` from the
/// system, inserts ignored) into `buf` without its trailing white space;
/// its length, 0 if there is none.
fn system_text(e: i32, buf: &mut [u8; 512]) -> usize {
    const FROM_SYSTEM: u32 = 0x1000;
    const IGNORE_INSERTS: u32 = 0x200;
    let n = imports::FormatMessageA(FROM_SYSTEM | IGNORE_INSERTS, 0, e as u32, 0, addr_of(buf), buf.len() as u32, 0);
    let mut n = (n as usize).min(buf.len() - 1);
    while n > 0 && matches!(buf[n - 1], b' ' | b'\t' | b'\r' | b'\n') {
        n -= 1;
    }
    buf[n] = 0;
    n
}

/// `system_category().message(e)`: the system's text for the Win32 error,
/// or "unknown error" (the STL's `_System_error_message`).
pub extern "C" fn system_message(_this: u64, ret: u64, e: i32) -> u64 {
    let mut buf = [0u8; 512];
    let n = system_text(e, &mut buf);
    if n == 0 {
        return message_string(ret, sz(UNKNOWN_ERROR));
    }
    make_string(ret, addr_of(&mut buf), n as u64)
}

/// `system_category().default_error_condition(e)`: the generic condition
/// `_Winerror_map` names, else `{e, system_category()}`.
pub extern "C" fn system_condition(this: u64, ret: u64, e: i32) -> u64 {
    let g = winerror_map(e);
    let c = if g != 0 { error_code(g, GENERIC_CATEGORY.as_ptr() as u64) } else { error_code(e, this) };
    GuestPtr::<ErrorCode>::new(ret).write(c);
    ret
}

/// `[[noreturn]] void _XGetLastError()`: `system_error(error_code(
/// GetLastError(), system_category()))`, whose `what()` is the
/// category's message (the STL's `xonce.cpp`).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_XGetLastError@std@@YAXXZ"))]
pub extern "C" fn x_get_last_error() -> ! {
    let e = imports::RtlGetLastWin32Error() as i32;
    let mut obj = system_error(ptr::vt_system_error(), e, system_category());
    let mut buf = [0u8; 512];
    let n = system_text(e, &mut buf);
    let text = if n == 0 { sz(UNKNOWN_ERROR) } else { addr_of(&mut buf) };
    owned_message(&mut obj.exception, text);
    throw(&mut obj, ptr::ti_system_error())
}

/// `[[noreturn]] void _Throw_future_error(const error_code &)`:
/// `future_error(code)`, a `logic_error` whose `what()` is
/// `_Future_error_map`'s text for the code's value (empty for another).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Throw_future_error@std@@YAXAEBVerror_code@1@@Z"))]
pub extern "C" fn throw_future_error(code: u64) -> ! {
    let code = GuestPtr::<ErrorCode>::new(code).read();
    let text = match code.myval {
        v @ 1..=4 => sz(FUTURE_TEXTS[v as usize - 1]),
        _ => sz(EMPTY),
    };
    let mut obj =
        SystemError { exception: Exception { vfptr: narrow(ptr::vt_future_error()), data: data(text, 0) }, code };
    throw(&mut obj, ptr::ti_future_error())
}

/// `[[noreturn]] void _Xregex_error(regex_constants::error_type)`:
/// `regex_error(code)`, a `runtime_error` with `_Stringify(code)`'s text.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xregex_error@std@@YAXW4error_type@regex_constants@1@@Z"))]
pub extern "C" fn x_regex_error(code: i32) -> ! {
    let text = REGEX_TEXTS.get(code as u32 as usize).copied().unwrap_or(REGEX_DEFAULT);
    let mut obj = RegexError { exception: exception(ptr::vt_regex_error()), err: code, _pad0: [0; _] };
    owned_message(&mut obj.exception, sz(text));
    throw(&mut obj, ptr::ti_regex_error())
}

/// `throw bad_exception()` (`rethrow_exception` of a null pointer).
pub fn bad_exception() -> ! {
    let mut obj = Exception { vfptr: narrow(ptr::vt_bad_exception()), data: data(sz(BAD_EXCEPTION), 0) };
    throw(&mut obj, ptr::ti_bad_exception())
}

pub extern "C" fn copy_future_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_future_error(), true)
}

pub extern "C" fn copy_bad_exception(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_bad_exception(), false)
}

pub extern "C" fn copy_regex_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_regex_error(), false);
    let (d, s) = (GuestPtr::<RegexError>::new(dst), GuestPtr::<RegexError>::new(src));
    field!(d, RegexError.err).write(field!(s, RegexError.err).read());
    field!(d, RegexError._pad0).write([0; _]);
    dst
}

/// `bad_alloc`'s message, for the `exception_ptr` an allocation failure
/// gives.
pub fn bad_allocation_text() -> u64 {
    sz(BAD_ALLOCATION)
}

// ------------------------------------------------------------ D911

/// `[[noreturn]] void _Xoverflow_error(const char *)`:
/// `overflow_error(msg)`, a `runtime_error`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Xoverflow_error@std@@YAXPEBD@Z"))]
pub extern "C" fn x_overflow_error(msg: u64) -> ! {
    let mut obj = exception(ptr::vt_overflow_error());
    owned_message(&mut obj, msg);
    throw(&mut obj, ptr::ti_overflow_error())
}

pub extern "C" fn copy_overflow_error(dst: u64, src: u64) -> u64 {
    copy_into(dst, src, ptr::vt_overflow_error(), false)
}
