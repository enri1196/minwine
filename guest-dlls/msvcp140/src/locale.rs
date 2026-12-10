//! `std::locale`, `locale::_Locimp`, `locale::facet` and
//! `codecvt<char, char, _Mbstatet>` (`xlocale`, D169).
//!
//! One `_Locimp` is the classic and the global locale; it holds our
//! `codecvt` facet at the index its `id` got from `_Id_cnt` at process
//! attach. A program's inlined `use_facet` finds it there, or makes one with
//! `_Getcat`.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{GuestFn, GuestPtr, atomic_add_i32, read_u64, write_u64};

use crate::layout::{Facet, FacetSlot, Locale, Locimp, Yarn, vfn};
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
pub static CODECVT_ID: AtomicU64 = AtomicU64::new(0);

/// `locale::id::_Id_cnt`: the last facet index handed out.
#[unsafe(export_name = "?_Id_cnt@id@locale@std@@0HA")]
pub static ID_CNT: AtomicI32 = AtomicI32::new(0);

// The static objects, in atomic words of each class's size and alignment.
const LOCIMP_WORDS: usize = size_of::<Locimp>() / 8;
const FACET_WORDS: usize = size_of::<Facet>() / 8;
const LOCALE_WORDS: usize = size_of::<Locale>() / 8;
const _: () = {
    assert!(size_of::<[AtomicU64; LOCIMP_WORDS]>() == size_of::<Locimp>());
    assert!(size_of::<[AtomicU64; FACET_WORDS]>() == size_of::<Facet>());
    assert!(size_of::<[AtomicU64; LOCALE_WORDS]>() == size_of::<Locale>());
    assert!(align_of::<AtomicU64>() >= align_of::<Locimp>());
};

static LOCIMP: [AtomicU64; LOCIMP_WORDS] = [const { AtomicU64::new(0) }; LOCIMP_WORDS];
static FACETVEC: [AtomicU64; FACETS] = [const { AtomicU64::new(0) }; FACETS];
static CODECVT: [AtomicU64; FACET_WORDS] = [const { AtomicU64::new(0) }; FACET_WORDS];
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
    GuestPtr::new(field!(loc(l), Locale.ptr).read())
}

fn our_codecvt() -> u64 {
    CODECVT.as_ptr() as u64
}

/// Build the classic locale (process attach, before the streams).
pub fn attach() {
    lock::enter(0);
    let id = ID_CNT.fetch_add(1, Ordering::Relaxed) + 1;
    CODECVT_ID.store(id as u64, Ordering::Relaxed);
    lock::leave(0);
    let id = id as usize;
    let cvt = our_codecvt();
    field!(facet(cvt), Facet.vfptr).write(ptr::vt_codecvt());
    // One reference: the classic locale's.
    field!(facet(cvt), Facet.myrefs).write(1);
    if id < FACETS {
        FACETVEC[id].store(cvt, Ordering::Relaxed);
    }
    let imp = GuestPtr::<Locimp>::new(locimp());
    let base = field!(imp, Locimp.facet);
    field!(base, Facet.vfptr).write(ptr::vt_locimp());
    // References: `classic()`'s object and the global locale.
    field!(base, Facet.myrefs).write(2);
    field!(imp, Locimp.facetvec).write(FACETVEC.as_ptr() as u64);
    field!(imp, Locimp.facetcount).write((id + 1).min(FACETS) as u64);
    field!(imp, Locimp.catmask).write(M_ALL);
    field!(imp, Locimp.xparent).write(0);
    let name = field!(imp, Locimp.name);
    field!(name, Yarn.myptr).write(NAME.as_ptr() as u64);
    field!(name, Yarn.nul).write(0);
    field!(loc(classic()), Locale.ptr).write(imp.addr());
}

/// `void _Incref()` of a facet: `_MT_INCR` of `_Myrefs`.
pub extern "C" fn facet_incref(this: u64) {
    atomic_add_i32(field!(facet(this), Facet.myrefs).addr(), 1);
}

/// `_Facet_base *_Decref()`: the facet when the count reaches zero.
pub extern "C" fn facet_decref(this: u64) -> u64 {
    if atomic_add_i32(field!(facet(this), Facet.myrefs).addr(), -1) == 0 { this } else { 0 }
}

fn is_static(this: u64) -> bool {
    this == locimp() || this == our_codecvt()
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

/// `_Locimp`'s deleting destructor. Only the static classic one exists.
pub extern "C" fn locimp_del(this: u64, flags: u32) -> u64 {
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
    write_u64(mid1, first1);
    write_u64(mid2, first2);
    NOCONV
}

#[allow(clippy::too_many_arguments)]
pub extern "C" fn cvt_out(t: u64, s: u64, first1: u64, l1: u64, mid1: u64, first2: u64, l2: u64, mid2: u64) -> i32 {
    cvt_in(t, s, first1, l1, mid1, first2, l2, mid2)
}

/// `do_unshift`: no termination sequence.
pub extern "C" fn cvt_unshift(_t: u64, _s: u64, first2: u64, _l2: u64, mid2: u64) -> i32 {
    write_u64(mid2, first2);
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
#[unsafe(export_name = "??Bid@locale@std@@QEAA_KXZ")]
pub extern "C" fn id_index(this: u64) -> u64 {
    let id = GuestPtr::<u64>::new(this);
    let v = id.read();
    if v != 0 {
        return v;
    }
    lock::enter(0);
    let mut v = id.read();
    if v == 0 {
        v = (ID_CNT.fetch_add(1, Ordering::Relaxed) + 1) as u64;
        id.write(v);
    }
    lock::leave(0);
    v
}

/// `static const locale& locale::classic()`.
#[unsafe(export_name = "?classic@locale@std@@SAAEBV12@XZ")]
pub extern "C" fn classic() -> u64 {
    CLASSIC.as_ptr() as u64
}

/// `static _Locimp* locale::_Getgloballocale()`.
#[unsafe(export_name = "?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ")]
pub extern "C" fn get_global_locale() -> u64 {
    locimp()
}

/// `locale()` into the 16 bytes at `dst`: the global locale.
pub fn init(dst: u64) {
    field!(loc(dst), Locale.bases).write(0);
    field!(loc(dst), Locale.ptr).write(locimp());
    facet_incref(locimp());
}

/// `locale(const locale&)` into `dst`.
pub fn copy(dst: u64, src: u64) {
    let p = field!(loc(src), Locale.ptr).read();
    field!(loc(dst), Locale.bases).write(0);
    field!(loc(dst), Locale.ptr).write(p);
    if p != 0 {
        facet_incref(p);
    }
}

/// `~locale()`: `delete _Ptr->_Decref()`.
pub fn destroy(l: u64) {
    let p = field!(loc(l), Locale.ptr).read();
    if p == 0 {
        return;
    }
    let dead = guest_common::ptr::call1(vfn(p, FacetSlot::Decref), p);
    if dead != 0 {
        guest_common::ptr::call2(vfn(dead, FacetSlot::Del), dead, 1);
    }
}

/// `locale::operator=`.
pub fn assign(dst: u64, src: u64) {
    let old = field!(loc(dst), Locale.ptr).read();
    let new = field!(loc(src), Locale.ptr).read();
    if old != new {
        destroy(dst);
        field!(loc(dst), Locale.ptr).write(new);
        if new != 0 {
            facet_incref(new);
        }
    }
}

/// `new locale`: a heap block from ucrtbase's `malloc`, as `operator new`
/// gives; `bad_alloc` if there is none.
pub fn new() -> u64 {
    let p = imports::malloc(size_of::<Locale>() as u64);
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
    let id = CODECVT_ID.load(Ordering::Relaxed);
    if !imp.is_null() && id < field!(imp, Locimp.facetcount).read() {
        let f = GuestPtr::<u64>::new(field!(imp, Locimp.facetvec).read()).add(id as usize).read();
        if f != 0 {
            return f;
        }
    }
    our_codecvt()
}

/// `static size_t codecvt::_Getcat(const locale::facet **ppf, const locale *ploc)`:
/// a new facet for `*ppf` if it is null; the category `_X_CTYPE`.
#[unsafe(export_name = "?_Getcat@?$codecvt@DDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z")]
pub extern "C" fn codecvt_getcat(ppf: u64, _ploc: u64) -> u64 {
    if ppf != 0 && read_u64(ppf) == 0 {
        let f = imports::malloc(size_of::<Facet>() as u64);
        if f == 0 {
            except::bad_alloc();
        }
        field!(facet(f), Facet.vfptr).write(ptr::vt_codecvt());
        field!(facet(f), Facet.myrefs).write(0);
        write_u64(ppf, f);
    }
    X_CTYPE
}

/// `bool codecvt_base::always_noconv() const`: `do_always_noconv()`.
#[unsafe(export_name = "?always_noconv@codecvt_base@std@@QEBA_NXZ")]
pub extern "C" fn always_noconv(this: u64) -> u8 {
    u8::from(guest_common::ptr::call1(vfn(this, FacetSlot::AlwaysNoconv), this) as u8 != 0)
}

/// `codecvt::in(state, first1, last1, mid1, first2, last2, mid2)`: `do_in`.
#[unsafe(export_name = "?in@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_in(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    GuestFn::<ptr::DoConvert>::new(vfn(t, FacetSlot::In)).call((t, s, f1, l1, m1, f2, l2, m2)) as i32
}

/// `codecvt::out(...)`: `do_out`.
#[unsafe(export_name = "?out@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_out(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    GuestFn::<ptr::DoConvert>::new(vfn(t, FacetSlot::Out)).call((t, s, f1, l1, m1, f2, l2, m2)) as i32
}

/// `codecvt::unshift(state, first2, last2, mid2)`: `do_unshift`.
#[unsafe(export_name = "?unshift@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z")]
pub extern "C" fn codecvt_unshift(t: u64, s: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    guest_common::ptr::call5(vfn(t, FacetSlot::Unshift), t, s, f2, l2, m2) as i32
}

/// Whether the facet's `always_noconv()` holds.
pub fn noconv(cvt: u64) -> bool {
    cvt == our_codecvt() || always_noconv(cvt) != 0
}
