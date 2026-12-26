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

use core::mem::offset_of;

use crt::abi::MbState;
use crt::xlocinfo::{self, Cvt, Mbrtowc};
use guest_common::field;
use guest_common::ptr::{GuestSlice, start_of};

use crate::layout::{Collvec, Ctypevec, Cvtvec, Elem, Lconv, Locinfo, Lockit, Obj, Yarn};
use crate::locale::span;
use crate::lock::Kind;
use crate::ptr::{GuestPtr, c_str, copy, strlen};
use crate::{alloc, except, imports};

/// `LC_CTYPE`'s index in `___lc_locale_name_func`'s array.
const LC_CTYPE: usize = 2;
/// `EILSEQ`.
const EILSEQ: i32 = 42;

/// `_Cvtvec _Locinfo::_Getcvt() const`, through the hidden pointer
/// (D796): the code page, `MB_CUR_MAX` and whether `LC_CTYPE` is the "C"
/// locale (its Windows name is NULL), and, outside the "C" locale, the
/// lead bytes of the code page (none for minwine's 1252 and UTF-8
/// locales). The object itself is not read.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Getcvt@_Locinfo@std@@QEBA?AU_Cvtvec@@XZ"))]
pub extern "C" fn get_cvt(_this: Obj<Locinfo>, ret: GuestPtr<Cvtvec>) -> GuestPtr<Cvtvec> {
    let page = imports::___lc_codepage_func();
    let isclocale = imports::___lc_locale_name_func().add(LC_CTYPE).read().is_null();
    let mut lead = [0u8; 32];
    if !isclocale {
        for c in 0..256u32 {
            if crt::classification::mbb_lead(page, c) {
                lead[(c >> 3) as usize] |= 1 << (c & 7);
            }
        }
    }
    field!(ret, Cvtvec.page).write(page);
    field!(ret, Cvtvec.mbcurmax).write(imports::___mb_cur_max_func() as u32);
    field!(ret, Cvtvec.isclocale).write(i32::from(isclocale));
    field!(ret, Cvtvec.isleadbyte).write(lead);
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
fn capture(y: Obj<Yarn<u16>>, text: &'static [u16]) -> GuestPtr<u16> {
    let slot = field!(*y, Yarn<u16>.myptr);
    let old = slot.read();
    let own = alloc::block::<u16>(text.len());
    if let Some(own) = own {
        GuestSlice::new(own, text.len()).copy_from(text);
    }
    alloc::free(old);
    slot.write(own.unwrap_or(GuestPtr::null()));
    own.unwrap_or(start_of(text))
}

/// `const unsigned short *_Locinfo::_W_Getdays() const` (D796): the
/// weekday names as `:Sun:Sunday:...`, kept in `_W_Days` for the object's
/// lifetime.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_W_Getdays@_Locinfo@std@@QEBAPEBGXZ"))]
pub extern "C" fn w_getdays(this: Obj<Locinfo>) -> GuestPtr<u16> {
    capture(Obj::at(field!(*this, Locinfo.w_days)), &W_DAYS)
}

/// `const unsigned short *_Locinfo::_W_Getmonths() const` (D796): the
/// month names as `:Jan:January:...`, kept in `_W_Months`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_W_Getmonths@_Locinfo@std@@QEBAPEBGXZ"))]
pub extern "C" fn w_getmonths(this: Obj<Locinfo>) -> GuestPtr<u16> {
    capture(Obj::at(field!(*this, Locinfo.w_months)), &W_MONTHS)
}

/// `int _Mbrtowc(wchar_t *pwc, const char *s, size_t n, mbstate_t *pst,
/// const _Cvtvec *ploc)` (D796): one character of `s` under `ploc`'s code
/// page, `mbrtowc`'s results (`crt::xlocinfo::mbrtowc`): the bytes used, 0
/// for the null character, -2 for an incomplete UTF-8 prefix, -1 with
/// `EILSEQ`. A prefix is not kept in `*pst`, so the rest of its character is
/// -1 (native run 51756426351, D1265); `*pst` is neither read nor written
/// (what Windows does with one that is not clear was not observed). Bytes are read only up to `n`, and not past a
/// NUL. A code page other than the "C" locale's, 1252 and UTF-8, which
/// minwine's locales never give, fails fast with `STATUS_NOT_IMPLEMENTED`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mbrtowc(
    pwc: GuestPtr<u16>,
    s: GuestPtr<u8>,
    n: usize,
    _pst: GuestPtr<MbState>,
    ploc: GuestPtr<Cvtvec>,
) -> i32 {
    let cvt = Cvt {
        page: field!(ploc, Cvtvec.page).read(),
        mbcurmax: field!(ploc, Cvtvec.mbcurmax).read(),
        isclocale: field!(ploc, Cvtvec.isclocale).read() != 0,
    };
    if !cvt.isclocale && cvt.page != xlocinfo::CP_UTF8 && cvt.page != 1252 {
        // Not a page minwine's locales give (DBCS, or another single-byte
        // page): no table here.
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
    let mut bytes = [0u8; 4];
    let mut len = 0usize;
    while len < n && len < bytes.len() {
        bytes[len] = s.add(len).read();
        len += 1;
        if bytes[len - 1] == 0 {
            break;
        }
    }
    match xlocinfo::mbrtowc(&cvt, &bytes[..len], |b| Some(rtl::cp1252::to_unicode(b))) {
        Mbrtowc::Wide { unit, used } => {
            if !pwc.is_null() {
                pwc.write(unit);
            }
            used as i32
        }
        Mbrtowc::Incomplete => -2,
        Mbrtowc::Invalid => {
            imports::_errno().write(EILSEQ);
            -1
        }
        Mbrtowc::Unsupported => guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED),
    }
}

// ------------------------------------------------------------ D881

/// `LC_ALL`.
const LC_ALL: i32 = 0;

impl<E: Elem> Obj<Yarn<E>> {
    /// `_Tidy()`: free the string (ucrtbase's `free`, as the header's yarn
    /// does) and leave the yarn empty.
    fn tidy(self) {
        let p = field!(*self, Yarn<E>.myptr);
        alloc::free(p.read());
        p.write(GuestPtr::null());
    }
}

impl Obj<Yarn<u8>> {
    /// `operator=(right)`: a new value replaces the old one with a `malloc`
    /// copy (an empty yarn if there is no memory); the yarn's own string, or
    /// a null one, is kept as it is.
    pub fn assign(self, right: GuestPtr<u8>) {
        let p = field!(*self, Yarn<u8>.myptr);
        if p.read() == right {
            return;
        }
        self.tidy();
        if !right.is_null() {
            let n = strlen(right) + 1;
            if let Some(text) = alloc::block::<u8>(n) {
                copy(text, right, n);
                p.write(text);
            }
        }
    }

    /// `c_str()`: the string, or the yarn's own empty one.
    pub fn c_str(self) -> GuestPtr<u8> {
        let p = field!(*self, Yarn<u8>.myptr).read();
        if p.is_null() { field!(*self, Yarn<u8>.nul) } else { p }
    }
}

impl Obj<Locinfo> {
    fn lockit(self) -> Obj<Lockit> {
        Obj::at(field!(*self, Locinfo.lock))
    }

    fn oldlocname(self) -> Obj<Yarn<u8>> {
        Obj::at(field!(*self, Locinfo.oldlocname))
    }

    fn newlocname(self) -> Obj<Yarn<u8>> {
        Obj::at(field!(*self, Locinfo.newlocname))
    }

    /// Switch the C runtime to the locale `name`: its current locale's name
    /// into `_Oldlocname`, and `setlocale(LC_ALL, name)`'s answer into
    /// `_Newlocname` (`*` if it refuses or `name` is null).
    fn switch(self, name: GuestPtr<u8>) {
        let or = |s: GuestPtr<u8>, other| if s.is_null() { c_str(other) } else { s };
        self.oldlocname().assign(or(imports::setlocale(LC_ALL, GuestPtr::null()), c""));
        let new = if name.is_null() { name } else { imports::setlocale(LC_ALL, name) };
        self.newlocname().assign(or(new, c"*"));
    }

    /// The old locale back ("revert locale") unless its name is empty.
    fn switch_back(self) {
        let old = field!(*self.oldlocname(), Yarn<u8>.myptr).read();
        if !old.is_null() && old.read() != 0 {
            imports::setlocale(LC_ALL, old);
        }
    }

    /// `_Locinfo(name)`.
    pub fn construct(self, name: GuestPtr<u8>) {
        self.lockit().construct(Kind::LOCALE);
        field!(*self, Locinfo._pad0).write([0; _]);
        // The yarns' default constructors: no string, the NUL.
        guest_common::ptr::fill(
            field!(*self, Locinfo.days).addr(),
            (size_of::<Locinfo>() - offset_of!(Locinfo, days)) as u64,
            0,
        );
        if name.is_null() {
            self.lockit().destroy();
            except::runtime_error(c"bad locale name");
        }
        self.switch(name);
    }

    /// `~_Locinfo()`.
    pub fn destroy(self) {
        self.switch_back();
        self.newlocname().tidy();
        self.oldlocname().tidy();
        Obj::at(field!(*self, Locinfo.months)).tidy();
        Obj::at(field!(*self, Locinfo.days)).tidy();
        Obj::at(field!(*self, Locinfo.w_months)).tidy();
        Obj::at(field!(*self, Locinfo.w_days)).tidy();
        self.lockit().destroy();
    }
}

/// `_Yarn<char>& _Yarn<char>::operator=(const char *right)`: a new value
/// replaces the old one with a `malloc` copy (an empty yarn if there is
/// no memory); the yarn's own string, or a null one, is kept as it is.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??4?$_Yarn@D@std@@QEAAAEAV01@PEBD@Z"))]
pub extern "C" fn yarn_assign(this: Obj<Yarn<u8>>, right: GuestPtr<u8>) -> Obj<Yarn<u8>> {
    this.assign(right);
    this
}

/// `const char *_Yarn<char>::c_str() const`: the string, or the yarn's own
/// empty one.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?c_str@?$_Yarn@D@std@@QEBAPEBDXZ"))]
pub extern "C" fn yarn_c_str(this: Obj<Yarn<u8>>) -> GuestPtr<u8> {
    this.c_str()
}

/// `_Locinfo::_Locinfo(const char *name)`: the locale lock, held for the
/// object's lifetime; empty yarns; then, as the header's `_Locinfo_ctor`
/// comment says ("switch to a named locale"), the C runtime's current
/// locale name kept in `_Oldlocname`, and `setlocale(LC_ALL, name)`'s
/// answer in `_Newlocname` (`*` if it refuses). A null name throws
/// `runtime_error("bad locale name")`, as the header does.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0_Locinfo@std@@QEAA@PEBD@Z"))]
pub extern "C" fn locinfo_ctor(this: Obj<Locinfo>, name: GuestPtr<u8>) -> Obj<Locinfo> {
    this.construct(name);
    this
}

/// `_Locinfo::~_Locinfo()`: the old locale back ("revert locale") unless
/// its name is empty, the six yarns freed, then the lock released.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1_Locinfo@std@@QEAA@XZ"))]
pub extern "C" fn locinfo_dtor(this: Obj<Locinfo>) {
    this.destroy();
}

/// `const char *_Locinfo::_Getfalse() const`: "false".
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Getfalse@_Locinfo@std@@QEBAPEBDXZ"))]
pub extern "C" fn get_false(_this: Obj<Locinfo>) -> GuestPtr<u8> {
    c_str(c"false")
}

/// `const char *_Locinfo::_Gettrue() const`: "true".
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Gettrue@_Locinfo@std@@QEBAPEBDXZ"))]
pub extern "C" fn get_true(_this: Obj<Locinfo>) -> GuestPtr<u8> {
    c_str(c"true")
}

/// `const lconv *_Locinfo::_Getlconv() const`: ucrtbase's `localeconv()`
/// for the locale the object switched to.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Getlconv@_Locinfo@std@@QEBAPEBUlconv@@XZ"))]
pub extern "C" fn get_lconv(_this: Obj<Locinfo>) -> GuestPtr<Lconv> {
    imports::localeconv()
}

// ------------------------------------------------------------ D906

/// `LC_COLLATE`'s index in `___lc_locale_name_func`'s array.
const LC_COLLATE: usize = 1;
/// `EINVAL`.
const EINVAL: i32 = 22;
/// `_NLSCMPERROR`: what a failed comparison returns.
const NLSCMPERROR: i32 = i32::MAX;
const SORT_STRINGSORT: u32 = 0x1000;
const LCMAP_SORTKEY: u32 = 0x400;

/// `static void _Locinfo::_Locinfo_ctor(_Locinfo *, const char *name)`:
/// what the header's inlined constructor calls once its lock and yarns
/// are built: the current locale name into `_Oldlocname` (empty for
/// none), and `setlocale(LC_ALL, name)`'s answer into `_Newlocname` (`*`
/// if it refuses or `name` is null).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Locinfo_ctor@_Locinfo@std@@SAXPEAV12@PEBD@Z"))]
pub extern "C" fn locinfo_ctor_static(this: Obj<Locinfo>, name: GuestPtr<u8>) {
    this.switch(name);
}

/// `static void _Locinfo::_Locinfo_dtor(_Locinfo *)`: the old locale back
/// unless its name is empty; the yarns and the lock are the header's.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Locinfo_dtor@_Locinfo@std@@SAXPEAV12@@Z"))]
pub extern "C" fn locinfo_dtor_static(this: Obj<Locinfo>) {
    this.switch_back();
}

/// The current locale's name for category `cat`, a `_wcsdup` copy the
/// facet frees, or NULL for the "C" locale.
fn name_copy(cat: usize) -> GuestPtr<u16> {
    let name = imports::___lc_locale_name_func().add(cat).read();
    if name.is_null() { name } else { imports::_wcsdup(name) }
}

/// `_Collvec _Locinfo::_Getcoll() const`, through the hidden pointer: the
/// C runtime's collation code page and `LC_COLLATE` name.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Getcoll@_Locinfo@std@@QEBA?AU_Collvec@@XZ"))]
pub extern "C" fn get_coll(_this: Obj<Locinfo>, ret: GuestPtr<Collvec>) -> GuestPtr<Collvec> {
    field!(ret, Collvec.page).write(imports::___lc_collate_cp_func());
    field!(ret, Collvec._pad0).write([0; _]);
    field!(ret, Collvec.localename).write(name_copy(LC_COLLATE));
    ret
}

/// `_Ctypevec _Getctype(void)`, through the hidden pointer: the code page,
/// a `malloc` copy of the C runtime's 256-entry class table that the facet
/// owns (`_Delfl` 1; the table itself, not owned, without memory), and the
/// `LC_CTYPE` name.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Getctype(ret: GuestPtr<Ctypevec>) -> GuestPtr<Ctypevec> {
    let table = imports::__pctype_func();
    let own = alloc::block::<u16>(256);
    if let Some(own) = own {
        copy(own, table, 256);
    }
    field!(ret, Ctypevec.page).write(imports::___lc_codepage_func());
    field!(ret, Ctypevec._pad0).write([0; _]);
    field!(ret, Ctypevec.table).write(own.unwrap_or(table));
    field!(ret, Ctypevec.delfl).write(i32::from(own.is_some()));
    field!(ret, Ctypevec._pad1).write([0; _]);
    field!(ret, Ctypevec.localename).write(name_copy(LC_CTYPE));
    ret
}

/// The `LC_COLLATE` locale name `coll` names, or the C runtime's when
/// `coll` is NULL; `None` for the "C" locale.
fn coll_name(coll: GuestPtr<Collvec>) -> Option<GuestPtr<u16>> {
    let name = if coll.is_null() {
        imports::___lc_locale_name_func().add(LC_COLLATE).read()
    } else {
        field!(coll, Collvec.localename).read()
    };
    (!name.is_null()).then_some(name)
}

/// A length as the Win32 functions take it.
fn clamp(n: usize) -> i32 {
    n.min(i32::MAX as usize) as i32
}

/// `int _Strcoll(const char *s1, const char *e1, const char *s2, const char
/// *e2, const _Collvec *)`: the "C" locale compares the bytes, then the
/// lengths (-1, 0 or 1); a named locale compares with `CompareStringA`
/// (`SORT_STRINGSORT`) less 2, and a failure is `_NLSCMPERROR` with
/// `EINVAL` (inferred from the STL's `xstrcoll.cpp`).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Strcoll(
    s1: GuestPtr<u8>,
    e1: GuestPtr<u8>,
    s2: GuestPtr<u8>,
    e2: GuestPtr<u8>,
    coll: GuestPtr<Collvec>,
) -> i32 {
    let (n1, n2) = (span(s1, e1), span(s2, e2));
    let Some(name) = coll_name(coll) else {
        let differ = (0..n1.min(n2)).map(|i| s1.add(i).read().cmp(&s2.add(i).read())).find(|o| o.is_ne());
        return differ.unwrap_or(n1.cmp(&n2)) as i32;
    };
    let lcid = imports::LocaleNameToLCID(name, 0);
    let r = imports::CompareStringA(lcid, SORT_STRINGSORT, s1, clamp(n1), s2, clamp(n2));
    if r == 0 {
        imports::_errno().write(EINVAL);
        return NLSCMPERROR;
    }
    r - 2
}

/// `size_t _Strxfrm(char *s1, char *e1, const char *s2, const char *e2,
/// const _Collvec *)`: the length of `[s2, e2)`'s transformed form, stored
/// at `s1` when it fits in `[s1, e1)`. The "C" locale's form is the bytes
/// themselves; a named locale's is `LCMapStringA`'s sort key (inferred, as
/// [`_Strcoll`]); a failure is `INT_MAX` with `EINVAL`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Strxfrm(
    s1: GuestPtr<u8>,
    e1: GuestPtr<u8>,
    s2: GuestPtr<u8>,
    e2: GuestPtr<u8>,
    coll: GuestPtr<Collvec>,
) -> usize {
    let (n1, n2) = (span(s1, e1), span(s2, e2));
    let Some(name) = coll_name(coll) else {
        if n2 <= n1 {
            copy(s1, s2, n2);
        }
        return n2;
    };
    let lcid = imports::LocaleNameToLCID(name, 0);
    let need = imports::LCMapStringA(lcid, LCMAP_SORTKEY, s2, clamp(n2), GuestPtr::null(), 0);
    if need <= 0 {
        imports::_errno().write(EINVAL);
        return NLSCMPERROR as usize;
    }
    if need as usize <= n1 {
        imports::LCMapStringA(lcid, LCMAP_SORTKEY, s2, clamp(n2), s1, need);
    }
    need as usize
}
