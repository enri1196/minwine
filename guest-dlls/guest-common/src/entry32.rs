//! The 32-bit entries that guest-build writes for a C++ DLL (D1175) take an
//! argument as its register or stack slot holds it, and the DLL's functions
//! take what it means (D1349): `arg` makes the one of the other, and `ret`
//! turns the result back. A class passed by value arrives as the address of
//! the copy on the stack.

use crate::handle::Handle;
use crate::ptr::GuestPtr;

/// A type that a function has an argument of, made of a slot of type `R`.
pub trait FromSlot<R> {
    fn from_slot(slot: R) -> Self;
}

/// A type that a function returns, as a result of type `R`.
pub trait IntoSlot<R> {
    fn into_slot(self) -> R;
}

/// The argument that `slot` holds.
#[inline(always)]
pub fn arg<R, T: FromSlot<R>>(slot: R) -> T {
    T::from_slot(slot)
}

/// The result `v`, as the caller reads it.
#[inline(always)]
pub fn ret<R, T: IntoSlot<R>>(v: T) -> R {
    v.into_slot()
}

macro_rules! same {
    ($($t:ty),*) => {$(
        impl FromSlot<$t> for $t {
            #[inline(always)]
            fn from_slot(slot: $t) -> $t {
                slot
            }
        }

        impl IntoSlot<$t> for $t {
            #[inline(always)]
            fn into_slot(self) -> $t {
                self
            }
        }
    )*};
}

same!(u8, u16, i16, i32, u32, i64, f32, f64);

/// `size_t`.
impl FromSlot<u32> for usize {
    #[inline(always)]
    fn from_slot(slot: u32) -> usize {
        slot as usize
    }
}

impl IntoSlot<u32> for usize {
    #[inline(always)]
    fn into_slot(self) -> u32 {
        self as u32
    }
}

/// `unsigned long long`: the lists write it as `long`.
impl FromSlot<i64> for u64 {
    #[inline(always)]
    fn from_slot(slot: i64) -> u64 {
        slot as u64
    }
}

impl IntoSlot<i64> for u64 {
    #[inline(always)]
    fn into_slot(self) -> i64 {
        self as i64
    }
}

/// `unsigned long`, where a list writes `int`, and the reverse.
impl FromSlot<i32> for u32 {
    #[inline(always)]
    fn from_slot(slot: i32) -> u32 {
        slot as u32
    }
}

impl FromSlot<u32> for i32 {
    #[inline(always)]
    fn from_slot(slot: u32) -> i32 {
        slot as i32
    }
}

/// `unsigned short`, where a list writes `short`.
impl FromSlot<i16> for u16 {
    #[inline(always)]
    fn from_slot(slot: i16) -> u16 {
        slot as u16
    }
}

/// C++'s `bool`.
impl IntoSlot<u8> for bool {
    #[inline(always)]
    fn into_slot(self) -> u8 {
        u8::from(self)
    }
}

impl<T> FromSlot<u32> for GuestPtr<T> {
    #[inline(always)]
    fn from_slot(slot: u32) -> GuestPtr<T> {
        GuestPtr::new(u64::from(slot))
    }
}

impl<T> IntoSlot<u32> for GuestPtr<T> {
    #[inline(always)]
    fn into_slot(self) -> u32 {
        self.addr() as u32
    }
}

impl IntoSlot<u32> for Handle {
    #[inline(always)]
    fn into_slot(self) -> u32 {
        self.wide() as u32
    }
}
