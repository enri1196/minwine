//! `ios_base` (`xiosbase`) and `basic_ios<char>` (`ios`), D169.

use guest_common::ptr::{call3, fill, read_u8, read_u32, read_u64, write_u8, write_u32, write_u64};

use crate::layout::{basic_ios, ios_base, iosarray, read_i32};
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
const ERASE_EVENT: u64 = 0;
const IMBUE_EVENT: u64 = 1;

pub fn rdstate(ios: u64) -> i32 {
    read_i32(ios + ios_base::MYSTATE)
}

pub fn flags_of(ios: u64) -> i32 {
    read_i32(ios + ios_base::FMTFL)
}

pub fn rdbuf_of(ios: u64) -> u64 {
    read_u64(ios + basic_ios::MYSTRBUF)
}

pub fn tie_of(ios: u64) -> u64 {
    read_u64(ios + basic_ios::TIESTR)
}

pub fn fill_of(ios: u64) -> u8 {
    read_u8(ios + basic_ios::FILLCH)
}

/// `ios_base::clear(state, reraise)`: set the state; throw
/// `ios_base::failure` (or rethrow) when `exceptions()` asks for it.
pub fn base_clear(ios: u64, state: i32, reraise: bool) {
    let state = state & STATMASK;
    write_u32(ios + ios_base::MYSTATE, state as u32);
    let filtered = state & read_i32(ios + ios_base::EXCEPT);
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

/// `_Callfns(event)`: each registered callback, newest first.
fn callfns(ios: u64, event: u64) {
    let mut p = read_u64(ios + ios_base::CALLS);
    while p != 0 {
        call3(read_u64(p + iosarray::PFN), event, ios, u64::from(read_u32(p + iosarray::INDEX)));
        p = read_u64(p + iosarray::NEXT);
    }
}

fn free_list(head: u64) {
    let mut p = head;
    while p != 0 {
        let next = read_u64(p + iosarray::NEXT);
        imports::free(p);
        p = next;
    }
}

/// `~ios_base()`: the erase callbacks, then the storage, unless this is a
/// standard stream (`_Stdstr` nonzero, D169).
fn base_dtor(ios: u64) {
    if read_u64(ios + ios_base::STDSTR) != 0 {
        return;
    }
    callfns(ios, ERASE_EVENT);
    free_list(read_u64(ios + ios_base::ARR));
    write_u64(ios + ios_base::ARR, 0);
    free_list(read_u64(ios + ios_base::CALLS));
    write_u64(ios + ios_base::CALLS, 0);
    locale::delete(read_u64(ios + ios_base::PLOC));
    write_u64(ios + ios_base::PLOC, 0);
}

/// `basic_ios::init(sb, isstd)` (with `ios_base::_Init`).
pub fn init(ios: u64, sb: u64, isstd: bool) {
    write_u64(ios + ios_base::PLOC, 0);
    write_u64(ios + ios_base::STDSTR, 0);
    write_u32(ios + ios_base::EXCEPT, 0);
    write_u32(ios + ios_base::FMTFL, (crt::iostream::flags::SKIPWS | crt::iostream::flags::DEC) as u32);
    write_u64(ios + ios_base::PREC, 6);
    write_u64(ios + ios_base::WIDE, 0);
    write_u64(ios + ios_base::ARR, 0);
    write_u64(ios + ios_base::CALLS, 0);
    base_clear(ios, GOODBIT, false);
    write_u64(ios + ios_base::PLOC, locale::new());
    write_u64(ios + basic_ios::MYSTRBUF, sb);
    write_u64(ios + basic_ios::TIESTR, 0);
    write_u8(ios + basic_ios::FILLCH, b' ');
    if sb == 0 {
        setstate(ios, BADBIT, false);
    }
    if isstd {
        // `_Addstd`: a standard stream, whose destruction is suppressed.
        write_u64(ios + ios_base::STDSTR, 1);
    }
}

// ------------------------------------------------------------- ios_base

/// `fmtflags ios_base::flags() const`.
#[unsafe(export_name = "?flags@ios_base@std@@QEBAHXZ")]
pub extern "C" fn flags_get(this: u64) -> i32 {
    flags_of(this)
}

/// `fmtflags ios_base::flags(fmtflags)`.
#[unsafe(export_name = "?flags@ios_base@std@@QEAAHH@Z")]
pub extern "C" fn flags_set(this: u64, f: i32) -> i32 {
    let old = flags_of(this);
    write_u32(this + ios_base::FMTFL, (f & FMTMASK) as u32);
    old
}

/// `fmtflags ios_base::setf(fmtflags, fmtflags mask)`.
#[unsafe(export_name = "?setf@ios_base@std@@QEAAHHH@Z")]
pub extern "C" fn setf(this: u64, f: i32, mask: i32) -> i32 {
    let old = flags_of(this);
    write_u32(this + ios_base::FMTFL, ((old & !mask) | (f & mask & FMTMASK)) as u32);
    old
}

/// `bool ios_base::good() const`.
#[unsafe(export_name = "?good@ios_base@std@@QEBA_NXZ")]
pub extern "C" fn good(this: u64) -> u8 {
    u8::from(rdstate(this) == GOODBIT)
}

/// `streamsize ios_base::precision() const`.
#[unsafe(export_name = "?precision@ios_base@std@@QEBA_JXZ")]
pub extern "C" fn precision_get(this: u64) -> i64 {
    read_u64(this + ios_base::PREC) as i64
}

/// `streamsize ios_base::precision(streamsize)`.
#[unsafe(export_name = "?precision@ios_base@std@@QEAA_J_J@Z")]
pub extern "C" fn precision_set(this: u64, p: i64) -> i64 {
    let old = precision_get(this);
    write_u64(this + ios_base::PREC, p as u64);
    old
}

/// `streamsize ios_base::width() const`.
#[unsafe(export_name = "?width@ios_base@std@@QEBA_JXZ")]
pub extern "C" fn width_get(this: u64) -> i64 {
    read_u64(this + ios_base::WIDE) as i64
}

/// `streamsize ios_base::width(streamsize)`.
#[unsafe(export_name = "?width@ios_base@std@@QEAA_J_J@Z")]
pub extern "C" fn width_set(this: u64, w: i64) -> i64 {
    let old = width_get(this);
    write_u64(this + ios_base::WIDE, w as u64);
    old
}

/// The function `setw` stores in its `_Smanip`: `width(n)`.
extern "C" fn setw_fn(ios: u64, n: i64) {
    width_set(ios, n);
}

/// `_Smanip<streamsize> setw(streamsize)`: `{&f, n}`, returned through the
/// hidden pointer (a 16-byte structure, Win64).
#[unsafe(export_name = "?setw@std@@YA?AU?$_Smanip@_J@1@_J@Z")]
pub extern "C" fn setw(ret: u64, n: i64) -> u64 {
    write_u64(ret, setw_fn as extern "C" fn(u64, i64) as usize as u64);
    write_u64(ret + 8, n as u64);
    ret
}

// ------------------------------------------------------------- basic_ios

/// `basic_ios::basic_ios()`: the members' default initializers, nothing
/// else (`init` comes from the derived stream).
#[unsafe(export_name = "??0?$basic_ios@DU?$char_traits@D@std@@@std@@IEAA@XZ")]
pub extern "C" fn ctor(this: u64) -> u64 {
    fill(this, basic_ios::SIZE, 0);
    write_u64(this, ptr::vt_ios());
    this
}

/// `basic_ios::~basic_ios()`.
#[unsafe(export_name = "??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ")]
pub extern "C" fn dtor(this: u64) {
    write_u64(this, ptr::vt_ios());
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
#[unsafe(export_name = "?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z")]
pub extern "C" fn clear_export(this: u64, state: i32, reraise: u64) {
    clear(this, state, reraise as u8 != 0);
}

/// `void basic_ios::setstate(iostate, bool)`.
#[unsafe(export_name = "?setstate@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z")]
pub extern "C" fn setstate_export(this: u64, state: i32, reraise: u64) {
    setstate(this, state, reraise as u8 != 0);
}

/// `char basic_ios::fill() const`.
#[unsafe(export_name = "?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADXZ")]
pub extern "C" fn fill_get(this: u64) -> u8 {
    fill_of(this)
}

/// `char basic_ios::fill(char)`.
#[unsafe(export_name = "?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAADD@Z")]
pub extern "C" fn fill_set(this: u64, c: u64) -> u8 {
    let old = fill_of(this);
    write_u8(this + basic_ios::FILLCH, c as u8);
    old
}

/// `basic_streambuf* basic_ios::rdbuf() const`.
#[unsafe(export_name = "?rdbuf@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_streambuf@DU?$char_traits@D@std@@@2@XZ")]
pub extern "C" fn rdbuf(this: u64) -> u64 {
    rdbuf_of(this)
}

/// `basic_ostream* basic_ios::tie() const`.
#[unsafe(export_name = "?tie@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_ostream@DU?$char_traits@D@std@@@2@XZ")]
pub extern "C" fn tie(this: u64) -> u64 {
    tie_of(this)
}

/// `char basic_ios::widen(char) const`: the classic `ctype<char>` maps a
/// byte to itself (D169).
#[unsafe(export_name = "?widen@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADD@Z")]
pub extern "C" fn widen(_this: u64, c: u64) -> u8 {
    c as u8
}

/// `locale basic_ios::imbue(const locale&)`: `ios_base::imbue`, then the
/// stream buffer's `pubimbue`; the old locale through the hidden pointer.
#[unsafe(export_name = "?imbue@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAA?AVlocale@2@AEBV32@@Z")]
pub extern "C" fn imbue(this: u64, ret: u64, loc: u64) -> u64 {
    let ploc = read_u64(this + ios_base::PLOC);
    locale::copy(ret, ploc);
    locale::assign(ploc, loc);
    callfns(this, IMBUE_EVENT);
    let sb = rdbuf_of(this);
    if sb != 0 {
        crate::streambuf::pubimbue(sb, loc);
    }
    ret
}
