//! ntdll's CRT string functions that the PS PC SDK's `preloader.dll`
//! imports from ntdll (D987): `wcsncat`, `mbstowcs` and `wcstoul`, by
//! their Microsoft Learn contracts. ntdll's CRT has no locale but the ANSI
//! code page, no `errno` and no invalid parameter handler (D984, D987): a
//! failure Learn reports through the handler returns the value Learn gives
//! when execution continues, and nothing else is reported. A bad pointer
//! faults in the caller (D14).

use crt::strto;
use nt_types::Ptr;

use crate::convert::{RtlMultiByteToUnicodeN, RtlMultiByteToUnicodeSize};
use crate::ptr::{self, GuestPtr, addr_of};

/// `wchar_t *wcsncat(wchar_t *dest, const wchar_t *src, size_t count)`:
/// at most `count` units of `src` after `dest`'s string, then a NUL
/// (always written); returns `dest`.
#[unsafe(no_mangle)]
pub extern "C" fn wcsncat(dest: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dest = nt_types::wide(dest);
    let src = nt_types::wide(src);
    let count = nt_types::wide(count);
    let d = GuestPtr::<u16>::new(dest);
    let s = GuestPtr::<u16>::new(src);
    let start = ptr::wcslen(dest);
    let mut n = 0usize;
    while (n as u64) < count {
        let c = s.add(n).read();
        if c == 0 {
            break;
        }
        d.add(start + n).write(c);
        n += 1;
    }
    d.add(start + n).write(0);
    dest
}

/// `size_t mbstowcs(wchar_t *wcstr, const char *mbstr, size_t count)`:
/// the NUL-terminated `mbstr` in the ANSI code page (D987, as
/// `RtlMultiByteToUnicodeN`), at most `count` units stored, a NUL after
/// them when fewer than `count`; returns the units stored, NUL not counted.
/// A NULL `wcstr` returns the units the whole string needs, `count`
/// ignored. A NULL `mbstr` is `(size_t)-1`.
#[unsafe(no_mangle)]
pub extern "C" fn mbstowcs(dst: Ptr, src: Ptr, count: Ptr) -> u64 {
    let dst = nt_types::wide(dst);
    let src = nt_types::wide(src);
    let count = nt_types::wide(count);
    if src == 0 {
        return u64::MAX;
    }
    let len = u32::try_from(ptr::strlen(src)).unwrap_or(u32::MAX);
    if dst == 0 {
        let mut size = 0u32;
        RtlMultiByteToUnicodeSize(nt_types::narrow(addr_of(&mut size)), nt_types::narrow(src), len);
        return u64::from(size / 2);
    }
    let cap = count.min(u64::from(u32::MAX / 2)) as u32;
    let mut written = 0u32;
    RtlMultiByteToUnicodeN(
        nt_types::narrow(dst),
        cap * 2,
        nt_types::narrow(addr_of(&mut written)),
        nt_types::narrow(src),
        len,
    );
    let n = u64::from(written / 2);
    if n < count {
        GuestPtr::<u16>::new(dst).add(n as usize).write(0);
    }
    n
}

/// `unsigned long wcstoul(const wchar_t *str, wchar_t **end, int base)`:
/// `crt::strto`'s rules in UTF-16 units ("C" spaces, a sign, `0x` and the
/// octal `0` when `base` is 0 or 16); out of range saturates to
/// `ULONG_MAX`. A NULL `str` or a `base` other than 0 or 2 to 36 returns 0
/// with `*end` the string.
#[unsafe(no_mangle)]
pub extern "C" fn wcstoul(s: Ptr, end: Ptr, base: i32) -> u32 {
    let s = nt_types::wide(s);
    let end = nt_types::wide(end);
    if end != 0 {
        ptr::write_ptr(end, s);
    }
    if s == 0 || base == 1 || !(0..=36).contains(&base) {
        return 0;
    }
    let w = GuestPtr::<u16>::new(s);
    let r = strto::int(|i| u32::from(w.add(i).read()), base as u32, false, 32);
    if end != 0 && r.end > 0 {
        ptr::write_ptr(end, s + 2 * r.end as u64);
    }
    r.value as u32
}
