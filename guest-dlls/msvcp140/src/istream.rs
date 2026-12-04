//! `basic_istream<char>` (`istream`) and `basic_iostream<char>` (D169):
//! the constructors and destructors, `operator>>(double&)` over the
//! classic `num_get` (`crt::iostream`), `read`, `seekg` and `tellg`.

use core::mem::offset_of;

use crt::iostream::{self, FloatField};
use guest_common::field;
use guest_common::ptr::{GuestPtr, write_u64};

use crate::ios::{self, BADBIT, EOFBIT, FAILBIT};
use crate::layout::{IosBase, Iostream, Istream, IstreamPart, OstreamPart, vbase, vtordisp};
use crate::streambuf::{self, EOF};
use crate::{imports, ostream, ptr};

/// Where `basic_istream`'s and `basic_iostream`'s own layouts put their
/// virtual base.
const ISTREAM_VBASE: u64 = offset_of!(Istream, ios) as u64;
const IOSTREAM_VBASE: u64 = offset_of!(Iostream, ios) as u64;
/// The `basic_ostream` part of a `basic_iostream`.
const IOSTREAM_OSTREAM: u64 = offset_of!(Iostream, os) as u64;

/// The `_Chcount` of the `basic_istream` at `this`.
fn chcount(this: u64) -> GuestPtr<i64> {
    field!(GuestPtr::<IstreamPart>::new(this), IstreamPart.chcount)
}

/// `ios_base::in`.
const IN: i32 = 1;
const SEEK_CUR: i32 = 1;

fn install(this: u64, vt: u64, static_vbase: u64) {
    let vb = vbase(this);
    field!(ios::base(vb), IosBase.vfptr).write(vt);
    vtordisp(vb).write(vb.wrapping_sub(this).wrapping_sub(static_vbase) as i32);
}

/// `basic_istream(sb, isstd)` with the hidden "most derived" flag.
#[unsafe(export_name = "??0?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z")]
pub extern "C" fn ctor(this: u64, sb: u64, isstd: u64, most_derived: u32) -> u64 {
    if most_derived != 0 {
        let is = GuestPtr::<Istream>::new(this);
        field!(field!(is, Istream.part), IstreamPart.vbptr).write(ptr::vb_istream());
        ios::ctor(field!(is, Istream.ios).addr());
    }
    chcount(this).write(0);
    install(this, ptr::vt_istream(), ISTREAM_VBASE);
    ios::init(vbase(this), sb, isstd as u8 != 0);
    this
}

/// `basic_istream::~basic_istream()`: `this` is the virtual base as the
/// class's own layout places it.
#[unsafe(export_name = "??1?$basic_istream@DU?$char_traits@D@std@@@std@@UEAA@XZ")]
pub extern "C" fn dtor(p: u64) {
    install(p - ISTREAM_VBASE, ptr::vt_istream(), ISTREAM_VBASE);
}

/// The deleting destructor in the vftable (`this` is the `ios_base`).
pub extern "C" fn is_del(p: u64, flags: u32) -> u64 {
    let this = p.wrapping_sub(vtordisp(p).read() as i64 as u64) - ISTREAM_VBASE;
    dtor(this + ISTREAM_VBASE);
    ios::dtor(vbase(this));
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// `basic_iostream(sb)` with the hidden "most derived" flag:
/// `basic_istream(sb, false)` and `basic_ostream(_Noinit, false)`.
#[unsafe(export_name = "??0?$basic_iostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z")]
pub extern "C" fn iostream_ctor(this: u64, sb: u64, most_derived: u32) -> u64 {
    if most_derived != 0 {
        let ios2 = GuestPtr::<Iostream>::new(this);
        field!(field!(ios2, Iostream.is), IstreamPart.vbptr).write(ptr::vb_iostream_is());
        field!(field!(ios2, Iostream.os), OstreamPart.vbptr).write(ptr::vb_iostream_os());
        ios::ctor(field!(ios2, Iostream.ios).addr());
    }
    ctor(this, sb, 0, 0);
    ostream::ctor_noinit(this + IOSTREAM_OSTREAM);
    install(this, ptr::vt_iostream(), IOSTREAM_VBASE);
    this
}

/// `basic_iostream::~basic_iostream()`: then the two bases' destructors.
#[unsafe(export_name = "??1?$basic_iostream@DU?$char_traits@D@std@@@std@@UEAA@XZ")]
pub extern "C" fn iostream_dtor(p: u64) {
    let this = p - IOSTREAM_VBASE;
    install(this, ptr::vt_iostream(), IOSTREAM_VBASE);
    ostream::dtor(this + IOSTREAM_OSTREAM + ostream::VBASE);
    dtor(this + ISTREAM_VBASE);
}

/// `basic_iostream`'s deleting destructor.
pub extern "C" fn ios2_del(p: u64, flags: u32) -> u64 {
    let this = p.wrapping_sub(vtordisp(p).read() as i64 as u64) - IOSTREAM_VBASE;
    iostream_dtor(this + IOSTREAM_VBASE);
    ios::dtor(vbase(this));
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// The sentry: lock, then `_Ipfx(noskip)`.
fn sentry(is: u64, noskip: bool) -> bool {
    let ios = vbase(is);
    let sb = ios::rdbuf_of(ios);
    if sb != 0 {
        streambuf::lock(sb);
    }
    ipfx(is, noskip)
}

fn sentry_end(is: u64) {
    let sb = ios::rdbuf_of(vbase(is));
    if sb != 0 {
        streambuf::unlock(sb);
    }
}

/// `_Ipfx(noskip)`: the state, the tied stream, and white space.
fn ipfx(is: u64, noskip: bool) -> bool {
    let ios = vbase(is);
    if ios::rdstate(ios) != 0 {
        ios::setstate(ios, FAILBIT, false);
        return false;
    }
    let tied = ios::tie_of(ios);
    if tied != 0 {
        ostream::flush(tied);
    }
    if !noskip && ios::flags_of(ios) & iostream::flags::SKIPWS != 0 {
        let sb = ios::rdbuf_of(ios);
        let mut c = streambuf::sgetc(sb);
        loop {
            if c == EOF {
                ios::setstate(ios, EOFBIT | FAILBIT, false);
                break;
            }
            if !iostream::is_space(c as u8) {
                break;
            }
            c = streambuf::snextc(sb);
        }
    }
    ios::rdstate(ios) == 0
}

/// `basic_istream& operator>>(double&)`: `num_get::get` of the classic
/// locale; zero and `failbit` for a field that does not convert.
#[unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAN@Z")]
pub extern "C" fn extract_double(this: u64, val: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    if sentry(this, false) {
        let sb = ios::rdbuf_of(ios);
        let mut field = FloatField::new();
        let mut c = streambuf::sgetc(sb);
        while c != EOF && field.accept(c as u8) {
            c = streambuf::snextc(sb);
        }
        if c == EOF {
            state |= EOFBIT;
        }
        let p = field.finish();
        write_u64(val, p.value.to_bits());
        if p.fail {
            state |= FAILBIT;
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `basic_istream& read(char*, streamsize)`.
#[unsafe(export_name = "?read@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEAD_J@Z")]
pub extern "C" fn read(this: u64, s: u64, n: i64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    chcount(this).write(0);
    if sentry(this, true) && n > 0 {
        let got = streambuf::sgetn(ios::rdbuf_of(ios), s, n);
        chcount(this).write(got);
        if got != n {
            state |= EOFBIT | FAILBIT;
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `basic_istream& seekg(off_type, ios_base::seekdir)`.
#[unsafe(export_name = "?seekg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@_JH@Z")]
pub extern "C" fn seekg(this: u64, off: i64, way: i32) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    ios::clear(ios, ios::rdstate(ios) & !EOFBIT, false);
    sentry(this, true);
    if ios::rdstate(ios) & (BADBIT | FAILBIT) == 0 && streambuf::pubseekoff(ios::rdbuf_of(ios), off, way, IN) == -1 {
        state |= FAILBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `pos_type tellg()`, through the hidden pointer.
#[unsafe(export_name = "?tellg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA?AV?$fpos@U_Mbstatet@@@2@XZ")]
pub extern "C" fn tellg(this: u64, ret: u64) -> u64 {
    let ios = vbase(this);
    sentry(this, true);
    if ios::rdstate(ios) & (BADBIT | FAILBIT) == 0 {
        streambuf::seekoff_into(ios::rdbuf_of(ios), ret, 0, SEEK_CUR, IN);
    } else {
        streambuf::bad_pos(ret);
    }
    sentry_end(this);
    ret
}
