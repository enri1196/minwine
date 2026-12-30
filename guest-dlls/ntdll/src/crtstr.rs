//! ntdll's CRT string functions that the PS PC SDK's `preloader.dll`
//! imports from ntdll (D987): `wcsncat`, `mbstowcs` and `wcstoul`, by
//! their Microsoft Learn contracts. ntdll's CRT has no locale but the ANSI
//! code page, no `errno` and no invalid parameter handler (D984, D987): a
//! failure Learn reports through the handler returns the value Learn gives
//! when execution continues, and nothing else is reported. A bad pointer
//! faults in the caller (D14).

use crate::convert::{RtlMultiByteToUnicodeN, RtlMultiByteToUnicodeSize};
use crate::crtmem::{self, ALL, length};
use crate::ptr::GuestPtr;

/// `wchar_t *wcsncat(wchar_t *dest, const wchar_t *src, size_t count)`:
/// at most `count` units of `src` after `dest`'s string, then a NUL
/// (always written); returns `dest`.
#[unsafe(no_mangle)]
pub extern "C" fn wcsncat(dest: GuestPtr<u16>, src: GuestPtr<u16>, count: usize) -> GuestPtr<u16> {
    crtmem::concat(dest, src, count)
}

/// `size_t mbstowcs(wchar_t *wcstr, const char *mbstr, size_t count)`:
/// the NUL-terminated `mbstr` in the ANSI code page (D987, as
/// `RtlMultiByteToUnicodeN`), at most `count` units stored, a NUL after
/// them when fewer than `count`; returns the units stored, NUL not counted.
/// A NULL `wcstr` returns the units the whole string needs, `count`
/// ignored. A NULL `mbstr` faults as any bad pointer does (native run E2).
#[unsafe(no_mangle)]
pub extern "C" fn mbstowcs(dst: GuestPtr<u16>, src: GuestPtr<u8>, count: usize) -> usize {
    let len = u32::try_from(length(src, ALL)).unwrap_or(u32::MAX);
    if dst.is_null() {
        let mut size = 0u32;
        RtlMultiByteToUnicodeSize(GuestPtr::of(&mut size), src, len);
        return size as usize / 2;
    }
    let cap = u32::try_from(count).unwrap_or(u32::MAX).min(u32::MAX / 2);
    let mut written = 0u32;
    RtlMultiByteToUnicodeN(dst, cap * 2, GuestPtr::of(&mut written), src, len);
    let n = written as usize / 2;
    if n < count {
        dst.add(n).write(0);
    }
    n
}

/// `unsigned long wcstoul(const wchar_t *str, wchar_t **end, int base)`:
/// `crt::strto`'s rules in UTF-16 units ("C" spaces, a sign, `0x` and the
/// octal `0` when `base` is 0 or 16); out of range saturates to
/// `ULONG_MAX`. A NULL `str` or a `base` other than 0 or 2 to 36 returns 0
/// with `*end` the string.
#[unsafe(no_mangle)]
pub extern "C" fn wcstoul(s: GuestPtr<u16>, end: GuestPtr<GuestPtr<u16>>, base: i32) -> u32 {
    crate::crtnum::integer(s, end, base, false, 32) as u32
}
