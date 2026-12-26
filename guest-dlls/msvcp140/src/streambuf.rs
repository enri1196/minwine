//! `basic_streambuf<char>` (`streambuf`) and the standard streams'
//! `basic_filebuf<char>` (`__msvc_filebuf.hpp`'s layout; behaviour of
//! [filebuf.virtuals] for an unconverted file with no buffer of its own,
//! D169).
//!
//! The get and put areas are reached through the `_IG*`/`_IP*` pointers,
//! which a derived class (a program's inlined `basic_filebuf` or
//! `basic_stringbuf`) may point elsewhere; virtual functions are called
//! through the object's own vftable.

use crt::abi::MbState;
use guest_common::field;
use guest_common::ptr::fill;

use crate::layout::{Elem, File, Filebuf, Fpos, Locale, Obj, Streambuf, StreambufVtbl};
use crate::ptr::{ByValue, GuestPtr, copy};
use crate::{alloc, imports, locale, ptr};

/// `char_traits<char>::eof()`.
pub const EOF: i32 = <u8 as Elem>::EOF;
/// `SEEK_SET`, `SEEK_CUR`, `SEEK_END` and `ios_base::seekdir` agree.
const SEEK_CUR: i32 = 1;
/// `_IOFBF` and `_IONBF` (UCRT).
const IOFBF: i32 = 0;
const IONBF: i32 = 4;

/// `n` elements on from `p`, or back.
fn step<E>(p: GuestPtr<E>, n: i32) -> GuestPtr<E> {
    GuestPtr::new(p.addr().wrapping_add((i64::from(n) as u64).wrapping_mul(size_of::<E>() as u64)))
}

/// The elements from `first` to `last`.
fn count<E>(first: GuestPtr<E>, last: GuestPtr<E>) -> i32 {
    (last.addr().wrapping_sub(first.addr()) as i64 / size_of::<E>() as i64) as i32
}

/// The get and put areas, as the header's members reach them.
impl<E: Elem> Obj<Streambuf<E>> {
    /// Where the count of the get area is.
    fn gcount(self) -> GuestPtr<i32> {
        field!(*self, Streambuf<E>.igcount).read()
    }

    fn pcount(self) -> GuestPtr<i32> {
        field!(*self, Streambuf<E>.ipcount).read()
    }

    /// Where the get pointer is.
    fn gnext(self) -> GuestPtr<GuestPtr<E>> {
        field!(*self, Streambuf<E>.ignext).read()
    }

    fn pnext(self) -> GuestPtr<GuestPtr<E>> {
        field!(*self, Streambuf<E>.ipnext).read()
    }

    pub fn eback(self) -> GuestPtr<E> {
        field!(*self, Streambuf<E>.igfirst).read().read()
    }

    pub fn gptr(self) -> GuestPtr<E> {
        self.gnext().read()
    }

    pub fn egptr(self) -> GuestPtr<E> {
        step(self.gptr(), self.gcount().read())
    }

    pub fn pbase(self) -> GuestPtr<E> {
        field!(*self, Streambuf<E>.ipfirst).read().read()
    }

    pub fn pptr(self) -> GuestPtr<E> {
        self.pnext().read()
    }

    pub fn epptr(self) -> GuestPtr<E> {
        step(self.pptr(), self.pcount().read())
    }

    /// `_Gnavail()`: the elements left in the get area.
    fn gnavail(self) -> i64 {
        if self.gptr().is_null() { 0 } else { i64::from(self.gcount().read()) }
    }

    /// `_Pnavail()`: the room left in the put area.
    fn pnavail(self) -> i64 {
        if self.pptr().is_null() { 0 } else { i64::from(self.pcount().read()) }
    }

    /// `gbump(n)`: the get pointer moves on `n`.
    fn gbump(self, n: i32) {
        let count = self.gcount();
        count.write(count.read() - n);
        let next = self.gnext();
        next.write(step(next.read(), n));
    }

    fn pbump(self, n: i32) {
        let count = self.pcount();
        count.write(count.read() - n);
        let next = self.pnext();
        next.write(step(next.read(), n));
    }

    /// `_Gninc()`: the current read position, then one past it.
    fn gninc(self) -> GuestPtr<E> {
        let old = self.gptr();
        self.gbump(1);
        old
    }

    /// `_Gndec()`: the get pointer one back, which it returns.
    fn gndec(self) -> GuestPtr<E> {
        self.gbump(-1);
        self.gptr()
    }

    /// `_Pninc()`.
    pub fn pninc(self) -> GuestPtr<E> {
        let old = self.pptr();
        self.pbump(1);
        old
    }

    fn setg(self, first: GuestPtr<E>, next: GuestPtr<E>, last: GuestPtr<E>) {
        field!(*self, Streambuf<E>.igfirst).read().write(first);
        self.gnext().write(next);
        self.gcount().write(count(next, last));
    }

    fn setp(self, first: GuestPtr<E>, next: GuestPtr<E>, last: GuestPtr<E>) {
        field!(*self, Streambuf<E>.ipfirst).read().write(first);
        self.pnext().write(next);
        self.pcount().write(count(next, last));
    }

    /// `_Init()`: the pointers at the object's own fields, no buffers.
    fn init_areas(self) {
        field!(*self, Streambuf<E>.igfirst).write(field!(*self, Streambuf<E>.gfirst));
        field!(*self, Streambuf<E>.ipfirst).write(field!(*self, Streambuf<E>.pfirst));
        field!(*self, Streambuf<E>.ignext).write(field!(*self, Streambuf<E>.gnext));
        field!(*self, Streambuf<E>.ipnext).write(field!(*self, Streambuf<E>.pnext));
        field!(*self, Streambuf<E>.igcount).write(field!(*self, Streambuf<E>.gcount));
        field!(*self, Streambuf<E>.ipcount).write(field!(*self, Streambuf<E>.pcount));
        let none = GuestPtr::null();
        self.setp(none, none, none);
        self.setg(none, none, none);
    }

    pub fn locale(self) -> Obj<Locale> {
        field!(*self, Streambuf<E>.plocale).read()
    }

    /// The constructor's work: vftable `vt`, no buffers, `new locale`.
    pub fn construct(self, vt: GuestPtr<StreambufVtbl<E>>) {
        fill(self.addr(), size_of::<Streambuf<E>>() as u64, 0);
        field!(*self, Streambuf<E>.vfptr).write(vt);
        field!(*self, Streambuf<E>.plocale).write(locale::new());
        self.init_areas();
    }

    /// The destructor's: `delete _Plocale`.
    pub fn destroy(self) {
        field!(*self, Streambuf<E>.vfptr).write(E::streambuf_vtbl());
        self.locale().delete();
    }
}

/// The virtual functions, called through the object's own vftable.
impl<E: Elem> Obj<Streambuf<E>> {
    pub fn lock(self) {
        field!(self.vtbl(), StreambufVtbl<E>.lock).read().call(self, ());
    }

    pub fn unlock(self) {
        field!(self.vtbl(), StreambufVtbl<E>.unlock).read().call(self, ());
    }

    fn overflow(self, c: E::Int) -> E::Int {
        field!(self.vtbl(), StreambufVtbl<E>.overflow).read().call(self, (c,))
    }

    fn pbackfail(self, c: E::Int) -> E::Int {
        field!(self.vtbl(), StreambufVtbl<E>.pbackfail).read().call(self, (c,))
    }

    fn showmanyc(self) -> i64 {
        field!(self.vtbl(), StreambufVtbl<E>.showmanyc).read().call(self, ())
    }

    fn underflow(self) -> E::Int {
        field!(self.vtbl(), StreambufVtbl<E>.underflow).read().call(self, ())
    }

    fn uflow(self) -> E::Int {
        field!(self.vtbl(), StreambufVtbl<E>.uflow).read().call(self, ())
    }

    /// `sgetn(p, n)`: `xsgetn()`.
    pub fn sgetn(self, p: GuestPtr<E>, n: i64) -> i64 {
        field!(self.vtbl(), StreambufVtbl<E>.xsgetn).read().call(self, (p, n))
    }

    /// `sputn(p, n)`: `xsputn()`.
    pub fn sputn(self, p: GuestPtr<E>, n: i64) -> i64 {
        field!(self.vtbl(), StreambufVtbl<E>.xsputn).read().call(self, (p, n))
    }

    /// `pubseekoff(off, way, which)`: `seekoff()`.
    pub fn pubseekoff(self, off: i64, way: i32, which: i32) -> Fpos {
        let mut pos = Fpos::default();
        let ret = GuestPtr::of(&mut pos);
        field!(self.vtbl(), StreambufVtbl<E>.seekoff).read().call(self, (ret, off, way, which));
        pos
    }

    /// `pubseekpos(pos, which)` (D881): `seekpos()`.
    pub fn pubseekpos(self, pos: GuestPtr<Fpos>, which: i32) -> Fpos {
        let mut new = Fpos::default();
        let ret = GuestPtr::of(&mut new);
        field!(self.vtbl(), StreambufVtbl<E>.seekpos).read().call(self, (ret, ByValue::of(pos), which));
        new
    }

    /// `pubsync()`: `sync()`.
    pub fn pubsync(self) -> i32 {
        field!(self.vtbl(), StreambufVtbl<E>.sync).read().call(self, ())
    }

    /// `pubimbue(loc)`: `imbue(loc)`, then the buffer's locale.
    pub fn pubimbue(self, loc: Obj<Locale>) {
        field!(self.vtbl(), StreambufVtbl<E>.imbue).read().call(self, (loc,));
        self.locale().assign(loc);
    }
}

/// What reads and writes elements through the areas and, when they end, the
/// virtual functions.
impl<E: Elem> Obj<Streambuf<E>> {
    pub fn sbumpc(self) -> E::Int {
        if self.gnavail() > 0 { self.gninc().read().to_int() } else { self.uflow() }
    }

    pub fn sgetc(self) -> E::Int {
        if self.gnavail() > 0 { self.gptr().read().to_int() } else { self.underflow() }
    }

    /// `snextc()`: step past the current element, then the next one.
    pub fn snextc(self) -> E::Int {
        if self.gnavail() > 1 {
            self.gbump(1);
            self.gptr().read().to_int()
        } else if self.sbumpc() == E::EOF {
            E::EOF
        } else {
            self.sgetc()
        }
    }

    /// `sputc(c)`: into the put area, else `overflow(c)`.
    pub fn sputc(self, c: E) -> E::Int {
        if self.pnavail() > 0 {
            self.pninc().write(c);
            c.to_int()
        } else {
            self.overflow(c.to_int())
        }
    }

    /// `sputbackc(c)` (inline in `streambuf`; used by `putback`): back one
    /// if the previous element matches, else `pbackfail(c)`.
    pub fn sputbackc(self, c: E) -> E::Int {
        if self.can_back() && step(self.gptr(), -1).read() == c {
            self.gndec().read().to_int()
        } else {
            self.pbackfail(c.to_int())
        }
    }

    /// Is there an element before the get pointer in its area?
    fn can_back(self) -> bool {
        let g = self.gptr();
        !g.is_null() && self.eback().addr() < g.addr()
    }

    /// The base's `uflow()`: `underflow()`, then the element it made
    /// available, consumed.
    pub fn base_uflow(self) -> E::Int {
        if self.underflow() == E::EOF { E::EOF } else { self.gninc().read().to_int() }
    }

    /// The base's `xsgetn`: from the get area, then `uflow()` until `eof`.
    pub fn base_xsgetn(self, mut p: GuestPtr<E>, count: i64) -> i64 {
        let mut left = count;
        while left > 0 {
            let avail = self.gnavail();
            if avail > 0 {
                let n = avail.min(left);
                copy(p, self.gptr(), n as usize);
                p = p.add(n as usize);
                left -= n;
                self.gbump(n as i32);
            } else {
                let c = self.uflow();
                if c == E::EOF {
                    break;
                }
                p.write(E::from_int(c));
                p = p.add(1);
                left -= 1;
            }
        }
        count - left.max(0)
    }

    /// The base's `xsputn`: into the put area, then `overflow()` until it
    /// fails.
    pub fn base_xsputn(self, mut p: GuestPtr<E>, count: i64) -> i64 {
        let mut left = count;
        while left > 0 {
            let avail = self.pnavail();
            if avail > 0 {
                let n = avail.min(left);
                copy(self.pptr(), p, n as usize);
                p = p.add(n as usize);
                left -= n;
                self.pbump(n as i32);
            } else if self.overflow(p.read().to_int()) == E::EOF {
                break;
            } else {
                p = p.add(1);
                left -= 1;
            }
        }
        count - left.max(0)
    }
}

impl Fpos {
    /// `fpos(off)`, with the conversion state `state`.
    fn at(off: i64, state: MbState) -> Fpos {
        Fpos { myoff: off, fpos: 0, state }
    }

    /// `fpos(off_type(-1))`: no position.
    pub fn bad() -> Fpos {
        Fpos::at(-1, MbState::default())
    }

    /// `operator streamoff()`.
    pub fn offset(&self) -> i64 {
        self.myoff.wrapping_add(self.fpos)
    }
}

// ------------------------------------------------------------- exports

/// `basic_streambuf::basic_streambuf()`: no buffers, `new locale`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAA@XZ"))]
pub extern "C" fn ctor(this: Obj<Streambuf<u8>>) -> Obj<Streambuf<u8>> {
    this.construct(ptr::vt_streambuf());
    this
}

/// `basic_streambuf::~basic_streambuf()`: `delete _Plocale`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(this: Obj<Streambuf<u8>>) {
    this.destroy();
}

/// `basic_streambuf`'s scalar deleting destructor.
pub extern "C" fn sb_del(this: Obj<Streambuf<u8>>, flags: u32) -> Obj<Streambuf<u8>> {
    this.destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// `virtual void _Lock()` and `_Unlock()`: nothing (overridden by
/// `basic_filebuf`).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Lock@?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn _Lock(_this: Obj<Streambuf<u8>>) {}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Unlock@?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn _Unlock(_this: Obj<Streambuf<u8>>) {}

/// `overflow(int)` and `pbackfail(int)` of the base: always `eof`.
pub extern "C" fn sb_eof1(_this: Obj<Streambuf<u8>>, _c: i32) -> i32 {
    EOF
}

/// `underflow()` of the base: `eof`. Exported since D881.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?underflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn sb_eof0(_this: Obj<Streambuf<u8>>) -> i32 {
    EOF
}

/// `virtual streamsize showmanyc()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?showmanyc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JXZ")
)]
pub extern "C" fn showmanyc(_this: Obj<Streambuf<u8>>) -> i64 {
    0
}

/// `virtual int uflow()`: `underflow()`, then the character it made
/// available, consumed.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?uflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn uflow(this: Obj<Streambuf<u8>>) -> i32 {
    this.base_uflow()
}

/// `virtual streamsize xsgetn(char*, streamsize)`: from the get area, then
/// `uflow()` until `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsgetn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JPEAD_J@Z")
)]
pub extern "C" fn xsgetn(this: Obj<Streambuf<u8>>, p: GuestPtr<u8>, count: i64) -> i64 {
    this.base_xsgetn(p, count)
}

/// `virtual streamsize xsputn(const char*, streamsize)`: into the put
/// area, then `overflow()` until it fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsputn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JPEBD_J@Z")
)]
pub extern "C" fn xsputn(this: Obj<Streambuf<u8>>, p: GuestPtr<u8>, count: i64) -> i64 {
    this.base_xsputn(p, count)
}

/// `seekoff()` of the base: `pos_type(off_type(-1))`. Exported since D881.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?seekoff@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA?AV?$fpos@U_Mbstatet@@@2@_JHH@Z"
    )
)]
pub extern "C" fn sb_seekoff(
    _this: Obj<Streambuf<u8>>,
    ret: GuestPtr<Fpos>,
    _off: i64,
    _way: i32,
    _which: i32,
) -> GuestPtr<Fpos> {
    ret.write(Fpos::bad());
    ret
}

/// `seekpos()` of the base: `pos_type(off_type(-1))`. Exported since D881.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?seekpos@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA?AV?$fpos@U_Mbstatet@@@2@V32@H@Z"
    )
)]
pub extern "C" fn sb_seekpos(
    _this: Obj<Streambuf<u8>>,
    ret: GuestPtr<Fpos>,
    _pos: GuestPtr<Fpos>,
    _which: i32,
) -> GuestPtr<Fpos> {
    ret.write(Fpos::bad());
    ret
}

/// `virtual basic_streambuf* setbuf(char*, streamsize)`: `this`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setbuf@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAPEAV12@PEAD_J@Z")
)]
pub extern "C" fn setbuf(this: Obj<Streambuf<u8>>, _p: GuestPtr<u8>, _n: i64) -> Obj<Streambuf<u8>> {
    this
}

/// `virtual int sync()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sync@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn sync(_this: Obj<Streambuf<u8>>) -> i32 {
    0
}

/// `virtual void imbue(const locale&)`: nothing.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?imbue@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAXAEBVlocale@2@@Z")
)]
pub extern "C" fn imbue(_this: Obj<Streambuf<u8>>, _loc: Obj<Locale>) {}

/// `locale getloc() const`, through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?getloc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEBA?AVlocale@2@XZ")
)]
pub extern "C" fn getloc(this: Obj<Streambuf<u8>>, ret: Obj<Locale>) -> Obj<Locale> {
    ret.copy_construct(this.locale());
    ret
}

/// `int sbumpc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sbumpc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn sbumpc(this: Obj<Streambuf<u8>>) -> i32 {
    this.sbumpc()
}

/// `int sgetc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sgetc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn sgetc(this: Obj<Streambuf<u8>>) -> i32 {
    this.sgetc()
}

/// `int sputc(char)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHD@Z")
)]
pub extern "C" fn sputc(this: Obj<Streambuf<u8>>, c: u8) -> i32 {
    this.sputc(c)
}

/// `streamsize sputn(const char*, streamsize)`: `xsputn()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JPEBD_J@Z")
)]
pub extern "C" fn sputn(this: Obj<Streambuf<u8>>, p: GuestPtr<u8>, n: i64) -> i64 {
    this.sputn(p, n)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?eback@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn eback(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.eback()
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?gptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn gptr(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.gptr()
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?egptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn egptr(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.egptr()
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pbase@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn pbase(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.pbase()
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn pptr(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.pptr()
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?epptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn epptr(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.epptr()
}

/// `char* _Gninc()`: the current read position, then one past it.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Gninc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ")
)]
pub extern "C" fn _Gninc(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.gninc()
}

/// `char* _Pninc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Pninc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ")
)]
pub extern "C" fn _Pninc(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.pninc()
}

/// `void _Init()`: the pointers at the object's own fields, no buffers.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Init@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXXZ")
)]
pub extern "C" fn _Init(this: Obj<Streambuf<u8>>) {
    this.init_areas();
}

// ------------------------------------------------------------ D881

/// `void _Init(char **gf, char **gn, int *gc, char **pf, char **pn, int
/// *pc)`: the get and put pointers and counts live where these point.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Init@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAPEAD0PEAH001@Z")
)]
pub extern "C" fn init_at(
    this: Obj<Streambuf<u8>>,
    gf: GuestPtr<GuestPtr<u8>>,
    gn: GuestPtr<GuestPtr<u8>>,
    gc: GuestPtr<i32>,
    pf: GuestPtr<GuestPtr<u8>>,
    pn: GuestPtr<GuestPtr<u8>>,
    pc: GuestPtr<i32>,
) {
    field!(*this, Streambuf<u8>.igfirst).write(gf);
    field!(*this, Streambuf<u8>.ipfirst).write(pf);
    field!(*this, Streambuf<u8>.ignext).write(gn);
    field!(*this, Streambuf<u8>.ipnext).write(pn);
    field!(*this, Streambuf<u8>.igcount).write(gc);
    field!(*this, Streambuf<u8>.ipcount).write(pc);
}

/// `void gbump(int)`: the get pointer moves on `n`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?gbump@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXH@Z")
)]
pub extern "C" fn gbump(this: Obj<Streambuf<u8>>, n: i32) {
    this.gbump(n);
}

/// `void pbump(int)`: the put pointer moves on `n`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pbump@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXH@Z")
)]
pub extern "C" fn pbump(this: Obj<Streambuf<u8>>, n: i32) {
    this.pbump(n);
}

/// `void setg(char *first, char *next, char *last)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setg@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAD00@Z")
)]
pub extern "C" fn setg(this: Obj<Streambuf<u8>>, first: GuestPtr<u8>, next: GuestPtr<u8>, last: GuestPtr<u8>) {
    this.setg(first, next, last);
}

/// `void setp(char *first, char *last)`: the put pointer at `first`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setp@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAD0@Z")
)]
pub extern "C" fn setp(this: Obj<Streambuf<u8>>, first: GuestPtr<u8>, last: GuestPtr<u8>) {
    this.setp(first, first, last);
}

/// `void setp(char *first, char *next, char *last)`, Microsoft's form with
/// the put pointer given.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setp@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAD00@Z")
)]
pub extern "C" fn setp_next(this: Obj<Streambuf<u8>>, first: GuestPtr<u8>, next: GuestPtr<u8>, last: GuestPtr<u8>) {
    this.setp(first, next, last);
}

/// `streamsize _Gnavail() const`: the characters left in the get area.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Gnavail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBA_JXZ")
)]
pub extern "C" fn gnavail(this: Obj<Streambuf<u8>>) -> i64 {
    this.gnavail()
}

/// `streamsize _Pnavail() const`: the room left in the put area.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Pnavail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBA_JXZ")
)]
pub extern "C" fn pnavail(this: Obj<Streambuf<u8>>) -> i64 {
    this.pnavail()
}

/// `char *_Gndec()`: the get pointer one back, which it returns.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Gndec@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ")
)]
pub extern "C" fn gndec(this: Obj<Streambuf<u8>>) -> GuestPtr<u8> {
    this.gndec()
}

/// `streamsize in_avail()` ([streambuf.pub.get]): the get area's count if
/// it has any, else `showmanyc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?in_avail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JXZ")
)]
pub extern "C" fn in_avail(this: Obj<Streambuf<u8>>) -> i64 {
    let n = this.gnavail();
    if n > 0 { n } else { this.showmanyc() }
}

/// `int pubsync()`: `sync()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pubsync@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn pubsync(this: Obj<Streambuf<u8>>) -> i32 {
    this.pubsync()
}

/// `int snextc()`: step past the current character, then the next one.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?snextc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn snextc(this: Obj<Streambuf<u8>>) -> i32 {
    this.snextc()
}

/// `virtual int pbackfail(int)` of the base: `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pbackfail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHH@Z")
)]
pub extern "C" fn pbackfail(_this: Obj<Streambuf<u8>>, _c: i32) -> i32 {
    EOF
}

// ------------------------------------------------- the standard filebufs

impl Obj<Filebuf> {
    /// The C stream; null for none.
    fn file(self) -> GuestPtr<File> {
        field!(*self, Filebuf.myfile).read()
    }

    /// `_Mychar`, the one-character putback buffer.
    fn mychar(self) -> GuestPtr<u8> {
        field!(*self, Filebuf.mychar)
    }

    /// Is the get area that buffer?
    fn is_back(self) -> bool {
        self.base().eback() == self.mychar()
    }

    /// Construct it in static storage: a `basic_filebuf` over the ucrtbase
    /// stream `f`, with no buffer of its own.
    pub fn construct(self, f: GuestPtr<File>) {
        fill(self.addr(), size_of::<Filebuf>() as u64, 0);
        self.base().construct(ptr::vt_filebuf());
        field!(*self, Filebuf.myfile).write(f);
    }

    /// `_Reset_back()`: leave the one-character putback buffer.
    fn reset_back(self) {
        if self.is_back() {
            let first = field!(*self, Filebuf.set_eback).read();
            self.base().setg(first, first, field!(*self, Filebuf.set_egptr).read());
        }
    }

    /// `_Set_back()`: the get area becomes `_Mychar`.
    fn set_back(self) {
        if !self.is_back() {
            field!(*self, Filebuf.set_eback).write(self.base().eback());
            field!(*self, Filebuf.set_egptr).write(self.base().egptr());
        }
        let c = self.mychar();
        self.base().setg(c, c, c.add(1));
    }

    /// Is there a character left in the get area? Unlike `_Gnavail()`, by
    /// its pointers.
    fn has_next(self) -> bool {
        let g = self.base().gptr();
        !g.is_null() && g.addr() < self.base().egptr().addr()
    }

    /// The position `off` of the C stream, in the buffer's state.
    fn position(self, off: i64) -> Fpos {
        Fpos::at(off, field!(*self, Filebuf.state).read())
    }
}

/// The standard filebufs are static: destroying one frees nothing.
pub extern "C" fn fb_del(this: Obj<Filebuf>, _flags: u32) -> Obj<Filebuf> {
    this
}

/// `_Lock()`: `_lock_file` on the C stream.
pub extern "C" fn fb_lock(this: Obj<Filebuf>) {
    if !this.file().is_null() {
        imports::_lock_file(this.file());
    }
}

/// `_Unlock()`: `_unlock_file`.
pub extern "C" fn fb_unlock(this: Obj<Filebuf>) {
    if !this.file().is_null() {
        imports::_unlock_file(this.file());
    }
}

/// `overflow(c)`: `eof` asks for nothing and succeeds (`not_eof`); a
/// character goes to `fputc`.
pub extern "C" fn fb_overflow(this: Obj<Filebuf>, c: i32) -> i32 {
    if c == EOF {
        return 0;
    }
    if this.base().pnavail() > 0 {
        this.base().pninc().write(c as u8);
        return c;
    }
    if this.file().is_null() {
        return EOF;
    }
    if imports::fputc(c & 0xFF, this.file()) == EOF { EOF } else { c }
}

/// `pbackfail(c)`: back up in the get area if the character matches, else
/// `ungetc` into the C stream, else the `_Mychar` buffer.
pub extern "C" fn fb_pbackfail(this: Obj<Filebuf>, c: i32) -> i32 {
    let sb = this.base();
    if sb.can_back() && (c == EOF || step(sb.gptr(), -1).read() == c as u8) {
        sb.gndec();
        return if c == EOF { 0 } else { c };
    }
    if this.file().is_null() || c == EOF {
        return EOF;
    }
    if imports::ungetc(c & 0xFF, this.file()) != EOF {
        return c;
    }
    if sb.gptr() != this.mychar() {
        this.mychar().write(c as u8);
        this.set_back();
        return c;
    }
    EOF
}

/// `underflow()`: the next character, left in the stream.
pub extern "C" fn fb_underflow(this: Obj<Filebuf>) -> i32 {
    let sb = this.base();
    if this.has_next() {
        return sb.gptr().read().to_int();
    }
    let c = sb.uflow();
    if c == EOF {
        return EOF;
    }
    sb.pbackfail(c);
    c
}

/// `uflow()`: the next character, consumed (`fgetc`).
pub extern "C" fn fb_uflow(this: Obj<Filebuf>) -> i32 {
    if this.has_next() {
        return this.base().gninc().read().to_int();
    }
    if this.file().is_null() {
        return EOF;
    }
    this.reset_back();
    let c = imports::fgetc(this.file());
    if c == EOF { EOF } else { c & 0xFF }
}

/// `xsgetn(p, n)`: the get area first, then `fread`.
pub extern "C" fn fb_xsgetn(this: Obj<Filebuf>, mut p: GuestPtr<u8>, count: i64) -> i64 {
    if count <= 0 {
        return 0;
    }
    let sb = this.base();
    let mut left = count;
    let avail = sb.gnavail();
    if avail > 0 {
        let n = avail.min(left);
        copy(p, sb.gptr(), n as usize);
        p = p.add(n as usize);
        left -= n;
        sb.gbump(n as i32);
    }
    if left > 0 && !this.file().is_null() {
        this.reset_back();
        left -= imports::fread(p, 1, left as usize, this.file()) as i64;
    }
    count - left
}

/// `xsputn(p, n)`: `fwrite`.
pub extern "C" fn fb_xsputn(this: Obj<Filebuf>, p: GuestPtr<u8>, count: i64) -> i64 {
    if count <= 0 || this.file().is_null() {
        return 0;
    }
    imports::fwrite(p, 1, count as usize, this.file()) as i64
}

/// `seekoff(off, way, which)`: `_fseeki64` and the new position; a
/// putback character counts for a relative seek.
pub extern "C" fn fb_seekoff(
    this: Obj<Filebuf>,
    ret: GuestPtr<Fpos>,
    mut off: i64,
    way: i32,
    _which: i32,
) -> GuestPtr<Fpos> {
    let f = this.file();
    if this.base().gptr() == this.mychar() && way == SEEK_CUR {
        off -= 1;
    }
    let moved = !f.is_null() && ((off == 0 && way == SEEK_CUR) || imports::_fseeki64(f, off, way) == 0);
    let pos = if moved { imports::_ftelli64(f) } else { -1 };
    if pos < 0 {
        ret.write(Fpos::bad());
    } else {
        this.reset_back();
        ret.write(this.position(pos));
    }
    ret
}

/// `seekpos(pos, which)`: to the absolute position, with its state.
pub extern "C" fn fb_seekpos(
    this: Obj<Filebuf>,
    ret: GuestPtr<Fpos>,
    pos: GuestPtr<Fpos>,
    _which: i32,
) -> GuestPtr<Fpos> {
    let f = this.file();
    let pos = pos.read();
    if f.is_null() || imports::_fseeki64(f, pos.offset(), 0) != 0 {
        ret.write(Fpos::bad());
    } else {
        field!(*this, Filebuf.state).write(pos.state);
        this.reset_back();
        ret.write(this.position(pos.offset()));
    }
    ret
}

/// `setbuf(p, n)`: `setvbuf` on the C stream (unbuffered for `(0, 0)`).
pub extern "C" fn fb_setbuf(this: Obj<Filebuf>, p: GuestPtr<u8>, n: i64) -> Obj<Filebuf> {
    let mode = if p.is_null() && n == 0 { IONBF } else { IOFBF };
    if this.file().is_null() || imports::setvbuf(this.file(), p, mode, n as usize) != 0 {
        return Obj::null();
    }
    this.base().init_areas();
    this
}

/// `sync()`: `fflush` the C stream.
pub extern "C" fn fb_sync(this: Obj<Filebuf>) -> i32 {
    if this.file().is_null() || imports::fflush(this.file()) >= 0 { 0 } else { -1 }
}

/// `imbue(loc)`: only a non-converting `codecvt` is supported here; a
/// converting one fails visibly (D169).
pub extern "C" fn fb_imbue(_this: Obj<Filebuf>, loc: Obj<Locale>) {
    if !locale::codecvt_of(loc).always_noconv() {
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
}

// ------------------------------------------------------------ D906

/// `virtual int overflow(int)` of the base: `eof` ([streambuf.virt.put]).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?overflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHH@Z")
)]
pub extern "C" fn overflow(_this: Obj<Streambuf<u8>>, _c: i32) -> i32 {
    EOF
}

/// `streamsize sgetn(char *, streamsize)`: `xsgetn()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sgetn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JPEAD_J@Z")
)]
pub extern "C" fn sgetn(this: Obj<Streambuf<u8>>, p: GuestPtr<u8>, n: i64) -> i64 {
    this.sgetn(p, n)
}

/// `void swap(basic_streambuf &right)` ([streambuf.assign]): the get and
/// put areas (through each object's `_IG*`/`_IP*` pointers, as `setg` and
/// `setp` reach them) and the locales change places.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?swap@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXAEAV12@@Z")
)]
pub extern "C" fn swap(this: Obj<Streambuf<u8>>, right: Obj<Streambuf<u8>>) {
    if this == right {
        return;
    }
    let areas = |s: Obj<Streambuf<u8>>| ((s.eback(), s.gptr(), s.egptr()), (s.pbase(), s.pptr(), s.epptr()));
    let (a, b) = (areas(this), areas(right));
    for (s, (get, put)) in [(this, b), (right, a)] {
        s.setg(get.0, get.1, get.2);
        s.setp(put.0, put.1, put.2);
    }
    let (la, lb) = (field!(*this, Streambuf<u8>.plocale), field!(*right, Streambuf<u8>.plocale));
    let t = la.read();
    la.write(lb.read());
    lb.write(t);
}
