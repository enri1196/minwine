//! The calls to the host, which holds the windows, the classes and the queues
//! (D233): an operation of `nt_types::window` with typed arguments, and its typed
//! answer (D1499).

use nt_types::window::{self as op, WindowCall, WindowResult};
use nt_types::{NtStatus, RawCall, Sysno, wide_s};

use crate::handle::*;
use crate::message::{Charset, LParam, LResult, WParam};
use crate::ptr::{self, FnPtr, GuestPtr};

pub(crate) use guest_common::win32::Win32;

/// The errors of `WinError.h` that windows, menus and hooks have, beside those
/// of [`Win32`].
pub(crate) mod error {
    use super::Win32;

    pub(crate) const NOACCESS: Win32 = Win32(998);
    pub(crate) const INVALID_WINDOW_HANDLE: Win32 = Win32(1400);
    pub(crate) const INVALID_CURSOR_HANDLE: Win32 = Win32(1402);
    pub(crate) const INVALID_INDEX: Win32 = Win32(1413);
    pub(crate) const INVALID_ICON_HANDLE: Win32 = Win32(1414);
    pub(crate) const INVALID_HOOK_FILTER: Win32 = Win32(1426);
    pub(crate) const INVALID_FILTER_PROC: Win32 = Win32(1427);
    pub(crate) const HOOK_NEEDS_HMOD: Win32 = Win32(1428);
    pub(crate) const CONTROL_ID_NOT_FOUND: Win32 = Win32(1421);
    pub(crate) const INVALID_THREAD_ID: Win32 = Win32(1444);
    pub(crate) const HOOK_NOT_INSTALLED: Win32 = Win32(1431);
}

/// Make `e` the thread's last error.
pub(crate) fn set_last(e: Win32) {
    ptr::set_last_error(e.0);
}

/// The thread's last error.
pub(crate) fn last() -> Win32 {
    Win32(ptr::last_error())
}

/// Fail with `e`: the last error, and the answer that stands for a failure.
pub(crate) fn fail<T: Answer>(e: Win32) -> T {
    set_last(e);
    T::from_slot(0)
}

/// `f`, after which the last error is what it was before.
pub(crate) fn unnoticed<R>(f: impl FnOnce() -> R) -> R {
    let error = last();
    let r = f();
    set_last(error);
    r
}

/// An argument of a host call, in the 64 bits of its slot.
pub(crate) trait Slot: Copy {
    fn slot(self) -> u64;
}

/// What a host call answers, from the 64 bits of its value.
pub(crate) trait Answer {
    fn from_slot(v: u64) -> Self;
}

macro_rules! slots {
    ($($t:ty: |$a:ident| $to:expr, |$v:ident| $from:expr;)*) => { $(
        impl Slot for $t {
            fn slot(self) -> u64 {
                let $a = self;
                $to
            }
        }
        impl Answer for $t {
            fn from_slot($v: u64) -> $t {
                $from
            }
        }
    )* };
}
slots! {
    u64: |a| a, |v| v;
    u32: |a| u64::from(a), |v| v as u32;
    i32: |a| i64::from(a) as u64, |v| v as i32;
    u16: |a| u64::from(a), |v| v as u16;
    bool: |a| u64::from(a), |v| v != 0;
    Hwnd: |a| a.wide(), |v| Hwnd::from_wide(v);
    HModule: |a| a.wide(), |v| HModule::from_wide(v);
    WParam: |a| a.wide(), |v| WParam::number(v);
    LParam: |a| a.wide(), |v| LParam::number(v);
    LResult: |a| a.wide(), |v| LResult::number(v);
    Handle: |a| a.wide(), |v| Handle::from_wide(v);
    // The handles of the window and drawing objects widen with their sign (D1127).
    HDc: |a| wide_s(a.raw()), |v| HDc::from_wide(v);
    HRgn: |a| wide_s(a.raw()), |v| HRgn::from_wide(v);
    HBrush: |a| wide_s(a.raw()), |v| HBrush::from_wide(v);
    HMenu: |a| wide_s(a.raw()), |v| HMenu::from_wide(v);
    HGdiObj: |a| wide_s(a.raw()), |v| HGdiObj::from_wide(v);
    HHook: |a| wide_s(a.raw()), |v| HHook::from_wide(v);
    HProp: |a| wide_s(a.raw()), |v| HProp::from_wide(v);
    DpiContext: |a| a.wide(), |v| DpiContext::from_wide(v);
}

/// Is the text of the call ANSI?
impl Slot for Charset {
    fn slot(self) -> u64 {
        u64::from(self == Charset::Ansi)
    }
}

impl<T> Slot for GuestPtr<T> {
    fn slot(self) -> u64 {
        self.addr()
    }
}

impl<T> Answer for GuestPtr<T> {
    fn from_slot(v: u64) -> GuestPtr<T> {
        GuestPtr::new(v)
    }
}

impl<F> Slot for FnPtr<F> {
    fn slot(self) -> u64 {
        self.addr()
    }
}

impl<F> Answer for FnPtr<F> {
    fn from_slot(v: u64) -> FnPtr<F> {
        FnPtr::new(v)
    }
}

/// The arguments of a host call: a tuple of [`Slot`]s.
pub(crate) trait Slots {
    /// Store them; how many there are.
    fn put(self, args: &mut [u64; 12]) -> usize;
}

macro_rules! tuples {
    ($($n:literal: $($t:ident $a:ident $i:literal),*;)*) => { $(
        impl<$($t: Slot),*> Slots for ($($t,)*) {
            #[inline(always)]
            #[allow(unused_variables)]
            fn put(self, args: &mut [u64; 12]) -> usize {
                let ($($a,)*) = self;
                $(args[$i] = $a.slot();)*
                $n
            }
        }
    )* };
}
tuples! {
    0: ;
    1: A a 0;
    2: A a 0, B b 1;
    3: A a 0, B b 1, C c 2;
    4: A a 0, B b 1, C c 2, D d 3;
    5: A a 0, B b 1, C c 2, D d 3, E e 4;
    6: A a 0, B b 1, C c 2, D d 3, E e 4, F f 5;
    7: A a 0, B b 1, C c 2, D d 3, E e 4, F f 5, G g 6;
    8: A a 0, B b 1, C c 2, D d 3, E e 4, F f 5, G g 6, H h 7;
    9: A a 0, B b 1, C c 2, D d 3, E e 4, F f 5, G g 6, H h 7, I i 8;
}

/// What the host answered: a value and perhaps an error, for one of the
/// functions below to take.
#[must_use]
pub(crate) struct Reply {
    value: u64,
    error: Win32,
}

impl Reply {
    /// The value; an error, if there is one, becomes the last error.
    pub(crate) fn told<T: Answer>(self) -> T {
        if !self.error.is_success() {
            set_last(self.error);
        }
        T::from_slot(self.value)
    }

    /// The value, or the error.
    pub(crate) fn ok<T: Answer>(self) -> Result<T, Win32> {
        self.error.ok()?;
        Ok(T::from_slot(self.value))
    }

    /// The value, whatever the error: the last error stays.
    pub(crate) fn quiet<T: Answer>(self) -> T {
        T::from_slot(self.value)
    }

    pub(crate) fn error(&self) -> Win32 {
        self.error
    }
}

/// Ask the host for `operation`.
pub(crate) fn ask(operation: u32, args: impl Slots) -> Reply {
    let mut slots = [0; 12];
    let n = args.put(&mut slots);
    ask_slots(operation, &slots[..n])
}

/// [`ask`] with more arguments than a tuple has.
pub(crate) fn ask_slots(operation: u32, args: &[u64]) -> Reply {
    let (value, error) = call_e(operation, args);
    Reply { value, error: Win32(error) }
}

/// [`ask`] with the slots as they are, for the parts of user32 whose turn is
/// still to come, and for [`ask`] itself: the value and the error, 0 for none.
pub(crate) fn call_e(operation: u32, args: &[u64]) -> (u64, u32) {
    if let Some(r) = crate::meta::call(operation, args) {
        return r;
    }
    let mut request = WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), GuestPtr::of(&mut request).addr(), GuestPtr::of(&mut result).addr()],
    ));
    if status != NtStatus::SUCCESS {
        return (if operation == op::GET { u64::MAX } else { 0 }, error::NOACCESS.0);
    }
    (result.value, result.error)
}

/// The answer of an export: a failure becomes the last error and 0, `FALSE` or
/// NULL.
pub(crate) trait OrLast<T> {
    fn or_last(self) -> T;
}

impl<T: Answer> OrLast<T> for Result<T, Win32> {
    fn or_last(self) -> T {
        self.unwrap_or_else(fail)
    }
}

/// The `BOOL` of an operation that has no other answer.
impl OrLast<u32> for Result<(), Win32> {
    fn or_last(self) -> u32 {
        self.map_or_else(fail, |()| 1)
    }
}
