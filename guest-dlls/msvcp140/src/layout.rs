//! Object layouts at the msvcp140 ABI (D166, D169; the field tables and
//! their header citations are in `docs/abi.md`), and [`Obj`], what a member
//! function takes as `this` (D1349).
//!
//! These are the classes of Microsoft's STL compiled into every C++
//! program: the program's own `std::string`, `std::mutex`, streams and
//! exceptions live in its memory, and our static `cin`/`cout`/`cerr` are
//! built in place. They are reached only through `GuestPtr` projections,
//! never a Rust reference (D688 rule 1). Each struct's literal offsets are
//! `docs/abi.md`'s table, and were checked against the constants this file
//! held before step 7 unit E8. The second offset of a field is the x86
//! one (D1176), which clang's `-fdump-record-layouts` for
//! `i686-pc-windows-msvc` gives for the same declarations.

use core::ffi::c_void;
use core::mem::offset_of;
use core::ops::Deref;

use crt::abi::{MbState, StdExceptionData};
use crt::calendar::Tm;
use guest_common::entry32::{FromSlot, IntoSlot};
use guest_common::field;
use guest_common::handle::Handle;
use guest_common::ptr::{GuestPtr, Pod};
use nt_types::abi::ExceptionRecord;
use nt_types::{Ptr, pick};

use crate::ptr::{self, ByValue, Function, Method};

/// The character type of a stream: `char`, or `wchar_t` (D906).
pub trait Elem: Pod + PartialEq {
    /// `char_traits::int_type`: a character, or `eof()`.
    type Int: Copy + PartialEq;
    /// `char_traits::eof()`.
    const EOF: Self::Int;
    /// The fill character of a new stream.
    const SPACE: Self;

    /// `char_traits::to_int_type`.
    fn to_int(self) -> Self::Int;
    /// `char_traits::to_char_type`.
    fn from_int(c: Self::Int) -> Self;

    /// The vftables of the classes of this character type.
    fn streambuf_vtbl() -> GuestPtr<StreambufVtbl<Self>>;
    fn ios_vtbl() -> GuestPtr<IosVtbl>;
    fn ostream_vtbl() -> GuestPtr<IosVtbl>;
}

impl Elem for u8 {
    type Int = i32;
    const EOF: i32 = -1;
    const SPACE: u8 = b' ';

    fn to_int(self) -> i32 {
        i32::from(self)
    }

    fn from_int(c: i32) -> u8 {
        c as u8
    }

    fn streambuf_vtbl() -> GuestPtr<StreambufVtbl<u8>> {
        ptr::vt_streambuf()
    }

    fn ios_vtbl() -> GuestPtr<IosVtbl> {
        ptr::vt_ios()
    }

    fn ostream_vtbl() -> GuestPtr<IosVtbl> {
        ptr::vt_ostream()
    }
}

/// `int_type` is `wint_t`, an `unsigned short`, so `eof()` is `0xFFFF`
/// ([char.traits.specializations.wchar.t]).
impl Elem for u16 {
    type Int = u16;
    const EOF: u16 = 0xFFFF;
    const SPACE: u16 = b' ' as u16;

    fn to_int(self) -> u16 {
        self
    }

    fn from_int(c: u16) -> u16 {
        c
    }

    fn streambuf_vtbl() -> GuestPtr<StreambufVtbl<u16>> {
        ptr::vt_wstreambuf()
    }

    fn ios_vtbl() -> GuestPtr<IosVtbl> {
        ptr::vt_wios()
    }

    fn ostream_vtbl() -> GuestPtr<IosVtbl> {
        ptr::vt_wostream()
    }
}

/// The layouts of a class for both character types, `x64 | x86`.
macro_rules! elem_layout {
    ($s:ident, size = $size:literal | $size86:literal, { $($f:ident: $off:literal | $off86:literal),+ $(,)? }) => {
        nt_types::assert_layout!($s<u8>, size = $size, { $($f: $off),+ });
        nt_types::assert_layout!($s<u16>, size = $size, { $($f: $off),+ });
        nt_types::assert_layout!(x86: $s<u8>, size = $size86, { $($f: $off86),+ });
        nt_types::assert_layout!(x86: $s<u16>, size = $size86, { $($f: $off86),+ });
    };
}

// ------------------------------------------------------------- objects (D1349)

/// A C++ object of class `T` that the program can reach: what a member
/// function of `T` takes as `this`, and what a pointer or a reference to the
/// object is. The members of a class that this DLL has are methods of
/// `Obj<T>`. It is an address, as the [`GuestPtr`] is that it derefs to: it
/// owns nothing, and it can be null where C++ passes a pointer.
#[repr(transparent)]
pub struct Obj<T>(GuestPtr<T>);

impl<T> Clone for Obj<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Obj<T> {}

impl<T> PartialEq for Obj<T> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<T> Deref for Obj<T> {
    type Target = GuestPtr<T>;

    fn deref(&self) -> &GuestPtr<T> {
        &self.0
    }
}

impl<T> Obj<T> {
    /// The object at `p`.
    pub const fn at(p: GuestPtr<T>) -> Obj<T> {
        Obj(p)
    }

    /// The object at the address `addr`: one of this DLL's own.
    pub const fn new(addr: u64) -> Obj<T> {
        Obj(GuestPtr::new(addr))
    }

    pub const fn null() -> Obj<T> {
        Obj(GuestPtr::null())
    }

    /// The object, unless the pointer is null.
    pub fn some(self) -> Option<Obj<T>> {
        (!self.is_null()).then_some(self)
    }
}

/// A class whose object starts with one of class `Base`.
pub trait Derived {
    type Base;
}

impl<T: Derived> Obj<T> {
    /// The part of the object that its base class has.
    pub fn base(self) -> Obj<T::Base> {
        Obj(self.cast())
    }
}

/// `derived! { Class: Base = field, … }`: `field`, the base, is first.
macro_rules! derived {
    ($($t:ty: $base:ty = $f:ident,)*) => {$(
        impl Derived for $t {
            type Base = $base;
        }
        const _: () = assert!(offset_of!($t, $f) == 0);
    )*};
}

derived! {
    Filebuf: Streambuf<u8> = sb,
    Codecvt: Facet = facet,
    CodecvtW: Facet = facet,
    Ctype: Facet = facet,
    TimePut: Facet = facet,
    Locimp: Facet = facet,
    SystemError: Exception = exception,
    RegexError: Exception = exception,
}

impl<E: Elem> Derived for BasicIos<E> {
    type Base = IosBase;
}
const _: () = assert!(offset_of!(BasicIos<u8>, base) == 0 && offset_of!(BasicIos<u16>, base) == 0);

/// A class with virtual functions: its objects start with the address of
/// their vftable, a `Vtbl` or, in a derived class of the program's, one that
/// starts with a `Vtbl`.
pub trait Class {
    type Vtbl;
}

impl<T: Class> Obj<T> {
    /// The object's own vftable: a function is called with
    /// `field!(this.vtbl(), Vtbl.function).read().call(this, (…,))`.
    pub fn vtbl(self) -> GuestPtr<T::Vtbl> {
        self.cast::<GuestPtr<T::Vtbl>>().read()
    }
}

/// A `bool` that C++ code passes or returns: a byte, of which 0 is false
/// and any other value true. A Rust `bool` has only two.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Flag(u8);

impl Flag {
    pub const fn new(v: bool) -> Flag {
        Flag(v as u8)
    }

    pub const fn get(self) -> bool {
        self.0 != 0
    }
}

// The x86 entries' slots (D1175).
impl<T> FromSlot<u32> for Obj<T> {
    #[inline(always)]
    fn from_slot(slot: u32) -> Obj<T> {
        Obj::new(u64::from(slot))
    }
}

impl<T> IntoSlot<u32> for Obj<T> {
    #[inline(always)]
    fn into_slot(self) -> u32 {
        self.addr() as u32
    }
}

impl FromSlot<u8> for Flag {
    #[inline(always)]
    fn from_slot(slot: u8) -> Flag {
        Flag(slot)
    }
}

/// `FILE`: ucrtbase's, never looked into.
pub enum File {}
/// `TP_WORK`: the thread pool's.
pub enum TpWork {}

/// `SRWLOCK`.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct SrwLock(Ptr);

impl SrwLock {
    /// `SRWLOCK_INIT`: free.
    pub const FREE: SrwLock = SrwLock(0);
}

/// `CONDITION_VARIABLE`.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct ConditionVariable(Ptr);

impl ConditionVariable {
    /// `CONDITION_VARIABLE_INIT`: no waiter.
    pub const FREE: ConditionVariable = ConditionVariable(0);
}

/// `TP_CALLBACK_INSTANCE`: the thread pool's.
pub enum TpInstance {}
/// `lconv`: ucrtbase's.
pub enum Lconv {}
/// `once_flag`, an `INIT_ONCE`.
pub enum RunOnce {}

/// `std::_Execute_once`'s callback: `int __stdcall (void *, void *pv, void
/// **)`.
pub type InitOnce = extern "system" fn(GuestPtr<RunOnce>, GuestPtr<c_void>, GuestPtr<GuestPtr<c_void>>) -> i32;
/// `_Thrd_start`'s function: `unsigned __stdcall (void *)`.
pub type ThreadStart = extern "system" fn(GuestPtr<c_void>) -> u32;

/// `ios_base::Init`: an object with no state of its own.
pub enum IosInit {}

/// `new_handler`.
pub type NewHandler = extern "C" fn();

/// `ios_base::event_callback`.
pub type EventCallback = extern "C" fn(i32, Obj<IosBase>, i32);

/// `vtbl! { /// doc  Name of Class { slot(arguments) -> result, … } }`: the
/// vftable of a class, in the order of `docs/abi.md`: a function takes the
/// object and the arguments.
macro_rules! vtbl {
    ($(#[$m:meta])* $name:ident of $class:ty { $($(#[$fm:meta])* $f:ident($($a:ty),*) $(-> $r:ty)?,)* }) => {
        $(#[$m])*
        #[repr(C)]
        pub struct $name {
            $($(#[$fm])* pub $f: Method<$class, ($($a,)*), vtbl!(@result $($r)?)>,)*
        }

        impl Class for $class {
            type Vtbl = $name;
        }
    };
    (@result) => { () };
    (@result $r:ty) => { $r };
}

nt_types::abi_struct! {
    #[layout(size = 0x48, x86 = 0x38, no_padding)]
    /// `ios_base` (`xiosbase`).
    #[repr(C)]
    pub struct IosBase {
        pub vfptr: GuestPtr<IosVtbl> = 0 | 0,
        /// The hole after the vfptr on x86, where the class is 8-aligned.
        pub _pad_vfptr: [u8; pick(0, 4)] = 8 | 4,
        pub stdstr: Ptr = 0x08 | 8,
        pub mystate: i32 = 0x10 | 0xC,
        pub except: i32 = 0x14 | 0x10,
        pub fmtfl: i32 = 0x18 | 0x14,
        /// The hole before `_Prec`.
        pub _pad0: [u8; pick(4, 0)] = 0x1C | 0x18,
        pub prec: i64 = 0x20 | 0x18,
        pub wide: i64 = 0x28 | 0x20,
        pub arr: GuestPtr<Iosarray> = 0x30 | 0x28,
        pub calls: GuestPtr<Fnarray> = 0x38 | 0x2C,
        pub ploc: Obj<Locale> = 0x40 | 0x30,
        /// The tail to the class's size on x86.
        pub _pad_tail: [u8; pick(0, 4)] = 0x48 | 0x34,
    }
}

/// `basic_ios<E>` (`ios`; D906 for `wchar_t`): `ios_base`, then these, with
/// a fill character of the element type.
#[repr(C)]
pub struct BasicIos<E: Elem> {
    pub base: IosBase,
    pub mystrbuf: Obj<Streambuf<E>>,
    pub tiestr: Obj<Ostream<E>>,
    pub fillch: E,
}

elem_layout!(BasicIos, size = 0x60 | 0x48, { mystrbuf: 0x48 | 0x38, tiestr: 0x50 | 0x3C, fillch: 0x58 | 0x40 });

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0x10, no_padding)]
    /// `ios_base::_Iosarray` (`xiosbase`): a node of the `iword`/`pword` list.
    /// Only `_Next` is read here; `_Lo` and `_Vp` are the header's.
    #[repr(C)]
    pub struct Iosarray {
        pub next: GuestPtr<Iosarray> = 0 | 0,
        pub index: i32 = 8 | 4,
        pub lo: i32 = 0xC | 8,
        pub vp: GuestPtr<c_void> = 0x10 | 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding)]
    /// `ios_base::_Fnarray` (`xiosbase`): a node of the callback list.
    #[repr(C)]
    pub struct Fnarray {
        pub next: GuestPtr<Fnarray> = 0 | 0,
        pub index: i32 = 8 | 4,
        /// The hole before `_Pfn`.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
        pub pfn: Function<EventCallback> = 0x10 | 8,
    }
}

/// `basic_streambuf<E>` (`streambuf`). The `_IG*`/`_IP*` members point at
/// the get and put pointers and counts, which a derived class may move.
#[repr(C)]
pub struct Streambuf<E: Elem> {
    pub vfptr: GuestPtr<StreambufVtbl<E>>,
    pub gfirst: GuestPtr<E>,
    pub pfirst: GuestPtr<E>,
    pub igfirst: GuestPtr<GuestPtr<E>>,
    pub ipfirst: GuestPtr<GuestPtr<E>>,
    pub gnext: GuestPtr<E>,
    pub pnext: GuestPtr<E>,
    pub ignext: GuestPtr<GuestPtr<E>>,
    pub ipnext: GuestPtr<GuestPtr<E>>,
    pub gcount: i32,
    pub pcount: i32,
    pub igcount: GuestPtr<i32>,
    pub ipcount: GuestPtr<i32>,
    pub plocale: Obj<Locale>,
}

elem_layout!(Streambuf, size = 0x68 | 0x38, {
    vfptr: 0 | 0, gfirst: 8 | 4, pfirst: 0x10 | 8, igfirst: 0x18 | 0xC, ipfirst: 0x20 | 0x10, gnext: 0x28 | 0x14,
    pnext: 0x30 | 0x18, ignext: 0x38 | 0x1C, ipnext: 0x40 | 0x20, gcount: 0x48 | 0x24, pcount: 0x4C | 0x28,
    igcount: 0x50 | 0x2C, ipcount: 0x58 | 0x30, plocale: 0x60 | 0x34,
});

vtbl! {
    /// The one virtual function of `ios_base` and of the streams, found
    /// through their `ios_base`: the scalar deleting destructor.
    IosVtbl of IosBase {
        del(u32) -> Obj<IosBase>,
    }
}

/// `basic_streambuf<E>`'s vftable (glslang's own `basic_filebuf` and
/// `basic_stringbuf` tables agree).
#[repr(C)]
#[allow(clippy::type_complexity, reason = "each slot is written with its signature")]
pub struct StreambufVtbl<E: Elem> {
    pub del: Method<Streambuf<E>, (u32,), Obj<Streambuf<E>>>,
    pub lock: Method<Streambuf<E>, (), ()>,
    pub unlock: Method<Streambuf<E>, (), ()>,
    pub overflow: Method<Streambuf<E>, (E::Int,), E::Int>,
    pub pbackfail: Method<Streambuf<E>, (E::Int,), E::Int>,
    pub showmanyc: Method<Streambuf<E>, (), i64>,
    pub underflow: Method<Streambuf<E>, (), E::Int>,
    pub uflow: Method<Streambuf<E>, (), E::Int>,
    pub xsgetn: Method<Streambuf<E>, (GuestPtr<E>, i64), i64>,
    pub xsputn: Method<Streambuf<E>, (GuestPtr<E>, i64), i64>,
    /// `pos_type seekoff(off_type, seekdir, openmode)`, the result first.
    pub seekoff: Method<Streambuf<E>, (GuestPtr<Fpos>, i64, i32, i32), GuestPtr<Fpos>>,
    /// `pos_type seekpos(pos_type, openmode)`, the result first.
    pub seekpos: Method<Streambuf<E>, (GuestPtr<Fpos>, ByValue<Fpos>, i32), GuestPtr<Fpos>>,
    pub setbuf: Method<Streambuf<E>, (GuestPtr<E>, i64), Obj<Streambuf<E>>>,
    pub sync: Method<Streambuf<E>, (), i32>,
    pub imbue: Method<Streambuf<E>, (Obj<Locale>,), ()>,
}

impl<E: Elem> Class for Streambuf<E> {
    type Vtbl = StreambufVtbl<E>;
}

vtbl! {
    /// `_Facet_base`'s vftable, with which every facet's starts.
    FacetVtbl of Facet {
        del(u32) -> Obj<Facet>,
        incref(),
        /// The facet, to be deleted, once its last reference is gone.
        decref() -> Obj<Facet>,
    }
}

/// A `codecvt<Elem, char, _Mbstatet>`.
pub trait Converter: Derived<Base = Facet> {
    type Elem: Elem;
}

impl Converter for Codecvt {
    type Elem = u8;
}

impl Converter for CodecvtW {
    type Elem = u16;
}

/// The arguments of `codecvt::do_in` and `do_out`, from `From` to `To`:
/// `(state_type &, const From *first1, const From *last1, const From *&mid1,
/// To *first2, To *last2, To *&mid2)`.
pub type Conversion<From, To> = (
    GuestPtr<MbState>,
    GuestPtr<From>,
    GuestPtr<From>,
    GuestPtr<GuestPtr<From>>,
    GuestPtr<To>,
    GuestPtr<To>,
    GuestPtr<GuestPtr<To>>,
);

/// `codecvt`'s vftable: a facet's, `codecvt_base`'s, then its own.
#[repr(C)]
#[allow(clippy::type_complexity, reason = "each slot is written with its signature")]
pub struct CodecvtVtbl<T: Converter> {
    pub facet: FacetVtbl,
    pub always_noconv: Method<T, (), Flag>,
    pub max_length: Method<T, (), i32>,
    pub encoding: Method<T, (), i32>,
    pub do_in: Method<T, Conversion<u8, T::Elem>, i32>,
    pub do_out: Method<T, Conversion<T::Elem, u8>, i32>,
    /// `(state_type &, char *first2, char *last2, char *&mid2)`.
    pub unshift: Method<T, (GuestPtr<MbState>, GuestPtr<u8>, GuestPtr<u8>, GuestPtr<GuestPtr<u8>>), i32>,
    pub length: Method<T, (GuestPtr<MbState>, GuestPtr<u8>, GuestPtr<u8>, usize), i32>,
}

impl Class for Codecvt {
    type Vtbl = CodecvtVtbl<Codecvt>;
}

impl Class for CodecvtW {
    type Vtbl = CodecvtVtbl<CodecvtW>;
}

/// `ctype<char>`'s vftable (D881): a facet's, then each pair of `do_*`
/// overloads in Microsoft's (reversed) order, as the exported
/// `??_7?$ctype@D@std@@6B@` of Microsoft's msvcp140 14.51.36247.0 orders
/// them.
#[repr(C)]
#[allow(clippy::type_complexity, reason = "each slot is written with its signature")]
pub struct CtypeVtbl {
    pub facet: FacetVtbl,
    pub tolower_range: Method<Ctype, (GuestPtr<u8>, GuestPtr<u8>), GuestPtr<u8>>,
    pub tolower: Method<Ctype, (u8,), u8>,
    pub toupper_range: Method<Ctype, (GuestPtr<u8>, GuestPtr<u8>), GuestPtr<u8>>,
    pub toupper: Method<Ctype, (u8,), u8>,
    pub widen_range: Method<Ctype, (GuestPtr<u8>, GuestPtr<u8>, GuestPtr<u8>), GuestPtr<u8>>,
    pub widen: Method<Ctype, (u8,), u8>,
    pub narrow_range: Method<Ctype, (GuestPtr<u8>, GuestPtr<u8>, u8, GuestPtr<u8>), GuestPtr<u8>>,
    pub narrow: Method<Ctype, (u8, u8), u8>,
}

impl Class for Ctype {
    type Vtbl = CtypeVtbl;
}

/// `time_put<char>`'s vftable (D881), as Microsoft's `??_7` of the class
/// orders it.
#[repr(C)]
pub struct TimePutVtbl {
    pub facet: FacetVtbl,
    /// `do_put(ostreambuf_iterator, ios_base &, char fill, const tm *, char
    /// spec, char modifier)`, the result first.
    pub do_put: Method<TimePut, PutArgs, GuestPtr<OstreambufIter>>,
}

pub type PutArgs = (GuestPtr<OstreambufIter>, ByValue<OstreambufIter>, Obj<IosBase>, u8, GuestPtr<Tm>, u8, u8);

impl Class for TimePut {
    type Vtbl = TimePutVtbl;
}

vtbl! {
    /// An exception's vftable.
    ExceptionVtbl of Exception {
        del(u32) -> Obj<Exception>,
        what() -> GuestPtr<u8>,
    }
}

vtbl! {
    /// `error_category`'s vftable: the two `equivalent` overloads in
    /// Microsoft's (reversed) order. A class result comes first.
    CategoryVtbl of ErrorCategory {
        del(u32) -> Obj<ErrorCategory>,
        name() -> GuestPtr<u8>,
        message(GuestPtr<StdString>, i32) -> GuestPtr<StdString>,
        default_error_condition(GuestPtr<ErrorCode>, i32) -> GuestPtr<ErrorCode>,
        equivalent_code(GuestPtr<ErrorCode>, i32) -> Flag,
        equivalent_condition(i32, GuestPtr<ErrorCode>) -> Flag,
    }
}

/// `std::_Func_base<void>` (`functional`, D911): what a `std::function`
/// calls.
pub enum FuncBase {}

vtbl! {
    FuncVtbl of FuncBase {
        copy(GuestPtr<c_void>) -> Obj<FuncBase>,
        r#move(GuestPtr<c_void>) -> Obj<FuncBase>,
        do_call(),
        target_type() -> GuestPtr<c_void>,
        /// `_Delete_this(bool deallocate)`.
        delete_this(Flag),
    }
}

/// `codecvt<char, char, _Mbstatet>` (`xlocale`): a facet.
#[repr(C)]
pub struct Codecvt {
    pub facet: Facet,
}

/// `time_put<char>` (`xloctime`, D881): a facet.
#[repr(C)]
pub struct TimePut {
    pub facet: Facet,
}

nt_types::abi_struct! {
    #[layout(size = 0x98, x86 = 0x58, no_padding)]
    /// `basic_filebuf<char>` (`__msvc_filebuf.hpp`): `basic_streambuf`, then
    /// these.
    #[repr(C)]
    pub struct Filebuf {
        pub sb: Streambuf<u8> = 0 | 0,
        pub pcvt: Obj<Codecvt> = 0x68 | 0x38,
        pub mychar: u8 = 0x70 | 0x3C,
        /// `bool _Wrotesome`.
        pub wrotesome: u8 = 0x71 | 0x3D,
        /// The hole before `_State`.
        pub _pad0: [u8; 2] = 0x72 | 0x3E,
        pub state: MbState = 0x74 | 0x40,
        /// `bool _Closef`.
        pub closef: u8 = 0x7C | 0x48,
        /// The hole before `_Myfile`.
        pub _pad1: [u8; 3] = 0x7D | 0x49,
        pub myfile: GuestPtr<File> = 0x80 | 0x4C,
        pub set_eback: GuestPtr<u8> = 0x88 | 0x50,
        pub set_egptr: GuestPtr<u8> = 0x90 | 0x54,
    }
}

// The streams (`vtordisp(2)`): Rust has no virtual bases, so each is laid
// out by hand: the class's own part (its vbptr first), the vtordisp in the
// 4 bytes before the virtual base, then `basic_ios` where the class's own
// layout puts it. A derived class (a program's inlined `ofstream`) places
// the virtual base elsewhere, so code finds it through the vbptr
// ([`vbase`]) and its vtordisp through [`vtordisp`].

nt_types::abi_struct! {
    #[layout(size = 8, x86 = 4, no_padding)]
    /// `basic_ostream<char>`'s own part: its vbptr.
    #[repr(C)]
    pub struct OstreamPart {
        pub vbptr: GuestPtr<VbTable> = 0 | 0,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 0x10, no_padding)]
    /// `basic_istream<char>`'s own part: its vbptr and `_Chcount`.
    #[repr(C)]
    pub struct IstreamPart {
        pub vbptr: GuestPtr<VbTable> = 0 | 0,
        /// The hole before `_Chcount` on x86.
        pub _pad0: [u8; pick(0, 4)] = 8 | 4,
        pub chcount: i64 = 8 | 8,
    }
}

/// `basic_ostream<E>` (`__msvc_ostream.hpp`).
#[repr(C)]
pub struct Ostream<E: Elem> {
    pub part: OstreamPart,
    /// The hole before the vtordisp.
    pub _pad0: [u8; pick(4, 0)],
    pub vtordisp: i32,
    pub ios: BasicIos<E>,
}

elem_layout!(Ostream, size = 0x70 | 0x50, { part: 0 | 0, vtordisp: 0xC | 4, ios: 0x10 | 8 });

/// `basic_istream<E>` (`istream`).
#[repr(C)]
pub struct Istream<E: Elem> {
    pub part: IstreamPart,
    /// The hole before the vtordisp.
    pub _pad0: u32,
    pub vtordisp: i32,
    pub ios: BasicIos<E>,
}

elem_layout!(Istream, size = 0x78 | 0x60, { part: 0 | 0, vtordisp: 0x14 | 0x14, ios: 0x18 | 0x18 });

/// `basic_iostream<E>` (`istream`): the `basic_istream` part, the
/// `basic_ostream` part, then the shared virtual base.
#[repr(C)]
pub struct Iostream<E: Elem> {
    pub is: IstreamPart,
    pub os: OstreamPart,
    /// The hole before the vtordisp.
    pub _pad0: [u8; pick(4, 8)],
    pub vtordisp: i32,
    pub ios: BasicIos<E>,
}

elem_layout!(Iostream, size = 0x80 | 0x68, { is: 0 | 0, os: 0x10 | 0x10, vtordisp: 0x1C | 0x1C, ios: 0x20 | 0x20 });

/// A stream class: its object starts with a vbptr, through which its
/// `basic_ios`, a virtual base, is found.
pub trait Stream {
    type Elem: Elem;
    /// Where the class's own layout puts the virtual base. In an object of a
    /// derived class it is elsewhere.
    const VBASE: usize;
}

/// The vtordisp's distance before the virtual base, in every stream class.
const VTORDISP_BEFORE_VBASE: u64 = 4;

macro_rules! streams {
    ($($s:ident,)*) => {$(
        impl<E: Elem> Stream for $s<E> {
            type Elem = E;
            const VBASE: usize = offset_of!($s<E>, ios);
        }
        const _: () = {
            assert!(offset_of!($s<u8>, ios) - offset_of!($s<u8>, vtordisp) == VTORDISP_BEFORE_VBASE as usize);
            assert!(offset_of!($s<u16>, ios) == offset_of!($s<u8>, ios));
        };
    )*};
}

streams! { Ostream, Istream, Iostream, }

impl<T: Stream> Obj<T> {
    /// The stream's `basic_ios`, through its vbptr.
    pub fn ios(self) -> Obj<BasicIos<T::Elem>> {
        let vbtable = self.cast::<GuestPtr<VbTable>>().read();
        let offset = field!(vbtable, VbTable.vbase_offset).read();
        Obj::new(self.addr().wrapping_add(offset as i64 as u64))
    }

    /// Where the class's own layout puts the virtual base.
    pub fn past_vbase(self) -> PastVbase<T> {
        PastVbase(self.cast::<u8>().add(T::VBASE).cast())
    }

    /// The vftable `vt` into the virtual base, with its vtordisp: how far
    /// the base is from where the class's own layout has it.
    pub fn install(self, vt: GuestPtr<IosVtbl>) {
        let ios: Obj<IosBase> = Obj(self.ios().cast());
        field!(*ios, IosBase.vfptr).write(vt);
        ios.vtordisp().write(ios.addr().wrapping_sub(self.past_vbase().0.addr()) as i32);
    }

    /// The stream whose `ios_base` a call through the vftable gave: the
    /// vtordisp before it tells where the stream starts.
    pub fn of_ios_base(ios: Obj<IosBase>) -> Obj<T> {
        let own = ios.addr().wrapping_sub(ios.vtordisp().read() as i64 as u64);
        PastVbase(GuestPtr::new(own)).object()
    }
}

/// `this` as a stream's destructor takes it: the place where the class's own
/// layout has the virtual base, `VBASE` bytes past the object.
#[repr(transparent)]
pub struct PastVbase<T>(GuestPtr<T>);

impl<T: Stream> PastVbase<T> {
    /// The stream itself.
    pub fn object(self) -> Obj<T> {
        Obj::new(self.0.addr() - T::VBASE as u64)
    }
}

impl<T> FromSlot<u32> for PastVbase<T> {
    #[inline(always)]
    fn from_slot(slot: u32) -> PastVbase<T> {
        PastVbase(GuestPtr::new(u64::from(slot)))
    }
}

impl Obj<IosBase> {
    /// The vtordisp of a stream's `ios_base`: the 4 bytes before it, in
    /// every stream class (asserted above).
    fn vtordisp(self) -> GuestPtr<i32> {
        GuestPtr::new(self.addr().wrapping_sub(VTORDISP_BEFORE_VBASE))
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding)]
    /// A virtual base table (`docs/abi.md`): the vbptr's offset in its class
    /// (0), then the virtual base's offset from the vbptr.
    #[repr(C)]
    pub struct VbTable {
        pub vbptr_offset: i32 = 0,
        pub vbase_offset: i32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, no_padding)]
    /// `fpos<_Mbstatet>` (`iosfwd`).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Fpos {
        pub myoff: i64 = 0,
        pub fpos: i64 = 8,
        pub state: MbState = 0x10,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `locale` (`xlocale`): two empty bases ("TRANSITION, ABI"), then `_Ptr`.
    #[repr(C)]
    pub struct Locale {
        /// The empty bases' bytes; written zero.
        pub bases: Ptr = 0 | 0,
        pub ptr: Obj<Locimp> = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `locale::facet` (`xlocale`, `xfacet`).
    #[repr(C)]
    pub struct Facet {
        pub vfptr: GuestPtr<FacetVtbl> = 0 | 0,
        pub myrefs: u32 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 8, x86 = 4, no_padding)]
    /// `locale::id` (`xlocale`): the index of a facet class, 0 until its
    /// first use.
    #[repr(C)]
    pub struct LocaleId {
        pub id: Ptr = 0 | 0,
    }
}

/// `_Yarn<E>` (`xlocinfo`): the pointer, then the empty string's NUL.
#[repr(C)]
pub struct Yarn<E: Elem> {
    pub myptr: GuestPtr<E>,
    pub nul: E,
}

elem_layout!(Yarn, size = 0x10 | 8, { myptr: 0 | 0, nul: 8 | 4 });

nt_types::abi_struct! {
    #[layout(size = 0x38, x86 = 0x20, no_padding)]
    /// `locale::_Locimp` (`xlocale`): `facet`, then these.
    #[repr(C)]
    pub struct Locimp {
        pub facet: Facet = 0 | 0,
        pub facetvec: GuestPtr<Obj<Facet>> = 0x10 | 8,
        pub facetcount: Ptr = 0x18 | 0xC,
        pub catmask: i32 = 0x20 | 0x10,
        /// `bool _Xparent`.
        pub xparent: u8 = 0x24 | 0x14,
        /// The hole before `_Name`.
        pub _pad0: [u8; 3] = 0x25 | 0x15,
        pub name: Yarn<u8> = 0x28 | 0x18,
    }
}
const _: () = assert!(offset_of!(Locimp, name) + offset_of!(Yarn<u8>, nul) == pick(0x30, 0x1C));

nt_types::abi_struct! {
    #[layout(size = 4, no_padding)]
    /// `_Lockit` (`yvals.h`).
    #[repr(C)]
    pub struct Lockit {
        pub locktype: i32 = 0,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding)]
    /// `std::exception` (`vcruntime_exception.h`, D165): the vfptr, then
    /// `__std_exception_data`, which vcruntime140's `__std_exception_copy` and
    /// `__std_exception_destroy` take.
    #[repr(C)]
    pub struct Exception {
        pub vfptr: GuestPtr<ExceptionVtbl> = 0 | 0,
        pub data: StdExceptionData = 8 | 4,
    }
}
const _: () = assert!(offset_of!(Exception, data) + offset_of!(StdExceptionData, what) == pick(8, 4));

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `error_code` and `error_condition` (`system_error`): `{int _Myval;
    /// const error_category *_Mycat}`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct ErrorCode {
        pub myval: i32 = 0 | 0,
        /// The hole before `_Mycat`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub mycat: Obj<ErrorCategory> = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x28, x86 = 0x14, no_padding)]
    /// `system_error` and `ios_base::failure` (`system_error`, `xiosbase`):
    /// `exception`, then `_System_error::_Mycode`.
    #[repr(C)]
    pub struct SystemError {
        pub exception: Exception = 0 | 0,
        pub code: ErrorCode = 0x18 | 0xC,
    }
}
const _: () = assert!(offset_of!(SystemError, code) + offset_of!(ErrorCode, mycat) == pick(0x20, 0x10));

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `error_category` (`system_error`).
    #[repr(C)]
    pub struct ErrorCategory {
        pub vfptr: GuestPtr<CategoryVtbl> = 0 | 0,
        /// Generic 3, iostream 5.
        pub addr: Ptr = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x20, x86 = 0x18, no_padding)]
    /// `std::string` (`xstring`'s `_String_val`): the 16-byte buffer or the
    /// pointer (`_Bx`), the size and the capacity.
    #[repr(C)]
    pub struct StdString {
        pub bx: [u8; 16] = 0 | 0,
        pub mysize: Ptr = 0x10 | 0x10,
        pub myres: Ptr = 0x18 | 0x14,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 0x10, no_padding)]
    /// `_Smanip<streamsize>` (`iomanip`).
    #[repr(C)]
    pub struct Smanip {
        pub pfun: Function<extern "C" fn(Obj<IosBase>, i64)> = 0 | 0,
        /// The hole before `_Manarg` on x86.
        pub _pad0: [u8; pick(0, 4)] = 8 | 4,
        pub manarg: i64 = 8 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Smanip<int>` (`iomanip`).
    #[repr(C)]
    pub struct SmanipInt {
        pub pfun: Function<extern "C" fn(Obj<IosBase>, i32)> = 0 | 0,
        pub manarg: i32 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Thrd_t` (`__msvc_threads_core.hpp`).
    #[repr(C)]
    pub struct Thrd {
        pub hnd: Handle = 0 | 0,
        pub id: u32 = 8 | 4,
        /// The tail to the struct's size.
        pub _pad0: [u8; pick(4, 0)] = 0xC | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 64, x86 = 0x24, no_padding)]
    /// `_Stl_critical_section` in its `_Cs_storage` (`__msvc_threads_core.hpp`):
    /// 64 bytes, of which only the SRW lock is used.
    #[repr(C)]
    pub struct CsStorage {
        /// "TRANSITION, ABI: was the vptr".
        pub unused: Ptr = 0 | 0,
        pub srw_lock: SrwLock = 8 | 4,
        /// The rest of `_Cs_storage`.
        pub _rest: [Ptr; pick(6, 7)] = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x50, x86 = 0x30, no_padding)]
    /// `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`).
    #[repr(C)]
    pub struct Mtx {
        pub type_: i32 = 0 | 0,
        /// The hole before the storage.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub cs: CsStorage = 8 | 4,
        /// -1 when free.
        pub thread_id: u32 = 0x48 | 0x28,
        pub count: i32 = 0x4C | 0x2C,
    }
}
const _: () = assert!(offset_of!(Mtx, cs) + offset_of!(CsStorage, srw_lock) == pick(0x10, 8));

nt_types::abi_struct! {
    #[layout(size = 0x48, x86 = 0x28, no_padding)]
    /// `_Cnd_internal_imp_t` (`__msvc_threads_core.hpp`): the
    /// `_Stl_condition_variable` in its 72-byte storage, of which only the
    /// condition variable is used.
    #[repr(C)]
    pub struct Cnd {
        /// "TRANSITION, ABI: was the vptr".
        pub unused: Ptr = 0 | 0,
        pub cv: ConditionVariable = 8 | 4,
        /// The rest of the storage.
        pub _rest: [Ptr; pick(7, 8)] = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, no_padding)]
    /// `_timespec64` (`xtimec.h`): seconds and nanoseconds since 1970 UTC.
    #[repr(C)]
    pub struct Timespec64 {
        pub tv_sec: i64 = 0,
        pub tv_nsec: i32 = 8,
        /// The tail to the struct's size.
        pub _pad0: u32 = 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x68, x86 = 0x34, no_padding)]
    /// `_Locinfo` (`xlocinfo`, D796): the `_Lockit`, then the six yarns.
    /// Built by the program's inlined constructor; we read and capture
    /// into `_W_Days` and `_W_Months` only.
    #[repr(C)]
    pub struct Locinfo {
        pub lock: Lockit = 0 | 0,
        /// The hole before `_Days`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub days: Yarn<u8> = 0x8 | 4,
        pub months: Yarn<u8> = 0x18 | 0xC,
        pub w_days: Yarn<u16> = 0x28 | 0x14,
        pub w_months: Yarn<u16> = 0x38 | 0x1C,
        pub oldlocname: Yarn<u8> = 0x48 | 0x24,
        pub newlocname: Yarn<u8> = 0x58 | 0x2C,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x2C, no_padding)]
    /// `_Cvtvec` (`xlocinfo.h`, D796): what `_Mbrtowc` and its relatives
    /// need of the locale's `LC_CTYPE`.
    #[repr(C)]
    pub struct Cvtvec {
        pub page: u32 = 0,
        pub mbcurmax: u32 = 4,
        pub isclocale: i32 = 8,
        /// 256 bits, bit `c & 7` of byte `c >> 3` for a lead byte `c`.
        pub isleadbyte: [u8; 32] = 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x20, x86 = 0x10, no_padding)]
    /// `_Ctypevec` (`xlocinfo.h`, D881): what `ctype<char>` keeps of the
    /// locale's `LC_CTYPE`. A program's inlined `ctype<char>::is` reads
    /// `_Table` (offset 0x18 in the facet, checked against the accessor
    /// `ctype<char>::table` of Microsoft's msvcp140 14.51.36247.0).
    #[repr(C)]
    pub struct Ctypevec {
        pub page: u32 = 0 | 0,
        /// The hole before `_Table`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        /// `const short *`: the class of each byte, indexed 0 to 255.
        pub table: GuestPtr<u16> = 8 | 4,
        /// Nonzero when the facet owns `_Table`.
        pub delfl: i32 = 0x10 | 8,
        /// The hole before `_LocaleName`.
        pub _pad1: [u8; pick(4, 0)] = 0x14 | 0xC,
        pub localename: GuestPtr<u16> = 0x18 | 0xC,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x30, x86 = 0x18, no_padding)]
    /// `ctype<char>` (`xlocale`, D881): `facet`, then `_Ctype`.
    #[repr(C)]
    pub struct Ctype {
        pub facet: Facet = 0 | 0,
        pub ctype: Ctypevec = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `ostreambuf_iterator<char>` (`iterator`, D881): `_Failed`, then
    /// `_Strbuf`. Passed by reference to a copy and returned through the
    /// hidden pointer (16 bytes, Win64).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct OstreambufIter {
        pub failed: u8 = 0 | 0,
        /// The hole before `_Strbuf`.
        pub _pad0: [u8; pick(7, 3)] = 1 | 1,
        pub strbuf: Obj<Streambuf<u8>> = 8 | 4,
    }
}

// ------------------------------------------------------------ D906

nt_types::abi_struct! {
    #[layout(size = 0x40, x86 = 0x34, no_padding)]
    /// `codecvt<wchar_t, char, _Mbstatet>` (`xlocale`, D906): `facet`, then
    /// `_Cvt`.
    #[repr(C)]
    pub struct CodecvtW {
        pub facet: Facet = 0 | 0,
        pub cvt: Cvtvec = 0x10 | 8,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0x3C | 0x34,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `_Collvec` (`xlocinfo.h`, D906): the collation code page and the
    /// `LC_COLLATE` locale name (a `_wcsdup` copy, NULL for "C").
    #[repr(C)]
    pub struct Collvec {
        pub page: u32 = 0 | 0,
        /// The hole before `_LocaleName`.
        pub _pad0: [u8; pick(4, 0)] = 4 | 4,
        pub localename: GuestPtr<u16> = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0xB0, x86 = 0x60, no_padding)]
    /// The control block of an `exception_ptr` (D906). Programs reach it only
    /// through the functions here, so its layout is minwine's own: the
    /// references, then the copied record. A copy of the C++ object that was
    /// thrown follows the block.
    #[repr(C)]
    pub struct ExceptionBlock {
        pub count: Ptr = 0 | 0,
        /// The hole before the record.
        pub _pad0: [u8; pick(8, 12)] = 8 | 4,
        pub record: ExceptionRecord = 0x10 | 0x10,
        /// The hole before the object, which is 16-aligned.
        pub _pad1: [u8; pick(8, 0)] = 0xA8 | 0x60,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `exception_ptr` (`exception`, D906): the layout of
    /// `shared_ptr<const EXCEPTION_RECORD>`: the record, then the block
    /// that owns it.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct ExceptionPtr {
        pub ptr: GuestPtr<ExceptionRecord> = 0 | 0,
        pub rep: GuestPtr<ExceptionBlock> = 8 | 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x18, x86 = 0xC, no_padding)]
    /// `Concurrency::details::_Threadpool_chore` (`ppltaskscheduler.h`,
    /// D911): the thread-pool work object, then the callback (`void
    /// (__cdecl *)(void *)`) and its data. The order is inferred from the
    /// STL's `taskscheduler.cpp` and its constructor's member list.
    #[repr(C)]
    pub struct ThreadpoolChore {
        pub work: GuestPtr<TpWork> = 0 | 0,
        pub callback: Function<extern "C" fn(GuestPtr<c_void>)> = 8 | 4,
        pub data: GuestPtr<c_void> = 0x10 | 8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x10, x86 = 8, no_padding)]
    /// `Concurrency::task_continuation_context` (`ppltasks.h`, D911):
    /// `_ContextCallback`'s one member (the `IContextCallback` pointer or
    /// the deferred-capture marker, a union), then `_M_RunInline`.
    #[repr(C)]
    pub struct ContextCallback {
        pub context: Ptr = 0 | 0,
        pub run_inline: u8 = 8 | 4,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(7, 3)] = 9 | 5,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x40, x86 = 0x28, no_padding)]
    /// `std::function` (`functional`'s `_Func_class`, D911): seven pointers
    /// of local storage, then the `_Func_base *` implementation (null when
    /// empty; the storage's own address when the callable is stored
    /// locally). `_Small_object_num_ptrs` is 8 on x64 (`typeinfo`).
    #[repr(C)]
    pub struct StdFunction {
        pub storage: [Ptr; pick(7, 9)] = 0 | 0,
        pub impl_: Obj<FuncBase> = 0x38 | 0x24,
    }
}

nt_types::abi_struct! {
    #[layout(size = 0x20, x86 = 0x10, no_padding)]
    /// `regex_error` (`regex`, D906): `runtime_error`, then `_Err`.
    #[repr(C)]
    pub struct RegexError {
        pub exception: Exception = 0 | 0,
        pub err: i32 = 0x18 | 0xC,
        /// The tail to the class's size.
        pub _pad0: [u8; pick(4, 0)] = 0x1C | 0x10,
    }
}
