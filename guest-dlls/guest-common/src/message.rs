//! [`WParam`] and [`LParam`]: the two parameters of a window message as types
//! of their own (D1344), and [`LResult`], its answer (D1348). What each one
//! carries is the message's to say: a number, a handle or an address.

use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::hwnd::Hwnd;
use crate::ptr::GuestPtr;

/// A message's `WPARAM`. A number widens without its sign (D1127).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct WParam(Ptr);

impl WParam {
    /// Two halves (`MAKEWPARAM`).
    pub const fn pair(low: u16, high: u16) -> WParam {
        WParam(low as Ptr | (high as Ptr) << 16)
    }

    /// The window that it is.
    pub const fn to_window(self) -> Hwnd {
        Hwnd::new(self.0)
    }

    /// The address that it is.
    pub const fn ptr<T>(self) -> GuestPtr<T> {
        GuestPtr::new(self.wide())
    }

    pub const ZERO: WParam = WParam(0);

    pub const fn number(n: u64) -> WParam {
        WParam(narrow(n))
    }

    pub const fn window(h: Hwnd) -> WParam {
        WParam(narrow(h.wide()))
    }

    pub const fn wide(self) -> u64 {
        wide(self.0)
    }

    /// The pointer-sized form, for a field of a system structure.
    pub const fn raw(self) -> Ptr {
        self.0
    }

    /// `LOWORD(wParam)`: `WM_COMMAND`'s control ID.
    pub const fn low(self) -> u16 {
        self.0 as u16
    }

    /// `HIWORD(wParam)`: `WM_COMMAND`'s notification code.
    pub const fn high(self) -> u16 {
        (self.0 >> 16) as u16
    }

    /// Its low 32 bits: a `UINT`, a `DWORD` or a `COLORREF`.
    pub const fn uint(self) -> u32 {
        nt_types::wide(self.0) as u32
    }

    /// Its low 32 bits as an `int`.
    pub const fn int(self) -> i32 {
        self.0 as i32
    }

    /// Its low 32 bits as a `BOOL`.
    pub const fn is_true(self) -> bool {
        self.uint() != 0
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

/// A message's `LPARAM`. A number widens with its sign (D1127).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct LParam(SPtr);

impl LParam {
    /// Two halves (`MAKELPARAM`).
    pub const fn pair(low: i32, high: i32) -> LParam {
        LParam::number((low as u16 as u32 | (high as u16 as u32) << 16) as u64)
    }

    pub const fn window(h: Hwnd) -> LParam {
        LParam(h.raw())
    }

    pub const ZERO: LParam = LParam(0);

    /// One that a field of a system structure holds.
    pub const fn new(l: SPtr) -> LParam {
        LParam(l)
    }

    pub const fn number(n: u64) -> LParam {
        LParam(narrow(n))
    }

    /// The address `p`.
    pub const fn at<T>(p: GuestPtr<T>) -> LParam {
        LParam(narrow(p.addr()))
    }

    /// The address it carries, of what the message says.
    pub const fn ptr<T>(self) -> GuestPtr<T> {
        GuestPtr::new(wide_s(self.0))
    }

    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    /// The pointer-sized form, for a field of a system structure.
    pub const fn raw(self) -> Ptr {
        self.0
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub const fn low(self) -> u16 {
        self.0 as u16
    }

    pub const fn high(self) -> u16 {
        (self.0 >> 16) as u16
    }

    /// Its low 32 bits: a `UINT`, a `DWORD` or a `COLORREF`.
    pub const fn uint(self) -> u32 {
        nt_types::wide(self.0) as u32
    }

    /// Its low 32 bits as an `int`.
    pub const fn int(self) -> i32 {
        self.0 as i32
    }

    /// Its low 32 bits as a `BOOL`.
    pub const fn is_true(self) -> bool {
        self.uint() != 0
    }

    /// `GET_X_LPARAM` and `GET_Y_LPARAM`: a mouse message's point.
    pub const fn point(self) -> (i32, i32) {
        (self.low() as i16 as i32, self.high() as i16 as i32)
    }
}

/// A message's answer (`LRESULT`), of the program's width: a 32-bit -1 widens
/// to -1 (D1127, D1345).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(transparent)]
pub struct LResult(SPtr);

impl LResult {
    /// 0, `FALSE` or NULL.
    pub const ZERO: LResult = LResult(0);
    pub const TRUE: LResult = LResult(1);

    pub const fn number(n: u64) -> LResult {
        LResult(narrow(n))
    }

    /// `n` with its sign: an index, or -1 for none.
    pub const fn signed(n: i32) -> LResult {
        LResult(narrow(n as i64 as u64))
    }

    /// Two 16-bit numbers in the low 32 bits (`MAKELRESULT`).
    pub const fn pair(low: i32, high: i32) -> LResult {
        LResult(narrow(low as u16 as u64 | (high as u16 as u64) << 16))
    }

    /// The address `p`.
    pub const fn at<T>(p: GuestPtr<T>) -> LResult {
        LResult(narrow(p.addr()))
    }

    pub const fn window(h: Hwnd) -> LResult {
        LResult(narrow(h.wide()))
    }

    /// The address it carries.
    pub const fn ptr<T>(self) -> GuestPtr<T> {
        GuestPtr::new(wide_s(self.0))
    }

    pub const fn wide(self) -> u64 {
        wide_s(self.0)
    }

    /// Its low 32 bits: a `UINT`, a `DWORD` or a `COLORREF`.
    pub const fn uint(self) -> u32 {
        nt_types::wide(self.0) as u32
    }

    /// Its low 32 bits as an `int`.
    pub const fn int(self) -> i32 {
        self.0 as i32
    }

    /// Its low 32 bits as a `BOOL`.
    pub const fn is_true(self) -> bool {
        self.uint() != 0
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

/// A `BOOL`.
impl From<bool> for LResult {
    fn from(yes: bool) -> LResult {
        LResult(yes.into())
    }
}

/// A `DWORD`, a `UINT` or a `COLORREF`, without a sign.
impl From<u32> for LResult {
    fn from(n: u32) -> LResult {
        LResult(narrow(n as u64))
    }
}

#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for LResult {}
#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for WParam {}
#[cfg(target_arch = "x86")]
impl crate::ptr::Arg32 for LParam {}
