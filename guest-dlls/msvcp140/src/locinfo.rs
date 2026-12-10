//! `_Locinfo` and the `xlocinfo.h` conversion helper (D796):
//! `_Locinfo::_Getcvt`, `_W_Getdays`, `_W_Getmonths`, and `_Mbrtowc`.
//!
//! A `_Locinfo` is the program's: its inlined constructor builds it, its
//! inlined destructor frees the yarns with ucrtbase's `free`. We read the
//! current locale from ucrtbase, as the header's `_Getcvt` member does
//! through the C runtime, and capture the names into the object's own
//! `_W_Days` and `_W_Months` yarns with ucrtbase's `malloc`, as the
//! header's `_Yarn::operator=` does. The layouts are `docs/abi.md`'s; the
//! decisions are `crt::xlocinfo`'s.

use core::sync::atomic::AtomicU64;

use crt::abi::MbState;
use crt::secure::Pending;
use crt::xlocinfo::{self, Cvt, Mbrtowc};
use guest_common::field;
use guest_common::ptr::GuestPtr;

use crate::imports;
use crate::layout::{Cvtvec, Locinfo, WYarn};

/// `LC_CTYPE`'s index in `___lc_locale_name_func`'s array.
const LC_CTYPE: usize = 2;
/// `EILSEQ`.
const EILSEQ: i32 = 42;

/// `_Cvtvec _Locinfo::_Getcvt() const`, through the hidden pointer
/// (D796): the code page, `MB_CUR_MAX` and whether `LC_CTYPE` is the "C"
/// locale (its Windows name is NULL), and, outside the "C" locale, the
/// lead bytes of the code page (none for minwine's 1252 and UTF-8
/// locales). The object itself is not read.
#[unsafe(export_name = "?_Getcvt@_Locinfo@std@@QEBA?AU_Cvtvec@@XZ")]
pub extern "C" fn get_cvt(_this: u64, ret: u64) -> u64 {
    let r = GuestPtr::<Cvtvec>::new(ret);
    let page = imports::___lc_codepage_func();
    let names = GuestPtr::<u64>::new(imports::___lc_locale_name_func());
    let isclocale = names.add(LC_CTYPE).read() == 0;
    let mut lead = [0u8; 32];
    if !isclocale {
        for c in 0..256u32 {
            if crt::classification::mbb_lead(page, c) {
                lead[(c >> 3) as usize] |= 1 << (c & 7);
            }
        }
    }
    field!(r, Cvtvec.page).write(page);
    field!(r, Cvtvec.mbcurmax).write(imports::___mb_cur_max_func() as u32);
    field!(r, Cvtvec.isclocale).write(i32::from(isclocale));
    field!(r, Cvtvec.isleadbyte).write(lead);
    ret
}

/// `text` as NUL-terminated UTF-16, at compile time.
const fn widen<const N: usize>(text: &str) -> [u16; N] {
    let b = text.as_bytes();
    assert!(b.len() + 1 == N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < b.len() {
        out[i] = b[i] as u16;
        i += 1;
    }
    out
}

static W_DAYS: [u16; xlocinfo::DAYS.len() + 1] = widen(xlocinfo::DAYS);
static W_MONTHS: [u16; xlocinfo::MONTHS.len() + 1] = widen(xlocinfo::MONTHS);

/// Put a heap copy of `text` in the yarn `y` (the old one freed) and
/// return it; without memory the yarn is empty and the static `text`
/// comes back, as the header's fallback does.
fn capture(y: GuestPtr<WYarn>, text: &'static [u16]) -> u64 {
    let slot = field!(y, WYarn.myptr);
    let old = slot.read();
    let copy = imports::malloc(2 * text.len() as u64);
    if copy != 0 {
        let dst = GuestPtr::<u16>::new(copy);
        for (i, &u) in text.iter().enumerate() {
            dst.add(i).write(u);
        }
    }
    if old != 0 {
        imports::free(old);
    }
    slot.write(copy);
    if copy != 0 { copy } else { text.as_ptr() as u64 }
}

/// `const unsigned short *_Locinfo::_W_Getdays() const` (D796): the
/// weekday names as `:Sun:Sunday:...`, kept in `_W_Days` for the object's
/// lifetime.
#[unsafe(export_name = "?_W_Getdays@_Locinfo@std@@QEBAPEBGXZ")]
pub extern "C" fn w_getdays(this: u64) -> u64 {
    capture(field!(GuestPtr::<Locinfo>::new(this), Locinfo.w_days), &W_DAYS)
}

/// `const unsigned short *_Locinfo::_W_Getmonths() const` (D796): the
/// month names as `:Jan:January:...`, kept in `_W_Months`.
#[unsafe(export_name = "?_W_Getmonths@_Locinfo@std@@QEBAPEBGXZ")]
pub extern "C" fn w_getmonths(this: u64) -> u64 {
    capture(field!(GuestPtr::<Locinfo>::new(this), Locinfo.w_months), &W_MONTHS)
}

/// The state `_Mbrtowc` uses when it is given none (inferred: the
/// header always passes one).
static STATE: AtomicU64 = AtomicU64::new(0);

/// `int _Mbrtowc(wchar_t *pwc, const char *s, size_t n, mbstate_t *pst,
/// const _Cvtvec *ploc)` (D796): one character of `s` under `ploc`'s code
/// page, `mbrtowc`'s results (`crt::xlocinfo::mbrtowc`): the bytes used, 0
/// for the null character, -2 for an incomplete UTF-8 prefix kept in
/// `*pst`, -1 with `EILSEQ`. Bytes are read only up to `n`, and not past a
/// NUL. A code page other than the "C" locale's, 1252 and UTF-8, which
/// minwine's locales never give, fails fast with `STATUS_NOT_IMPLEMENTED`.
#[unsafe(no_mangle)]
pub extern "C" fn _Mbrtowc(pwc: u64, s: u64, n: u64, pst: u64, ploc: u64) -> i32 {
    let c = GuestPtr::<Cvtvec>::new(ploc);
    let cvt = Cvt {
        page: field!(c, Cvtvec.page).read(),
        mbcurmax: field!(c, Cvtvec.mbcurmax).read(),
        isclocale: field!(c, Cvtvec.isclocale).read() != 0,
    };
    if !cvt.isclocale && cvt.page != xlocinfo::CP_UTF8 && cvt.page != 1252 {
        // Not a page minwine's locales give (DBCS, or another single-byte
        // page): no table here.
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
    let mut bytes = [0u8; 4];
    let src = GuestPtr::<u8>::new(s);
    let mut len = 0usize;
    while (len as u64) < n && len < bytes.len() {
        bytes[len] = src.add(len).read();
        len += 1;
        if bytes[len - 1] == 0 {
            break;
        }
    }
    let ps = GuestPtr::<MbState>::new(if pst != 0 { pst } else { STATE.as_ptr() as u64 });
    let mut st = Pending::unpack(field!(ps, MbState.wchar).read(), field!(ps, MbState.byte).read());
    let r = xlocinfo::mbrtowc(&cvt, &bytes[..len], &mut st, |b| Some(rtl::cp1252::to_unicode(b)));
    let (w, k) = st.pack();
    field!(ps, MbState.wchar).write(w);
    field!(ps, MbState.byte).write(k);
    field!(ps, MbState.state).write(0);
    match r {
        Mbrtowc::Wide { unit, used } => {
            if pwc != 0 {
                GuestPtr::<u16>::new(pwc).write(unit);
            }
            used as i32
        }
        Mbrtowc::Incomplete => -2,
        Mbrtowc::Invalid => {
            GuestPtr::<i32>::new(imports::_errno()).write(EILSEQ);
            -1
        }
        Mbrtowc::Unsupported => guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED),
    }
}
