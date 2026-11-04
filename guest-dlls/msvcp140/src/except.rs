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

use guest_common::ptr::{addr_of, call3, copy, read_u64, strlen, write_u8, write_u32, write_u64};
use nt_types::NtStatus;

use crate::layout::{exception as ex, read_i32, string, vfn};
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

static GENERIC_CATEGORY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static IOSTREAM_CATEGORY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The `errc` texts of `_Syserror_map`, NUL-terminated, built at attach,
/// and the address of each by `errc` value.
const TEXT_SPACE: usize = 3072;
const ERRC_MAX: usize = 141;
static TEXTS: [AtomicU8; TEXT_SPACE] = [const { AtomicU8::new(0) }; TEXT_SPACE];
static TEXT_AT: [AtomicU64; ERRC_MAX] = [const { AtomicU64::new(0) }; ERRC_MAX];

/// Build the category objects and the texts (process attach).
pub fn attach() {
    let g = GENERIC_CATEGORY.as_ptr() as u64;
    write_u64(g, ptr::vt_generic_category());
    write_u64(g + ex::CATEGORY_ADDR, GENERIC_ADDR);
    let i = IOSTREAM_CATEGORY.as_ptr() as u64;
    write_u64(i, ptr::vt_iostream_category());
    write_u64(i + ex::CATEGORY_ADDR, IOSTREAM_ADDR);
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
#[unsafe(export_name = "?_Syserror_map@std@@YAPEBDH@Z")]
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
#[unsafe(export_name = "?_Winerror_map@std@@YAHH@Z")]
pub extern "C" fn winerror_map(e: i32) -> i32 {
    crt::syserr::winerror_to_errc(e)
}

// ------------------------------------------------------------ throwing

fn throw(obj: &mut [u64; 5], info: u64) -> ! {
    imports::_CxxThrowException(addr_of(obj), info);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `throw;`: rethrow the current exception.
pub fn rethrow() -> ! {
    imports::_CxxThrowException(0, 0);
    guest_common::rt::fail_fast(NtStatus::INTERNAL_ERROR)
}

/// `exception(const char *msg)`: an owned copy of `msg`
/// (`__std_exception_copy` of `{msg, true}`).
fn owned_message(obj: &mut [u64; 5], msg: u64) {
    let mut from = [msg, 1u64];
    obj[1] = 0;
    obj[2] = 0;
    imports::__std_exception_copy(addr_of(&mut from), addr_of(obj) + ex::DATA);
}

/// `throw bad_alloc()`, which internal allocation failures use too.
pub fn bad_alloc() -> ! {
    let mut obj = [ptr::vt_bad_alloc(), sz(BAD_ALLOCATION), 0, 0, 0];
    throw(&mut obj, ptr::ti_bad_alloc())
}

/// `[[noreturn]] void _Xbad_alloc()`.
#[unsafe(export_name = "?_Xbad_alloc@std@@YAXXZ")]
pub extern "C" fn x_bad_alloc() -> ! {
    bad_alloc()
}

/// `[[noreturn]] void _Xlength_error(const char*)`: `length_error(msg)`.
#[unsafe(export_name = "?_Xlength_error@std@@YAXPEBD@Z")]
pub extern "C" fn x_length_error(msg: u64) -> ! {
    let mut obj = [ptr::vt_length_error(), 0, 0, 0, 0];
    owned_message(&mut obj, msg);
    throw(&mut obj, ptr::ti_length_error())
}

/// `[[noreturn]] void _Xout_of_range(const char*)`: `out_of_range(msg)`.
#[unsafe(export_name = "?_Xout_of_range@std@@YAXPEBD@Z")]
pub extern "C" fn x_out_of_range(msg: u64) -> ! {
    let mut obj = [ptr::vt_out_of_range(), 0, 0, 0, 0];
    owned_message(&mut obj, msg);
    throw(&mut obj, ptr::ti_out_of_range())
}

/// `[[noreturn]] void _Xbad_function_call()`: `bad_function_call()`.
#[unsafe(export_name = "?_Xbad_function_call@std@@YAXXZ")]
pub extern "C" fn x_bad_function_call() -> ! {
    let mut obj = [ptr::vt_bad_function_call(), 0, 0, 0, 0];
    throw(&mut obj, ptr::ti_bad_function_call())
}

/// `[[noreturn]] void _Throw_Cpp_error(int)`: `system_error` with the
/// generic condition `xthreads.h`'s code names; what() is the category's
/// message (`_System_error(error_code)`).
#[unsafe(export_name = "?_Throw_Cpp_error@std@@YAXH@Z")]
pub extern "C" fn throw_cpp_error(code: i32) -> ! {
    // _DEVICE_OR_RESOURCE_BUSY .. _RESOURCE_UNAVAILABLE_TRY_AGAIN.
    const ERRC: [i32; 7] = [16, 22, 3, 12, 1, 36, 11];
    let Some(&e) = ERRC.get(code as usize) else { guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED) };
    let mut obj = [ptr::vt_system_error(), 0, 0, e as u32 as u64, GENERIC_CATEGORY.as_ptr() as u64];
    owned_message(&mut obj, syserror_map(e));
    throw(&mut obj, ptr::ti_system_error())
}

/// `throw ios_base::failure(msg)`: `system_error(io_errc::stream, msg)`,
/// whose what() is `msg + ": " + "iostream stream error"`.
pub fn failure(msg: &[u8]) -> ! {
    let tail = &IOSTREAM_STREAM_ERROR[..IOSTREAM_STREAM_ERROR.len() - 1];
    let mut text = [0u8; 64];
    let mut n = 0;
    for &c in msg.iter().chain(b": ".iter()).chain(tail.iter()) {
        if n + 1 < text.len() {
            text[n] = c;
            n += 1;
        }
    }
    let mut obj = [ptr::vt_failure(), 0, 0, IO_ERRC_STREAM as u64, IOSTREAM_CATEGORY.as_ptr() as u64];
    owned_message(&mut obj, addr_of(&mut text));
    throw(&mut obj, ptr::ti_failure())
}

// ------------------------------------------- the exceptions' functions

/// `~exception()` (the ThrowInfo's `pmfnUnwind`): free an owned message.
pub extern "C" fn exc_dtor(this: u64) {
    imports::__std_exception_destroy(this + ex::DATA);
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
    let w = read_u64(this + ex::WHAT);
    if w != 0 { w } else { sz(UNKNOWN_EXCEPTION) }
}

/// `bad_function_call::what()` (`functional`).
pub extern "C" fn bfc_what(_this: u64) -> u64 {
    sz(BAD_FUNCTION_CALL)
}

fn copy_into(dst: u64, src: u64, vt: u64, system: bool) -> u64 {
    write_u64(dst, vt);
    write_u64(dst + ex::DATA, 0);
    write_u64(dst + ex::DATA + 8, 0);
    imports::__std_exception_copy(src + ex::DATA, dst + ex::DATA);
    if system {
        copy(dst + ex::CODE, src + ex::CODE, 16);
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
    if n < 16 {
        copy(ret, s, n);
        write_u8(ret + n, 0);
        write_u64(ret + string::SIZE, n);
        write_u64(ret + string::RES, 15);
        return ret;
    }
    let cap = n | 15;
    let p = imports::malloc(cap + 1);
    if p == 0 {
        bad_alloc();
    }
    copy(p, s, n);
    write_u8(p + n, 0);
    write_u64(ret, p);
    write_u64(ret + string::SIZE, n);
    write_u64(ret + string::RES, cap);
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
    write_u64(ret, 0);
    write_u32(ret, e as u32);
    write_u64(ret + 8, this);
    ret
}

fn same_category(a: u64, b: u64) -> bool {
    read_u64(a + ex::CATEGORY_ADDR) == read_u64(b + ex::CATEGORY_ADDR)
}

/// `bool equivalent(const error_code&, int) const`.
pub extern "C" fn cat_equiv_code(this: u64, code: u64, e: i32) -> u8 {
    u8::from(same_category(this, read_u64(code + 8)) && read_i32(code) == e)
}

/// `bool equivalent(int, const error_condition&) const`:
/// `default_error_condition(e) == cond`.
pub extern "C" fn cat_equiv_cond(this: u64, e: i32, cond: u64) -> u8 {
    let mut c = [0u64; 2];
    call3(vfn(this, 3), this, addr_of(&mut c), e as u32 as u64);
    u8::from(c[0] as u32 as i32 == read_i32(cond) && same_category(c[1], read_u64(cond + 8)))
}
