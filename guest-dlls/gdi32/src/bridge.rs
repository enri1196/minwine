//! The calls to the host, which holds the drawing objects: an operation of
//! `nt_types::window` with typed arguments, and its typed answer (D1468, as
//! user32's of D1499). [`ask`] goes by the recorder of a metafile's DC
//! (`record`); [`host`] does not.

use nt_types::window::{self as op, WindowCall, WindowResult, gdi_dc as d};
use nt_types::{NtStatus, RawCall, Sysno, wide_s};

use crate::handle::*;
use crate::ptr::{self, GuestPtr};
use crate::record;

pub use guest_common::win32::Win32;

/// The errors of `WinError.h` that drawing has, beside those of [`Win32`].
pub mod error {
    use super::Win32;

    pub const FILE_EXISTS: Win32 = Win32(80);
    pub const NOACCESS: Win32 = Win32(998);
    pub const PROFILE_NOT_FOUND: Win32 = Win32(2016);
    pub const INVALID_COLORSPACE: Win32 = Win32(2017);
}

/// Make `e` the thread's last error.
pub fn set_last(e: Win32) {
    ptr::set_last_error(e.0);
}

/// The thread's last error.
pub fn last() -> Win32 {
    Win32(ptr::last_error())
}

/// Fail with `e`: the last error, and the answer that stands for a failure.
pub fn fail<T: Answer>(e: Win32) -> T {
    set_last(e);
    T::from_slot(0)
}

/// An argument of a host call, in the 64 bits of its slot.
pub trait Slot: Copy {
    fn slot(self) -> u64;
}

/// What a host call answers, from the 64 bits of its value.
pub trait Answer {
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
    bool: |a| u64::from(a), |v| v != 0;
    // The handles of the drawing objects widen with their sign (D1127).
    HDc: |a| wide_s(a.raw()), |v| HDc::from_wide(v);
    HGdiObj: |a| wide_s(a.raw()), |v| HGdiObj::from_wide(v);
    HBitmap: |a| wide_s(a.raw()), |v| HBitmap::from_wide(v);
    HBrush: |a| wide_s(a.raw()), |v| HBrush::from_wide(v);
    HPen: |a| wide_s(a.raw()), |v| HPen::from_wide(v);
    HFont: |a| wide_s(a.raw()), |v| HFont::from_wide(v);
    HPalette: |a| wide_s(a.raw()), |v| HPalette::from_wide(v);
    HRgn: |a| wide_s(a.raw()), |v| HRgn::from_wide(v);
    HColorSpace: |a| wide_s(a.raw()), |v| HColorSpace::from_wide(v);
    HEnhMetafile: |a| wide_s(a.raw()), |v| HEnhMetafile::from_wide(v);
    HMetafile: |a| wide_s(a.raw()), |v| HMetafile::from_wide(v);
    HFontMemory: |a| wide_s(a.raw()), |v| HFontMemory::from_wide(v);
    Handle: |a| a.wide(), |v| Handle::from_wide(v);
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

/// The arguments of a host call: a tuple of [`Slot`]s.
pub trait Slots {
    /// Store them from the slot `at` on.
    fn put(self, args: &mut [u64; 12], at: usize);
}

macro_rules! tuples {
    ($($($t:ident $a:ident $i:literal),*;)*) => { $(
        impl<$($t: Slot),*> Slots for ($($t,)*) {
            #[inline(always)]
            fn put(self, args: &mut [u64; 12], at: usize) {
                let ($($a,)*) = self;
                $(args[at + $i] = $a.slot();)*
            }
        }
    )* };
}
tuples! {
    A a 0;
    A a 0, B b 1;
    A a 0, B b 1, C c 2;
    A a 0, B b 1, C c 2, D e 3;
    A a 0, B b 1, C c 2, D e 3, E f 4;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5, G h 6;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5, G h 6, H i 7;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5, G h 6, H i 7, I j 8;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5, G h 6, H i 7, I j 8, J k 9;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5, G h 6, H i 7, I j 8, J k 9, K l 10;
    A a 0, B b 1, C c 2, D e 3, E f 4, F g 5, G h 6, H i 7, I j 8, J k 9, K l 10, L m 11;
}

impl Slots for () {
    fn put(self, _args: &mut [u64; 12], _at: usize) {}
}

/// What the host answered: a value and perhaps an error, for one of the
/// functions below to take.
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct Reply {
    pub value: u64,
    pub error: Win32,
}

impl Reply {
    /// A call that was done here, with `value` for its answer.
    pub const fn done(value: u64) -> Reply {
        Reply { value, error: Win32::SUCCESS }
    }

    pub const fn refused(error: Win32) -> Reply {
        Reply { value: 0, error }
    }

    /// Whether the value is one of a failure.
    pub const fn failed(self) -> bool {
        self.value == 0
    }

    /// The reply; an error, if there is one, becomes the last error.
    fn heard(self) -> Reply {
        if !self.error.is_success() {
            set_last(self.error);
        }
        self
    }

    /// The value; an error, if there is one, becomes the last error.
    pub fn told<T: Answer>(self) -> T {
        T::from_slot(self.heard().value)
    }

    /// The value, whatever the error: the last error stays.
    pub fn value<T: Answer>(self) -> T {
        T::from_slot(self.value)
    }

    /// The value, unless there is an error.
    pub fn ok<T: Answer>(self) -> Result<T, Win32> {
        self.error.ok()?;
        Ok(T::from_slot(self.value))
    }

    /// The value, or the last error and `failure`, for a function that answers
    /// a failure with something else than 0.
    pub fn told_or<T: Answer>(self, failure: T) -> T {
        self.ok().unwrap_or_else(|e| {
            set_last(e);
            failure
        })
    }

    /// The reply, whose error under WoW64 a program does not see: on native run
    /// 51923981536 (D1404) a 32-bit program finds its last error as it was where
    /// a 64-bit one finds the error of the function's kernel part. `keep` is an
    /// error that both see: ERROR_INVALID_HANDLE of a call without a DC, or none.
    pub fn quiet(self, keep: Win32) -> Reply {
        if cfg!(target_pointer_width = "64") || self.error == keep { self } else { self.silent() }
    }

    /// The reply, which does not say that its handle is none: run 52106714478
    /// refutes ERROR_INVALID_HANDLE for these functions, in both widths. That they
    /// leave the last error as it was, as others of theirs do, is inferred (D1418).
    pub fn unheard(self) -> Reply {
        if self.error == Win32::INVALID_HANDLE { self.silent() } else { self }
    }

    /// The reply without its error.
    pub fn silent(self) -> Reply {
        Reply { error: Win32::SUCCESS, ..self }
    }

    /// The value of a selector that marks a success with [`d::OK`]; the last
    /// error stays.
    pub fn marked(self) -> Option<u32> {
        (self.value & d::OK != 0).then_some(self.value as u32)
    }

    /// As [`marked`](Self::marked); an error becomes the last error.
    pub fn told_marked(self) -> Option<u32> {
        self.heard().marked()
    }
}

/// Ask the host for `operation`, recorded when it is on a metafile's DC.
#[inline]
pub fn ask(operation: u32, args: impl Slots) -> Reply {
    let mut request = WindowCall::default();
    args.put(&mut request.args, 0);
    record::call(operation, &mut request)
}

/// [`ask`] for one of the parts of `operation`.
#[inline]
fn ask_part(operation: u32, selector: u64, args: impl Slots) -> Reply {
    let mut request = WindowCall::default();
    request.args[0] = selector;
    args.put(&mut request.args, 1);
    record::call(operation, &mut request)
}

/// [`ask`] for the [`op::GDI_DC`] part `selector`.
#[inline]
pub fn dc(selector: u64, args: impl Slots) -> Reply {
    ask_part(op::GDI_DC, selector, args)
}

/// [`ask`] for the [`op::GDI_TEXT`] part `selector`.
#[inline]
pub fn text(selector: u64, args: impl Slots) -> Reply {
    ask_part(op::GDI_TEXT, selector, args)
}

/// Ask the host for `operation`; no recorder knows of it.
pub fn host(operation: u32, args: impl Slots) -> Reply {
    let mut request = WindowCall::default();
    args.put(&mut request.args, 0);
    send(operation, &mut request)
}

/// [`host`] for the [`op::GDI_DC`] part `selector`.
pub fn host_dc(selector: u64, args: impl Slots) -> Reply {
    let mut request = WindowCall::default();
    request.args[0] = selector;
    args.put(&mut request.args, 1);
    send(op::GDI_DC, &mut request)
}

/// [`host`] for the [`op::GDI_TEXT`] part `selector`.
pub fn host_text(selector: u64, args: impl Slots) -> Reply {
    let mut request = WindowCall::default();
    request.args[0] = selector;
    args.put(&mut request.args, 1);
    send(op::GDI_TEXT, &mut request)
}

/// The call that `args` are the slots of, to the host as it is.
pub fn forward(operation: u32, args: &[u64]) -> Reply {
    let mut request = WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    send(operation, &mut request)
}

/// The call itself.
pub fn send(operation: u32, request: &mut WindowCall) -> Reply {
    let mut result = WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), GuestPtr::of(request).addr(), GuestPtr::of(&mut result).addr()],
    ));
    if status != NtStatus::SUCCESS {
        return Reply::refused(error::NOACCESS);
    }
    Reply { value: result.value, error: Win32(result.error) }
}

/// The answer of an export: a failure becomes the last error and 0, `FALSE` or
/// NULL.
pub trait OrLast<T> {
    fn or_last(self) -> T;
}

impl<T: Answer> OrLast<T> for Result<T, Win32> {
    fn or_last(self) -> T {
        self.unwrap_or_else(fail)
    }
}

/// The `BOOL` of a function that has no other answer.
impl OrLast<u32> for Result<(), Win32> {
    fn or_last(self) -> u32 {
        self.map_or_else(fail, |()| 1)
    }
}
