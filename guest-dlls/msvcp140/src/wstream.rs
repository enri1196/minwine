//! The `wchar_t` streams (D906): `basic_streambuf<wchar_t>`,
//! `basic_ios<wchar_t>` and `basic_ostream<wchar_t>`, at the layouts of
//! their `char` forms (`docs/abi.md`) with two-byte elements.
//!
//! `int_type` is `wint_t`, an `unsigned short`, so `eof()` is `0xFFFF`
//! ([char.traits.specializations.wchar.t]). The members a program's
//! wide streams call through msvcp140 are here; formatted wide insertion is
//! the program's own inlined code over `sputc`/`sputn` and the `wchar_t`
//! facets, which this batch does not provide. The functions that do not
//! depend on the element type (`flush`, `_Osfx`, `setstate`, the base
//! `seekoff` and `seekpos`) are the `char` ones.

use core::mem::offset_of;

use guest_common::field;
use guest_common::ptr::{GuestPtr, copy, fill};
use nt_types::{Ptr, narrow};

use crate::layout::{
    IosBase, Ostream, OstreamPart, Slot as _, Streambuf, StreambufSlot as Slot, WBasicIos, vbase, vfn, vtordisp,
};
use crate::{imports, ios, locale, ostream, ptr};

/// `char_traits<wchar_t>::eof()`.
pub const WEOF: u16 = 0xFFFF;
/// Bytes per element.
const W: u64 = 2;

fn sb(this: u64) -> GuestPtr<Streambuf> {
    GuestPtr::new(this)
}

/// The pointer an `_IG*`/`_IP*` member holds.
fn ig<T>(f: GuestPtr<Ptr>) -> GuestPtr<T> {
    GuestPtr::new(f.get())
}

fn igfirst(this: u64) -> GuestPtr<Ptr> {
    ig(field!(sb(this), Streambuf.igfirst))
}

fn ipfirst(this: u64) -> GuestPtr<Ptr> {
    ig(field!(sb(this), Streambuf.ipfirst))
}

fn ignext(this: u64) -> GuestPtr<Ptr> {
    ig(field!(sb(this), Streambuf.ignext))
}

fn ipnext(this: u64) -> GuestPtr<Ptr> {
    ig(field!(sb(this), Streambuf.ipnext))
}

fn igcount(this: u64) -> GuestPtr<i32> {
    ig(field!(sb(this), Streambuf.igcount))
}

fn ipcount(this: u64) -> GuestPtr<i32> {
    ig(field!(sb(this), Streambuf.ipcount))
}

fn gnavail(this: u64) -> i64 {
    if ignext(this).get() != 0 { i64::from(igcount(this).read()) } else { 0 }
}

fn pnavail(this: u64) -> i64 {
    if ipnext(this).get() != 0 { i64::from(ipcount(this).read()) } else { 0 }
}

/// `_Gninc()`: the current read position, then one element past it.
fn gninc(this: u64) -> u64 {
    let c = igcount(this);
    c.write(c.read() - 1);
    let n = ignext(this);
    let old = n.get();
    n.put(old + W);
    old
}

/// `_Pninc()`.
fn pninc(this: u64) -> u64 {
    let c = ipcount(this);
    c.write(c.read() - 1);
    let n = ipnext(this);
    let old = n.get();
    n.put(old + W);
    old
}

fn gbump(this: u64, n: i32) {
    let c = igcount(this);
    c.write(c.read() - n);
    let p = ignext(this);
    p.put(p.get().wrapping_add((n as i64 as u64).wrapping_mul(W)));
}

fn pbump(this: u64, n: i32) {
    let c = ipcount(this);
    c.write(c.read() - n);
    let p = ipnext(this);
    p.put(p.get().wrapping_add((n as i64 as u64).wrapping_mul(W)));
}

/// The pointers at the object's own fields, no buffers (`_Init()`).
fn init_areas(this: u64) {
    let s = sb(this);
    field!(s, Streambuf.igfirst).put(field!(s, Streambuf.gfirst).addr());
    field!(s, Streambuf.ipfirst).put(field!(s, Streambuf.pfirst).addr());
    field!(s, Streambuf.ignext).put(field!(s, Streambuf.gnext).addr());
    field!(s, Streambuf.ipnext).put(field!(s, Streambuf.pnext).addr());
    field!(s, Streambuf.igcount).put(field!(s, Streambuf.gcount).addr());
    field!(s, Streambuf.ipcount).put(field!(s, Streambuf.pcount).addr());
    for p in [igfirst(this), ipfirst(this), ignext(this), ipnext(this)] {
        p.write(0);
    }
    igcount(this).write(0);
    ipcount(this).write(0);
}

fn unit(p: u64) -> u16 {
    GuestPtr::<u16>::new(p).read()
}

fn v_overflow(this: u64, c: u16) -> u16 {
    ptr::member_half_half(vfn(this, Slot::Overflow), this, c)
}

fn v_underflow(this: u64) -> u16 {
    ptr::member_half(vfn(this, Slot::Underflow), this)
}

fn v_uflow(this: u64) -> u16 {
    ptr::member_half(vfn(this, Slot::Uflow), this)
}

// --------------------------------------------- basic_streambuf<wchar_t>

/// `basic_streambuf<wchar_t>::basic_streambuf()`: no buffers, `new locale`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??0?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@IEAA@XZ")
)]
pub extern "C" fn sb_ctor(this: u64) -> u64 {
    fill(this, size_of::<Streambuf>() as u64, 0);
    field!(sb(this), Streambuf.vfptr).put(ptr::vt_wstreambuf());
    field!(sb(this), Streambuf.plocale).put(locale::new());
    init_areas(this);
    this
}

/// `~basic_streambuf()`: `delete _Plocale`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??1?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@UEAA@XZ")
)]
pub extern "C" fn sb_dtor(this: u64) {
    field!(sb(this), Streambuf.vfptr).put(ptr::vt_wstreambuf());
    locale::delete(field!(sb(this), Streambuf.plocale).get());
}

/// The scalar deleting destructor.
pub extern "C" fn wsb_del(this: u64, flags: u32) -> u64 {
    sb_dtor(this);
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `virtual void _Lock()`: nothing (a file buffer overrides it).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Lock@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn w_lock(_this: u64) {}

/// `virtual void _Unlock()`: nothing.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Unlock@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn w_unlock(_this: u64) {}

/// The base's `overflow(int_type)` and `pbackfail(int_type)`: `eof`.
pub extern "C" fn wsb_weof1(_this: u64, _c: u64) -> u16 {
    WEOF
}

/// The base's `underflow()`: `eof`.
pub extern "C" fn wsb_weof0(_this: u64) -> u16 {
    WEOF
}

/// `virtual streamsize showmanyc()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?showmanyc@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAA_JXZ")
)]
pub extern "C" fn w_showmanyc(_this: u64) -> i64 {
    0
}

/// `virtual int_type uflow()`: `underflow()`, then the element it made
/// available, consumed.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?uflow@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAGXZ")
)]
pub extern "C" fn w_uflow(this: u64) -> u16 {
    if v_underflow(this) == WEOF { WEOF } else { unit(gninc(this)) }
}

/// `virtual streamsize xsgetn(wchar_t *, streamsize)`: from the get area,
/// then `uflow()` until `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsgetn@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAA_JPEA_W_J@Z")
)]
pub extern "C" fn w_xsgetn(this: u64, mut p: u64, count: i64) -> i64 {
    let mut left = count;
    while left > 0 {
        let avail = gnavail(this);
        if avail > 0 {
            let n = avail.min(left);
            copy(p, ignext(this).get(), n as u64 * W);
            p += n as u64 * W;
            left -= n;
            gbump(this, n as i32);
        } else {
            let c = v_uflow(this);
            if c == WEOF {
                break;
            }
            GuestPtr::<u16>::new(p).write(c);
            p += W;
            left -= 1;
        }
    }
    count - left.max(0)
}

/// `virtual streamsize xsputn(const wchar_t *, streamsize)`: into the put
/// area, then `overflow()` until it fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsputn@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAA_JPEB_W_J@Z")
)]
pub extern "C" fn w_xsputn(this: u64, mut p: u64, count: i64) -> i64 {
    let mut left = count;
    while left > 0 {
        let avail = pnavail(this);
        if avail > 0 {
            let n = avail.min(left);
            copy(ipnext(this).get(), p, n as u64 * W);
            p += n as u64 * W;
            left -= n;
            pbump(this, n as i32);
        } else if v_overflow(this, unit(p)) == WEOF {
            break;
        } else {
            p += W;
            left -= 1;
        }
    }
    count - left.max(0)
}

/// `virtual basic_streambuf *setbuf(wchar_t *, streamsize)`: `this`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setbuf@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAPEAV12@PEA_W_J@Z")
)]
pub extern "C" fn w_setbuf(this: u64, _p: u64, _n: i64) -> u64 {
    this
}

/// `virtual int sync()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sync@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn w_sync(_this: u64) -> i32 {
    0
}

/// `virtual void imbue(const locale &)`: nothing.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?imbue@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAXAEBVlocale@2@@Z")
)]
pub extern "C" fn w_imbue(_this: u64, _loc: u64) {}

/// `wchar_t *_Pninc()`: the put position, then one element past it.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Pninc@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@IEAAPEA_WXZ")
)]
pub extern "C" fn w_pninc(this: u64) -> u64 {
    pninc(this)
}

/// `int_type sputc(wchar_t)`: into the put area, else `overflow(c)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputc@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@QEAAG_W@Z")
)]
pub extern "C" fn w_sputc(this: u64, c: u64) -> u16 {
    let c = c as u16;
    if pnavail(this) > 0 {
        GuestPtr::<u16>::new(pninc(this)).write(c);
        c
    } else {
        v_overflow(this, c)
    }
}

/// `streamsize sputn(const wchar_t *, streamsize)`: `xsputn()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputn@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@QEAA_JPEB_W_J@Z")
)]
pub extern "C" fn w_sputn(this: u64, p: u64, n: i64) -> i64 {
    ptr::member_count(vfn(this, Slot::Xsputn), this, narrow(p), n)
}

// --------------------------------------------------- basic_ios<wchar_t>

fn wios(ios: u64) -> GuestPtr<WBasicIos> {
    GuestPtr::new(ios)
}

/// `basic_ios<wchar_t>::basic_ios()`: the members' default initializers.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$basic_ios@_WU?$char_traits@_W@std@@@std@@IEAA@XZ"))]
pub extern "C" fn ios_ctor(this: u64) -> u64 {
    fill(this, size_of::<WBasicIos>() as u64, 0);
    field!(ios::base(this), IosBase.vfptr).put(ptr::vt_wios());
    this
}

/// `basic_ios<wchar_t>::~basic_ios()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ios@_WU?$char_traits@_W@std@@@std@@UEAA@XZ"))]
pub extern "C" fn ios_dtor(this: u64) {
    field!(ios::base(this), IosBase.vfptr).put(ptr::vt_wios());
    ios::base_dtor(this);
}

/// `basic_ios<wchar_t>`'s scalar deleting destructor.
pub extern "C" fn wios_del(this: u64, flags: u32) -> u64 {
    ios_dtor(this);
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `void basic_ios<wchar_t>::setstate(iostate, bool)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setstate@?$basic_ios@_WU?$char_traits@_W@std@@@std@@QEAAXH_N@Z")
)]
pub extern "C" fn ios_setstate(this: u64, state: i32, reraise: u64) {
    ios::setstate(this, state, reraise as u8 != 0);
}

/// `basic_ios<wchar_t>::init(sb, isstd)`: the `char` form's, then the fill
/// character as a `wchar_t` space.
fn ios_init(ios: u64, sb: u64, isstd: bool) {
    ios::init(ios, sb, isstd);
    field!(wios(ios), WBasicIos.fillch).write(u16::from(b' '));
}

// ----------------------------------------------- basic_ostream<wchar_t>

/// Where `basic_ostream`'s own layout puts its virtual base.
const VBASE: u64 = offset_of!(Ostream, ios) as u64;
const _: () = assert!(VBASE == ostream::VBASE);

fn install(this: u64) {
    let vb = vbase(this);
    field!(ios::base(vb), IosBase.vfptr).put(ptr::vt_wostream());
    vtordisp(vb).write(vb.wrapping_sub(this).wrapping_sub(VBASE) as i32);
}

/// `basic_ostream<wchar_t>(sb, isstd)` with the hidden "most derived" flag.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_ostream@_WU?$char_traits@_W@std@@@std@@QEAA@PEAV?$basic_streambuf@_WU?$char_traits@_W@std@@@1@_N@Z"
    )
)]
pub extern "C" fn os_ctor(this: u64, sb: u64, isstd: u64, most_derived: u32) -> u64 {
    if most_derived != 0 {
        let os = GuestPtr::<Ostream>::new(this);
        field!(field!(os, Ostream.part), OstreamPart.vbptr).put(ptr::vb_ostream());
        ios_ctor(field!(os, Ostream.ios).addr());
    }
    install(this);
    ios_init(vbase(this), sb, isstd as u8 != 0);
    this
}

/// `~basic_ostream<wchar_t>()`: `p` is the virtual base as the class's own
/// layout places it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ostream@_WU?$char_traits@_W@std@@@std@@UEAA@XZ"))]
pub extern "C" fn os_dtor(p: u64) {
    install(p - VBASE);
}

/// The deleting destructor in the vftable: `p` is the `ios_base`.
pub extern "C" fn wos_del(p: u64, flags: u32) -> u64 {
    let this = p.wrapping_sub(vtordisp(p).read() as i64 as u64) - VBASE;
    os_dtor(this + VBASE);
    ios_dtor(vbase(this));
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `basic_ostream<wchar_t>& flush()`: the `char` form's, which reaches the
/// buffer only through its vftable.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?flush@?$basic_ostream@_WU?$char_traits@_W@std@@@std@@QEAAAEAV12@XZ")
)]
pub extern "C" fn os_flush(this: u64) -> u64 {
    ostream::flush(this)
}

/// `void _Osfx()`: `unitbuf` flushes after an insertion.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Osfx@?$basic_ostream@_WU?$char_traits@_W@std@@@std@@QEAAXXZ")
)]
pub extern "C" fn os_osfx(this: u64) {
    ostream::osfx(this);
}
