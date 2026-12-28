//! The multibyte-code-page functions (`_ismbb*`, `_ismbc*`, `_mbb*`,
//! `_mbc*`, `_mbs*`; D435, D796, D865, D888, D890, D896).
//!
//! Each function reads one code page ([`page_of`]): a `_locale_t`'s
//! `LC_CTYPE` code page when one is passed (D895: a passed locale wins), the
//! calling CRT state's own `_setmbcp` page for NULL (D890). Single bytes
//! classify and map through the `LC_CTYPE` locale of the same `_locale_t`
//! (the calling state's for NULL); errors go to the calling state's `errno`
//! and handler. Every core takes the state first and the `_locale_t` last, so
//! a plain function and its `_l` form cannot drift apart. `crt::mbstring`
//! decides over the bytes.

use core::sync::atomic::Ordering;

use crt::locale::Locale;
use crt::mbstring::{self as mbs, Page};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EILSEQ, EINVAL};
use crate::locale::LocalePtr;
use crate::ptr::{cstr, strlen};
use crate::string::{
    ALPHA, BLANK, DIGIT, NLSCMPERROR, PUNCT, SPACE, bounded, bounded_checks, byte_order, collate, fold_in, narrow_at,
    sign, wide_case_at,
};
use crate::unit::{answer, copy_units, put};
use crate::{Crt, invalid};

/// The multibyte code page a function of state `st` reads (D896): the
/// `LC_CTYPE` code page of a passed `_locale_t` (0 in "C", 1252, 65001:
/// none of them has lead bytes in minwine), else the state's `_setmbcp`
/// page.
pub fn page_of(st: impl Crt, locale: LocalePtr) -> Page {
    if locale.is_null() {
        Page(crate::locale::mbcp_in(st))
    } else {
        Page(crate::locale::ctype_of(st, locale).codepage())
    }
}

/// The lead-byte test of [`page_of`].
pub fn lead_of(st: impl Crt, locale: LocalePtr) -> impl Fn(u8) -> bool + Copy {
    let page = page_of(st, locale);
    move |b| page.lead(b)
}

/// The character that `c` is to the functions that look for or write one: on a page
/// without lead bytes the low byte alone counts (native run C16).
fn character(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    if has_leads(page_of(st, locale)) { c } else { c & 0xff }
}

/// Whether `page` is a double-byte one: each of those has the lead byte 0x81.
fn has_leads(page: Page) -> bool {
    page.lead(0x81)
}

/// The `LC_CTYPE` locale single bytes classify and map in.
pub fn ctype(st: impl Crt, locale: LocalePtr) -> Locale {
    crate::locale::ctype_of(st, locale)
}

/// Byte `b` in its other case by the page, whatever the `LC_CTYPE` locale (r1 and native
/// run C27, D1402): [`page_case`].
pub fn case_of(st: impl Crt, locale: LocalePtr, b: u8, upper: bool) -> u8 {
    match page_case(st, locale, b) {
        Some((other, from)) if from == !upper => other,
        _ => b,
    }
}

/// [`other_case`] as `st`'s `_mbctype` and `_mbcasemap` have it, or of a
/// `_locale_t`'s page (inferred).
fn page_case(st: impl Crt, locale: LocalePtr, b: u8) -> Option<(u8, bool)> {
    if !locale.is_null() {
        return other_case(page_of(st, locale).0, b);
    }
    let bits = st.mbctype()[usize::from(b) + 1].load(Ordering::Relaxed);
    let other = st.casemap()[usize::from(b)].load(Ordering::Relaxed);
    (bits & (mbs::SBUP | mbs::SBLOW) != 0).then_some((other, bits & mbs::SBUP != 0))
}

/// A single-byte code page's byte for a UTF-16 unit.
pub type Decode = fn(u16) -> Option<u8>;

/// The other case of single byte `b` on code page `cp`, and whether `b` is
/// the uppercase one: the ASCII letters on every page; the letters above
/// 0x7F of the single-byte pages 1252, 437 and 28591 through Unicode's simple
/// case mapping. A lowercase letter without an uppercase one maps to itself,
/// and an other case the page lacks is [`mbs::best_fit`]'s byte. Native run r3's
/// `mbcs-1252-mbctype` and `-mbcasemap` (D897) and run 51923981536's
/// checksums of `_mbcasemap` for 437 and 28591 have it so byte for byte;
/// `_mbctype` of these two is inferred from the case map.
pub fn other_case(cp: u32, b: u8) -> Option<(u8, bool)> {
    match b {
        b'A'..=b'Z' => return Some((b + 0x20, true)),
        b'a'..=b'z' => return Some((b - 0x20, false)),
        0x80..=0xff => {}
        _ => return None,
    }
    let (to, from): (fn(u8) -> u16, Decode) = match cp {
        1252 => (rtl::cp1252::to_unicode, rtl::cp1252::from_unicode),
        437 => (rtl::cp437::to_unicode, rtl::cp437::from_unicode),
        28591 => (u16::from, |u| u8::try_from(u).ok()),
        _ => return None,
    };
    let u = to(b);
    if mbs::caseless_lower(u) {
        return Some((b, false));
    }
    let byte = |other: u16| from(other).unwrap_or_else(|| mbs::best_fit(cp, other));
    let lower = wide_case_at(Locale::Ansi, u, false);
    if lower != u {
        return Some((byte(lower), true));
    }
    let upper = wide_case_at(Locale::Ansi, u, true);
    (upper != u).then(|| (byte(upper), false))
}

/// Rebuild state `st`'s `_mbctype` and case map from its `_setmbcp` page:
/// at attach and after each `_setmbcp`.
pub fn refresh(st: impl Crt) {
    let page = Page(crate::locale::mbcp_in(st));
    let (table, map) = (st.mbctype(), st.casemap());
    table[0].store(0, Ordering::Relaxed);
    for b in 0..=255u8 {
        let mut bits = page.bits(b);
        let mut other = 0;
        if !page.lead(b)
            && let Some((o, upper)) = other_case(page.0, b)
        {
            bits |= if upper { mbs::SBUP } else { mbs::SBLOW };
            other = o;
        }
        table[usize::from(b) + 1].store(bits, Ordering::Relaxed);
        map[usize::from(b)].store(other, Ordering::Release);
    }
}

pub fn p_mbctype_in(st: impl Crt) -> GuestPtr<u8> {
    GuestPtr::new(st.mbctype().as_ptr() as u64)
}

pub fn p_mbcasemap_in(st: impl Crt) -> GuestPtr<u8> {
    GuestPtr::new(st.casemap().as_ptr() as u64)
}

/// `_ismbb*` (Learn "_ismbb routines"): byte `c` (its low byte) has one of
/// the `LC_CTYPE` classes `mask` or one of the page's `_mbctype` bits
/// `kmask`: 1, or 64 for `_ismbbblank` of a tab (native run C29).
pub fn mbb_in(st: impl Crt, c: u32, mask: u32, kmask: u8, locale: LocalePtr) -> i32 {
    let b = c as u8;
    if mask == BLANK && b == 0x09 {
        return BLANK as i32;
    }
    let of_page = page_of(st, locale).bits(b) & kmask != 0;
    (of_page || narrow_at(st, ctype(st, locale), i32::from(b), mask) != 0).into()
}

/// `_ismbblead` (D435, D890) and `_ismbblead_l` (D896): nonzero (1) for a
/// lead byte (the low byte of `c`) of the page; 0 (single-byte) at start
/// (r1 `settings-app-ismbblead-81 0`); after `_setmbcp(932)` 0x81 leads
/// for the application and not for the OS state (r1
/// `settings-app-ismbblead-81-932 1`,
/// `settings-os-ismbblead-81-after-app-932 0`).
pub fn ismbblead_in(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    i32::from(crt::classification::mbb_lead(page_of(st, locale).0, c))
}

/// 1 when the double-byte `c` of the page has one of the classes `db`.
pub fn double_byte_class(st: impl Crt, c: u32, locale: LocalePtr, db: u8) -> i32 {
    let page = page_of(st, locale);
    i32::from(page.kanji() && mbs::class_932(c) & db != 0)
}

/// `isspace` of the `LC_CTYPE` locale, the single bytes of `_ismbcspace` (r1 and native run
/// C29, D1402).
pub fn space_byte(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    narrow_at(st, ctype(st, locale), c as i32, SPACE)
}

/// `isdigit` of the `LC_CTYPE` locale, the single bytes of `_ismbcdigit`.
pub fn digit_byte(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    narrow_at(st, ctype(st, locale), c as i32, DIGIT)
}

/// The single bytes of `_ismbclower` and `_ismbcupper`: 1 for a letter of that case of the
/// page, whatever the `LC_CTYPE` locale (r1 and native run C28, D1402).
pub fn lower_byte(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    matches!(page_case(st, locale, c as u8), Some((_, false))).into()
}

pub fn upper_byte(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    matches!(page_case(st, locale, c as u8), Some((_, true))).into()
}

/// `_ismbclegal` (Learn): `c` is a lead byte then a trail byte of the
/// page.
pub fn ismbclegal_in(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    i32::from(page_of(st, locale).legal(c))
}

/// The code page 932 ranges (Learn "_ismbchira, ..., _ismbckata",
/// "_ismbcl0, ..., _ismbcl2", "_ismbcsymbol"): `c` a legal character of
/// page 932 in `lo..=hi`; 0 on every other page (Learn: the routines are
/// specific to code page 932).
pub fn kanji_range(st: impl Crt, c: u32, locale: LocalePtr, lo: u32, hi: u32) -> i32 {
    let page = page_of(st, locale);
    i32::from(page.kanji() && page.legal(c) && (lo..=hi).contains(&c))
}

/// `_ismbslead` and `_ismbstrail` (Learn): walking `s` from its start, is
/// the byte at `current` a lead byte (`trail` false) or a trail byte of
/// the page? -1 if so, else 0; a terminator before `current` is 0. NULL is
/// the invalid parameter, 0 with `EINVAL`.
pub fn lead_or_trail(st: impl Crt, s: GuestPtr<u8>, current: GuestPtr<u8>, trail: bool, locale: LocalePtr) -> i32 {
    if s.is_null() || current.is_null() {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let mut at = s;
    while at.addr() < current.addr() {
        let b = at.read();
        if b == 0 {
            return 0;
        }
        at = at.add(if lead(b) && at.add(1).read() != 0 { 2 } else { 1 });
    }
    let yes = if trail { at != current } else { at == current && lead(current.read()) };
    if yes { -1 } else { 0 }
}

pub fn ismbslead_in(st: impl Crt, s: GuestPtr<u8>, current: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    lead_or_trail(st, s, current, false, locale)
}

pub fn ismbstrail_in(st: impl Crt, s: GuestPtr<u8>, current: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    lead_or_trail(st, s, current, true, locale)
}

/// `_mbbtype` (Learn's table): `type` 1 (the byte before was a lead byte)
/// gives `_MBC_TRAIL` or `_MBC_ILLEGAL`; any other `type` `_MBC_SINGLE`
/// for an `_ismbbprint` byte, `_MBC_LEAD` for a lead byte, else
/// `_MBC_ILLEGAL`.
pub fn mbbtype_in(st: impl Crt, c: u8, ty: i32, locale: LocalePtr) -> i32 {
    let single = ismbbprint_in(st, u32::from(c), locale) != 0;
    mbs::byte_type(page_of(st, locale), c, ty, single)
}

/// `_mbsbtype` (Learn): the type of byte `count` of `s`, each byte typed
/// after the one before it; the terminator is `_MBC_ILLEGAL`. NULL, and a
/// place behind the terminator, is the invalid parameter, `_MBC_ILLEGAL` with
/// `EINVAL`; msvcrt reports none for the second (native run C26).
pub fn mbsbtype_in<S: Crt>(st: S, s: GuestPtr<u8>, count: usize, locale: LocalePtr) -> i32 {
    if s.is_null() {
        return invalid::fail_in(st, mbs::MBC_ILLEGAL);
    }
    let page = page_of(st, locale);
    let at = |i: usize| s.add(i).read();
    match mbs::string_byte_type(at, count, page, |b| ismbbprint_in(st, u32::from(b), locale) != 0) {
        Some(ty) => ty,
        None if S::LEGACY_TEXT => {
            errno::set_in(st, EINVAL);
            mbs::MBC_ILLEGAL
        }
        None => invalid::fail_in(st, mbs::MBC_ILLEGAL),
    }
}

/// `_mbclen` (Learn): 2 for a lead byte of the page at `c`, else 1, also for one before the
/// terminator (native run C24).
pub fn mbclen_in(st: impl Crt, c: GuestPtr<u8>, locale: LocalePtr) -> usize {
    if page_of(st, locale).lead(c.read()) && c.add(1).read() != 0 { 2 } else { 1 }
}

/// One character from `src` to `dst` (Learn "_mbccpy, _mbccpy_s"): a lead
/// byte and the byte after it, else one byte. A lead byte before the
/// terminator copies a 0 and is `EILSEQ`. The bytes it copies, or `Err`.
fn copy_char(st: impl Crt, dst: GuestPtr<u8>, src: GuestPtr<u8>, room: usize, locale: LocalePtr) -> Result<i32, i32> {
    let b = src.read();
    if !page_of(st, locale).lead(b) {
        if room < 1 {
            return Err(EINVAL);
        }
        dst.write(b);
        return Ok(1);
    }
    let t = src.add(1).read();
    if t == 0 {
        dst.write(0);
        return Err(EILSEQ);
    }
    if room < 2 {
        return Err(EINVAL);
    }
    put(dst, &[b, t]);
    Ok(2)
}

/// `_mbccpy` (Learn): NULL is the invalid parameter with `EINVAL`; a lead
/// byte before the terminator copies a 0 and sets `EILSEQ` (inferred from
/// `_mbccpy_s`).
pub fn mbccpy_in(st: impl Crt, dst: GuestPtr<u8>, src: GuestPtr<u8>, locale: LocalePtr) {
    if dst.is_null() || src.is_null() {
        return invalid::fail_in(st, ());
    }
    if let Err(e) = copy_char(st, dst, src, 2, locale) {
        errno::set_in(st, e);
    }
}

/// `_mbccpy_s` (Learn's table): NULL, or more bytes than `size`, is the
/// invalid parameter with `EINVAL`; a lead byte before the terminator
/// copies a 0, stores 1 and is `EILSEQ`; else 0 and 1 or 2 bytes stored in
/// `*copied` when it is not NULL.
pub fn mbccpy_s_in(
    st: impl Crt,
    dst: GuestPtr<u8>,
    size: usize,
    copied: GuestPtr<i32>,
    src: GuestPtr<u8>,
    locale: LocalePtr,
) -> i32 {
    if dst.is_null() || src.is_null() || size == 0 {
        return invalid::fail_in(st, EINVAL);
    }
    let (n, ret) = match copy_char(st, dst, src, size, locale) {
        Ok(n) => (n, 0),
        Err(EILSEQ) => {
            errno::set_in(st, EILSEQ);
            (1, EILSEQ)
        }
        Err(e) => return invalid::fail_in(st, e),
    };
    answer(copied, n);
    ret
}

/// `_mbcjistojms` (Learn): a JIS X 0208 character as Shift JIS on code
/// page 932; outside 0x21 to 0x7E in either byte 0 with `EILSEQ`. On any
/// other page `c` unchanged (inferred: Learn describes 932 only).
pub fn mbcjistojms_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    if !page_of(st, locale).kanji() {
        return c;
    }
    mbs::jis_to_jms(c).unwrap_or_else(|| {
        errno::set_in(st, EILSEQ);
        0
    })
}

/// `_mbcjmstojis` (Learn): a Shift JIS character as JIS X 0208 on code
/// page 932; an invalid one 0 with `EILSEQ` (inferred, as
/// `_mbcjistojms`). On any other page `c` unchanged.
pub fn mbcjmstojis_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    if !page_of(st, locale).kanji() {
        return c;
    }
    mbs::jms_to_jis(c).unwrap_or_else(|| {
        errno::set_in(st, EILSEQ);
        0
    })
}

/// `_mbctohira` (Learn): a code page 932 katakana as hiragana; anything
/// else, and every character on another page, unchanged.
pub fn mbctohira_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    if page_of(st, locale).kanji() { mbs::to_hiragana(c) } else { c }
}

/// `_mbctokata` (Learn): a code page 932 hiragana as katakana.
pub fn mbctokata_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    if page_of(st, locale).kanji() { mbs::to_katakana(c) } else { c }
}

/// `_mbbtombc` (D897): [`mbs::bbtombc`] on the page: a passed `_locale_t`'s,
/// else the calling state's (r3 `mbctombb-twin-app-0-os-932 932`,
/// `mbctombb-plain-l-locale-ja-JP 932`).
pub fn mbbtombc_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    mbs::bbtombc(page_of(st, locale), c)
}

/// `_mbctombb` (D897): [`mbs::ctombb`] on the page, as [`mbbtombc_in`].
pub fn mbctombb_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    mbs::ctombb(page_of(st, locale), c)
}

/// `_mbctolower`/`_mbctoupper`: a single byte by [`case_of`], a double-byte
/// letter by the page (native run C26).
pub fn mbc_case(st: impl Crt, c: u32, upper: bool, locale: LocalePtr) -> u32 {
    if c > 0xff { page_of(st, locale).double_case(c, upper) } else { case_of(st, locale, c as u8, upper).into() }
}

pub fn mbctolower_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    mbc_case(st, c, false, locale)
}

pub fn mbctoupper_in(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    mbc_case(st, c, true, locale)
}

/// `int isleadbyte(int c)` (D896, Learn "isleadbyte, _isleadbyte_l"):
/// `_isleadbyte_l` with NULL, the state's `LC_CTYPE` locale.
pub fn isleadbyte_in(st: impl Crt, c: i32) -> i32 {
    crate::string::isleadbyte_l_in(st, c, LocalePtr::null())
}

/// A guest string, changed in place.
struct GuestBytes(GuestPtr<u8>);

impl mbs::Bytes for GuestBytes {
    fn get(&self, i: usize) -> u8 {
        self.0.add(i).read()
    }
    fn set(&mut self, i: usize, b: u8) {
        self.0.add(i).write(b)
    }
}

/// `_mbschr` (D796), Learn "strchr, wcschr, _mbschr": the first character
/// equal to `c` (a lead byte and its trail byte as `lead << 8 | trail`),
/// the terminator included; NULL when there is none. A NULL string is an
/// invalid parameter (NULL, `EINVAL`). A lead byte followed by the
/// terminator ends the search with NULL (inferred: an incomplete character
/// matches nothing).
pub fn mbschr_in(st: impl Crt, s: GuestPtr<u8>, c: u32, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let lead = lead_of(st, locale);
    let c = character(st, c, locale);
    let p = s;
    let mut i = 0usize;
    loop {
        let b = p.add(i).read();
        if b != 0 && lead(b) {
            let trail = p.add(i + 1).read();
            if trail == 0 {
                return GuestPtr::null();
            }
            if (u32::from(b) << 8 | u32::from(trail)) == c {
                return s.add(i);
            }
            i += 2;
            continue;
        }
        if u32::from(b) == c {
            return s.add(i);
        }
        if b == 0 {
            return GuestPtr::null();
        }
        i += 1;
    }
}

/// `_mbsnbcpy` (D796), Learn "_mbsnbcpy, _mbsnbcpy_l": copies `count`
/// bytes of `src`; as `strncpy` (`_tcsncpy`'s mapping) a shorter source is
/// padded with NULs to `count` and a longer one is not terminated. A
/// two-byte character that `count` would split is not copied: its lead
/// byte becomes a NUL (inferred; Learn only says the function recognizes
/// multibyte characters). A NULL pointer is an invalid parameter (NULL,
/// `EINVAL`).
pub fn mbsnbcpy_in(
    st: impl Crt,
    dst: GuestPtr<u8>,
    src: GuestPtr<u8>,
    count: usize,
    locale: LocalePtr,
) -> GuestPtr<u8> {
    if dst.is_null() || src.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let lead = lead_of(st, locale);
    let (d, s) = (dst, src);
    let mut i = 0usize;
    while i < count {
        let b = s.add(i).read();
        if b == 0 {
            break;
        }
        if lead(b) {
            let trail = s.add(i + 1).read();
            if i + 1 == count || trail == 0 {
                // The character does not fit, or is incomplete.
                break;
            }
            d.add(i).write(b);
            d.add(i + 1).write(trail);
            i += 2;
            continue;
        }
        d.add(i).write(b);
        i += 1;
    }
    while i < count {
        d.add(i).write(0);
        i += 1;
    }
    dst
}

/// `_mbsspn`: NULL is `EINVAL` and 0 (Learn).
pub fn mbsspn_in(st: impl Crt, s: GuestPtr<u8>, set: GuestPtr<u8>, locale: LocalePtr) -> usize {
    if s.is_null() || set.is_null() {
        return invalid::fail_in(st, 0);
    }
    mbs::spn(cstr(s), cstr(set), lead_of(st, locale))
}

/// `_mbsspnp` (Learn): the first character of `s` not in `set`; NULL when
/// every character is. NULL is `EINVAL` and NULL.
pub fn mbsspnp_in(st: impl Crt, s: GuestPtr<u8>, set: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() || set.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let lead = lead_of(st, locale);
    let bytes = cstr(s);
    let at = mbs::spn(bytes, cstr(set), lead);
    if at == bytes.len() { GuestPtr::null() } else { s.add(at) }
}

/// `_mbscspn`: NULL is `EINVAL` and 0 (Learn "strcspn, ...: _mbscspn
/// validates").
pub fn mbscspn_in(st: impl Crt, s: GuestPtr<u8>, set: GuestPtr<u8>, locale: LocalePtr) -> usize {
    if s.is_null() || set.is_null() {
        return invalid::fail_in(st, 0);
    }
    mbs::cspn(cstr(s), cstr(set), lead_of(st, locale))
}

/// `_mbspbrk`: NULL is `EINVAL` and NULL (Learn).
pub fn mbspbrk_in(st: impl Crt, s: GuestPtr<u8>, set: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() || set.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    mbs::pbrk(cstr(s), cstr(set), lead_of(st, locale)).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `_mbsrchr`: the last character equal to `c` (a double-byte one as
/// `lead << 8 | trail`), 0 the terminator; NULL is `EINVAL` and NULL
/// (Learn).
pub fn mbsrchr_in(st: impl Crt, s: GuestPtr<u8>, c: u32, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    mbs::rchr(cstr(s), character(st, c, locale), lead_of(st, locale)).map_or(GuestPtr::null(), |i| s.add(i))
}

/// `_mbsstr`: a match starts on a character; NULL is `EINVAL` and NULL
/// (Learn).
pub fn mbsstr_in(st: impl Crt, s: GuestPtr<u8>, sub: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() || sub.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    mbs::find(cstr(s), cstr(sub), lead_of(st, locale)).map_or(GuestPtr::null(), |i| s.add(i))
}

/// The page has not a character that a comparison came to: `EINVAL` and no invalid
/// parameter (native run C26).
fn no_such_character(st: impl Crt) -> i32 {
    errno::set_in(st, EINVAL);
    NLSCMPERROR
}

/// Whether `page` has every character of `s`, which does not end in half a one.
fn all_there(s: &[u8], page: Page) -> bool {
    let mut i = 0;
    while let Some((c, n)) = mbs::char_at(s, i, |b| page.lead(b)) {
        // The single ones that page 932 has not (native run C24; 0xA0 inferred).
        if n == 2 && !page.assigned(c) || matches!((page, c), (Page(932), 0xA0 | 0xFD..=0xFF)) {
            return false;
        }
        i += n;
    }
    i == s.len()
}

/// The order of the collating functions. On a double-byte page the characters' values
/// decide, not the language's order as on Windows (partial: minwine has no order of its
/// characters), but for a text that is not all on the page (native run C26). On the others
/// they are `strcoll`'s functions, by the locale.
fn mb_collate(st: impl Crt, a: &[u8], b: &[u8], fold: bool, counted: bool, locale: LocalePtr) -> i32 {
    let page = page_of(st, locale);
    if !has_leads(page) {
        return collate(st, a, b, fold, counted, locale);
    }
    if counted && (a.is_empty() || b.is_empty()) {
        // A lead byte alone is no more than nothing.
        let half = |s: &[u8]| s.len() == 1 && page.lead(s[0]);
        return if half(a) || half(b) { 0 } else { sign(a.len().cmp(&b.len())) };
    }
    if !all_there(a, page) || !all_there(b, page) {
        return no_such_character(st);
    }
    let lower = |c| Some(if fold { mbc_case(st, c, false, locale) } else { c });
    mbs::cmp(a, b, lead_of(st, locale), lower).unwrap_or(0)
}

/// Compare `a` and `b` character by character, in lowercase when `fold`. On a
/// page without lead bytes `_mbsicmp` is `_stricmp`, and the functions with a
/// count, `counted`, are `_strncmp`'s and `_strnicmp`'s (D1402, D1418, native run
/// C26). On the others `_mbsicmp` refuses the characters that the page has not, and
/// those with a count know no wide letters but the Latin ones (C26, C27).
pub fn compare(st: impl Crt, a: &[u8], b: &[u8], fold: bool, counted: bool, locale: LocalePtr) -> i32 {
    let page = page_of(st, locale);
    if !has_leads(page) {
        return if fold { fold_in(st, a, b, counted, locale) } else { byte_order(st, a, b, counted) };
    }
    let lower = |c| match c {
        _ if !fold => Some(c),
        0x100.. if counted && !matches!(c, 0x8260..=0x8279) => Some(c),
        0x100.. if !page.assigned(c) => None,
        _ => Some(mbc_case(st, c, false, locale)),
    };
    mbs::cmp(a, b, lead_of(st, locale), lower).unwrap_or_else(|| no_such_character(st))
}

/// `_mbscmp` (Learn): by character value; NULL is `EINVAL` and
/// `_NLSCMPERROR`.
pub fn mbscmp_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    compare(st, cstr(a), cstr(b), false, false, locale)
}

/// `_mbscoll` and, with `fold`, `_mbsicoll`: [`mb_collate`]; NULL is `EINVAL` and
/// `_NLSCMPERROR`.
fn mbscoll(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, fold: bool, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    mb_collate(st, cstr(a), cstr(b), fold, false, locale)
}

pub fn mbscoll_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    mbscoll(st, a, b, false, locale)
}

pub fn mbsicoll_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    mbscoll(st, a, b, true, locale)
}

/// `_mbsicmp` (Learn): characters compared in lowercase; NULL is
/// `EINVAL` and `_NLSCMPERROR`.
pub fn mbsicmp_in(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    if a.is_null() || b.is_null() {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    compare(st, cstr(a), cstr(b), true, false, locale)
}

/// The bytes that the first `n` characters of `s` have; nothing behind them is read.
fn bytes_of_chars(s: GuestPtr<u8>, n: usize, lead: impl Fn(u8) -> bool) -> usize {
    mbs::nbcnt(|i| s.add(i).read(), n, lead)
}

/// The bytes of the first `n` characters of `s`.
fn first_chars<'a>(s: GuestPtr<u8>, n: usize, lead: impl Fn(u8) -> bool) -> &'a [u8] {
    bounded(s, bytes_of_chars(s, n, lead))
}

/// How a bounded compare counts and compares: `n` bytes or characters,
/// single bytes folded to lowercase, the collating forms' checks.
#[derive(Clone, Copy)]
pub struct Bound {
    bytes: bool,
    fold: bool,
    coll: bool,
}

/// The bounded compares (Learn "_mbsnbcmp", "_mbsncmp", "_strnicmp, ...,
/// _mbsnicmp", "_strncoll, ..., _mbsnbcoll"): at most `n` bytes (`bytes`)
/// or `n` characters; a count of 0 is 0; NULL is `EINVAL` and
/// `_NLSCMPERROR`. The collating forms also take a count above `INT_MAX`
/// as an invalid parameter, as `_strncoll` (D894).
pub fn ncompare(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, how: Bound, locale: LocalePtr) -> i32 {
    let Bound { bytes, fold, coll } = how;
    if coll {
        if let Some(r) = bounded_checks(st, a, b, n) {
            return r;
        }
    } else {
        if n == 0 {
            return 0;
        }
        if a.is_null() || b.is_null() {
            return invalid::fail_in(st, NLSCMPERROR);
        }
    }
    let lead = lead_of(st, locale);
    let (x, y) =
        if bytes { (bounded(a, n), bounded(b, n)) } else { (first_chars(a, n, lead), first_chars(b, n, lead)) };
    if !coll {
        return compare(st, x, y, fold, true, locale);
    }
    let before = errno::get_in(st);
    let r = mb_collate(st, x, y, fold, true, locale);
    if r == NLSCMPERROR && bytes && fold && has_leads(page_of(st, locale)) {
        // `_mbsnbicoll` alone leaves `errno` (native run C25).
        errno::set_in(st, before);
    }
    r
}

/// `_mbslen` (Learn "strlen, ..., _mbslen"): the characters of `s`; an
/// incomplete last one does not count. No validation (Learn).
pub fn mbslen_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> usize {
    mbs::char_count(cstr(s), lead_of(st, locale))
}

/// `_mbsnlen` (Learn "strnlen, ..., _mbsnlen"): the characters of `s`
/// before the terminator, `max` when no terminator comes within `max`
/// bytes. No validation (Learn).
pub fn mbsnlen_in(st: impl Crt, s: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize {
    let bytes = bounded(s, max);
    if bytes.len() == max { max } else { mbs::char_count(bytes, lead_of(st, locale)) }
}

/// `_mbsinc`: the next character, two bytes past a lead byte (Learn) but for one
/// before the terminator.
/// NULL is the invalid parameter with `EINVAL`; the answer is NULL (Learn
/// says the function "returns EINVAL", which a pointer cannot be; NULL
/// inferred).
pub fn mbsinc_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    s.add(mbclen_in(st, s, locale))
}

/// `_mbsninc` (Learn): `s` advanced by `count` characters, never past its
/// terminator; NULL gives NULL without the handler (Learn).
pub fn mbsninc_in(st: impl Crt, s: GuestPtr<u8>, count: usize, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return GuestPtr::null();
    }
    s.add(bytes_of_chars(s, count, lead_of(st, locale)))
}

/// `_mbsdec` (Learn): the character before `current`, walking from
/// `start`; NULL when `start` is not before `current`. NULL is the invalid
/// parameter, NULL with `EINVAL`.
pub fn mbsdec_in(st: impl Crt, start: GuestPtr<u8>, current: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if start.is_null() || current.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    if start.addr() >= current.addr() {
        return GuestPtr::null();
    }
    let before = ptr::bytes(start.addr(), (current.addr() - start.addr()) as usize);
    start.add(mbs::dec(before, lead_of(st, locale)))
}

/// `_mbsnextc` (Learn): the character at `s`, a lead byte and its trail
/// byte as `lead << 8 | trail`, and one before the terminator alone (native run C24).
/// NULL is the invalid parameter, 0 with
/// `EINVAL`.
pub fn mbsnextc_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> u32 {
    if s.is_null() {
        return invalid::fail_in(st, 0);
    }
    let b = u32::from(s.read());
    if mbclen_in(st, s, locale) == 2 { b << 8 | u32::from(s.add(1).read()) } else { b }
}

/// `_mbsnbcnt` and `_mbsnccnt` (Learn): the bytes of the first `count`
/// characters, or the characters that start in the first `count` bytes.
/// A NULL string with a nonzero count is the invalid parameter, 0 with
/// `EINVAL` (inferred: Learn's "or count is 0" read as the NULL case's).
pub fn count_in(st: impl Crt, s: GuestPtr<u8>, count: usize, bytes: bool, locale: LocalePtr) -> usize {
    if count == 0 {
        return 0;
    }
    if s.is_null() {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    if bytes { bytes_of_chars(s, count, lead) } else { mbs::nccnt(bounded(s, count), count, lead) }
}

pub fn mbsnbcnt_in(st: impl Crt, s: GuestPtr<u8>, count: usize, locale: LocalePtr) -> usize {
    count_in(st, s, count, true, locale)
}

pub fn mbsnccnt_in(st: impl Crt, s: GuestPtr<u8>, count: usize, locale: LocalePtr) -> usize {
    count_in(st, s, count, false, locale)
}

/// `_mbsrev`: the characters reversed in place, each double-byte
/// character's bytes in order (Learn); half a character at the end is cut, with
/// `EINVAL` (native run C26). NULL is `EINVAL` and NULL (Learn).
pub fn mbsrev_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let lead = lead_of(st, locale);
    if mbs::cut(cstr(s), lead) {
        errno::set_in(st, EINVAL);
    }
    mbs::rev(&mut GuestBytes(s), strlen(s), lead);
    s
}

/// The string of `len` bytes at `s` with each character through [`mbc_case`], in
/// place: 0, or `EILSEQ`, which `errno` is then too, and an empty string where the page has
/// not one of them (native run C26).
fn map_case(st: impl Crt, s: GuestPtr<u8>, len: usize, upper: bool, locale: LocalePtr) -> i32 {
    if mbs::map_case(&mut GuestBytes(s), len, page_of(st, locale), |c| mbc_case(st, c, upper, locale)) {
        return 0;
    }
    errno::set_in(st, EILSEQ);
    EILSEQ
}

/// `_mbslwr` and `_mbsupr` (Learn): [`map_case`], NULL after an error. NULL gives NULL, no
/// invalid parameter (native run C11 for `_mbslwr`; Learn has one).
pub fn mb_case(st: impl Crt, s: GuestPtr<u8>, upper: bool, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() || map_case(st, s, strlen(s), upper, locale) != 0 { GuestPtr::null() } else { s }
}

pub fn mbslwr_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    mb_case(st, s, false, locale)
}

pub fn mbsupr_in(st: impl Crt, s: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    mb_case(st, s, true, locale)
}

/// `crt::secure::in_place`'s checks over the string at `s` of `size`
/// bytes (as `_strlwr_s`): its length, or the error after the handler.
fn in_place_s(st: impl Crt, s: GuestPtr<u8>, size: usize) -> Result<usize, i32> {
    crate::secure::in_place(s, size).map_err(|e| invalid::fail_in(st, e))
}

/// `_mbslwr_s`/`_mbsupr_s`: [`in_place_s`]'s checks, then [`map_case`].
pub fn mb_case_s(st: impl Crt, s: GuestPtr<u8>, size: usize, upper: bool, locale: LocalePtr) -> i32 {
    match in_place_s(st, s, size) {
        Ok(len) => map_case(st, s, len, upper, locale),
        Err(e) => e,
    }
}

pub fn mbslwr_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, locale: LocalePtr) -> i32 {
    mb_case_s(st, s, size, false, locale)
}

pub fn mbsupr_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, locale: LocalePtr) -> i32 {
    mb_case_s(st, s, size, true, locale)
}

/// What `_mbsset` and its forms fill with (native run C16). On a page without lead bytes
/// it is the low byte of `c`. On the others it is the low word: one byte, or two of which
/// the second must not be 0, else two spaces with `EINVAL`. Whether the first is a lead
/// byte does not count.
fn fill_char(st: impl Crt, c: u32, locale: LocalePtr) -> u32 {
    if !has_leads(page_of(st, locale)) {
        return c & 0xff;
    }
    let c = c & 0xffff;
    if c > 0xff && c & 0xff == 0 {
        errno::set_in(st, EINVAL);
        return 0x2020;
    }
    c
}

/// [`fill_char`] of the `_s` forms, which take only a whole character of the page. On one
/// without lead bytes msvcrt's refuse more than a byte, and ucrtbase's do not look.
fn fill_char_s<S: Crt>(st: S, c: u32, locale: LocalePtr) -> Option<u32> {
    let page = page_of(st, locale);
    if !has_leads(page) {
        return (!S::LEGACY_TEXT || c <= 0xff).then_some(c & 0xff);
    }
    let c = c & 0xffff;
    page.valid(c).then_some(c)
}

/// What of the string `_mbsset` (`Count::All`), `_mbsnset` (so many of the new
/// characters) and `_mbsnbset` (bytes) fill.
#[derive(Clone, Copy)]
pub enum Count {
    All,
    Chars(usize),
    Bytes(usize),
}

/// Fill the `len` bytes at `s` as far as `count` goes. An old character that is cut in
/// half by `_mbsnset` leaves a space (native run C16).
fn fill(st: impl Crt, s: GuestPtr<u8>, len: usize, c: u32, count: Count, locale: LocalePtr) {
    let n = match count {
        Count::All => len,
        Count::Bytes(n) => len.min(n),
        Count::Chars(n) => {
            let n = len.min(n.saturating_mul(if c > 0xff { 2 } else { 1 }));
            if n < len && !mbs::begins_at(ptr::bytes(s.addr(), len), n, lead_of(st, locale)) {
                s.add(n).write(b' ');
            }
            n
        }
    };
    mbs::fill(&mut GuestBytes(s), n, c);
}

/// `_mbsset`, `_mbsnset` and `_mbsnbset` (Learn): the string's bytes
/// filled with `c`, a double-byte `c` in pairs and an odd last byte a
/// space; NULL is the invalid parameter, NULL with `EINVAL`.
pub fn set(st: impl Crt, s: GuestPtr<u8>, c: u32, count: Count, locale: LocalePtr) -> GuestPtr<u8> {
    if s.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    fill(st, s, strlen(s), fill_char(st, c, locale), count, locale);
    s
}

pub fn mbsset_in(st: impl Crt, s: GuestPtr<u8>, c: u32, locale: LocalePtr) -> GuestPtr<u8> {
    set(st, s, c, Count::All, locale)
}

pub fn mbsnset_in(st: impl Crt, s: GuestPtr<u8>, c: u32, count: usize, locale: LocalePtr) -> GuestPtr<u8> {
    set(st, s, c, Count::Chars(count), locale)
}

pub fn mbsnbset_in(st: impl Crt, s: GuestPtr<u8>, c: u32, count: usize, locale: LocalePtr) -> GuestPtr<u8> {
    set(st, s, c, Count::Bytes(count), locale)
}

/// The `_s` fills: [`in_place_s`]'s checks, then whole characters as far as `count` and
/// the string go (native runs C16 and C17). Each of these is `EILSEQ`:
/// - a character that the page has not, which empties the string;
/// - a string that ends within the new character, 0 at that place;
/// - an old character that is cut in half, whose rest is a space, or 0 at the string's end;
/// - a count of bytes that ends within the new character.
pub fn set_s(st: impl Crt, s: GuestPtr<u8>, size: usize, c: u32, count: Count, locale: LocalePtr) -> i32 {
    let len = match in_place_s(st, s, size) {
        Ok(len) => len,
        Err(e) => return e,
    };
    let Some(c) = fill_char_s(st, c, locale) else {
        s.write(0);
        errno::set_in(st, EILSEQ);
        return EILSEQ;
    };
    let one = if c > 0xff { 2 } else { 1 };
    let (chars, mut whole) = match count {
        Count::All => (usize::MAX, true),
        Count::Bytes(n) => (n / one, n % one == 0),
        Count::Chars(n) => (n, true),
    };
    let room = len / one;
    let n = room.min(chars) * one;
    if chars > room && n < len {
        s.add(n).write(0);
        whole = false;
    } else if n < len && !mbs::begins_at(ptr::bytes(s.addr(), len), n, lead_of(st, locale)) {
        s.add(n).write(if n + 1 == len { 0 } else { b' ' });
        whole = false;
    }
    mbs::fill(&mut GuestBytes(s), n, c);
    if whole {
        return 0;
    }
    errno::set_in(st, EILSEQ);
    EILSEQ
}

pub fn mbsset_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, c: u32, locale: LocalePtr) -> i32 {
    set_s(st, s, size, c, Count::All, locale)
}

pub fn mbsnset_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, c: u32, count: usize, locale: LocalePtr) -> i32 {
    set_s(st, s, size, c, Count::Chars(count), locale)
}

pub fn mbsnbset_s_in(st: impl Crt, s: GuestPtr<u8>, size: usize, c: u32, count: usize, locale: LocalePtr) -> i32 {
    set_s(st, s, size, c, Count::Bytes(count), locale)
}

/// How much of its source an `_s` function copies: a count of bytes or of characters,
/// `_TRUNCATE` among them.
#[derive(Clone, Copy)]
enum Limit {
    All,
    Bytes(usize),
    Chars(usize),
}

impl Limit {
    fn truncates(self) -> bool {
        matches!(self, Limit::Bytes(n) | Limit::Chars(n) if n == crt::secure::TRUNCATE as usize)
    }
}

/// The `_mbs*_s` functions that copy `src` to the `size` bytes at `dst`, or behind what is
/// there (`add`): those of `strcpy_s` and its relatives, and on a double-byte page no half a
/// character stays, wherever it is from (native runs C24 and C26):
/// - one that ends the string at `dst` is written over;
/// - one that ends `src`, or which a count of bytes leaves, is left out, with a second NUL
///   where the function counts bytes;
/// - these are `EILSEQ`, which `errno` is then too;
/// - one that the end of the buffer leaves of a cut text goes with it.
fn copy_s(
    st: impl Crt,
    dst: GuestPtr<u8>,
    size: usize,
    src: GuestPtr<u8>,
    limit: Limit,
    add: bool,
    locale: LocalePtr,
) -> i32 {
    let plain = |src, count: Option<usize>| match (add, count) {
        (false, None) => crate::secure::copy_s(st, dst, size, src),
        (true, None) => crate::secure::concat_s(st, dst, size, src),
        (false, Some(n)) => crate::secure::ncopy_s(st, dst, size, src, n),
        (true, Some(n)) => crate::secure::nconcat_s(st, dst, size, src, n),
    };
    let page = page_of(st, locale);
    if !has_leads(page) || dst.is_null() || size == 0 || src.is_null() {
        return plain(
            src,
            match limit {
                Limit::All => None,
                Limit::Bytes(n) | Limit::Chars(n) => Some(n),
            },
        );
    }
    let lead = lead_of(st, locale);
    let text = match limit {
        Limit::Bytes(n) => bounded(src, n),
        Limit::Chars(n) => {
            let whole = first_chars(src, n, lead);
            // Half a character ends the string before there are `n`.
            let half = mbs::char_count(whole, lead) < n && src.add(whole.len()).read() != 0;
            bounded(src, whole.len() + usize::from(half))
        }
        Limit::All => cstr(src),
    };
    let whole = mbs::whole(text, lead);
    let cut = whole < text.len();
    let (mut at, mut joined) = (0, false);
    if add {
        let have = bounded(dst, size);
        at = mbs::whole(have, lead);
        if at < have.len() && have.len() < size {
            dst.add(at).write(0);
            joined = true;
        }
    }
    let fits = whole < size.saturating_sub(at);
    let (count, half) = match limit {
        // Such a text stays as it is where all of it fits.
        Limit::Chars(_) if limit.truncates() => (crt::secure::TRUNCATE as usize, false),
        _ if limit.truncates() && !(cut && fits) => (crt::secure::TRUNCATE as usize, cut),
        _ => (whole, cut),
    };
    let r = plain(src, Some(count));
    if r != 0 {
        let have = bounded(dst, size);
        let end = mbs::whole(have, lead);
        if end < have.len() {
            dst.add(end).write(0);
        }
        return r;
    }
    if !half && !joined {
        return 0;
    }
    if !matches!(limit, Limit::Chars(_)) && cut && at + whole + 1 < size {
        dst.add(at + whole + 1).write(0);
    }
    errno::set_in(st, EILSEQ);
    EILSEQ
}

/// `_mbscpy_s` (Learn): `strcpy_s` in bytes.
pub fn mbscpy_s_in(st: impl Crt, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    copy_s(st, dst, size, src, Limit::All, false, locale)
}

/// `_mbscat_s` (Learn): `strcat_s` in bytes.
pub fn mbscat_s_in(st: impl Crt, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, locale: LocalePtr) -> i32 {
    copy_s(st, dst, size, src, Limit::All, true, locale)
}

/// The counted copies over [`copy_s`].
macro_rules! copies {
    ($($core:ident = $limit:ident, $add:expr;)*) => {$(
        #[doc = concat!("[`copy_s`] of a count of ", stringify!($limit), ", added to a string: ", stringify!($add), " (Learn).")]
        pub fn $core(
            st: impl Crt,
            dst: GuestPtr<u8>,
            size: usize,
            src: GuestPtr<u8>,
            count: usize,
            locale: LocalePtr,
        ) -> i32 {
            copy_s(st, dst, size, src, Limit::$limit(count), $add, locale)
        }
    )*};
}

copies! {
    mbsnbcpy_s_in = Bytes, false;
    mbsncpy_s_in = Chars, false;
    mbsnbcat_s_in = Bytes, true;
    mbsncat_s_in = Chars, true;
}

/// The offset `_mbsnbcat` appends at in `dst`: its end, or a lone lead
/// byte before its terminator, which the first byte of `src` overwrites
/// (Learn).
pub fn append_at(dst: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    mbs::whole(dst, lead)
}

/// `_mbsncpy` (Learn "strncpy, ..., _mbsncpy"): the first `count`
/// characters of `src`, then one NUL byte for each character `src` lacks, and
/// two for half a one at its end (native run C26); not terminated when `src`
/// has `count` characters. NULL is the invalid parameter, NULL with
/// `EINVAL`.
pub fn mbsncpy_in(st: impl Crt, dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize, locale: LocalePtr) -> GuestPtr<u8> {
    if dst.is_null() || src.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let lead = lead_of(st, locale);
    // Each byte is read once: the program may write its string meanwhile.
    let (mut n, mut lacks) = (0, count);
    while lacks > 0 {
        let first = src.add(n).read();
        if first == 0 {
            break;
        }
        if lead(first) {
            let second = src.add(n + 1).read();
            if second == 0 {
                lacks += 1;
                break;
            }
            dst.add(n + 1).write(second);
        }
        dst.add(n).write(first);
        n += if lead(first) { 2 } else { 1 };
        lacks -= 1;
    }
    for i in 0..lacks {
        dst.add(n + i).write(0);
    }
    dst
}

/// `_mbsncat` (Learn "strncat, ..., _mbsncat"): the first `count`
/// characters of `src` after `dst`, terminated. NULL is the invalid
/// parameter, NULL with `EINVAL`.
pub fn mbsncat_in(st: impl Crt, dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize, locale: LocalePtr) -> GuestPtr<u8> {
    if dst.is_null() || src.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let n = bytes_of_chars(src, count, lead_of(st, locale));
    let end = dst.add(strlen(dst));
    copy_units(end, src, n);
    end.add(n).write(0);
    dst
}

/// `_mbsnbcat` (Learn): the whole characters within the first `count`
/// bytes of `src` after `dst`, terminated; a lone lead byte at the end of
/// `dst` is overwritten. NULL is the invalid parameter, NULL with
/// `EINVAL`.
pub fn mbsnbcat_in(
    st: impl Crt,
    dst: GuestPtr<u8>,
    src: GuestPtr<u8>,
    count: usize,
    locale: LocalePtr,
) -> GuestPtr<u8> {
    if dst.is_null() || src.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let lead = lead_of(st, locale);
    let n = mbs::whole(bounded(src, count), lead);
    let end = dst.add(append_at(cstr(dst), lead));
    copy_units(end, src, n);
    end.add(n).write(0);
    dst
}

/// `_mbstok`'s scan from `start`, the next position saved in `ctx` (Learn
/// "strtok, ..., _mbstok"): delimiters are characters of `delim`; the
/// delimiter after the token, one or two bytes, becomes NULs. Half a character at the end
/// of the string is cut, and one in `delim` is `EILSEQ` where the scan comes to it, and
/// changes nothing else (native run C26). Without a token the next scan goes on at the
/// string's end.
fn tok(
    st: impl Crt,
    start: GuestPtr<u8>,
    delim: GuestPtr<u8>,
    ctx: GuestPtr<GuestPtr<u8>>,
    locale: LocalePtr,
) -> GuestPtr<u8> {
    let lead = lead_of(st, locale);
    let (s, set) = (cstr(start), cstr(delim));
    let (len, whole) = (s.len(), mbs::whole(s, lead));
    let found = mbs::token(s, set, lead);
    if mbs::cut(set, lead) && (found.is_some() || whole < len) {
        errno::set_in(st, EILSEQ);
    }
    let end = found.map_or(len, |(_, end, _)| end);
    if whole < len && end >= whole {
        start.add(whole).write(0);
    }
    let Some((token, end, next)) = found else {
        ctx.write(start.add(whole));
        return GuestPtr::null();
    };
    for i in end..next {
        start.add(i).write(0);
    }
    ctx.write(start.add(next.min(whole)));
    start.add(token)
}

/// `_mbstok` (Learn): the position kept per thread and per CRT state, apart
/// from `strtok`'s (D896); a NULL `delim` is the invalid parameter, NULL
/// with `EINVAL`.
pub fn mbstok_in(st: impl Crt, s: GuestPtr<u8>, delim: GuestPtr<u8>, locale: LocalePtr) -> GuestPtr<u8> {
    if delim.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let saved = st.mbstok_slot();
    let start = if s.is_null() { saved.read() } else { s };
    if start.is_null() { start } else { tok(st, start, delim, saved, locale) }
}

/// `_mbstok_s` (Learn "strtok_s, ..., _mbstok_s"): the position at
/// `*context`; a NULL `delim` or `context`, or a NULL `str` with a NULL
/// `*context`, is the invalid parameter, NULL with `EINVAL`.
pub fn mbstok_s_in(
    st: impl Crt,
    s: GuestPtr<u8>,
    delim: GuestPtr<u8>,
    context: GuestPtr<GuestPtr<u8>>,
    locale: LocalePtr,
) -> GuestPtr<u8> {
    if delim.is_null() || context.is_null() {
        return invalid::fail_in(st, GuestPtr::null());
    }
    let start = if s.is_null() { context.read() } else { s };
    if start.is_null() {
        return invalid::fail_in(st, start);
    }
    tok(st, start, delim, context, locale)
}

/// The `_ismbb*` cores over [`mbb_in`].
macro_rules! mbb {
    ($($core:ident = $mask:expr, $kmask:expr;)*) => {$(
        #[doc = concat!("[`mbb_in`] with the classes `", stringify!($mask), "` and the bits `", stringify!($kmask), "`.")]
        pub fn $core(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
            mbb_in(st, c, $mask, $kmask, locale)
        }
    )*};
}

mbb! {
    ismbbalnum_in = ALPHA | DIGIT, mbs::MS;
    ismbbalpha_in = ALPHA, mbs::MS;
    ismbbblank_in = BLANK, mbs::MP;
    ismbbgraph_in = PUNCT | ALPHA | DIGIT, mbs::MS | mbs::MP;
    ismbbprint_in = BLANK | PUNCT | ALPHA | DIGIT, mbs::MS | mbs::MP;
    ismbbpunct_in = PUNCT, mbs::MP;
    ismbbkalnum_in = 0, mbs::MS;
    ismbbkana_in = 0, mbs::MS | mbs::MP;
    ismbbkprint_in = 0, mbs::MS | mbs::MP;
    ismbbkpunct_in = 0, mbs::MP;
}

/// `_ismbbtrail`: 1 for a trail byte of the page (native run C24).
pub fn ismbbtrail_in(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
    page_of(st, locale).trail(c as u8).into()
}

/// `_ismbc*` for the classes with an `_ismbb` routine (Learn: "If c <= 255
/// and there's a corresponding `_ismbb` routine, the result is the return
/// value of" it). A double-byte `c` on code page 932 is 1 when it has one of
/// the classes `db` ([`mbs::class_932`]: r3 `mbcs-932-ismbc*`, D897), else
/// 0; on the other double-byte pages always 0 (no tables, inferred).
macro_rules! mbc_class {
    ($($core:ident = $byte:ident, $db:expr;)*) => {$(
        #[doc = concat!("[`", stringify!($byte), "`] of a single byte, or the double-byte classes `", stringify!($db), "`.")]
        pub fn $core(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
            if c <= 0xff { $byte(st, c, locale) } else { double_byte_class(st, c, locale, $db) }
        }
    )*};
}

mbc_class! {
    ismbcalnum_in = ismbbalnum_in, mbs::DB_ALPHA | mbs::DB_DIGIT;
    ismbcalpha_in = ismbbalpha_in, mbs::DB_ALPHA;
    ismbcgraph_in = ismbbgraph_in, mbs::DB_ALPHA | mbs::DB_DIGIT | mbs::DB_PUNCT;
    ismbcprint_in = ismbbprint_in, mbs::DB_ALPHA | mbs::DB_DIGIT | mbs::DB_PUNCT | mbs::DB_BLANK | mbs::DB_PRINT;
    ismbcpunct_in = ismbbpunct_in, mbs::DB_PUNCT;
    ismbcblank_in = ismbbblank_in, mbs::DB_BLANK;
    ismbcdigit_in = digit_byte, mbs::DB_DIGIT;
    ismbclower_in = lower_byte, mbs::DB_LOWER;
    ismbcupper_in = upper_byte, mbs::DB_UPPER;
    ismbcspace_in = space_byte, mbs::DB_SPACE;
}

/// The cores over [`kanji_range`].
macro_rules! mbc_range {
    ($($core:ident = $lo:expr, $hi:expr;)*) => {$(
        #[doc = concat!("Code page 932's ", stringify!($lo), " to ", stringify!($hi), " (Learn).")]
        pub fn $core(st: impl Crt, c: u32, locale: LocalePtr) -> i32 {
            kanji_range(st, c, locale, $lo, $hi)
        }
    )*};
}

mbc_range! {
    ismbchira_in = 0x829f, 0x82f1;
    ismbckata_in = 0x8340, 0x8396;
    ismbcsymbol_in = 0x8141, 0x81ac;
    ismbcl0_in = 0x8140, 0x889e;
    ismbcl1_in = 0x889f, 0x9872;
    ismbcl2_in = 0x989f, 0xea9e;
}

/// The bounded compares over [`ncompare`].
macro_rules! ncompares {
    ($($core:ident = $bytes:expr, $fold:expr, $coll:expr;)*) => {$(
        #[doc = concat!("[`ncompare`]: bytes ", stringify!($bytes), ", folded ", stringify!($fold), ", collating ", stringify!($coll), ".")]
        pub fn $core(st: impl Crt, a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize, locale: LocalePtr) -> i32 {
            ncompare(st, a, b, n, Bound { bytes: $bytes, fold: $fold, coll: $coll }, locale)
        }
    )*};
}

ncompares! {
    mbsnbcmp_in = true, false, false;
    mbsnbicmp_in = true, true, false;
    mbsncmp_in = false, false, false;
    mbsnicmp_in = false, true, false;
    mbsnbcoll_in = true, false, true;
    mbsnbicoll_in = true, true, true;
    mbsncoll_in = false, false, true;
    mbsnicoll_in = false, true, true;
}
