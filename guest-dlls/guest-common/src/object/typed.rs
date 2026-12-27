//! A DLL's own COM objects by the interfaces of [`com`](crate::com) (D1480):
//! [`implement!`](crate::implement) writes the methods of one interface, whose
//! types are the ones a caller of the interface sees, and
//! [`class!`](crate::class) lists the interfaces of an object. The object's
//! block, its count and the rules are those of [`object`](super).

use core::mem;

use nt_types::Ptr;

use super::{Class, HEAD, Object, Shared, inner_vtable, refs_of};
use crate::com::{Com, IUnknown, Interface};
use crate::ptr::GuestPtr;

/// A [`Class`] with the methods of `I`: [`implement!`](crate::implement)
/// writes it. Every class has [`IUnknown`]'s, which do not delegate to the
/// object that aggregates it.
pub trait Table<I: Interface>: Class {
    /// The vtable's address.
    fn vtable() -> Ptr;
}

impl<T: Class> Table<IUnknown> for T {
    fn vtable() -> Ptr {
        inner_vtable::<T>()
    }
}

/// A [`Class`] whose objects have the interface `I`: [`class!`](crate::class)
/// writes it.
pub trait Implements<I: Interface>: Table<I> {
    /// Where its vtable pointer is among the object's.
    const PLACE: usize;
}

impl<T: Class> Object<T> {
    /// The object as an `I`, without a new reference.
    pub fn as_ptr<I: Interface>(&self) -> GuestPtr<I>
    where
        T: Implements<I>,
    {
        GuestPtr::new(self.head(T::PLACE))
    }

    /// The object as an `I`, with a reference.
    pub fn as_com<I: Interface>(&self) -> Com<I>
    where
        T: Implements<I>,
    {
        Com::of(self.as_ptr()).expect("an object's address")
    }
}

impl<T: Class> Shared<T> {
    /// The object as an `I`, which takes the reference over. For an interface
    /// that delegates to an outer object, it is a reference to that one.
    pub fn into_com<I: Interface>(self) -> Com<I>
    where
        T: Implements<I>,
    {
        if T::PLACE != 0 && self.outer() != 0 {
            return self.as_com();
        }
        let p = self.as_ptr();
        mem::forget(self);
        Com::from_raw(p).expect("an object's address")
    }

    /// The object of this class that `p` is a pointer to, with a reference of
    /// its own; `None` for another implementation of `I`, and for NULL.
    pub fn of_ptr<I: Interface>(p: GuestPtr<I>) -> Option<Shared<T>>
    where
        T: Implements<I>,
    {
        let own = !p.is_null() && p.cast::<Ptr>().read() == <T as Table<I>>::vtable();
        own.then(|| Shared::called(p))
    }

    /// The object whose method was called with `this`, with a reference of its
    /// own, so that it outlives what the program does in a callback.
    pub fn called<I: Interface>(this: GuestPtr<I>) -> Shared<T>
    where
        T: Implements<I>,
    {
        let own = Shared::<T>::uncounted(this);
        GuestPtr::<u32>::new(refs_of::<T>(own.addr)).fetch_add(1);
        mem::ManuallyDrop::into_inner(own)
    }

    /// The object whose method was called with `this`, by the caller's
    /// reference: see [`implement!`](crate::implement) for when that is enough.
    pub fn uncounted<I: Interface>(this: GuestPtr<I>) -> mem::ManuallyDrop<Shared<T>>
    where
        T: Implements<I>,
    {
        let addr = this.addr() - HEAD * T::PLACE as u64;
        mem::ManuallyDrop::new(Shared { addr, _class: core::marker::PhantomData })
    }
}

/// The untyped owner of a reference, for the code that still has it.
impl<I: Interface> From<Com<I>> for super::Com {
    fn from(c: Com<I>) -> super::Com {
        super::Com::from_raw(c.into_raw().addr()).expect("an object's address")
    }
}

/// The methods of one interface of a [`Class`]:
///
/// ```ignore
/// implement! {
///     /// The memory stream's `IStream`.
///     IStream for Stream {
///         ISequentialStream {
///             fn read_bytes(s, data: GuestPtr<u8>, len: u32, read: GuestPtr<u32>) { ...; OK }
///             fn write_bytes(s, ...) { ... }
///         }
///         IStream {
///             fn seek(s, distance: i64, origin: u32, position: GuestPtr<u64>) { ... }
///             ...
///         }
///     }
/// }
/// ```
///
/// The groups are the interfaces it derives from, in order, and itself; an
/// interface that derives from `IUnknown` alone needs no group. Each method is
/// `s` (the [`Object`], which it holds a reference to while it runs, as it does
/// to the object that aggregates it: [`Called`](super::Called)) and its
/// arguments. The body is an [`Answer`](super::Answer), or a value of the type
/// that is written after the arguments.
///
/// `fn read_bytes(s: Uncounted, …)` takes no reference (D1481): it is faster,
/// and a crash on a bad pointer that the program catches does not keep the
/// object for ever. Then only the caller's reference keeps the object, so the
/// rule is that the body reaches no code of the program's: no call of an
/// interface or a callback, no `Release` of a program's object, no [`Com`] that
/// drops. Reading and writing the program's memory is no such code.
///
/// What does not compile: a method that the interface does not have, one that
/// is missing or out of its place, an argument or a result of another type,
/// and a group that the next one does not derive from.
#[macro_export]
macro_rules! implement {
    ($(#[$m:meta])* $iface:ident for $class:ident {
        $( $(#[$fm:meta])* fn $f:ident($s:ident $(: $hold:ident)? $(, $a:ident: $t:ty)* $(,)?) $(-> $ret:ty)? $body:block )*
    }) => {
        $crate::implement! {
            $(#[$m])* $iface for $class {
                $iface { $( $(#[$fm])* fn $f($s $(: $hold)? $(, $a: $t)*) $(-> $ret)? $body )* }
            }
        }
    };
    ($(#[$m:meta])* $iface:ident for $class:ident { $( $part:ident {
        $( $(#[$fm:meta])* fn $f:ident($s:ident $(: $hold:ident)? $(, $a:ident: $t:ty)* $(,)?) $(-> $ret:ty)? $body:block )*
    } )+ }) => {
        $(#[$m])*
        impl $crate::object::Table<$iface> for $class {
            fn vtable() -> $crate::nt_types::Ptr {
                $( $(
                    $(#[$fm])*
                    #[allow(clippy::too_many_arguments)]
                    extern "system" fn $f(
                        this: $crate::ptr::GuestPtr<$part> $(, $a: <$t as $crate::com::Arg>::Passed)*
                    ) -> $crate::implement!(@returns $($ret)?) {
                        let own = $crate::implement!(@own [$($hold)?] $class $iface this);
                        #[allow(unused_variables)]
                        let $s: &$crate::object::Object<$class> = &own;
                        $( let $a = <$t as $crate::com::Arg>::take($a); )*
                        $crate::implement!(@body [$($ret)?] $body)
                    }
                )* )+
                const PLACE: usize = <$class as $crate::object::Implements<$iface>>::PLACE;
                static VT: $crate::ptr::VTable<{ 3 $( $(+ $crate::implement!(@one $f))* )+ }> = $crate::ptr::VTable([
                    $crate::object::query_interface::<$class, PLACE> as *const (),
                    $crate::object::add_reference::<$class, PLACE> as *const (),
                    $crate::object::release_reference::<$class, PLACE> as *const (),
                    $( $( <<$part as $crate::com::Interface>::Vtbl>::$f($f), )* )+
                ]);
                VT.addr()
            }
        }
        const _: () = {
            let word = ::core::mem::size_of::<$crate::nt_types::Ptr>();
            let mut n = 3;
            $( $(
                assert!(
                    ::core::mem::offset_of!(<$part as $crate::com::Interface>::Vtbl, $f) == n * word,
                    concat!(stringify!($f), " is not the next method of ", stringify!($iface)),
                );
                n += 1;
            )* )+
            assert!(
                ::core::mem::size_of::<<$iface as $crate::com::Interface>::Vtbl>() == n * word,
                concat!(stringify!($iface), " has more methods"),
            );
        };
        $crate::implement!(@derives $iface: $($part)+);
    };
    (@own [] $class:ident $iface:ident $this:ident) => {
        $crate::object::Called::of($crate::object::Shared::<$class>::called::<$iface>($this.cast()))
    };
    (@own [Uncounted] $class:ident $iface:ident $this:ident) => {
        $crate::object::Shared::<$class>::uncounted::<$iface>($this.cast())
    };
    // Each group's interface is the one that the next derives from; the last
    // is the interface itself.
    (@derives $iface:ident: $last:ident) => {
        const _: ::core::marker::PhantomData<$iface> = ::core::marker::PhantomData::<$last>;
    };
    (@derives $iface:ident: $base:ident $next:ident $($rest:ident)*) => {
        const _: ::core::marker::PhantomData<$base> =
            ::core::marker::PhantomData::<<$next as $crate::com::Derived>::Base>;
        $crate::implement!(@derives $iface: $next $($rest)*);
    };
    (@returns) => { u32 };
    (@returns $ret:ty) => { $ret };
    (@body [] $body:block) => {{
        #[allow(clippy::redundant_closure_call)]
        $crate::object::code((|| -> $crate::object::Answer { $body })())
    }};
    (@body [$ret:ty] $body:block) => {{
        #[allow(clippy::redundant_closure_call)]
        (|| -> $ret { $body })()
    }};
    (@one $f:ident) => { 1 };
}

/// The interfaces of a [`Class`], each with the vtable that
/// [`implement!`](crate::implement) wrote for it, and its heap:
///
/// ```ignore
/// class! { Stream in ProcessHeap { IStream } }
/// ```
///
/// `QueryInterface` answers for them and for those they derive from, the
/// first one that fits. `IUnknown` in the first place is the object's own,
/// for a class without another interface and for one that is aggregated; such
/// a class writes `outer` after the list. `part` and `end` go there too.
#[macro_export]
macro_rules! class {
    ($class:ident in $heap:ident { $($iface:ident),+ $(,)? } $($more:tt)*) => {
        impl $crate::object::Class for $class {
            type Heads = [$crate::nt_types::Ptr; { 0 $(+ $crate::class!(@one $iface))+ }];
            type Heap = $heap;
            fn heads() -> Self::Heads {
                [$( <$class as $crate::object::Table<$iface>>::vtable() ),+]
            }
            fn find(&self, iid: &$crate::com::Guid) -> Option<usize> {
                $( if <$iface as $crate::com::Identified>::is(iid) {
                    return Some(<$class as $crate::object::Implements<$iface>>::PLACE);
                } )+
                None
            }
            $($more)*
        }
        $crate::class!(@places $class [] $($iface)+);
    };
    (@places $class:ident [$($before:ident)*]) => {};
    (@places $class:ident [$($before:ident)*] $iface:ident $($rest:ident)*) => {
        impl $crate::object::Implements<$iface> for $class {
            const PLACE: usize = 0 $(+ $crate::class!(@one $before))*;
        }
        $crate::class!(@places $class [$($before)* $iface] $($rest)*);
    };
    (@one $i:ident) => { 1 };
}
