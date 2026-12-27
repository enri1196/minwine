//! The `wchar_t` streams (D906): `basic_streambuf<wchar_t>`,
//! `basic_ios<wchar_t>` and `basic_ostream<wchar_t>`, at the layouts of
//! their `char` forms (`docs/abi.md`) with two-byte elements.
//!
//! The members a program's wide streams call through msvcp140 are here;
//! formatted wide insertion is the program's own inlined code over
//! `sputc`/`sputn` and the `wchar_t` facets, which this batch does not
//! provide. What they do is the methods of `streambuf`, `ios` and `ostream`,
//! which are for both element types (D1349). The base `seekoff` and
//! `seekpos` in the vftable are the `char` ones: they have no element.

use crate::layout::{BasicIos, Elem, Flag, IosBase, Locale, Obj, Ostream, PastVbase, Streambuf};
use crate::ptr::GuestPtr;
use crate::{alloc, ostream, ptr};

/// `char_traits<wchar_t>::eof()`.
const WEOF: u16 = <u16 as Elem>::EOF;

// --------------------------------------------- basic_streambuf<wchar_t>

/// `basic_streambuf<wchar_t>::basic_streambuf()`: no buffers, `new locale`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??0?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@IEAA@XZ")
)]
pub extern "C" fn sb_ctor(this: Obj<Streambuf<u16>>) -> Obj<Streambuf<u16>> {
    this.construct(ptr::vt_wstreambuf());
    this
}

/// `~basic_streambuf()`: `delete _Plocale`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??1?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@UEAA@XZ")
)]
pub extern "C" fn sb_dtor(this: Obj<Streambuf<u16>>) {
    this.destroy();
}

/// The scalar deleting destructor.
pub extern "C" fn wsb_del(this: Obj<Streambuf<u16>>, flags: u32) -> Obj<Streambuf<u16>> {
    this.destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// `virtual void _Lock()`: nothing (a file buffer overrides it).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Lock@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn w_lock(_this: Obj<Streambuf<u16>>) {}

/// `virtual void _Unlock()`: nothing.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Unlock@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn w_unlock(_this: Obj<Streambuf<u16>>) {}

/// The base's `overflow(int_type)` and `pbackfail(int_type)`: `eof`.
pub extern "C" fn wsb_weof1(_this: Obj<Streambuf<u16>>, _c: u16) -> u16 {
    WEOF
}

/// The base's `underflow()`: `eof`.
pub extern "C" fn wsb_weof0(_this: Obj<Streambuf<u16>>) -> u16 {
    WEOF
}

/// `virtual streamsize showmanyc()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?showmanyc@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAA_JXZ")
)]
pub extern "C" fn w_showmanyc(_this: Obj<Streambuf<u16>>) -> i64 {
    0
}

/// `virtual int_type uflow()`: `underflow()`, then the element it made
/// available, consumed.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?uflow@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAGXZ")
)]
pub extern "C" fn w_uflow(this: Obj<Streambuf<u16>>) -> u16 {
    this.base_uflow()
}

/// `virtual streamsize xsgetn(wchar_t *, streamsize)`: from the get area,
/// then `uflow()` until `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsgetn@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAA_JPEA_W_J@Z")
)]
pub extern "C" fn w_xsgetn(this: Obj<Streambuf<u16>>, p: GuestPtr<u16>, count: i64) -> i64 {
    this.base_xsgetn(p, count)
}

/// `virtual streamsize xsputn(const wchar_t *, streamsize)`: into the put
/// area, then `overflow()` until it fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsputn@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAA_JPEB_W_J@Z")
)]
pub extern "C" fn w_xsputn(this: Obj<Streambuf<u16>>, p: GuestPtr<u16>, count: i64) -> i64 {
    this.base_xsputn(p, count)
}

/// `virtual basic_streambuf *setbuf(wchar_t *, streamsize)`: `this`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setbuf@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAPEAV12@PEA_W_J@Z")
)]
pub extern "C" fn w_setbuf(this: Obj<Streambuf<u16>>, _p: GuestPtr<u16>, _n: i64) -> Obj<Streambuf<u16>> {
    this
}

/// `virtual int sync()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sync@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn w_sync(_this: Obj<Streambuf<u16>>) -> i32 {
    0
}

/// `virtual void imbue(const locale &)`: nothing.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?imbue@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@MEAAXAEBVlocale@2@@Z")
)]
pub extern "C" fn w_imbue(_this: Obj<Streambuf<u16>>, _loc: Obj<Locale>) {}

/// `wchar_t *_Pninc()`: the put position, then one element past it.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Pninc@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@IEAAPEA_WXZ")
)]
pub extern "C" fn w_pninc(this: Obj<Streambuf<u16>>) -> GuestPtr<u16> {
    this.pninc()
}

/// `int_type sputc(wchar_t)`: into the put area, else `overflow(c)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputc@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@QEAAG_W@Z")
)]
pub extern "C" fn w_sputc(this: Obj<Streambuf<u16>>, c: u16) -> u16 {
    this.sputc(c)
}

/// `streamsize sputn(const wchar_t *, streamsize)`: `xsputn()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputn@?$basic_streambuf@_WU?$char_traits@_W@std@@@std@@QEAA_JPEB_W_J@Z")
)]
pub extern "C" fn w_sputn(this: Obj<Streambuf<u16>>, p: GuestPtr<u16>, n: i64) -> i64 {
    this.sputn(p, n)
}

// --------------------------------------------------- basic_ios<wchar_t>

/// `basic_ios<wchar_t>::basic_ios()`: the members' default initializers.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$basic_ios@_WU?$char_traits@_W@std@@@std@@IEAA@XZ"))]
pub extern "C" fn ios_ctor(this: Obj<BasicIos<u16>>) -> Obj<BasicIos<u16>> {
    this.construct();
    this
}

/// `basic_ios<wchar_t>::~basic_ios()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ios@_WU?$char_traits@_W@std@@@std@@UEAA@XZ"))]
pub extern "C" fn ios_dtor(this: Obj<BasicIos<u16>>) {
    this.destroy();
}

/// `basic_ios<wchar_t>`'s scalar deleting destructor.
pub extern "C" fn wios_del(this: Obj<BasicIos<u16>>, flags: u32) -> Obj<BasicIos<u16>> {
    this.destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// `void basic_ios<wchar_t>::setstate(iostate, bool)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setstate@?$basic_ios@_WU?$char_traits@_W@std@@@std@@QEAAXH_N@Z")
)]
pub extern "C" fn ios_setstate(this: Obj<BasicIos<u16>>, state: i32, reraise: Flag) {
    this.setstate(state, reraise.get());
}

// ----------------------------------------------- basic_ostream<wchar_t>

/// `basic_ostream<wchar_t>(sb, isstd)` with the hidden "most derived" flag.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_ostream@_WU?$char_traits@_W@std@@@std@@QEAA@PEAV?$basic_streambuf@_WU?$char_traits@_W@std@@@1@_N@Z"
    )
)]
pub extern "C" fn os_ctor(
    this: Obj<Ostream<u16>>,
    sb: Obj<Streambuf<u16>>,
    isstd: Flag,
    most_derived: u32,
) -> Obj<Ostream<u16>> {
    this.construct(sb, isstd.get(), most_derived != 0);
    this
}

/// `~basic_ostream<wchar_t>()`: `p` is the virtual base as the class's own
/// layout places it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ostream@_WU?$char_traits@_W@std@@@std@@UEAA@XZ"))]
pub extern "C" fn os_dtor(this: PastVbase<Ostream<u16>>) {
    this.object().destroy();
}

/// The deleting destructor in the vftable.
pub extern "C" fn wos_del(ios: Obj<IosBase>, flags: u32) -> Obj<Ostream<u16>> {
    ostream::delete(ios, flags)
}

/// `basic_ostream<wchar_t>& flush()`: the `char` form's, which reaches the
/// buffer only through its vftable.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?flush@?$basic_ostream@_WU?$char_traits@_W@std@@@std@@QEAAAEAV12@XZ")
)]
pub extern "C" fn os_flush(this: Obj<Ostream<u16>>) -> Obj<Ostream<u16>> {
    this.flush();
    this
}

/// `void _Osfx()`: `unitbuf` flushes after an insertion.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Osfx@?$basic_ostream@_WU?$char_traits@_W@std@@@std@@QEAAXXZ")
)]
pub extern "C" fn os_osfx(this: Obj<Ostream<u16>>) {
    this.osfx();
}
