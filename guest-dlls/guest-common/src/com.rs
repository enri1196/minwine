//! COM interfaces as types (D1334). `GuestPtr<IMFMediaBuffer>` is a pointer
//! to an object with that interface, and its methods are called by name:
//! `buffer.set_current_length(len)`.
//!
//! The object can be ours or an instance of the program's own class, so an
//! interface type says only which methods the object has. All that is known of
//! its memory is that it starts with the address of its vtable. An interface
//! type is therefore not `Pod`: a `GuestPtr` to one cannot be read or written
//! through.
//!
//! [`interface!`] declares one from the SDK's method list. A `GuestPtr` to any
//! interface has [`IUnknown`]'s methods too, and `base()` gives the interface
//! that it derives from: a sample's attributes are `sample.base()`.

use nt_types::abi::{IUnknownVtbl, Point, PropertyKey};

use crate::field;
use crate::ptr::{Arg32, Arg64, FnPtr, GuestFn, GuestPtr, Pod, Signature};

mod audio;
mod automation;
mod controls;
mod document;
mod fusion;
pub mod iid;
mod mf;
mod moniker;
mod ole;
mod owned;
mod shader;
mod shell;
mod storage;
mod xaudio2;
pub use audio::*;
pub use automation::*;
pub use controls::*;
pub use document::*;
pub use fusion::*;
pub use mf::*;
pub use moniker::*;
pub use ole::*;
pub use owned::*;
pub use shader::*;
pub use shell::*;
pub use storage::*;
pub use xaudio2::*;

/// A GUID in its in-memory byte order.
pub type Guid = [u8; 16];

/// A COM interface.
pub trait Interface {
    /// Its method table: the addresses of its methods, in the SDK's order.
    type Vtbl;
}

/// An interface that derives from another one: all but [`IUnknown`].
pub trait Derived: Interface {
    type Base: Interface;
}

/// An interface whose list says what its IID is (D1480), so that
/// `QueryInterface` is asked for a type.
pub trait Identified: Interface {
    const IID: Guid;
    /// Is `iid` this interface's, or that of one it derives from? A pointer to
    /// this interface answers both.
    fn is(iid: &Guid) -> bool;
}

impl<I: Derived> GuestPtr<I> {
    /// The same object as the interface that `I` derives from.
    pub fn base(self) -> GuestPtr<I::Base> {
        self.cast()
    }
}

/// A type that a method takes as an argument. Every one is passed as it is
/// but a 64-bit integer, which takes two slots on x86 ([`Arg64`]), and a
/// function, which is passed as its address.
pub trait Arg: Copy {
    type Passed: Arg32;
    fn pass(self) -> Self::Passed;
    /// The argument again, in a method of the DLL's own (D1480).
    fn take(passed: Self::Passed) -> Self;
}

impl Arg for u32 {
    type Passed = u32;
    fn pass(self) -> u32 {
        self
    }
    fn take(passed: u32) -> u32 {
        passed
    }
}

impl Arg for i32 {
    type Passed = i32;
    fn pass(self) -> i32 {
        self
    }
    fn take(passed: i32) -> i32 {
        passed
    }
}

impl Arg for u16 {
    type Passed = u16;
    fn pass(self) -> u16 {
        self
    }
    fn take(passed: u16) -> u16 {
        passed
    }
}

/// A `SHORT` (D1491).
impl Arg for i16 {
    type Passed = i16;
    fn pass(self) -> i16 {
        self
    }
    fn take(passed: i16) -> i16 {
        passed
    }
}

/// A `SIZE_T` (D1481).
impl Arg for usize {
    type Passed = usize;
    fn pass(self) -> usize {
        self
    }
    fn take(passed: usize) -> usize {
        passed
    }
}

impl Arg for u64 {
    type Passed = Arg64;
    fn pass(self) -> Arg64 {
        Arg64(self)
    }
    fn take(passed: Arg64) -> u64 {
        passed.0
    }
}

impl Arg for i64 {
    type Passed = Arg64;
    fn pass(self) -> Arg64 {
        Arg64(self as u64)
    }
    fn take(passed: Arg64) -> i64 {
        passed.0 as i64
    }
}

impl Arg for f32 {
    type Passed = f32;
    fn pass(self) -> f32 {
        self
    }
    fn take(passed: f32) -> f32 {
        passed
    }
}

/// A `double` (D1660): on x86 it takes two slots, as the convention has it.
impl Arg for f64 {
    type Passed = f64;
    fn pass(self) -> f64 {
        self
    }
    fn take(passed: f64) -> f64 {
        passed
    }
}

/// By value: 20 bytes on the stack on x86, the address of a copy on x64, as
/// the calling conventions have it.
impl Arg for PropertyKey {
    type Passed = PropertyKey;
    fn pass(self) -> PropertyKey {
        self
    }
    fn take(passed: PropertyKey) -> PropertyKey {
        passed
    }
}

/// A `POINTL` by value (D1482): 8 bytes in one register on x64, in two places
/// on the stack on x86.
impl Arg for Point {
    type Passed = Point;
    fn pass(self) -> Point {
        self
    }
    fn take(passed: Point) -> Point {
        passed
    }
}

impl<T> Arg for GuestPtr<T> {
    type Passed = GuestPtr<T>;
    fn pass(self) -> GuestPtr<T> {
        self
    }
    fn take(passed: GuestPtr<T>) -> GuestPtr<T> {
        passed
    }
}

/// A function of the program's (D1480).
impl<F: Signature> Arg for GuestFn<F> {
    type Passed = nt_types::Ptr;
    fn pass(self) -> nt_types::Ptr {
        nt_types::narrow(self.addr())
    }
    fn take(passed: nt_types::Ptr) -> GuestFn<F> {
        GuestFn::new(nt_types::wide(passed))
    }
}

/// A function of the program's, or NULL (D1482).
impl<F: Signature> Arg for FnPtr<F> {
    type Passed = FnPtr<F>;
    fn pass(self) -> FnPtr<F> {
        self
    }
    fn take(passed: FnPtr<F>) -> FnPtr<F> {
        passed
    }
}

/// `IUnknown` (`unknwn.h`).
#[repr(C)]
pub struct IUnknown {
    vtbl: GuestPtr<IUnknownVtbl>,
}

impl Interface for IUnknown {
    type Vtbl = IUnknownVtbl;
}

impl Identified for IUnknown {
    const IID: Guid = iid::IID_IUNKNOWN;
    fn is(iid: &Guid) -> bool {
        *iid == Self::IID
    }
}

type CountRef = extern "system" fn(GuestPtr<IUnknown>) -> u32;

/// `IUnknown`'s methods, which every interface starts with.
impl<I: Interface> GuestPtr<I> {
    fn unknown_vtbl(self) -> GuestPtr<IUnknownVtbl> {
        field!(self.cast::<IUnknown>(), IUnknown.vtbl).read()
    }

    /// `HRESULT QueryInterface(REFIID riid, void **ppvObject)`. `T` is the
    /// interface that `iid` names.
    pub fn query_interface<T>(self, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<T>>) -> u32 {
        type Query<T> = extern "system" fn(GuestPtr<IUnknown>, GuestPtr<Guid>, GuestPtr<GuestPtr<T>>) -> u32;
        let f = field!(self.unknown_vtbl(), IUnknownVtbl.query_interface).read();
        GuestFn::<Query<T>>::new(nt_types::wide(f)).call((self.cast(), iid, out))
    }

    /// `ULONG AddRef()`; nothing for NULL.
    pub fn add_ref(self) {
        if !self.is_null() {
            let f = field!(self.unknown_vtbl(), IUnknownVtbl.add_ref).read();
            GuestFn::<CountRef>::new(nt_types::wide(f)).call((self.cast(),));
        }
    }

    /// `ULONG Release()`; nothing for NULL.
    pub fn release(self) {
        if !self.is_null() {
            let f = field!(self.unknown_vtbl(), IUnknownVtbl.release).read();
            GuestFn::<CountRef>::new(nt_types::wide(f)).call((self.cast(),));
        }
    }
}

const S_OK: u32 = 0;
const E_FAIL: u32 = 0x8000_4005;

/// A constant GUID, for a method that only reads it.
pub fn guid_at(g: &'static Guid) -> GuestPtr<Guid> {
    GuestPtr::new(g.as_ptr() as u64)
}

/// `o` when the call that gave it answered `h`, a success, and gave one.
pub fn given<T>(h: u32, o: GuestPtr<T>) -> Result<GuestPtr<T>, u32> {
    if h != S_OK {
        Err(h)
    } else if o.is_null() {
        Err(E_FAIL)
    } else {
        Ok(o)
    }
}

/// Declares COM interfaces from the SDK's method lists:
///
/// ```ignore
/// interface! {
///     /// `IMFMediaBuffer` (`mfobjects.h`).
///     IMFMediaBuffer(IMFMediaBufferVtbl): IUnknown {
///         3 => lock(data: GuestPtr<GuestPtr<u8>>, max: GuestPtr<u32>, current: GuestPtr<u32>);
///         4 => unlock();
///     }
/// }
/// ```
///
/// Each line is a method, in the SDK's order, after those of the base
/// interface. Its number is its place in the vtable, which a compile-time
/// assertion checks against where the list puts it, so neither can be wrong
/// alone. A method returns an `HRESULT`, or what `-> type` says after its
/// arguments.
///
/// A method that no DLL calls can be listed by its name alone, which keeps
/// its place; it cannot be called until its arguments are written.
///
/// `IStream(IStreamVtbl): ISequentialStream = IID_ISTREAM { … }` names the IID
/// too, which makes the interface [`Identified`]. The vtable structure has a
/// function by each method's name that takes a function of the method's type
/// and no other: [`implement!`](crate::implement) fills a DLL's own vtable
/// through them.
///
/// A list without a base interface is of a class that only looks like one
/// (`IXAudio2VoiceCallback`): its table starts with its own methods, and a
/// `GuestPtr` to it has none of `IUnknown`'s.
macro_rules! interface {
    ($(
        $(#[$doc:meta])*
        $name:ident($vtbl:ident) $(: $base:ident $(= $iid:path)? )? {
            $( $slot:literal => $method:ident $( ( $($arg:ident: $ty:ty),* $(,)? ) $( -> $ret:ty )? )? ; )*
        }
    )*) => { $(
        $(#[$doc])*
        #[repr(C)]
        pub struct $name {
            vtbl: $crate::ptr::GuestPtr<$vtbl>,
        }

        #[doc = concat!("[`", stringify!($name), "`]'s method table.")]
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct $vtbl {
            $( pub base: <$base as $crate::com::Interface>::Vtbl, )?
            $( pub $method: nt_types::Ptr, )*
        }

        $( const _: () = assert!(
            core::mem::offset_of!($vtbl, $method) == $slot * size_of::<nt_types::Ptr>(),
            concat!(stringify!($name), "::", stringify!($method), " is not at the place its number says"),
        ); )*

        $(
            impl $crate::com::Interface for $name {
                type Vtbl = $vtbl;
            }

            impl $crate::com::Derived for $name {
                type Base = $base;
            }

            $( impl $crate::com::Identified for $name {
                const IID: $crate::com::Guid = $iid;
                fn is(iid: &$crate::com::Guid) -> bool {
                    *iid == $iid || <$base as $crate::com::Identified>::is(iid)
                }
            } )?
        )?

        impl $vtbl {
            $( $(
                #[doc = concat!("`f` as `", stringify!($name), "`'s method ", stringify!($slot), ".")]
                pub const fn $method(
                    f: extern "system" fn(
                        $crate::ptr::GuestPtr<$name> $(, <$ty as $crate::com::Arg>::Passed)*
                    ) -> $crate::com::returned!($( $ret )?),
                ) -> *const () {
                    f as *const ()
                }
            )? )*
        }

        impl $crate::ptr::GuestPtr<$name> {
            $( $(
                #[doc = concat!("`", stringify!($name), "`'s method ", stringify!($slot), ".")]
                #[allow(clippy::too_many_arguments)]
                pub fn $method(self $(, $arg: $ty)*) -> $crate::com::returned!($( $ret )?) {
                    type Method = extern "system" fn(
                        $crate::ptr::GuestPtr<$name> $(, <$ty as $crate::com::Arg>::Passed)*
                    ) -> $crate::com::returned!($( $ret )?);
                    let vtbl = $crate::field!(self, $name.vtbl).read();
                    let f = $crate::field!(vtbl, $vtbl.$method).read();
                    $crate::ptr::GuestFn::<Method>::new(nt_types::wide(f))
                        .call((self, $( $crate::com::Arg::pass($arg), )*))
                }
            )? )*
        }
    )* };
}
use interface;

/// An `IEnumXXX`: what it gives, one after the other (D1482).
pub trait Enumerator: Identified {
    /// What a caller's array has for each: a structure, or a pointer. What it
    /// points to is the caller's.
    type Element: Pod + Default;

    /// `Next`, for a caller that knows no more of the interface than this.
    fn next_elements(p: GuestPtr<Self>, n: u32, out: GuestPtr<Self::Element>, given: GuestPtr<u32>) -> u32
    where
        Self: Sized;
}

impl<E: Enumerator> GuestPtr<E> {
    /// The next element; `None` at the end. An enumerator that says nothing of
    /// how many it gave has given the one that it answers `S_OK` for.
    pub fn next_one(self) -> Result<Option<E::Element>, u32> {
        let (mut element, mut given) = (E::Element::default(), 1);
        match E::next_elements(self, 1, GuestPtr::of(&mut element), GuestPtr::of(&mut given)) {
            S_OK if given != 0 => Ok(Some(element)),
            hr if hr & 0x8000_0000 != 0 => Err(hr),
            _ => Ok(None),
        }
    }
}

/// `enumerators! { IEnumXXX(IEnumXXXVtbl) of Element = IID; … }`: the
/// `IEnumXXX`s of a header, which have the same four methods (D1482).
macro_rules! enumerators {
    ($( $(#[$doc:meta])* $name:ident($vtbl:ident) of $element:ty = $iid:path; )*) => { $(
        $crate::com::interface! {
            $(#[$doc])*
            $name($vtbl): IUnknown = $iid {
                3 => next(
                    n: u32, out: $crate::ptr::GuestPtr<$element>, given: $crate::ptr::GuestPtr<u32>,
                );
                4 => skip(n: u32);
                5 => reset();
                6 => clone(out: $crate::ptr::GuestPtr<$crate::ptr::GuestPtr<$name>>);
            }
        }

        impl $crate::com::Enumerator for $name {
            type Element = $element;

            fn next_elements(
                p: $crate::ptr::GuestPtr<$name>, n: u32, out: $crate::ptr::GuestPtr<$element>,
                given: $crate::ptr::GuestPtr<u32>,
            ) -> u32 {
                p.next(n, out, given)
            }
        }
    )* };
}
use enumerators;

/// What a method of [`interface!`] returns: an `HRESULT` when its list says
/// nothing.
macro_rules! returned {
    () => {
        u32
    };
    ($ret:ty) => {
        $ret
    };
}
use returned;
