//! `basic_istream<char>` (`istream`) and `basic_iostream<char>` (D169):
//! the constructors and destructors, `operator>>(double&)` over the
//! classic `num_get` (`crt::iostream`), `read`, `seekg` and `tellg`.

use core::mem::offset_of;

use crt::iostream::{self, FloatField, IntField, IntParsed};
use guest_common::field;
use guest_common::ptr::{GuestPtr, write_u64};

use crate::ios::{self, BADBIT, EOFBIT, FAILBIT};
use crate::layout::{IosBase, Iostream, Istream, IstreamPart, OstreamPart, Slot, vbase, vtordisp};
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
    field!(ios::base(vb), IosBase.vfptr).put(vt);
    vtordisp(vb).write(vb.wrapping_sub(this).wrapping_sub(static_vbase) as i32);
}

/// `basic_istream(sb, isstd)` with the hidden "most derived" flag.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z"
    )
)]
pub extern "C" fn ctor(this: u64, sb: u64, isstd: u64, most_derived: u32) -> u64 {
    if most_derived != 0 {
        let is = GuestPtr::<Istream>::new(this);
        field!(field!(is, Istream.part), IstreamPart.vbptr).put(ptr::vb_istream());
        ios::ctor(field!(is, Istream.ios).addr());
    }
    chcount(this).write(0);
    install(this, ptr::vt_istream(), ISTREAM_VBASE);
    ios::init(vbase(this), sb, isstd as u8 != 0);
    this
}

/// `basic_istream::~basic_istream()`: `this` is the virtual base as the
/// class's own layout places it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_istream@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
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
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_iostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z"
    )
)]
pub extern "C" fn iostream_ctor(this: u64, sb: u64, most_derived: u32) -> u64 {
    if most_derived != 0 {
        let ios2 = GuestPtr::<Iostream>::new(this);
        field!(field!(ios2, Iostream.is), IstreamPart.vbptr).put(ptr::vb_iostream_is());
        field!(field!(ios2, Iostream.os), OstreamPart.vbptr).put(ptr::vb_iostream_os());
        ios::ctor(field!(ios2, Iostream.ios).addr());
    }
    ctor(this, sb, 0, 0);
    ostream::ctor_noinit(this + IOSTREAM_OSTREAM);
    install(this, ptr::vt_iostream(), IOSTREAM_VBASE);
    this
}

/// `basic_iostream::~basic_iostream()`: then the two bases' destructors.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_iostream@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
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
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAN@Z")
)]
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
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?read@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEAD_J@Z")
)]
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
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?seekg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@_JH@Z")
)]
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

/// `basic_istream& seekg(pos_type)` (D881): the 24-byte position by
/// reference; as the other `seekg`, eofbit cleared first.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?seekg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@V?$fpos@U_Mbstatet@@@2@@Z")
)]
pub extern "C" fn seekg_pos(this: u64, pos: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    ios::clear(ios, ios::rdstate(ios) & !EOFBIT, false);
    sentry(this, true);
    if ios::rdstate(ios) & (BADBIT | FAILBIT) == 0 && streambuf::pubseekpos(ios::rdbuf_of(ios), pos, IN) == -1 {
        state |= FAILBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `bool _Ipfx(bool noskip)` (D881): the sentry's test, as our own
/// extractors use it; the program's inlined sentry has locked the buffer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Ipfx@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA_N_N@Z")
)]
pub extern "C" fn ipfx_export(this: u64, noskip: u64) -> u8 {
    u8::from(ipfx(this, noskip as u8 != 0))
}

/// `streamsize gcount() const`: the characters the last unformatted input
/// function extracted.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?gcount@?$basic_istream@DU?$char_traits@D@std@@@std@@QEBA_JXZ")
)]
pub extern "C" fn gcount(this: u64) -> i64 {
    chcount(this).read()
}

/// `int_type get()` ([istream.unformatted]): one character, counted; at
/// the end `eof` with eofbit and failbit.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?get@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAHXZ"))]
pub extern "C" fn get(this: u64) -> i32 {
    let ios = vbase(this);
    let mut state = 0;
    chcount(this).write(0);
    let c = if sentry(this, true) {
        let sb = ios::rdbuf_of(ios);
        let c = streambuf::sgetc(sb);
        if c == EOF {
            state |= EOFBIT | FAILBIT;
        } else {
            streambuf::sbumpc(sb);
            chcount(this).write(1);
        }
        c
    } else {
        EOF
    };
    sentry_end(this);
    ios::setstate(ios, state, false);
    c
}

/// `basic_istream& get(char& c)`: `get()`, stored in `c` unless it is `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?get@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@AEAD@Z")
)]
pub extern "C" fn get_char(this: u64, out: u64) -> u64 {
    let c = get(this);
    if c != EOF {
        guest_common::ptr::write_u8(out, c as u8);
    }
    this
}

/// `int_type peek()`: the next character, left in place; `eof` with eofbit
/// at the end, `eof` alone when the sentry fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?peek@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn peek(this: u64) -> i32 {
    let ios = vbase(this);
    let mut state = 0;
    chcount(this).write(0);
    let c = if sentry(this, true) {
        let c = streambuf::sgetc(ios::rdbuf_of(ios));
        if c == EOF {
            state |= EOFBIT;
        }
        c
    } else {
        EOF
    };
    sentry_end(this);
    ios::setstate(ios, state, false);
    c
}

/// `basic_istream& putback(char)`: eofbit cleared first, then
/// `sputbackc`; badbit if it fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?putback@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@D@Z")
)]
pub extern "C" fn putback(this: u64, c: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    chcount(this).write(0);
    ios::clear(ios, ios::rdstate(ios) & !EOFBIT, false);
    if sentry(this, true) && streambuf::sputbackc(ios::rdbuf_of(ios), c as u8) == EOF {
        state |= BADBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `streamsize readsome(char*, streamsize n)`: failbit when the sentry
/// fails; eofbit when `in_avail()` is -1; otherwise `read` of at most `n`
/// of the characters available. The count extracted back.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?readsome@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA_JPEAD_J@Z")
)]
pub extern "C" fn readsome(this: u64, s: u64, n: i64) -> i64 {
    let ios = vbase(this);
    let mut state = 0;
    chcount(this).write(0);
    let ok = sentry(this, true);
    let avail = if ok { streambuf::in_avail(ios::rdbuf_of(ios)) } else { 0 };
    sentry_end(this);
    if !ok {
        state |= FAILBIT;
    } else if avail < 0 {
        state |= EOFBIT;
    } else if n > 0 && avail > 0 {
        read(this, s, avail.min(n));
    }
    ios::setstate(ios, state, false);
    chcount(this).read()
}

/// `pos_type tellg()`, through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?tellg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA?AV?$fpos@U_Mbstatet@@@2@XZ")
)]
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

// ------------------------------------------------------------ D906

/// Stage 2 and 3 of the classic `num_get` for an integer
/// ([facet.num.get.virtuals]) after the sentry: the field's characters
/// taken from the buffer, `eofbit` if the input ended, the value
/// (`strtoll` or `strtoull` of `bits` bits) and whether it failed.
fn get_int(this: u64, signed: bool, bits: u32, state: &mut i32) -> Option<IntParsed> {
    let ios = vbase(this);
    if !sentry(this, false) {
        return None;
    }
    let sb = ios::rdbuf_of(ios);
    let mut field = IntField::new(ios::flags_of(ios));
    let mut c = streambuf::sgetc(sb);
    while c != EOF && field.accept(c as u8) {
        c = streambuf::snextc(sb);
    }
    if c == EOF {
        *state |= EOFBIT;
    }
    Some(field.finish(signed, bits))
}

/// An arithmetic extractor ([istream.formatted.arithmetic]): `get`, then
/// `store` writes the value and says whether it failed; the state last.
fn extract_int(this: u64, signed: bool, bits: u32, store: impl FnOnce(IntParsed) -> bool) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    if let Some(p) = get_int(this, signed, bits, &mut state)
        && store(p)
    {
        state |= FAILBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `operator>>(short &)`: a `long`, then `failbit` and `SHRT_MIN` or
/// `SHRT_MAX` outside `short`'s range.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAF@Z")
)]
pub extern "C" fn extract_short(this: u64, val: u64) -> u64 {
    extract_int(this, true, 32, |p| {
        let v = i64::from(p.value as u32 as i32);
        let c = v.clamp(i64::from(i16::MIN), i64::from(i16::MAX));
        GuestPtr::<u16>::new(val).write(c as i16 as u16);
        p.fail || c != v
    })
}

/// `operator>>(unsigned short &)`: `num_get`'s `unsigned short`, as
/// `strtoul`, then `failbit` and `USHRT_MAX` above its range (inferred).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAG@Z")
)]
pub extern "C" fn extract_ushort(this: u64, val: u64) -> u64 {
    extract_int(this, false, 32, |p| {
        let big = p.value > u64::from(u16::MAX);
        GuestPtr::<u16>::new(val).write(if big { u16::MAX } else { p.value as u16 });
        p.fail || big
    })
}

/// `operator>>(int &)`: a `long`, 32 bits on Windows.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAH@Z")
)]
pub extern "C" fn extract_int32(this: u64, val: u64) -> u64 {
    extract_int(this, true, 32, |p| {
        GuestPtr::<u32>::new(val).write(p.value as u32);
        p.fail
    })
}

/// `operator>>(unsigned int &)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAI@Z")
)]
pub extern "C" fn extract_uint(this: u64, val: u64) -> u64 {
    extract_int(this, false, 32, |p| {
        GuestPtr::<u32>::new(val).write(p.value as u32);
        p.fail
    })
}

/// `operator>>(unsigned long long &)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEA_K@Z")
)]
pub extern "C" fn extract_u64(this: u64, val: u64) -> u64 {
    extract_int(this, false, 64, |p| {
        write_u64(val, p.value);
        p.fail
    })
}

/// `operator>>(float &)`: the `double` field's value narrowed, as `strtof`
/// gives it; `failbit` also when a finite value overflows `float`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAM@Z")
)]
pub extern "C" fn extract_float(this: u64, val: u64) -> u64 {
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
        let f = p.value as f32;
        GuestPtr::<u32>::new(val).write(f.to_bits());
        if p.fail || (p.value.is_finite() && f.is_infinite()) {
            state |= FAILBIT;
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `operator>>(bool &)` ([facet.num.get.virtuals]): with `boolalpha` the
/// classic `numpunct`'s `true` or `false`, matched a character at a time;
/// otherwise a `long`, 0 `false`, 1 `true`, any other value `true` with
/// `failbit`. No match stores `false` with `failbit`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEA_N@Z")
)]
pub extern "C" fn extract_bool(this: u64, val: u64) -> u64 {
    let ios = vbase(this);
    if ios::flags_of(ios) & iostream::flags::BOOLALPHA == 0 {
        return extract_int(this, true, 32, |p| {
            let v = p.value as u32 as i32;
            guest_common::ptr::write_u8(val, u8::from(!p.fail && v != 0));
            p.fail || (v != 0 && v != 1)
        });
    }
    let mut state = 0;
    if sentry(this, false) {
        let sb = ios::rdbuf_of(ios);
        const NAMES: [&[u8]; 2] = [b"false", b"true"];
        let mut alive = [true, true];
        let mut k = 0;
        let mut found = None;
        let mut c = streambuf::sgetc(sb);
        loop {
            if c == EOF {
                state |= EOFBIT;
                break;
            }
            let mut any = false;
            for (i, n) in NAMES.iter().enumerate() {
                alive[i] &= n.get(k) == Some(&(c as u8));
                any |= alive[i];
            }
            if !any {
                break;
            }
            k += 1;
            if let Some(i) = (0..2).find(|&i| alive[i] && NAMES[i].len() == k) {
                streambuf::sbumpc(sb);
                found = Some(i == 1);
                break;
            }
            c = streambuf::snextc(sb);
        }
        guest_common::ptr::write_u8(val, u8::from(found == Some(true)));
        if found.is_none() {
            state |= FAILBIT;
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `operator>>(basic_istream &(*)(basic_istream &))`: `f(*this)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z")
)]
pub extern "C" fn extract_istream_manip(this: u64, f: u64) -> u64 {
    ostream::manipulate(f, this)
}

/// `operator>>(ios_base &(*)(ios_base &))`: `f(*this)`, then `*this`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z")
)]
pub extern "C" fn extract_ios_base_manip(this: u64, f: u64) -> u64 {
    ostream::manipulate(f, vbase(this));
    this
}

/// `basic_istream& getline(char *s, streamsize n)` ([istream.unformatted]):
/// `getline(s, n, widen('\n'))`. Characters are stored until the end of
/// the input (`eofbit`), the delimiter (extracted, not stored) or `n - 1`
/// stored with more to come (`failbit`); a NUL follows when `n > 0`. No
/// character extracted sets `failbit`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?getline@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEAD_J@Z")
)]
pub extern "C" fn getline(this: u64, s: u64, n: i64) -> u64 {
    const DELIM: i32 = b'\n' as i32;
    let ios = vbase(this);
    let mut state = 0;
    let mut extracted: i64 = 0;
    let mut stored: i64 = 0;
    chcount(this).write(0);
    if sentry(this, true) && n > 0 {
        let sb = ios::rdbuf_of(ios);
        let mut c = streambuf::sgetc(sb);
        loop {
            if c == EOF {
                state |= EOFBIT;
                break;
            }
            if c == DELIM {
                streambuf::sbumpc(sb);
                extracted += 1;
                break;
            }
            if stored >= n - 1 {
                state |= FAILBIT;
                break;
            }
            GuestPtr::<u8>::new(s).add(stored as usize).write(c as u8);
            stored += 1;
            extracted += 1;
            c = streambuf::snextc(sb);
        }
    }
    if n > 0 {
        GuestPtr::<u8>::new(s).add(stored as usize).write(0);
    }
    chcount(this).write(extracted);
    sentry_end(this);
    if extracted == 0 {
        state |= FAILBIT;
    }
    ios::setstate(ios, state, false);
    this
}

/// The virtual-base destructor (`??_D`) of `basic_istream<char>`: `this`
/// is the object; its own destructor, then `basic_ios`'s.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??_D?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAXXZ"))]
pub extern "C" fn vbase_dtor(this: u64) {
    dtor(this + ISTREAM_VBASE);
    ios::dtor(vbase(this));
}

/// `void basic_iostream::swap(basic_iostream &right)` ([iostream.assign]):
/// `basic_istream::swap`: `basic_ios::swap`, then `_Chcount`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?swap@?$basic_iostream@DU?$char_traits@D@std@@@std@@IEAAXAEAV12@@Z")
)]
pub extern "C" fn iostream_swap(this: u64, right: u64) {
    if this == right {
        return;
    }
    ios::swap(vbase(this), vbase(right));
    let (a, b) = (chcount(this), chcount(right));
    let t = a.read();
    a.write(b.read());
    b.write(t);
}
