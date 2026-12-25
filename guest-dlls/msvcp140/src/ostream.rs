//! `basic_ostream<char>` (`__msvc_ostream.hpp`, D169): the constructor and
//! destructors of a class with a virtual `basic_ios`, `flush`, `put`,
//! `write`, `_Osfx`, the manipulator inserters and the numeric inserters
//! over the classic `num_put` (`crt::iostream`).
//!
//! The `sentry` and `_CATCH_IO_END` of the header: we lock the buffer, test
//! the state and flush the tied stream, and afterwards run `_Osfx` and
//! unlock. A C++ exception from a program's stream buffer is not caught
//! here; it leaves through our frames (D169).

use core::mem::offset_of;

use crt::float::Rounding;
use crt::iostream::{self, Field, Int, Sink};
use guest_common::field;
use guest_common::ptr::{GuestFn, GuestPtr};
use nt_types::{Ptr, narrow, wide};

use crate::ios::{self, BADBIT, FAILBIT};
use crate::layout::{IosBase, Ostream, OstreamPart, Slot, vbase, vtordisp};
use crate::{imports, ptr, streambuf};

/// Where `basic_ostream`'s own layout puts its virtual base.
pub const VBASE: u64 = offset_of!(Ostream, ios) as u64;

/// Call a manipulator, `T &(*)(T &)`, on the object at `at`.
pub fn manipulate(f: u64, at: u64) -> u64 {
    wide(GuestFn::<extern "C" fn(Ptr) -> Ptr>::new(f).call((narrow(at),)))
}

/// Install basic_ostream's vftable in the virtual base, with its vtordisp.
fn install(this: u64) {
    let vb = vbase(this);
    field!(ios::base(vb), IosBase.vfptr).put(ptr::vt_ostream());
    vtordisp(vb).write(vb.wrapping_sub(this).wrapping_sub(VBASE) as i32);
}

/// The ostream at the start of `this` whose own constructor is done:
/// `basic_ostream(sb, isstd)` with the hidden "most derived" flag.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(
        export_name = "??0?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z"
    )
)]
pub extern "C" fn ctor(this: u64, sb: u64, isstd: u64, most_derived: u32) -> u64 {
    if most_derived != 0 {
        let os = GuestPtr::<Ostream>::new(this);
        field!(field!(os, Ostream.part), OstreamPart.vbptr).put(ptr::vb_ostream());
        ios::ctor(field!(os, Ostream.ios).addr());
    }
    install(this);
    ios::init(vbase(this), sb, isstd as u8 != 0);
    this
}

/// `basic_ostream(_Uninitialized, bool addit)` for `basic_iostream`.
pub fn ctor_noinit(this: u64) {
    install(this);
}

/// `basic_ostream::~basic_ostream()`: `this` is the virtual base as the
/// class's own layout places it.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??1?$basic_ostream@DU?$char_traits@D@std@@@std@@UEAA@XZ"))]
pub extern "C" fn dtor(p: u64) {
    install(p - VBASE);
}

/// The virtual-base destructor (`??_D`): `this` is the `basic_ostream`
/// subobject itself, where [`dtor`] takes the virtual base (the place
/// [`dtor`] adds [`VBASE`] to). Passing `this` straight to [`dtor`] wrote
/// the vtable pointers `VBASE` bytes too low and faulted (2026-12-14).
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "??_D?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAXXZ"))]
pub extern "C" fn vbase_dtor(this: u64) {
    dtor(this + VBASE);
}

/// The deleting destructor in the vftable: `this` is the `ios_base`;
/// the vtordisp before it gives the object.
pub extern "C" fn os_del(p: u64, flags: u32) -> u64 {
    let this = p.wrapping_sub(vtordisp(p).read() as i64 as u64) - VBASE;
    dtor(this + VBASE);
    ios::dtor(vbase(this));
    if flags & 1 != 0 {
        imports::free(this);
    }
    this
}

/// The sentry's construction: lock, test `good()`, flush the tied stream.
pub fn sentry(os: u64) -> bool {
    let ios = vbase(os);
    let sb = ios::rdbuf_of(ios);
    if sb != 0 {
        streambuf::lock(sb);
    }
    if ios::rdstate(ios) != 0 {
        return false;
    }
    let tied = ios::tie_of(ios);
    if tied == 0 || tied == os {
        return true;
    }
    flush(tied);
    ios::rdstate(ios) == 0
}

/// The sentry's destruction: `_Osfx()`, then unlock.
pub fn sentry_end(os: u64) {
    osfx(os);
    let sb = ios::rdbuf_of(vbase(os));
    if sb != 0 {
        streambuf::unlock(sb);
    }
}

/// `basic_ostream& flush()`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?flush@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@XZ")
)]
pub extern "C" fn flush(this: u64) -> u64 {
    let ios = vbase(this);
    let sb = ios::rdbuf_of(ios);
    if sb != 0 {
        if sentry(this) && streambuf::pubsync(sb) == -1 {
            ios::setstate(ios, BADBIT, false);
        }
        sentry_end(this);
    }
    this
}

/// `void _Osfx()`: `unitbuf` flushes after an insertion.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Osfx@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAXXZ")
)]
pub extern "C" fn osfx(this: u64) {
    let ios = vbase(this);
    if ios::rdstate(ios) == 0
        && ios::flags_of(ios) & iostream::flags::UNITBUF != 0
        && streambuf::pubsync(ios::rdbuf_of(ios)) == -1
    {
        ios::setstate(ios, BADBIT, false);
    }
}

/// `basic_ostream& put(char)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?put@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@D@Z")
)]
pub extern "C" fn put(this: u64, c: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    if !sentry(this) || streambuf::sputc(ios::rdbuf_of(ios), c & 0xFF) == streambuf::EOF {
        state |= BADBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `basic_ostream& write(const char*, streamsize)`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?write@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEBD_J@Z")
)]
pub extern "C" fn write(this: u64, s: u64, n: i64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    if !sentry(this) || (n > 0 && streambuf::sputn(ios::rdbuf_of(ios), s, n) != n) {
        state |= BADBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `operator<<(basic_ostream& (*)(basic_ostream&))`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z")
)]
pub extern "C" fn insert_ostream_manip(this: u64, f: u64) -> u64 {
    manipulate(f, this)
}

/// `operator<<(ios_base& (*)(ios_base&))`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z")
)]
pub extern "C" fn insert_ios_base_manip(this: u64, f: u64) -> u64 {
    manipulate(f, vbase(this));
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
pub extern "C" fn insert_streambuf(this: u64, sb: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    let mut copied = false;
    if sentry(this) {
        if sb == 0 {
            state |= BADBIT;
        } else {
            let out = ios::rdbuf_of(ios);
            let mut c = streambuf::sgetc(sb);
            while c != streambuf::EOF {
                if streambuf::sputc(out, c as u64) == streambuf::EOF {
                    state |= BADBIT;
                    break;
                }
                copied = true;
                c = streambuf::snextc(sb);
            }
            if !copied {
                state |= FAILBIT;
            }
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// The stream buffer as `ostreambuf_iterator` writes to it: `sputc` per
/// character, and nothing more once one failed.
struct Out {
    sb: u64,
    failed: bool,
}

impl Sink for Out {
    fn put(&mut self, s: &[u8]) -> bool {
        for &c in s {
            if self.failed {
                return false;
            }
            if streambuf::sputc(self.sb, u64::from(c)) == streambuf::EOF {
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
}

/// The numeric inserters: sentry, `num_put::put`, `width(0)`, the state.
fn insert(this: u64, v: Num) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    if sentry(this) {
        let f = Field {
            flags: ios::flags_of(ios),
            width: field!(ios::base(ios), IosBase.wide).read(),
            precision: field!(ios::base(ios), IosBase.prec).read(),
            fill: ios::fill_of(ios),
        };
        let mut out = Out { sb: ios::rdbuf_of(ios), failed: false };
        let ok = match v {
            Num::Int(i) => iostream::put_int(&f, i, &mut out),
            Num::Bool(b) => iostream::put_bool(&f, b, &mut out),
            Num::Float(x) => iostream::put_float(&f, x, Rounding::from_mxcsr(ptr::mxcsr()), &mut out),
        };
        field!(ios::base(ios), IosBase.wide).write(0);
        if !ok {
            state |= BADBIT;
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_N@Z")
)]
pub extern "C" fn insert_bool(this: u64, v: u64) -> u64 {
    insert(this, Num::Bool(v as u8 != 0))
}

/// `operator<<(unsigned short)`: as an `unsigned long`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@G@Z")
)]
pub extern "C" fn insert_ushort(this: u64, v: u64) -> u64 {
    insert(this, Num::Int(Int::ULong(u32::from(v as u16))))
}

/// `operator<<(int)`: as a `long` (its 32-bit pattern in oct and hex).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@H@Z")
)]
pub extern "C" fn insert_int(this: u64, v: i32) -> u64 {
    insert(this, Num::Int(Int::Long(v)))
}

/// `operator<<(unsigned int)`: as an `unsigned long`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@I@Z")
)]
pub extern "C" fn insert_uint(this: u64, v: u32) -> u64 {
    insert(this, Num::Int(Int::ULong(v)))
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_J@Z")
)]
pub extern "C" fn insert_i64(this: u64, v: i64) -> u64 {
    insert(this, Num::Int(Int::Signed(v)))
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_K@Z")
)]
pub extern "C" fn insert_u64(this: u64, v: u64) -> u64 {
    insert(this, Num::Int(Int::Unsigned(v)))
}

/// `operator<<(float)`: as a `double`.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@M@Z")
)]
pub extern "C" fn insert_float(this: u64, v: f32) -> u64 {
    insert(this, Num::Float(f64::from(v)))
}

#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@N@Z")
)]
pub extern "C" fn insert_double(this: u64, v: f64) -> u64 {
    insert(this, Num::Float(v))
}

/// `operator<<(short)` (D881), [ostream.inserters.arithmetic]: as a `long`,
/// through `unsigned short` when the base field is oct or hex.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@F@Z")
)]
pub extern "C" fn insert_short(this: u64, v: u64) -> u64 {
    let base = ios::flags_of(vbase(this)) & iostream::flags::BASEFIELD;
    let long = if base == iostream::flags::OCT || base == iostream::flags::HEX {
        i32::from(v as u16)
    } else {
        i32::from(v as u16 as i16)
    };
    insert(this, Num::Int(Int::Long(long)))
}

/// `operator<<(long)` (D881): 32 bits on Win64.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@J@Z")
)]
pub extern "C" fn insert_long(this: u64, v: u64) -> u64 {
    insert(this, Num::Int(Int::Long(v as u32 as i32)))
}

/// `operator<<(unsigned long)` (D881): 32 bits on Win64.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@K@Z")
)]
pub extern "C" fn insert_ulong(this: u64, v: u64) -> u64 {
    insert(this, Num::Int(Int::ULong(v as u32)))
}

/// `operator<<(long double)` (D881): Microsoft's `long double` is a
/// `double`, passed in the same register.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@O@Z")
)]
pub extern "C" fn insert_long_double(this: u64, v: f64) -> u64 {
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
pub extern "C" fn insert_ptr(this: u64, p: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    if sentry(this) {
        let f = Field {
            flags: ios::flags_of(ios),
            width: field!(ios::base(ios), IosBase.wide).read(),
            precision: field!(ios::base(ios), IosBase.prec).read(),
            fill: ios::fill_of(ios),
        };
        let mut out = Out { sb: ios::rdbuf_of(ios), failed: false };
        let ok = iostream::put_ptr(&f, p, &mut out);
        field!(ios::base(ios), IosBase.wide).write(0);
        if !ok {
            state |= BADBIT;
        }
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}

/// `pos_type tellp()` ([ostream.seeks]): `pubseekoff(0, cur, out)` unless
/// `fail()`, else `pos_type(-1)`; through the hidden pointer.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?tellp@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAA?AV?$fpos@U_Mbstatet@@@2@XZ")
)]
pub extern "C" fn tellp(this: u64, ret: u64) -> u64 {
    let ios = vbase(this);
    sentry(this);
    if ios::rdstate(ios) & (BADBIT | FAILBIT) == 0 {
        streambuf::seekoff_into(ios::rdbuf_of(ios), ret, 0, SEEK_CUR, OUT);
    } else {
        streambuf::bad_pos(ret);
    }
    sentry_end(this);
    ret
}

/// `basic_ostream& seekp(pos_type)` ([ostream.seeks]): unless `fail()`,
/// `pubseekpos(pos, out)`, and `failbit` if that gives -1. The 24-byte
/// position arrives by reference.
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?seekp@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@V?$fpos@U_Mbstatet@@@2@@Z")
)]
pub extern "C" fn seekp_pos(this: u64, pos: u64) -> u64 {
    let ios = vbase(this);
    let mut state = 0;
    sentry(this);
    if ios::rdstate(ios) & (BADBIT | FAILBIT) == 0 && streambuf::pubseekpos(ios::rdbuf_of(ios), pos, OUT) == -1 {
        state |= FAILBIT;
    }
    sentry_end(this);
    ios::setstate(ios, state, false);
    this
}
