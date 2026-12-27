//! The conversions between multibyte and wide text in a locale's code page
//! (D107, D182, D889, D894 to D896).

use core::sync::atomic::AtomicU64;

use crt::abi::MbState;
use crt::locale::{Locale, State};
use crt::secure::{EILSEQ, EINVAL, ERANGE, Pending, STRUNCATE, Step, TRUNCATE, utf8_step};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};

use crate::{Crt, errno};

/// The locale of the C runtime `st` on this thread.
pub fn state_in(st: impl Crt) -> State {
    st.locale()
}

/// The locale a `_locale_t` argument gives (D892, D895): the categories of
/// the block `_create_locale` made, or `st`'s locale on this thread when it
/// is NULL.
pub fn locale_of(st: impl Crt, locale: u64) -> State {
    if locale == 0 { st.locale() } else { State(GuestPtr::<crt::abi::LocaleObject>::new(locale).read().state) }
}

/// The code page `st`'s narrow file names are in: UTF-8 in a UTF-8 locale,
/// else the ANSI one (D105, D888, D890).
pub fn file_codepage_in(st: impl Crt) -> u32 {
    if st.locale().get(2) == Locale::Utf8 { 65001 } else { 0 }
}

/// The `LC_CTYPE` locale of [`locale_of`].
pub fn ctype_of(st: impl Crt, locale: u64) -> Locale {
    locale_of(st, locale).get(2)
}

/// `st`'s multibyte code page (`_setmbcp`).
pub fn mbcp_in(st: impl Crt) -> u32 {
    st.mbcp()
}

/// [`mb_to_wide`] in state `st`'s `LC_CTYPE` locale.
pub fn mb_to_wide_in(st: impl Crt, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    mb_to_wide_at(state_in(st).get(2), bytes)
}

/// [`mb_to_wide`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
pub fn mb_to_wide_at(ctype: Locale, bytes: &[u8]) -> Option<([u16; 2], usize, usize)> {
    let first = *bytes.first()?;
    match ctype {
        Locale::C => Some(([u16::from(first), 0], 1, 1)),
        Locale::Ansi => Some(([rtl::cp1252::to_unicode(first), 0], 1, 1)),
        Locale::Utf8 => {
            let n = match first {
                0..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return None,
            };
            let ch = core::str::from_utf8(bytes.get(..n)?).ok()?.chars().next()?;
            let mut buf = [0; 2];
            let units = ch.encode_utf16(&mut buf).len();
            Some((buf, units, n))
        }
    }
}

/// [`wide_to_mb`] in state `st`'s `LC_CTYPE` locale.
pub fn wide_to_mb_in(st: impl Crt, c: u32) -> Option<([u8; 4], usize)> {
    wide_to_mb_at(state_in(st).get(2), c)
}

/// [`wide_to_mb`] in the `LC_CTYPE` locale `ctype` (D895: a `_locale_t`'s).
pub fn wide_to_mb_at(ctype: Locale, c: u32) -> Option<([u8; 4], usize)> {
    match ctype {
        Locale::C => (c < 256).then_some(([c as u8, 0, 0, 0], 1)),
        Locale::Ansi => Some(([rtl::cp1252::from_unicode(u16::try_from(c).ok()?)?, 0, 0, 0], 1)),
        Locale::Utf8 => {
            let mut b = [0; 4];
            let n = char::from_u32(c)?.encode_utf8(&mut b).len();
            Some((b, n))
        }
    }
}

/// The character at `src`, at most `max` bytes, in the `LC_CTYPE` locale
/// `ctype`: its UTF-16 units and bytes, or `None` if it is invalid there.
pub fn read_character(ctype: Locale, src: u64, max: usize) -> Option<([u16; 2], usize, usize)> {
    if max == 0 {
        return None;
    }
    let mut bytes = [0; 4];
    bytes[0] = ptr::read_u8(src);
    let n = if ctype == Locale::Utf8 {
        match bytes[0] {
            0..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => return None,
        }
    } else {
        1
    };
    if max < n {
        return None;
    }
    for (i, byte) in bytes.iter_mut().enumerate().take(n).skip(1) {
        *byte = GuestPtr::<u8>::new(src).add(i).read();
        if *byte == 0 {
            return None;
        }
    }
    mb_to_wide_at(ctype, &bytes[..n])
}

pub fn mbtowc_in(st: impl Crt, out: u64, src: u64, max: usize) -> i32 {
    mbtowc_l_in(st, out, src, max, 0)
}

/// msvcrt's gives 0 for no bytes, without an error (r1, D1402).
pub fn mbtowc_l_in<S: Crt>(st: S, out: u64, src: u64, max: usize, locale: u64) -> i32 {
    if src == 0 || S::LEGACY_TEXT && max == 0 {
        return 0;
    }
    let Some((units, count, bytes)) = read_character(ctype_of(st, locale), src, max) else {
        errno::set_in(st, errno::EILSEQ);
        return -1;
    };
    if out != 0 {
        ptr::write_u16(out, if count == 1 { units[0] } else { 0xfffd });
    }
    if units[0] == 0 { 0 } else { bytes as i32 }
}

pub fn wctomb_in(st: impl Crt, out: u64, unit: u16) -> i32 {
    wctomb_l_in(st, out, unit, 0)
}

pub fn wctomb_l_in(st: impl Crt, out: u64, unit: u16, locale: u64) -> i32 {
    if out == 0 {
        return 0;
    }
    let Some((b, n)) = wide_to_mb_at(ctype_of(st, locale), u32::from(unit)) else {
        errno::set_in(st, errno::EILSEQ);
        return -1;
    };
    for (i, &v) in b[..n].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    n as i32
}

pub fn mbstowcs_in(st: impl Crt, out: u64, src: u64, max: usize) -> usize {
    mbstowcs_l_in(st, out, src, max, 0)
}

pub fn mbstowcs_l_in(st: impl Crt, out: u64, src: u64, max: usize, locale: u64) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, usize::MAX);
    }
    let ctype = ctype_of(st, locale);
    let (mut bytes, mut written) = (0, 0);
    while out == 0 || written < max {
        let Some((units, n, used)) = read_character(ctype, src + bytes, 4) else {
            errno::set_in(st, errno::EILSEQ);
            return usize::MAX;
        };
        if out != 0 && n > max - written {
            break;
        }
        if out != 0 {
            for (i, &u) in units[..n].iter().enumerate() {
                GuestPtr::<u16>::new(out).add(written + i).write(u);
            }
        }
        if units[0] == 0 {
            break;
        }
        written += n;
        bytes += used as u64;
    }
    written
}

pub fn wcstombs_in(st: impl Crt, out: u64, src: u64, max: usize) -> usize {
    wcstombs_l_in(st, out, src, max, 0)
}

pub fn wcstombs_l_in(st: impl Crt, out: u64, src: u64, max: usize, locale: u64) -> usize {
    if src == 0 || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, usize::MAX);
    }
    let ctype = ctype_of(st, locale);
    if out == 0 && ctype == Locale::C {
        // The units are only counted, one with no byte too (run 52106714478
        // for msvcrt, for ucrtbase inferred).
        return ptr::wcslen(src);
    }
    let (mut units, mut written) = (0, 0);
    while out == 0 || written < max {
        let u = GuestPtr::<u16>::new(src).add(units).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && ctype == Locale::Utf8 {
            let low = GuestPtr::<u16>::new(src).add(units + 1).read();
            if !(0xdc00..=0xdfff).contains(&low) {
                errno::set_in(st, errno::EILSEQ);
                return usize::MAX;
            }
            c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
            used = 2;
        }
        let Some((b, n)) = wide_to_mb_at(ctype, c) else {
            errno::set_in(st, errno::EILSEQ);
            return usize::MAX;
        };
        if out != 0 && n > max - written {
            break;
        }
        if out != 0 {
            for (i, &v) in b[..n].iter().enumerate() {
                GuestPtr::<u8>::new(out).add(written + i).write(v);
            }
        }
        if u == 0 {
            break;
        }
        written += n;
        units += used;
    }
    written
}

pub fn mbstrlen_in(st: impl Crt, s: u64) -> u64 {
    mbstrlen_l_in(st, s, 0)
}

pub fn mbstrlen_l_in(st: impl Crt, s: u64, locale: u64) -> u64 {
    if s == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    mb_characters(st, ctype_of(st, locale), s, u64::MAX)
}

/// The characters of `s` in the `LC_CTYPE` locale `ctype` before the
/// terminator or byte `max`, whichever comes first: `max` when no
/// terminator ends a whole character within `max` bytes (Learn "strnlen,
/// ..., _mbstrnlen"); an invalid character is -1 with `EILSEQ`.
pub fn mb_characters(st: impl Crt, ctype: Locale, s: u64, max: u64) -> u64 {
    let (mut n, mut at) = (0u64, s);
    while at - s < max && ptr::read_u8(at) != 0 {
        let room = (max - (at - s)).min(4) as usize;
        let Some((_, _, used)) = read_character(ctype, at, room) else {
            if room < 4 && read_character(ctype, at, 4).is_some() {
                // A whole character does not fit before `max`.
                return max;
            }
            errno::set_in(st, EILSEQ);
            return u64::MAX;
        };
        n += 1;
        at += used as u64;
    }
    if at - s >= max { max } else { n }
}

pub fn mbstrnlen_in(st: impl Crt, s: u64, max: u64) -> u64 {
    mbstrnlen_l_in(st, s, max, 0)
}

pub fn mbstrnlen_l_in(st: impl Crt, s: u64, max: u64, locale: u64) -> u64 {
    if s == 0 || max > i32::MAX as u64 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    mb_characters(st, ctype_of(st, locale), s, max)
}

/// The internal `mbstate_t` objects used for a NULL state argument, one
/// per function (Learn: "a static internal conversion state object"),
/// shared by the plain function and its twin: the twin completes a UTF-8
/// sequence the application's call left incomplete (r1 `locale-mbrtowc-split
/// plain=-2 twin=1 char=0xe4`: C3 then A4 is U+00E4; `locale-mbrlen-split
/// plain=-2 twin=1`; D890 corrects D888's reading). Each call converts in
/// its own state's locale.
pub static MBRTOWC_STATE: AtomicU64 = AtomicU64::new(0);

pub static MBRLEN_STATE: AtomicU64 = AtomicU64::new(0);

/// `wcrtomb`'s, by CRT state: the OS state has its own `mbstate_t`
/// objects (r1 `locale-mbrtowc-split`, D888).
pub static WCRTOMB_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub fn state_at(ps: u64, internal: &AtomicU64) -> u64 {
    if ps != 0 { ps } else { internal.as_ptr() as u64 }
}

/// `mbstate_t` ([`MbState`]): `_Wchar` and `_Byte` hold the pending
/// sequence, `_State` is zero.
pub fn load_pending(ps: u64) -> Pending {
    let ps = GuestPtr::<MbState>::new(ps);
    Pending::unpack(field!(ps, MbState.wchar).read(), field!(ps, MbState.byte).read())
}

pub fn store_pending(ps: u64, p: Pending) {
    let ps = GuestPtr::<MbState>::new(ps);
    let (w, n) = p.pack();
    field!(ps, MbState.wchar).write(w);
    field!(ps, MbState.byte).write(n);
    field!(ps, MbState.state).write(0);
}

/// `mbrtowc` in CRT state `cs`: its `LC_CTYPE` locale, its `errno`.
pub fn mbrtowc_at(cs: impl Crt, out: u64, src: u64, n: u64, ps: u64) -> u64 {
    let (src, n) = if src == 0 { (c"".as_ptr() as u64, 1) } else { (src, n) };
    let mut st = load_pending(ps);
    let mut used = 0u64;
    let ch = if state_in(cs).get(2) == Locale::Utf8 {
        loop {
            if used == n {
                store_pending(ps, st);
                return u64::MAX - 1;
            }
            let b = GuestPtr::<u8>::new(src).add(used as usize).read();
            used += 1;
            match utf8_step(&mut st, &[b]) {
                Step::Done { ch, .. } => break ch,
                Step::Incomplete => {}
                Step::Invalid => {
                    store_pending(ps, Pending::default());
                    errno::set_in(cs, EILSEQ);
                    return u64::MAX;
                }
            }
        }
    } else {
        if n == 0 {
            return u64::MAX - 1;
        }
        used = 1;
        let Some((units, _, _)) = mb_to_wide_in(cs, &[ptr::read_u8(src)]) else {
            errno::set_in(cs, EILSEQ);
            return u64::MAX;
        };
        u32::from(units[0])
    };
    store_pending(ps, Pending::default());
    let ch = crt::secure::single_wchar(ch);
    if out != 0 {
        ptr::write_u16(out, ch);
    }
    if ch == 0 { 0 } else { used }
}

pub fn mbrtowc_in(st: impl Crt, out: u64, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(st, out, src, n, state_at(ps, &MBRTOWC_STATE))
}

pub static MBSRTOWCS_STATE: AtomicU64 = AtomicU64::new(0);

pub fn mbsrtowcs_in(st: impl Crt, out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let ps = state_at(ps, &MBSRTOWCS_STATE);
    let mut at = ptr::read_ptr(src);
    if at == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let mut n = 0u64;
    while out == 0 || n < count {
        let mut unit = 0u16;
        let used = mbrtowc_at(st, ptr::addr_of(&mut unit), at, u64::MAX, ps);
        if used == u64::MAX {
            if out != 0 {
                ptr::write_ptr(src, at);
            }
            return u64::MAX;
        }
        if out != 0 {
            GuestPtr::<u16>::new(out).add(n as usize).write(unit);
        }
        if unit == 0 {
            if out != 0 {
                ptr::write_ptr(src, 0);
            }
            return n;
        }
        at += used;
        n += 1;
    }
    ptr::write_ptr(src, at);
    n
}

/// `wcsrtombs`'s, by CRT state (D888).
pub static WCSRTOMBS_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub fn wcsrtombs_in(st: impl Crt, out: u64, src: u64, count: u64, ps: u64) -> u64 {
    if src == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    let ps = state_at(ps, &WCSRTOMBS_STATE[st.index()]);
    let at = ptr::read_ptr(src);
    if at == 0 {
        return crate::invalid::fail_in(st, u64::MAX);
    }
    store_pending(ps, Pending::default());
    let units = GuestPtr::<u16>::new(at);
    let dst = GuestPtr::<u8>::new(out);
    let (mut i, mut n) = (0usize, 0u64);
    loop {
        let u = units.add(i).read();
        let mut c = u32::from(u);
        let mut used = 1;
        if (0xd800..=0xdbff).contains(&u) && state_in(st).get(2) == Locale::Utf8 {
            let low = units.add(i + 1).read();
            if (0xdc00..=0xdfff).contains(&low) {
                c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                used = 2;
            }
        }
        let Some((b, k)) = wide_to_mb_in(st, c).filter(|_| !(0xd800..=0xdfff).contains(&c)) else {
            if out != 0 {
                ptr::write_ptr(src, units.add(i).addr());
            }
            errno::set_in(st, EILSEQ);
            return u64::MAX;
        };
        if out != 0 && n + k as u64 > count {
            ptr::write_ptr(src, units.add(i).addr());
            return n;
        }
        if out != 0 {
            for (j, &v) in b[..k].iter().enumerate() {
                dst.add(n as usize + j).write(v);
            }
        }
        if u == 0 {
            if out != 0 {
                ptr::write_ptr(src, 0);
            }
            return n;
        }
        n += k as u64;
        i += used;
    }
}

pub fn mbrlen_in(st: impl Crt, src: u64, n: u64, ps: u64) -> u64 {
    mbrtowc_at(st, 0, src, n, state_at(ps, &MBRLEN_STATE))
}

pub fn wcrtomb_in(st: impl Crt, out: u64, wc: u16, ps: u64) -> u64 {
    let ps = state_at(ps, &WCRTOMB_STATE[st.index()]);
    let (out, wc) = if out == 0 { (0, 0) } else { (out, wc) };
    store_pending(ps, Pending::default());
    let Some((b, k)) = wide_to_mb_in(st, u32::from(wc)) else {
        errno::set_in(st, EILSEQ);
        return u64::MAX;
    };
    if out == 0 {
        return 1;
    }
    for (i, &v) in b[..k].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    k as u64
}

pub fn fail_s(st: impl Crt, ret: u64, dst: u64, size: u64, e: i32, unit: u64) -> i32 {
    if ret != 0 && e != EINVAL {
        ptr::write_ptr(ret, 0);
    }
    if dst != 0 && size != 0 {
        if unit == 2 { ptr::write_u16(dst, 0) } else { ptr::write_u8(dst, 0) }
    }
    if e != EILSEQ {
        crate::invalid::parameter_for(st);
    }
    errno::set_in(st, e);
    e
}

/// The next character of the narrow string at `src`: its UTF-16 units and
/// bytes, or `None` if it is invalid in the locale.
pub fn next_narrow(ctype: Locale, src: u64) -> Option<([u16; 2], usize, usize)> {
    read_character(ctype, src, 4)
}

pub fn mbstowcs_s_in(st: impl Crt, ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    mbstowcs_s_l_in(st, ret, dst, size, src, count, 0)
}

pub fn mbstowcs_s_l_in(st: impl Crt, ret: u64, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 2);
    }
    let ctype = ctype_of(st, locale);
    let (mut bytes, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        let Some((units, n, used)) = next_narrow(ctype, src + bytes) else {
            return fail_s(st, ret, dst, size, EILSEQ, 2);
        };
        if units[0] == 0 {
            break;
        }
        let n = n as u64;
        if dst != 0 {
            if count != TRUNCATE && stored + n > count {
                break;
            }
            if stored + n > size - 1 {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE, 2);
            }
            for (i, &u) in units[..n as usize].iter().enumerate() {
                GuestPtr::<u16>::new(dst).add(stored as usize + i).write(u);
            }
        }
        stored += n;
        bytes += used as u64;
    }
    if dst != 0 {
        GuestPtr::<u16>::new(dst).add(stored as usize).write(0);
    }
    if ret != 0 {
        ptr::write_ptr(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

/// The next character of the UTF-16 string at `src` (a surrogate pair is
/// one in UTF-8) in the locale's code page: its bytes and the units it
/// took, or `None`.
pub fn next_wide(ctype: Locale, src: u64) -> Option<([u8; 4], usize, u64)> {
    let u = ptr::read_u16(src);
    if (0xd800..=0xdbff).contains(&u) && ctype == Locale::Utf8 {
        let low = GuestPtr::<u16>::new(src).add(1).read();
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        let c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
        return wide_to_mb_at(ctype, c).map(|(b, n)| (b, n, 2));
    }
    wide_to_mb_at(ctype, u32::from(u)).map(|(b, n)| (b, n, 1))
}

pub fn wcstombs_s_in(st: impl Crt, ret: u64, dst: u64, size: u64, src: u64, count: u64) -> i32 {
    wcstombs_s_l_in(st, ret, dst, size, src, count, 0)
}

pub fn wcstombs_s_l_in(st: impl Crt, ret: u64, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 1);
    }
    let ctype = ctype_of(st, locale);
    let (mut units, mut stored, mut truncated) = (0u64, 0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && stored == count {
            break;
        }
        if GuestPtr::<u16>::new(src).add(units as usize).read() == 0 {
            break;
        }
        let Some((b, n, used)) = next_wide(ctype, src + 2 * units) else {
            return fail_s(st, ret, dst, size, EILSEQ, 1);
        };
        let n = n as u64;
        if dst != 0 {
            if count != TRUNCATE && stored + n > count {
                break;
            }
            let capacity = if count == TRUNCATE { size } else { size - 1 };
            if !crt::secure::conversion_fits(capacity, stored, n) {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE, 1);
            }
            for (i, &v) in b[..n as usize].iter().enumerate() {
                GuestPtr::<u8>::new(dst).add(stored as usize + i).write(v);
            }
        }
        stored += n;
        units += used;
    }
    if dst != 0 {
        if stored == size {
            stored -= 1;
            truncated = true;
        }
        GuestPtr::<u8>::new(dst).add(stored as usize).write(0);
    }
    if ret != 0 {
        ptr::write_ptr(ret, stored + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

pub fn btowc_in(st: impl Crt, c: i32) -> u16 {
    if !(0..=255).contains(&c) {
        return 0xffff;
    }
    match mb_to_wide_in(st, &[c as u8]) {
        Some((units, 1, 1)) => units[0],
        _ => 0xffff,
    }
}

pub fn wctob_in(st: impl Crt, c: u16) -> i32 {
    if c == 0xffff {
        return -1;
    }
    match wide_to_mb_in(st, u32::from(c)) {
        Some((b, 1)) => i32::from(b[0]),
        _ => -1,
    }
}

pub fn mblen_in(st: impl Crt, src: u64, max: usize) -> i32 {
    mblen_l_in(st, src, max, 0)
}

pub fn mblen_l_in(st: impl Crt, src: u64, max: usize, locale: u64) -> i32 {
    mbtowc_l_in(st, 0, src, max, locale)
}

/// `mbsrtowcs_s`'s internal state, shared by the twin as `mbsrtowcs`'s
/// (D894, inferred from D890's restartable rule).
pub static MBSRTOWCS_S_STATE: AtomicU64 = AtomicU64::new(0);

/// `wcrtomb_s`'s and `wcsrtombs_s`'s, by CRT state as `wcrtomb`'s (D888).
pub static WCRTOMB_S_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub static WCSRTOMBS_S_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// An `EILSEQ` of a restartable `_s` conversion (Learn): the count -1, the
/// destination emptied, no handler.
pub fn ilseq_s(st: impl Crt, ret: u64, dst: u64, size: u64, unit: u64) -> i32 {
    if ret != 0 {
        ptr::write_ptr(ret, u64::MAX);
    }
    fail_s(st, 0, dst, size, EILSEQ, unit)
}

pub fn mbsrtowcs_s_in(st: impl Crt, ret: u64, dst: u64, size: u64, src: u64, count: u64, ps: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 || ptr::read_ptr(src) == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 2);
    }
    let ps = state_at(ps, &MBSRTOWCS_S_STATE);
    let mut at = ptr::read_ptr(src);
    let (mut n, mut truncated) = (0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && n == count {
            break;
        }
        let mut unit = 0u16;
        let used = mbrtowc_at(st, ptr::addr_of(&mut unit), at, u64::MAX, ps);
        if used == u64::MAX {
            return ilseq_s(st, ret, dst, size, 2);
        }
        if unit == 0 {
            if dst != 0 {
                GuestPtr::<u16>::new(dst).add(n as usize).write(0);
                ptr::write_ptr(src, 0);
            }
            if ret != 0 {
                ptr::write_ptr(ret, n + 1);
            }
            return 0;
        }
        if dst != 0 {
            if n + 1 >= size {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE, 2);
            }
            GuestPtr::<u16>::new(dst).add(n as usize).write(unit);
        }
        n += 1;
        at += used;
    }
    GuestPtr::<u16>::new(dst).add(n as usize).write(0);
    ptr::write_ptr(src, at);
    if ret != 0 {
        ptr::write_ptr(ret, n + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

pub fn wcsrtombs_s_in(st: impl Crt, ret: u64, dst: u64, size: u64, src: u64, count: u64, ps: u64) -> i32 {
    if (dst == 0) != (size == 0) || src == 0 || ptr::read_ptr(src) == 0 {
        return fail_s(st, ret, dst, size, EINVAL, 1);
    }
    store_pending(state_at(ps, &WCSRTOMBS_S_STATE[st.index()]), Pending::default());
    let mut at = ptr::read_ptr(src);
    let (mut n, mut truncated) = (0u64, false);
    loop {
        if dst != 0 && count != TRUNCATE && n == count {
            break;
        }
        if ptr::read_u16(at) == 0 {
            if dst != 0 {
                GuestPtr::<u8>::new(dst).add(n as usize).write(0);
                ptr::write_ptr(src, 0);
            }
            if ret != 0 {
                ptr::write_ptr(ret, n + 1);
            }
            return 0;
        }
        let Some((b, k, used)) = next_wide(state_in(st).get(2), at) else {
            return ilseq_s(st, ret, dst, size, 1);
        };
        let k = k as u64;
        if dst != 0 {
            if count != TRUNCATE && n + k > count {
                break;
            }
            if n + k >= size {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE, 1);
            }
            for (i, &v) in b[..k as usize].iter().enumerate() {
                GuestPtr::<u8>::new(dst).add(n as usize + i).write(v);
            }
        }
        n += k;
        at += 2 * used;
    }
    GuestPtr::<u8>::new(dst).add(n as usize).write(0);
    ptr::write_ptr(src, at);
    if ret != 0 {
        ptr::write_ptr(ret, n + 1);
    }
    if truncated { STRUNCATE } else { 0 }
}

pub fn wcrtomb_s_in(st: impl Crt, ret: u64, out: u64, size: u64, wc: u16, ps: u64) -> i32 {
    store_pending(state_at(ps, &WCRTOMB_S_STATE[st.index()]), Pending::default());
    if out == 0 {
        if ret != 0 {
            ptr::write_ptr(ret, 1);
        }
        return 0;
    }
    let Some((b, k)) = wide_to_mb_in(st, u32::from(wc)).filter(|_| !(0xd800..=0xdfff).contains(&wc)) else {
        if ret != 0 {
            ptr::write_ptr(ret, u64::MAX);
        }
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    if size == 0 || (k as u64) > size {
        return crate::invalid::fail_in(st, EINVAL);
    }
    for (i, &v) in b[..k].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(v);
    }
    if ret != 0 {
        ptr::write_ptr(ret, k as u64);
    }
    0
}

pub fn wctomb_s_in(st: impl Crt, ret: u64, out: u64, size: u64, wc: u16) -> i32 {
    wctomb_s_l_in(st, ret, out, size, wc, 0)
}

/// msvcrt answers whether the encoding has states, 0, for a NULL buffer with a
/// size, and measures the character for one without (native run 52106714478,
/// D1418); in ucrtbase it is the other way round, by Learn.
pub fn wctomb_s_l_in<S: Crt>(st: S, ret: u64, out: u64, size: u64, wc: u16, locale: u64) -> i32 {
    let asks = out == 0 && (size > 0) == S::LEGACY_TEXT;
    if (out == 0 && size > 0 && !asks) || size > i32::MAX as u64 {
        return crate::invalid::fail_in(st, EINVAL);
    }
    if asks {
        if ret != 0 {
            ptr::write_u32(ret, 0);
        }
        return 0;
    }
    let Some((b, k)) = wide_to_mb_at(ctype_of(st, locale), u32::from(wc)) else {
        if ret != 0 {
            ptr::write_u32(ret, u32::MAX);
        }
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    if out != 0 {
        if (k as u64) > size {
            return crate::invalid::fail_in(st, EINVAL);
        }
        for (i, &v) in b[..k].iter().enumerate() {
            GuestPtr::<u8>::new(out).add(i).write(v);
        }
    }
    if ret != 0 {
        ptr::write_u32(ret, k as u32);
    }
    0
}

/// `_wsetlocale` over `setlocale` of the calling runtime, which takes a narrow
/// name or NULL: the result in UTF-16 in the 512 units at `buf`. A name with a
/// unit above 0x7F, or longer than 255 units, names no locale minwine has:
/// NULL (inferred).
pub fn wsetlocale(category: i32, name: u64, buf: u64, setlocale: impl Fn(u64) -> u64) -> u64 {
    let mut narrow = [0u8; 256];
    let arg = if name == 0 {
        0
    } else {
        let w = GuestPtr::<u16>::new(name);
        let mut i = 0;
        loop {
            let u = w.add(i).read();
            if u == 0 {
                break;
            }
            if u >= 0x80 || i == narrow.len() - 1 {
                // An invalid category reports as `setlocale` reports it.
                if !(0..=5).contains(&category) {
                    setlocale(0);
                }
                return 0;
            }
            narrow[i] = u as u8;
            i += 1;
        }
        ptr::addr_of(&mut narrow)
    };
    let r = setlocale(arg);
    if r == 0 {
        return 0;
    }
    let out = GuestPtr::<u16>::new(buf);
    let mut i = 0;
    while i < 511 {
        let b = GuestPtr::<u8>::new(r).add(i).read();
        if b == 0 {
            break;
        }
        out.add(i).write(u16::from(b));
        i += 1;
    }
    out.add(i).write(0);
    out.addr()
}
