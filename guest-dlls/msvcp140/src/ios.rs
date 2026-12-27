//! `ios_base` (`xiosbase`) and `basic_ios<char>` (`ios`), D169.

use core::sync::atomic::{AtomicI32, Ordering};

use guest_common::field;
use guest_common::ptr::fill;

use crate::layout::{
    BasicIos, Elem, Flag, Fnarray, IosBase, IosInit, Iosarray, Locale, Obj, Ostream, Smanip, SmanipInt, Streambuf,
};
use crate::ptr::{Function, GuestPtr};
use crate::{alloc, except, locale};

pub const GOODBIT: i32 = 0;
pub const EOFBIT: i32 = 1;
pub const FAILBIT: i32 = 2;
pub const BADBIT: i32 = 4;
/// `_Statmask`.
const STATMASK: i32 = 0x17;
/// `_Fmtmask`.
const FMTMASK: i32 = 0xFFFF;
/// `ios_base::event`.
const ERASE_EVENT: i32 = 0;
const IMBUE_EVENT: i32 = 1;

/// An `ios_base::failure` that a stream's new state asks for, not thrown
/// yet. A C++ exception runs no `Drop` of ours, so what holds a lock returns
/// it (`?` drops the guards), and what holds none raises it (D1349).
#[must_use]
pub struct Failure(i32);

impl Failure {
    /// Throw it.
    pub fn raise(self) -> ! {
        except::failure(if self.0 & BADBIT != 0 {
            b"ios_base::badbit set"
        } else if self.0 & FAILBIT != 0 {
            b"ios_base::failbit set"
        } else {
            b"ios_base::eofbit set"
        })
    }
}

/// A stream's buffer, locked until this goes: the header's `_Sentry_base`.
/// It unlocks the buffer that the stream has then.
#[must_use = "the buffer is unlocked when this is dropped"]
pub struct BufferGuard<E: Elem>(Obj<BasicIos<E>>);

impl<E: Elem> Drop for BufferGuard<E> {
    fn drop(&mut self) {
        if let Some(sb) = self.0.rdbuf().some() {
            sb.unlock();
        }
    }
}

/// `ios_base`'s members, inline in the header.
impl Obj<IosBase> {
    pub fn rdstate(self) -> i32 {
        field!(*self, IosBase.mystate).read()
    }

    pub fn flags(self) -> i32 {
        field!(*self, IosBase.fmtfl).read()
    }

    /// `flags(f)`: the old ones come back.
    pub fn set_flags(self, f: i32) -> i32 {
        let old = self.flags();
        field!(*self, IosBase.fmtfl).write(f & FMTMASK);
        old
    }

    pub fn precision(self) -> i64 {
        field!(*self, IosBase.prec).read()
    }

    pub fn set_precision(self, p: i64) -> i64 {
        let old = self.precision();
        field!(*self, IosBase.prec).write(p);
        old
    }

    pub fn width(self) -> i64 {
        field!(*self, IosBase.wide).read()
    }

    pub fn set_width(self, w: i64) -> i64 {
        let old = self.width();
        field!(*self, IosBase.wide).write(w);
        old
    }

    pub fn exceptions(self) -> i32 {
        field!(*self, IosBase.except).read()
    }

    pub fn good(self) -> bool {
        self.rdstate() == GOODBIT
    }

    /// `fail()`: failbit or badbit.
    pub fn fail(self) -> bool {
        self.rdstate() & (BADBIT | FAILBIT) != 0
    }

    pub fn locale(self) -> Obj<Locale> {
        field!(*self, IosBase.ploc).read()
    }

    /// `clear(state)` without its exception: set the state, and the failure
    /// to raise when `exceptions()` asks for one.
    fn try_clear(self, state: i32) -> Result<(), Failure> {
        let state = state & STATMASK;
        field!(*self, IosBase.mystate).write(state);
        let filtered = state & self.exceptions();
        if filtered == 0 { Ok(()) } else { Err(Failure(filtered)) }
    }

    /// `ios_base::clear(state, reraise)`: set the state; throw
    /// `ios_base::failure` (or rethrow) when `exceptions()` asks for it.
    fn clear(self, state: i32, reraise: bool) {
        match self.try_clear(state) {
            Ok(()) => {}
            Err(_) if reraise => except::rethrow(),
            Err(failure) => failure.raise(),
        }
    }

    /// `_Callfns(event)`: each registered callback, newest first.
    fn call_callbacks(self, event: i32) {
        let mut p = field!(*self, IosBase.calls).read();
        while !p.is_null() {
            field!(p, Fnarray.pfn).read().call((event, self, field!(p, Fnarray.index).read()));
            p = field!(p, Fnarray.next).read();
        }
    }

    /// Free the `iword`/`pword` storage and the callbacks.
    fn free_lists(self) {
        free_list(field!(*self, IosBase.arr), |p| field!(p, Iosarray.next));
        free_list(field!(*self, IosBase.calls), |p| field!(p, Fnarray.next));
    }

    /// `~ios_base()`: the erase callbacks, then the storage, unless this is
    /// a standard stream (`_Stdstr` nonzero, D169).
    fn destroy(self) {
        if field!(*self, IosBase.stdstr).read() != 0 {
            return;
        }
        self.call_callbacks(ERASE_EVENT);
        self.free_lists();
        self.locale().delete();
        field!(*self, IosBase.ploc).write(Obj::null());
    }
}

/// `basic_ios`'s members.
impl<E: Elem> Obj<BasicIos<E>> {
    pub fn rdbuf(self) -> Obj<Streambuf<E>> {
        field!(*self, BasicIos<E>.mystrbuf).read()
    }

    pub fn tie(self) -> Obj<Ostream<E>> {
        field!(*self, BasicIos<E>.tiestr).read()
    }

    pub fn set_tie(self, os: Obj<Ostream<E>>) {
        field!(*self, BasicIos<E>.tiestr).write(os);
    }

    pub fn fill(self) -> E {
        field!(*self, BasicIos<E>.fillch).read()
    }

    /// `state`, to which a missing stream buffer adds `badbit`.
    fn with_buffer(self, state: i32) -> i32 {
        if self.rdbuf().is_null() { state | BADBIT } else { state }
    }

    /// `clear(state, reraise)`.
    pub fn clear(self, state: i32, reraise: bool) {
        self.base().clear(self.with_buffer(state), reraise);
    }

    /// `setstate(state)` for a function that holds a lock: the exception is
    /// the caller's to raise.
    pub fn try_setstate(self, state: i32) -> Result<(), Failure> {
        self.base().try_clear(self.with_buffer(self.base().rdstate() | state))
    }

    pub fn setstate(self, state: i32, reraise: bool) {
        self.clear(self.base().rdstate() | state, reraise);
    }

    /// Lock the stream's buffer, if it has one, until the guard goes.
    pub fn lock(self) -> BufferGuard<E> {
        if let Some(sb) = self.rdbuf().some() {
            sb.lock();
        }
        BufferGuard(self)
    }

    /// The default constructor: the members' default initializers, nothing
    /// else (`init` comes from the derived stream).
    pub fn construct(self) {
        fill(self.addr(), size_of::<BasicIos<E>>() as u64, 0);
        field!(*self.base(), IosBase.vfptr).write(E::ios_vtbl());
    }

    /// The destructor.
    pub fn destroy(self) {
        field!(*self.base(), IosBase.vfptr).write(E::ios_vtbl());
        self.base().destroy();
    }

    /// `basic_ios::init(sb, isstd)` (with `ios_base::_Init`).
    pub fn init(self, sb: Obj<Streambuf<E>>, isstd: bool) {
        let b = self.base();
        field!(*b, IosBase.ploc).write(Obj::null());
        field!(*b, IosBase.stdstr).write(0);
        field!(*b, IosBase.except).write(0);
        field!(*b, IosBase.fmtfl).write(crt::iostream::flags::SKIPWS | crt::iostream::flags::DEC);
        field!(*b, IosBase.prec).write(6);
        field!(*b, IosBase.wide).write(0);
        field!(*b, IosBase.arr).write(GuestPtr::null());
        field!(*b, IosBase.calls).write(GuestPtr::null());
        b.clear(GOODBIT, false);
        field!(*b, IosBase.ploc).write(locale::new());
        field!(*self, BasicIos<E>.mystrbuf).write(sb);
        self.set_tie(Obj::null());
        field!(*self, BasicIos<E>.fillch).write(E::SPACE);
        if sb.is_null() {
            self.setstate(BADBIT, false);
        }
        if isstd {
            // `_Addstd`: a standard stream, whose destruction is suppressed.
            field!(*b, IosBase.stdstr).write(1);
        }
    }

    /// `basic_ios::swap(right)` (D906, inferred from [basic.ios.members]):
    /// `ios_base`'s state, flags, precision, width, `iword`/`pword` and
    /// callback lists and locale, then the tie and the fill character; the
    /// stream buffers stay where they are.
    pub fn swap(self, right: Obj<BasicIos<E>>) {
        if self == right {
            return;
        }
        let (x, y) = (self.base(), right.base());
        macro_rules! swap_field {
            ($($f:ident),*) => {$(
                let t = field!(*x, IosBase.$f).read();
                field!(*x, IosBase.$f).write(field!(*y, IosBase.$f).read());
                field!(*y, IosBase.$f).write(t);
            )*};
        }
        swap_field!(mystate, except, fmtfl, prec, wide, arr, calls, ploc);
        let (tie, fill) = (self.tie(), self.fill());
        self.set_tie(right.tie());
        field!(*self, BasicIos<E>.fillch).write(right.fill());
        right.set_tie(tie);
        field!(*right, BasicIos<E>.fillch).write(fill);
    }
}

/// Free the list of `_Iosarray` or `_Fnarray` nodes at `head`, `next` naming
/// the link, and leave it empty.
fn free_list<T>(head: GuestPtr<GuestPtr<T>>, next: fn(GuestPtr<T>) -> GuestPtr<GuestPtr<T>>) {
    let mut p = head.read();
    while !p.is_null() {
        let n = next(p).read();
        alloc::free(p);
        p = n;
    }
    head.write(GuestPtr::null());
}

// ------------------------------------------------------------- ios_base

/// `fmtflags ios_base::flags() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?flags@ios_base@std@@QEBAHXZ"))]
pub extern "C" fn flags_get(this: Obj<IosBase>) -> i32 {
    this.flags()
}

/// `fmtflags ios_base::flags(fmtflags)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?flags@ios_base@std@@QEAAHH@Z"))]
pub extern "C" fn flags_set(this: Obj<IosBase>, f: i32) -> i32 {
    this.set_flags(f)
}

/// `fmtflags ios_base::setf(fmtflags, fmtflags mask)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setf@ios_base@std@@QEAAHHH@Z"))]
pub extern "C" fn setf(this: Obj<IosBase>, f: i32, mask: i32) -> i32 {
    let old = this.flags();
    field!(*this, IosBase.fmtfl).write((old & !mask) | (f & mask & FMTMASK));
    old
}

/// `bool ios_base::good() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?good@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn good(this: Obj<IosBase>) -> bool {
    this.good()
}

/// `streamsize ios_base::precision() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?precision@ios_base@std@@QEBA_JXZ"))]
pub extern "C" fn precision_get(this: Obj<IosBase>) -> i64 {
    this.precision()
}

/// `streamsize ios_base::precision(streamsize)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?precision@ios_base@std@@QEAA_J_J@Z"))]
pub extern "C" fn precision_set(this: Obj<IosBase>, p: i64) -> i64 {
    this.set_precision(p)
}

/// `streamsize ios_base::width() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?width@ios_base@std@@QEBA_JXZ"))]
pub extern "C" fn width_get(this: Obj<IosBase>) -> i64 {
    this.width()
}

/// `streamsize ios_base::width(streamsize)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?width@ios_base@std@@QEAA_J_J@Z"))]
pub extern "C" fn width_set(this: Obj<IosBase>, w: i64) -> i64 {
    this.set_width(w)
}

/// `_Smanip<streamsize> setw(streamsize)`: `{&f, n}`, returned through the
/// hidden pointer (a 16-byte structure, Win64).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setw@std@@YA?AU?$_Smanip@_J@1@_J@Z"))]
pub extern "C" fn setw(ret: GuestPtr<Smanip>, n: i64) -> GuestPtr<Smanip> {
    /// What the program's `<<` calls with the stream.
    extern "C" fn apply(ios: Obj<IosBase>, n: i64) {
        ios.set_width(n);
    }
    field!(ret, Smanip.pfun).write(Function::of(apply));
    field!(ret, Smanip.manarg).write(n);
    ret
}

// ------------------------------------------------------- ios_base, D881

/// `bool ios_base::bad() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?bad@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn bad(this: Obj<IosBase>) -> bool {
    this.rdstate() & BADBIT != 0
}

/// `bool ios_base::eof() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?eof@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn eof(this: Obj<IosBase>) -> bool {
    this.rdstate() & EOFBIT != 0
}

/// `bool ios_base::fail() const`: failbit or badbit.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?fail@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn fail(this: Obj<IosBase>) -> bool {
    this.fail()
}

/// `explicit ios_base::operator bool() const`: `!fail()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??Bios_base@std@@QEBA_NXZ"))]
pub extern "C" fn operator_bool(this: Obj<IosBase>) -> bool {
    !this.fail()
}

/// `iostate ios_base::rdstate() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?rdstate@ios_base@std@@QEBAHXZ"))]
pub extern "C" fn rdstate(this: Obj<IosBase>) -> i32 {
    this.rdstate()
}

/// `iostate ios_base::exceptions() const`: the exception mask.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?exceptions@ios_base@std@@QEBAHXZ"))]
pub extern "C" fn exceptions_get(this: Obj<IosBase>) -> i32 {
    this.exceptions()
}

/// `fmtflags ios_base::setf(fmtflags)`: the flags added, the old ones back.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setf@ios_base@std@@QEAAHH@Z"))]
pub extern "C" fn setf_add(this: Obj<IosBase>, f: i32) -> i32 {
    let old = this.flags();
    field!(*this, IosBase.fmtfl).write(old | (f & FMTMASK));
    old
}

/// `locale ios_base::getloc() const`, through the hidden pointer.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?getloc@ios_base@std@@QEBA?AVlocale@2@XZ"))]
pub extern "C" fn getloc(this: Obj<IosBase>, ret: Obj<Locale>) -> Obj<Locale> {
    ret.copy_construct(this.locale());
    ret
}

/// `_Smanip<streamsize> setprecision(streamsize)`, as [`setw`].
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setprecision@std@@YA?AU?$_Smanip@_J@1@_J@Z"))]
pub extern "C" fn setprecision(ret: GuestPtr<Smanip>, n: i64) -> GuestPtr<Smanip> {
    extern "C" fn apply(ios: Obj<IosBase>, n: i64) {
        ios.set_precision(n);
    }
    field!(ret, Smanip.pfun).write(Function::of(apply));
    field!(ret, Smanip.manarg).write(n);
    ret
}

/// `_Smanip<int> setiosflags(int mask)` ([std.manip]), returned through
/// the hidden pointer: the function, then the `int` (its upper half
/// zero).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setiosflags@std@@YA?AU?$_Smanip@H@1@H@Z"))]
pub extern "C" fn setiosflags(ret: GuestPtr<SmanipInt>, mask: i32) -> GuestPtr<SmanipInt> {
    /// `setf(mask)`.
    extern "C" fn apply(ios: Obj<IosBase>, mask: i32) {
        setf_add(ios, mask);
    }
    field!(ret, SmanipInt.pfun).write(Function::of(apply));
    field!(ret, SmanipInt.manarg).write(mask);
    field!(ret, SmanipInt._pad0).write([0; _]);
    ret
}

// ------------------------------------------------------------- basic_ios

/// `basic_ios::basic_ios()`: the members' default initializers, nothing
/// else (`init` comes from the derived stream).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$basic_ios@DU?$char_traits@D@std@@@std@@IEAA@XZ"))]
pub extern "C" fn ctor(this: Obj<BasicIos<u8>>) -> Obj<BasicIos<u8>> {
    this.construct();
    this
}

/// `basic_ios::~basic_ios()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(this: Obj<BasicIos<u8>>) {
    this.destroy();
}

/// `basic_ios`'s scalar deleting destructor.
pub extern "C" fn ios_del(this: Obj<BasicIos<u8>>, flags: u32) -> Obj<BasicIos<u8>> {
    this.destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// `void basic_ios::clear(iostate, bool)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z")
)]
pub extern "C" fn clear(this: Obj<BasicIos<u8>>, state: i32, reraise: Flag) {
    this.clear(state, reraise.get());
}

/// `void basic_ios::setstate(iostate, bool)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setstate@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z")
)]
pub extern "C" fn setstate(this: Obj<BasicIos<u8>>, state: i32, reraise: Flag) {
    this.setstate(state, reraise.get());
}

/// `void ios_base::exceptions(iostate)`: the exception mask. A state
/// already set under the new mask throws `ios_base::failure`, as `clear`
/// does (the mask is stored as given).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?exceptions@ios_base@std@@QEAAXH@Z"))]
pub extern "C" fn exceptions_set(this: Obj<IosBase>, mask: i32) {
    field!(*this, IosBase.except).write(mask);
    this.clear(this.rdstate(), false);
}

/// `char basic_ios::fill() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADXZ"))]
pub extern "C" fn fill_get(this: Obj<BasicIos<u8>>) -> u8 {
    this.fill()
}

/// `char basic_ios::fill(char)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAADD@Z"))]
pub extern "C" fn fill_set(this: Obj<BasicIos<u8>>, c: u8) -> u8 {
    let old = this.fill();
    field!(*this, BasicIos<u8>.fillch).write(c);
    old
}

/// `basic_streambuf* basic_ios::rdbuf() const`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?rdbuf@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_streambuf@DU?$char_traits@D@std@@@2@XZ"
    )
)]
pub extern "C" fn rdbuf(this: Obj<BasicIos<u8>>) -> Obj<Streambuf<u8>> {
    this.rdbuf()
}

/// `basic_ostream* basic_ios::tie() const`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?tie@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_ostream@DU?$char_traits@D@std@@@2@XZ"
    )
)]
pub extern "C" fn tie(this: Obj<BasicIos<u8>>) -> Obj<Ostream<u8>> {
    this.tie()
}

/// `char basic_ios::widen(char) const`: the classic `ctype<char>` maps a
/// byte to itself (D169).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?widen@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADD@Z"))]
pub extern "C" fn widen(_this: Obj<BasicIos<u8>>, c: u8) -> u8 {
    c
}

/// `locale basic_ios::imbue(const locale&)`: `ios_base::imbue`, then the
/// stream buffer's `pubimbue`; the old locale through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?imbue@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAA?AVlocale@2@AEBV32@@Z")
)]
pub extern "C" fn imbue(this: Obj<BasicIos<u8>>, ret: Obj<Locale>, loc: Obj<Locale>) -> Obj<Locale> {
    let own = this.base().locale();
    ret.copy_construct(own);
    own.assign(loc);
    this.base().call_callbacks(IMBUE_EVENT);
    if let Some(sb) = this.rdbuf().some() {
        sb.pubimbue(loc);
    }
    ret
}

// ------------------------------------------------------- ios_base, D906

/// `bool ios_base::operator!() const`: `fail()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??7ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn operator_not(this: Obj<IosBase>) -> bool {
    this.fail()
}

/// `static void ios_base::_Ios_base_dtor(ios_base *)`: what `~ios_base()`
/// does (the header's destructor calls it): the erase callbacks and the
/// storage, unless the object is a standard stream.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Ios_base_dtor@ios_base@std@@CAXPEAV12@@Z"))]
pub extern "C" fn ios_base_dtor(this: Obj<IosBase>) {
    this.destroy();
}

/// `ios_base`'s scalar deleting destructor, the one slot of its exported
/// vftable.
pub extern "C" fn ios_base_del(this: Obj<IosBase>, flags: u32) -> Obj<IosBase> {
    this.destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

// ------------------------------------------------------------- D911

/// `ios_base::event::copyfmt_event`.
const COPYFMT_EVENT: i32 = 2;

/// `explicit basic_ios::basic_ios(basic_streambuf *sb)`: the default
/// members, then `init(sb)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_ios@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z"
    )
)]
pub extern "C" fn ctor_sb(this: Obj<BasicIos<u8>>, sb: Obj<Streambuf<u8>>) -> Obj<BasicIos<u8>> {
    this.construct();
    this.init(sb, false);
    this
}

/// `basic_streambuf *basic_ios::rdbuf(basic_streambuf *sb)`: the new
/// buffer, then `clear()` (which adds `badbit` for a null one and may
/// throw); the old buffer back.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?rdbuf@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAPEAV?$basic_streambuf@DU?$char_traits@D@std@@@2@PEAV32@@Z"
    )
)]
pub extern "C" fn rdbuf_set(this: Obj<BasicIos<u8>>, sb: Obj<Streambuf<u8>>) -> Obj<Streambuf<u8>> {
    let old = this.rdbuf();
    field!(*this, BasicIos<u8>.mystrbuf).write(sb);
    this.clear(GOODBIT, false);
    old
}

/// A new node at the head of the list `head`, linked through `next`, for the
/// caller to fill in; `bad_alloc` without memory.
fn push_node<T>(head: GuestPtr<GuestPtr<T>>, next: fn(GuestPtr<T>) -> GuestPtr<GuestPtr<T>>) -> GuestPtr<T> {
    let node = alloc::block::<T>(1).unwrap_or_else(|| except::bad_alloc());
    next(node).write(head.read());
    head.write(node);
    node
}

/// `basic_ios& basic_ios::copyfmt(const basic_ios &right)`: the tie and
/// the fill character, then `ios_base::copyfmt` ([basic.ios.members]):
/// unless `right` is this object, the erase callbacks run and the
/// `iword`/`pword` and callback storage is freed; the locale, flags,
/// precision and width are copied, then each nonzero `iword`/`pword`
/// entry and each callback (each list rebuilt by insertion at its head,
/// as `_Findarr` and `register_callback` do); the `copyfmt_event`
/// callbacks run; and last the exception mask, which may throw.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?copyfmt@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAAEAV12@AEBV12@@Z")
)]
pub extern "C" fn copyfmt(this: Obj<BasicIos<u8>>, right: Obj<BasicIos<u8>>) -> Obj<BasicIos<u8>> {
    this.set_tie(right.tie());
    field!(*this, BasicIos<u8>.fillch).write(right.fill());
    if this == right {
        return this;
    }
    let (x, y) = (this.base(), right.base());
    x.call_callbacks(ERASE_EVENT);
    x.free_lists();
    if let (Some(to), Some(from)) = (x.locale().some(), y.locale().some()) {
        to.assign(from);
    }
    field!(*x, IosBase.fmtfl).write(y.flags());
    x.set_precision(y.precision());
    x.set_width(y.width());
    let mut p = field!(*y, IosBase.arr).read();
    while !p.is_null() {
        let (lo, vp) = (field!(p, Iosarray.lo).read(), field!(p, Iosarray.vp).read());
        if lo != 0 || !vp.is_null() {
            let n = push_node(field!(*x, IosBase.arr), |n| field!(n, Iosarray.next));
            field!(n, Iosarray.index).write(field!(p, Iosarray.index).read());
            field!(n, Iosarray.lo).write(lo);
            field!(n, Iosarray.vp).write(vp);
        }
        p = field!(p, Iosarray.next).read();
    }
    let mut p = field!(*y, IosBase.calls).read();
    while !p.is_null() {
        let n = push_node(field!(*x, IosBase.calls), |n| field!(n, Fnarray.next));
        field!(n, Fnarray.index).write(field!(p, Fnarray.index).read());
        field!(n, Fnarray._pad0).write([0; _]);
        field!(n, Fnarray.pfn).write(field!(p, Fnarray.pfn).read());
        p = field!(p, Fnarray.next).read();
    }
    x.call_callbacks(COPYFMT_EVENT);
    field!(*x, IosBase.except).write(y.exceptions() & STATMASK);
    x.clear(x.rdstate(), false);
    this
}

/// `ios_base::Init::_Init_cnt`: the constructions not yet destroyed, -1
/// before the first.
static INIT_CNT: AtomicI32 = AtomicI32::new(-1);

/// `ios_base::Init::Init()` (`_Init_ctor`): one more live `Init` (the
/// first sets the count to 1). The standard streams are built at process
/// attach, so there is nothing else to do.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0Init@ios_base@std@@QEAA@XZ"))]
pub extern "C" fn init_ctor(this: Obj<IosInit>) -> Obj<IosInit> {
    let _ = INIT_CNT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(if n >= 0 { n + 1 } else { 1 }));
    this
}

/// `ios_base::Init::~Init()` (`_Init_dtor`): one less; the last flushes
/// `cerr`, `clog` and `cout`, in that order.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1Init@ios_base@std@@QEAA@XZ"))]
pub extern "C" fn init_dtor(_this: Obj<IosInit>) {
    if INIT_CNT.fetch_sub(1, Ordering::Relaxed) == 1 {
        for s in crate::stdstream::flushed_at_exit() {
            s.flush();
        }
    }
}
