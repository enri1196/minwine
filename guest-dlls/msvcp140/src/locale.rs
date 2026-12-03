//! `std::locale`, `locale::_Locimp`, `locale::facet` and
//! `codecvt<char, char, _Mbstatet>` (`xlocale`, D169).
//!
//! One `_Locimp` is the classic and the global locale; it holds our
//! `codecvt` facet at the index its `id` got from `_Id_cnt` at process
//! attach. A program's inlined `use_facet` finds it there, or makes one with
//! `_Getcat`.

use core::sync::atomic::{AtomicI32, AtomicU64, Ordering};

use guest_common::ptr::{GuestFn, atomic_add_i32, read_u64, write_u8, write_u32, write_u64};

use crate::layout::{facet, locale, vfn};
use crate::{except, imports, lock, ptr};

/// `codecvt_base::noconv`.
const NOCONV: i32 = 3;
/// `_X_CTYPE` (`xlocinfo`: `LC_CTYPE`).
const X_CTYPE: u64 = 2;
/// `_M_ALL` (`xlocinfo`): every category.
const M_ALL: u32 = 0x3F;
/// Facet slots: `_Facet_base` then `codecvt_base` then `codecvt`.
const SLOT_DECREF: u64 = 2;
const SLOT_ALWAYS_NOCONV: u64 = 3;
const SLOT_IN: u64 = 6;
const SLOT_OUT: u64 = 7;
const SLOT_UNSHIFT: u64 = 8;
/// Facet index slots in the classic locale.
const FACETS: usize = 4;

/// `codecvt<char, char, _Mbstatet>::id` (a `locale::id`: one `size_t`).
#[unsafe(export_name = "?id@?$codecvt@DDU_Mbstatet@@@std@@2V0locale@2@A")]
pub static CODECVT_ID: AtomicU64 = AtomicU64::new(0);

/// `locale::id::_Id_cnt`: the last facet index handed out.
#[unsafe(export_name = "?_Id_cnt@id@locale@std@@0HA")]
pub static ID_CNT: AtomicI32 = AtomicI32::new(0);

static LOCIMP: [AtomicU64; facet::LOCIMP_SIZE / 8] = [const { AtomicU64::new(0) }; facet::LOCIMP_SIZE / 8];
static FACETVEC: [AtomicU64; FACETS] = [const { AtomicU64::new(0) }; FACETS];
static CODECVT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The object `locale::classic()` returns.
static CLASSIC: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static NAME: [u8; 2] = *b"C\0";

fn locimp() -> u64 {
    LOCIMP.as_ptr() as u64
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
    write_u64(cvt, ptr::vt_codecvt());
    // One reference: the classic locale's.
    write_u32(cvt + facet::REFS, 1);
    if id < FACETS {
        FACETVEC[id].store(cvt, Ordering::Relaxed);
    }
    let imp = locimp();
    write_u64(imp, ptr::vt_locimp());
    // References: `classic()`'s object and the global locale.
    write_u32(imp + facet::REFS, 2);
    write_u64(imp + facet::FACETVEC, FACETVEC.as_ptr() as u64);
    write_u64(imp + facet::FACETCOUNT, (id + 1).min(FACETS) as u64);
    write_u32(imp + facet::CATMASK, M_ALL);
    write_u8(imp + facet::XPARENT, 0);
    write_u64(imp + facet::NAME, NAME.as_ptr() as u64);
    write_u8(imp + facet::NAME_NUL, 0);
    write_u64(CLASSIC.as_ptr() as u64 + locale::PTR, imp);
}

/// `void _Incref()` of a facet: `_MT_INCR` of `_Myrefs`.
pub extern "C" fn facet_incref(this: u64) {
    atomic_add_i32(this + facet::REFS, 1);
}

/// `_Facet_base *_Decref()`: the facet when the count reaches zero.
pub extern "C" fn facet_decref(this: u64) -> u64 {
    if atomic_add_i32(this + facet::REFS, -1) == 0 { this } else { 0 }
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
    write_u64(dst, 0);
    write_u64(dst + locale::PTR, locimp());
    facet_incref(locimp());
}

/// `locale(const locale&)` into `dst`.
pub fn copy(dst: u64, src: u64) {
    let p = read_u64(src + locale::PTR);
    write_u64(dst, 0);
    write_u64(dst + locale::PTR, p);
    if p != 0 {
        facet_incref(p);
    }
}

/// `~locale()`: `delete _Ptr->_Decref()`.
pub fn destroy(loc: u64) {
    let p = read_u64(loc + locale::PTR);
    if p == 0 {
        return;
    }
    let dead = guest_common::ptr::call1(vfn(p, SLOT_DECREF), p);
    if dead != 0 {
        guest_common::ptr::call2(vfn(dead, 0), dead, 1);
    }
}

/// `locale::operator=`.
pub fn assign(dst: u64, src: u64) {
    let old = read_u64(dst + locale::PTR);
    let new = read_u64(src + locale::PTR);
    if old != new {
        destroy(dst);
        write_u64(dst + locale::PTR, new);
        if new != 0 {
            facet_incref(new);
        }
    }
}

/// `new locale`: a heap block from ucrtbase's `malloc`, as `operator new`
/// gives; `bad_alloc` if there is none.
pub fn new() -> u64 {
    let p = imports::malloc(locale::SIZE);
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
pub fn codecvt_of(loc: u64) -> u64 {
    let imp = read_u64(loc + locale::PTR);
    let id = CODECVT_ID.load(Ordering::Relaxed);
    if imp != 0 && id < read_u64(imp + facet::FACETCOUNT) {
        let f = read_u64(read_u64(imp + facet::FACETVEC) + 8 * id);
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
        let f = imports::malloc(facet::SIZE);
        if f == 0 {
            except::bad_alloc();
        }
        write_u64(f, ptr::vt_codecvt());
        write_u32(f + facet::REFS, 0);
        write_u64(ppf, f);
    }
    X_CTYPE
}

/// `bool codecvt_base::always_noconv() const`: `do_always_noconv()`.
#[unsafe(export_name = "?always_noconv@codecvt_base@std@@QEBA_NXZ")]
pub extern "C" fn always_noconv(this: u64) -> u8 {
    u8::from(guest_common::ptr::call1(vfn(this, SLOT_ALWAYS_NOCONV), this) as u8 != 0)
}

/// `codecvt::in(state, first1, last1, mid1, first2, last2, mid2)`: `do_in`.
#[unsafe(export_name = "?in@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_in(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    GuestFn::<ptr::DoConvert>::new(vfn(t, SLOT_IN)).call((t, s, f1, l1, m1, f2, l2, m2)) as i32
}

/// `codecvt::out(...)`: `do_out`.
#[unsafe(export_name = "?out@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z")]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn codecvt_out(t: u64, s: u64, f1: u64, l1: u64, m1: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    GuestFn::<ptr::DoConvert>::new(vfn(t, SLOT_OUT)).call((t, s, f1, l1, m1, f2, l2, m2)) as i32
}

/// `codecvt::unshift(state, first2, last2, mid2)`: `do_unshift`.
#[unsafe(export_name = "?unshift@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z")]
pub extern "C" fn codecvt_unshift(t: u64, s: u64, f2: u64, l2: u64, m2: u64) -> i32 {
    guest_common::ptr::call5(vfn(t, SLOT_UNSHIFT), t, s, f2, l2, m2) as i32
}

/// Whether the facet's `always_noconv()` holds.
pub fn noconv(cvt: u64) -> bool {
    cvt == our_codecvt() || always_noconv(cvt) != 0
}
