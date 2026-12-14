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

use crate::layout::{Cvtvec, Locinfo, WYarn, Yarn};
use crate::{except, imports, lock};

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

// ------------------------------------------------------------ D881

/// `LC_ALL`.
const LC_ALL: i32 = 0;
/// `_LOCK_LOCALE`.
const LOCK_LOCALE: u32 = 0;
static FALSE: &[u8] = b"false\0";
static TRUE: &[u8] = b"true\0";
static STAR: &[u8] = b"*\0";
static EMPTY: &[u8] = b"\0";
static BAD_LOCALE_NAME: &[u8] = b"bad locale name\0";

fn yarn(y: u64) -> GuestPtr<Yarn> {
    GuestPtr::new(y)
}

/// `_Yarn<char>::_Tidy()`: free the string (ucrtbase's `free`, as the
/// header's yarn does) and leave the yarn empty.
fn yarn_tidy(y: GuestPtr<Yarn>) {
    let p = field!(y, Yarn.myptr).read();
    if p != 0 {
        imports::free(p);
    }
    field!(y, Yarn.myptr).write(0);
}

/// `_Yarn<char>& _Yarn<char>::operator=(const char *right)`: a new value
/// replaces the old one with a `malloc` copy (an empty yarn if there is
/// no memory); the yarn's own string, or a null one, is kept as it is.
#[unsafe(export_name = "??4?$_Yarn@D@std@@QEAAAEAV01@PEBD@Z")]
pub extern "C" fn yarn_assign(this: u64, right: u64) -> u64 {
    let y = yarn(this);
    if field!(y, Yarn.myptr).read() != right {
        yarn_tidy(y);
        if right != 0 {
            let n = guest_common::ptr::strlen(right) as u64 + 1;
            let p = imports::malloc(n);
            if p != 0 {
                guest_common::ptr::copy(p, right, n);
            }
            field!(y, Yarn.myptr).write(p);
        }
    }
    this
}

/// `const char *_Yarn<char>::c_str() const`: the string, or the yarn's own
/// empty one.
#[unsafe(export_name = "?c_str@?$_Yarn@D@std@@QEBAPEBDXZ")]
pub extern "C" fn yarn_c_str(this: u64) -> u64 {
    let y = yarn(this);
    let p = field!(y, Yarn.myptr).read();
    if p != 0 { p } else { field!(y, Yarn.nul).addr() }
}

/// `_Locinfo::_Locinfo(const char *name)`: the locale lock, held for the
/// object's lifetime; empty yarns; then, as the header's `_Locinfo_ctor`
/// comment says ("switch to a named locale"), the C runtime's current
/// locale name kept in `_Oldlocname`, and `setlocale(LC_ALL, name)`'s
/// answer in `_Newlocname` (`*` if it refuses). A null name throws
/// `runtime_error("bad locale name")`, as the header does.
#[unsafe(export_name = "??0_Locinfo@std@@QEAA@PEBD@Z")]
pub extern "C" fn locinfo_ctor(this: u64, name: u64) -> u64 {
    let li = GuestPtr::<Locinfo>::new(this);
    lock::lockit_ctor(field!(li, Locinfo.lock).addr(), LOCK_LOCALE);
    field!(li, Locinfo._pad0).write(0);
    // The yarns' default constructors: no string, the NUL.
    guest_common::ptr::fill(field!(li, Locinfo.days).addr(), size_of::<Locinfo>() as u64 - 8, 0);
    if name == 0 {
        lock::lockit_dtor(field!(li, Locinfo.lock).addr());
        except::runtime_error(BAD_LOCALE_NAME);
    }
    let old = imports::setlocale(LC_ALL, 0);
    yarn_assign(field!(li, Locinfo.oldlocname).addr(), if old != 0 { old } else { EMPTY.as_ptr() as u64 });
    let new = imports::setlocale(LC_ALL, name);
    yarn_assign(field!(li, Locinfo.newlocname).addr(), if new != 0 { new } else { STAR.as_ptr() as u64 });
    this
}

/// `_Locinfo::~_Locinfo()`: the old locale back ("revert locale") unless
/// its name is empty, the six yarns freed, then the lock released.
#[unsafe(export_name = "??1_Locinfo@std@@QEAA@XZ")]
pub extern "C" fn locinfo_dtor(this: u64) {
    let li = GuestPtr::<Locinfo>::new(this);
    let old = field!(field!(li, Locinfo.oldlocname), Yarn.myptr).read();
    if old != 0 && guest_common::ptr::read_u8(old) != 0 {
        imports::setlocale(LC_ALL, old);
    }
    for y in [
        field!(li, Locinfo.newlocname),
        field!(li, Locinfo.oldlocname),
        field!(li, Locinfo.months),
        field!(li, Locinfo.days),
    ] {
        yarn_tidy(y);
    }
    for y in [field!(li, Locinfo.w_months), field!(li, Locinfo.w_days)] {
        let slot = field!(y, WYarn.myptr);
        if slot.read() != 0 {
            imports::free(slot.read());
        }
        slot.write(0);
    }
    lock::lockit_dtor(field!(li, Locinfo.lock).addr());
}

/// `const char *_Locinfo::_Getfalse() const`: "false".
#[unsafe(export_name = "?_Getfalse@_Locinfo@std@@QEBAPEBDXZ")]
pub extern "C" fn get_false(_this: u64) -> u64 {
    FALSE.as_ptr() as u64
}

/// `const char *_Locinfo::_Gettrue() const`: "true".
#[unsafe(export_name = "?_Gettrue@_Locinfo@std@@QEBAPEBDXZ")]
pub extern "C" fn get_true(_this: u64) -> u64 {
    TRUE.as_ptr() as u64
}

/// `const lconv *_Locinfo::_Getlconv() const`: ucrtbase's `localeconv()`
/// for the locale the object switched to.
#[unsafe(export_name = "?_Getlconv@_Locinfo@std@@QEBAPEBUlconv@@XZ")]
pub extern "C" fn get_lconv(_this: u64) -> u64 {
    imports::localeconv()
}
