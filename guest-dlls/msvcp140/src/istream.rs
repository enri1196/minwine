//! `basic_istream<char>` (`istream`) and `basic_iostream<char>` (D169):
//! the constructors and destructors, `operator>>(double&)` over the
//! classic `num_get` (`crt::iostream`), `read`, `seekg` and `tellg`.

//! The header's `sentry` is [`Sentry`], as `ostream`'s is: the buffer is
//! locked while it lives, and `finish` throws only after the unlock.

use crt::iostream::{self, FloatField, IntField, IntParsed, Parsed};
use guest_common::field;

use crate::ios::{BADBIT, BufferGuard, EOFBIT, FAILBIT, Failure, GOODBIT};
use crate::layout::{
    Flag, Fpos, IosBase, Iostream, Istream, IstreamPart, Obj, Ostream, OstreamPart, PastVbase, Streambuf,
};
use crate::ptr::{Function, GuestPtr};
use crate::streambuf::EOF;
use crate::{alloc, ptr};

/// A manipulator of the stream itself, or of its `ios_base`.
type Manipulator<T> = extern "C" fn(Obj<T>) -> Obj<T>;

impl Obj<Istream<u8>> {
    /// `_Chcount`: the characters that the last unformatted input function
    /// extracted.
    fn chcount(self) -> GuestPtr<i64> {
        field!(field!(*self, Istream<u8>.part), IstreamPart.chcount)
    }

    /// `basic_istream(sb, isstd)`; the `most_derived` class constructs the
    /// virtual base too.
    pub fn construct(self, sb: Obj<Streambuf<u8>>, isstd: bool, most_derived: bool) {
        if most_derived {
            field!(field!(*self, Istream<u8>.part), IstreamPart.vbptr).write(ptr::vb_istream());
            Obj::at(field!(*self, Istream<u8>.ios)).construct();
        }
        self.chcount().write(0);
        self.install(ptr::vt_istream());
        self.ios().init(sb, isstd);
    }

    /// The destructor, which leaves the virtual base to the most derived
    /// class.
    fn destroy(self) {
        self.install(ptr::vt_istream());
    }

    /// `sentry(*this, noskip)`: lock the buffer, then `_Ipfx(noskip)`.
    fn sentry(self, noskip: bool) -> Sentry {
        self.try_sentry(noskip).unwrap_or_else(|failure| failure.raise())
    }

    fn try_sentry(self, noskip: bool) -> Result<Sentry, Failure> {
        let buffer = self.ios().lock();
        Ok(Sentry { is: self, ok: self.ipfx(noskip)?, _buffer: buffer })
    }

    /// `_Ipfx(noskip)`: the state, the tied stream, and white space; whether
    /// the stream is good then. The caller raises the exception, once
    /// nothing is locked.
    fn ipfx(self, noskip: bool) -> Result<bool, Failure> {
        let ios = self.ios();
        if !ios.base().good() {
            ios.try_setstate(FAILBIT)?;
            return Ok(false);
        }
        if let Some(tied) = ios.tie().some() {
            tied.try_flush()?;
        }
        if !noskip && ios.base().flags() & iostream::flags::SKIPWS != 0 {
            let sb = ios.rdbuf();
            let mut c = sb.sgetc();
            while c != EOF && iostream::is_space(c as u8) {
                c = sb.snextc();
            }
            if c == EOF {
                ios.try_setstate(EOFBIT | FAILBIT)?;
            }
        }
        Ok(ios.base().good())
    }

    /// `seekg`'s first step: eofbit cleared.
    fn clear_eof(self) {
        let ios = self.ios();
        ios.clear(ios.base().rdstate() & !EOFBIT, false);
    }
}

/// The sentry of an input function: the stream's buffer is locked until it
/// goes.
#[must_use = "the buffer is unlocked when this is dropped"]
struct Sentry {
    is: Obj<Istream<u8>>,
    ok: bool,
    _buffer: BufferGuard<u8>,
}

impl Sentry {
    /// Is the stream good, so that there may be input?
    fn ok(&self) -> bool {
        self.ok
    }

    /// End the function: `setstate(state)`, then the unlock, and only then
    /// the exception that the state asks for.
    fn finish(self, state: i32) {
        let result = self.is.ios().try_setstate(state);
        drop(self);
        result.unwrap_or_else(|failure| failure.raise());
    }
}

impl Obj<Iostream<u8>> {
    /// The `basic_istream` part, with which the object starts.
    fn istream(self) -> Obj<Istream<u8>> {
        Obj::at(field!(*self, Iostream<u8>.is).cast())
    }

    fn ostream(self) -> Obj<Ostream<u8>> {
        Obj::at(field!(*self, Iostream<u8>.os).cast())
    }

    /// The destructor: its own, then the two bases'.
    fn destroy(self) {
        self.install(ptr::vt_iostream());
        self.ostream().destroy();
        self.istream().destroy();
    }
}

/// `ios_base::in`.
const IN: i32 = 1;
const SEEK_CUR: i32 = 1;

/// `basic_istream(sb, isstd)` with the hidden "most derived" flag.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z"
    )
)]
pub extern "C" fn ctor(
    this: Obj<Istream<u8>>,
    sb: Obj<Streambuf<u8>>,
    isstd: Flag,
    most_derived: u32,
) -> Obj<Istream<u8>> {
    this.construct(sb, isstd.get(), most_derived != 0);
    this
}

/// `basic_istream::~basic_istream()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_istream@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(this: PastVbase<Istream<u8>>) {
    this.object().destroy();
}

/// The deleting destructor in the vftable.
pub extern "C" fn is_del(ios: Obj<IosBase>, flags: u32) -> Obj<Istream<u8>> {
    let this = Obj::<Istream<u8>>::of_ios_base(ios);
    this.destroy();
    this.ios().destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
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
pub extern "C" fn iostream_ctor(
    this: Obj<Iostream<u8>>,
    sb: Obj<Streambuf<u8>>,
    most_derived: u32,
) -> Obj<Iostream<u8>> {
    if most_derived != 0 {
        field!(field!(*this, Iostream<u8>.is), IstreamPart.vbptr).write(ptr::vb_iostream_is());
        field!(field!(*this, Iostream<u8>.os), OstreamPart.vbptr).write(ptr::vb_iostream_os());
        Obj::at(field!(*this, Iostream<u8>.ios)).construct();
    }
    this.istream().construct(sb, false, false);
    this.ostream().construct_noinit();
    this.install(ptr::vt_iostream());
    this
}

/// `basic_iostream::~basic_iostream()`: then the two bases' destructors.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_iostream@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn iostream_dtor(this: PastVbase<Iostream<u8>>) {
    this.object().destroy();
}

/// `basic_iostream`'s deleting destructor.
pub extern "C" fn ios2_del(ios: Obj<IosBase>, flags: u32) -> Obj<Iostream<u8>> {
    let this = Obj::<Iostream<u8>>::of_ios_base(ios);
    this.destroy();
    this.ios().destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// The field of a floating-point number from `sb`, and `eofbit` if the input
/// ended.
fn get_float(sb: Obj<Streambuf<u8>>) -> (Parsed, i32) {
    let mut field = FloatField::new();
    let mut c = sb.sgetc();
    while c != EOF && field.accept(c as u8) {
        c = sb.snextc();
    }
    (field.finish(), if c == EOF { EOFBIT } else { GOODBIT })
}

/// `basic_istream& operator>>(double&)`: `num_get::get` of the classic
/// locale; zero and `failbit` for a field that does not convert.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAN@Z")
)]
pub extern "C" fn extract_double(this: Obj<Istream<u8>>, val: GuestPtr<f64>) -> Obj<Istream<u8>> {
    let ios = this.ios();
    let mut state = GOODBIT;
    let sentry = this.sentry(false);
    if sentry.ok() {
        let (p, ended) = get_float(ios.rdbuf());
        val.write(p.value);
        state = if p.fail { ended | FAILBIT } else { ended };
    }
    sentry.finish(state);
    this
}

/// `basic_istream& read(char*, streamsize)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?read@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEAD_J@Z")
)]
pub extern "C" fn read(this: Obj<Istream<u8>>, s: GuestPtr<u8>, n: i64) -> Obj<Istream<u8>> {
    let ios = this.ios();
    let mut state = GOODBIT;
    this.chcount().write(0);
    let sentry = this.sentry(true);
    if sentry.ok() && n > 0 {
        let got = ios.rdbuf().sgetn(s, n);
        this.chcount().write(got);
        if got != n {
            state |= EOFBIT | FAILBIT;
        }
    }
    sentry.finish(state);
    this
}

/// `basic_istream& seekg(off_type, ios_base::seekdir)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?seekg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@_JH@Z")
)]
pub extern "C" fn seekg(this: Obj<Istream<u8>>, off: i64, way: i32) -> Obj<Istream<u8>> {
    let ios = this.ios();
    this.clear_eof();
    let sentry = this.sentry(true);
    let done = ios.base().fail() || ios.rdbuf().pubseekoff(off, way, IN).offset() != -1;
    sentry.finish(if done { GOODBIT } else { FAILBIT });
    this
}

/// `basic_istream& seekg(pos_type)` (D881): the 24-byte position by
/// reference; as the other `seekg`, eofbit cleared first.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?seekg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@V?$fpos@U_Mbstatet@@@2@@Z")
)]
pub extern "C" fn seekg_pos(this: Obj<Istream<u8>>, pos: GuestPtr<Fpos>) -> Obj<Istream<u8>> {
    let ios = this.ios();
    this.clear_eof();
    let sentry = this.sentry(true);
    let done = ios.base().fail() || ios.rdbuf().pubseekpos(pos, IN).offset() != -1;
    sentry.finish(if done { GOODBIT } else { FAILBIT });
    this
}

/// `bool _Ipfx(bool noskip)` (D881): the sentry's test, as our own
/// extractors use it; the program's inlined sentry has locked the buffer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Ipfx@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA_N_N@Z")
)]
pub extern "C" fn ipfx(this: Obj<Istream<u8>>, noskip: Flag) -> bool {
    this.ipfx(noskip.get()).unwrap_or_else(|failure| failure.raise())
}

/// `streamsize gcount() const`: the characters the last unformatted input
/// function extracted.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?gcount@?$basic_istream@DU?$char_traits@D@std@@@std@@QEBA_JXZ")
)]
pub extern "C" fn gcount(this: Obj<Istream<u8>>) -> i64 {
    this.chcount().read()
}

/// `int_type get()` ([istream.unformatted]): one character, counted; at
/// the end `eof` with eofbit and failbit.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?get@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAHXZ"))]
pub extern "C" fn get(this: Obj<Istream<u8>>) -> i32 {
    let ios = this.ios();
    let mut state = GOODBIT;
    let mut c = EOF;
    this.chcount().write(0);
    let sentry = this.sentry(true);
    if sentry.ok() {
        c = ios.rdbuf().sgetc();
        if c == EOF {
            state |= EOFBIT | FAILBIT;
        } else {
            ios.rdbuf().sbumpc();
            this.chcount().write(1);
        }
    }
    sentry.finish(state);
    c
}

/// `basic_istream& get(char& c)`: `get()`, stored in `c` unless it is `eof`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?get@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@AEAD@Z")
)]
pub extern "C" fn get_char(this: Obj<Istream<u8>>, out: GuestPtr<u8>) -> Obj<Istream<u8>> {
    let c = get(this);
    if c != EOF {
        out.write(c as u8);
    }
    this
}

/// `int_type peek()`: the next character, left in place; `eof` with eofbit
/// at the end, `eof` alone when the sentry fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?peek@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAHXZ")
)]
pub extern "C" fn peek(this: Obj<Istream<u8>>) -> i32 {
    let ios = this.ios();
    let mut state = GOODBIT;
    let mut c = EOF;
    this.chcount().write(0);
    let sentry = this.sentry(true);
    if sentry.ok() {
        c = ios.rdbuf().sgetc();
        if c == EOF {
            state |= EOFBIT;
        }
    }
    sentry.finish(state);
    c
}

/// `basic_istream& putback(char)`: eofbit cleared first, then
/// `sputbackc`; badbit if it fails.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?putback@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@D@Z")
)]
pub extern "C" fn putback(this: Obj<Istream<u8>>, c: u8) -> Obj<Istream<u8>> {
    let ios = this.ios();
    this.chcount().write(0);
    this.clear_eof();
    let sentry = this.sentry(true);
    let done = !sentry.ok() || ios.rdbuf().sputbackc(c) != EOF;
    sentry.finish(if done { GOODBIT } else { BADBIT });
    this
}

/// `streamsize readsome(char*, streamsize n)`: failbit when the sentry
/// fails; eofbit when `in_avail()` is -1; otherwise `read` of at most `n`
/// of the characters available. The count extracted back.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?readsome@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA_JPEAD_J@Z")
)]
pub extern "C" fn readsome(this: Obj<Istream<u8>>, s: GuestPtr<u8>, n: i64) -> i64 {
    let ios = this.ios();
    let mut state = GOODBIT;
    this.chcount().write(0);
    let sentry = this.sentry(true);
    let avail = sentry.ok().then(|| crate::streambuf::in_avail(ios.rdbuf()));
    drop(sentry);
    match avail {
        None => state |= FAILBIT,
        Some(avail) if avail < 0 => state |= EOFBIT,
        Some(avail) if n > 0 && avail > 0 => {
            read(this, s, avail.min(n));
        }
        Some(_) => {}
    }
    ios.setstate(state, false);
    this.chcount().read()
}

/// `pos_type tellg()`, through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?tellg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA?AV?$fpos@U_Mbstatet@@@2@XZ")
)]
pub extern "C" fn tellg(this: Obj<Istream<u8>>, ret: GuestPtr<Fpos>) -> GuestPtr<Fpos> {
    let ios = this.ios();
    let sentry = this.sentry(true);
    ret.write(if ios.base().fail() { Fpos::bad() } else { ios.rdbuf().pubseekoff(0, SEEK_CUR, IN) });
    drop(sentry);
    ret
}

// ------------------------------------------------------------ D906

/// Stage 2 and 3 of the classic `num_get` for an integer
/// ([facet.num.get.virtuals]): the field's characters taken from the
/// stream's buffer, the value (`strtoll` or `strtoull` of `bits` bits) and
/// whether it failed; and `eofbit` if the input ended.
fn get_int(this: Obj<Istream<u8>>, signed: bool, bits: u32) -> (IntParsed, i32) {
    let sb = this.ios().rdbuf();
    let mut field = IntField::new(this.ios().base().flags());
    let mut c = sb.sgetc();
    while c != EOF && field.accept(c as u8) {
        c = sb.snextc();
    }
    (field.finish(signed, bits), if c == EOF { EOFBIT } else { GOODBIT })
}

/// An arithmetic extractor ([istream.formatted.arithmetic]): `get`, then
/// `store` writes the value and says whether it failed; the state last.
fn extract_int(
    this: Obj<Istream<u8>>,
    signed: bool,
    bits: u32,
    store: impl FnOnce(IntParsed) -> bool,
) -> Obj<Istream<u8>> {
    let mut state = GOODBIT;
    let sentry = this.sentry(false);
    if sentry.ok() {
        let (p, ended) = get_int(this, signed, bits);
        state = if store(p) { ended | FAILBIT } else { ended };
    }
    sentry.finish(state);
    this
}

/// `operator>>(short &)`: a `long`, then `failbit` and `SHRT_MIN` or
/// `SHRT_MAX` outside `short`'s range.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAF@Z")
)]
pub extern "C" fn extract_short(this: Obj<Istream<u8>>, val: GuestPtr<i16>) -> Obj<Istream<u8>> {
    extract_int(this, true, 32, |p| {
        let v = p.value as u32 as i32;
        let c = v.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        val.write(c as i16);
        p.fail || c != v
    })
}

/// `operator>>(unsigned short &)`: `num_get`'s `unsigned short`, as
/// `strtoul`, then `failbit` and `USHRT_MAX` above its range (inferred).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAG@Z")
)]
pub extern "C" fn extract_ushort(this: Obj<Istream<u8>>, val: GuestPtr<u16>) -> Obj<Istream<u8>> {
    extract_int(this, false, 32, |p| {
        let big = p.value > u64::from(u16::MAX);
        val.write(if big { u16::MAX } else { p.value as u16 });
        p.fail || big
    })
}

/// `operator>>(int &)`: a `long`, 32 bits on Windows.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAH@Z")
)]
pub extern "C" fn extract_int32(this: Obj<Istream<u8>>, val: GuestPtr<i32>) -> Obj<Istream<u8>> {
    extract_int(this, true, 32, |p| {
        val.write(p.value as i32);
        p.fail
    })
}

/// `operator>>(unsigned int &)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAI@Z")
)]
pub extern "C" fn extract_uint(this: Obj<Istream<u8>>, val: GuestPtr<u32>) -> Obj<Istream<u8>> {
    extract_int(this, false, 32, |p| {
        val.write(p.value as u32);
        p.fail
    })
}

/// `operator>>(unsigned long long &)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEA_K@Z")
)]
pub extern "C" fn extract_u64(this: Obj<Istream<u8>>, val: GuestPtr<u64>) -> Obj<Istream<u8>> {
    extract_int(this, false, 64, |p| {
        val.write(p.value);
        p.fail
    })
}

/// `operator>>(float &)`: the `double` field's value narrowed, as `strtof`
/// gives it; `failbit` also when a finite value overflows `float`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAM@Z")
)]
pub extern "C" fn extract_float(this: Obj<Istream<u8>>, val: GuestPtr<f32>) -> Obj<Istream<u8>> {
    let ios = this.ios();
    let mut state = GOODBIT;
    let sentry = this.sentry(false);
    if sentry.ok() {
        let (p, ended) = get_float(ios.rdbuf());
        let f = p.value as f32;
        val.write(f);
        let fail = p.fail || (p.value.is_finite() && f.is_infinite());
        state = if fail { ended | FAILBIT } else { ended };
    }
    sentry.finish(state);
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
pub extern "C" fn extract_bool(this: Obj<Istream<u8>>, val: GuestPtr<Flag>) -> Obj<Istream<u8>> {
    const NAMES: [&[u8]; 2] = [b"false", b"true"];
    let ios = this.ios();
    if ios.base().flags() & iostream::flags::BOOLALPHA == 0 {
        return extract_int(this, true, 32, |p| {
            let v = p.value as u32 as i32;
            val.write(Flag::new(!p.fail && v != 0));
            p.fail || (v != 0 && v != 1)
        });
    }
    let mut state = GOODBIT;
    let sentry = this.sentry(false);
    if sentry.ok() {
        let sb = ios.rdbuf();
        let mut alive = [true, true];
        let mut k = 0;
        let mut found = None;
        let mut c = sb.sgetc();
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
                sb.sbumpc();
                found = Some(i == 1);
                break;
            }
            c = sb.snextc();
        }
        val.write(Flag::new(found == Some(true)));
        if found.is_none() {
            state |= FAILBIT;
        }
    }
    sentry.finish(state);
    this
}

/// `operator>>(basic_istream &(*)(basic_istream &))`: `f(*this)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z")
)]
pub extern "C" fn extract_istream_manip(
    this: Obj<Istream<u8>>,
    f: Function<Manipulator<Istream<u8>>>,
) -> Obj<Istream<u8>> {
    f.call((this,))
}

/// `operator>>(ios_base &(*)(ios_base &))`: `f(*this)`, then `*this`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z")
)]
pub extern "C" fn extract_ios_base_manip(
    this: Obj<Istream<u8>>,
    f: Function<Manipulator<IosBase>>,
) -> Obj<Istream<u8>> {
    f.call((this.ios().base(),));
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
pub extern "C" fn getline(this: Obj<Istream<u8>>, s: GuestPtr<u8>, n: i64) -> Obj<Istream<u8>> {
    const DELIM: i32 = b'\n' as i32;
    let ios = this.ios();
    let mut state = GOODBIT;
    let mut extracted: i64 = 0;
    let mut stored: i64 = 0;
    this.chcount().write(0);
    let sentry = this.sentry(true);
    if sentry.ok() && n > 0 {
        let sb = ios.rdbuf();
        let mut c = sb.sgetc();
        loop {
            if c == EOF {
                state |= EOFBIT;
                break;
            }
            if c == DELIM {
                sb.sbumpc();
                extracted += 1;
                break;
            }
            if stored >= n - 1 {
                state |= FAILBIT;
                break;
            }
            s.add(stored as usize).write(c as u8);
            stored += 1;
            extracted += 1;
            c = sb.snextc();
        }
    }
    if n > 0 {
        s.add(stored as usize).write(0);
    }
    this.chcount().write(extracted);
    if extracted == 0 {
        state |= FAILBIT;
    }
    sentry.finish(state);
    this
}

/// The virtual-base destructor (`??_D`) of `basic_istream<char>`: `this`
/// is the object; its own destructor, then `basic_ios`'s.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??_D?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAXXZ"))]
pub extern "C" fn vbase_dtor(this: Obj<Istream<u8>>) {
    this.destroy();
    this.ios().destroy();
}

/// `void basic_iostream::swap(basic_iostream &right)` ([iostream.assign]):
/// `basic_ios::swap`; the `_Chcount`s stay (D1177).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?swap@?$basic_iostream@DU?$char_traits@D@std@@@std@@IEAAXAEAV12@@Z")
)]
pub extern "C" fn iostream_swap(this: Obj<Iostream<u8>>, right: Obj<Iostream<u8>>) {
    if this == right {
        return;
    }
    this.ios().swap(right.ios());
}
