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

use core::sync::atomic::AtomicU8;

use crt_text::locale::LocalePtr;
use guest_common::ptr::GuestPtr;

// The cores this DLL shares with msvcrt.dll (D1322).
pub(crate) use crt_text::mbcs::*;

use crate::errno::State;

/// A plain export, its OS-mode twin, its `_l` form and the `_l` form's
/// twin over one core `core(state, args..., locale)`: the plain names pass a
/// NULL locale (the state's own page and locale), the `_l` names theirs.
macro_rules! mb_l {
    ($(#[$m:meta])* $name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident($($a:ident: $t:tt $(<$g:ty>)?),* $(,)?) $(-> $r:ty)?) => {
        $(#[$m])*
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t $(<$g>)?),*) $(-> $r)? {
            $core(State::App $(, crt_text::arg!($t $(<$g>)?, $a))*, GuestPtr::null())
        }

        #[doc = concat!("`", stringify!($name), "`'s OS-mode twin: the OS CRT state's page and locale (D154, D896).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name($($a: $t $(<$g>)?),*) $(-> $r)? {
            $core(State::Os $(, crt_text::arg!($t $(<$g>)?, $a))*, GuestPtr::null())
        }

        #[doc = concat!("`", stringify!($name), "` in a `_locale_t`'s code page and locale, the calling state's for NULL (D895, D896).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name_l($($a: $t $(<$g>)?,)* locale: LocalePtr) $(-> $r)? {
            $core(State::App $(, crt_text::arg!($t $(<$g>)?, $a))*, locale)
        }

        #[doc = concat!("`", stringify!($name_l), "`'s OS-mode twin: the passed locale, else the OS state's (D896).")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $o_name_l($($a: $t $(<$g>)?,)* locale: LocalePtr) $(-> $r)? {
            $core(State::Os $(, crt_text::arg!($t $(<$g>)?, $a))*, locale)
        }
    };
}

// ------------------------------------------------------------- the code page

// ----------------------------------------------- `_mbctype` and `_mbcasemap`

/// `_mbcasemap`, the application state's case map (D896): for each byte
/// with `_SBUP` or `_SBLOW`, the byte of its other case; 0 for the others
/// (inferred). `__p__mbcasemap` returns it.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _mbcasemap: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

/// The OS state's case map, `_o___p__mbcasemap`'s.
static OS_MBCASEMAP: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

/// `__p__mbctype`'s tables, one per CRT state (D896).
pub static MBCTYPE: [[AtomicU8; 257]; 2] = [const { [const { AtomicU8::new(0) }; 257] }; 2];

pub fn casemap(st: State) -> &'static [AtomicU8; 256] {
    if st == State::Os { &OS_MBCASEMAP } else { &_mbcasemap }
}

/// Called from `DLL_PROCESS_ATTACH`: both states' tables for page 0.
pub fn init() {
    for st in [State::App, State::Os] {
        crate::locale::start_mbcp(st);
        refresh(st);
    }
}

twin! {
    /// `unsigned char *__p__mbctype(void)` (D896): the state's `_mbctype`
    /// table, 257 bytes from EOF (inferred layout: `mbctype.h` indexes it
    /// `(_mbctype + 1)[c]`), following the state's `_setmbcp`.
    __p__mbctype, _o___p__mbctype => p_mbctype_in() -> GuestPtr<u8>
}

twin! {
    /// `unsigned char *__p__mbcasemap(void)` (D896): the state's case map,
    /// 256 bytes indexed by byte (inferred).
    __p__mbcasemap, _o___p__mbcasemap => p_mbcasemap_in() -> GuestPtr<u8>
}

// ------------------------------------------------------- byte classification

macro_rules! mbb {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident;)*) => {$(
        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(unsigned int c)` (D896)")]
            $name, $o_name, $name_l, $o_name_l => $core(c: u32) -> i32
        }
    )*};
}

mbb! {
    _ismbbalnum, _o__ismbbalnum, _ismbbalnum_l, _o__ismbbalnum_l => ismbbalnum_in;
    _ismbbalpha, _o__ismbbalpha, _ismbbalpha_l, _o__ismbbalpha_l => ismbbalpha_in;
    _ismbbblank, _o__ismbbblank, _ismbbblank_l, _o__ismbbblank_l => ismbbblank_in;
    _ismbbgraph, _o__ismbbgraph, _ismbbgraph_l, _o__ismbbgraph_l => ismbbgraph_in;
    _ismbbprint, _o__ismbbprint, _ismbbprint_l, _o__ismbbprint_l => ismbbprint_in;
    _ismbbpunct, _o__ismbbpunct, _ismbbpunct_l, _o__ismbbpunct_l => ismbbpunct_in;
    _ismbbkalnum, _o__ismbbkalnum, _ismbbkalnum_l, _o__ismbbkalnum_l => ismbbkalnum_in;
    _ismbbkana, _o__ismbbkana, _ismbbkana_l, _o__ismbbkana_l => ismbbkana_in;
    _ismbbkprint, _o__ismbbkprint, _ismbbkprint_l, _o__ismbbkprint_l => ismbbkprint_in;
    _ismbbkpunct, _o__ismbbkpunct, _ismbbkpunct_l, _o__ismbbkpunct_l => ismbbkpunct_in;
    _ismbbtrail, _o__ismbbtrail, _ismbbtrail_l, _o__ismbbtrail_l => ismbbtrail_in;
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
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident;)*) => {$(
        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(unsigned int c)` (D896, D897)")]
            $name, $o_name, $name_l, $o_name_l => $core(c: u32) -> i32
        }
    )*};
}

mbc_class! {
    _ismbcalnum, _o__ismbcalnum, _ismbcalnum_l, _o__ismbcalnum_l => ismbcalnum_in;
    _ismbcalpha, _o__ismbcalpha, _ismbcalpha_l, _o__ismbcalpha_l => ismbcalpha_in;
    _ismbcgraph, _o__ismbcgraph, _ismbcgraph_l, _o__ismbcgraph_l => ismbcgraph_in;
    _ismbcprint, _o__ismbcprint, _ismbcprint_l, _o__ismbcprint_l => ismbcprint_in;
    _ismbcpunct, _o__ismbcpunct, _ismbcpunct_l, _o__ismbcpunct_l => ismbcpunct_in;
    _ismbcblank, _o__ismbcblank, _ismbcblank_l, _o__ismbcblank_l => ismbcblank_in;
    _ismbcdigit, _o__ismbcdigit, _ismbcdigit_l, _o__ismbcdigit_l => ismbcdigit_in;
    _ismbclower, _o__ismbclower, _ismbclower_l, _o__ismbclower_l => ismbclower_in;
    _ismbcupper, _o__ismbcupper, _ismbcupper_l, _o__ismbcupper_l => ismbcupper_in;
    _ismbcspace, _o__ismbcspace, _ismbcspace_l, _o__ismbcspace_l => ismbcspace_in;
}

mb_l! {
    /// `int _ismbclegal(unsigned int c)` (D896)
    _ismbclegal, _o__ismbclegal, _ismbclegal_l, _o__ismbclegal_l => ismbclegal_in(c: u32) -> i32
}

macro_rules! mbc_range {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident;)*) => {$(
        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(unsigned int c)` (D896): a range of code page 932.")]
            $name, $o_name, $name_l, $o_name_l => $core(c: u32) -> i32
        }
    )*};
}

mbc_range! {
    _ismbchira, _o__ismbchira, _ismbchira_l, _o__ismbchira_l => ismbchira_in;
    _ismbckata, _o__ismbckata, _ismbckata_l, _o__ismbckata_l => ismbckata_in;
    _ismbcsymbol, _o__ismbcsymbol, _ismbcsymbol_l, _o__ismbcsymbol_l => ismbcsymbol_in;
    _ismbcl0, _o__ismbcl0, _ismbcl0_l, _o__ismbcl0_l => ismbcl0_in;
    _ismbcl1, _o__ismbcl1, _ismbcl1_l, _o__ismbcl1_l => ismbcl1_in;
    _ismbcl2, _o__ismbcl2, _ismbcl2_l, _o__ismbcl2_l => ismbcl2_in;
}

mb_l! {
    /// `int _ismbslead(const unsigned char *str, const unsigned char
    /// *current)` (D896)
    _ismbslead, _o__ismbslead, _ismbslead_l, _o__ismbslead_l => ismbslead_in(s: GuestPtr<u8>, current: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `int _ismbstrail(const unsigned char *str, const unsigned char
    /// *current)` (D896)
    _ismbstrail, _o__ismbstrail, _ismbstrail_l, _o__ismbstrail_l => ismbstrail_in(s: GuestPtr<u8>, current: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `int _mbbtype(unsigned char c, int type)` (D896)
    _mbbtype, _o__mbbtype, _mbbtype_l, _o__mbbtype_l => mbbtype_in(c: u8, ty: i32) -> i32
}

mb_l! {
    /// `int _mbsbtype(const unsigned char *mbstr, size_t count)` (D896)
    _mbsbtype, _o__mbsbtype, _mbsbtype_l, _o__mbsbtype_l => mbsbtype_in(s: GuestPtr<u8>, count: usize) -> i32
}

// ------------------------------------------------------ character functions

mb_l! {
    /// `size_t _mbclen(const unsigned char *c)` (D896)
    _mbclen, _o__mbclen, _mbclen_l, _o__mbclen_l => mbclen_in(c: GuestPtr<u8>) -> usize
}

mb_l! {
    /// `void _mbccpy(unsigned char *dest, const unsigned char *src)` (D896)
    _mbccpy, _o__mbccpy, _mbccpy_l, _o__mbccpy_l => mbccpy_in(dst: GuestPtr<u8>, src: GuestPtr<u8>)
}

mb_l! {
    /// `errno_t _mbccpy_s(unsigned char *dest, size_t buffSizeInBytes, int
    /// *pCopied, const unsigned char *src)` (D896)
    _mbccpy_s, _o__mbccpy_s, _mbccpy_s_l, _o__mbccpy_s_l => mbccpy_s_in(dst: GuestPtr<u8>, size: usize, copied: GuestPtr<i32>, src: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `unsigned int _mbcjistojms(unsigned int c)` (D896)
    _mbcjistojms, _o__mbcjistojms, _mbcjistojms_l, _o__mbcjistojms_l => mbcjistojms_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbcjmstojis(unsigned int c)` (D896)
    _mbcjmstojis, _o__mbcjmstojis, _mbcjmstojis_l, _o__mbcjmstojis_l => mbcjmstojis_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbctohira(unsigned int c)` (D896)
    _mbctohira, _o__mbctohira, _mbctohira_l, _o__mbctohira_l => mbctohira_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbctokata(unsigned int c)` (D896)
    _mbctokata, _o__mbctokata, _mbctokata_l, _o__mbctokata_l => mbctokata_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbbtombc(unsigned int c)` (D897)
    _mbbtombc, _o__mbbtombc, _mbbtombc_l, _o__mbbtombc_l => mbbtombc_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbctombb(unsigned int c)` (D897)
    _mbctombb, _o__mbctombb, _mbctombb_l, _o__mbctombb_l => mbctombb_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbctolower(unsigned int c)` (D896)
    _mbctolower, _o__mbctolower, _mbctolower_l, _o__mbctolower_l => mbctolower_in(c: u32) -> u32
}

mb_l! {
    /// `unsigned int _mbctoupper(unsigned int c)` (D896)
    _mbctoupper, _o__mbctoupper, _mbctoupper_l, _o__mbctoupper_l => mbctoupper_in(c: u32) -> u32
}

twin! {
    /// `int isleadbyte(int c)`
    isleadbyte, _o_isleadbyte => isleadbyte_in(c: i32) -> i32
}

// ============================================================ the strings

mb_l! {
    /// `unsigned char *_mbschr(const unsigned char *str, unsigned int c)`
    _mbschr, _o__mbschr, _mbschr_l, _o__mbschr_l => mbschr_in(s: GuestPtr<u8>, c: u32) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsnbcpy(unsigned char *dest, const unsigned char
    /// *src, size_t count)`
    _mbsnbcpy, _o__mbsnbcpy, _mbsnbcpy_l, _o__mbsnbcpy_l => mbsnbcpy_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>
}

mb_l! {
    /// `size_t _mbsspn(const unsigned char *str, const unsigned char
    /// *strCharSet)`
    _mbsspn, _o__mbsspn, _mbsspn_l, _o__mbsspn_l => mbsspn_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> usize
}

mb_l! {
    /// `unsigned char *_mbsspnp(const unsigned char *str, const unsigned
    /// char *charset)` (D896)
    _mbsspnp, _o__mbsspnp, _mbsspnp_l, _o__mbsspnp_l => mbsspnp_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `size_t _mbscspn(const unsigned char *str, const unsigned char
    /// *strCharSet)`
    _mbscspn, _o__mbscspn, _mbscspn_l, _o__mbscspn_l => mbscspn_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> usize
}

mb_l! {
    /// `unsigned char *_mbspbrk(const unsigned char *str, const unsigned
    /// char *strCharSet)`
    _mbspbrk, _o__mbspbrk, _mbspbrk_l, _o__mbspbrk_l => mbspbrk_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsrchr(const unsigned char *str, unsigned int c)`
    _mbsrchr, _o__mbsrchr, _mbsrchr_l, _o__mbsrchr_l => mbsrchr_in(s: GuestPtr<u8>, c: u32) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsstr(const unsigned char *str, const unsigned char
    /// *strSearch)`
    _mbsstr, _o__mbsstr, _mbsstr_l, _o__mbsstr_l => mbsstr_in(s: GuestPtr<u8>, sub: GuestPtr<u8>) -> GuestPtr<u8>
}

// ---------------------------------------------------------------- compares

mb_l! {
    /// `int _mbscmp(const unsigned char *string1, const unsigned char
    /// *string2)`
    _mbscmp, _o__mbscmp, _mbscmp_l, _o__mbscmp_l => mbscmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `int _mbsicmp(const unsigned char *string1, const unsigned char
    /// *string2)`
    _mbsicmp, _o__mbsicmp, _mbsicmp_l, _o__mbsicmp_l => mbsicmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `int _mbscoll(const unsigned char *string1, const unsigned char
    /// *string2)`: `strcoll`'s order.
    _mbscoll, _o__mbscoll, _mbscoll_l, _o__mbscoll_l => mbscoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `int _mbsicoll(const unsigned char *string1, const unsigned char
    /// *string2)`: `_stricoll`'s order.
    _mbsicoll, _o__mbsicoll, _mbsicoll_l, _o__mbsicoll_l => mbsicoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32
}

macro_rules! ncompares {
    ($($name:ident, $o_name:ident, $name_l:ident, $o_name_l:ident => $core:ident;)*) => {$(
        mb_l! {
            #[doc = concat!("`int ", stringify!($name), "(const unsigned char *string1, const unsigned char *string2, size_t count)` (D896)")]
            $name, $o_name, $name_l, $o_name_l => $core(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32
        }
    )*};
}

ncompares! {
    _mbsnbcmp, _o__mbsnbcmp, _mbsnbcmp_l, _o__mbsnbcmp_l => mbsnbcmp_in;
    _mbsnbicmp, _o__mbsnbicmp, _mbsnbicmp_l, _o__mbsnbicmp_l => mbsnbicmp_in;
    _mbsncmp, _o__mbsncmp, _mbsncmp_l, _o__mbsncmp_l => mbsncmp_in;
    _mbsnicmp, _o__mbsnicmp, _mbsnicmp_l, _o__mbsnicmp_l => mbsnicmp_in;
    _mbsnbcoll, _o__mbsnbcoll, _mbsnbcoll_l, _o__mbsnbcoll_l => mbsnbcoll_in;
    _mbsnbicoll, _o__mbsnbicoll, _mbsnbicoll_l, _o__mbsnbicoll_l => mbsnbicoll_in;
    _mbsncoll, _o__mbsncoll, _mbsncoll_l, _o__mbsncoll_l => mbsncoll_in;
    _mbsnicoll, _o__mbsnicoll, _mbsnicoll_l, _o__mbsnicoll_l => mbsnicoll_in;
}

// ---------------------------------------------------- lengths and stepping

mb_l! {
    /// `size_t _mbslen(const unsigned char *str)` (D896)
    _mbslen, _o__mbslen, _mbslen_l, _o__mbslen_l => mbslen_in(s: GuestPtr<u8>) -> usize
}

mb_l! {
    /// `size_t _mbsnlen(const unsigned char *str, size_t numberOfElements)`
    /// (D896)
    _mbsnlen, _o__mbsnlen, _mbsnlen_l, _o__mbsnlen_l => mbsnlen_in(s: GuestPtr<u8>, max: usize) -> usize
}

mb_l! {
    /// `unsigned char *_mbsinc(const unsigned char *current)`
    _mbsinc, _o__mbsinc, _mbsinc_l, _o__mbsinc_l => mbsinc_in(s: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsninc(const unsigned char *str, size_t count)`
    /// (D896)
    _mbsninc, _o__mbsninc, _mbsninc_l, _o__mbsninc_l => mbsninc_in(s: GuestPtr<u8>, count: usize) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsdec(const unsigned char *start, const unsigned
    /// char *current)` (D896)
    _mbsdec, _o__mbsdec, _mbsdec_l, _o__mbsdec_l => mbsdec_in(start: GuestPtr<u8>, current: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned int _mbsnextc(const unsigned char *str)` (D896)
    _mbsnextc, _o__mbsnextc, _mbsnextc_l, _o__mbsnextc_l => mbsnextc_in(s: GuestPtr<u8>) -> u32
}

mb_l! {
    /// `size_t _mbsnbcnt(const unsigned char *str, size_t number)` (D896)
    _mbsnbcnt, _o__mbsnbcnt, _mbsnbcnt_l, _o__mbsnbcnt_l => mbsnbcnt_in(s: GuestPtr<u8>, count: usize) -> usize
}

mb_l! {
    /// `size_t _mbsnccnt(const unsigned char *str, size_t number)` (D896)
    _mbsnccnt, _o__mbsnccnt, _mbsnccnt_l, _o__mbsnccnt_l => mbsnccnt_in(s: GuestPtr<u8>, count: usize) -> usize
}

// ----------------------------------------------------------- in place

mb_l! {
    /// `unsigned char *_mbsrev(unsigned char *str)`
    _mbsrev, _o__mbsrev, _mbsrev_l, _o__mbsrev_l => mbsrev_in(s: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbslwr(unsigned char *str)` (D896)
    _mbslwr, _o__mbslwr, _mbslwr_l, _o__mbslwr_l => mbslwr_in(s: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsupr(unsigned char *str)` (D896)
    _mbsupr, _o__mbsupr, _mbsupr_l, _o__mbsupr_l => mbsupr_in(s: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `errno_t _mbslwr_s(unsigned char *str, size_t numberOfElements)`
    _mbslwr_s, _o__mbslwr_s, _mbslwr_s_l, _o__mbslwr_s_l => mbslwr_s_in(s: GuestPtr<u8>, size: usize) -> i32
}

mb_l! {
    /// `errno_t _mbsupr_s(unsigned char *str, size_t numberOfElements)`
    _mbsupr_s, _o__mbsupr_s, _mbsupr_s_l, _o__mbsupr_s_l => mbsupr_s_in(s: GuestPtr<u8>, size: usize) -> i32
}

mb_l! {
    /// `unsigned char *_mbsset(unsigned char *str, unsigned int c)` (D896)
    _mbsset, _o__mbsset, _mbsset_l, _o__mbsset_l => mbsset_in(s: GuestPtr<u8>, c: u32) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsnset(unsigned char *str, unsigned int c, size_t
    /// count)` (D896)
    _mbsnset, _o__mbsnset, _mbsnset_l, _o__mbsnset_l => mbsnset_in(s: GuestPtr<u8>, c: u32, count: usize) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsnbset(unsigned char *str, unsigned int c, size_t
    /// count)` (D896)
    _mbsnbset, _o__mbsnbset, _mbsnbset_l, _o__mbsnbset_l => mbsnbset_in(s: GuestPtr<u8>, c: u32, count: usize) -> GuestPtr<u8>
}

mb_l! {
    /// `errno_t _mbsset_s(unsigned char *str, size_t size, unsigned int c)`
    /// (D896)
    _mbsset_s, _o__mbsset_s, _mbsset_s_l, _o__mbsset_s_l => mbsset_s_in(s: GuestPtr<u8>, size: usize, c: u32) -> i32
}

mb_l! {
    /// `errno_t _mbsnset_s(unsigned char *str, size_t size, unsigned int c,
    /// size_t count)` (D896)
    _mbsnset_s, _o__mbsnset_s, _mbsnset_s_l, _o__mbsnset_s_l => mbsnset_s_in(s: GuestPtr<u8>, size: usize, c: u32, count: usize) -> i32
}

mb_l! {
    /// `errno_t _mbsnbset_s(unsigned char *str, size_t size, unsigned int c,
    /// size_t count)` (D896)
    _mbsnbset_s, _o__mbsnbset_s, _mbsnbset_s_l, _o__mbsnbset_s_l => mbsnbset_s_in(s: GuestPtr<u8>, size: usize, c: u32, count: usize) -> i32
}

// ------------------------------------------------- copies and concatenation

mb_l! {
    /// `errno_t _mbscpy_s(unsigned char *dest, size_t size, const unsigned
    /// char *src)` (D896)
    _mbscpy_s, _o__mbscpy_s, _mbscpy_s_l, _o__mbscpy_s_l => mbscpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `errno_t _mbscat_s(unsigned char *dest, size_t size, const unsigned
    /// char *src)` (D896)
    _mbscat_s, _o__mbscat_s, _mbscat_s_l, _o__mbscat_s_l => mbscat_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32
}

mb_l! {
    /// `errno_t _mbsnbcpy_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsnbcpy_s, _o__mbsnbcpy_s, _mbsnbcpy_s_l, _o__mbsnbcpy_s_l => mbsnbcpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

mb_l! {
    /// `errno_t _mbsncpy_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsncpy_s, _o__mbsncpy_s, _mbsncpy_s_l, _o__mbsncpy_s_l => mbsncpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

mb_l! {
    /// `errno_t _mbsncat_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsncat_s, _o__mbsncat_s, _mbsncat_s_l, _o__mbsncat_s_l => mbsncat_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

mb_l! {
    /// `errno_t _mbsnbcat_s(unsigned char *dest, size_t size, const unsigned
    /// char *src, size_t count)` (D896)
    _mbsnbcat_s, _o__mbsnbcat_s, _mbsnbcat_s_l, _o__mbsnbcat_s_l => mbsnbcat_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32
}

mb_l! {
    /// `unsigned char *_mbsncpy(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D896)
    _mbsncpy, _o__mbsncpy, _mbsncpy_l, _o__mbsncpy_l => mbsncpy_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsncat(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D896)
    _mbsncat, _o__mbsncat, _mbsncat_l, _o__mbsncat_l => mbsncat_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbsnbcat(unsigned char *dest, const unsigned char
    /// *src, size_t count)` (D896)
    _mbsnbcat, _o__mbsnbcat, _mbsnbcat_l, _o__mbsnbcat_l => mbsnbcat_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>
}

// ------------------------------------------------------------------ tokens

mb_l! {
    /// `unsigned char *_mbstok(unsigned char *str, const unsigned char
    /// *strDelimit)` (D896)
    _mbstok, _o__mbstok, _mbstok_l, _o__mbstok_l => mbstok_in(s: GuestPtr<u8>, delim: GuestPtr<u8>) -> GuestPtr<u8>
}

mb_l! {
    /// `unsigned char *_mbstok_s(unsigned char *str, const unsigned char
    /// *strDelimit, unsigned char **context)` (D896)
    _mbstok_s, _o__mbstok_s, _mbstok_s_l, _o__mbstok_s_l => mbstok_s_in(s: GuestPtr<u8>, delim: GuestPtr<u8>, context: GuestPtr<GuestPtr<u8>>) -> GuestPtr<u8>
}
