//! The multibyte-code-page functions (`_ismbb*`, `_ismbc*`, `_mbb*`,
//! `_mbc*`, `_mbs*`), their `_l` forms and their OS-mode twins (D435, D796,
//! D865, D888, D890, D896).
//!
//! Each function reads one code page ([`page_of`]): a `_locale_t`'s
//! `LC_CTYPE` code page when one is passed (D895: a passed locale wins), the
//! calling CRT state's own `_setmbcp` page for NULL (D890). Single bytes
//! classify and map through the `LC_CTYPE` locale of the same `_locale_t`
//! (the calling state's for NULL); errors go to the calling state's `errno`
//! and handler. Every export is one core that takes the state first and the
//! `_locale_t` last, so the plain function, its `_l` form and both twins
//! cannot drift apart. `crt::mbstring` decides over the bytes.

use core::sync::atomic::{AtomicU8, Ordering};
use nt_types::Ptr;

use crt::locale::Locale;
use crt::mbstring::{self as mbs, Page};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::{self, EILSEQ, EINVAL, State};
use crate::invalid;
use crate::ptr::{cstr, strlen};
use crate::string::{
    ALPHA, BLANK, DIGIT, LOWER, NLSCMPERROR, PUNCT, SPACE, UPPER, bounded, bounded_checks, narrow_at, tolower_at,
    toupper_at, wide_case_at,
};

/// A plain export, its OS-mode twin, its `_l` form and the `_l` form's
/// twin over one core `core(state, args..., locale)`: the plain names pass a
/// NULL locale (the state's own page and locale), the `_l` names theirs.
macro_rules! mb_l {
    ($(#[$m:meta])* $name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident($($a:ident: $t:tt),* $(,)?) $(-> $r:ty)?) => {
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t),*) $(-> $r)? {
            $core(State::App $(, arg!($t, $a))*, 0)
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin: the OS CRT state's page and locale (D154, D896).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name($($a: $t),*) $(-> $r)? {
            $core(State::Os $(, arg!($t, $a))*, 0)
        }

        #[doc = concat!("`", stringify!($name), "` in a `_locale_t`'s code page and locale, the calling state's for NULL (D895, D896).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name_l($($a: $t,)* locale: Ptr) $(-> $r)? {
            $core(State::App $(, arg!($t, $a))*, nt_types::wide(locale))
        }

        #[doc = concat!("`", stringify!($name_l), "`'s OS-mode twin: the passed locale, else the OS state's (D896).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name_l($($a: $t,)* locale: Ptr) $(-> $r)? {
            $core(State::Os $(, arg!($t, $a))*, nt_types::wide(locale))
        }
    };
}

// ------------------------------------------------------------- the code page

/// The multibyte code page a function of state `st` reads (D896): the
/// `LC_CTYPE` code page of a passed `_locale_t` (0 in "C", 1252, 65001:
/// none of them has lead bytes in minwine), else the state's `_setmbcp`
/// page.
pub(crate) fn page_of(st: State, locale: u64) -> Page {
    if locale == 0 { Page(crate::locale::mbcp_in(st)) } else { Page(crate::locale::ctype_of(st, locale).codepage()) }
}

/// The lead-byte test of [`page_of`].
fn lead_of(st: State, locale: u64) -> impl Fn(u8) -> bool + Copy {
    let page = page_of(st, locale);
    move |b| page.lead(b)
}

/// The `LC_CTYPE` locale single bytes classify and map in.
fn ctype(st: State, locale: u64) -> Locale {
    crate::locale::ctype_of(st, locale)
}

/// Byte `b` through `tolower` (`upper` false) or `toupper` of
/// [`ctype`].
fn case_of(st: State, locale: u64, b: u8, upper: bool) -> u8 {
    let ctype = ctype(st, locale);
    let c = i32::from(b);
    (if upper { toupper_at(ctype, c) } else { tolower_at(ctype, c) }) as u8
}

// ----------------------------------------------- `_mbctype` and `_mbcasemap`

/// `__p__mbctype`'s tables, one per CRT state: entry 0 for EOF, entry
/// `b + 1` byte `b`'s `_MS`, `_MP`, `_M1`, `_M2`, `_SBUP` and `_SBLOW` bits
/// on the state's `_setmbcp` page (D896).
static MBCTYPE: [[AtomicU8; 257]; 2] = [const { [const { AtomicU8::new(0) }; 257] }; 2];

/// `_mbcasemap`, the application state's case map (D896): for each byte
/// with `_SBUP` or `_SBLOW`, the byte of its other case; 0 for the others
/// (inferred). `__p__mbcasemap` returns it.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _mbcasemap: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

/// The OS state's case map, `_o___p__mbcasemap`'s.
static OS_MBCASEMAP: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

fn casemap(st: State) -> &'static [AtomicU8; 256] {
    if st == State::Os { &OS_MBCASEMAP } else { &_mbcasemap }
}

/// A single-byte code page's byte for a UTF-16 unit.
type Decode = fn(u16) -> Option<u8>;

/// The other case of single byte `b` on code page `cp`, and whether `b` is
/// the uppercase one: the ASCII letters on every page; the letters above
/// 0x7F of the single-byte pages 1252 and 437 through Unicode's simple case
/// mapping where the other case is a byte of the page. Page 1252's
/// lowercase letters without an uppercase byte (0x83, 0xAA, 0xB5, 0xBA,
/// 0xDF) are `_SBLOW` and map to themselves (D897: r3's
/// `mbcs-1252-mbctype` and `-mbcasemap` dumps, which this matches byte
/// for byte; page 437 stays inferred).
fn other_case(cp: u32, b: u8) -> Option<(u8, bool)> {
    let found = case_pair(cp, b);
    if found.is_none() && cp == 1252 && matches!(b, 0x83 | 0xaa | 0xb5 | 0xba | 0xdf) {
        return Some((b, false));
    }
    found
}

fn case_pair(cp: u32, b: u8) -> Option<(u8, bool)> {
    match b {
        b'A'..=b'Z' => return Some((b + 0x20, true)),
        b'a'..=b'z' => return Some((b - 0x20, false)),
        0x80..=0xff => {}
        _ => return None,
    }
    let (to, from): (fn(u8) -> u16, Decode) = match cp {
        1252 => (rtl::cp1252::to_unicode, rtl::cp1252::from_unicode),
        437 => (rtl::cp437::to_unicode, rtl::cp437::from_unicode),
        _ => return None,
    };
    let u = to(b);
    let lower = wide_case_at(Locale::Ansi, u, false);
    if lower != u {
        return from(lower).map(|x| (x, true));
    }
    let upper = wide_case_at(Locale::Ansi, u, true);
    if upper != u {
        return from(upper).map(|x| (x, false));
    }
    None
}

/// Rebuild state `st`'s `_mbctype` and case map from its `_setmbcp` page:
/// at attach and after each `_setmbcp`.
pub fn refresh(st: State) {
    let page = Page(crate::locale::mbcp_in(st));
    let (table, map) = (&MBCTYPE[st.index()], casemap(st));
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

/// Called from `DLL_PROCESS_ATTACH`: both states' tables for page 0.
pub fn init() {
    refresh(State::App);
    refresh(State::Os);
}

twin! {
    /// `unsigned char *__p__mbctype(void)` (D896): the state's `_mbctype`
    /// table, 257 bytes from EOF (inferred layout: `mbctype.h` indexes it
    /// `(_mbctype + 1)[c]`), following the state's `_setmbcp`.
    __p__mbctype, _o___p__mbctype => p_mbctype_in() -> u64
}

fn p_mbctype_in(st: State) -> u64 {
    MBCTYPE[st.index()].as_ptr() as u64
}

twin! {
    /// `unsigned char *__p__mbcasemap(void)` (D896): the state's case map,
    /// 256 bytes indexed by byte (inferred).
    __p__mbcasemap, _o___p__mbcasemap => p_mbcasemap_in() -> u64
}

fn p_mbcasemap_in(st: State) -> u64 {
    casemap(st).as_ptr() as u64
}

// ------------------------------------------------------- byte classification

/// `_ismbb*` (Learn "_ismbb routines"): byte `c` (its low byte) has one of
/// the `LC_CTYPE` classes `mask` or one of the page's `_mbctype` bits
/// `kmask`; the nonzero answer is the class or the bit. `_ismbbblank` also
/// takes a tab, as `isblank` does.
fn mbb_in(st: State, c: u32, mask: u32, kmask: u8, locale: u64) -> i32 {
    let b = c as u8;
    let k = page_of(st, locale).bits(b) & kmask;
    if k != 0 {
        return i32::from(k);
    }
    if mask == BLANK && b == 0x09 {
        return BLANK as i32;
    }
    narrow_at(ctype(st, locale), i32::from(b), mask)
}

macro_rules! mbb {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident = $mask:expr, $kmask:expr;)*) => {$(
        fn $core(st: State, c: u32, locale: u64) -> i32 {
            mbb_in(st, c, $mask, $kmask, locale)
        }

        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(unsigned int c)` (D896)")]
            $name, $o_name, $name_l, $o_name_l => $core(c: u32) -> i32
        }
    )*};
}

mbb! {
    _ismbbalnum, _o__ismbbalnum, _ismbbalnum_l, _o__ismbbalnum_l => ismbbalnum_in = ALPHA | DIGIT, mbs::MS;
    _ismbbalpha, _o__ismbbalpha, _ismbbalpha_l, _o__ismbbalpha_l => ismbbalpha_in = ALPHA, mbs::MS;
    _ismbbblank, _o__ismbbblank, _ismbbblank_l, _o__ismbbblank_l => ismbbblank_in = BLANK, 0;
    _ismbbgraph, _o__ismbbgraph, _ismbbgraph_l, _o__ismbbgraph_l => ismbbgraph_in = PUNCT | ALPHA | DIGIT, mbs::MS | mbs::MP;
    _ismbbprint, _o__ismbbprint, _ismbbprint_l, _o__ismbbprint_l => ismbbprint_in = BLANK | PUNCT | ALPHA | DIGIT, mbs::MS | mbs::MP;
    _ismbbpunct, _o__ismbbpunct, _ismbbpunct_l, _o__ismbbpunct_l => ismbbpunct_in = PUNCT, mbs::MP;
    _ismbbkalnum, _o__ismbbkalnum, _ismbbkalnum_l, _o__ismbbkalnum_l => ismbbkalnum_in = 0, mbs::MS;
    _ismbbkana, _o__ismbbkana, _ismbbkana_l, _o__ismbbkana_l => ismbbkana_in = 0, mbs::MS | mbs::MP;
    _ismbbkprint, _o__ismbbkprint, _ismbbkprint_l, _o__ismbbkprint_l => ismbbkprint_in = 0, mbs::MS | mbs::MP;
    _ismbbkpunct, _o__ismbbkpunct, _ismbbkpunct_l, _o__ismbbkpunct_l => ismbbkpunct_in = 0, mbs::MP;
    _ismbbtrail, _o__ismbbtrail, _ismbbtrail_l, _o__ismbbtrail_l => ismbbtrail_in = 0, mbs::M2;
}

/// `_ismbblead` (D435, D890) and `_ismbblead_l` (D896): nonzero (1) for a
/// lead byte (the low byte of `c`) of the page; 0 (single-byte) at start
/// (r1 `settings-app-ismbblead-81 0`); after `_setmbcp(932)` 0x81 leads
/// for the application and not for the OS state (r1
/// `settings-app-ismbblead-81-932 1`,
/// `settings-os-ismbblead-81-after-app-932 0`).
fn ismbblead_in(st: State, c: u32, locale: u64) -> i32 {
    i32::from(crt::classification::mbb_lead(page_of(st, locale).0, c))
}

mb_l! {
    /// `int _ismbblead(unsigned int c)`
    _ismbblead, _o__ismbblead, _ismbblead_l, _o__ismbblead_l => ismbblead_in(c: u32) -> i32
}

// -------------------------------------------------- character classification

/// `_ismbc*` for the classes with an `_ismbb` routine (Learn: "If c <= 255
/// and there's a corresponding `_ismbb` routine, the result is the return
/// value of" it). A double-byte `c` on code page 932 is 1 when it has one of
/// the classes `db` ([`mbs::class_932`]: r3 `mbcs-932-ismbc*`, D897), else
/// 0; on the other double-byte pages always 0 (no tables, inferred).
macro_rules! mbc_class {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident = $byte:ident, $db:expr;)*) => {$(
        fn $core(st: State, c: u32, locale: u64) -> i32 {
            if c <= 0xff { $byte(st, c, locale) } else { double_byte_class(st, c, locale, $db) }
        }

        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(unsigned int c)` (D896, D897)")]
            $name, $o_name, $name_l, $o_name_l => $core(c: u32) -> i32
        }
    )*};
}

/// 1 when the double-byte `c` of the page has one of the classes `db`.
fn double_byte_class(st: State, c: u32, locale: u64, db: u8) -> i32 {
    let page = page_of(st, locale);
    i32::from(page.kanji() && mbs::class_932(c) & db != 0)
}

mbc_class! {
    _ismbcalnum, _o__ismbcalnum, _ismbcalnum_l, _o__ismbcalnum_l => ismbcalnum_in = ismbbalnum_in, mbs::DB_ALPHA | mbs::DB_DIGIT;
    _ismbcalpha, _o__ismbcalpha, _ismbcalpha_l, _o__ismbcalpha_l => ismbcalpha_in = ismbbalpha_in, mbs::DB_ALPHA;
    _ismbcgraph, _o__ismbcgraph, _ismbcgraph_l, _o__ismbcgraph_l => ismbcgraph_in = ismbbgraph_in, mbs::DB_ALPHA | mbs::DB_DIGIT | mbs::DB_PUNCT;
    _ismbcprint, _o__ismbcprint, _ismbcprint_l, _o__ismbcprint_l => ismbcprint_in = ismbbprint_in, mbs::DB_ALPHA | mbs::DB_DIGIT | mbs::DB_PUNCT | mbs::DB_BLANK;
    _ismbcpunct, _o__ismbcpunct, _ismbcpunct_l, _o__ismbcpunct_l => ismbcpunct_in = ismbbpunct_in, mbs::DB_PUNCT;
    _ismbcblank, _o__ismbcblank, _ismbcblank_l, _o__ismbcblank_l => ismbcblank_in = ismbbblank_in, mbs::DB_BLANK;
    _ismbcdigit, _o__ismbcdigit, _ismbcdigit_l, _o__ismbcdigit_l => ismbcdigit_in = digit_byte, mbs::DB_DIGIT;
    _ismbclower, _o__ismbclower, _ismbclower_l, _o__ismbclower_l => ismbclower_in = lower_byte, mbs::DB_LOWER;
    _ismbcupper, _o__ismbcupper, _ismbcupper_l, _o__ismbcupper_l => ismbcupper_in = upper_byte, mbs::DB_UPPER;
    _ismbcspace, _o__ismbcspace, _ismbcspace_l, _o__ismbcspace_l => ismbcspace_in = space_byte, mbs::DB_SPACE;
}

/// `_ismbcspace`'s single bytes: `_SPACE` (as `isspace`) for 0x20 and 0x09
/// to 0x0D (Learn's "_ismbc routines" table), whatever the locale.
fn space_byte(_st: State, c: u32, _locale: u64) -> i32 {
    if mbs::mbc_space(c) { SPACE as i32 } else { 0 }
}

/// `isdigit`, `islower` and `isupper` of the `LC_CTYPE` locale, the single
/// bytes of `_ismbcdigit`, `_ismbclower` and `_ismbcupper` (Learn's 932
/// examples: the ASCII digits and letters).
fn digit_byte(st: State, c: u32, locale: u64) -> i32 {
    narrow_at(ctype(st, locale), c as i32, DIGIT)
}

fn lower_byte(st: State, c: u32, locale: u64) -> i32 {
    narrow_at(ctype(st, locale), c as i32, LOWER)
}

fn upper_byte(st: State, c: u32, locale: u64) -> i32 {
    narrow_at(ctype(st, locale), c as i32, UPPER)
}

/// `_ismbclegal` (Learn): `c` is a lead byte then a trail byte of the
/// page.
fn ismbclegal_in(st: State, c: u32, locale: u64) -> i32 {
    i32::from(page_of(st, locale).legal(c))
}

mb_l! {
    /// `int _ismbclegal(unsigned int c)` (D896)
    _ismbclegal, _o__ismbclegal, _ismbclegal_l, _o__ismbclegal_l => ismbclegal_in(c: u32) -> i32
}

/// The code page 932 ranges (Learn "_ismbchira, ..., _ismbckata",
/// "_ismbcl0, ..., _ismbcl2", "_ismbcsymbol"): `c` a legal character of
/// page 932 in `lo..=hi`; 0 on every other page (Learn: the routines are
/// specific to code page 932).
fn kanji_range(st: State, c: u32, locale: u64, lo: u32, hi: u32) -> i32 {
    let page = page_of(st, locale);
    i32::from(page.kanji() && page.legal(c) && (lo..=hi).contains(&c))
}

macro_rules! mbc_range {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident = $lo:expr, $hi:expr;)*) => {$(
        fn $core(st: State, c: u32, locale: u64) -> i32 {
            kanji_range(st, c, locale, $lo, $hi)
        }

        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(unsigned int c)` (D896): code page 932's ", stringify!($lo), " to ", stringify!($hi), " (Learn).")]
            $name, $o_name, $name_l, $o_name_l => $core(c: u32) -> i32
        }
    )*};
}

mbc_range! {
    _ismbchira, _o__ismbchira, _ismbchira_l, _o__ismbchira_l => ismbchira_in = 0x829f, 0x82f1;
    _ismbckata, _o__ismbckata, _ismbckata_l, _o__ismbckata_l => ismbckata_in = 0x8340, 0x8396;
    _ismbcsymbol, _o__ismbcsymbol, _ismbcsymbol_l, _o__ismbcsymbol_l => ismbcsymbol_in = 0x8141, 0x81ac;
    _ismbcl0, _o__ismbcl0, _ismbcl0_l, _o__ismbcl0_l => ismbcl0_in = 0x8140, 0x889e;
    _ismbcl1, _o__ismbcl1, _ismbcl1_l, _o__ismbcl1_l => ismbcl1_in = 0x889f, 0x9872;
    _ismbcl2, _o__ismbcl2, _ismbcl2_l, _o__ismbcl2_l => ismbcl2_in = 0x989f, 0xea9e;
}

/// `_ismbslead` and `_ismbstrail` (Learn): walking `s` from its start, is
/// the byte at `current` a lead byte (`trail` false) or a trail byte of
/// the page? -1 if so, else 0; a terminator before `current` is 0. NULL is
/// the invalid parameter, 0 with `EINVAL`.
fn lead_or_trail(st: State, s: u64, current: u64, trail: bool, locale: u64) -> i32 {
    if s == 0 || current == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let mut at = s;
    while at < current {
        let b = ptr::read_u8(at);
        if b == 0 {
            return 0;
        }
        at += if lead(b) && GuestPtr::<u8>::new(at).add(1).read() != 0 { 2 } else { 1 };
    }
    let yes = if trail { at > current } else { at == current && lead(ptr::read_u8(current)) };
    if yes { -1 } else { 0 }
}

fn ismbslead_in(st: State, s: u64, current: u64, locale: u64) -> i32 {
    lead_or_trail(st, s, current, false, locale)
}

fn ismbstrail_in(st: State, s: u64, current: u64, locale: u64) -> i32 {
    lead_or_trail(st, s, current, true, locale)
}

mb_l! {
    /// `int _ismbslead(const unsigned char *str, const unsigned char
    /// *current)` (D896)
    _ismbslead, _o__ismbslead, _ismbslead_l, _o__ismbslead_l => ismbslead_in(s: Ptr, current: Ptr) -> i32
}

mb_l! {
    /// `int _ismbstrail(const unsigned char *str, const unsigned char
    /// *current)` (D896)
    _ismbstrail, _o__ismbstrail, _ismbstrail_l, _o__ismbstrail_l => ismbstrail_in(s: Ptr, current: Ptr) -> i32
}

/// `_mbbtype` (Learn's table): `type` 1 (the byte before was a lead byte)
/// gives `_MBC_TRAIL` or `_MBC_ILLEGAL`; any other `type` `_MBC_SINGLE`
/// for an `_ismbbprint` byte, `_MBC_LEAD` for a lead byte, else
/// `_MBC_ILLEGAL`.
fn mbbtype_in(st: State, c: u8, ty: i32, locale: u64) -> i32 {
    let single = ismbbprint_in(st, u32::from(c), locale) != 0;
    mbs::byte_type(page_of(st, locale), c, ty, single)
}

mb_l! {
    /// `int _mbbtype(unsigned char c, int type)` (D896)
    _mbbtype, _o__mbbtype, _mbbtype_l, _o__mbbtype_l => mbbtype_in(c: u8, ty: i32) -> i32
}

/// `_mbsbtype` (Learn): the type of byte `count` of `s`, each byte typed
/// after the one before it; a terminator at or before it is
/// `_MBC_ILLEGAL`. NULL is the invalid parameter, `_MBC_ILLEGAL` with
/// `EINVAL`.
fn mbsbtype_in(st: State, s: u64, count: u64, locale: u64) -> i32 {
    if s == 0 {
        return invalid::fail_in(st, mbs::MBC_ILLEGAL);
    }
    let page = page_of(st, locale);
    let at = |i: usize| GuestPtr::<u8>::new(s).add(i).read();
    mbs::string_byte_type(at, count as usize, page, |b| ismbbprint_in(st, u32::from(b), locale) != 0)
}

mb_l! {
    /// `int _mbsbtype(const unsigned char *mbstr, size_t count)` (D896)
    _mbsbtype, _o__mbsbtype, _mbsbtype_l, _o__mbsbtype_l => mbsbtype_in(s: Ptr, count: Ptr) -> i32
}

// ------------------------------------------------------ character functions

/// `_mbclen` (Learn): 2 for a lead byte of the page at `c`, else 1.
fn mbclen_in(st: State, c: u64, locale: u64) -> u64 {
    mbs::width(ptr::read_u8(c), lead_of(st, locale)) as u64
}

mb_l! {
    /// `size_t _mbclen(const unsigned char *c)` (D896)
    _mbclen, _o__mbclen, _mbclen_l, _o__mbclen_l => mbclen_in(c: Ptr) -> u64
}

/// One character from `src` to `dst` (Learn "_mbccpy, _mbccpy_s"): a lead
/// byte and the byte after it, else one byte. A lead byte before the
/// terminator copies a 0 and is `EILSEQ`. The bytes it copies, or `Err`.
fn copy_char(st: State, dst: u64, src: u64, room: u64, locale: u64) -> Result<u64, i32> {
    let b = ptr::read_u8(src);
    if !page_of(st, locale).lead(b) {
        if room < 1 {
            return Err(EINVAL);
        }
        ptr::write_u8(dst, b);
        return Ok(1);
    }
    let t = GuestPtr::<u8>::new(src).add(1).read();
    if t == 0 {
        ptr::write_u8(dst, 0);
        return Err(EILSEQ);
    }
    if room < 2 {
        return Err(EINVAL);
    }
    ptr::write_u8(dst, b);
    GuestPtr::<u8>::new(dst).add(1).write(t);
    Ok(2)
}

/// `_mbccpy` (Learn): NULL is the invalid parameter with `EINVAL`; a lead
/// byte before the terminator copies a 0 and sets `EILSEQ` (inferred from
/// `_mbccpy_s`).
fn mbccpy_in(st: State, dst: u64, src: u64, locale: u64) {
    if dst == 0 || src == 0 {
        return invalid::fail_in(st, ());
    }
    if let Err(e) = copy_char(st, dst, src, 2, locale) {
        errno::set_in(st, e);
    }
}

mb_l! {
    /// `void _mbccpy(unsigned char *dest, const unsigned char *src)` (D896)
    _mbccpy, _o__mbccpy, _mbccpy_l, _o__mbccpy_l => mbccpy_in(dst: Ptr, src: Ptr)
}

/// `_mbccpy_s` (Learn's table): NULL, or more bytes than `size`, is the
/// invalid parameter with `EINVAL`; a lead byte before the terminator
/// copies a 0, stores 1 and is `EILSEQ`; else 0 and 1 or 2 bytes stored in
/// `*copied` when it is not NULL.
fn mbccpy_s_in(st: State, dst: u64, size: u64, copied: u64, src: u64, locale: u64) -> i32 {
    if dst == 0 || src == 0 || size == 0 {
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
    if copied != 0 {
        ptr::write_u32(copied, n as u32);
    }
    ret
}

mb_l! {
    /// `errno_t _mbccpy_s(unsigned char *dest, size_t buffSizeInBytes, int
    /// *pCopied, const unsigned char *src)` (D896)
    _mbccpy_s, _o__mbccpy_s, _mbccpy_s_l, _o__mbccpy_s_l => mbccpy_s_in(dst: Ptr, size: Ptr, copied: Ptr, src: Ptr) -> i32
}

/// `_mbcjistojms` (Learn): a JIS X 0208 character as Shift JIS on code
/// page 932; outside 0x21 to 0x7E in either byte 0 with `EILSEQ`. On any
/// other page `c` unchanged (inferred: Learn describes 932 only).
fn mbcjistojms_in(st: State, c: u32, locale: u64) -> u32 {
    if !page_of(st, locale).kanji() {
        return c;
    }
    mbs::jis_to_jms(c).unwrap_or_else(|| {
        errno::set_in(st, EILSEQ);
        0
    })
}

mb_l! {
    /// `unsigned int _mbcjistojms(unsigned int c)` (D896)
    _mbcjistojms, _o__mbcjistojms, _mbcjistojms_l, _o__mbcjistojms_l => mbcjistojms_in(c: u32) -> u32
}

/// `_mbcjmstojis` (Learn): a Shift JIS character as JIS X 0208 on code
/// page 932; an invalid one 0 with `EILSEQ` (inferred, as
/// `_mbcjistojms`). On any other page `c` unchanged.
fn mbcjmstojis_in(st: State, c: u32, locale: u64) -> u32 {
    if !page_of(st, locale).kanji() {
        return c;
    }
    mbs::jms_to_jis(c).unwrap_or_else(|| {
        errno::set_in(st, EILSEQ);
        0
    })
}

mb_l! {
    /// `unsigned int _mbcjmstojis(unsigned int c)` (D896)
    _mbcjmstojis, _o__mbcjmstojis, _mbcjmstojis_l, _o__mbcjmstojis_l => mbcjmstojis_in(c: u32) -> u32
}

/// `_mbctohira` (Learn): a code page 932 katakana as hiragana; anything
/// else, and every character on another page, unchanged.
fn mbctohira_in(st: State, c: u32, locale: u64) -> u32 {
    if page_of(st, locale).kanji() { mbs::to_hiragana(c) } else { c }
}

mb_l! {
    /// `unsigned int _mbctohira(unsigned int c)` (D896)
    _mbctohira, _o__mbctohira, _mbctohira_l, _o__mbctohira_l => mbctohira_in(c: u32) -> u32
}

/// `_mbctokata` (Learn): a code page 932 hiragana as katakana.
fn mbctokata_in(st: State, c: u32, locale: u64) -> u32 {
    if page_of(st, locale).kanji() { mbs::to_katakana(c) } else { c }
}

mb_l! {
    /// `unsigned int _mbctokata(unsigned int c)` (D896)
    _mbctokata, _o__mbctokata, _mbctokata_l, _o__mbctokata_l => mbctokata_in(c: u32) -> u32
}

/// `_mbbtombc` (D897): [`mbs::bbtombc`] on the page: a passed `_locale_t`'s,
/// else the calling state's (r3 `mbctombb-twin-app-0-os-932 932`,
/// `mbctombb-plain-l-locale-ja-JP 932`).
fn mbbtombc_in(st: State, c: u32, locale: u64) -> u32 {
    mbs::bbtombc(page_of(st, locale), c)
}

mb_l! {
    /// `unsigned int _mbbtombc(unsigned int c)` (D897)
    _mbbtombc, _o__mbbtombc, _mbbtombc_l, _o__mbbtombc_l => mbbtombc_in(c: u32) -> u32
}

/// `_mbctombb` (D897): [`mbs::ctombb`] on the page, as [`mbbtombc_in`].
fn mbctombb_in(st: State, c: u32, locale: u64) -> u32 {
    mbs::ctombb(page_of(st, locale), c)
}

mb_l! {
    /// `unsigned int _mbctombb(unsigned int c)` (D897)
    _mbctombb, _o__mbctombb, _mbctombb_l, _o__mbctombb_l => mbctombb_in(c: u32) -> u32
}

/// `_mbctolower`/`_mbctoupper`: a single byte through the `LC_CTYPE`
/// locale's `tolower`/`toupper`; a double-byte character unchanged
/// (partial: Windows maps the double-byte letters of pages whose letters
/// have case, D896).
fn mbc_case(st: State, c: u32, upper: bool, locale: u64) -> u32 {
    if c > 0xff {
        return c;
    }
    let ctype = ctype(st, locale);
    (if upper { toupper_at(ctype, c as i32) } else { tolower_at(ctype, c as i32) }) as u32
}

fn mbctolower_in(st: State, c: u32, locale: u64) -> u32 {
    mbc_case(st, c, false, locale)
}

fn mbctoupper_in(st: State, c: u32, locale: u64) -> u32 {
    mbc_case(st, c, true, locale)
}

mb_l! {
    /// `unsigned int _mbctolower(unsigned int c)` (D896)
    _mbctolower, _o__mbctolower, _mbctolower_l, _o__mbctolower_l => mbctolower_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbctoupper(unsigned int c)` (D896)
    _mbctoupper, _o__mbctoupper, _mbctoupper_l, _o__mbctoupper_l => mbctoupper_in(c: u32) -> u32
}

/// `int isleadbyte(int c)` (D896, Learn "isleadbyte, _isleadbyte_l"):
/// `_isleadbyte_l` with NULL, the state's `LC_CTYPE` locale.
fn isleadbyte_in(st: State, c: i32) -> i32 {
    crate::string::isleadbyte_l_in(st, c, 0)
}

twin! {
    /// `int isleadbyte(int c)`
    isleadbyte, _o_isleadbyte => isleadbyte_in(c: i32) -> i32
}

// ============================================================ the strings

/// A guest string, changed in place.
struct GuestBytes(u64);

impl mbs::Bytes for GuestBytes {
    fn get(&self, i: usize) -> u8 {
        GuestPtr::<u8>::new(self.0).add(i).read()
    }
    fn set(&mut self, i: usize, b: u8) {
        GuestPtr::<u8>::new(self.0).add(i).write(b)
    }
}

/// `_mbschr` (D796), Learn "strchr, wcschr, _mbschr": the first character
/// equal to `c` (a lead byte and its trail byte as `lead << 8 | trail`),
/// the terminator included; NULL when there is none. A NULL string is an
/// invalid parameter (NULL, `EINVAL`). A lead byte followed by the
/// terminator ends the search with NULL (inferred: an incomplete character
/// matches nothing).
fn mbschr_in(st: State, s: u64, c: u32, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let p = GuestPtr::<u8>::new(s);
    let mut i = 0usize;
    loop {
        let b = p.add(i).read();
        if b != 0 && lead(b) {
            let trail = p.add(i + 1).read();
            if trail == 0 {
                return 0;
            }
            if (u32::from(b) << 8 | u32::from(trail)) == c {
                return s + i as u64;
            }
            i += 2;
            continue;
        }
        if u32::from(b) == c {
            return s + i as u64;
        }
        if b == 0 {
            return 0;
        }
        i += 1;
    }
}

mb_l! {
    /// `unsigned char *_mbschr(const unsigned char *str, unsigned int c)`
    _mbschr, _o__mbschr, _mbschr_l, _o__mbschr_l => mbschr_in(s: Ptr, c: u32) -> u64
}

/// `_mbsnbcpy` (D796), Learn "_mbsnbcpy, _mbsnbcpy_l": copies `count`
/// bytes of `src`; as `strncpy` (`_tcsncpy`'s mapping) a shorter source is
/// padded with NULs to `count` and a longer one is not terminated. A
/// two-byte character that `count` would split is not copied: its lead
/// byte becomes a NUL (inferred; Learn only says the function recognizes
/// multibyte characters). A NULL pointer is an invalid parameter (NULL,
/// `EINVAL`).
fn mbsnbcpy_in(st: State, dst: u64, src: u64, count: u64, locale: u64) -> u64 {
    if dst == 0 || src == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let (d, s) = (GuestPtr::<u8>::new(dst), GuestPtr::<u8>::new(src));
    let count = count as usize;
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

mb_l! {
    /// `unsigned char *_mbsnbcpy(unsigned char *dest, const unsigned char
    /// *src, size_t count)`
    _mbsnbcpy, _o__mbsnbcpy, _mbsnbcpy_l, _o__mbsnbcpy_l => mbsnbcpy_in(dst: Ptr, src: Ptr, count: Ptr) -> u64
}

/// `_mbsspn`: NULL is `EINVAL` and 0 (Learn).
fn mbsspn_in(st: State, s: u64, set: u64, locale: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::spn(cstr(s), cstr(set), lead_of(st, locale)) as u64
}

mb_l! {
    /// `size_t _mbsspn(const unsigned char *str, const unsigned char
    /// *strCharSet)`
    _mbsspn, _o__mbsspn, _mbsspn_l, _o__mbsspn_l => mbsspn_in(s: Ptr, set: Ptr) -> u64
}

/// `_mbsspnp` (Learn): the first character of `s` not in `set`; NULL when
/// every character is. NULL is `EINVAL` and NULL.
fn mbsspnp_in(st: State, s: u64, set: u64, locale: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let bytes = cstr(s);
    let at = mbs::spn(bytes, cstr(set), lead);
    if at >= mbs::whole(bytes, lead) { 0 } else { s + at as u64 }
}

mb_l! {
    /// `unsigned char *_mbsspnp(const unsigned char *str, const unsigned
    /// char *charset)` (D896)
    _mbsspnp, _o__mbsspnp, _mbsspnp_l, _o__mbsspnp_l => mbsspnp_in(s: Ptr, set: Ptr) -> u64
}

/// `_mbscspn`: NULL is `EINVAL` and 0 (Learn "strcspn, ...: _mbscspn
/// validates").
fn mbscspn_in(st: State, s: u64, set: u64, locale: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::cspn(cstr(s), cstr(set), lead_of(st, locale)) as u64
}

mb_l! {
    /// `size_t _mbscspn(const unsigned char *str, const unsigned char
    /// *strCharSet)`
    _mbscspn, _o__mbscspn, _mbscspn_l, _o__mbscspn_l => mbscspn_in(s: Ptr, set: Ptr) -> u64
}

/// `_mbspbrk`: NULL is `EINVAL` and NULL (Learn).
fn mbspbrk_in(st: State, s: u64, set: u64, locale: u64) -> u64 {
    if s == 0 || set == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::pbrk(cstr(s), cstr(set), lead_of(st, locale)).map_or(0, |i| s + i as u64)
}

mb_l! {
    /// `unsigned char *_mbspbrk(const unsigned char *str, const unsigned
    /// char *strCharSet)`
    _mbspbrk, _o__mbspbrk, _mbspbrk_l, _o__mbspbrk_l => mbspbrk_in(s: Ptr, set: Ptr) -> u64
}

/// `_mbsrchr`: the last character equal to `c` (a double-byte one as
/// `lead << 8 | trail`), 0 the terminator; NULL is `EINVAL` and NULL
/// (Learn).
fn mbsrchr_in(st: State, s: u64, c: u32, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::rchr(cstr(s), c, lead_of(st, locale)).map_or(0, |i| s + i as u64)
}

mb_l! {
    /// `unsigned char *_mbsrchr(const unsigned char *str, unsigned int c)`
    _mbsrchr, _o__mbsrchr, _mbsrchr_l, _o__mbsrchr_l => mbsrchr_in(s: Ptr, c: u32) -> u64
}

/// `_mbsstr`: a match starts on a character; NULL is `EINVAL` and NULL
/// (Learn).
fn mbsstr_in(st: State, s: u64, sub: u64, locale: u64) -> u64 {
    if s == 0 || sub == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::find(cstr(s), cstr(sub), lead_of(st, locale)).map_or(0, |i| s + i as u64)
}

mb_l! {
    /// `unsigned char *_mbsstr(const unsigned char *str, const unsigned char
    /// *strSearch)`
    _mbsstr, _o__mbsstr, _mbsstr_l, _o__mbsstr_l => mbsstr_in(s: Ptr, sub: Ptr) -> u64
}

// ---------------------------------------------------------------- compares

/// Compare `a` and `b` character by character, single bytes in lowercase
/// when `fold` (the `LC_CTYPE` locale's `tolower`).
fn compare(st: State, a: &[u8], b: &[u8], fold: bool, locale: u64) -> i32 {
    let lead = lead_of(st, locale);
    if fold { mbs::cmp(a, b, lead, |c| case_of(st, locale, c, false)) } else { mbs::cmp(a, b, lead, |c| c) }
}

/// `_mbscmp` (Learn): by character value; NULL is `EINVAL` and
/// `_NLSCMPERROR`. `_mbscoll` is its order, as `strcoll` is byte order in
/// every locale minwine has (D764).
fn mbscmp_in(st: State, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    compare(st, cstr(a), cstr(b), false, locale)
}

/// `_mbsicmp` (Learn): single bytes compared in lowercase; NULL is
/// `EINVAL` and `_NLSCMPERROR`. `_mbsicoll` is its order.
fn mbsicmp_in(st: State, a: u64, b: u64, locale: u64) -> i32 {
    if a == 0 || b == 0 {
        return invalid::fail_in(st, NLSCMPERROR);
    }
    compare(st, cstr(a), cstr(b), true, locale)
}

mb_l! {
    /// `int _mbscmp(const unsigned char *string1, const unsigned char
    /// *string2)`
    _mbscmp, _o__mbscmp, _mbscmp_l, _o__mbscmp_l => mbscmp_in(a: Ptr, b: Ptr) -> i32
}

mb_l! {
    /// `int _mbsicmp(const unsigned char *string1, const unsigned char
    /// *string2)`
    _mbsicmp, _o__mbsicmp, _mbsicmp_l, _o__mbsicmp_l => mbsicmp_in(a: Ptr, b: Ptr) -> i32
}

mb_l! {
    /// `int _mbscoll(const unsigned char *string1, const unsigned char
    /// *string2)`: `_mbscmp`'s order.
    _mbscoll, _o__mbscoll, _mbscoll_l, _o__mbscoll_l => mbscmp_in(a: Ptr, b: Ptr) -> i32
}

mb_l! {
    /// `int _mbsicoll(const unsigned char *string1, const unsigned char
    /// *string2)`: `_mbsicmp`'s order.
    _mbsicoll, _o__mbsicoll, _mbsicoll_l, _o__mbsicoll_l => mbsicmp_in(a: Ptr, b: Ptr) -> i32
}

/// The bytes of the first `n` characters of `s`.
fn first_chars<'a>(s: u64, n: u64, lead: impl Fn(u8) -> bool + Copy) -> &'a [u8] {
    let bytes = cstr(s);
    &bytes[..mbs::nbcnt(bytes, n as usize, lead)]
}

/// How a bounded compare counts and compares: `n` bytes or characters,
/// single bytes folded to lowercase, the collating forms' checks.
#[derive(Clone, Copy)]
struct Bound {
    bytes: bool,
    fold: bool,
    coll: bool,
}

/// The bounded compares (Learn "_mbsnbcmp", "_mbsncmp", "_strnicmp, ...,
/// _mbsnicmp", "_strncoll, ..., _mbsnbcoll"): at most `n` bytes (`bytes`)
/// or `n` characters; a count of 0 is 0; NULL is `EINVAL` and
/// `_NLSCMPERROR`. The collating forms also take a count above `INT_MAX`
/// as an invalid parameter, as `_strncoll` (D894).
fn ncompare(st: State, a: u64, b: u64, n: u64, how: Bound, locale: u64) -> i32 {
    let Bound { bytes, fold, coll } = how;
    if coll {
        if let Some(r) = bounded_checks(st, a, b, n) {
            return r;
        }
    } else {
        if n == 0 {
            return 0;
        }
        if a == 0 || b == 0 {
            return invalid::fail_in(st, NLSCMPERROR);
        }
    }
    let lead = lead_of(st, locale);
    let (x, y) =
        if bytes { (bounded(a, n), bounded(b, n)) } else { (first_chars(a, n, lead), first_chars(b, n, lead)) };
    compare(st, x, y, fold, locale)
}

macro_rules! ncompares {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident = $bytes:expr, $fold:expr, $coll:expr;)*) => {$(
        fn $core(st: State, a: u64, b: u64, n: u64, locale: u64) -> i32 {
            ncompare(st, a, b, n, Bound { bytes: $bytes, fold: $fold, coll: $coll }, locale)
        }

        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(const unsigned char *string1, const unsigned char *string2, size_t count)` (D896)")]
            $name, $o_name, $name_l, $o_name_l => $core(a: Ptr, b: Ptr, n: Ptr) -> i32
        }
    )*};
}

ncompares! {
    _mbsnbcmp, _o__mbsnbcmp, _mbsnbcmp_l, _o__mbsnbcmp_l => mbsnbcmp_in = true, false, false;
    _mbsnbicmp, _o__mbsnbicmp, _mbsnbicmp_l, _o__mbsnbicmp_l => mbsnbicmp_in = true, true, false;
    _mbsncmp, _o__mbsncmp, _mbsncmp_l, _o__mbsncmp_l => mbsncmp_in = false, false, false;
    _mbsnicmp, _o__mbsnicmp, _mbsnicmp_l, _o__mbsnicmp_l => mbsnicmp_in = false, true, false;
    _mbsnbcoll, _o__mbsnbcoll, _mbsnbcoll_l, _o__mbsnbcoll_l => mbsnbcoll_in = true, false, true;
    _mbsnbicoll, _o__mbsnbicoll, _mbsnbicoll_l, _o__mbsnbicoll_l => mbsnbicoll_in = true, true, true;
    _mbsncoll, _o__mbsncoll, _mbsncoll_l, _o__mbsncoll_l => mbsncoll_in = false, false, true;
    _mbsnicoll, _o__mbsnicoll, _mbsnicoll_l, _o__mbsnicoll_l => mbsnicoll_in = false, true, true;
}

// ---------------------------------------------------- lengths and stepping

/// `_mbslen` (Learn "strlen, ..., _mbslen"): the characters of `s`; an
/// incomplete last one does not count. No validation (Learn).
fn mbslen_in(st: State, s: u64, locale: u64) -> u64 {
    mbs::char_count(cstr(s), lead_of(st, locale)) as u64
}

mb_l! {
    /// `size_t _mbslen(const unsigned char *str)` (D896)
    _mbslen, _o__mbslen, _mbslen_l, _o__mbslen_l => mbslen_in(s: Ptr) -> u64
}

/// `_mbsnlen` (Learn "strnlen, ..., _mbsnlen"): the characters of `s`
/// before the terminator, `max` when no terminator comes within `max`
/// bytes. No validation (Learn).
fn mbsnlen_in(st: State, s: u64, max: u64, locale: u64) -> u64 {
    let bytes = bounded(s, max);
    if bytes.len() as u64 == max { max } else { mbs::char_count(bytes, lead_of(st, locale)) as u64 }
}

mb_l! {
    /// `size_t _mbsnlen(const unsigned char *str, size_t numberOfElements)`
    /// (D896)
    _mbsnlen, _o__mbsnlen, _mbsnlen_l, _o__mbsnlen_l => mbsnlen_in(s: Ptr, max: Ptr) -> u64
}

/// `_mbsinc`: the next character, two bytes past a lead byte (Learn).
/// NULL is the invalid parameter with `EINVAL`; the answer is NULL (Learn
/// says the function "returns EINVAL", which a pointer cannot be; NULL
/// inferred).
fn mbsinc_in(st: State, s: u64, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    s + mbs::width(ptr::read_u8(s), lead_of(st, locale)) as u64
}

mb_l! {
    /// `unsigned char *_mbsinc(const unsigned char *current)`
    _mbsinc, _o__mbsinc, _mbsinc_l, _o__mbsinc_l => mbsinc_in(s: Ptr) -> u64
}

/// `_mbsninc` (Learn): `s` advanced by `count` characters, never past its
/// terminator; NULL gives NULL without the handler (Learn).
fn mbsninc_in(st: State, s: u64, count: u64, locale: u64) -> u64 {
    if s == 0 {
        return 0;
    }
    s + mbs::nbcnt(cstr(s), count as usize, lead_of(st, locale)) as u64
}

mb_l! {
    /// `unsigned char *_mbsninc(const unsigned char *str, size_t count)`
    /// (D896)
    _mbsninc, _o__mbsninc, _mbsninc_l, _o__mbsninc_l => mbsninc_in(s: Ptr, count: Ptr) -> u64
}

/// `_mbsdec` (Learn): the character before `current`, walking from
/// `start`; NULL when `start` is not before `current`. NULL is the invalid
/// parameter, NULL with `EINVAL`.
fn mbsdec_in(st: State, start: u64, current: u64, locale: u64) -> u64 {
    if start == 0 || current == 0 {
        return invalid::fail_in(st, 0);
    }
    if start >= current {
        return 0;
    }
    start + mbs::dec(ptr::bytes(start, (current - start) as usize), lead_of(st, locale)) as u64
}

mb_l! {
    /// `unsigned char *_mbsdec(const unsigned char *start, const unsigned
    /// char *current)` (D896)
    _mbsdec, _o__mbsdec, _mbsdec_l, _o__mbsdec_l => mbsdec_in(start: Ptr, current: Ptr) -> u64
}

/// `_mbsnextc` (Learn): the character at `s`, a lead byte and its trail
/// byte as `lead << 8 | trail`. NULL is the invalid parameter, 0 with
/// `EINVAL`.
fn mbsnextc_in(st: State, s: u64, locale: u64) -> u32 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let b = ptr::read_u8(s);
    if page_of(st, locale).lead(b) {
        u32::from(b) << 8 | u32::from(GuestPtr::<u8>::new(s).add(1).read())
    } else {
        u32::from(b)
    }
}

mb_l! {
    /// `unsigned int _mbsnextc(const unsigned char *str)` (D896)
    _mbsnextc, _o__mbsnextc, _mbsnextc_l, _o__mbsnextc_l => mbsnextc_in(s: Ptr) -> u32
}

/// `_mbsnbcnt` and `_mbsnccnt` (Learn): the bytes of the first `count`
/// characters, or the characters that start in the first `count` bytes.
/// A NULL string with a nonzero count is the invalid parameter, 0 with
/// `EINVAL` (inferred: Learn's "or count is 0" read as the NULL case's).
fn count_in(st: State, s: u64, count: u64, bytes: bool, locale: u64) -> u64 {
    if count == 0 {
        return 0;
    }
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let n = if bytes { mbs::nbcnt(cstr(s), count as usize, lead) } else { mbs::nccnt(cstr(s), count as usize, lead) };
    n as u64
}

fn mbsnbcnt_in(st: State, s: u64, count: u64, locale: u64) -> u64 {
    count_in(st, s, count, true, locale)
}

fn mbsnccnt_in(st: State, s: u64, count: u64, locale: u64) -> u64 {
    count_in(st, s, count, false, locale)
}

mb_l! {
    /// `size_t _mbsnbcnt(const unsigned char *str, size_t number)` (D896)
    _mbsnbcnt, _o__mbsnbcnt, _mbsnbcnt_l, _o__mbsnbcnt_l => mbsnbcnt_in(s: Ptr, count: Ptr) -> u64
}

mb_l! {
    /// `size_t _mbsnccnt(const unsigned char *str, size_t number)` (D896)
    _mbsnccnt, _o__mbsnccnt, _mbsnccnt_l, _o__mbsnccnt_l => mbsnccnt_in(s: Ptr, count: Ptr) -> u64
}

// ----------------------------------------------------------- in place

/// `_mbsrev`: the characters reversed in place, each double-byte
/// character's bytes in order (Learn); an incomplete last character is cut
/// (inferred). NULL is `EINVAL` and NULL (Learn).
fn mbsrev_in(st: State, s: u64, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::rev(&mut GuestBytes(s), strlen(s), lead_of(st, locale));
    s
}

mb_l! {
    /// `unsigned char *_mbsrev(unsigned char *str)`
    _mbsrev, _o__mbsrev, _mbsrev_l, _o__mbsrev_l => mbsrev_in(s: Ptr) -> u64
}

/// `_mbslwr` and `_mbsupr` (Learn): each single-byte character through
/// the `LC_CTYPE` locale's `tolower` or `toupper`, in place; NULL is the
/// invalid parameter, NULL with `EINVAL`.
fn mb_case(st: State, s: u64, upper: bool, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    mbs::map_case(&mut GuestBytes(s), strlen(s), lead_of(st, locale), |b| case_of(st, locale, b, upper));
    s
}

fn mbslwr_in(st: State, s: u64, locale: u64) -> u64 {
    mb_case(st, s, false, locale)
}

fn mbsupr_in(st: State, s: u64, locale: u64) -> u64 {
    mb_case(st, s, true, locale)
}

mb_l! {
    /// `unsigned char *_mbslwr(unsigned char *str)` (D896)
    _mbslwr, _o__mbslwr, _mbslwr_l, _o__mbslwr_l => mbslwr_in(s: Ptr) -> u64
}

mb_l! {
    /// `unsigned char *_mbsupr(unsigned char *str)` (D896)
    _mbsupr, _o__mbsupr, _mbsupr_l, _o__mbsupr_l => mbsupr_in(s: Ptr) -> u64
}

/// `crt::secure::in_place`'s checks over the string at `s` of `size`
/// bytes (as `_strlwr_s`): its length, or the error after the handler.
fn in_place_s(st: State, s: u64, size: u64) -> Result<usize, i32> {
    let len = if s != 0 && size != 0 { bounded(s, size).len() as u64 } else { 0 };
    if let Err(crt::secure::Outcome::Fail { errno: e, clear }) = crt::secure::in_place(s != 0, size, len) {
        if clear {
            ptr::write_u8(s, 0);
        }
        return Err(invalid::fail_in(st, e));
    }
    Ok(len as usize)
}

/// `_mbslwr_s`/`_mbsupr_s`: [`in_place_s`]'s checks, then each single-byte
/// character through the `LC_CTYPE` locale's `tolower` or `toupper`.
fn mb_case_s(st: State, s: u64, size: u64, upper: bool, locale: u64) -> i32 {
    match in_place_s(st, s, size) {
        Ok(len) => {
            mbs::map_case(&mut GuestBytes(s), len, lead_of(st, locale), |b| case_of(st, locale, b, upper));
            0
        }
        Err(e) => e,
    }
}

fn mbslwr_s_in(st: State, s: u64, size: u64, locale: u64) -> i32 {
    mb_case_s(st, s, size, false, locale)
}

fn mbsupr_s_in(st: State, s: u64, size: u64, locale: u64) -> i32 {
    mb_case_s(st, s, size, true, locale)
}

mb_l! {
    /// `errno_t _mbslwr_s(unsigned char *str, size_t numberOfElements)`
    _mbslwr_s, _o__mbslwr_s, _mbslwr_s_l, _o__mbslwr_s_l => mbslwr_s_in(s: Ptr, size: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbsupr_s(unsigned char *str, size_t numberOfElements)`
    _mbsupr_s, _o__mbsupr_s, _mbsupr_s_l, _o__mbsupr_s_l => mbsupr_s_in(s: Ptr, size: Ptr) -> i32
}

/// The fill character of `_mbsset` and friends: `c` when it is a character
/// of the page, else a space with `EINVAL` (Learn "_mbsnbset": "if c is an
/// invalid multibyte character", inferred for the others).
fn fill_char(st: State, c: u32, locale: u64) -> u32 {
    if page_of(st, locale).valid(c) {
        c
    } else {
        errno::set_in(st, EINVAL);
        u32::from(b' ')
    }
}

/// The bytes `_mbsset` (`Count::All`), `_mbsnset` (characters) and
/// `_mbsnbset` (bytes) fill of the `len`-byte string at `s`.
#[derive(Clone, Copy)]
enum Count {
    All,
    Chars(u64),
    Bytes(u64),
}

fn fill_len(st: State, s: u64, len: usize, count: Count, locale: u64) -> usize {
    match count {
        Count::All => len,
        Count::Chars(n) => mbs::nbcnt(ptr::bytes(s, len), n as usize, lead_of(st, locale)),
        Count::Bytes(n) => len.min(n as usize),
    }
}

/// `_mbsset`, `_mbsnset` and `_mbsnbset` (Learn): the string's bytes
/// filled with `c`, a double-byte `c` in pairs and an odd last byte a
/// space; NULL is the invalid parameter, NULL with `EINVAL`.
fn set(st: State, s: u64, c: u32, count: Count, locale: u64) -> u64 {
    if s == 0 {
        return invalid::fail_in(st, 0);
    }
    let c = fill_char(st, c, locale);
    let n = fill_len(st, s, strlen(s), count, locale);
    mbs::fill(&mut GuestBytes(s), n, c);
    s
}

fn mbsset_in(st: State, s: u64, c: u32, locale: u64) -> u64 {
    set(st, s, c, Count::All, locale)
}

fn mbsnset_in(st: State, s: u64, c: u32, count: u64, locale: u64) -> u64 {
    set(st, s, c, Count::Chars(count), locale)
}

/// `_mbsnbset` (Learn): a count of 0 returns the string unchanged.
fn mbsnbset_in(st: State, s: u64, c: u32, count: u64, locale: u64) -> u64 {
    if count == 0 && s != 0 {
        return s;
    }
    set(st, s, c, Count::Bytes(count), locale)
}

mb_l! {
    /// `unsigned char *_mbsset(unsigned char *str, unsigned int c)` (D896)
    _mbsset, _o__mbsset, _mbsset_l, _o__mbsset_l => mbsset_in(s: Ptr, c: u32) -> u64
}

mb_l! {
    /// `unsigned char *_mbsnset(unsigned char *str, unsigned int c, size_t
    /// count)` (D896)
    _mbsnset, _o__mbsnset, _mbsnset_l, _o__mbsnset_l => mbsnset_in(s: Ptr, c: u32, count: Ptr) -> u64
}

mb_l! {
    /// `unsigned char *_mbsnbset(unsigned char *str, unsigned int c, size_t
    /// count)` (D896)
    _mbsnbset, _o__mbsnbset, _mbsnbset_l, _o__mbsnbset_l => mbsnbset_in(s: Ptr, c: u32, count: Ptr) -> u64
}

/// The `_s` fills: [`in_place_s`]'s checks, then the plain fill.
fn set_s(st: State, s: u64, size: u64, c: u32, count: Count, locale: u64) -> i32 {
    match in_place_s(st, s, size) {
        Ok(len) => {
            let c = fill_char(st, c, locale);
            let n = fill_len(st, s, len, count, locale);
            mbs::fill(&mut GuestBytes(s), n, c);
            0
        }
        Err(e) => e,
    }
}

fn mbsset_s_in(st: State, s: u64, size: u64, c: u32, locale: u64) -> i32 {
    set_s(st, s, size, c, Count::All, locale)
}

fn mbsnset_s_in(st: State, s: u64, size: u64, c: u32, count: u64, locale: u64) -> i32 {
    set_s(st, s, size, c, Count::Chars(count), locale)
}

fn mbsnbset_s_in(st: State, s: u64, size: u64, c: u32, count: u64, locale: u64) -> i32 {
    set_s(st, s, size, c, Count::Bytes(count), locale)
}

mb_l! {
    /// `errno_t _mbsset_s(unsigned char *str, size_t size, unsigned int c)`
    /// (D896)
    _mbsset_s, _o__mbsset_s, _mbsset_s_l, _o__mbsset_s_l => mbsset_s_in(s: Ptr, size: Ptr, c: u32) -> i32
}

mb_l! {
    /// `errno_t _mbsnset_s(unsigned char *str, size_t size, unsigned int c,
    /// size_t count)` (D896)
    _mbsnset_s, _o__mbsnset_s, _mbsnset_s_l, _o__mbsnset_s_l => mbsnset_s_in(s: Ptr, size: Ptr, c: u32, count: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbsnbset_s(unsigned char *str, size_t size, unsigned int c,
    /// size_t count)` (D896)
    _mbsnbset_s, _o__mbsnbset_s, _mbsnbset_s_l, _o__mbsnbset_s_l => mbsnbset_s_in(s: Ptr, size: Ptr, c: u32, count: Ptr) -> i32
}

// ------------------------------------------------- copies and concatenation

/// The byte count of the first `count` characters of `src` (`chars`), or
/// of its whole characters within `count` bytes; `_TRUNCATE` and NULL as
/// they are.
fn byte_count(st: State, src: u64, count: u64, chars: bool, locale: u64) -> u64 {
    if src == 0 || count == crt::secure::TRUNCATE {
        return count;
    }
    let lead = lead_of(st, locale);
    if chars {
        return mbs::nbcnt(cstr(src), count as usize, lead) as u64;
    }
    // A lead byte the count would split is left out; otherwise the count
    // stands, as `strncpy_s` reads it.
    let within = bounded(src, count);
    let whole = mbs::whole(within, lead);
    if whole < within.len() { whole as u64 } else { count }
}

/// `_mbscpy_s` (Learn): `strcpy_s` in bytes.
fn mbscpy_s_in(st: State, dst: u64, size: u64, src: u64, _locale: u64) -> i32 {
    crate::secure::copy_s(st, dst, size, src, 1)
}

/// `_mbscat_s` (Learn): `strcat_s` in bytes.
fn mbscat_s_in(st: State, dst: u64, size: u64, src: u64, _locale: u64) -> i32 {
    crate::secure::concat_s(st, dst, size, src, 1)
}

/// `_mbsnbcpy_s` (Learn): `strncpy_s` over the whole characters within
/// `count` bytes.
fn mbsnbcpy_s_in(st: State, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    crate::secure::ncopy_s(st, dst, size, src, byte_count(st, src, count, false, locale), 1)
}

/// `_mbsncpy_s` (Learn): `strncpy_s` over the first `count` characters.
fn mbsncpy_s_in(st: State, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    crate::secure::ncopy_s(st, dst, size, src, byte_count(st, src, count, true, locale), 1)
}

/// `_mbsncat_s` (Learn): `strncat_s` over the first `count` characters.
fn mbsncat_s_in(st: State, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    crate::secure::nconcat_s(st, dst, size, src, byte_count(st, src, count, true, locale), 1)
}

/// The offset `_mbsnbcat` appends at in `dst`: its end, or a lone lead
/// byte before its terminator, which the first byte of `src` overwrites
/// (Learn).
fn append_at(dst: &[u8], lead: impl Fn(u8) -> bool + Copy) -> usize {
    mbs::whole(dst, lead)
}

/// `_mbsnbcat_s` (Learn): `strncat_s` over the whole characters within
/// `count` bytes, a lone lead byte at the end of `dst` overwritten.
fn mbsnbcat_s_in(st: State, dst: u64, size: u64, src: u64, count: u64, locale: u64) -> i32 {
    if dst != 0 && src != 0 && size != 0 {
        let d = bounded(dst, size);
        let at = append_at(d, lead_of(st, locale));
        if at < d.len() {
            GuestPtr::<u8>::new(dst).add(at).write(0);
        }
    }
    crate::secure::nconcat_s(st, dst, size, src, byte_count(st, src, count, false, locale), 1)
}

mb_l! {
    /// `errno_t _mbscpy_s(unsigned char *dest, size_t size, const unsigned
    /// char *src)` (D896)
    _mbscpy_s, _o__mbscpy_s, _mbscpy_s_l, _o__mbscpy_s_l => mbscpy_s_in(dst: Ptr, size: Ptr, src: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbscat_s(unsigned char *dest, size_t size, const unsigned
    /// char *src)` (D896)
    _mbscat_s, _o__mbscat_s, _mbscat_s_l, _o__mbscat_s_l => mbscat_s_in(dst: Ptr, size: Ptr, src: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbsnbcpy_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsnbcpy_s, _o__mbsnbcpy_s, _mbsnbcpy_s_l, _o__mbsnbcpy_s_l => mbsnbcpy_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbsncpy_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsncpy_s, _o__mbsncpy_s, _mbsncpy_s_l, _o__mbsncpy_s_l => mbsncpy_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbsncat_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsncat_s, _o__mbsncat_s, _mbsncat_s_l, _o__mbsncat_s_l => mbsncat_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

mb_l! {
    /// `errno_t _mbsnbcat_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsnbcat_s, _o__mbsnbcat_s, _mbsnbcat_s_l, _o__mbsnbcat_s_l => mbsnbcat_s_in(dst: Ptr, size: Ptr, src: Ptr, count: Ptr) -> i32
}

/// `_mbsncpy` (Learn "strncpy, ..., _mbsncpy"): the first `count`
/// characters of `src`, then one NUL byte for each character `src` lacks
/// (inferred: Learn pads "up to length count"); not terminated when `src`
/// has `count` characters. NULL is the invalid parameter, NULL with
/// `EINVAL`.
fn mbsncpy_in(st: State, dst: u64, src: u64, count: u64, locale: u64) -> u64 {
    if dst == 0 || src == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let s = cstr(src);
    let n = mbs::nbcnt(s, count as usize, lead);
    let chars = mbs::char_count(&s[..n], lead) as u64;
    ptr::copy(dst, src, n as u64);
    let pad = count - chars;
    for i in 0..pad {
        GuestPtr::<u8>::new(dst).add(n + i as usize).write(0);
    }
    dst
}

mb_l! {
    /// `unsigned char *_mbsncpy(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D896)
    _mbsncpy, _o__mbsncpy, _mbsncpy_l, _o__mbsncpy_l => mbsncpy_in(dst: Ptr, src: Ptr, count: Ptr) -> u64
}

/// `_mbsncat` (Learn "strncat, ..., _mbsncat"): the first `count`
/// characters of `src` after `dst`, terminated. NULL is the invalid
/// parameter, NULL with `EINVAL`.
fn mbsncat_in(st: State, dst: u64, src: u64, count: u64, locale: u64) -> u64 {
    if dst == 0 || src == 0 {
        return invalid::fail_in(st, 0);
    }
    let n = mbs::nbcnt(cstr(src), count as usize, lead_of(st, locale)) as u64;
    let at = dst + strlen(dst) as u64;
    ptr::copy(at, src, n);
    GuestPtr::<u8>::new(at).add(n as usize).write(0);
    dst
}

mb_l! {
    /// `unsigned char *_mbsncat(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D896)
    _mbsncat, _o__mbsncat, _mbsncat_l, _o__mbsncat_l => mbsncat_in(dst: Ptr, src: Ptr, count: Ptr) -> u64
}

/// `_mbsnbcat` (Learn): the whole characters within the first `count`
/// bytes of `src` after `dst`, terminated; a lone lead byte at the end of
/// `dst` is overwritten. NULL is the invalid parameter, NULL with
/// `EINVAL`.
fn mbsnbcat_in(st: State, dst: u64, src: u64, count: u64, locale: u64) -> u64 {
    if dst == 0 || src == 0 {
        return invalid::fail_in(st, 0);
    }
    let lead = lead_of(st, locale);
    let n = mbs::whole(bounded(src, count), lead) as u64;
    let at = dst + append_at(cstr(dst), lead) as u64;
    ptr::copy(at, src, n);
    GuestPtr::<u8>::new(at).add(n as usize).write(0);
    dst
}

mb_l! {
    /// `unsigned char *_mbsnbcat(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D896)
    _mbsnbcat, _o__mbsnbcat, _mbsnbcat_l, _o__mbsnbcat_l => mbsnbcat_in(dst: Ptr, src: Ptr, count: Ptr) -> u64
}

// ------------------------------------------------------------------ tokens

/// `_mbstok`'s scan from `s`, or the position saved at `ctx` (Learn
/// "strtok, ..., _mbstok"): delimiters are characters of `delim`; the
/// delimiter after the token, one or two bytes, becomes NULs.
fn tok(st: State, s: u64, delim: u64, ctx: u64, locale: u64) -> u64 {
    let p = if s != 0 { s } else { ptr::read_ptr(ctx) };
    if p == 0 {
        return 0;
    }
    let bytes = cstr(p);
    let Some((start, end, next)) = mbs::token(bytes, cstr(delim), lead_of(st, locale)) else {
        ptr::write_ptr(ctx, 0);
        return 0;
    };
    for i in end..next {
        GuestPtr::<u8>::new(p).add(i).write(0);
    }
    ptr::write_ptr(ctx, p + next as u64);
    p + start as u64
}

/// `_mbstok` (Learn): the position kept per thread and per CRT state, apart
/// from `strtok`'s (D896); a NULL `delim` is the invalid parameter, NULL
/// with `EINVAL`.
fn mbstok_in(st: State, s: u64, delim: u64, locale: u64) -> u64 {
    if delim == 0 {
        return invalid::fail_in(st, 0);
    }
    tok(st, s, delim, st.mbstok().addr(), locale)
}

mb_l! {
    /// `unsigned char *_mbstok(unsigned char *str, const unsigned char
    /// *strDelimit)` (D896)
    _mbstok, _o__mbstok, _mbstok_l, _o__mbstok_l => mbstok_in(s: Ptr, delim: Ptr) -> u64
}

/// `_mbstok_s` (Learn "strtok_s, ..., _mbstok_s"): the position at
/// `*context`; a NULL `delim` or `context`, or a NULL `str` with a NULL
/// `*context`, is the invalid parameter, NULL with `EINVAL`.
fn mbstok_s_in(st: State, s: u64, delim: u64, context: u64, locale: u64) -> u64 {
    if delim == 0 || context == 0 || (s == 0 && ptr::read_ptr(context) == 0) {
        return invalid::fail_in(st, 0);
    }
    tok(st, s, delim, context, locale)
}

mb_l! {
    /// `unsigned char *_mbstok_s(unsigned char *str, const unsigned char
    /// *strDelimit, unsigned char **context)` (D896)
    _mbstok_s, _o__mbstok_s, _mbstok_s_l, _o__mbstok_s_l => mbstok_s_in(s: Ptr, delim: Ptr, context: Ptr) -> u64
}
