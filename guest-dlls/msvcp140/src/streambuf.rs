//! `basic_streambuf<char>` (`streambuf`) and the standard streams'
//! `basic_filebuf<char>` (`__msvc_filebuf.hpp`'s layout; behaviour of
//! [filebuf.virtuals] for an unconverted file with no buffer of its own,
//! D169).
//!
//! The get and put areas are reached through the `_IG*`/`_IP*` pointers,
//! which a derived class (a program's inlined `basic_filebuf` or
//! `basic_stringbuf`) may point elsewhere; virtual functions are called
//! through the object's own vftable.

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, copy, fill, read_u8, write_u8};
use nt_types::{Ptr, narrow, wide};

use crate::layout::{Filebuf, Fpos, Slot as _, Streambuf, StreambufSlot as Slot, vfn};
use crate::{imports, locale, ptr};

pub const EOF: i32 = -1;
/// `SEEK_SET`, `SEEK_CUR`, `SEEK_END` and `ios_base::seekdir` agree.
const SEEK_CUR: i32 = 1;
/// `_IOFBF` and `_IONBF` (UCRT).
const IOFBF: i32 = 0;
const IONBF: i32 = 4;

fn sb(this: u64) -> GuestPtr<Streambuf> {
    GuestPtr::new(this)
}

fn fb(this: u64) -> GuestPtr<Filebuf> {
    GuestPtr::new(this)
}

/// The pointer `_IG*`/`_IP*` member `f` holds: where the get or put
/// pointer or count lives.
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

pub fn eback_of(this: u64) -> u64 {
    igfirst(this).get()
}

pub fn gptr_of(this: u64) -> u64 {
    ignext(this).get()
}

pub fn egptr_of(this: u64) -> u64 {
    gptr_of(this).wrapping_add(igcount(this).read() as i64 as u64)
}

pub fn pbase_of(this: u64) -> u64 {
    ipfirst(this).get()
}

pub fn pptr_of(this: u64) -> u64 {
    ipnext(this).get()
}

pub fn epptr_of(this: u64) -> u64 {
    pptr_of(this).wrapping_add(ipcount(this).read() as i64 as u64)
}

fn gnavail(this: u64) -> i64 {
    if gptr_of(this) != 0 { i64::from(igcount(this).read()) } else { 0 }
}

fn pnavail(this: u64) -> i64 {
    if pptr_of(this) != 0 { i64::from(ipcount(this).read()) } else { 0 }
}

fn gninc(this: u64) -> u64 {
    let c = igcount(this);
    c.write(c.read() - 1);
    let n = ignext(this);
    let old = n.get();
    n.put(old + 1);
    old
}

fn gnpreinc(this: u64) -> u64 {
    gninc(this) + 1
}

fn pninc(this: u64) -> u64 {
    let c = ipcount(this);
    c.write(c.read() - 1);
    let n = ipnext(this);
    let old = n.get();
    n.put(old + 1);
    old
}

fn gbump(this: u64, n: i32) {
    let c = igcount(this);
    c.write(c.read() - n);
    let p = ignext(this);
    p.put(p.get().wrapping_add(n as i64 as u64));
}

fn pbump(this: u64, n: i32) {
    let c = ipcount(this);
    c.write(c.read() - n);
    let p = ipnext(this);
    p.put(p.get().wrapping_add(n as i64 as u64));
}

fn setg(this: u64, first: u64, next: u64, last: u64) {
    igfirst(this).put(first);
    ignext(this).put(next);
    igcount(this).write(last.wrapping_sub(next) as i32);
}

fn setp(this: u64, first: u64, last: u64) {
    ipfirst(this).put(first);
    ipnext(this).put(first);
    ipcount(this).write(last.wrapping_sub(first) as i32);
}

fn init_areas(this: u64) {
    let s = sb(this);
    field!(s, Streambuf.igfirst).put(field!(s, Streambuf.gfirst).addr());
    field!(s, Streambuf.ipfirst).put(field!(s, Streambuf.pfirst).addr());
    field!(s, Streambuf.ignext).put(field!(s, Streambuf.gnext).addr());
    field!(s, Streambuf.ipnext).put(field!(s, Streambuf.pnext).addr());
    field!(s, Streambuf.igcount).put(field!(s, Streambuf.gcount).addr());
    field!(s, Streambuf.ipcount).put(field!(s, Streambuf.pcount).addr());
    setp(this, 0, 0);
    setg(this, 0, 0, 0);
}

fn uchar(c: u64) -> i32 {
    i32::from(read_u8(c))
}

// The virtual functions, called through the object's vftable.

fn v_overflow(this: u64, c: i32) -> i32 {
    ptr::member_int_int(vfn(this, Slot::Overflow), this, c)
}

fn v_underflow(this: u64) -> i32 {
    ptr::member_int(vfn(this, Slot::Underflow), this)
}

fn v_uflow(this: u64) -> i32 {
    ptr::member_int(vfn(this, Slot::Uflow), this)
}

fn v_pbackfail(this: u64, c: i32) -> i32 {
    ptr::member_int_int(vfn(this, Slot::Pbackfail), this, c)
}

/// `_Lock()` through the vftable.
pub fn lock(this: u64) {
    ptr::member(vfn(this, Slot::Lock), this);
}

/// `_Unlock()` through the vftable.
pub fn unlock(this: u64) {
    ptr::member(vfn(this, Slot::Unlock), this);
}

/// `pubsync()`: `sync()`.
pub fn pubsync(this: u64) -> i32 {
    ptr::member_int(vfn(this, Slot::Sync), this)
}

/// `sgetn()`: `xsgetn()`.
pub fn sgetn(this: u64, p: u64, n: i64) -> i64 {
    ptr::member_count(vfn(this, Slot::Xsgetn), this, narrow(p), n)
}

/// `pubseekoff(off, way, which)`: `seekoff()`, the position as a
/// `streamoff`.
pub fn pubseekoff(this: u64, off: i64, way: i32, which: i32) -> i64 {
    let mut pos = Fpos::default();
    seekoff_into(this, addr_of(&mut pos), off, way, which);
    pos.myoff.wrapping_add(pos.fpos)
}

/// `pubseekpos(pos, which)` (D881): `seekpos()` with the 24-byte position
/// by reference, the result as a `streamoff`.
pub fn pubseekpos(this: u64, pos: u64, which: i32) -> i64 {
    let mut ret = Fpos::default();
    ptr::member_seekpos(vfn(this, Slot::Seekpos), this, narrow(addr_of(&mut ret)), ptr::fpos_arg(pos), which);
    ret.myoff.wrapping_add(ret.fpos)
}

/// `seekoff` with the result written to `ret` (for `tellg`).
pub fn seekoff_into(this: u64, ret: u64, off: i64, way: i32, which: i32) {
    ptr::member_seekoff(vfn(this, Slot::Seekoff), this, narrow(ret), off, way, which);
}

/// `pubimbue(loc)`: `imbue(loc)`, then the buffer's locale.
pub fn pubimbue(this: u64, loc: u64) {
    ptr::member_at(vfn(this, Slot::Imbue), this, narrow(loc));
    locale::assign(field!(sb(this), Streambuf.plocale).get(), loc);
}

// ------------------------------------------------------------- exports

/// `basic_streambuf::basic_streambuf()`: no buffers, `new locale`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??0?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAA@XZ"))]
pub extern "C" fn ctor(this: u64) -> u64 {
    fill(this, size_of::<Streambuf>() as u64, 0);
    field!(sb(this), Streambuf.vfptr).put(ptr::vt_streambuf());
    field!(sb(this), Streambuf.plocale).put(locale::new());
    init_areas(this);
    this
}

/// `basic_streambuf::~basic_streambuf()`: `delete _Plocale`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(this: u64) {
    field!(sb(this), Streambuf.vfptr).put(ptr::vt_streambuf());
    locale::delete(field!(sb(this), Streambuf.plocale).get());
}

/// `basic_streambuf`'s scalar deleting destructor.
pub extern "C" fn sb_del(this: u64, flags: u32) -> u64 {
    dtor(this);
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `virtual void _Lock()` and `_Unlock()`: nothing (overridden by
/// `basic_filebuf`).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Lock@?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn _Lock(_this: u64) {}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Unlock@?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAAXXZ")
)]
pub extern "C" fn _Unlock(_this: u64) {}

/// `overflow(int)` and `pbackfail(int)` of the base: always `eof`.
pub extern "C" fn sb_eof1(_this: u64, _c: i32) -> i32 {
    EOF
}

/// `underflow()` of the base: `eof`. Exported since D881.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?underflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn sb_eof0(_this: u64) -> i32 {
    EOF
}

/// `virtual streamsize showmanyc()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?showmanyc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JXZ")
)]
pub extern "C" fn showmanyc(_this: u64) -> i64 {
    0
}

/// `virtual int uflow()`: `underflow()`, then the character it made
/// available, consumed.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?uflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn uflow(this: u64) -> i32 {
    if v_underflow(this) == EOF { EOF } else { uchar(gninc(this)) }
}

/// `virtual streamsize xsgetn(char*, streamsize)`: from the get area, then
/// `uflow()` until `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsgetn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JPEAD_J@Z")
)]
pub extern "C" fn xsgetn(this: u64, mut p: u64, count: i64) -> i64 {
    let mut left = count;
    while left > 0 {
        let avail = gnavail(this);
        if avail > 0 {
            let n = avail.min(left);
            copy(p, gptr_of(this), n as u64);
            p += n as u64;
            left -= n;
            gbump(this, n as i32);
        } else {
            let c = v_uflow(this);
            if c == EOF {
                break;
            }
            write_u8(p, c as u8);
            p += 1;
            left -= 1;
        }
    }
    count - left.max(0)
}

/// `virtual streamsize xsputn(const char*, streamsize)`: into the put
/// area, then `overflow()` until it fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?xsputn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JPEBD_J@Z")
)]
pub extern "C" fn xsputn(this: u64, mut p: u64, count: i64) -> i64 {
    let mut left = count;
    while left > 0 {
        let avail = pnavail(this);
        if avail > 0 {
            let n = avail.min(left);
            copy(pptr_of(this), p, n as u64);
            p += n as u64;
            left -= n;
            pbump(this, n as i32);
        } else if v_overflow(this, uchar(p)) == EOF {
            break;
        } else {
            p += 1;
            left -= 1;
        }
    }
    count - left.max(0)
}

/// `pos_type(off_type(-1))` into `ret`.
pub fn bad_pos(ret: u64) -> u64 {
    let r = GuestPtr::<Fpos>::new(ret);
    field!(r, Fpos.myoff).write(-1);
    field!(r, Fpos.fpos).write(0);
    field!(r, Fpos.state).write(Default::default());
    ret
}

/// `seekoff()` of the base: `pos_type(off_type(-1))`. Exported since D881.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?seekoff@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA?AV?$fpos@U_Mbstatet@@@2@_JHH@Z"
    )
)]
pub extern "C" fn sb_seekoff(_this: u64, ret: u64, _off: i64, _way: i32, _which: i32) -> u64 {
    bad_pos(ret)
}

/// `seekpos()` of the base: `pos_type(off_type(-1))`. Exported since D881.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "?seekpos@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA?AV?$fpos@U_Mbstatet@@@2@V32@H@Z"
    )
)]
pub extern "C" fn sb_seekpos(_this: u64, ret: u64, _pos: u64, _which: i32) -> u64 {
    bad_pos(ret)
}

/// `virtual basic_streambuf* setbuf(char*, streamsize)`: `this`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setbuf@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAPEAV12@PEAD_J@Z")
)]
pub extern "C" fn setbuf(this: u64, _p: u64, _n: i64) -> u64 {
    this
}

/// `virtual int sync()`: 0.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sync@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ")
)]
pub extern "C" fn sync(_this: u64) -> i32 {
    0
}

/// `virtual void imbue(const locale&)`: nothing.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?imbue@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAXAEBVlocale@2@@Z")
)]
pub extern "C" fn imbue(_this: u64, _loc: u64) {}

/// `locale getloc() const`, through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?getloc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEBA?AVlocale@2@XZ")
)]
pub extern "C" fn getloc(this: u64, ret: u64) -> u64 {
    locale::copy(ret, field!(sb(this), Streambuf.plocale).get());
    ret
}

/// `int sbumpc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sbumpc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn sbumpc(this: u64) -> i32 {
    if gnavail(this) > 0 { uchar(gninc(this)) } else { v_uflow(this) }
}

/// `int sgetc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sgetc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn sgetc(this: u64) -> i32 {
    if gnavail(this) > 0 { uchar(gptr_of(this)) } else { v_underflow(this) }
}

/// `snextc()` (inline in `streambuf`; used by our extractors).
pub fn snextc(this: u64) -> i32 {
    if gnavail(this) > 1 {
        uchar(gnpreinc(this))
    } else if sbumpc(this) == EOF {
        EOF
    } else {
        sgetc(this)
    }
}

/// `int sputc(char)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHD@Z")
)]
pub extern "C" fn sputc(this: u64, c: u64) -> i32 {
    let c = c as u8;
    if pnavail(this) > 0 {
        write_u8(pninc(this), c);
        i32::from(c)
    } else {
        v_overflow(this, i32::from(c))
    }
}

/// `streamsize sputn(const char*, streamsize)`: `xsputn()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sputn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JPEBD_J@Z")
)]
pub extern "C" fn sputn(this: u64, p: u64, n: i64) -> i64 {
    ptr::member_count(vfn(this, Slot::Xsputn), this, narrow(p), n)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?eback@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn eback(this: u64) -> u64 {
    eback_of(this)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?gptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn gptr(this: u64) -> u64 {
    gptr_of(this)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?egptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn egptr(this: u64) -> u64 {
    egptr_of(this)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pbase@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn pbase(this: u64) -> u64 {
    pbase_of(this)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn pptr(this: u64) -> u64 {
    pptr_of(this)
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?epptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ")
)]
pub extern "C" fn epptr(this: u64) -> u64 {
    epptr_of(this)
}

/// `char* _Gninc()`: the current read position, then one past it.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Gninc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ")
)]
pub extern "C" fn _Gninc(this: u64) -> u64 {
    gninc(this)
}

/// `char* _Pninc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Pninc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ")
)]
pub extern "C" fn _Pninc(this: u64) -> u64 {
    pninc(this)
}

/// `void _Init()`: the pointers at the object's own fields, no buffers.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Init@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXXZ")
)]
pub extern "C" fn _Init(this: u64) {
    init_areas(this);
}

// ------------------------------------------------------------ D881

/// `void _Init(char **gf, char **gn, int *gc, char **pf, char **pn, int
/// *pc)`: the get and put pointers and counts live where these point.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Init@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAPEAD0PEAH001@Z")
)]
pub extern "C" fn init_at(this: u64, gf: u64, gn: u64, gc: u64, pf: u64, pn: u64, pc: u64) {
    let s = sb(this);
    field!(s, Streambuf.igfirst).put(gf);
    field!(s, Streambuf.ipfirst).put(pf);
    field!(s, Streambuf.ignext).put(gn);
    field!(s, Streambuf.ipnext).put(pn);
    field!(s, Streambuf.igcount).put(gc);
    field!(s, Streambuf.ipcount).put(pc);
}

/// `void gbump(int)`: the get pointer moves on `n`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?gbump@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXH@Z")
)]
pub extern "C" fn gbump_export(this: u64, n: i32) {
    gbump(this, n);
}

/// `void pbump(int)`: the put pointer moves on `n`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pbump@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXH@Z")
)]
pub extern "C" fn pbump_export(this: u64, n: i32) {
    pbump(this, n);
}

/// `void setg(char *first, char *next, char *last)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setg@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAD00@Z")
)]
pub extern "C" fn setg_export(this: u64, first: u64, next: u64, last: u64) {
    setg(this, first, next, last);
}

/// `void setp(char *first, char *last)`: the put pointer at `first`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setp@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAD0@Z")
)]
pub extern "C" fn setp_export(this: u64, first: u64, last: u64) {
    setp(this, first, last);
}

/// `void setp(char *first, char *next, char *last)`, Microsoft's form with
/// the put pointer given.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?setp@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXPEAD00@Z")
)]
pub extern "C" fn setp_next(this: u64, first: u64, next: u64, last: u64) {
    ipfirst(this).put(first);
    ipnext(this).put(next);
    ipcount(this).write(last.wrapping_sub(next) as i32);
}

/// `streamsize _Gnavail() const`: the characters left in the get area.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Gnavail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBA_JXZ")
)]
pub extern "C" fn gnavail_export(this: u64) -> i64 {
    gnavail(this)
}

/// `streamsize _Pnavail() const`: the room left in the put area.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Pnavail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBA_JXZ")
)]
pub extern "C" fn pnavail_export(this: u64) -> i64 {
    pnavail(this)
}

/// `char *_Gndec()`: the get pointer one back, which it returns.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Gndec@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ")
)]
pub extern "C" fn gndec(this: u64) -> u64 {
    let c = igcount(this);
    c.write(c.read() + 1);
    let n = ignext(this);
    let p = n.get().wrapping_sub(1);
    n.put(p);
    p
}

/// `streamsize in_avail()` ([streambuf.pub.get]): the get area's count if
/// it has any, else `showmanyc()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?in_avail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JXZ")
)]
pub extern "C" fn in_avail(this: u64) -> i64 {
    let n = gnavail(this);
    if n > 0 { n } else { ptr::member_long(vfn(this, Slot::Showmanyc), this) }
}

/// `int pubsync()`: `sync()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pubsync@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn pubsync_export(this: u64) -> i32 {
    pubsync(this)
}

/// `int snextc()`: step past the current character, then the next one.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?snextc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn snextc_export(this: u64) -> i32 {
    snextc(this)
}

/// `virtual int pbackfail(int)` of the base: `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?pbackfail@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHH@Z")
)]
pub extern "C" fn pbackfail(_this: u64, _c: i32) -> i32 {
    EOF
}

/// `int sputbackc(char)` (inline in `streambuf`; used by `putback`): back
/// one if the previous character matches, else `pbackfail(c)`.
pub fn sputbackc(this: u64, c: u8) -> i32 {
    let g = gptr_of(this);
    if g != 0 && eback_of(this) < g && GuestPtr::<u8>::new(g - 1).read() == c {
        uchar(gndec(this))
    } else {
        v_pbackfail(this, i32::from(c))
    }
}

// ------------------------------------------------- the standard filebufs

fn file(this: u64) -> u64 {
    field!(fb(this), Filebuf.myfile).get()
}

/// The address of `_Mychar`, the one-character putback buffer.
fn mychar(this: u64) -> u64 {
    field!(fb(this), Filebuf.mychar).addr()
}

/// Make the object at `this` (static storage) a `basic_filebuf` over the
/// ucrtbase stream `f`, with no buffer of its own.
pub fn filebuf_init(this: u64, f: u64) {
    fill(this, size_of::<Filebuf>() as u64, 0);
    field!(sb(this), Streambuf.vfptr).put(ptr::vt_filebuf());
    field!(sb(this), Streambuf.plocale).put(locale::new());
    init_areas(this);
    field!(fb(this), Filebuf.myfile).put(f);
}

/// `_Reset_back()`: leave the one-character putback buffer.
fn reset_back(this: u64) {
    if eback_of(this) == mychar(this) {
        let e = field!(fb(this), Filebuf.set_eback).get();
        setg(this, e, e, field!(fb(this), Filebuf.set_egptr).get());
    }
}

/// `_Set_back()`: the get area becomes `_Mychar`.
fn set_back(this: u64) {
    if eback_of(this) != mychar(this) {
        field!(fb(this), Filebuf.set_eback).put(eback_of(this));
        field!(fb(this), Filebuf.set_egptr).put(egptr_of(this));
    }
    let c = mychar(this);
    setg(this, c, c, c + 1);
}

/// The standard filebufs are static: destroying one frees nothing.
pub extern "C" fn fb_del(this: u64, _flags: u32) -> u64 {
    this
}

/// `_Lock()`: `_lock_file` on the C stream.
pub extern "C" fn fb_lock(this: u64) {
    if file(this) != 0 {
        imports::_lock_file(file(this));
    }
}

/// `_Unlock()`: `_unlock_file`.
pub extern "C" fn fb_unlock(this: u64) {
    if file(this) != 0 {
        imports::_unlock_file(file(this));
    }
}

/// `overflow(c)`: `eof` asks for nothing and succeeds (`not_eof`); a
/// character goes to `fputc`.
pub extern "C" fn fb_overflow(this: u64, c: i32) -> i32 {
    if c == EOF {
        return 0;
    }
    if pnavail(this) > 0 {
        write_u8(pninc(this), c as u8);
        return c;
    }
    if file(this) == 0 {
        return EOF;
    }
    if imports::fputc(c & 0xFF, file(this)) == EOF { EOF } else { c }
}

/// `pbackfail(c)`: back up in the get area if the character matches, else
/// `ungetc` into the C stream, else the `_Mychar` buffer.
pub extern "C" fn fb_pbackfail(this: u64, c: i32) -> i32 {
    let g = gptr_of(this);
    if g != 0 && eback_of(this) < g && (c == EOF || uchar(g - 1) == c & 0xFF) {
        ignext(this).put(g - 1);
        let cnt = igcount(this);
        cnt.write(cnt.read() + 1);
        return if c == EOF { 0 } else { c };
    }
    if file(this) == 0 || c == EOF {
        return EOF;
    }
    if imports::ungetc(c & 0xFF, file(this)) != EOF {
        return c;
    }
    if g != mychar(this) {
        field!(fb(this), Filebuf.mychar).write(c as u8);
        set_back(this);
        return c;
    }
    EOF
}

/// `underflow()`: the next character, left in the stream.
pub extern "C" fn fb_underflow(this: u64) -> i32 {
    let g = gptr_of(this);
    if g != 0 && g < egptr_of(this) {
        return uchar(g);
    }
    let c = v_uflow(this);
    if c == EOF {
        return EOF;
    }
    v_pbackfail(this, c);
    c
}

/// `uflow()`: the next character, consumed (`fgetc`).
pub extern "C" fn fb_uflow(this: u64) -> i32 {
    let g = gptr_of(this);
    if g != 0 && g < egptr_of(this) {
        return uchar(gninc(this));
    }
    if file(this) == 0 {
        return EOF;
    }
    reset_back(this);
    let c = imports::fgetc(file(this));
    if c == EOF { EOF } else { c & 0xFF }
}

/// `xsgetn(p, n)`: the get area first, then `fread`.
pub extern "C" fn fb_xsgetn(this: u64, mut p: u64, count: i64) -> i64 {
    if count <= 0 {
        return 0;
    }
    let mut left = count;
    let avail = gnavail(this);
    if avail > 0 {
        let n = avail.min(left);
        copy(p, gptr_of(this), n as u64);
        p += n as u64;
        left -= n;
        gbump(this, n as i32);
    }
    if left > 0 && file(this) != 0 {
        reset_back(this);
        left -= wide(imports::fread(p, 1, left as u64, file(this))) as i64;
    }
    count - left
}

/// `xsputn(p, n)`: `fwrite`.
pub extern "C" fn fb_xsputn(this: u64, p: u64, count: i64) -> i64 {
    if count <= 0 || file(this) == 0 {
        return 0;
    }
    wide(imports::fwrite(p, 1, count as u64, file(this))) as i64
}

fn pos_at(this: u64, ret: u64, pos: i64) -> u64 {
    let r = GuestPtr::<Fpos>::new(ret);
    field!(r, Fpos.myoff).write(pos);
    field!(r, Fpos.fpos).write(0);
    field!(r, Fpos.state).write(field!(fb(this), Filebuf.state).read());
    ret
}

/// `seekoff(off, way, which)`: `_fseeki64` and the new position; a
/// putback character counts for a relative seek.
pub extern "C" fn fb_seekoff(this: u64, ret: u64, mut off: i64, way: i32, _which: i32) -> u64 {
    let f = file(this);
    if gptr_of(this) == mychar(this) && way == SEEK_CUR {
        off -= 1;
    }
    if f == 0 || ((off != 0 || way != SEEK_CUR) && imports::_fseeki64(f, off, way) != 0) {
        return bad_pos(ret);
    }
    let pos = imports::_ftelli64(f);
    if pos < 0 {
        return bad_pos(ret);
    }
    reset_back(this);
    pos_at(this, ret, pos)
}

/// `seekpos(pos, which)`: to the absolute position, with its state.
pub extern "C" fn fb_seekpos(this: u64, ret: u64, pos: u64, _which: i32) -> u64 {
    let f = file(this);
    let p = GuestPtr::<Fpos>::new(pos);
    let off = field!(p, Fpos.myoff).read().wrapping_add(field!(p, Fpos.fpos).read());
    if f == 0 || imports::_fseeki64(f, off, 0) != 0 {
        return bad_pos(ret);
    }
    field!(fb(this), Filebuf.state).write(field!(p, Fpos.state).read());
    reset_back(this);
    pos_at(this, ret, off)
}

/// `setbuf(p, n)`: `setvbuf` on the C stream (unbuffered for `(0, 0)`).
pub extern "C" fn fb_setbuf(this: u64, p: u64, n: i64) -> u64 {
    let mode = if p == 0 && n == 0 { IONBF } else { IOFBF };
    if file(this) == 0 || imports::setvbuf(file(this), p, mode, n as u64) != 0 {
        return 0;
    }
    init_areas(this);
    this
}

/// `sync()`: `fflush` the C stream.
pub extern "C" fn fb_sync(this: u64) -> i32 {
    if file(this) == 0 || imports::fflush(file(this)) >= 0 { 0 } else { -1 }
}

/// `imbue(loc)`: only a non-converting `codecvt` is supported here; a
/// converting one fails visibly (D169).
pub extern "C" fn fb_imbue(_this: u64, loc: u64) {
    if !locale::noconv(locale::codecvt_of(loc)) {
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
}

// ------------------------------------------------------------ D906

/// `virtual int overflow(int)` of the base: `eof` ([streambuf.virt.put]).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?overflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHH@Z")
)]
pub extern "C" fn overflow(_this: u64, _c: i32) -> i32 {
    EOF
}

/// `streamsize sgetn(char *, streamsize)`: `xsgetn()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?sgetn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JPEAD_J@Z")
)]
pub extern "C" fn sgetn_export(this: u64, p: u64, n: i64) -> i64 {
    sgetn(this, p, n)
}

/// `void swap(basic_streambuf &right)` ([streambuf.assign]): the get and
/// put areas (through each object's `_IG*`/`_IP*` pointers, as `setg` and
/// `setp` reach them) and the locales change places.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?swap@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXAEAV12@@Z")
)]
pub extern "C" fn swap(this: u64, right: u64) {
    if this == right {
        return;
    }
    let areas = |s: u64| (eback_of(s), gptr_of(s), egptr_of(s), pbase_of(s), pptr_of(s), epptr_of(s));
    let (a, b) = (areas(this), areas(right));
    for (s, (gf, gn, ge, pf, pn, pe)) in [(this, b), (right, a)] {
        setg(s, gf, gn, ge);
        setp_next(s, pf, pn, pe);
    }
    let (la, lb) = (field!(sb(this), Streambuf.plocale), field!(sb(right), Streambuf.plocale));
    let t = la.read();
    la.write(lb.read());
    lb.write(t);
}
