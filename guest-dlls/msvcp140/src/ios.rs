//! `ios_base` (`xiosbase`) and `basic_ios<char>` (`ios`), D169.

use core::sync::atomic::{AtomicI32, Ordering};

use guest_common::field;
use guest_common::ptr::{GuestFn, GuestPtr, fill};
use nt_types::{Ptr, narrow, wide};

use crate::layout::{BasicIos, Fnarray, IosBase, Iosarray, Slot, Smanip, SmanipInt};
use crate::{except, imports, locale, ptr};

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

/// The `ios_base` at `ios` (a `basic_ios`'s first member).
pub fn base(ios: u64) -> GuestPtr<IosBase> {
    GuestPtr::new(ios)
}

/// The `basic_ios` at `ios`.
pub fn bios(ios: u64) -> GuestPtr<BasicIos> {
    GuestPtr::new(ios)
}

pub fn rdstate(ios: u64) -> i32 {
    field!(base(ios), IosBase.mystate).read()
}

pub fn flags_of(ios: u64) -> i32 {
    field!(base(ios), IosBase.fmtfl).read()
}

pub fn rdbuf_of(ios: u64) -> u64 {
    field!(bios(ios), BasicIos.mystrbuf).get()
}

pub fn tie_of(ios: u64) -> u64 {
    field!(bios(ios), BasicIos.tiestr).get()
}

pub fn fill_of(ios: u64) -> u8 {
    field!(bios(ios), BasicIos.fillch).read()
}

/// `ios_base::clear(state, reraise)`: set the state; throw
/// `ios_base::failure` (or rethrow) when `exceptions()` asks for it.
pub fn base_clear(ios: u64, state: i32, reraise: bool) {
    let state = state & STATMASK;
    field!(base(ios), IosBase.mystate).write(state);
    let filtered = state & field!(base(ios), IosBase.except).read();
    if filtered == 0 {
        return;
    }
    if reraise {
        except::rethrow();
    }
    let msg: &[u8] = if filtered & BADBIT != 0 {
        b"ios_base::badbit set"
    } else if filtered & FAILBIT != 0 {
        b"ios_base::failbit set"
    } else {
        b"ios_base::eofbit set"
    };
    except::failure(msg)
}

/// `basic_ios::clear`: a missing stream buffer adds `badbit`.
pub fn clear(ios: u64, state: i32, reraise: bool) {
    let bad = if rdbuf_of(ios) == 0 { BADBIT } else { GOODBIT };
    base_clear(ios, state | bad, reraise);
}

/// `basic_ios::setstate`.
pub fn setstate(ios: u64, state: i32, reraise: bool) {
    clear(ios, rdstate(ios) | state, reraise);
}

/// `ios_base::event_callback`.
type EventCallback = extern "C" fn(i32, Ptr, i32);

/// `_Callfns(event)`: each registered callback, newest first.
fn callfns(ios: u64, event: i32) {
    let mut p = GuestPtr::<Fnarray>::new(field!(base(ios), IosBase.calls).get());
    while !p.is_null() {
        let f = GuestFn::<EventCallback>::new(field!(p, Fnarray.pfn).get());
        f.call((event, narrow(ios), field!(p, Fnarray.index).read()));
        p = GuestPtr::new(field!(p, Fnarray.next).get());
    }
}

/// Free a list of `_Iosarray` or `_Fnarray` nodes, `next` naming the link.
fn free_list<T>(head: u64, next: fn(GuestPtr<T>) -> GuestPtr<Ptr>) {
    let mut p = head;
    while p != 0 {
        let n = next(GuestPtr::new(p)).get();
        imports::free(p);
        p = n;
    }
}

/// `~ios_base()`: the erase callbacks, then the storage, unless this is a
/// standard stream (`_Stdstr` nonzero, D169).
pub fn base_dtor(ios: u64) {
    let b = base(ios);
    if field!(b, IosBase.stdstr).get() != 0 {
        return;
    }
    callfns(ios, ERASE_EVENT);
    free_list::<Iosarray>(field!(b, IosBase.arr).get(), |p| field!(p, Iosarray.next));
    field!(b, IosBase.arr).put(0);
    free_list::<Fnarray>(field!(b, IosBase.calls).get(), |p| field!(p, Fnarray.next));
    field!(b, IosBase.calls).put(0);
    locale::delete(field!(b, IosBase.ploc).get());
    field!(b, IosBase.ploc).put(0);
}

/// `basic_ios::init(sb, isstd)` (with `ios_base::_Init`).
pub fn init(ios: u64, sb: u64, isstd: bool) {
    let (b, bi) = (base(ios), bios(ios));
    field!(b, IosBase.ploc).put(0);
    field!(b, IosBase.stdstr).put(0);
    field!(b, IosBase.except).write(0);
    field!(b, IosBase.fmtfl).write(crt::iostream::flags::SKIPWS | crt::iostream::flags::DEC);
    field!(b, IosBase.prec).write(6);
    field!(b, IosBase.wide).write(0);
    field!(b, IosBase.arr).put(0);
    field!(b, IosBase.calls).put(0);
    base_clear(ios, GOODBIT, false);
    field!(b, IosBase.ploc).put(locale::new());
    field!(bi, BasicIos.mystrbuf).put(sb);
    field!(bi, BasicIos.tiestr).put(0);
    field!(bi, BasicIos.fillch).write(b' ');
    if sb == 0 {
        setstate(ios, BADBIT, false);
    }
    if isstd {
        // `_Addstd`: a standard stream, whose destruction is suppressed.
        field!(b, IosBase.stdstr).put(1);
    }
}

// ------------------------------------------------------------- ios_base

/// `fmtflags ios_base::flags() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?flags@ios_base@std@@QEBAHXZ"))]
pub extern "C" fn flags_get(this: u64) -> i32 {
    flags_of(this)
}

/// `fmtflags ios_base::flags(fmtflags)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?flags@ios_base@std@@QEAAHH@Z"))]
pub extern "C" fn flags_set(this: u64, f: i32) -> i32 {
    let old = flags_of(this);
    field!(base(this), IosBase.fmtfl).write(f & FMTMASK);
    old
}

/// `fmtflags ios_base::setf(fmtflags, fmtflags mask)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setf@ios_base@std@@QEAAHHH@Z"))]
pub extern "C" fn setf(this: u64, f: i32, mask: i32) -> i32 {
    let old = flags_of(this);
    field!(base(this), IosBase.fmtfl).write((old & !mask) | (f & mask & FMTMASK));
    old
}

/// `bool ios_base::good() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?good@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn good(this: u64) -> u8 {
    u8::from(rdstate(this) == GOODBIT)
}

/// `streamsize ios_base::precision() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?precision@ios_base@std@@QEBA_JXZ"))]
pub extern "C" fn precision_get(this: u64) -> i64 {
    field!(base(this), IosBase.prec).read()
}

/// `streamsize ios_base::precision(streamsize)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?precision@ios_base@std@@QEAA_J_J@Z"))]
pub extern "C" fn precision_set(this: u64, p: i64) -> i64 {
    let old = precision_get(this);
    field!(base(this), IosBase.prec).write(p);
    old
}

/// `streamsize ios_base::width() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?width@ios_base@std@@QEBA_JXZ"))]
pub extern "C" fn width_get(this: u64) -> i64 {
    field!(base(this), IosBase.wide).read()
}

/// `streamsize ios_base::width(streamsize)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?width@ios_base@std@@QEAA_J_J@Z"))]
pub extern "C" fn width_set(this: u64, w: i64) -> i64 {
    let old = width_get(this);
    field!(base(this), IosBase.wide).write(w);
    old
}

/// The function `setw` stores in its `_Smanip`: `width(n)`.
extern "C" fn setw_fn(ios: Ptr, n: i64) {
    width_set(wide(ios), n);
}

/// `_Smanip<streamsize> setw(streamsize)`: `{&f, n}`, returned through the
/// hidden pointer (a 16-byte structure, Win64).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setw@std@@YA?AU?$_Smanip@_J@1@_J@Z"))]
pub extern "C" fn setw(ret: u64, n: i64) -> u64 {
    let r = GuestPtr::<Smanip>::new(ret);
    field!(r, Smanip.pfun).put(setw_fn as extern "C" fn(Ptr, i64) as usize as u64);
    field!(r, Smanip.manarg).write(n);
    ret
}

// ------------------------------------------------------- ios_base, D881

/// `bool ios_base::bad() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?bad@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn bad(this: u64) -> u8 {
    u8::from(rdstate(this) & BADBIT != 0)
}

/// `bool ios_base::eof() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?eof@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn eof(this: u64) -> u8 {
    u8::from(rdstate(this) & EOFBIT != 0)
}

/// `bool ios_base::fail() const`: failbit or badbit.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?fail@ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn fail(this: u64) -> u8 {
    u8::from(rdstate(this) & (BADBIT | FAILBIT) != 0)
}

/// `explicit ios_base::operator bool() const`: `!fail()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??Bios_base@std@@QEBA_NXZ"))]
pub extern "C" fn operator_bool(this: u64) -> u8 {
    u8::from(fail(this) == 0)
}

/// `iostate ios_base::rdstate() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?rdstate@ios_base@std@@QEBAHXZ"))]
pub extern "C" fn rdstate_export(this: u64) -> i32 {
    rdstate(this)
}

/// `iostate ios_base::exceptions() const`: the exception mask.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?exceptions@ios_base@std@@QEBAHXZ"))]
pub extern "C" fn exceptions_get(this: u64) -> i32 {
    field!(base(this), IosBase.except).read()
}

/// `fmtflags ios_base::setf(fmtflags)`: the flags added, the old ones back.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setf@ios_base@std@@QEAAHH@Z"))]
pub extern "C" fn setf_add(this: u64, f: i32) -> i32 {
    let old = flags_of(this);
    field!(base(this), IosBase.fmtfl).write(old | (f & FMTMASK));
    old
}

/// `locale ios_base::getloc() const`, through the hidden pointer.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?getloc@ios_base@std@@QEBA?AVlocale@2@XZ"))]
pub extern "C" fn getloc(this: u64, ret: u64) -> u64 {
    locale::copy(ret, field!(base(this), IosBase.ploc).get());
    ret
}

/// The function `setprecision` stores in its `_Smanip`: `precision(n)`.
extern "C" fn setprecision_fn(ios: Ptr, n: i64) {
    precision_set(wide(ios), n);
}

/// `_Smanip<streamsize> setprecision(streamsize)`, as [`setw`].
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setprecision@std@@YA?AU?$_Smanip@_J@1@_J@Z"))]
pub extern "C" fn setprecision(ret: u64, n: i64) -> u64 {
    let r = GuestPtr::<Smanip>::new(ret);
    field!(r, Smanip.pfun).put(setprecision_fn as extern "C" fn(Ptr, i64) as usize as u64);
    field!(r, Smanip.manarg).write(n);
    ret
}

/// The function `setiosflags` stores in its `_Smanip<int>`: `setf(mask)`.
extern "C" fn setiosflags_fn(ios: Ptr, mask: i32) {
    setf_add(wide(ios), mask);
}

/// `_Smanip<int> setiosflags(int mask)` ([std.manip]), returned through
/// the hidden pointer: the function, then the `int` (its upper half
/// zero).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?setiosflags@std@@YA?AU?$_Smanip@H@1@H@Z"))]
pub extern "C" fn setiosflags(ret: u64, mask: i32) -> u64 {
    let r = GuestPtr::<SmanipInt>::new(ret);
    field!(r, SmanipInt.pfun).put(setiosflags_fn as extern "C" fn(Ptr, i32) as usize as u64);
    field!(r, SmanipInt.manarg).write(mask);
    field!(r, SmanipInt._pad0).write([0; _]);
    ret
}

// ------------------------------------------------------------- basic_ios

/// `basic_ios::basic_ios()`: the members' default initializers, nothing
/// else (`init` comes from the derived stream).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$basic_ios@DU?$char_traits@D@std@@@std@@IEAA@XZ"))]
pub extern "C" fn ctor(this: u64) -> u64 {
    fill(this, size_of::<BasicIos>() as u64, 0);
    field!(base(this), IosBase.vfptr).put(ptr::vt_ios());
    this
}

/// `basic_ios::~basic_ios()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(this: u64) {
    field!(base(this), IosBase.vfptr).put(ptr::vt_ios());
    base_dtor(this);
}

/// `basic_ios`'s scalar deleting destructor.
pub extern "C" fn ios_del(this: u64, flags: u32) -> u64 {
    dtor(this);
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `void basic_ios::clear(iostate, bool)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z")
)]
pub extern "C" fn clear_export(this: u64, state: i32, reraise: u64) {
    clear(this, state, reraise as u8 != 0);
}

/// `void basic_ios::setstate(iostate, bool)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setstate@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z")
)]
pub extern "C" fn setstate_export(this: u64, state: i32, reraise: u64) {
    setstate(this, state, reraise as u8 != 0);
}

/// `void ios_base::exceptions(iostate)`: the exception mask. A state
/// already set under the new mask throws `ios_base::failure`, as `clear`
/// does (the mask is stored as given).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?exceptions@ios_base@std@@QEAAXH@Z"))]
pub extern "C" fn exceptions_export(this: u64, mask: i32) {
    field!(base(this), IosBase.except).write(mask);
    base_clear(this, rdstate(this), false);
}

/// `char basic_ios::fill() const`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADXZ"))]
pub extern "C" fn fill_get(this: u64) -> u8 {
    fill_of(this)
}

/// `char basic_ios::fill(char)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAADD@Z"))]
pub extern "C" fn fill_set(this: u64, c: u64) -> u8 {
    let old = fill_of(this);
    field!(bios(this), BasicIos.fillch).write(c as u8);
    old
}

/// `basic_streambuf* basic_ios::rdbuf() const`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?rdbuf@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_streambuf@DU?$char_traits@D@std@@@2@XZ"
    )
)]
pub extern "C" fn rdbuf(this: u64) -> u64 {
    rdbuf_of(this)
}

/// `basic_ostream* basic_ios::tie() const`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?tie@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_ostream@DU?$char_traits@D@std@@@2@XZ"
    )
)]
pub extern "C" fn tie(this: u64) -> u64 {
    tie_of(this)
}

/// `char basic_ios::widen(char) const`: the classic `ctype<char>` maps a
/// byte to itself (D169).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?widen@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADD@Z"))]
pub extern "C" fn widen(_this: u64, c: u64) -> u8 {
    c as u8
}

/// `locale basic_ios::imbue(const locale&)`: `ios_base::imbue`, then the
/// stream buffer's `pubimbue`; the old locale through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?imbue@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAA?AVlocale@2@AEBV32@@Z")
)]
pub extern "C" fn imbue(this: u64, ret: u64, loc: u64) -> u64 {
    let ploc = field!(base(this), IosBase.ploc).get();
    locale::copy(ret, ploc);
    locale::assign(ploc, loc);
    callfns(this, IMBUE_EVENT);
    let sb = rdbuf_of(this);
    if sb != 0 {
        crate::streambuf::pubimbue(sb, loc);
    }
    ret
}

// ------------------------------------------------------- ios_base, D906

/// `bool ios_base::operator!() const`: `fail()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??7ios_base@std@@QEBA_NXZ"))]
pub extern "C" fn operator_not(this: u64) -> u8 {
    fail(this)
}

/// `static void ios_base::_Ios_base_dtor(ios_base *)`: what `~ios_base()`
/// does (the header's destructor calls it): the erase callbacks and the
/// storage, unless the object is a standard stream.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Ios_base_dtor@ios_base@std@@CAXPEAV12@@Z"))]
pub extern "C" fn ios_base_dtor(this: u64) {
    base_dtor(this);
}

/// `ios_base`'s scalar deleting destructor, the one slot of its exported
/// vftable.
pub extern "C" fn ios_base_del(this: u64, flags: u32) -> u64 {
    base_dtor(this);
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `basic_ios::swap(right)` (D906, inferred from [basic.ios.members]):
/// `ios_base`'s state, flags, precision, width, `iword`/`pword` and
/// callback lists and locale, then the tie and the fill character; the
/// stream buffers stay where they are.
pub fn swap(a: u64, b: u64) {
    if a == b {
        return;
    }
    let (x, y) = (base(a), base(b));
    macro_rules! swap_field {
        ($($f:ident),*) => {$(
            let t = field!(x, IosBase.$f).read();
            field!(x, IosBase.$f).write(field!(y, IosBase.$f).read());
            field!(y, IosBase.$f).write(t);
        )*};
    }
    swap_field!(mystate, except, fmtfl, prec, wide, arr, calls, ploc);
    let (x, y) = (bios(a), bios(b));
    let t = field!(x, BasicIos.tiestr).get();
    field!(x, BasicIos.tiestr).put(field!(y, BasicIos.tiestr).get());
    field!(y, BasicIos.tiestr).put(t);
    let t = field!(x, BasicIos.fillch).read();
    field!(x, BasicIos.fillch).write(field!(y, BasicIos.fillch).read());
    field!(y, BasicIos.fillch).write(t);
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
pub extern "C" fn ctor_sb(this: u64, sb: u64) -> u64 {
    ctor(this);
    init(this, sb, false);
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
pub extern "C" fn rdbuf_set(this: u64, sb: u64) -> u64 {
    let old = rdbuf_of(this);
    field!(bios(this), BasicIos.mystrbuf).put(sb);
    clear(this, GOODBIT, false);
    old
}

/// A new `malloc` node of `size` bytes at the head of the list `head`
/// (its `next` is the node's first word), the rest written by `fill_in`;
/// `bad_alloc` without memory.
fn push_node(head: GuestPtr<Ptr>, size: u64, fill_in: impl FnOnce(u64)) {
    let p = wide(imports::malloc(size));
    if p == 0 {
        except::bad_alloc();
    }
    GuestPtr::<Ptr>::new(p).write(head.read());
    fill_in(p);
    head.put(p);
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
pub extern "C" fn copyfmt(this: u64, right: u64) -> u64 {
    field!(bios(this), BasicIos.tiestr).put(tie_of(right));
    field!(bios(this), BasicIos.fillch).write(fill_of(right));
    if this == right {
        return this;
    }
    let (x, y) = (base(this), base(right));
    callfns(this, ERASE_EVENT);
    free_list::<Iosarray>(field!(x, IosBase.arr).get(), |p| field!(p, Iosarray.next));
    field!(x, IosBase.arr).put(0);
    free_list::<Fnarray>(field!(x, IosBase.calls).get(), |p| field!(p, Fnarray.next));
    field!(x, IosBase.calls).put(0);
    let (lx, ly) = (field!(x, IosBase.ploc).get(), field!(y, IosBase.ploc).get());
    if lx != 0 && ly != 0 {
        locale::assign(lx, ly);
    }
    field!(x, IosBase.fmtfl).write(field!(y, IosBase.fmtfl).read());
    field!(x, IosBase.prec).write(field!(y, IosBase.prec).read());
    field!(x, IosBase.wide).write(field!(y, IosBase.wide).read());
    let mut p = GuestPtr::<Iosarray>::new(field!(y, IosBase.arr).get());
    while !p.is_null() {
        let (index, lo, vp) =
            (field!(p, Iosarray.index).read(), field!(p, Iosarray.lo).read(), field!(p, Iosarray.vp).get());
        if lo != 0 || vp != 0 {
            push_node(field!(x, IosBase.arr), size_of::<Iosarray>() as u64, |n| {
                let n = GuestPtr::<Iosarray>::new(n);
                field!(n, Iosarray.index).write(index);
                field!(n, Iosarray.lo).write(lo);
                field!(n, Iosarray.vp).put(vp);
            });
        }
        p = GuestPtr::new(field!(p, Iosarray.next).get());
    }
    let mut p = GuestPtr::<Fnarray>::new(field!(y, IosBase.calls).get());
    while !p.is_null() {
        let (index, pfn) = (field!(p, Fnarray.index).read(), field!(p, Fnarray.pfn).get());
        push_node(field!(x, IosBase.calls), size_of::<Fnarray>() as u64, |n| {
            let n = GuestPtr::<Fnarray>::new(n);
            field!(n, Fnarray.index).write(index);
            field!(n, Fnarray._pad0).write([0; _]);
            field!(n, Fnarray.pfn).put(pfn);
        });
        p = GuestPtr::new(field!(p, Fnarray.next).get());
    }
    callfns(this, COPYFMT_EVENT);
    field!(x, IosBase.except).write(field!(y, IosBase.except).read() & STATMASK);
    base_clear(this, rdstate(this), false);
    this
}

/// `ios_base::Init::_Init_cnt`: the constructions not yet destroyed, -1
/// before the first.
static INIT_CNT: AtomicI32 = AtomicI32::new(-1);

/// `ios_base::Init::Init()` (`_Init_ctor`): one more live `Init` (the
/// first sets the count to 1). The standard streams are built at process
/// attach, so there is nothing else to do.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0Init@ios_base@std@@QEAA@XZ"))]
pub extern "C" fn init_ctor(this: u64) -> u64 {
    let _ = INIT_CNT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(if n >= 0 { n + 1 } else { 1 }));
    this
}

/// `ios_base::Init::~Init()` (`_Init_dtor`): one less; the last flushes
/// `cerr`, `clog` and `cout`, in that order.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1Init@ios_base@std@@QEAA@XZ"))]
pub extern "C" fn init_dtor(_this: u64) {
    if INIT_CNT.fetch_sub(1, Ordering::Relaxed) == 1 {
        for s in crate::stdstream::flushed_at_exit() {
            crate::ostream::flush(s);
        }
    }
}
