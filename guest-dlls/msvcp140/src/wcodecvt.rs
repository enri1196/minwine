//! `codecvt<wchar_t, char, _Mbstatet>` (`xlocale`, D906): the facet the
//! program's own wide streams and `wstring_convert` construct. Its `_Cvt`
//! is the `_Cvtvec` of the locale a `_Locinfo` names (the "C" locale for
//! the default constructor's `_Locinfo()`), and its conversions are the
//! STL's over `_Mbrtowc`; when they answer `ok` and `partial` is what
//! Microsoft's DLL shows (D1177).

use core::mem::MaybeUninit;

use crt::abi::MbState;
use guest_common::field;
use guest_common::ptr::GuestSlice;
use nt_types::NtStatus;

use crate::layout::{CodecvtVtbl, CodecvtW, Cvtvec, Facet, Locale, Locinfo, Obj};
use crate::locale::{X_CTYPE, span};
use crate::ptr::{GuestPtr, c_str};
use crate::{alloc, except, locinfo, ptr};

/// `codecvt_base::result`.
const OK: i32 = 0;
const PARTIAL: i32 = 1;
const ERROR: i32 = 2;
const CP_UTF8: u32 = 65001;
const CP_1252: u32 = 1252;

impl Obj<CodecvtW> {
    /// `_Cvt`.
    fn cvt(self) -> GuestPtr<Cvtvec> {
        field!(*self, CodecvtW.cvt)
    }

    /// `codecvt(const _Locinfo &, size_t refs)` for the locale `name`: the
    /// facet, then `_Cvt` from `_Locinfo(name)._Getcvt()`.
    fn construct(self, name: GuestPtr<u8>, refs: u32) {
        self.base().construct(ptr::vt_codecvt_w(), refs);
        field!(*self, CodecvtW._pad0).write([0; _]);
        let mut storage = MaybeUninit::<Locinfo>::zeroed();
        let li = Obj::<Locinfo>::at(GuestPtr::of(&mut storage).cast());
        li.construct(name);
        locinfo::get_cvt(li, self.cvt());
        li.destroy();
    }
}

/// `codecvt(size_t refs = 0)`: `facet(refs)`, then `_Init(_Locinfo())`:
/// `_Cvt` is `_Locinfo("C")._Getcvt()`, taken while the `_Locinfo` holds
/// the C runtime in the "C" locale.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$codecvt@_WDU_Mbstatet@@@std@@QEAA@_K@Z"))]
pub extern "C" fn ctor(this: Obj<CodecvtW>, refs: usize) -> Obj<CodecvtW> {
    this.construct(c_str(c"C"), refs as u32);
    this
}

/// `~codecvt()`: the vftable back; nothing to free.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$codecvt@_WDU_Mbstatet@@@std@@MEAA@XZ"))]
pub extern "C" fn dtor(this: Obj<CodecvtW>) {
    field!(*this.base(), Facet.vfptr).write(ptr::vt_codecvt_w().cast());
}

/// Is `p` before `last`, the end of its range?
fn before<T>(p: GuestPtr<T>, last: GuestPtr<T>) -> bool {
    p.addr() < last.addr()
}

/// `codecvt::in(state, first1, last1, mid1, first2, last2, mid2)`: `do_in`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?in@?$codecvt@_WDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_W3AEAPEA_W@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_in(
    this: Obj<CodecvtW>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    mid1: GuestPtr<GuestPtr<u8>>,
    first2: GuestPtr<u16>,
    last2: GuestPtr<u16>,
    mid2: GuestPtr<GuestPtr<u16>>,
) -> i32 {
    let args = (state, first1, last1, mid1, first2, last2, mid2);
    field!(this.vtbl(), CodecvtVtbl<CodecvtW>.do_in).read().call(this, args)
}

/// `do_always_noconv()`: false.
pub extern "C" fn wc_noconv(_this: Obj<CodecvtW>) -> bool {
    false
}

/// `do_max_length()`: `_Cvt._Mbcurmax`.
pub extern "C" fn wc_max_length(this: Obj<CodecvtW>) -> i32 {
    field!(this.cvt(), Cvtvec.mbcurmax).read() as i32
}

/// `do_encoding()`: 1 for a single-byte code page, 0 (variable) otherwise
/// (inferred).
pub extern "C" fn wc_encoding(this: Obj<CodecvtW>) -> i32 {
    i32::from(field!(this.cvt(), Cvtvec.mbcurmax).read() == 1)
}

/// `do_in`: one `_Mbrtowc` per element while input and room remain. The
/// result is `ok` when all the input is used, `partial` when the room ends
/// first (D1177); an incomplete tail (`-2`) counts as consumed, though
/// `_Mbrtowc` keeps none of it (D1265); an encoding error is `error`; a null character
/// converts from its one byte.
#[allow(clippy::too_many_arguments)]
pub extern "C" fn wc_in(
    this: Obj<CodecvtW>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    mid1: GuestPtr<GuestPtr<u8>>,
    first2: GuestPtr<u16>,
    last2: GuestPtr<u16>,
    mid2: GuestPtr<GuestPtr<u16>>,
) -> i32 {
    let (mut p1, mut p2) = (first1, first2);
    let mut ans = if first1 == last1 { OK } else { PARTIAL };
    while before(p1, last1) && before(p2, last2) {
        let r = locinfo::_Mbrtowc(p2, p1, span(p1, last1), state, this.cvt());
        match r {
            -2 => {
                p1 = last1;
                break;
            }
            -1 => {
                ans = ERROR;
                break;
            }
            n => {
                // 0: a null character, one byte; -3: an element from the
                // state, no byte.
                p1 = p1.add(match n {
                    0 => 1,
                    -3 => 0,
                    n => n as usize,
                });
                p2 = p2.add(1);
                ans = OK;
            }
        }
    }
    if ans == OK && before(p1, last1) {
        ans = PARTIAL;
    }
    mid1.write(p1);
    mid2.write(p2);
    ans
}

/// One UTF-16 unit (or a surrogate pair, `next` its low half) in the
/// `_Cvtvec`'s code page: the bytes and the units used, `None` for a unit
/// the page cannot hold.
fn narrow(cvt: GuestPtr<Cvtvec>, u: u16, next: Option<u16>) -> Option<([u8; 4], usize, usize)> {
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
pub extern "C" fn wc_out(
    this: Obj<CodecvtW>,
    _state: GuestPtr<MbState>,
    first1: GuestPtr<u16>,
    last1: GuestPtr<u16>,
    mid1: GuestPtr<GuestPtr<u16>>,
    first2: GuestPtr<u8>,
    last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    let (mut p1, mut p2) = (first1, first2);
    let mut ans = if first1 == last1 { OK } else { PARTIAL };
    while before(p1, last1) && before(p2, last2) {
        let after = p1.add(1);
        let next = before(after, last1).then(|| after.read());
        let Some((bytes, n, units)) = narrow(this.cvt(), p1.read(), next) else {
            ans = ERROR;
            break;
        };
        if span(p2, last2) < n {
            ans = PARTIAL;
            break;
        }
        GuestSlice::new(p2, n).copy_from(&bytes[..n]);
        p1 = p1.add(units);
        p2 = p2.add(n);
        ans = OK;
    }
    if ans == OK && before(p1, last1) {
        ans = PARTIAL;
    }
    mid1.write(p1);
    mid2.write(p2);
    ans
}

/// `do_unshift`: no shift sequence, which is `ok` (D1177).
pub extern "C" fn wc_unshift(
    _this: Obj<CodecvtW>,
    _state: GuestPtr<MbState>,
    first2: GuestPtr<u8>,
    _last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    mid2.write(first2);
    OK
}

/// `do_length(state, first1, last1, count)`: the bytes of at most `count`
/// elements of `[first1, last1)`, as `do_in` would convert them.
pub extern "C" fn wc_length(
    this: Obj<CodecvtW>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    count: usize,
) -> i32 {
    let mut p1 = first1;
    let mut n = 0;
    let mut unit = 0u16;
    while n < count && before(p1, last1) {
        match locinfo::_Mbrtowc(GuestPtr::of(&mut unit), p1, span(p1, last1), state, this.cvt()) {
            -2 | -1 => break,
            0 => p1 = p1.add(1),
            -3 => {}
            k => p1 = p1.add(k as usize),
        }
        n += 1;
    }
    span(first1, p1).min(i32::MAX as usize) as i32
}

// ------------------------------------------------------------ D911

/// `codecvt::out(state, first1, last1, mid1, first2, last2, mid2)`:
/// `do_out`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?out@?$codecvt@_WDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEB_W1AEAPEB_WPEAD3AEAPEAD@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_out(
    this: Obj<CodecvtW>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u16>,
    last1: GuestPtr<u16>,
    mid1: GuestPtr<GuestPtr<u16>>,
    first2: GuestPtr<u8>,
    last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    let args = (state, first1, last1, mid1, first2, last2, mid2);
    field!(this.vtbl(), CodecvtVtbl<CodecvtW>.do_out).read().call(this, args)
}

/// `static size_t codecvt::_Getcat(const locale::facet **ppf, const locale
/// *ploc)`: if `*ppf` is null, a new facet with no references for the
/// locale `ploc` names (`_Locinfo(ploc->_C_str())`: its `_Locimp`'s name,
/// or "" without one); the category `_X_CTYPE`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Getcat@?$codecvt@_WDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")
)]
pub extern "C" fn codecvt_getcat(ppf: GuestPtr<Obj<Facet>>, ploc: Obj<Locale>) -> usize {
    if !ppf.is_null() && ppf.read().is_null() {
        let f = alloc::object::<CodecvtW>().unwrap_or_else(|| except::bad_alloc());
        f.construct(ploc.name(), 0);
        ppf.write(f.base());
    }
    X_CTYPE
}
