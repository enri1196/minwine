//! `std::locale`, `locale::_Locimp`, `locale::facet` and
//! `codecvt<char, char, _Mbstatet>` (`xlocale`, D169).
//!
//! One `_Locimp` is the classic and the global locale; it holds our
//! `codecvt` facet at the index its `id` got from `_Id_cnt` at process
//! attach. A program's inlined `use_facet` finds it there, or makes one with
//! `_Getcat`. Since D881 the classic locale holds a "C" `ctype<char>` the
//! same way, and the `locale::id`s of seven more facets are exported.

use core::ffi::CStr;
use core::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize, Ordering};

use crt::abi::MbState;
use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::Ptr;

use crate::layout::{
    Codecvt, CodecvtVtbl, Ctype, CtypeVtbl, Ctypevec, Facet, FacetVtbl, Flag, Locale, LocaleId, Locimp, Obj, Yarn,
};
use crate::lock::Kind;
use crate::ptr::{GuestPtr, StaticObj, c_str, copy};
use crate::{alloc, except, imports, ptr};

/// `codecvt_base::noconv`.
const NOCONV: i32 = 3;
/// `_X_CTYPE` (`xlocinfo`: `LC_CTYPE`).
pub const X_CTYPE: usize = 2;
/// `_M_ALL` (`xlocinfo`): every category.
const M_ALL: i32 = 0x3F;
/// Facet index slots in the classic locale.
const FACETS: usize = 4;

/// `codecvt<char, char, _Mbstatet>::id` (a `locale::id`: one `size_t`).
#[unsafe(export_name = "?id@?$codecvt@DDU_Mbstatet@@@std@@2V0locale@2@A")]
pub static CODECVT_ID: AtomicUsize = AtomicUsize::new(0);

/// `locale::id::_Id_cnt`: the last facet index handed out.
#[unsafe(export_name = "?_Id_cnt@id@locale@std@@0HA")]
pub static ID_CNT: AtomicI32 = AtomicI32::new(0);

/// `ctype<char>::id` (D881): stamped at attach, like `codecvt`'s, for the
/// classic locale's `ctype<char>` facet.
#[unsafe(export_name = "?id@?$ctype@D@std@@2V0locale@2@A")]
pub static CTYPE_ID: AtomicUsize = AtomicUsize::new(0);

// The `locale::id`s of the facets whose code is the program's own, or not
// ours yet (D881). Each is one `size_t`, zero until `operator size_t`
// stamps it from `_Id_cnt` on first use (the header's protocol); what
// value Microsoft's msvcp140 holds in each after its attach is not
// observed.

/// `codecvt<wchar_t, char, _Mbstatet>::id`.
#[unsafe(export_name = "?id@?$codecvt@_WDU_Mbstatet@@@std@@2V0locale@2@A")]
pub static CODECVT_W_ID: AtomicUsize = AtomicUsize::new(0);
/// `collate<char>::id`.
#[unsafe(export_name = "?id@?$collate@D@std@@2V0locale@2@A")]
pub static COLLATE_ID: AtomicUsize = AtomicUsize::new(0);
/// `ctype<wchar_t>::id`.
#[unsafe(export_name = "?id@?$ctype@_W@std@@2V0locale@2@A")]
pub static CTYPE_W_ID: AtomicUsize = AtomicUsize::new(0);
/// `numpunct<char>::id`.
#[unsafe(export_name = "?id@?$numpunct@D@std@@2V0locale@2@A")]
pub static NUMPUNCT_ID: AtomicUsize = AtomicUsize::new(0);
/// `numpunct<wchar_t>::id`.
#[unsafe(export_name = "?id@?$numpunct@_W@std@@2V0locale@2@A")]
pub static NUMPUNCT_W_ID: AtomicUsize = AtomicUsize::new(0);
/// `time_put<char, ostreambuf_iterator<char>>::id` (its facet is
/// `timeput`'s).
#[unsafe(export_name = "?id@?$time_put@DV?$ostreambuf_iterator@DU?$char_traits@D@std@@@std@@@std@@2V0locale@2@A")]
pub static TIME_PUT_ID: AtomicUsize = AtomicUsize::new(0);

/// The classic `_Locimp`, the global one too, and its facet vector.
static LOCIMP: StaticObj<Locimp> = StaticObj::new();
static FACETVEC: StaticObj<[Obj<Facet>; FACETS]> = StaticObj::new();
static CODECVT: StaticObj<Codecvt> = StaticObj::new();
/// The classic locale's `ctype<char>` (D881).
static CTYPE: StaticObj<Ctype> = StaticObj::new();
/// The "C" locale's class table, ucrtbase's `__pctype_func()` at attach.
static CLASSIC_TABLE: Atomic<GuestPtr<u16>> = Atomic::zero();
/// The "C" locale's code page, `___lc_codepage_func()` at attach.
static CLASSIC_PAGE: AtomicU32 = AtomicU32::new(0);
/// The object `locale::classic()` returns.
static CLASSIC: StaticObj<Locale> = StaticObj::new();
/// The classic locale's name, which no yarn frees.
static NAME: &CStr = c"C";

fn facetvec() -> GuestPtr<Obj<Facet>> {
    FACETVEC.obj().cast()
}

/// The next facet index, under the locale lock.
fn next_id() -> usize {
    (ID_CNT.fetch_add(1, Ordering::Relaxed) + 1) as usize
}

impl Obj<Facet> {
    /// `facet(refs)` of a class whose vftable is `vt`.
    pub fn construct<V>(self, vt: GuestPtr<V>, refs: u32) {
        field!(*self, Facet.vfptr).write(vt.cast());
        field!(*self, Facet.myrefs).write(refs);
        field!(*self, Facet._pad0).write([0; _]);
    }

    /// `_Incref()`, through the facet's vftable.
    fn incref(self) {
        field!(self.vtbl(), FacetVtbl.incref).read().call(self, ());
    }

    /// `delete _Decref()`, through the facet's vftable.
    fn release(self) {
        if let Some(dead) = field!(self.vtbl(), FacetVtbl.decref).read().call(self, ()).some() {
            field!(dead.vtbl(), FacetVtbl.del).read().call(dead, (1,));
        }
    }

    /// Is it one of the classic locale's own, which are never freed?
    fn is_static(self) -> bool {
        self == LOCIMP.obj().base() || self == CODECVT.obj().base() || self == CTYPE.obj().base()
    }

    /// The scalar deleting destructor of a facet allocated with `malloc`.
    fn delete(self, flags: u32) {
        if flags & 2 != 0 {
            // `delete[]` of facets: not something a facet pointer does.
            guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
        }
        if flags & 1 != 0 && !self.is_static() {
            alloc::free(*self);
        }
    }
}

impl Obj<Locimp> {
    /// The facet at index `id`, if the locale has one there.
    fn facet(self, id: usize) -> Option<Obj<Facet>> {
        if id >= self.count() {
            return None;
        }
        field!(*self, Locimp.facetvec).read().add(id).read().some()
    }

    /// The length of the facet vector.
    fn count(self) -> usize {
        field!(*self, Locimp.facetcount).read() as usize
    }

    fn name(self) -> Obj<Yarn<u8>> {
        Obj::at(field!(*self, Locimp.name))
    }

    /// `~_Locimp()` of a heap `_Locimp`: each facet released, the vector and
    /// the name freed (`_Locimp_dtor`, under the locale lock).
    fn destroy(self) {
        let locale_lock = Kind::LOCALE.lock();
        let vec = field!(*self, Locimp.facetvec).read();
        for i in 0..self.count() {
            if let Some(f) = vec.add(i).read().some() {
                f.release();
            }
        }
        if vec != facetvec() {
            alloc::free(vec);
        }
        field!(*self, Locimp.facetvec).write(GuestPtr::null());
        field!(*self, Locimp.facetcount).write(0);
        drop(locale_lock);
        let name = field!(*self.name(), Yarn<u8>.myptr);
        if name.read() != c_str(NAME) {
            alloc::free(name.read());
        }
        name.write(GuestPtr::null());
    }

    /// `_Addfac(fac, id)`: under the locale lock, the vector grown to
    /// `id + 1` entries (at least `MINCAT`) if it is shorter, the new facet
    /// referenced, then the old one at `id` released, and the new one
    /// stored.
    fn add_facet(self, fac: Obj<Facet>, id: usize) {
        let locale_lock = Kind::LOCALE.lock();
        let count = self.count();
        let mut vec = field!(*self, Locimp.facetvec).read();
        if id >= count {
            let grown = id.saturating_add(1).max(MINCAT);
            let bytes = grown.saturating_mul(size_of::<Obj<Facet>>());
            let new: GuestPtr<Obj<Facet>> = if vec.is_null() || vec == facetvec() {
                // The classic locale's vector is static: copy it.
                let n = imports::malloc(bytes).cast();
                if !n.is_null() && !vec.is_null() {
                    copy(n, vec, count);
                }
                n
            } else {
                imports::realloc(vec.cast(), bytes).cast()
            };
            if new.is_null() {
                drop(locale_lock);
                except::bad_alloc();
            }
            for i in count..grown {
                new.add(i).write(Obj::null());
            }
            vec = new;
            field!(*self, Locimp.facetvec).write(vec);
            field!(*self, Locimp.facetcount).write(grown as Ptr);
        }
        fac.incref();
        let slot = vec.add(id);
        if let Some(old) = slot.read().some() {
            old.release();
        }
        slot.write(fac);
    }
}

impl Obj<Locale> {
    fn imp(self) -> Obj<Locimp> {
        field!(*self, Locale.ptr).read()
    }

    fn set_imp(self, imp: Obj<Locimp>) {
        field!(*self, Locale.ptr).write(imp);
    }

    /// `locale()`: the global locale.
    fn construct(self) {
        field!(*self, Locale.bases).write(0);
        self.set_imp(LOCIMP.obj());
        facet_incref(LOCIMP.obj().base());
    }

    /// `locale(const locale &)`.
    pub fn copy_construct(self, right: Obj<Locale>) {
        let imp = right.imp();
        field!(*self, Locale.bases).write(0);
        self.set_imp(imp);
        if !imp.is_null() {
            facet_incref(imp.base());
        }
    }

    /// `~locale()`: `delete _Ptr->_Decref()`.
    fn destroy(self) {
        if let Some(imp) = self.imp().some() {
            imp.base().release();
        }
    }

    /// `locale::operator=`.
    pub fn assign(self, right: Obj<Locale>) {
        let new = right.imp();
        if self.imp() != new {
            self.destroy();
            self.set_imp(new);
            if !new.is_null() {
                facet_incref(new.base());
            }
        }
    }

    /// `delete` of a `new locale`; null is nothing to do.
    pub fn delete(self) {
        if !self.is_null() {
            self.destroy();
            alloc::free(*self);
        }
    }

    /// `_C_str()`: the name of its `_Locimp`, or "" when it has none.
    pub fn name(self) -> GuestPtr<u8> {
        match self.some().and_then(|l| l.imp().some()) {
            Some(imp) => imp.name().c_str(),
            None => c_str(c""),
        }
    }
}

/// Build the classic locale (process attach, before the streams).
pub fn attach() {
    let locale_lock = Kind::LOCALE.lock();
    let id = next_id();
    CODECVT_ID.store(id, Ordering::Relaxed);
    let ctype_id = next_id();
    CTYPE_ID.store(ctype_id, Ordering::Relaxed);
    drop(locale_lock);
    let cvt = CODECVT.obj().base();
    // One reference: the classic locale's.
    cvt.construct(ptr::vt_codecvt(), 1);
    if id < FACETS {
        facetvec().add(id).write(cvt);
    }
    // D881: the classic `ctype<char>`, over the "C" table ucrtbase gives
    // now (a process starts in the "C" locale).
    CLASSIC_TABLE.store(imports::__pctype_func());
    CLASSIC_PAGE.store(imports::___lc_codepage_func(), Ordering::Relaxed);
    let ct = CTYPE.obj();
    ct.construct(1);
    if ctype_id < FACETS {
        facetvec().add(ctype_id).write(ct.base());
    }
    let imp = LOCIMP.obj();
    // References: `classic()`'s object and the global locale.
    imp.base().construct(ptr::vt_locimp(), 2);
    field!(*imp, Locimp.facetvec).write(facetvec());
    field!(*imp, Locimp.facetcount).write((id.max(ctype_id) + 1).min(FACETS) as Ptr);
    field!(*imp, Locimp.catmask).write(M_ALL);
    field!(*imp, Locimp.xparent).write(0);
    field!(*imp.name(), Yarn<u8>.myptr).write(c_str(NAME));
    field!(*imp.name(), Yarn<u8>.nul).write(0);
    CLASSIC.obj().set_imp(imp);
}

/// `void _Incref()` of a facet: `_MT_INCR` of `_Myrefs`. Exported since
/// D881.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Incref@facet@locale@std@@UEAAXXZ"))]
pub extern "C" fn facet_incref(this: Obj<Facet>) {
    field!(*this, Facet.myrefs).fetch_add(1);
}

/// `_Facet_base *_Decref()`: the facet when the count reaches zero.
/// Exported since D881.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ"))]
pub extern "C" fn facet_decref(this: Obj<Facet>) -> Obj<Facet> {
    if field!(*this, Facet.myrefs).fetch_sub(1) == 1 { this } else { Obj::null() }
}

/// `_Locimp`'s deleting destructor. The static classic one is never
/// freed; one `_New_Locimp` made (D906) releases its facets (`delete
/// facet->_Decref()`), its vector and its name first.
pub extern "C" fn locimp_del(this: Obj<Locimp>, flags: u32) -> Obj<Locimp> {
    if !this.base().is_static() {
        this.destroy();
    }
    this.base().delete(flags);
    this
}

/// `codecvt`'s deleting destructor.
pub extern "C" fn cvt_del(this: Obj<Facet>, flags: u32) -> Obj<Facet> {
    this.delete(flags);
    this
}

/// `do_always_noconv()`: true for `<char, char>`.
pub extern "C" fn cvt_true(_this: Obj<Codecvt>) -> bool {
    true
}

/// `do_max_length()` and `do_encoding()`: 1.
pub extern "C" fn cvt_one(_this: Obj<Codecvt>) -> i32 {
    1
}

/// `do_in` and `do_out` for `<char, char>`: nothing to convert.
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cvt_in(
    _this: Obj<Codecvt>,
    _state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    _last1: GuestPtr<u8>,
    mid1: GuestPtr<GuestPtr<u8>>,
    first2: GuestPtr<u8>,
    _last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    mid1.write(first1);
    mid2.write(first2);
    NOCONV
}

#[allow(clippy::too_many_arguments)]
pub extern "C" fn cvt_out(
    this: Obj<Codecvt>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    mid1: GuestPtr<GuestPtr<u8>>,
    first2: GuestPtr<u8>,
    last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    cvt_in(this, state, first1, last1, mid1, first2, last2, mid2)
}

/// `do_unshift`: no termination sequence.
pub extern "C" fn cvt_unshift(
    _this: Obj<Codecvt>,
    _state: GuestPtr<MbState>,
    first2: GuestPtr<u8>,
    _last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    mid2.write(first2);
    NOCONV
}

/// `do_length`: one byte per character, at most `INT_MAX`.
pub extern "C" fn cvt_length(
    _this: Obj<Codecvt>,
    _state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    count: usize,
) -> i32 {
    let dist = (last1.addr().wrapping_sub(first1.addr()) as i64).clamp(0, i64::from(i32::MAX));
    count.min(dist as usize) as i32
}

/// `size_t locale::id::operator size_t()` (D796): the facet index of the
/// `locale::id` at `this`, handed out from `_Id_cnt` under the locale
/// lock on first use, as `codecvt::id` got its own at attach. Inferred
/// from the header's `id` (one `size_t`, zero until stamped) and
/// `_Id_cnt`; the stamping is not observed on Windows.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??Bid@locale@std@@QEAA_KXZ"))]
pub extern "C" fn id_index(this: Obj<LocaleId>) -> usize {
    let id = field!(*this, LocaleId.id);
    if id.load() == 0 {
        let _locale_lock = Kind::LOCALE.lock();
        if id.load() == 0 {
            id.store(next_id() as Ptr);
        }
    }
    id.load() as usize
}

/// `static const locale& locale::classic()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?classic@locale@std@@SAAEBV12@XZ"))]
pub extern "C" fn classic() -> Obj<Locale> {
    CLASSIC.obj()
}

/// `static _Locimp* locale::_Getgloballocale()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ"))]
pub extern "C" fn get_global_locale() -> Obj<Locimp> {
    LOCIMP.obj()
}

/// `new locale`: a heap block from ucrtbase's `malloc`, as `operator new`
/// gives; `bad_alloc` if there is none.
pub fn new() -> Obj<Locale> {
    let l = alloc::object::<Locale>().unwrap_or_else(|| except::bad_alloc());
    l.construct();
    l
}

/// The `codecvt<char, char, _Mbstatet>` facet of the locale `l`, or our own
/// when it has none (the `_Getcat` facet would be the same).
pub fn codecvt_of(l: Obj<Locale>) -> Obj<Codecvt> {
    match l.imp().some().and_then(|imp| imp.facet(CODECVT_ID.load(Ordering::Relaxed))) {
        Some(f) => Obj::at(f.cast()),
        None => CODECVT.obj(),
    }
}

/// `static size_t codecvt::_Getcat(const locale::facet **ppf, const locale *ploc)`:
/// a new facet for `*ppf` if it is null; the category `_X_CTYPE`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Getcat@?$codecvt@DDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")
)]
pub extern "C" fn codecvt_getcat(ppf: GuestPtr<Obj<Facet>>, _ploc: Obj<Locale>) -> usize {
    if !ppf.is_null() && ppf.read().is_null() {
        let f = alloc::object::<Facet>().unwrap_or_else(|| except::bad_alloc());
        f.construct(ptr::vt_codecvt(), 0);
        ppf.write(f);
    }
    X_CTYPE
}

/// `bool codecvt_base::always_noconv() const`: `do_always_noconv()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?always_noconv@codecvt_base@std@@QEBA_NXZ"))]
pub extern "C" fn always_noconv(this: Obj<Codecvt>) -> bool {
    this.always_noconv()
}

/// `codecvt::in(state, first1, last1, mid1, first2, last2, mid2)`: `do_in`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?in@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_in(
    this: Obj<Codecvt>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    mid1: GuestPtr<GuestPtr<u8>>,
    first2: GuestPtr<u8>,
    last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    let args = (state, first1, last1, mid1, first2, last2, mid2);
    field!(this.vtbl(), CodecvtVtbl<Codecvt>.do_in).read().call(this, args)
}

/// `codecvt::out(...)`: `do_out`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?out@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_out(
    this: Obj<Codecvt>,
    state: GuestPtr<MbState>,
    first1: GuestPtr<u8>,
    last1: GuestPtr<u8>,
    mid1: GuestPtr<GuestPtr<u8>>,
    first2: GuestPtr<u8>,
    last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    let args = (state, first1, last1, mid1, first2, last2, mid2);
    field!(this.vtbl(), CodecvtVtbl<Codecvt>.do_out).read().call(this, args)
}

/// `codecvt::unshift(state, first2, last2, mid2)`: `do_unshift`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?unshift@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z")
)]
pub extern "C" fn codecvt_unshift(
    this: Obj<Codecvt>,
    state: GuestPtr<MbState>,
    first2: GuestPtr<u8>,
    last2: GuestPtr<u8>,
    mid2: GuestPtr<GuestPtr<u8>>,
) -> i32 {
    field!(this.vtbl(), CodecvtVtbl<Codecvt>.unshift).read().call(this, (state, first2, last2, mid2))
}

impl Obj<Codecvt> {
    /// `always_noconv()`: `do_always_noconv()`.
    pub fn always_noconv(self) -> bool {
        self == CODECVT.obj() || field!(self.vtbl(), CodecvtVtbl<Codecvt>.always_noconv).read().call(self, ()).get()
    }
}

// ------------------------------------------------------------ D881

/// The deleting destructor of the facets made here (`facet` itself,
/// `ctype<char>`, `time_put<char>`): `malloc` blocks, freed unless static.
pub extern "C" fn facet_del(this: Obj<Facet>, flags: u32) -> Obj<Facet> {
    this.delete(flags);
    this
}

/// `locale::facet::facet(size_t refs)`: the facet vftable and `_Myrefs`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0facet@locale@std@@IEAA@_K@Z"))]
pub extern "C" fn facet_ctor(this: Obj<Facet>, refs: usize) -> Obj<Facet> {
    field!(*this, Facet.vfptr).write(ptr::vt_facet());
    field!(*this, Facet.myrefs).write(refs as u32);
    this
}

/// `locale::facet::~facet()`: the facet vftable back; nothing to free.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1facet@locale@std@@MEAA@XZ"))]
pub extern "C" fn facet_dtor(this: Obj<Facet>) {
    field!(*this, Facet.vfptr).write(ptr::vt_facet());
}

/// `static _Locimp *locale::_Init(bool do_incref)`: the global locale's
/// `_Locimp` (here the classic one), with one more reference if asked; the
/// inlined `locale()` constructor calls it with `true`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z"))]
pub extern "C" fn locale_init(do_incref: Flag) -> Obj<Locimp> {
    let imp = LOCIMP.obj();
    if do_incref.get() {
        facet_incref(imp.base());
    }
    imp
}

impl Obj<Ctype> {
    /// A `ctype<char>` of the "C" locale, with `refs` references: the classic
    /// table, not owned (`_Delfl` 0), and no locale name.
    fn construct(self, refs: u32) {
        self.base().construct(ptr::vt_ctype(), refs);
        let v = field!(*self, Ctype.ctype);
        field!(v, Ctypevec.page).write(CLASSIC_PAGE.load(Ordering::Relaxed));
        field!(v, Ctypevec._pad0).write([0; _]);
        field!(v, Ctypevec.table).write(CLASSIC_TABLE.load());
        field!(v, Ctypevec.delfl).write(0);
        field!(v, Ctypevec._pad1).write([0; _]);
        field!(v, Ctypevec.localename).write(GuestPtr::null());
    }
}

/// The bytes of `[first, last)`; none when `last` is not after `first`.
pub fn span(first: GuestPtr<u8>, last: GuestPtr<u8>) -> usize {
    last.addr().saturating_sub(first.addr()) as usize
}

/// Map each byte of `[first, last)` in place; `last` back.
fn map_range(first: GuestPtr<u8>, last: GuestPtr<u8>, f: fn(&u8) -> u8) -> GuestPtr<u8> {
    for i in 0..span(first, last) {
        first.add(i).write(f(&first.add(i).read()));
    }
    last
}

/// Copy `[first, last)` to `dest` unchanged; `last` back.
fn copy_range(first: GuestPtr<u8>, last: GuestPtr<u8>, dest: GuestPtr<u8>) -> GuestPtr<u8> {
    copy(dest, first, span(first, last));
    last
}

/// `ctype<char>::do_tolower(char *first, const char *last) const`: `_Tolower`
/// of the "C" locale, ASCII letters only, as the three below.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_tolower@?$ctype@D@std@@MEBAPEBDPEADPEBD@Z"))]
pub extern "C" fn ct_tolower_range(_this: Obj<Ctype>, first: GuestPtr<u8>, last: GuestPtr<u8>) -> GuestPtr<u8> {
    map_range(first, last, u8::to_ascii_lowercase)
}

/// `ctype<char>::do_tolower(char) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_tolower@?$ctype@D@std@@MEBADD@Z"))]
pub extern "C" fn ct_tolower(_this: Obj<Ctype>, c: u8) -> u8 {
    c.to_ascii_lowercase()
}

/// `ctype<char>::do_toupper(char *first, const char *last) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_toupper@?$ctype@D@std@@MEBAPEBDPEADPEBD@Z"))]
pub extern "C" fn ct_toupper_range(_this: Obj<Ctype>, first: GuestPtr<u8>, last: GuestPtr<u8>) -> GuestPtr<u8> {
    map_range(first, last, u8::to_ascii_uppercase)
}

/// `ctype<char>::do_toupper(char) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_toupper@?$ctype@D@std@@MEBADD@Z"))]
pub extern "C" fn ct_toupper(_this: Obj<Ctype>, c: u8) -> u8 {
    c.to_ascii_uppercase()
}

/// `ctype<char>::do_widen(const char *first, const char *last, char *dest)
/// const`: the bytes as they are ([facet.ctype.char.virtuals]).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_widen@?$ctype@D@std@@MEBAPEBDPEBD0PEAD@Z"))]
pub extern "C" fn ct_widen_range(
    _this: Obj<Ctype>,
    first: GuestPtr<u8>,
    last: GuestPtr<u8>,
    dest: GuestPtr<u8>,
) -> GuestPtr<u8> {
    copy_range(first, last, dest)
}

/// `ctype<char>::do_widen(char) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_widen@?$ctype@D@std@@MEBADD@Z"))]
pub extern "C" fn ct_widen(_this: Obj<Ctype>, c: u8) -> u8 {
    c
}

/// `ctype<char>::do_narrow(const char *first, const char *last, char dflt,
/// char *dest) const`: the bytes as they are.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_narrow@?$ctype@D@std@@MEBAPEBDPEBD0DPEAD@Z"))]
pub extern "C" fn ct_narrow_range(
    _this: Obj<Ctype>,
    first: GuestPtr<u8>,
    last: GuestPtr<u8>,
    _dflt: u8,
    dest: GuestPtr<u8>,
) -> GuestPtr<u8> {
    copy_range(first, last, dest)
}

/// `ctype<char>::do_narrow(char, char dflt) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_narrow@?$ctype@D@std@@MEBADDD@Z"))]
pub extern "C" fn ct_narrow(_this: Obj<Ctype>, c: u8, _dflt: u8) -> u8 {
    c
}

/// `static size_t ctype<char>::_Getcat(const locale::facet **ppf, const
/// locale *ploc)`: a new "C" `ctype<char>` with no references for `*ppf`
/// if it is null (every locale here is the classic one); the category
/// `_X_CTYPE`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Getcat@?$ctype@D@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")
)]
pub extern "C" fn ctype_getcat(ppf: GuestPtr<Obj<Facet>>, _ploc: Obj<Locale>) -> usize {
    if !ppf.is_null() && ppf.read().is_null() {
        let f = alloc::object::<Ctype>().unwrap_or_else(|| except::bad_alloc());
        f.construct(0);
        ppf.write(f.base());
    }
    X_CTYPE
}

/// `char ctype<char>::tolower(char) const`: `do_tolower`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?tolower@?$ctype@D@std@@QEBADD@Z"))]
pub extern "C" fn ctype_tolower(this: Obj<Ctype>, c: u8) -> u8 {
    field!(this.vtbl(), CtypeVtbl.tolower).read().call(this, (c,))
}

/// `const char *ctype<char>::tolower(char *first, const char *last) const`:
/// `do_tolower`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?tolower@?$ctype@D@std@@QEBAPEBDPEADPEBD@Z"))]
pub extern "C" fn ctype_tolower_range(this: Obj<Ctype>, first: GuestPtr<u8>, last: GuestPtr<u8>) -> GuestPtr<u8> {
    field!(this.vtbl(), CtypeVtbl.tolower_range).read().call(this, (first, last))
}

// ------------------------------------------------------------ D906

/// The minimum length of a `_Locimp`'s facet vector once a facet is added
/// (`MINCAT`, inferred from the STL's `locale.cpp`).
const MINCAT: usize = 40;

/// `static _Locimp *_Locimp::_New_Locimp(const _Locimp &right)`: a copy
/// on the heap (`new _Locimp(right)`, inferred from the header's copy
/// constructor and the STL's `_Locimp_ctor`): one reference, `right`'s
/// category mask, `_Xparent` and name, and its facet vector copied with a
/// reference to each facet. minwine's classic locale is copied like any
/// other: it holds the facets it was built with.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z"))]
pub extern "C" fn new_locimp(right: Obj<Locimp>) -> Obj<Locimp> {
    let imp = alloc::zeroed_object::<Locimp>().unwrap_or_else(|| except::bad_alloc());
    imp.base().construct(ptr::vt_locimp(), 1);
    let locale_lock = Kind::LOCALE.lock();
    let count = right.count();
    if count != 0 {
        let vec: GuestPtr<Obj<Facet>> = imports::malloc(count.saturating_mul(size_of::<Obj<Facet>>())).cast();
        if vec.is_null() {
            drop(locale_lock);
            alloc::free(*imp);
            except::bad_alloc();
        }
        for i in 0..count {
            let f = right.facet(i);
            vec.add(i).write(f.unwrap_or(Obj::null()));
            if let Some(f) = f {
                f.incref();
            }
        }
        field!(*imp, Locimp.facetvec).write(vec);
    }
    field!(*imp, Locimp.facetcount).write(count as Ptr);
    drop(locale_lock);
    field!(*imp, Locimp.catmask).write(field!(*right, Locimp.catmask).read());
    field!(*imp, Locimp.xparent).write(field!(*right, Locimp.xparent).read());
    imp.name().assign(right.name().c_str());
    imp
}

/// `static void _Locimp::_Locimp_Addfac(_Locimp *, locale::facet *, size_t
/// id)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Locimp_Addfac@_Locimp@locale@std@@CAXPEAV123@PEAVfacet@23@_K@Z")
)]
pub extern "C" fn locimp_addfac(this: Obj<Locimp>, fac: Obj<Facet>, id: usize) {
    this.add_facet(fac, id);
}

/// `_Facet_base`'s pure `_Incref` and `_Decref`: vcruntime's `_purecall`.
pub extern "C" fn pure_virtual(_this: Obj<Facet>) {
    imports::_purecall();
}

// ------------------------------------------------------------ D911

/// `void locale::_Locimp::_Addfac(locale::facet *, size_t id)`: the member
/// form of [`locimp_addfac`].
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Addfac@_Locimp@locale@std@@AEAAXPEAVfacet@23@_K@Z"))]
pub extern "C" fn locimp_addfac_member(this: Obj<Locimp>, fac: Obj<Facet>, id: usize) {
    this.add_facet(fac, id);
}

/// `char ctype<char>::widen(char) const`: `do_widen`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?widen@?$ctype@D@std@@QEBADD@Z"))]
pub extern "C" fn ctype_widen(this: Obj<Ctype>, c: u8) -> u8 {
    field!(this.vtbl(), CtypeVtbl.widen).read().call(this, (c,))
}
