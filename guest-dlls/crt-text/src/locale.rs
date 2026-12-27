//! The conversions between multibyte and wide text in a locale's code page
//! (D107, D182, D889, D894 to D896).

use core::sync::atomic::AtomicU64;

use crt::abi::{LocaleObject, MbState};
use crt::locale::{Locale, State};
use crt::secure::{EILSEQ, EINVAL, ERANGE, Pending, STRUNCATE, Step, utf8_step};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, start_of};

use crate::unit::{Unit, answer, length_within, put};
use crate::{Crt, errno};

/// `_locale_t`: a locale `_create_locale` made, or NULL for the runtime's own
/// on this thread.
pub type LocalePtr = GuestPtr<LocaleObject>;

/// `_TRUNCATE`.
const TRUNCATE: usize = crt::secure::TRUNCATE as usize;

/// `(size_t)-1`: an invalid character or argument.
const INVALID: usize = usize::MAX;
/// `(size_t)-2`: the start of a character, whose rest the state waits for.
const INCOMPLETE: usize = usize::MAX - 1;

/// The locale of the C runtime `st` on this thread.
pub fn state_in(st: impl Crt) -> State {
    st.locale()
}

/// The locale a `_locale_t` argument gives (D892, D895): the categories of
/// the block `_create_locale` made, or `st`'s locale on this thread when it
/// is NULL.
pub fn locale_of(st: impl Crt, locale: LocalePtr) -> State {
    if locale.is_null() { st.locale() } else { State(field!(locale, LocaleObject.state).read()) }
}

/// The code page `st`'s narrow file names are in: UTF-8 in a UTF-8 locale,
/// else the ANSI one (D105, D888, D890).
pub fn file_codepage_in(st: impl Crt) -> u32 {
    if st.locale().get(2) == Locale::Utf8 { 65001 } else { 0 }
}

/// The `LC_CTYPE` locale of [`locale_of`].
pub fn ctype_of(st: impl Crt, locale: LocalePtr) -> Locale {
    locale_of(st, locale).get(2)
}

/// `st`'s multibyte code page (`_setmbcp`).
pub fn mbcp_in(st: impl Crt) -> u32 {
    st.mbcp()
}

/// The character of byte `b` in a locale whose code page has one byte for each;
/// `None` in "C" and UTF-8.
pub fn letter_of(ctype: Locale, b: u8) -> Option<u16> {
    match ctype {
        Locale::Ansi => Some(rtl::cp1252::to_unicode(b)),
        Locale::Oem => Some(rtl::cp437::to_unicode(b)),
        Locale::C | Locale::Utf8 => None,
    }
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
        Locale::Oem => Some(([rtl::cp437::to_unicode(first), 0], 1, 1)),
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
        Locale::Oem => Some(([rtl::cp437::from_unicode(u16::try_from(c).ok()?)?, 0, 0, 0], 1)),
        Locale::Utf8 => {
            let mut b = [0; 4];
            let n = char::from_u32(c)?.encode_utf8(&mut b).len();
            Some((b, n))
        }
    }
}

/// Whether the `LC_CTYPE` locale of `st` has bytes for `c`.
pub fn has_character(st: impl Crt, c: u16) -> bool {
    wide_to_mb_at(state_in(st).get(2), c.into()).is_some()
}

/// The byte that Windows' converter of one character leaves for one that `ctype` has not
/// (native run C16).
pub fn substitute(ctype: Locale) -> Option<u8> {
    match ctype {
        Locale::C => Some(0),
        Locale::Ansi | Locale::Oem => Some(b'?'),
        Locale::Utf8 => None,
    }
}

/// Why there is no character.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoCharacter {
    /// The text ends inside it.
    Cut,
    Invalid,
}

/// The character at `src`, at most `max` bytes, in the `LC_CTYPE` locale
/// `ctype`: its UTF-16 units and bytes. In UTF-8 a byte that cannot go on with the
/// character is found before the end of a text that cuts it (native run C17).
pub fn read_character(ctype: Locale, src: GuestPtr<u8>, max: usize) -> Result<([u16; 2], usize, usize), NoCharacter> {
    if max == 0 {
        return Err(NoCharacter::Invalid);
    }
    let mut bytes = [0; 4];
    bytes[0] = src.read();
    let n = if ctype == Locale::Utf8 {
        match bytes[0] {
            0..=0x7f => 1,
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return Err(NoCharacter::Invalid),
        }
    } else {
        1
    };
    for (i, byte) in bytes.iter_mut().enumerate().take(n.min(max)).skip(1) {
        *byte = src.add(i).read();
        if !matches!(*byte, 0x80..=0xbf) {
            return Err(NoCharacter::Invalid);
        }
    }
    if max < n {
        return Err(NoCharacter::Cut);
    }
    mb_to_wide_at(ctype, &bytes[..n]).ok_or(NoCharacter::Invalid)
}

pub fn mbtowc_in(st: impl Crt, out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize) -> i32 {
    mbtowc_l_in(st, out, src, max, LocalePtr::null())
}

/// 0 for no bytes, without an error (r1, D1402, and native run C17). A character that the
/// count cuts is -1 without `EILSEQ` (native run C16).
pub fn mbtowc_l_in(st: impl Crt, out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> i32 {
    if src.is_null() || max == 0 {
        return 0;
    }
    let (units, count, bytes) = match read_character(ctype_of(st, locale), src, max) {
        Ok(character) => character,
        Err(why) => {
            if why == NoCharacter::Invalid {
                errno::set_in(st, errno::EILSEQ);
            }
            return -1;
        }
    };
    answer(out, if count == 1 { units[0] } else { 0xfffd });
    if units[0] == 0 { 0 } else { bytes as i32 }
}

pub fn wctomb_in(st: impl Crt, out: GuestPtr<u8>, unit: u16) -> i32 {
    wctomb_l_in(st, out, unit, LocalePtr::null())
}

/// A character that the locale has not leaves its [`substitute`].
pub fn wctomb_l_in(st: impl Crt, out: GuestPtr<u8>, unit: u16, locale: LocalePtr) -> i32 {
    if out.is_null() {
        return 0;
    }
    let ctype = ctype_of(st, locale);
    let Some((b, n)) = wide_to_mb_at(ctype, u32::from(unit)) else {
        if let Some(byte) = substitute(ctype) {
            out.write(byte);
        }
        errno::set_in(st, errno::EILSEQ);
        return -1;
    };
    put(out, &b[..n]);
    n as i32
}

pub fn mbstowcs_in(st: impl Crt, out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize) -> usize {
    mbstowcs_l_in(st, out, src, max, LocalePtr::null())
}

/// ucrtbase's looks at the count only where Windows converts by a code page of one
/// byte for each character, and msvcrt's always (native run C14, D1463). In UTF-8 a text
/// whose first character is invalid leaves an empty string (native run C17).
pub fn mbstowcs_l_in<S: Crt>(st: S, out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize {
    if let Some(result) = nothing_to_convert(st, out.is_null(), src.is_null(), max) {
        return result;
    }
    let ctype = ctype_of(st, locale);
    if matches!(ctype, Locale::Ansi | Locale::Oem) && !out.is_null() && max > i32::MAX as usize {
        errno::set_in(st, errno::EILSEQ);
        return INVALID;
    }
    let (mut bytes, mut written) = (0, 0);
    while out.is_null() || written < max {
        let Ok((units, n, used)) = read_character(ctype, src.add(bytes), 4) else {
            if ctype == Locale::Utf8 && written == 0 {
                answer(out, 0);
            }
            errno::set_in(st, errno::EILSEQ);
            return INVALID;
        };
        if !out.is_null() {
            if n > max - written {
                break;
            }
            put(out.add(written), &units[..n]);
        }
        if units[0] == 0 {
            break;
        }
        written += n;
        bytes += used;
    }
    written
}

pub fn wcstombs_in(st: impl Crt, out: GuestPtr<u8>, src: GuestPtr<u16>, max: usize) -> usize {
    wcstombs_l_in(st, out, src, max, LocalePtr::null())
}

/// What `mbstowcs` and `wcstombs` answer before they read the text: 0 for no room in
/// a buffer, for a NULL text too, and an invalid parameter for a NULL text or a
/// count that msvcrt refuses (native run C14, D1463).
fn nothing_to_convert<S: Crt>(st: S, no_buffer: bool, no_text: bool, max: usize) -> Option<usize> {
    if !no_buffer && max == 0 {
        return Some(0);
    }
    (no_text || S::LEGACY_TEXT && max > i32::MAX as usize).then(|| crate::invalid::fail_late(st, INVALID))
}

/// In a code page a character that it has not is written as its [`substitute`], and the
/// result is -1 with `EILSEQ` in the end; in "C" the first one ends the conversion, and in
/// UTF-8 one is found behind the last place too (native run C17).
pub fn wcstombs_l_in(st: impl Crt, out: GuestPtr<u8>, src: GuestPtr<u16>, max: usize, locale: LocalePtr) -> usize {
    if let Some(result) = nothing_to_convert(st, out.is_null(), src.is_null(), max) {
        return result;
    }
    let ctype = ctype_of(st, locale);
    if out.is_null() && ctype == Locale::C {
        // The units are only counted, one with no byte too (run 52106714478
        // for msvcrt, for ucrtbase inferred).
        return u16::length(src);
    }
    let (mut units, mut written, mut missing) = (0, 0, false);
    while out.is_null() || written < max || ctype == Locale::Utf8 {
        let (b, n, used) = match next_wide(ctype, src.add(units)) {
            Some(character) => character,
            None if matches!(ctype, Locale::Ansi | Locale::Oem) => {
                missing = true;
                ([b'?', 0, 0, 0], 1, 1)
            }
            None => {
                errno::set_in(st, errno::EILSEQ);
                return INVALID;
            }
        };
        if !out.is_null() {
            if n > max - written {
                break;
            }
            put(out.add(written), &b[..n]);
        }
        if b[0] == 0 {
            break;
        }
        written += n;
        units += used;
    }
    if missing {
        errno::set_in(st, errno::EILSEQ);
        return INVALID;
    }
    written
}

pub fn mbstrlen_in(st: impl Crt, s: GuestPtr<u8>) -> usize {
    mbstrlen_l_in(st, s, LocalePtr::null())
}

pub fn mbstrlen_l_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> usize {
    if s.is_null() {
        return crate::invalid::fail_in(st, INVALID);
    }
    mb_characters(st, ctype_of(st, locale), s, usize::MAX)
}

/// The characters of `s` in the `LC_CTYPE` locale `ctype` before the terminator, or
/// `max` when it is not among the first `max` bytes; -1 with `EILSEQ` for an invalid
/// character. In UTF-8 the lead byte and the one after it are one, and each byte after
/// those is one more (native run C13), and it is -1 also when byte `max` is
/// inside a character or `max` is 0 (native run C14).
pub fn mb_characters(st: impl Crt, ctype: Locale, s: GuestPtr<u8>, max: usize) -> usize {
    let (mut n, mut at) = (0, 0);
    while at < max && s.add(at).read() != 0 {
        let Ok((_, _, used)) = read_character(ctype, s.add(at), (max - at).min(4)) else {
            errno::set_in(st, EILSEQ);
            return INVALID;
        };
        n += used.max(2) - 1;
        at += used;
    }
    if max == 0 && ctype == Locale::Utf8 {
        errno::set_in(st, EILSEQ);
        return INVALID;
    }
    if at >= max { max } else { n }
}

pub fn mbstrnlen_in(st: impl Crt, s: GuestPtr<u8>, max: usize) -> usize {
    mbstrnlen_l_in(st, s, max, LocalePtr::null())
}

pub fn mbstrnlen_l_in(st: impl Crt, s: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize {
    if s.is_null() || max > i32::MAX as usize {
        return crate::invalid::fail_in(st, INVALID);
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

pub fn state_at(ps: GuestPtr<MbState>, internal: &'static AtomicU64) -> GuestPtr<MbState> {
    if ps.is_null() { GuestPtr::new(internal.as_ptr() as u64) } else { ps }
}

/// `mbstate_t` ([`MbState`]): `_Wchar` and `_Byte` hold the pending
/// sequence, `_State` is zero.
pub fn load_pending(ps: GuestPtr<MbState>) -> Pending {
    Pending::unpack(field!(ps, MbState.wchar).read(), field!(ps, MbState.byte).read())
}

pub fn store_pending(ps: GuestPtr<MbState>, p: Pending) {
    let (w, n) = p.pack();
    field!(ps, MbState.wchar).write(w);
    field!(ps, MbState.byte).write(n);
    field!(ps, MbState.state).write(0);
}

/// `mbrtowc` in CRT state `cs`: its `LC_CTYPE` locale, its `errno`. In UTF-8 a NUL is
/// stored when there is no character (native run C17).
fn mbrtowc_at(cs: impl Crt, out: GuestPtr<u16>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize {
    let (src, n) = if src.is_null() { (GuestPtr::new(c"".as_ptr() as u64), 1) } else { (src, n) };
    let mut st = load_pending(ps);
    let mut used = 0;
    let ch = if state_in(cs).get(2) == Locale::Utf8 {
        loop {
            if used == n {
                store_pending(ps, st);
                answer(out, 0);
                return INCOMPLETE;
            }
            let b = src.add(used).read();
            used += 1;
            match utf8_step(&mut st, &[b]) {
                Step::Done { ch, .. } => break ch,
                Step::Incomplete => {}
                Step::Invalid => {
                    store_pending(ps, Pending::default());
                    answer(out, 0);
                    errno::set_in(cs, EILSEQ);
                    return INVALID;
                }
            }
        }
    } else {
        if n == 0 {
            return INCOMPLETE;
        }
        used = 1;
        let Some((units, _, _)) = mb_to_wide_in(cs, &[src.read()]) else {
            errno::set_in(cs, EILSEQ);
            return INVALID;
        };
        u32::from(units[0])
    };
    store_pending(ps, Pending::default());
    let ch = crt::secure::single_wchar(ch);
    answer(out, ch);
    if ch == 0 { 0 } else { used }
}

pub fn mbrtowc_in(st: impl Crt, out: GuestPtr<u16>, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize {
    mbrtowc_at(st, out, src, n, state_at(ps, &MBRTOWC_STATE))
}

pub static MBSRTOWCS_STATE: AtomicU64 = AtomicU64::new(0);

pub fn mbsrtowcs_in(
    st: impl Crt,
    out: GuestPtr<u16>,
    src: GuestPtr<GuestPtr<u8>>,
    count: usize,
    ps: GuestPtr<MbState>,
) -> usize {
    if src.is_null() {
        return crate::invalid::fail_late(st, INVALID);
    }
    let ps = state_at(ps, &MBSRTOWCS_STATE);
    let mut at = src.read();
    if at.is_null() {
        return crate::invalid::fail_late(st, INVALID);
    }
    let mut n = 0;
    while out.is_null() || n < count {
        let mut unit = 0u16;
        let used = mbrtowc_at(st, GuestPtr::of(&mut unit), at, usize::MAX, ps);
        if used == INVALID {
            if !out.is_null() {
                src.write(at);
            }
            return INVALID;
        }
        if !out.is_null() {
            out.add(n).write(unit);
        }
        if unit == 0 {
            if !out.is_null() {
                src.write(GuestPtr::null());
            }
            return n;
        }
        at = at.add(used);
        n += 1;
    }
    src.write(at);
    n
}

/// `wcsrtombs`'s, by CRT state (D888).
pub static WCSRTOMBS_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// A character that the locale has not leaves its [`substitute`] in a code page. Where each
/// character is one byte the one behind the last place is not looked at (native run C17).
pub fn wcsrtombs_in(
    st: impl Crt,
    out: GuestPtr<u8>,
    src: GuestPtr<GuestPtr<u16>>,
    count: usize,
    ps: GuestPtr<MbState>,
) -> usize {
    if src.is_null() {
        return crate::invalid::fail_late(st, INVALID);
    }
    let ps = state_at(ps, &WCSRTOMBS_STATE[st.index()]);
    let mut at = src.read();
    if at.is_null() {
        return crate::invalid::fail_late(st, INVALID);
    }
    store_pending(ps, Pending::default());
    let ctype = state_in(st).get(2);
    let mut n = 0;
    loop {
        if !out.is_null() && n == count && ctype != Locale::Utf8 {
            src.write(at);
            return n;
        }
        let Some((b, k, used)) = next_wide(ctype, at) else {
            if !out.is_null() {
                if let Some(byte @ 1..) = substitute(ctype) {
                    out.add(n).write(byte);
                }
                src.write(at);
            }
            errno::set_in(st, EILSEQ);
            return INVALID;
        };
        if !out.is_null() {
            if n + k > count {
                src.write(at);
                return n;
            }
            put(out.add(n), &b[..k]);
        }
        if b[0] == 0 {
            if !out.is_null() {
                src.write(GuestPtr::null());
            }
            return n;
        }
        n += k;
        at = at.add(used);
    }
}

pub fn mbrlen_in(st: impl Crt, src: GuestPtr<u8>, n: usize, ps: GuestPtr<MbState>) -> usize {
    // No bytes are no character (native run C11; `mbrtowc` has -2 for them).
    if n == 0 {
        return 0;
    }
    mbrtowc_at(st, GuestPtr::null(), src, n, state_at(ps, &MBRLEN_STATE))
}

pub fn wcrtomb_in(st: impl Crt, out: GuestPtr<u8>, wc: u16, ps: GuestPtr<MbState>) -> usize {
    let ps = state_at(ps, &WCRTOMB_STATE[st.index()]);
    let wc = if out.is_null() { 0 } else { wc };
    store_pending(ps, Pending::default());
    let Some((b, k)) = wide_to_mb_in(st, u32::from(wc)) else {
        errno::set_in(st, EILSEQ);
        return INVALID;
    };
    if out.is_null() {
        return 1;
    }
    put(out, &b[..k]);
    k
}

fn fail_s<U: Unit>(st: impl Crt, ret: GuestPtr<usize>, dst: GuestPtr<U>, size: usize, e: i32) -> i32 {
    if e != EINVAL {
        answer(ret, 0);
    }
    if !dst.is_null() && size != 0 {
        dst.write(U::NUL);
    }
    if e != EILSEQ {
        return crate::invalid::fail_late_with(st, e, e);
    }
    errno::set_in(st, e);
    e
}

pub fn mbstowcs_s_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    dst: GuestPtr<u16>,
    size: usize,
    src: GuestPtr<u8>,
    count: usize,
) -> i32 {
    mbstowcs_s_l_in(st, ret, dst, size, src, count, LocalePtr::null())
}

pub fn mbstowcs_s_l_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    dst: GuestPtr<u16>,
    size: usize,
    src: GuestPtr<u8>,
    count: usize,
    locale: LocalePtr,
) -> i32 {
    if dst.is_null() != (size == 0) || src.is_null() {
        return fail_s(st, ret, dst, size, EINVAL);
    }
    let ctype = ctype_of(st, locale);
    let (mut bytes, mut stored, mut truncated) = (0, 0, false);
    loop {
        if !dst.is_null() && count != TRUNCATE && stored == count {
            break;
        }
        let Ok((units, n, used)) = read_character(ctype, src.add(bytes), 4) else {
            return fail_s(st, ret, dst, size, EILSEQ);
        };
        if units[0] == 0 {
            break;
        }
        if !dst.is_null() {
            if count != TRUNCATE && stored + n > count {
                break;
            }
            if stored + n > size - 1 {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE);
            }
            put(dst.add(stored), &units[..n]);
        }
        stored += n;
        bytes += used;
    }
    if !dst.is_null() {
        dst.add(stored).write(0);
    }
    answer(ret, stored + 1);
    if truncated { STRUNCATE } else { 0 }
}

/// The next character of the UTF-16 string at `src` (a surrogate pair is
/// one in UTF-8) in the locale's code page: its bytes and the units it
/// took, or `None`. The terminator is the only one whose first byte is 0.
pub fn next_wide(ctype: Locale, src: GuestPtr<u16>) -> Option<([u8; 4], usize, usize)> {
    let u = src.read();
    if (0xd800..=0xdbff).contains(&u) && ctype == Locale::Utf8 {
        let low = src.add(1).read();
        if !(0xdc00..=0xdfff).contains(&low) {
            return None;
        }
        let c = 0x10000 + ((u32::from(u) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
        return wide_to_mb_at(ctype, c).map(|(b, n)| (b, n, 2));
    }
    wide_to_mb_at(ctype, u32::from(u)).map(|(b, n)| (b, n, 1))
}

pub fn wcstombs_s_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    dst: GuestPtr<u8>,
    size: usize,
    src: GuestPtr<u16>,
    count: usize,
) -> i32 {
    wcstombs_s_l_in(st, ret, dst, size, src, count, LocalePtr::null())
}

pub fn wcstombs_s_l_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    dst: GuestPtr<u8>,
    size: usize,
    src: GuestPtr<u16>,
    count: usize,
    locale: LocalePtr,
) -> i32 {
    if dst.is_null() != (size == 0) || src.is_null() {
        return fail_s(st, ret, dst, size, EINVAL);
    }
    let ctype = ctype_of(st, locale);
    let (mut units, mut stored) = (0, 0);
    loop {
        // Where each character is one byte, the one behind the last place is not looked at.
        let full = if count == TRUNCATE { ctype != Locale::Utf8 && stored == size } else { stored == count };
        if !dst.is_null() && full {
            break;
        }
        let Some((b, n, used)) = next_wide(ctype, src.add(units)) else {
            return fail_s(st, ret, dst, size, EILSEQ);
        };
        if b[0] == 0 {
            break;
        }
        if !dst.is_null() {
            if count != TRUNCATE && stored + n > count {
                break;
            }
            let capacity = if count == TRUNCATE { size } else { size - 1 };
            if !crt::secure::conversion_fits(capacity as u64, stored as u64, n as u64) {
                if count == TRUNCATE {
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE);
            }
            put(dst.add(stored), &b[..n]);
        }
        stored += n;
        units += used;
    }
    // A character of several bytes that does not fit is no truncation (native run C17).
    let truncated = !dst.is_null() && stored == size;
    if !dst.is_null() {
        stored -= usize::from(truncated);
        dst.add(stored).write(0);
    }
    answer(ret, stored + 1);
    if truncated { STRUNCATE } else { 0 }
}

/// `btowc`: the character of `c` as a `char`, or `WEOF`, with `EILSEQ` for a byte that
/// begins no character (native run C16).
pub fn btowc_in(st: impl Crt, c: i32) -> u16 {
    if c == -1 {
        return 0xffff;
    }
    match read_character(state_in(st).get(2), start_of(&[c as u8]), 1) {
        Ok((units, ..)) => units[0],
        Err(why) => {
            if why == NoCharacter::Invalid {
                errno::set_in(st, EILSEQ);
            }
            0xffff
        }
    }
}

/// `wctob`: the byte as a signed `char`, or -1, with `EILSEQ` for a character the
/// locale has not (native run C15), not for one of several bytes (C16).
pub fn wctob_in(st: impl Crt, c: u16) -> i32 {
    if c == 0xffff {
        return -1;
    }
    match wide_to_mb_in(st, u32::from(c)) {
        Some((b, 1)) => i32::from(b[0] as i8),
        Some(_) => -1,
        None => {
            errno::set_in(st, EILSEQ);
            -1
        }
    }
}

pub fn mblen_in(st: impl Crt, src: GuestPtr<u8>, max: usize) -> i32 {
    mblen_l_in(st, src, max, LocalePtr::null())
}

pub fn mblen_l_in(st: impl Crt, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> i32 {
    mbtowc_l_in(st, GuestPtr::null(), src, max, locale)
}

/// `mbsrtowcs_s`'s internal state, shared by the twin as `mbsrtowcs`'s
/// (D894, inferred from D890's restartable rule).
pub static MBSRTOWCS_S_STATE: AtomicU64 = AtomicU64::new(0);

/// `wcrtomb_s`'s and `wcsrtombs_s`'s, by CRT state as `wcrtomb`'s (D888).
pub static WCRTOMB_S_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub static WCSRTOMBS_S_STATE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// An `EILSEQ` of a restartable `_s` conversion (Learn): the count -1, the
/// destination emptied, no handler.
fn ilseq_s<U: Unit>(st: impl Crt, ret: GuestPtr<usize>, dst: GuestPtr<U>, size: usize) -> i32 {
    answer(ret, INVALID);
    fail_s(st, GuestPtr::null(), dst, size, EILSEQ)
}

pub fn mbsrtowcs_s_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    dst: GuestPtr<u16>,
    size: usize,
    src: GuestPtr<GuestPtr<u8>>,
    count: usize,
    ps: GuestPtr<MbState>,
) -> i32 {
    let mut at = if src.is_null() { GuestPtr::null() } else { src.read() };
    if dst.is_null() != (size == 0) || at.is_null() {
        return fail_s(st, ret, dst, size, EINVAL);
    }
    let ps = state_at(ps, &MBSRTOWCS_S_STATE);
    let (mut n, mut truncated) = (0, false);
    loop {
        if !dst.is_null() && count != TRUNCATE && n == count {
            break;
        }
        let mut unit = 0u16;
        let used = mbrtowc_at(st, GuestPtr::of(&mut unit), at, usize::MAX, ps);
        if used == INVALID {
            return ilseq_s(st, ret, dst, size);
        }
        if unit == 0 {
            if !dst.is_null() {
                dst.add(n).write(0);
                src.write(GuestPtr::null());
            }
            answer(ret, n + 1);
            return 0;
        }
        if !dst.is_null() {
            if n + 1 >= size {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE);
            }
            dst.add(n).write(unit);
        }
        n += 1;
        at = at.add(used);
    }
    dst.add(n).write(0);
    src.write(at);
    answer(ret, n + 1);
    if truncated { STRUNCATE } else { 0 }
}

pub fn wcsrtombs_s_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    dst: GuestPtr<u8>,
    size: usize,
    src: GuestPtr<GuestPtr<u16>>,
    count: usize,
    ps: GuestPtr<MbState>,
) -> i32 {
    let mut at = if src.is_null() { GuestPtr::null() } else { src.read() };
    if dst.is_null() != (size == 0) || at.is_null() {
        return fail_s(st, ret, dst, size, EINVAL);
    }
    store_pending(state_at(ps, &WCSRTOMBS_S_STATE[st.index()]), Pending::default());
    let (mut n, mut truncated) = (0, false);
    loop {
        if !dst.is_null() && count != TRUNCATE && n == count {
            break;
        }
        let Some((b, k, used)) = next_wide(state_in(st).get(2), at) else {
            return ilseq_s(st, ret, dst, size);
        };
        if b[0] == 0 {
            if !dst.is_null() {
                dst.add(n).write(0);
                src.write(GuestPtr::null());
            }
            answer(ret, n + 1);
            return 0;
        }
        if !dst.is_null() {
            if count != TRUNCATE && n + k > count {
                break;
            }
            if n + k >= size {
                if count == TRUNCATE {
                    truncated = true;
                    break;
                }
                return fail_s(st, ret, dst, size, ERANGE);
            }
            put(dst.add(n), &b[..k]);
        }
        n += k;
        at = at.add(used);
    }
    dst.add(n).write(0);
    src.write(at);
    answer(ret, n + 1);
    if truncated { STRUNCATE } else { 0 }
}

/// A buffer of size 0 gets the one byte of a character that has one in "C", as on
/// Windows, but nothing in a code page (native run C16); without a buffer and a size the
/// character is only measured (native run C4, D1461). In UTF-8 Windows writes the
/// character whole whatever the size is; here a buffer too small is an error.
pub fn wcrtomb_s_in(
    st: impl Crt,
    ret: GuestPtr<usize>,
    out: GuestPtr<u8>,
    size: usize,
    wc: u16,
    ps: GuestPtr<MbState>,
) -> i32 {
    if out.is_null() && size > 0 {
        return crate::invalid::fail_in(st, EINVAL);
    }
    store_pending(state_at(ps, &WCRTOMB_S_STATE[st.index()]), Pending::default());
    let ctype = state_in(st).get(2);
    let Some((b, k)) = wide_to_mb_at(ctype, u32::from(wc)) else {
        if let Some(byte @ 1..) = substitute(ctype).filter(|_| size > 0) {
            out.write(byte);
        }
        answer(ret, INVALID);
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    if !out.is_null() {
        if k > size.max(1) {
            return crate::invalid::fail_in(st, EINVAL);
        }
        if size > 0 || !matches!(ctype, Locale::Ansi | Locale::Oem) {
            put(out, &b[..k]);
        }
    }
    answer(ret, k);
    0
}

pub fn wctomb_s_in(st: impl Crt, ret: GuestPtr<i32>, out: GuestPtr<u8>, size: usize, wc: u16) -> i32 {
    wctomb_s_l_in(st, ret, out, size, wc, LocalePtr::null())
}

/// A NULL buffer with a size asks whether the encoding has states: 0. Without a
/// size the character is measured (native runs 52106714478 for msvcrt, D1418, and
/// C4 for both, D1461; Learn has it the other way round), and so it is in a code page
/// with a buffer of size 0. A character that the locale has not empties the whole buffer
/// in "C" and leaves its [`substitute`] in a code page (native run C16). In UTF-8 Windows
/// writes a character whole whatever the size is; here a buffer too small is an error.
pub fn wctomb_s_l_in(
    st: impl Crt,
    ret: GuestPtr<i32>,
    out: GuestPtr<u8>,
    size: usize,
    wc: u16,
    locale: LocalePtr,
) -> i32 {
    if out.is_null() && size > 0 {
        answer(ret, 0);
        return 0;
    }
    if size > i32::MAX as usize {
        return crate::invalid::fail_in(st, EINVAL);
    }
    let ctype = ctype_of(st, locale);
    let Some((b, k)) = wide_to_mb_at(ctype, u32::from(wc)) else {
        if ctype == Locale::C {
            GuestSlice::new(out, size).fill(0);
        } else if size > 0 {
            out.write(substitute(ctype).unwrap_or(0));
        }
        answer(ret, -1);
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    if !out.is_null() && (size > 0 || !matches!(ctype, Locale::Ansi | Locale::Oem)) {
        if k > size {
            answer(ret, -1);
            return crate::invalid::fail_with(st, ERANGE, ERANGE);
        }
        put(out, &b[..k]);
    }
    answer(ret, k as i32);
    0
}

/// `_wsetlocale` over `setlocale` of the calling runtime, which takes a narrow
/// name or NULL: the result in UTF-16 in the 512 units at `buf`. A name with a
/// unit above 0x7F, or longer than 255 units, names no locale minwine has:
/// NULL (inferred).
pub fn wsetlocale(
    category: i32,
    name: GuestPtr<u16>,
    buf: GuestPtr<[u16; 512]>,
    setlocale: impl Fn(GuestPtr<u8>) -> GuestPtr<u8>,
) -> GuestPtr<u16> {
    let mut narrow = [0u8; 256];
    let arg = if name.is_null() {
        GuestPtr::null()
    } else {
        let mut i = 0;
        loop {
            let u = name.add(i).read();
            if u == 0 {
                break;
            }
            if u >= 0x80 || i == narrow.len() - 1 {
                // An invalid category reports as `setlocale` reports it.
                if !(0..=5).contains(&category) {
                    setlocale(GuestPtr::null());
                }
                return GuestPtr::null();
            }
            narrow[i] = u as u8;
            i += 1;
        }
        GuestPtr::of(&mut narrow).cast()
    };
    let r = setlocale(arg);
    if r.is_null() {
        return GuestPtr::null();
    }
    let out = buf.cast::<u16>();
    let n = length_within(r, 511);
    for i in 0..n {
        out.add(i).write(r.add(i).read().into());
    }
    out.add(n).write(0);
    out
}

/// `setlocale(LC_ALL, NULL)`'s answer for `state` in `buf`, a runtime's own of
/// this thread.
pub fn describe(buf: GuestPtr<[u8; 256]>, state: State) -> GuestPtr<u8> {
    let mut text = [0; 256];
    let n = state.describe(&mut text);
    ptr::write_bytes(buf.cast(), &text[..n]);
    buf.cast()
}
