//! `codecvt<wchar_t, char, _Mbstatet>` (`xlocale`, D906): the facet the
//! program's own wide streams and `wstring_convert` construct. Its `_Cvt`
//! is the `_Cvtvec` of the locale a `_Locinfo` names (the "C" locale for
//! the default constructor's `_Locinfo()`), and its conversions are the
//! STL's over `_Mbrtowc`; when they answer `ok` and `partial` is what
//! Microsoft's DLL shows (D1177).

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, read_ptr, write_ptr};
use nt_types::{NtStatus, wide};

use crate::layout::{CodecvtW, Cvtvec, Facet, FacetSlot, Locinfo, Slot, vfn};
use crate::{except, imports, locale, locinfo, ptr};

/// `codecvt_base::result`.
const OK: i32 = 0;
const PARTIAL: i32 = 1;
const ERROR: i32 = 2;
const CP_UTF8: u32 = 65001;
const CP_1252: u32 = 1252;

fn cvt_of(this: u64) -> GuestPtr<Cvtvec> {
    field!(GuestPtr::<CodecvtW>::new(this), CodecvtW.cvt)
}

/// `codecvt(size_t refs = 0)`: `facet(refs)`, then `_Init(_Locinfo())`:
/// `_Cvt` is `_Locinfo("C")._Getcvt()`, taken while the `_Locinfo` holds
/// the C runtime in the "C" locale.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$codecvt@_WDU_Mbstatet@@@std@@QEAA@_K@Z"))]
pub extern "C" fn ctor(this: u64, refs: u64) -> u64 {
    build(this, refs, c"C".as_ptr() as u64);
    this
}

/// `codecvt(const _Locinfo &, size_t refs)` for the locale `name`: the
/// facet, then `_Cvt` from `_Locinfo(name)._Getcvt()`.
fn build(this: u64, refs: u64, name: u64) {
    let f = field!(GuestPtr::<CodecvtW>::new(this), CodecvtW.facet);
    field!(f, Facet.vfptr).put(ptr::vt_codecvt_w());
    field!(f, Facet.myrefs).write(refs as u32);
    field!(f, Facet._pad0).write([0; _]);
    field!(GuestPtr::<CodecvtW>::new(this), CodecvtW._pad0).write([0; _]);
    let mut li = [0u64; size_of::<Locinfo>().div_ceil(8)];
    let li = addr_of(&mut li);
    locinfo::locinfo_ctor(li, name);
    locinfo::get_cvt(li, cvt_of(this).addr());
    locinfo::locinfo_dtor(li);
}

/// `~codecvt()`: the vftable back; nothing to free.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$codecvt@_WDU_Mbstatet@@@std@@MEAA@XZ"))]
pub extern "C" fn dtor(this: u64) {
    field!(GuestPtr::<Facet>::new(this), Facet.vfptr).put(ptr::vt_codecvt_w());
}

/// `codecvt::in(state, first1, last1, mid1, first2, last2, mid2)`: `do_in`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?in@?$codecvt@_WDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_W3AEAPEA_W@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_in(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    locale::convert(vfn(t, FacetSlot::In), [t, s, f1, l1, m1, f2, l2, m2])
}

/// `do_always_noconv()`: false.
pub extern "C" fn wc_noconv(_this: u64) -> u8 {
    0
}

/// `do_max_length()`: `_Cvt._Mbcurmax`.
pub extern "C" fn wc_max_length(this: u64) -> i32 {
    field!(cvt_of(this), Cvtvec.mbcurmax).read() as i32
}

/// `do_encoding()`: 1 for a single-byte code page, 0 (variable) otherwise
/// (inferred).
pub extern "C" fn wc_encoding(this: u64) -> i32 {
    i32::from(field!(cvt_of(this), Cvtvec.mbcurmax).read() == 1)
}

/// `do_in`: one `_Mbrtowc` per element while input and room remain. The
/// result is `ok` when all the input is used, `partial` when the room ends
/// first (D1177); an incomplete tail (`-2`) counts as consumed, though
/// `_Mbrtowc` keeps none of it (D1265); an encoding error is `error`; a null character
/// converts from its one byte.
#[allow(clippy::too_many_arguments)]
pub extern "C" fn wc_in(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    let (mut p1, mut p2) = (f1, f2);
    let mut ans = if f1 == l1 { OK } else { PARTIAL };
    while p1 < l1 && p2 < l2 {
        let r = locinfo::_Mbrtowc(p2, p1, l1 - p1, s, cvt_of(t).addr());
        match r {
            -2 => {
                p1 = l1;
                break;
            }
            -1 => {
                ans = ERROR;
                break;
            }
            n => {
                // 0: a null character, one byte; -3: an element from the
                // state, no byte.
                let n = match n {
                    0 => 1,
                    -3 => 0,
                    n => n as u64,
                };
                p1 += n;
                p2 += 2;
                ans = OK;
            }
        }
    }
    if ans == OK && p1 < l1 {
        ans = PARTIAL;
    }
    write_ptr(m1, p1);
    write_ptr(m2, p2);
    ans
}

/// One UTF-16 unit (or a surrogate pair, `next` its low half) in the
/// `_Cvtvec`'s code page: the bytes and the units used, `None` for a unit
/// the page cannot hold.
fn narrow(cvt: GuestPtr<Cvtvec>, u: u16, next: Option<u16>) -> Option<([u8; 4], usize, u64)> {
    let page = field!(cvt, Cvtvec.page).read();
    if field!(cvt, Cvtvec.isclocale).read() != 0 {
        return (u <= 0xFF).then_some(([u as u8, 0, 0, 0], 1, 1));
    }
    if page == CP_UTF8 {
        let (c, units) = match (u, next) {
            (0xD800..=0xDBFF, Some(lo @ 0xDC00..=0xDFFF)) => {
                (0x10000 + ((u32::from(u) - 0xD800) << 10) + (u32::from(lo) - 0xDC00), 2)
            }
            (0xD800..=0xDFFF, _) => return None,
            _ => (u32::from(u), 1),
        };
        let c = char::from_u32(c)?;
        let mut b = [0u8; 4];
        let n = c.encode_utf8(&mut b).len();
        return Some((b, n, units));
    }
    if page == CP_1252 || field!(cvt, Cvtvec.mbcurmax).read() == 1 {
        if page != CP_1252 {
            // A single-byte page minwine's locales never give.
            guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED);
        }
        return rtl::cp1252::from_unicode(u).map(|b| ([b, 0, 0, 0], 1, 1));
    }
    // A DBCS page, which minwine's locales never give.
    guest_common::rt::fail_fast(NtStatus::NOT_IMPLEMENTED)
}

/// `do_out`: each element's bytes in `_Cvt`'s code page while input and
/// room remain; `partial` when the room ends before the input (D1177),
/// `error` for an element the page cannot hold.
#[allow(clippy::too_many_arguments)]
pub extern "C" fn wc_out(t: u64, _s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    let (mut p1, mut p2) = (f1, f2);
    let mut ans = if f1 == l1 { OK } else { PARTIAL };
    while p1 < l1 && p2 < l2 {
        let u = GuestPtr::<u16>::new(p1).read();
        let next = (p1 + 2 < l1).then(|| GuestPtr::<u16>::new(p1 + 2).read());
        let Some((b, n, units)) = narrow(cvt_of(t), u, next) else {
            ans = ERROR;
            break;
        };
        if (l2 - p2) < n as u64 {
            ans = PARTIAL;
            break;
        }
        for (k, &c) in b[..n].iter().enumerate() {
            GuestPtr::<u8>::new(p2).add(k).write(c);
        }
        p1 += 2 * units;
        p2 += n as u64;
        ans = OK;
    }
    if ans == OK && p1 < l1 {
        ans = PARTIAL;
    }
    write_ptr(m1, p1);
    write_ptr(m2, p2);
    ans
}

/// `do_unshift`: no shift sequence, which is `ok` (D1177).
pub extern "C" fn wc_unshift(_t: u64, _s: u64, first2: u64, _l2: u64, mid2: u64) -> i32 {
    write_ptr(mid2, first2);
    OK
}

/// `do_length(state, first1, last1, count)`: the bytes of at most `count`
/// elements of `[first1, last1)`, as `do_in` would convert them.
pub extern "C" fn wc_length(t: u64, s: u64, f1: u64, l1: u64, count: u64) -> i32 {
    let mut p1 = f1;
    let mut n = 0u64;
    let mut unit = 0u16;
    while n < count && p1 < l1 {
        match locinfo::_Mbrtowc(addr_of(&mut unit), p1, l1 - p1, s, cvt_of(t).addr()) {
            -2 | -1 => break,
            0 => p1 += 1,
            -3 => {}
            k => p1 += k as u64,
        }
        n += 1;
    }
    (p1 - f1).min(i32::MAX as u64) as i32
}

// ------------------------------------------------------------ D911

/// `codecvt::out(state, first1, last1, mid1, first2, last2, mid2)`:
/// `do_out`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?out@?$codecvt@_WDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEB_W1AEAPEB_WPEAD3AEAPEAD@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_out(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    locale::convert(vfn(t, FacetSlot::Out), [t, s, f1, l1, m1, f2, l2, m2])
}

/// `static size_t codecvt::_Getcat(const locale::facet **ppf, const locale
/// *ploc)`: if `*ppf` is null, a new facet with no references for the
/// locale `ploc` names (`_Locinfo(ploc->_C_str())`: its `_Locimp`'s name,
/// or "" without one); the category `_X_CTYPE`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Getcat@?$codecvt@_WDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")
)]
pub extern "C" fn codecvt_getcat(ppf: u64, ploc: u64) -> u64 {
    const X_CTYPE: u64 = 2;
    if ppf != 0 && read_ptr(ppf) == 0 {
        let f = wide(imports::malloc(size_of::<CodecvtW>() as u64));
        if f == 0 {
            except::bad_alloc();
        }
        build(f, 0, locale::name_of(ploc));
        write_ptr(ppf, f);
    }
    X_CTYPE
}
