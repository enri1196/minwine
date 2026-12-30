//! ntdll's number conversions (M11, D1271) over `crt::ntcrt` and
//! `crt::strto`: `atoi`, `strtol`, `_itoa` and their relatives, and
//! `wcstombs`. A `long` has 32 bits.

use crt::ntcrt;
use crt::secure::{self, Outcome};

use crate::convert::{RtlUnicodeToMultiByteN, RtlUnicodeToMultiByteSize};
use crate::crtmem::{ALL, length, nul};
use crate::ptr::{GuestPtr, Text};

/// `strtol` and its forms, by `crt::strto`'s rules in units of `C` (D987):
/// the value's bits, and `*end` past the number, or the string when there is
/// none. A value out of range is the nearest limit (Learn) and sets `errno`
/// (run r1 shows it of the narrow functions, D1400). A NULL string and a base
/// other than 0 or 2 to 36 are 0.
pub(crate) fn integer<C: Text>(s: GuestPtr<C>, end: GuestPtr<GuestPtr<C>>, base: i32, signed: bool, bits: u32) -> u64 {
    let valid = !s.is_null() && (base == 0 || (2..=36).contains(&base));
    let (value, n) = if valid {
        let r = ntcrt::integer(|i| s.add(i).read().into(), base as u32, signed, bits, C::WIDE);
        if r.overflow {
            crate::crtctype::set_errno(secure::ERANGE);
        }
        (r.value, r.end)
    } else {
        (0, 0)
    };
    if !end.is_null() {
        end.write(s.add(n));
    }
    value
}

/// `atoi`, `atol` and the wide forms: a NULL string is 0 (native run E2 has it
/// of `atoi` and `_wtoi`; that the other two do it is inferred).
fn decimal<C: Text>(s: GuestPtr<C>) -> i32 {
    if s.is_null() { 0 } else { ntcrt::decimal(|i| s.add(i).read().into(), C::WIDE) as i32 }
}

/// `_atoi64` and `_wtoi64`: out of range is the nearest limit, unlike `atoi`
/// (run r1), and sets `errno` (D1416: after one call of each it was `ERANGE`;
/// that both do it is inferred). A NULL string is 0 (native run E2).
fn decimal64<C: Text>(s: GuestPtr<C>) -> i64 {
    integer(s, GuestPtr::null(), 10, true, 64) as i64
}

/// `_itoa` and its forms: the text and its terminator, nothing checked.
fn text<C: Text>(value: (u64, bool), buffer: GuestPtr<C>, radix: i32) -> GuestPtr<C> {
    let mut digits = [C::default(); 66];
    let n = ntcrt::digits(value.0, value.1, radix as u32, &mut digits);
    put_text(buffer, &digits[..n]);
    buffer
}

fn put_text<C: Text>(buffer: GuestPtr<C>, digits: &[C]) {
    for (i, &c) in digits.iter().enumerate() {
        buffer.add(i).write(c);
    }
    buffer.add(digits.len()).write(nul());
}

/// `_itoa_s` and its forms: Learn's error table.
fn text_s<C: Text>(value: (u64, bool), buffer: GuestPtr<C>, size: usize, radix: i32) -> i32 {
    let mut digits = [C::default(); 66];
    let n = ntcrt::digits(value.0, value.1, radix as u32, &mut digits);
    match secure::int_text_s(!buffer.is_null(), size as u64, radix, n as u64) {
        Outcome::Write { ret, .. } => {
            put_text(buffer, &digits[..n]);
            ret
        }
        Outcome::Fail { errno, clear } => {
            let sign = usize::from(value.1);
            // With room for one digit and the terminator, the digits are written last first until
            // the room ends (runs r1 and E2).
            if errno == secure::ERANGE && size > sign + 1 {
                for i in 0..size {
                    buffer.add(i).write(if i < sign { digits[0] } else { digits[n - 1 - (i - sign)] });
                }
            }
            if clear {
                put_text(buffer, &[]);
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
pub extern "C" fn atoi(s: GuestPtr<u8>) -> i32 {
    decimal(s)
}

/// `long atol(const char *str)`
#[unsafe(no_mangle)]
pub extern "C" fn atol(s: GuestPtr<u8>) -> i32 {
    decimal(s)
}

/// `__int64 _atoi64(const char *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _atoi64(s: GuestPtr<u8>) -> i64 {
    decimal64(s)
}

/// `int _wtoi(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtoi(s: GuestPtr<u16>) -> i32 {
    decimal(s)
}

/// `long _wtol(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtol(s: GuestPtr<u16>) -> i32 {
    decimal(s)
}

/// `__int64 _wtoi64(const wchar_t *str)`
#[unsafe(no_mangle)]
pub extern "C" fn _wtoi64(s: GuestPtr<u16>) -> i64 {
    decimal64(s)
}

/// `long strtol(const char *str, char **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn strtol(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, base: i32) -> i32 {
    integer(s, end, base, true, 32) as i32
}

/// `unsigned long strtoul(const char *str, char **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn strtoul(s: GuestPtr<u8>, end: GuestPtr<GuestPtr<u8>>, base: i32) -> u32 {
    integer(s, end, base, false, 32) as u32
}

/// `long wcstol(const wchar_t *str, wchar_t **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn wcstol(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>, base: i32) -> i32 {
    integer(s, end, base, true, 32) as i32
}

/// `__int64 _wcstoi64(const wchar_t *str, wchar_t **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcstoi64(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>, base: i32) -> i64 {
    integer(s, end, base, true, 64) as i64
}

/// `unsigned __int64 _wcstoui64(const wchar_t *str, wchar_t **end, int base)`
#[unsafe(no_mangle)]
pub extern "C" fn _wcstoui64(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>, base: i32) -> u64 {
    integer(s, end, base, false, 64)
}

/// `char *_itoa(int value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itoa(value: i32, buffer: GuestPtr<u8>, radix: i32) -> GuestPtr<u8> {
    text(signed(value, radix), buffer, radix)
}

/// `errno_t _itoa_s(int value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itoa_s(value: i32, buffer: GuestPtr<u8>, size: usize, radix: i32) -> i32 {
    text_s(signed(value, radix), buffer, size, radix)
}

/// `char *_ltoa(long value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltoa(value: i32, buffer: GuestPtr<u8>, radix: i32) -> GuestPtr<u8> {
    text(signed(value, radix), buffer, radix)
}

/// `errno_t _ltoa_s(long value, char *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltoa_s(value: i32, buffer: GuestPtr<u8>, size: usize, radix: i32) -> i32 {
    text_s(signed(value, radix), buffer, size, radix)
}

/// `char *_ultoa(unsigned long value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultoa(value: u32, buffer: GuestPtr<u8>, radix: i32) -> GuestPtr<u8> {
    text((u64::from(value), false), buffer, radix)
}

/// `errno_t _ultoa_s(unsigned long value, char *buffer, size_t size,
/// int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultoa_s(value: u32, buffer: GuestPtr<u8>, size: usize, radix: i32) -> i32 {
    text_s((u64::from(value), false), buffer, size, radix)
}

/// `char *_i64toa(__int64 value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64toa(value: i64, buffer: GuestPtr<u8>, radix: i32) -> GuestPtr<u8> {
    text(signed64(value, radix), buffer, radix)
}

/// `errno_t _i64toa_s(__int64 value, char *buffer, size_t size, int
/// radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64toa_s(value: i64, buffer: GuestPtr<u8>, size: usize, radix: i32) -> i32 {
    text_s(signed64(value, radix), buffer, size, radix)
}

/// `char *_ui64toa(unsigned __int64 value, char *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64toa(value: u64, buffer: GuestPtr<u8>, radix: i32) -> GuestPtr<u8> {
    text((value, false), buffer, radix)
}

/// `errno_t _ui64toa_s(unsigned __int64 value, char *buffer, size_t
/// size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64toa_s(value: u64, buffer: GuestPtr<u8>, size: usize, radix: i32) -> i32 {
    text_s((value, false), buffer, size, radix)
}

/// `wchar_t *_itow(int value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itow(value: i32, buffer: GuestPtr<u16>, radix: i32) -> GuestPtr<u16> {
    text(signed(value, radix), buffer, radix)
}

/// `errno_t _itow_s(int value, wchar_t *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _itow_s(value: i32, buffer: GuestPtr<u16>, size: usize, radix: i32) -> i32 {
    text_s(signed(value, radix), buffer, size, radix)
}

/// `wchar_t *_ltow(long value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltow(value: i32, buffer: GuestPtr<u16>, radix: i32) -> GuestPtr<u16> {
    text(signed(value, radix), buffer, radix)
}

/// `errno_t _ltow_s(long value, wchar_t *buffer, size_t size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ltow_s(value: i32, buffer: GuestPtr<u16>, size: usize, radix: i32) -> i32 {
    text_s(signed(value, radix), buffer, size, radix)
}

/// `wchar_t *_ultow(unsigned long value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultow(value: u32, buffer: GuestPtr<u16>, radix: i32) -> GuestPtr<u16> {
    text((u64::from(value), false), buffer, radix)
}

/// `errno_t _ultow_s(unsigned long value, wchar_t *buffer, size_t size,
/// int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ultow_s(value: u32, buffer: GuestPtr<u16>, size: usize, radix: i32) -> i32 {
    text_s((u64::from(value), false), buffer, size, radix)
}

/// `wchar_t *_i64tow(__int64 value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64tow(value: i64, buffer: GuestPtr<u16>, radix: i32) -> GuestPtr<u16> {
    text(signed64(value, radix), buffer, radix)
}

/// `errno_t _i64tow_s(__int64 value, wchar_t *buffer, size_t size, int
/// radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _i64tow_s(value: i64, buffer: GuestPtr<u16>, size: usize, radix: i32) -> i32 {
    text_s(signed64(value, radix), buffer, size, radix)
}

/// `wchar_t *_ui64tow(unsigned __int64 value, wchar_t *buffer, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64tow(value: u64, buffer: GuestPtr<u16>, radix: i32) -> GuestPtr<u16> {
    text((value, false), buffer, radix)
}

/// `errno_t _ui64tow_s(unsigned __int64 value, wchar_t *buffer, size_t
/// size, int radix)`
#[unsafe(no_mangle)]
pub extern "C" fn _ui64tow_s(value: u64, buffer: GuestPtr<u16>, size: usize, radix: i32) -> i32 {
    text_s((value, false), buffer, size, radix)
}

/// `size_t wcstombs(char *mbstr, const wchar_t *wcstr, size_t count)`: the
/// NUL-terminated `wcstr` in the ANSI code page, as `RtlUnicodeToMultiByteN`
/// converts it: at most `count` bytes, a NUL after them when fewer. Returns
/// the bytes stored less one, the NUL's when there was room for it and the
/// text's last when not (run r1, D1400); with a NULL `mbstr`, the bytes the
/// whole string needs. A NULL `wcstr` faults as any bad pointer does (native
/// run E2).
#[unsafe(no_mangle)]
pub extern "C" fn wcstombs(dst: GuestPtr<u8>, src: GuestPtr<u16>, count: usize) -> usize {
    let bytes = u32::try_from(2 * length(src, ALL)).unwrap_or(u32::MAX - 1);
    let mut n = 0u32;
    let written = GuestPtr::of(&mut n);
    if dst.is_null() {
        RtlUnicodeToMultiByteSize(written, src, bytes);
        return n as usize;
    }
    RtlUnicodeToMultiByteN(dst, u32::try_from(count).unwrap_or(u32::MAX), written, src, bytes);
    let n = n as usize;
    if n < count {
        dst.add(n).write(0);
        return n;
    }
    n.wrapping_sub(1)
}
