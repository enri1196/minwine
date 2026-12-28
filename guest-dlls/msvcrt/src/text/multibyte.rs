//! The multibyte-code-page functions and the conversions between multibyte
//! and wide text (D1322): `crt_text::mbcs` and `crt_text::locale` for msvcrt.
//!
//! A plain `_ismbb*`, `_ismbc*`, `_mbb*`, `_mbc*` or `_mbs*` function reads
//! msvcrt's multibyte code page, its `_l` form that of the `_locale_t`. The
//! page is `_setmbcp`'s (D1329). It starts as the system's ANSI code page, 1252
//! here (D107), a single-byte one, as Learn has it.
//!
//! `_mbscat`, `_mbscpy` and `_mbsdup` read no code page (Learn): they are
//! `strcat`, `strcpy` and `_strdup`, by `exports.def` aliases.

use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use crt::abi::MbState;
use crt_text::locale::*;
use crt_text::mbcs::*;
use guest_common::ptr::GuestPtr;

use super::Vc;
use crate::errno::{self, EINVAL};
use crate::imports::{GetACP, GetOEMCP};

/// `unsigned char _mbctype[257]`: entry 0 for EOF, entry `b + 1` byte `b`'s
/// bits.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _mbctype: [AtomicU8; 257] = [const { AtomicU8::new(0) }; 257];

/// `unsigned char _mbcasemap[256]`: each byte's other case, 0 for none.
#[allow(non_upper_case_globals)]
#[unsafe(no_mangle)]
pub static _mbcasemap: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

/// `_setmbcp`'s page, 0 for `_MB_CP_SBCS`.
static MBCP: AtomicU32 = AtomicU32::new(0);

/// Called from `DLL_PROCESS_ATTACH`: the first page and its two tables.
pub fn init() {
    MBCP.store(GetACP(), Ordering::Release);
    refresh(Vc);
}

/// The multibyte code page.
pub fn page() -> u32 {
    MBCP.load(Ordering::Acquire)
}

/// `_MB_CP_SBCS`, `_MB_CP_OEM`, `_MB_CP_ANSI`, `_MB_CP_LOCALE`.
const MB_CP_SBCS: i32 = 0;
const MB_CP_OEM: i32 = -2;
const MB_CP_ANSI: i32 = -3;
const MB_CP_LOCALE: i32 = -4;

/// `int _setmbcp(int codepage)` (Learn): one of the constants, or a page whose
/// lead bytes minwine has, as ucrtbase's, or 28591; 0. Any other, UTF-8 too, is
/// -1 with `EINVAL`, the page as it was (native run 51923981536).
#[unsafe(no_mangle)]
pub extern "C" fn _setmbcp(codepage: i32) -> i32 {
    let page = match codepage {
        MB_CP_SBCS => 0,
        MB_CP_OEM => GetOEMCP(),
        MB_CP_ANSI => GetACP(),
        MB_CP_LOCALE => crate::locale::state().get(2).codepage(),
        28591 => 28591,
        cp if cp > 3 && cp != 65001 && crt::classification::dbcs_lead_byte(cp as u32, 0).is_some() => cp as u32,
        _ => {
            errno::set(EINVAL);
            return -1;
        }
    };
    MBCP.store(page, Ordering::Release);
    refresh(Vc);
    0
}

/// `int _getmbcp(void)` (Learn): the page, or 0 for a single-byte one, which
/// is one without lead bytes.
#[unsafe(no_mangle)]
pub extern "C" fn _getmbcp() -> i32 {
    let cp = page();
    if (0x80..=0xff).any(|b| crt::classification::mbb_lead(cp, b)) { cp as i32 } else { 0 }
}

/// A function and its `_l` form over one core whose last argument is the
/// `_locale_t`: the plain function passes NULL.
macro_rules! mb {
    ($($name:ident, $name_l:ident => $core:ident($($a:ident: $t:tt $(<$g:ty>)?),*) $(-> $r:ty)?;)*) => {$(
        #[doc = concat!("`", stringify!($name), "`")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name($($a: $t $(<$g>)?),*) $(-> $r)? {
            $core(Vc $(, crt_text::arg!($t $(<$g>)?, $a))*, GuestPtr::null())
        }

        #[doc = concat!("`", stringify!($name_l), "`: `", stringify!($name), "` in a `_locale_t`'s code page and locale.")]
        #[unsafe(no_mangle)]
        pub extern "C" fn $name_l($($a: $t $(<$g>)?,)* locale: LocalePtr) $(-> $r)? {
            $core(Vc $(, crt_text::arg!($t $(<$g>)?, $a))*, locale)
        }
    )*};
}

mb! {
    _ismbbalnum, _ismbbalnum_l => ismbbalnum_in(c: u32) -> i32;
    _ismbbalpha, _ismbbalpha_l => ismbbalpha_in(c: u32) -> i32;
    _ismbbgraph, _ismbbgraph_l => ismbbgraph_in(c: u32) -> i32;
    _ismbbkalnum, _ismbbkalnum_l => ismbbkalnum_in(c: u32) -> i32;
    _ismbbkana, _ismbbkana_l => ismbbkana_in(c: u32) -> i32;
    _ismbbkprint, _ismbbkprint_l => ismbbkprint_in(c: u32) -> i32;
    _ismbbkpunct, _ismbbkpunct_l => ismbbkpunct_in(c: u32) -> i32;
    _ismbblead, _ismbblead_l => ismbblead_in(c: u32) -> i32;
    _ismbbprint, _ismbbprint_l => ismbbprint_in(c: u32) -> i32;
    _ismbbpunct, _ismbbpunct_l => ismbbpunct_in(c: u32) -> i32;
    _ismbbtrail, _ismbbtrail_l => ismbbtrail_in(c: u32) -> i32;
    _ismbcalnum, _ismbcalnum_l => ismbcalnum_in(c: u32) -> i32;
    _ismbcalpha, _ismbcalpha_l => ismbcalpha_in(c: u32) -> i32;
    _ismbcdigit, _ismbcdigit_l => ismbcdigit_in(c: u32) -> i32;
    _ismbcgraph, _ismbcgraph_l => ismbcgraph_in(c: u32) -> i32;
    _ismbclegal, _ismbclegal_l => ismbclegal_in(c: u32) -> i32;
    _ismbclower, _ismbclower_l => ismbclower_in(c: u32) -> i32;
    _ismbcprint, _ismbcprint_l => ismbcprint_in(c: u32) -> i32;
    _ismbcpunct, _ismbcpunct_l => ismbcpunct_in(c: u32) -> i32;
    _ismbcspace, _ismbcspace_l => ismbcspace_in(c: u32) -> i32;
    _ismbcupper, _ismbcupper_l => ismbcupper_in(c: u32) -> i32;
    _ismbslead, _ismbslead_l => ismbslead_in(s: GuestPtr<u8>, current: GuestPtr<u8>) -> i32;
    _ismbstrail, _ismbstrail_l => ismbstrail_in(s: GuestPtr<u8>, current: GuestPtr<u8>) -> i32;
    _mbbtombc, _mbbtombc_l => mbbtombc_in(c: u32) -> u32;
    _mbccpy, _mbccpy_l => mbccpy_in(dst: GuestPtr<u8>, src: GuestPtr<u8>);
    _mbccpy_s, _mbccpy_s_l => mbccpy_s_in(dst: GuestPtr<u8>, size: usize, copied: GuestPtr<i32>, src: GuestPtr<u8>) -> i32;
    _mbcjistojms, _mbcjistojms_l => mbcjistojms_in(c: u32) -> u32;
    _mbcjmstojis, _mbcjmstojis_l => mbcjmstojis_in(c: u32) -> u32;
    _mbclen, _mbclen_l => mbclen_in(c: GuestPtr<u8>) -> usize;
    _mbctohira, _mbctohira_l => mbctohira_in(c: u32) -> u32;
    _mbctokata, _mbctokata_l => mbctokata_in(c: u32) -> u32;
    _mbctolower, _mbctolower_l => mbctolower_in(c: u32) -> u32;
    _mbctombb, _mbctombb_l => mbctombb_in(c: u32) -> u32;
    _mbctoupper, _mbctoupper_l => mbctoupper_in(c: u32) -> u32;
    _mbsbtype, _mbsbtype_l => mbsbtype_in(s: GuestPtr<u8>, count: usize) -> i32;
    _mbscat_s, _mbscat_s_l => mbscat_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32;
    _mbschr, _mbschr_l => mbschr_in(s: GuestPtr<u8>, c: u32) -> GuestPtr<u8>;
    _mbscmp, _mbscmp_l => mbscmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32;
    _mbscoll, _mbscoll_l => mbscoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32;
    _mbscpy_s, _mbscpy_s_l => mbscpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>) -> i32;
    _mbscspn, _mbscspn_l => mbscspn_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> usize;
    _mbsdec, _mbsdec_l => mbsdec_in(start: GuestPtr<u8>, current: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbsicmp, _mbsicmp_l => mbsicmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32;
    _mbsicoll, _mbsicoll_l => mbsicoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>) -> i32;
    _mbsinc, _mbsinc_l => mbsinc_in(s: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbslen, _mbslen_l => mbslen_in(s: GuestPtr<u8>) -> usize;
    _mbslwr, _mbslwr_l => mbslwr_in(s: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbslwr_s, _mbslwr_s_l => mbslwr_s_in(s: GuestPtr<u8>, size: usize) -> i32;
    _mbsnbcat, _mbsnbcat_l => mbsnbcat_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>;
    _mbsnbcat_s, _mbsnbcat_s_l => mbsnbcat_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    _mbsnbcmp, _mbsnbcmp_l => mbsnbcmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsnbcnt, _mbsnbcnt_l => mbsnbcnt_in(s: GuestPtr<u8>, count: usize) -> usize;
    _mbsnbcoll, _mbsnbcoll_l => mbsnbcoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsnbcpy, _mbsnbcpy_l => mbsnbcpy_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>;
    _mbsnbcpy_s, _mbsnbcpy_s_l => mbsnbcpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    _mbsnbicmp, _mbsnbicmp_l => mbsnbicmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsnbicoll, _mbsnbicoll_l => mbsnbicoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsnbset, _mbsnbset_l => mbsnbset_in(s: GuestPtr<u8>, c: u32, count: usize) -> GuestPtr<u8>;
    _mbsnbset_s, _mbsnbset_s_l => mbsnbset_s_in(s: GuestPtr<u8>, size: usize, c: u32, count: usize) -> i32;
    _mbsncat, _mbsncat_l => mbsncat_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>;
    _mbsncat_s, _mbsncat_s_l => mbsncat_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    _mbsnccnt, _mbsnccnt_l => mbsnccnt_in(s: GuestPtr<u8>, count: usize) -> usize;
    _mbsncmp, _mbsncmp_l => mbsncmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsncoll, _mbsncoll_l => mbsncoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsncpy, _mbsncpy_l => mbsncpy_in(dst: GuestPtr<u8>, src: GuestPtr<u8>, count: usize) -> GuestPtr<u8>;
    _mbsncpy_s, _mbsncpy_s_l => mbsncpy_s_in(dst: GuestPtr<u8>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    _mbsnextc, _mbsnextc_l => mbsnextc_in(s: GuestPtr<u8>) -> u32;
    _mbsnicmp, _mbsnicmp_l => mbsnicmp_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsnicoll, _mbsnicoll_l => mbsnicoll_in(a: GuestPtr<u8>, b: GuestPtr<u8>, n: usize) -> i32;
    _mbsninc, _mbsninc_l => mbsninc_in(s: GuestPtr<u8>, count: usize) -> GuestPtr<u8>;
    _mbsnlen, _mbsnlen_l => mbsnlen_in(s: GuestPtr<u8>, max: usize) -> usize;
    _mbsnset, _mbsnset_l => mbsnset_in(s: GuestPtr<u8>, c: u32, count: usize) -> GuestPtr<u8>;
    _mbsnset_s, _mbsnset_s_l => mbsnset_s_in(s: GuestPtr<u8>, size: usize, c: u32, count: usize) -> i32;
    _mbspbrk, _mbspbrk_l => mbspbrk_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbsrchr, _mbsrchr_l => mbsrchr_in(s: GuestPtr<u8>, c: u32) -> GuestPtr<u8>;
    _mbsrev, _mbsrev_l => mbsrev_in(s: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbsset, _mbsset_l => mbsset_in(s: GuestPtr<u8>, c: u32) -> GuestPtr<u8>;
    _mbsset_s, _mbsset_s_l => mbsset_s_in(s: GuestPtr<u8>, size: usize, c: u32) -> i32;
    _mbsspn, _mbsspn_l => mbsspn_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> usize;
    _mbsspnp, _mbsspnp_l => mbsspnp_in(s: GuestPtr<u8>, set: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbsstr, _mbsstr_l => mbsstr_in(s: GuestPtr<u8>, sub: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbstok, _mbstok_l => mbstok_in(s: GuestPtr<u8>, delim: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbstok_s, _mbstok_s_l => mbstok_s_in(s: GuestPtr<u8>, delim: GuestPtr<u8>, context: GuestPtr<GuestPtr<u8>>) -> GuestPtr<u8>;
    _mbsupr, _mbsupr_l => mbsupr_in(s: GuestPtr<u8>) -> GuestPtr<u8>;
    _mbsupr_s, _mbsupr_s_l => mbsupr_s_in(s: GuestPtr<u8>, size: usize) -> i32;
    _ismbchira, _ismbchira_l => ismbchira_in(c: u32) -> i32;
    _ismbckata, _ismbckata_l => ismbckata_in(c: u32) -> i32;
    _ismbcsymbol, _ismbcsymbol_l => ismbcsymbol_in(c: u32) -> i32;
    _ismbcl0, _ismbcl0_l => ismbcl0_in(c: u32) -> i32;
    _ismbcl1, _ismbcl1_l => ismbcl1_in(c: u32) -> i32;
    _ismbcl2, _ismbcl2_l => ismbcl2_in(c: u32) -> i32;
}

/// `int _mbbtype(unsigned char c, int type)`
#[unsafe(no_mangle)]
pub extern "C" fn _mbbtype(c: u8, ty: i32) -> i32 {
    mbbtype_in(Vc, c, ty, GuestPtr::null())
}

text! {
    isleadbyte => isleadbyte_in(c: i32) -> i32;
    _mblen_l => mblen_l_in(src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> i32;
    _mbstowcs_l => mbstowcs_l_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize;
    _mbstowcs_s_l => mbstowcs_s_l_in(ret: GuestPtr<usize>, dst: GuestPtr<u16>, size: usize, src: GuestPtr<u8>, count: usize, locale: LocalePtr) -> i32;
    _mbstrlen => mbstrlen_in(s: GuestPtr<u8>) -> usize;
    _mbstrlen_l => mbstrlen_l_in(s: GuestPtr<u8>, locale: LocalePtr) -> usize;
    _mbstrnlen => mbstrnlen_in(s: GuestPtr<u8>, max: usize) -> usize;
    _mbstrnlen_l => mbstrnlen_l_in(s: GuestPtr<u8>, max: usize, locale: LocalePtr) -> usize;
    _mbtowc_l => mbtowc_l_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize, locale: LocalePtr) -> i32;
    _wcstombs_l => wcstombs_l_in(out: GuestPtr<u8>, src: GuestPtr<u16>, max: usize, locale: LocalePtr) -> usize;
    _wcstombs_s_l => wcstombs_s_l_in(ret: GuestPtr<usize>, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u16>, count: usize, locale: LocalePtr) -> i32;
    _wctomb_l => wctomb_l_in(out: GuestPtr<u8>, wc: u16, locale: LocalePtr) -> i32;
    _wctomb_s_l => wctomb_s_l_in(ret: GuestPtr<i32>, out: GuestPtr<u8>, size: usize, wc: u16, locale: LocalePtr) -> i32;
    mblen => mblen_in(src: GuestPtr<u8>, max: usize) -> i32;
    mbsrtowcs_s => mbsrtowcs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u16>, size: usize, src: GuestPtr<GuestPtr<u8>>, count: usize, ps: GuestPtr<MbState>) -> i32;
    mbstowcs => mbstowcs_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize) -> usize;
    mbstowcs_s => mbstowcs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u16>, size: usize, src: GuestPtr<u8>, count: usize) -> i32;
    mbtowc => mbtowc_in(out: GuestPtr<u16>, src: GuestPtr<u8>, max: usize) -> i32;
    wcrtomb_s => wcrtomb_s_in(ret: GuestPtr<usize>, out: GuestPtr<u8>, size: usize, wc: u16, ps: GuestPtr<MbState>) -> i32;
    wcsrtombs_s => wcsrtombs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u8>, size: usize, src: GuestPtr<GuestPtr<u16>>, count: usize, ps: GuestPtr<MbState>) -> i32;
    wcstombs => wcstombs_in(out: GuestPtr<u8>, src: GuestPtr<u16>, max: usize) -> usize;
    wcstombs_s => wcstombs_s_in(ret: GuestPtr<usize>, dst: GuestPtr<u8>, size: usize, src: GuestPtr<u16>, count: usize) -> i32;
    wctomb_s => wctomb_s_in(ret: GuestPtr<i32>, out: GuestPtr<u8>, size: usize, wc: u16) -> i32;
}
