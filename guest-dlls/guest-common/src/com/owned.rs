//! [`Com`]: a counted reference that a DLL owns, with the interface in its
//! type (D1480).

use core::fmt;
use core::marker::PhantomData;
use core::num::NonZero;

use nt_types::Ptr;

use super::{Derived, Guid, IUnknown, Identified, Interface};
use crate::ptr::GuestPtr;

const E_NOINTERFACE: u32 = 0x8000_4002;
const E_POINTER: u32 = 0x8000_4003;

/// One reference to an object, through its interface `I`: `Release` when it
/// drops, `AddRef` when it is cloned. It is never NULL, so an
/// `Option<Com<I>>` is as large as the pointer.
///
/// `ptr()` gives the pointer whose methods are called:
/// `filter.ptr().retry_rejected_call(..)`. There is no `Deref` to it: then
/// `filter.release()` would compile, and give the reference back twice.
///
/// `Release` runs the program's code, so a `Com` never drops while a lock of
/// the DLL's is held.
#[repr(transparent)]
pub struct Com<I: Interface> {
    ptr: NonZero<Ptr>,
    interface: PhantomData<fn() -> I>,
}

impl<I: Interface> Com<I> {
    /// Take over the reference that `p` holds; `None` for NULL.
    #[must_use = "the reference is given back when it drops"]
    pub fn from_raw(p: GuestPtr<I>) -> Option<Com<I>> {
        NonZero::new(p.arg()).map(|ptr| Com { ptr, interface: PhantomData })
    }

    /// One more reference to the caller's `p`; `None` for NULL.
    #[must_use = "the reference is given back when it drops"]
    pub fn of(p: GuestPtr<I>) -> Option<Com<I>> {
        let c = Com::from_raw(p)?;
        p.add_ref();
        Some(c)
    }

    /// The interface pointer, which this reference keeps good.
    pub fn ptr(&self) -> GuestPtr<I> {
        GuestPtr::new(nt_types::wide(self.ptr.get()))
    }

    /// Hand the reference to someone else.
    #[must_use = "nobody else gives the reference back"]
    pub fn into_raw(self) -> GuestPtr<I> {
        let p = self.ptr();
        core::mem::forget(self);
        p
    }

    /// Give the reference to the program, in its out-parameter.
    pub fn give(self, out: GuestPtr<GuestPtr<I>>) {
        out.write(self.into_raw());
    }

    /// The same reference, through the interface that `I` derives from.
    pub fn into_base(self) -> Com<I::Base>
    where
        I: Derived,
    {
        let ptr = self.ptr;
        core::mem::forget(self);
        Com { ptr, interface: PhantomData }
    }

    /// The object's interface `J`.
    pub fn query<J: Identified>(&self) -> Result<Com<J>, u32> {
        self.ptr().query()
    }
}

impl<I: Interface> Clone for Com<I> {
    fn clone(&self) -> Com<I> {
        self.ptr().add_ref();
        Com { ptr: self.ptr, interface: PhantomData }
    }
}

impl<I: Interface> Drop for Com<I> {
    fn drop(&mut self) {
        self.ptr().release();
    }
}

impl<I: Interface> fmt::Debug for Com<I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Com({:#x})", self.ptr)
    }
}

impl<I: Interface> GuestPtr<I> {
    /// The pointer, unless it is NULL.
    pub fn non_null(self) -> Option<GuestPtr<I>> {
        (!self.is_null()).then_some(self)
    }

    /// `QueryInterface` for the interface `J`.
    pub fn query<J: Identified>(self) -> Result<Com<J>, u32> {
        ask(self, J::IID)
    }

    /// `QueryInterface` for an IID that the program gave. All that is known of
    /// the answer is that it is an interface.
    pub fn query_as(self, iid: &Guid) -> Result<Com<IUnknown>, u32> {
        ask(self, *iid)
    }

    /// COM's identity rule: is this the object that `other` is a pointer to?
    pub fn is_same_object<J: Interface>(self, other: GuestPtr<J>) -> bool {
        self.addr() == other.addr()
            || match (self.query::<IUnknown>(), other.query::<IUnknown>()) {
                (Ok(a), Ok(b)) => a.ptr() == b.ptr(),
                _ => false,
            }
    }
}

fn ask<I: Interface, J: Interface>(p: GuestPtr<I>, mut iid: Guid) -> Result<Com<J>, u32> {
    let mut out = GuestPtr::<J>::null();
    let hr = p.query_interface(GuestPtr::of(&mut iid), GuestPtr::of(&mut out));
    if failed(hr) { Err(hr) } else { Com::from_raw(out).ok_or(E_NOINTERFACE) }
}

/// What a method or a function gives in its last argument:
/// `received(|out| stream.ptr().clone(out))`. A failure gives nothing, whatever
/// it left there: that is COM's rule for out-parameters.
pub fn received<I: Interface>(f: impl FnOnce(GuestPtr<GuestPtr<I>>) -> u32) -> Result<Com<I>, u32> {
    let mut out = GuestPtr::null();
    let hr = f(GuestPtr::of(&mut out));
    if failed(hr) { Err(hr) } else { Com::from_raw(out).ok_or(E_POINTER) }
}

const fn failed(hr: u32) -> bool {
    hr & 0x8000_0000 != 0
}
