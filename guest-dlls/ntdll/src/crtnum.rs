//! ntdll's number conversions (M11, D1271) over `crt::ntcrt` and
//! `crt::strto`: `atoi`, `strtol`, `_itoa` and their relatives, and
//! `wcstombs`. A `long` has 32 bits.

use crt::cstring::{Char, Mem};
use crt::ntcrt;
use crt::secure::{self, Outcome};
use nt_types::{Ptr, wide};

use crate::convert::{RtlUnicodeToMultiByteN, RtlUnicodeToMultiByteSize};
use crate::crtmem::Guest;
use crate::ptr::{self, GuestPtr};

/// `strtol` and its forms, by `crt::strto`'s rules in units of `C` (D987):
/// the value's bits, and `*end` past the number, or the string when there is
/// none. A value out of range is the nearest limit (Learn) and sets `errno`
/// (run r1 shows it of the narrow functions, D1400). A NULL string and a base
/// other than 0 or 2 to 36 are 0.
pub(crate) fn integer<C: Char>(s: Ptr, end: Ptr, base: i32, signed: bool, bits: u32) -> u64 {
    let (s, end) = (wide(s), wide(end));
    let valid = s != 0 && (base == 0 || (2..=36).contains(&base));
    let (value, n) = if valid {
        let r = ntcrt::integer(|i| Guest.get::<C>(s, i).into(), base as u32, signed, bits, C::WIDE);
        if r.overflow {
            crate::crtctype::set_errno(secure::ERANGE);
        }
        (r.value, r.end)
    } else {
        (0, 0)
    };
    if end != 0 {
        ptr::write_ptr(end, s + (n * size_of::<C>()) as u64);
    }
    value
}

fn decimal<C: Char>(s: Ptr) -> i32 {
    let s = wide(s);
    ntcrt::decimal(|i| Guest.get::<C>(s, i).into(), C::WIDE) as i32
}

/// `_atoi64` and `_wtoi64`: out of range is the nearest limit, unlike `atoi`
/// (run r1), and sets `errno` (D1416: after one call of each it was `ERANGE`;
/// that both do it is inferred).
fn decimal64<C: Char>(s: Ptr) -> i64 {
    let s = wide(s);
    let r = ntcrt::integer(|i| Guest.get::<C>(s, i).into(), 10, true, 64, C::WIDE);
    if r.overflow {
        crate::crtctype::set_errno(secure::ERANGE);
    }
    r.value as i64
}

/// `_itoa` and its forms: the text and its terminator, nothing checked.
fn text<C: Char>(value: (u64, bool), buffer: Ptr, radix: i32) -> u64 {
    let buffer = wide(buffer);
    let mut digits = [C::default(); 66];
    let n = ntcrt::digits(value.0, value.1, radix as u32, &mut digits);
    put_text(buffer, &digits[..n]);
    buffer
}

fn put_text<C: Char>(buffer: u64, digits: &[C]) {
    for (i, &c) in digits.iter().enumerate() {
        Guest.put(buffer, i, c);
    }
    Guest.put(buffer, digits.len(), C::from_u32(0));
}

/// `_itoa_s` and its forms: Learn's error table.
fn text_s<C: Char>(value: (u64, bool), buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    let buffer = wide(buffer);
    let mut digits = [C::default(); 66];
    let n = ntcrt::digits(value.0, value.1, radix as u32, &mut digits);
    match secure::int_text_s(buffer != 0, wide(size), radix, n as u64) {
        Outcome::Write { ret, .. } => {
            put_text(buffer, &digits[..n]);
            ret
        }
        Outcome::Fail { errno, clear } => {
            if errno == secure::ERANGE {
                // The digits are written last first until the room ends (run r1).
                let sign = usize::from(value.1);
                for i in 0..wide(size) as usize {
                    Guest.put(buffer, i, if i < sign { digits[0] } else { digits[n - 1 - (i - sign)] });
                }
            }
            if clear {
                put_text::<C>(buffer, &[]);
            }
            errno
        }
    }
}

/// A 32-bit value as `_itoa` and `_ltoa` write it.
fn signed(value: i32, radix: i32) -> (u64, bool) {
    ntcrt::signed_parts(i64::from(value), 32, radix)
}

fn signed64(value: i64, radix: i32) -> (u64, bool) {
    ntcrt::signed_parts(value, 64, radix)
}

/// `int atoi(const char *str)`
#[unsafe(no_mangle)]
pub extern "C" fn atoi(s: Ptr) -> i32 {
    decimal::<u8>(s)
}

/// `long atol(const char *str)`
#[unsafe(no_mangle)]
pub extern "C" fn atol(s: Ptr) -> i32 {
    decimal::<u8>(s)
}

/// `__int64 _atoi64(const char *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _atoi64(s: Ptr) -> i64 {
    decimal64::<u8>(s)
}

/// `int _wtoi(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtoi(s: Ptr) -> i32 {
    decimal::<u16>(s)
}

/// `long _wtol(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtol(s: Ptr) -> i32 {
    decimal::<u16>(s)
}

/// `__int64 _wtoi64(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtoi64(s: Ptr) -> i64 {
    decimal64::<u16>(s)
}

/// `long strtol(const char *str, char **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn strtol(s: Ptr, end: Ptr, base: i32) -> i32 {
    integer::<u8>(s, end, base, true, 32) as i32
}

/// `unsigned long strtoul(const char *str, char **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn strtoul(s: Ptr, end: Ptr, base: i32) -> u32 {
    integer::<u8>(s, end, base, false, 32) as u32
}

/// `long wcstol(const wchar_t *str, wchar_t **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn wcstol(s: Ptr, end: Ptr, base: i32) -> i32 {
    integer::<u16>(s, end, base, true, 32) as i32
}

/// `__int64 _wcstoi64(const wchar_t *str, wchar_t **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcstoi64(s: Ptr, end: Ptr, base: i32) -> i64 {
    integer::<u16>(s, end, base, true, 64) as i64
}

/// `unsigned __int64 _wcstoui64(const wchar_t *str, wchar_t **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcstoui64(s: Ptr, end: Ptr, base: i32) -> u64 {
    integer::<u16>(s, end, base, false, 64)
}

/// `char *_itoa(int value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itoa(value: i32, buffer: Ptr, radix: i32) -> u64 {
    text::<u8>(signed(value, radix), buffer, radix)
}

/// `errno_t _itoa_s(int value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itoa_s(value: i32, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u8>(signed(value, radix), buffer, size, radix)
}

/// `char *_ltoa(long value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltoa(value: i32, buffer: Ptr, radix: i32) -> u64 {
    text::<u8>(signed(value, radix), buffer, radix)
}

/// `errno_t _ltoa_s(long value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltoa_s(value: i32, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u8>(signed(value, radix), buffer, size, radix)
}

/// `char *_ultoa(unsigned long value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultoa(value: u32, buffer: Ptr, radix: i32) -> u64 {
    text::<u8>((u64::from(value), false), buffer, radix)
}

/// `errno_t _ultoa_s(unsigned long value, char *buffer, size_t size,
/// int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultoa_s(value: u32, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u8>((u64::from(value), false), buffer, size, radix)
}

/// `char *_i64toa(__int64 value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64toa(value: i64, buffer: Ptr, radix: i32) -> u64 {
    text::<u8>(signed64(value, radix), buffer, radix)
}

/// `errno_t _i64toa_s(__int64 value, char *buffer, size_t size, int
/// radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64toa_s(value: i64, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u8>(signed64(value, radix), buffer, size, radix)
}

/// `char *_ui64toa(unsigned __int64 value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64toa(value: u64, buffer: Ptr, radix: i32) -> u64 {
    text::<u8>((value, false), buffer, radix)
}

/// `errno_t _ui64toa_s(unsigned __int64 value, char *buffer, size_t
/// size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64toa_s(value: u64, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u8>((value, false), buffer, size, radix)
}

/// `wchar_t *_itow(int value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itow(value: i32, buffer: Ptr, radix: i32) -> u64 {
    text::<u16>(signed(value, radix), buffer, radix)
}

/// `errno_t _itow_s(int value, wchar_t *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itow_s(value: i32, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u16>(signed(value, radix), buffer, size, radix)
}

/// `wchar_t *_ltow(long value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltow(value: i32, buffer: Ptr, radix: i32) -> u64 {
    text::<u16>(signed(value, radix), buffer, radix)
}

/// `errno_t _ltow_s(long value, wchar_t *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltow_s(value: i32, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u16>(signed(value, radix), buffer, size, radix)
}

/// `wchar_t *_ultow(unsigned long value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultow(value: u32, buffer: Ptr, radix: i32) -> u64 {
    text::<u16>((u64::from(value), false), buffer, radix)
}

/// `errno_t _ultow_s(unsigned long value, wchar_t *buffer, size_t size,
/// int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultow_s(value: u32, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u16>((u64::from(value), false), buffer, size, radix)
}

/// `wchar_t *_i64tow(__int64 value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64tow(value: i64, buffer: Ptr, radix: i32) -> u64 {
    text::<u16>(signed64(value, radix), buffer, radix)
}

/// `errno_t _i64tow_s(__int64 value, wchar_t *buffer, size_t size, int
/// radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64tow_s(value: i64, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u16>(signed64(value, radix), buffer, size, radix)
}

/// `wchar_t *_ui64tow(unsigned __int64 value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64tow(value: u64, buffer: Ptr, radix: i32) -> u64 {
    text::<u16>((value, false), buffer, radix)
}

/// `errno_t _ui64tow_s(unsigned __int64 value, wchar_t *buffer, size_t
/// size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64tow_s(value: u64, buffer: Ptr, size: Ptr, radix: i32) -> i32 {
    text_s::<u16>((value, false), buffer, size, radix)
}

/// `size_t wcstombs(char *mbstr, const wchar_t *wcstr, size_t count)`: the
/// NUL-terminated `wcstr` in the ANSI code page, as `RtlUnicodeToMultiByteN`
/// converts it: at most `count` bytes, a NUL after them when fewer. Returns
/// the bytes stored less one, the NUL's when there was room for it and the
/// text's last when not (run r1, D1400); with a NULL `mbstr`, the bytes the
/// whole string needs. A NULL `wcstr` is `(size_t)-1`, as `mbstowcs`'s
/// (D987).
#[unsafe(no_mangle)]
pub extern "C" fn wcstombs(dst: Ptr, src: Ptr, count: Ptr) -> u64 {
    if src == 0 {
        return u64::MAX;
    }
    let bytes = u32::try_from(2 * ptr::wcslen(wide(src))).unwrap_or(u32::MAX - 1);
    let mut n = 0u32;
    let (written, text) = (GuestPtr::of(&mut n), GuestPtr::new(wide(src)));
    if dst == 0 {
        RtlUnicodeToMultiByteSize(written, text, bytes);
        return u64::from(n);
    }
    let count = wide(count);
    RtlUnicodeToMultiByteN(GuestPtr::new(wide(dst)), count.min(u64::from(u32::MAX)) as u32, written, text, bytes);
    let n = u64::from(n);
    if n < count {
        GuestPtr::<u8>::new(wide(dst)).add(n as usize).write(0);
        return n;
    }
    n.wrapping_sub(1)
}
