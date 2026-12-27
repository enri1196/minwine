//! The ANSI forms of five NLS functions (M11, D880): `LCMapStringA`,
//! `GetStringTypeA`, `GetDateFormatA`, `GetTimeFormatA` and
//! `EnumSystemLocalesA`, which The target program's GOG a third-party SDK, CUDA runtime and
//! HairWorks DLLs import. Windows' kernel32 jumps to kernelbase's for each
//! (native run 49113584341, D860).
//!
//! Each widens its ANSI text, calls the W form (whose checks and retained
//! data it keeps: D177, D178, D187, D188) and narrows the answer. The text
//! is in the locale's ANSI code page, or the process's with
//! `LOCALE_USE_CP_ACP` (Learn); every locale minwine has (English-US,
//! invariant) has code page 1252, as `CompareStringA` reads it (D435).

use crate::base::{TRUE, err, fail};
use crate::imports::HeapBlock;
use crate::nls;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;

/// Is the ANSI text UTF-8 (the process's code page, chosen by
/// `LOCALE_USE_CP_ACP`) rather than code page 1252?
pub(crate) fn utf8(flags: u32) -> bool {
    flags & LOCALE_USE_CP_ACP != 0 && crate::ansi::utf8()
}

/// The `n` ANSI bytes at `s` as UTF-16 units, NUL-terminated on the
/// process heap, and their count (embedded NULs kept).
pub(crate) fn widen(utf8: bool, s: u64, n: usize) -> Option<(HeapBlock, usize)> {
    let mut units = 0usize;
    crate::ansi::decode_as(utf8, s, n, |_| units += 1);
    let w = HeapBlock::new(2 * (units as u64 + 1))?;
    let mut at = w.addr();
    crate::ansi::decode_as(utf8, s, n, |u| {
        ptr::write_u16(at, u);
        at += 2;
    });
    ptr::write_u16(at, 0);
    Some((w, units))
}

/// The `n` UTF-16 units at `w` as ANSI bytes at `dst` of `cap` bytes, the
/// buffer rules of the A forms (Learn): `cap` 0 asks for the size, a
/// smaller buffer is `ERROR_INSUFFICIENT_BUFFER`. Returns the bytes, or 0.
pub(crate) fn narrow(utf8: bool, w: u64, n: usize, dst: u64, cap: i32) -> i32 {
    let units = || (0..n).map(|i| GuestPtr::<u16>::new(w).add(i).read());
    let need = if utf8 {
        let mut k = 0usize;
        for c in char::decode_utf16(units()) {
            k += c.unwrap_or(char::REPLACEMENT_CHARACTER).len_utf8();
        }
        k
    } else {
        n
    };
    if cap == 0 {
        return need as i32;
    }
    if (cap as usize) < need {
        fail(err::INSUFFICIENT_BUFFER);
        return 0;
    }
    let mut at = dst;
    let mut put = |b: u8| {
        ptr::write_u8(at, b);
        at += 1;
    };
    if utf8 {
        for c in char::decode_utf16(units()) {
            let mut b = [0u8; 4];
            c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut b).bytes().for_each(&mut put);
        }
    } else {
        units().for_each(|u| put(rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR)));
    }
    need as i32
}

/// `int LCMapStringA(LCID Locale, DWORD dwMapFlags, LPCSTR lpSrcStr, int
/// cchSrc, LPSTR lpDestStr, int cchDest)`: `LCMapStringW`'s case mapping
/// (D178) of the widened text, the counts in bytes. A NULL source, a zero
/// count, a negative `cchDest` or a NULL destination with room are
/// `ERROR_INVALID_PARAMETER` (Learn), checked here before the mapping
/// flags (inferred order).
#[unsafe(no_mangle)]
pub extern "system" fn LCMapStringA(lcid: u32, flags: u32, src: Ptr, count: i32, dst: Ptr, cap: i32) -> i32 {
    let src = nt_types::wide(src);
    let dst = nt_types::wide(dst);
    if src == 0 || count == 0 || cap < 0 || (cap > 0 && dst == 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let utf8 = utf8(flags);
    let flags = flags & !LOCALE_USE_CP_ACP;
    let n = if count < 0 { ptr::strlen(src) + 1 } else { count as usize };
    let Some((w, units)) = widen(utf8, src, n) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    // The mapping keeps the length (D178's simple case mappings).
    let Some(out) = HeapBlock::new(2 * (units as u64 + 1)) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    let m = nls::LCMapStringW(
        lcid,
        flags,
        nt_types::narrow(w.addr()),
        units as i32,
        nt_types::narrow(out.addr()),
        units as i32,
    );
    if m <= 0 {
        return 0;
    }
    narrow(utf8, out.addr(), m as usize, dst, cap)
}

/// `BOOL GetStringTypeA(LCID Locale, DWORD dwInfoType, LPCSTR lpSrcStr,
/// int cchSrc, LPWORD lpCharType)`: `GetStringTypeW`'s answer for each byte
/// (Learn: one `WORD` per character of `cchSrc`), each byte widened through
/// the locale's code page 1252, so one unit each; a negative count runs to
/// the NUL and includes it. The same buffer for both, or a NULL one, is
/// `ERROR_INVALID_PARAMETER`, as `GetStringTypeExA` has it (D210).
#[unsafe(no_mangle)]
pub extern "system" fn GetStringTypeA(_lcid: u32, kind: u32, src: Ptr, count: i32, out: Ptr) -> u32 {
    let src = nt_types::wide(src);
    let out = nt_types::wide(out);
    if src == 0 || out == 0 || src == out {
        return fail(err::INVALID_PARAMETER);
    }
    let n = if count < 0 { ptr::strlen(src) + 1 } else { count as usize };
    let Some((w, units)) = widen(false, src, n) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    nls::GetStringTypeW(kind, nt_types::narrow(w.addr()), units as i32, nt_types::narrow(out))
}

/// The NUL-terminated ANSI picture at `fmt` widened (NULL stays 0), with
/// the block that holds it.
fn picture(utf8: bool, fmt: u64) -> Result<(Option<HeapBlock>, u64), ()> {
    if fmt == 0 {
        return Ok((None, 0));
    }
    let (w, _) = widen(utf8, fmt, ptr::strlen(fmt)).ok_or(())?;
    let a = w.addr();
    Ok((Some(w), a))
}

/// The body of `GetDateFormatA` and `GetTimeFormatA`: the W form's text
/// (its checks, its pictures) narrowed into `buf`, the count with the NUL.
fn format_a(
    w_form: extern "system" fn(u32, u32, Ptr, Ptr, Ptr, i32) -> i32,
    lcid: u32,
    flags: u32,
    st: u64,
    fmt: u64,
    buf: u64,
    cch: i32,
) -> i32 {
    if cch < 0 || (buf == 0 && cch > 0) {
        fail(err::INVALID_PARAMETER);
        return 0;
    }
    let utf8 = utf8(flags);
    let Ok((_held, pic)) = picture(utf8, fmt) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    let need = w_form(lcid, flags, nt_types::narrow(st), nt_types::narrow(pic), 0, 0);
    if need <= 0 {
        return 0;
    }
    let Some(text) = HeapBlock::new(2 * need as u64) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return 0;
    };
    if w_form(lcid, flags, nt_types::narrow(st), nt_types::narrow(pic), nt_types::narrow(text.addr()), need) != need {
        return 0;
    }
    // The text and its NUL.
    narrow(utf8, text.addr(), need as usize, buf, cch)
}

/// `int GetDateFormatA(LCID Locale, DWORD dwFlags, const SYSTEMTIME
/// *lpDate, LPCSTR lpFormat, LPSTR lpDateStr, int cchDate)` (Learn):
/// `GetDateFormatW`'s date in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn GetDateFormatA(lcid: u32, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let st = nt_types::wide(st);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    format_a(nls::GetDateFormatW, lcid, flags, st, fmt, buf, cch)
}

/// `int GetTimeFormatA(LCID Locale, DWORD dwFlags, const SYSTEMTIME
/// *lpTime, LPCSTR lpFormat, LPSTR lpTimeStr, int cchTime)` (Learn):
/// `GetTimeFormatW`'s time in ANSI.
#[unsafe(no_mangle)]
pub extern "system" fn GetTimeFormatA(lcid: u32, flags: u32, st: Ptr, fmt: Ptr, buf: Ptr, cch: i32) -> i32 {
    let st = nt_types::wide(st);
    let fmt = nt_types::wide(fmt);
    let buf = nt_types::wide(buf);
    format_a(nls::GetTimeFormatW, lcid, flags, st, fmt, buf, cch)
}

/// `BOOL EnumSystemLocalesA(LOCALE_ENUMPROCA lpLocaleEnumProc, DWORD
/// dwFlags)`: `EnumSystemLocalesW`'s checks and its one locale (D177,
/// D114), the identifier `00000409` as an ANSI string.
#[unsafe(no_mangle)]
pub extern "system" fn EnumSystemLocalesA(callback: Ptr, flags: u32) -> u32 {
    let callback = nt_types::wide(callback);
    if callback == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    if flags & !7 != 0 || flags & 3 == 3 {
        return fail(err::INVALID_FLAGS);
    }
    // ALTERNATE_SORTS alone requests only alternate sorts; none retained.
    if flags != 4 {
        let mut lcid = *b"00000409\0";
        ptr::call1(callback, lcid.as_mut_ptr() as u64);
    }
    TRUE
}
