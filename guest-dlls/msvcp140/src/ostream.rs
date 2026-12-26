//! `basic_ostream<char>` (`__msvc_ostream.hpp`, D169): the constructor and
//! destructors of a class with a virtual `basic_ios`, `flush`, `put`,
//! `write`, `_Osfx`, the manipulator inserters and the numeric inserters
//! over the classic `num_put` (`crt::iostream`).
//!
//! The header's `sentry` is [`Sentry`]: the buffer is locked while it lives.
//! A C++ exception runs no `Drop` of ours, so [`Sentry::finish`] throws only
//! after it has unlocked the buffer (D1349). One from a program's stream
//! buffer is not caught here; it leaves through our frames (D169).

use core::ffi::c_void;

use crt::float::Rounding;
use crt::iostream::{self, Field, Int, Sink};
use guest_common::field;

use crate::ios::{BADBIT, BufferGuard, FAILBIT, Failure, GOODBIT};
use crate::layout::{Elem, Flag, Fpos, IosBase, Obj, Ostream, OstreamPart, PastVbase, Streambuf};
use crate::ptr::{Function, GuestPtr};
use crate::streambuf::EOF;
use crate::{alloc, ptr};

/// A manipulator of the stream itself, or of its `ios_base`.
type Manipulator<T> = extern "C" fn(Obj<T>) -> Obj<T>;

impl<E: Elem> Obj<Ostream<E>> {
    /// `basic_ostream(sb, isstd)`; the `most_derived` class constructs the
    /// virtual base too.
    pub fn construct(self, sb: Obj<Streambuf<E>>, isstd: bool, most_derived: bool) {
        if most_derived {
            field!(field!(*self, Ostream<E>.part), OstreamPart.vbptr).write(ptr::vb_ostream());
            Obj::at(field!(*self, Ostream<E>.ios)).construct();
        }
        self.construct_noinit();
        self.ios().init(sb, isstd);
    }

    /// `basic_ostream(_Uninitialized, bool addit)` for `basic_iostream`.
    pub fn construct_noinit(self) {
        self.install(E::ostream_vtbl());
    }

    /// The destructor, which leaves the virtual base to the most derived
    /// class.
    pub fn destroy(self) {
        self.install(E::ostream_vtbl());
    }

    /// `sentry(*this)`: lock the buffer, test `good()`, flush the tied
    /// stream.
    pub fn sentry(self) -> Sentry<E> {
        self.try_sentry().unwrap_or_else(|failure| failure.raise())
    }

    /// [`Self::sentry`]; on a failure of the tied stream nothing is locked.
    fn try_sentry(self) -> Result<Sentry<E>, Failure> {
        let ios = self.ios();
        let buffer = ios.lock();
        let tied = ios.tie();
        if ios.base().good() && !tied.is_null() && tied != self {
            tied.try_flush()?;
        }
        Ok(Sentry { os: self, ok: ios.base().good(), _buffer: buffer })
    }

    /// `flush()`.
    pub fn flush(self) {
        self.try_flush().unwrap_or_else(|failure| failure.raise());
    }

    /// `flush()` for a function that holds a lock: the exception is the
    /// caller's to raise.
    pub fn try_flush(self) -> Result<(), Failure> {
        let Some(sb) = self.ios().rdbuf().some() else { return Ok(()) };
        let sentry = self.try_sentry()?;
        if sentry.ok() && sb.pubsync() == -1 {
            return self.ios().try_setstate(BADBIT);
        }
        Ok(())
    }

    /// `_Osfx()`: `unitbuf` flushes after an insertion. It never throws
    /// (`noexcept` in the header): a failure is `badbit` and no more, whatever
    /// `exceptions()` has (D1349).
    pub fn osfx(self) {
        let ios = self.ios();
        if ios.base().good() && ios.base().flags() & iostream::flags::UNITBUF != 0 && ios.rdbuf().pubsync() == -1 {
            let _ = ios.try_setstate(BADBIT);
        }
    }
}

/// The sentry of an output function: the stream's buffer is locked until it
/// goes, which runs `_Osfx()` first.
#[must_use = "the buffer is unlocked when this is dropped"]
pub struct Sentry<E: Elem> {
    os: Obj<Ostream<E>>,
    ok: bool,
    _buffer: BufferGuard<E>,
}

impl<E: Elem> Sentry<E> {
    /// Was the stream good, so that there may be output?
    pub fn ok(&self) -> bool {
        self.ok
    }

    /// End the function: `setstate(state)`, then `_Osfx()` and the unlock,
    /// and only then the exception that the state asks for.
    pub fn finish(self, state: i32) {
        let result = self.os.ios().try_setstate(state);
        drop(self);
        result.unwrap_or_else(|failure| failure.raise());
    }
}

impl<E: Elem> Drop for Sentry<E> {
    fn drop(&mut self) {
        self.os.osfx();
    }
}

/// The deleting destructor in the vftable: a call gives the `ios_base`, and
/// the vtordisp before it the object.
pub fn delete<E: Elem>(ios: Obj<IosBase>, flags: u32) -> Obj<Ostream<E>> {
    let this = Obj::<Ostream<E>>::of_ios_base(ios);
    this.destroy();
    this.ios().destroy();
    if flags & 1 != 0 {
        alloc::free(*this);
    }
    this
}

/// The ostream at the start of `this` whose own constructor is done:
/// `basic_ostream(sb, isstd)` with the hidden "most derived" flag.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z"
    )
)]
pub extern "C" fn ctor(
    this: Obj<Ostream<u8>>,
    sb: Obj<Streambuf<u8>>,
    isstd: Flag,
    most_derived: u32,
) -> Obj<Ostream<u8>> {
    this.construct(sb, isstd.get(), most_derived != 0);
    this
}

/// `basic_ostream::~basic_ostream()`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ostream@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(this: PastVbase<Ostream<u8>>) {
    this.object().destroy();
}

/// The virtual-base destructor (`??_D`): `this` is the object itself, where
/// [`dtor`] takes the virtual base; its own destructor, then `basic_ios`'s.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??_D?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAXXZ"))]
pub extern "C" fn vbase_dtor(this: Obj<Ostream<u8>>) {
    this.destroy();
    this.ios().destroy();
}

/// The deleting destructor in the vftable.
pub extern "C" fn os_del(ios: Obj<IosBase>, flags: u32) -> Obj<Ostream<u8>> {
    delete(ios, flags)
}

/// `basic_ostream& flush()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?flush@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@XZ")
)]
pub extern "C" fn flush(this: Obj<Ostream<u8>>) -> Obj<Ostream<u8>> {
    this.flush();
    this
}

/// `void _Osfx()`: `unitbuf` flushes after an insertion.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Osfx@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAXXZ")
)]
pub extern "C" fn osfx(this: Obj<Ostream<u8>>) {
    this.osfx();
}

/// `basic_ostream& put(char)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?put@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@D@Z")
)]
pub extern "C" fn put(this: Obj<Ostream<u8>>, c: u8) -> Obj<Ostream<u8>> {
    let ios = this.ios();
    let sentry = this.sentry();
    let done = sentry.ok() && ios.rdbuf().sputc(c) != EOF;
    sentry.finish(if done { GOODBIT } else { BADBIT });
    this
}

/// `basic_ostream& write(const char*, streamsize)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?write@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEBD_J@Z")
)]
pub extern "C" fn write(this: Obj<Ostream<u8>>, s: GuestPtr<u8>, n: i64) -> Obj<Ostream<u8>> {
    let ios = this.ios();
    let sentry = this.sentry();
    let done = sentry.ok() && (n <= 0 || ios.rdbuf().sputn(s, n) == n);
    sentry.finish(if done { GOODBIT } else { BADBIT });
    this
}

/// `operator<<(basic_ostream& (*)(basic_ostream&))`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z")
)]
pub extern "C" fn insert_ostream_manip(
    this: Obj<Ostream<u8>>,
    f: Function<Manipulator<Ostream<u8>>>,
) -> Obj<Ostream<u8>> {
    f.call((this,))
}

/// `operator<<(ios_base& (*)(ios_base&))`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z")
)]
pub extern "C" fn insert_ios_base_manip(this: Obj<Ostream<u8>>, f: Function<Manipulator<IosBase>>) -> Obj<Ostream<u8>> {
    f.call((this.ios().base(),));
    this
}

/// `operator<<(basic_streambuf* sb)` (D796), [ostream.inserters]: an
/// unformatted output function. A null `sb` sets `badbit`; otherwise
/// characters move from `sb` to the stream until `sb`'s end, or until an
/// insertion fails (`badbit`; that character stays in `sb`, as `sgetc`
/// only peeks it). No character inserted sets `failbit`. A failed sentry
/// does nothing more. `width` is left
/// as it is, as for every unformatted output function. A C++ exception
/// from either buffer is not caught here (D169).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z"
    )
)]
pub extern "C" fn insert_streambuf(this: Obj<Ostream<u8>>, sb: Obj<Streambuf<u8>>) -> Obj<Ostream<u8>> {
    let ios = this.ios();
    let mut state = GOODBIT;
    let sentry = this.sentry();
    if sentry.ok() {
        if sb.is_null() {
            state |= BADBIT;
        } else {
            let out = ios.rdbuf();
            let mut copied = false;
            let mut c = sb.sgetc();
            while c != EOF {
                if out.sputc(u8::from_int(c)) == EOF {
                    state |= BADBIT;
                    break;
                }
                copied = true;
                c = sb.snextc();
            }
            if !copied {
                state |= FAILBIT;
            }
        }
    }
    sentry.finish(state);
    this
}

/// The stream buffer as `ostreambuf_iterator` writes to it: `sputc` per
/// character, and nothing more once one failed.
struct Out {
    sb: Obj<Streambuf<u8>>,
    failed: bool,
}

impl Sink for Out {
    fn put(&mut self, s: &[u8]) -> bool {
        for &c in s {
            if self.failed {
                return false;
            }
            if self.sb.sputc(c) == EOF {
                self.failed = true;
            }
        }
        !self.failed
    }
}

enum Num {
    Int(Int),
    Bool(bool),
    Float(f64),
    Ptr(GuestPtr<c_void>),
}

/// The numeric inserters: sentry, `num_put::put`, `width(0)`, the state.
fn insert(this: Obj<Ostream<u8>>, v: Num) -> Obj<Ostream<u8>> {
    let ios = this.ios();
    let mut state = GOODBIT;
    let sentry = this.sentry();
    if sentry.ok() {
        let f = Field {
            flags: ios.base().flags(),
            width: ios.base().width(),
            precision: ios.base().precision(),
            fill: ios.fill(),
        };
        let mut out = Out { sb: ios.rdbuf(), failed: false };
        let ok = match v {
            Num::Int(i) => iostream::put_int(&f, i, &mut out),
            Num::Bool(b) => iostream::put_bool(&f, b, &mut out),
            Num::Float(x) => iostream::put_float(&f, x, Rounding::from_mxcsr(ptr::mxcsr()), &mut out),
            Num::Ptr(p) => iostream::put_ptr(&f, p.addr(), &mut out),
        };
        ios.base().set_width(0);
        if !ok {
            state |= BADBIT;
        }
    }
    sentry.finish(state);
    this
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_N@Z")
)]
pub extern "C" fn insert_bool(this: Obj<Ostream<u8>>, v: Flag) -> Obj<Ostream<u8>> {
    insert(this, Num::Bool(v.get()))
}

/// `operator<<(unsigned short)`: as an `unsigned long`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@G@Z")
)]
pub extern "C" fn insert_ushort(this: Obj<Ostream<u8>>, v: u16) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::ULong(u32::from(v))))
}

/// `operator<<(int)`: as a `long` (its 32-bit pattern in oct and hex).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@H@Z")
)]
pub extern "C" fn insert_int(this: Obj<Ostream<u8>>, v: i32) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::Long(v)))
}

/// `operator<<(unsigned int)`: as an `unsigned long`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@I@Z")
)]
pub extern "C" fn insert_uint(this: Obj<Ostream<u8>>, v: u32) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::ULong(v)))
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_J@Z")
)]
pub extern "C" fn insert_i64(this: Obj<Ostream<u8>>, v: i64) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::Signed(v)))
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_K@Z")
)]
pub extern "C" fn insert_u64(this: Obj<Ostream<u8>>, v: u64) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::Unsigned(v)))
}

/// `operator<<(float)`: as a `double`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@M@Z")
)]
pub extern "C" fn insert_float(this: Obj<Ostream<u8>>, v: f32) -> Obj<Ostream<u8>> {
    insert(this, Num::Float(f64::from(v)))
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@N@Z")
)]
pub extern "C" fn insert_double(this: Obj<Ostream<u8>>, v: f64) -> Obj<Ostream<u8>> {
    insert(this, Num::Float(v))
}

/// `operator<<(short)` (D881), [ostream.inserters.arithmetic]: as a `long`,
/// through `unsigned short` when the base field is oct or hex.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@F@Z")
)]
pub extern "C" fn insert_short(this: Obj<Ostream<u8>>, v: i16) -> Obj<Ostream<u8>> {
    let base = this.ios().base().flags() & iostream::flags::BASEFIELD;
    let long =
        if base == iostream::flags::OCT || base == iostream::flags::HEX { i32::from(v as u16) } else { i32::from(v) };
    insert(this, Num::Int(Int::Long(long)))
}

/// `operator<<(long)` (D881): 32 bits on Win64.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@J@Z")
)]
pub extern "C" fn insert_long(this: Obj<Ostream<u8>>, v: i32) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::Long(v)))
}

/// `operator<<(unsigned long)` (D881): 32 bits on Win64.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@K@Z")
)]
pub extern "C" fn insert_ulong(this: Obj<Ostream<u8>>, v: u32) -> Obj<Ostream<u8>> {
    insert(this, Num::Int(Int::ULong(v)))
}

/// `operator<<(long double)` (D881): Microsoft's `long double` is a
/// `double`, passed in the same register.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@O@Z")
)]
pub extern "C" fn insert_long_double(this: Obj<Ostream<u8>>, v: f64) -> Obj<Ostream<u8>> {
    insert(this, Num::Float(v))
}

// ------------------------------------------------------------ D906

/// `ios_base::out`.
const OUT: i32 = 2;
/// `ios_base::cur`.
const SEEK_CUR: i32 = 1;

/// `operator<<(const void *)` ([ostream.inserters.arithmetic]):
/// `num_put`'s `%p`, padded to `width()`, which is reset.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@PEBX@Z")
)]
pub extern "C" fn insert_ptr(this: Obj<Ostream<u8>>, p: GuestPtr<c_void>) -> Obj<Ostream<u8>> {
    insert(this, Num::Ptr(p))
}

/// `pos_type tellp()` ([ostream.seeks]): `pubseekoff(0, cur, out)` unless
/// `fail()`, else `pos_type(-1)`; through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?tellp@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAA?AV?$fpos@U_Mbstatet@@@2@XZ")
)]
pub extern "C" fn tellp(this: Obj<Ostream<u8>>, ret: GuestPtr<Fpos>) -> GuestPtr<Fpos> {
    let ios = this.ios();
    let sentry = this.sentry();
    ret.write(if ios.base().fail() { Fpos::bad() } else { ios.rdbuf().pubseekoff(0, SEEK_CUR, OUT) });
    drop(sentry);
    ret
}

/// `basic_ostream& seekp(pos_type)` ([ostream.seeks]): unless `fail()`,
/// `pubseekpos(pos, out)`, and `failbit` if that gives -1. The 24-byte
/// position arrives by reference.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?seekp@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@V?$fpos@U_Mbstatet@@@2@@Z")
)]
pub extern "C" fn seekp_pos(this: Obj<Ostream<u8>>, pos: GuestPtr<Fpos>) -> Obj<Ostream<u8>> {
    let ios = this.ios();
    let sentry = this.sentry();
    let done = ios.base().fail() || ios.rdbuf().pubseekpos(pos, OUT).offset() != -1;
    sentry.finish(if done { GOODBIT } else { FAILBIT });
    this
}
