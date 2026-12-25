//! `std::locale`, `locale::_Locimp`, `locale::facet` and
//! `codecvt<char, char, _Mbstatet>` (`xlocale`, D169).
//!
//! One `_Locimp` is the classic and the global locale; it holds our
//! `codecvt` facet at the index its `id` got from `_Id_cnt` at process
//! attach. A program's inlined `use_facet` finds it there, or makes one with
//! `_Getcat`. Since D881 the classic locale holds a "C" `ctype<char>` the
//! same way, and the `locale::id`s of seven more facets are exported.

use core::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize, Ordering};

use guest_common::field;
use guest_common::ptr::{GuestPtr, PTR_BYTES, atomic_add_i32, read_ptr, read_u8, write_ptr, write_u8};
use nt_types::{Ptr, narrow, wide};

use crate::layout::{Ctype, CtypeSlot, Ctypevec, Facet, FacetSlot, Locale, Locimp, Slot, Yarn, vfn};
use crate::{except, imports, lock, ptr};

/// `codecvt_base::noconv`.
const NOCONV: i32 = 3;
/// `_X_CTYPE` (`xlocinfo`: `LC_CTYPE`).
const X_CTYPE: u64 = 2;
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

// The static objects, in atomic words of each class's size and alignment.
const LOCIMP_WORDS: usize = size_of::<Locimp>() / 8;
const FACET_WORDS: usize = size_of::<Facet>() / 8;
const LOCALE_WORDS: usize = size_of::<Locale>() / 8;
const CTYPE_WORDS: usize = size_of::<Ctype>() / 8;
const _: () = {
    assert!(size_of::<[AtomicU64; LOCIMP_WORDS]>() == size_of::<Locimp>());
    assert!(size_of::<[AtomicU64; FACET_WORDS]>() == size_of::<Facet>());
    assert!(size_of::<[AtomicU64; LOCALE_WORDS]>() == size_of::<Locale>());
    assert!(size_of::<[AtomicU64; CTYPE_WORDS]>() == size_of::<Ctype>());
    assert!(align_of::<AtomicU64>() >= align_of::<Locimp>());
};

static LOCIMP: [AtomicU64; LOCIMP_WORDS] = [const { AtomicU64::new(0) }; LOCIMP_WORDS];
static FACETVEC: [AtomicUsize; FACETS] = [const { AtomicUsize::new(0) }; FACETS];
static CODECVT: [AtomicU64; FACET_WORDS] = [const { AtomicU64::new(0) }; FACET_WORDS];
/// The classic locale's `ctype<char>` (D881).
static CTYPE: [AtomicU64; CTYPE_WORDS] = [const { AtomicU64::new(0) }; CTYPE_WORDS];
/// The "C" locale's class table, ucrtbase's `__pctype_func()` at attach.
static CLASSIC_TABLE: AtomicU64 = AtomicU64::new(0);
/// The "C" locale's code page, `___lc_codepage_func()` at attach.
static CLASSIC_PAGE: AtomicU64 = AtomicU64::new(0);
/// The object `locale::classic()` returns.
static CLASSIC: [AtomicU64; LOCALE_WORDS] = [const { AtomicU64::new(0) }; LOCALE_WORDS];
static NAME: [u8; 2] = *b"C\0";

fn locimp() -> u64 {
    LOCIMP.as_ptr() as u64
}

fn facet(f: u64) -> GuestPtr<Facet> {
    GuestPtr::new(f)
}

fn loc(l: u64) -> GuestPtr<Locale> {
    GuestPtr::new(l)
}

/// The `locale::_Locimp` a locale's `_Ptr` holds.
fn imp_of(l: u64) -> GuestPtr<Locimp> {
    GuestPtr::new(field!(loc(l), Locale.ptr).get())
}

fn our_codecvt() -> u64 {
    CODECVT.as_ptr() as u64
}

fn our_ctype() -> u64 {
    CTYPE.as_ptr() as u64
}

/// Build the classic locale (process attach, before the streams).
pub fn attach() {
    lock::enter(0);
    let id = ID_CNT.fetch_add(1, Ordering::Relaxed) + 1;
    CODECVT_ID.store(id as usize, Ordering::Relaxed);
    let ctype_id = ID_CNT.fetch_add(1, Ordering::Relaxed) + 1;
    CTYPE_ID.store(ctype_id as usize, Ordering::Relaxed);
    lock::leave(0);
    let id = id as usize;
    let cvt = our_codecvt();
    field!(facet(cvt), Facet.vfptr).put(ptr::vt_codecvt());
    // One reference: the classic locale's.
    field!(facet(cvt), Facet.myrefs).write(1);
    if id < FACETS {
        FACETVEC[id].store(cvt as usize, Ordering::Relaxed);
    }
    // D881: the classic `ctype<char>`, over the "C" table ucrtbase gives
    // now (a process starts in the "C" locale).
    CLASSIC_TABLE.store(wide(imports::__pctype_func()), Ordering::Relaxed);
    CLASSIC_PAGE.store(u64::from(imports::___lc_codepage_func()), Ordering::Relaxed);
    let ct = our_ctype();
    ctype_init(ct, 1);
    let ctype_id = ctype_id as usize;
    if ctype_id < FACETS {
        FACETVEC[ctype_id].store(ct as usize, Ordering::Relaxed);
    }
    let id = id.max(ctype_id);
    let imp = GuestPtr::<Locimp>::new(locimp());
    let base = field!(imp, Locimp.facet);
    field!(base, Facet.vfptr).put(ptr::vt_locimp());
    // References: `classic()`'s object and the global locale.
    field!(base, Facet.myrefs).write(2);
    field!(imp, Locimp.facetvec).put(FACETVEC.as_ptr() as u64);
    field!(imp, Locimp.facetcount).put((id + 1).min(FACETS) as u64);
    field!(imp, Locimp.catmask).write(M_ALL);
    field!(imp, Locimp.xparent).write(0);
    let name = field!(imp, Locimp.name);
    field!(name, Yarn.myptr).put(NAME.as_ptr() as u64);
    field!(name, Yarn.nul).write(0);
    field!(loc(classic()), Locale.ptr).put(imp.addr());
}

/// `void _Incref()` of a facet: `_MT_INCR` of `_Myrefs`. Exported since
/// D881.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Incref@facet@locale@std@@UEAAXXZ"))]
pub extern "C" fn facet_incref(this: u64) {
    atomic_add_i32(field!(facet(this), Facet.myrefs).addr(), 1);
}

/// `_Facet_base *_Decref()`: the facet when the count reaches zero.
/// Exported since D881.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ"))]
pub extern "C" fn facet_decref(this: u64) -> u64 {
    if atomic_add_i32(field!(facet(this), Facet.myrefs).addr(), -1) == 0 { this } else { 0 }
}

fn is_static(this: u64) -> bool {
    this == locimp() || this == our_codecvt() || this == our_ctype()
}

/// The scalar deleting destructor of a facet allocated with `malloc`.
fn facet_delete(this: u64, flags: u32) -> u64 {
    if flags & 2 != 0 {
        // `delete[]` of facets: not something a facet pointer does.
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
    if flags & 1 != 0 && !is_static(this) {
        imports::free(this);
    }
    this
}

/// `_Locimp`'s deleting destructor. The static classic one is never
/// freed; one `_New_Locimp` made (D906) releases its facets (`delete
/// facet->_Decref()`), its vector and its name first.
pub extern "C" fn locimp_del(this: u64, flags: u32) -> u64 {
    if !is_static(this) {
        locimp_tidy(this);
    }
    facet_delete(this, flags)
}

/// `codecvt`'s deleting destructor.
pub extern "C" fn cvt_del(this: u64, flags: u32) -> u64 {
    facet_delete(this, flags)
}

/// `do_always_noconv()`: true for `<char, char>`.
pub extern "C" fn cvt_true(_this: u64) -> u8 {
    1
}

/// `do_max_length()` and `do_encoding()`: 1.
pub extern "C" fn cvt_one(_this: u64) -> i32 {
    1
}

/// `do_in` and `do_out` for `<char, char>`: nothing to convert.
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cvt_in(_t: u64, _s: u64, first1: u64, _l1: u64, mid1: u64, first2: u64, _l2: u64, mid2: u64) -> i32 {
    write_ptr(mid1, first1);
    write_ptr(mid2, first2);
    NOCONV
}

#[allow(clippy::too_many_arguments)]
pub extern "C" fn cvt_out(t: u64, s: u64, first1: u64, l1: u64, mid1: u64, first2: u64, l2: u64, mid2: u64) -> i32 {
    cvt_in(t, s, first1, l1, mid1, first2, l2, mid2)
}

/// `do_unshift`: no termination sequence.
pub extern "C" fn cvt_unshift(_t: u64, _s: u64, first2: u64, _l2: u64, mid2: u64) -> i32 {
    write_ptr(mid2, first2);
    NOCONV
}

/// `do_length`: one byte per character, at most `INT_MAX`.
pub extern "C" fn cvt_length(_t: u64, _s: u64, first1: u64, last1: u64, count: u64) -> i32 {
    let dist = (last1.wrapping_sub(first1) as i64).clamp(0, i32::MAX as i64) as u64;
    count.min(dist) as i32
}

/// `size_t locale::id::operator size_t()` (D796): the facet index of the
/// `locale::id` at `this`, handed out from `_Id_cnt` under the locale
/// lock on first use, as `codecvt::id` got its own at attach. Inferred
/// from the header's `id` (one `size_t`, zero until stamped) and
/// `_Id_cnt`; the stamping is not observed on Windows.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??Bid@locale@std@@QEAA_KXZ"))]
pub extern "C" fn id_index(this: u64) -> u64 {
    let id = GuestPtr::<Ptr>::new(this);
    let v = id.get();
    if v != 0 {
        return v;
    }
    lock::enter(0);
    let mut v = id.get();
    if v == 0 {
        v = (ID_CNT.fetch_add(1, Ordering::Relaxed) + 1) as u64;
        id.put(v);
    }
    lock::leave(0);
    v
}

/// `static const locale& locale::classic()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?classic@locale@std@@SAAEBV12@XZ"))]
pub extern "C" fn classic() -> u64 {
    CLASSIC.as_ptr() as u64
}

/// `static _Locimp* locale::_Getgloballocale()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ"))]
pub extern "C" fn get_global_locale() -> u64 {
    locimp()
}

/// `locale()` into the object at `dst`: the global locale.
pub fn init(dst: u64) {
    field!(loc(dst), Locale.bases).put(0);
    field!(loc(dst), Locale.ptr).put(locimp());
    facet_incref(locimp());
}

/// `locale(const locale&)` into `dst`.
pub fn copy(dst: u64, src: u64) {
    let p = field!(loc(src), Locale.ptr).get();
    field!(loc(dst), Locale.bases).put(0);
    field!(loc(dst), Locale.ptr).put(p);
    if p != 0 {
        facet_incref(p);
    }
}

/// `~locale()`: `delete _Ptr->_Decref()`.
pub fn destroy(l: u64) {
    let p = field!(loc(l), Locale.ptr).get();
    if p == 0 {
        return;
    }
    release(p);
}

/// `locale::operator=`.
pub fn assign(dst: u64, src: u64) {
    let old = field!(loc(dst), Locale.ptr).get();
    let new = field!(loc(src), Locale.ptr).get();
    if old != new {
        destroy(dst);
        field!(loc(dst), Locale.ptr).put(new);
        if new != 0 {
            facet_incref(new);
        }
    }
}

/// `new locale`: a heap block from ucrtbase's `malloc`, as `operator new`
/// gives; `bad_alloc` if there is none.
pub fn new() -> u64 {
    let p = wide(imports::malloc(size_of::<Locale>() as u64));
    if p == 0 {
        except::bad_alloc();
    }
    init(p);
    p
}

/// `delete` of a `new locale`.
pub fn delete(p: u64) {
    if p != 0 {
        destroy(p);
        imports::free(p);
    }
}

/// The `codecvt<char, char, _Mbstatet>` facet of the locale at `loc`, or
/// our own when it has none (the `_Getcat` facet would be the same).
pub fn codecvt_of(l: u64) -> u64 {
    let imp = imp_of(l);
    let id = CODECVT_ID.load(Ordering::Relaxed) as u64;
    if !imp.is_null() && id < field!(imp, Locimp.facetcount).get() {
        let f = GuestPtr::<Ptr>::new(field!(imp, Locimp.facetvec).get()).add(id as usize).get();
        if f != 0 {
            return f;
        }
    }
    our_codecvt()
}

/// `static size_t codecvt::_Getcat(const locale::facet **ppf, const locale *ploc)`:
/// a new facet for `*ppf` if it is null; the category `_X_CTYPE`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Getcat@?$codecvt@DDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")
)]
pub extern "C" fn codecvt_getcat(ppf: u64, _ploc: u64) -> u64 {
    if ppf != 0 && read_ptr(ppf) == 0 {
        let f = wide(imports::malloc(size_of::<Facet>() as u64));
        if f == 0 {
            except::bad_alloc();
        }
        field!(facet(f), Facet.vfptr).put(ptr::vt_codecvt());
        field!(facet(f), Facet.myrefs).write(0);
        write_ptr(ppf, f);
    }
    X_CTYPE
}

/// `bool codecvt_base::always_noconv() const`: `do_always_noconv()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?always_noconv@codecvt_base@std@@QEBA_NXZ"))]
pub extern "C" fn always_noconv(this: u64) -> u8 {
    u8::from(ptr::member_byte(vfn(this, FacetSlot::AlwaysNoconv), this) != 0)
}

/// `do_in` or `do_out`, at `f`, of the facet in `a[0]`.
pub fn convert(f: u64, a: [u64; 8]) -> i32 {
    let [t, s, f1, l1, m1, f2, l2, m2] = a;
    ptr::member_convert(f, t, narrow(s), narrow(f1), narrow(l1), narrow(m1), narrow(f2), narrow(l2), narrow(m2))
}

/// `codecvt::in(state, first1, last1, mid1, first2, last2, mid2)`: `do_in`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?in@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_in(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    convert(vfn(t, FacetSlot::In), [t, s, f1, l1, m1, f2, l2, m2])
}

/// `codecvt::out(...)`: `do_out`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?out@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")
)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_out(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    convert(vfn(t, FacetSlot::Out), [t, s, f1, l1, m1, f2, l2, m2])
}

/// `codecvt::unshift(state, first2, last2, mid2)`: `do_unshift`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?unshift@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z")
)]
pub extern "C" fn codecvt_unshift(t: u64, s: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    ptr::member_unshift(vfn(t, FacetSlot::Unshift), t, narrow(s), narrow(f2), narrow(l2), narrow(m2))
}

/// Whether the facet's `always_noconv()` holds.
pub fn noconv(cvt: u64) -> bool {
    cvt == our_codecvt() || always_noconv(cvt) != 0
}

// ------------------------------------------------------------ D881

/// The deleting destructor of the facets made here (`facet` itself,
/// `ctype<char>`, `time_put<char>`): `malloc` blocks, freed unless static.
pub extern "C" fn facet_del(this: u64, flags: u32) -> u64 {
    facet_delete(this, flags)
}

/// `locale::facet::facet(size_t refs)`: the facet vftable and `_Myrefs`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0facet@locale@std@@IEAA@_K@Z"))]
pub extern "C" fn facet_ctor(this: u64, refs: u64) -> u64 {
    field!(facet(this), Facet.vfptr).put(ptr::vt_facet());
    field!(facet(this), Facet.myrefs).write(refs as u32);
    this
}

/// `locale::facet::~facet()`: the facet vftable back; nothing to free.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1facet@locale@std@@MEAA@XZ"))]
pub extern "C" fn facet_dtor(this: u64) {
    field!(facet(this), Facet.vfptr).put(ptr::vt_facet());
}

/// `static _Locimp *locale::_Init(bool do_incref)`: the global locale's
/// `_Locimp` (here the classic one), with one more reference if asked; the
/// inlined `locale()` constructor calls it with `true`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z"))]
pub extern "C" fn locale_init(do_incref: u64) -> u64 {
    let p = locimp();
    if do_incref as u8 != 0 {
        facet_incref(p);
    }
    p
}

/// A `ctype<char>` of the "C" locale at `f`, with `refs` references: the
/// classic table, not owned (`_Delfl` 0), and no locale name.
fn ctype_init(f: u64, refs: u32) {
    let c = GuestPtr::<Ctype>::new(f);
    let base = field!(c, Ctype.facet);
    field!(base, Facet.vfptr).put(ptr::vt_ctype());
    field!(base, Facet.myrefs).write(refs);
    field!(base, Facet._pad0).write([0; _]);
    let v = field!(c, Ctype.ctype);
    field!(v, Ctypevec.page).write(CLASSIC_PAGE.load(Ordering::Relaxed) as u32);
    field!(v, Ctypevec._pad0).write([0; _]);
    field!(v, Ctypevec.table).put(CLASSIC_TABLE.load(Ordering::Relaxed));
    field!(v, Ctypevec.delfl).write(0);
    field!(v, Ctypevec._pad1).write([0; _]);
    field!(v, Ctypevec.localename).put(0);
}

/// `_Tolower` and `_Toupper` of the "C" locale: ASCII letters only.
fn c_lower(c: u8) -> u8 {
    c.to_ascii_lowercase()
}

fn c_upper(c: u8) -> u8 {
    c.to_ascii_uppercase()
}

/// Map each byte of `[first, last)` in place; `last` back.
fn map_range(first: u64, last: u64, f: fn(u8) -> u8) -> u64 {
    let mut p = first;
    while p < last {
        write_u8(p, f(read_u8(p)));
        p += 1;
    }
    last
}

/// Copy `[first, last)` to `dest` unchanged; `last` back.
fn copy_range(first: u64, last: u64, dest: u64) -> u64 {
    if last > first {
        guest_common::ptr::copy(dest, first, last - first);
    }
    last
}

/// `ctype<char>::do_tolower(char *first, const char *last) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_tolower@?$ctype@D@std@@MEBAPEBDPEADPEBD@Z"))]
pub extern "C" fn ct_tolower_range(_this: u64, first: u64, last: u64) -> u64 {
    map_range(first, last, c_lower)
}

/// `ctype<char>::do_tolower(char) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_tolower@?$ctype@D@std@@MEBADD@Z"))]
pub extern "C" fn ct_tolower(_this: u64, c: u64) -> u8 {
    c_lower(c as u8)
}

/// `ctype<char>::do_toupper(char *first, const char *last) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_toupper@?$ctype@D@std@@MEBAPEBDPEADPEBD@Z"))]
pub extern "C" fn ct_toupper_range(_this: u64, first: u64, last: u64) -> u64 {
    map_range(first, last, c_upper)
}

/// `ctype<char>::do_toupper(char) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_toupper@?$ctype@D@std@@MEBADD@Z"))]
pub extern "C" fn ct_toupper(_this: u64, c: u64) -> u8 {
    c_upper(c as u8)
}

/// `ctype<char>::do_widen(const char *first, const char *last, char *dest)
/// const`: the bytes as they are ([facet.ctype.char.virtuals]).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_widen@?$ctype@D@std@@MEBAPEBDPEBD0PEAD@Z"))]
pub extern "C" fn ct_widen_range(_this: u64, first: u64, last: u64, dest: u64) -> u64 {
    copy_range(first, last, dest)
}

/// `ctype<char>::do_widen(char) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_widen@?$ctype@D@std@@MEBADD@Z"))]
pub extern "C" fn ct_widen(_this: u64, c: u64) -> u8 {
    c as u8
}

/// `ctype<char>::do_narrow(const char *first, const char *last, char dflt,
/// char *dest) const`: the bytes as they are.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_narrow@?$ctype@D@std@@MEBAPEBDPEBD0DPEAD@Z"))]
pub extern "C" fn ct_narrow_range(_this: u64, first: u64, last: u64, _dflt: u64, dest: u64) -> u64 {
    copy_range(first, last, dest)
}

/// `ctype<char>::do_narrow(char, char dflt) const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?do_narrow@?$ctype@D@std@@MEBADDD@Z"))]
pub extern "C" fn ct_narrow(_this: u64, c: u64, _dflt: u64) -> u8 {
    c as u8
}

/// `static size_t ctype<char>::_Getcat(const locale::facet **ppf, const
/// locale *ploc)`: a new "C" `ctype<char>` with no references for `*ppf`
/// if it is null (every locale here is the classic one); the category
/// `_X_CTYPE`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Getcat@?$ctype@D@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")
)]
pub extern "C" fn ctype_getcat(ppf: u64, _ploc: u64) -> u64 {
    if ppf != 0 && read_ptr(ppf) == 0 {
        let f = wide(imports::malloc(size_of::<Ctype>() as u64));
        if f == 0 {
            except::bad_alloc();
        }
        ctype_init(f, 0);
        write_ptr(ppf, f);
    }
    X_CTYPE
}

/// `char ctype<char>::tolower(char) const`: `do_tolower`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?tolower@?$ctype@D@std@@QEBADD@Z"))]
pub extern "C" fn ctype_tolower(this: u64, c: u64) -> u8 {
    ptr::member_byte_byte(vfn(this, CtypeSlot::Tolower), this, c as u8)
}

/// `const char *ctype<char>::tolower(char *first, const char *last) const`:
/// `do_tolower`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?tolower@?$ctype@D@std@@QEBAPEBDPEADPEBD@Z"))]
pub extern "C" fn ctype_tolower_range(this: u64, first: u64, last: u64) -> u64 {
    wide(ptr::member_range(vfn(this, CtypeSlot::TolowerRange), this, narrow(first), narrow(last)))
}

// ------------------------------------------------------------ D906

/// The minimum length of a `_Locimp`'s facet vector once a facet is added
/// (`MINCAT`, inferred from the STL's `locale.cpp`).
const MINCAT: u64 = 40;

/// `facet->_Incref()` through the facet's vftable.
fn incref_of(f: u64) {
    ptr::member(vfn(f, FacetSlot::Incref), f);
}

/// `delete facet->_Decref()` through the facet's vftable.
fn release(f: u64) {
    let dead = wide(ptr::member_ptr(vfn(f, FacetSlot::Decref), f));
    if dead != 0 {
        ptr::member_delete(vfn(dead, FacetSlot::Del), dead, 1);
    }
}

/// `~_Locimp()` of a heap `_Locimp`: each facet released, the vector and
/// the name freed (`_Locimp_dtor`, under the locale lock).
fn locimp_tidy(this: u64) {
    let imp = GuestPtr::<Locimp>::new(this);
    lock::enter(0);
    let vec = field!(imp, Locimp.facetvec).get();
    let count = field!(imp, Locimp.facetcount).get();
    for i in 0..count {
        let f = GuestPtr::<Ptr>::new(vec).add(i as usize).get();
        if f != 0 {
            release(f);
        }
    }
    if vec != 0 && vec != FACETVEC.as_ptr() as u64 {
        imports::free(vec);
    }
    field!(imp, Locimp.facetvec).put(0);
    field!(imp, Locimp.facetcount).put(0);
    lock::leave(0);
    let name = field!(field!(imp, Locimp.name), Yarn.myptr);
    if name.get() != 0 && name.get() != NAME.as_ptr() as u64 {
        imports::free(name.get());
    }
    name.put(0);
}

/// `static _Locimp *_Locimp::_New_Locimp(const _Locimp &right)`: a copy
/// on the heap (`new _Locimp(right)`, inferred from the header's copy
/// constructor and the STL's `_Locimp_ctor`): one reference, `right`'s
/// category mask, `_Xparent` and name, and its facet vector copied with a
/// reference to each facet. minwine's classic locale is copied like any
/// other: it holds the facets it was built with.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z"))]
pub extern "C" fn new_locimp(right: u64) -> u64 {
    let p = wide(imports::malloc(size_of::<Locimp>() as u64));
    if p == 0 {
        except::bad_alloc();
    }
    guest_common::ptr::fill(p, size_of::<Locimp>() as u64, 0);
    let (r, n) = (GuestPtr::<Locimp>::new(right), GuestPtr::<Locimp>::new(p));
    field!(field!(n, Locimp.facet), Facet.vfptr).put(ptr::vt_locimp());
    field!(field!(n, Locimp.facet), Facet.myrefs).write(1);
    lock::enter(0);
    let count = field!(r, Locimp.facetcount).get();
    if count != 0 {
        let vec = wide(imports::malloc(count.saturating_mul(PTR_BYTES)));
        if vec == 0 {
            lock::leave(0);
            imports::free(p);
            except::bad_alloc();
        }
        let from = field!(r, Locimp.facetvec).get();
        for i in 0..count as usize {
            let f = GuestPtr::<Ptr>::new(from).add(i).get();
            GuestPtr::<Ptr>::new(vec).add(i).put(f);
            if f != 0 {
                incref_of(f);
            }
        }
        field!(n, Locimp.facetvec).put(vec);
    }
    field!(n, Locimp.facetcount).put(count);
    lock::leave(0);
    field!(n, Locimp.catmask).write(field!(r, Locimp.catmask).read());
    field!(n, Locimp.xparent).write(field!(r, Locimp.xparent).read());
    let name = crate::locinfo::yarn_c_str(field!(r, Locimp.name).addr());
    crate::locinfo::yarn_assign(field!(n, Locimp.name).addr(), name);
    p
}

/// `static void _Locimp::_Locimp_Addfac(_Locimp *, locale::facet *, size_t
/// id)`: under the locale lock, the vector grown to `id + 1` entries (at
/// least `MINCAT`) if it is shorter, the new facet referenced, then the old
/// one at `id` released, and the new one stored.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Locimp_Addfac@_Locimp@locale@std@@CAXPEAV123@PEAVfacet@23@_K@Z")
)]
pub extern "C" fn locimp_addfac(this: u64, fac: u64, id: u64) {
    let imp = GuestPtr::<Locimp>::new(this);
    lock::enter(0);
    let count = field!(imp, Locimp.facetcount).get();
    let mut vec = field!(imp, Locimp.facetvec).get();
    if id >= count {
        let grown = id.saturating_add(1).max(MINCAT);
        let bytes = grown.saturating_mul(PTR_BYTES);
        let new = if vec == 0 || vec == FACETVEC.as_ptr() as u64 {
            // The classic locale's vector is static: copy it.
            let n = wide(imports::malloc(bytes));
            if n != 0 && vec != 0 {
                guest_common::ptr::copy(n, vec, count * PTR_BYTES);
            }
            n
        } else {
            wide(imports::realloc(vec, bytes))
        };
        if new == 0 {
            lock::leave(0);
            except::bad_alloc();
        }
        for i in count..grown {
            GuestPtr::<Ptr>::new(new).add(i as usize).write(0);
        }
        vec = new;
        field!(imp, Locimp.facetvec).put(vec);
        field!(imp, Locimp.facetcount).put(grown);
    }
    incref_of(fac);
    let slot = GuestPtr::<Ptr>::new(vec).add(id as usize);
    let old = slot.get();
    if old != 0 {
        release(old);
    }
    slot.put(fac);
    lock::leave(0);
}

/// `_Facet_base`'s pure `_Incref` and `_Decref`: vcruntime's `_purecall`.
pub extern "C" fn pure_virtual(_this: u64) {
    imports::_purecall();
}

// ------------------------------------------------------------ D911

/// `locale::_C_str()` of the locale at `l`: its `_Locimp`'s name, or ""
/// when it has none.
pub fn name_of(l: u64) -> u64 {
    let imp = if l != 0 { imp_of(l) } else { GuestPtr::new(0) };
    if imp.is_null() {
        return NAME.as_ptr() as u64 + 1;
    }
    crate::locinfo::yarn_c_str(field!(imp, Locimp.name).addr())
}

/// `void locale::_Locimp::_Addfac(locale::facet *, size_t id)`: the member
/// form of [`locimp_addfac`].
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Addfac@_Locimp@locale@std@@AEAAXPEAVfacet@23@_K@Z"))]
pub extern "C" fn locimp_addfac_member(this: u64, fac: u64, id: u64) {
    locimp_addfac(this, fac, id);
}

/// `char ctype<char>::widen(char) const`: `do_widen`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?widen@?$ctype@D@std@@QEBADD@Z"))]
pub extern "C" fn ctype_widen(this: u64, c: u64) -> u8 {
    ptr::member_byte_byte(vfn(this, CtypeSlot::Widen), this, c as u8)
}
