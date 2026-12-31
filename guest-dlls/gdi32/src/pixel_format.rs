//! The pixel-format functions (SwapBuffers: `swap.rs`; D546, D905): as Windows'
//! gdi32 does, each loads `opengl32.dll` and calls its WGL counterpart
//! (`wglChoosePixelFormat`, `wglDescribePixelFormat`, `wglGetPixelFormat`,
//! `wglSetPixelFormat`, `wglSwapBuffers`), which owns pixel formats and
//! buffers. minwine writes no OpenGL of its own:
//! the WGL comes from Mesa's PE build (D546). Until that build is
//! installed, System32's `opengl32.dll` is an absent DLL with no exports
//! (D735), so the lookup fails and each function fails with the lookup's
//! error, `ERROR_PROC_NOT_FOUND` (D905: the error is inferred; Windows,
//! with an OpenGL driver, answers from the driver).
//!
//! What Windows' own opengl32 answers for a DC that is none, for a second
//! SetPixelFormat and for a format it does not have, Mesa does not; Mesa's DLL
//! stands in that opengl32's place, so those rules hold here (D1092, native
//! run 51442191743, group `system`).

use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::sync::SpinLock;
use nt_types::NtStatus;
use nt_types::window as op;

use crate::bridge::{Win32, fail, host, last, set_last};
use crate::handle::HDc;
use crate::imports as k;
use crate::module::{self, Module, export, units};
use crate::ptr::{GuestFn, GuestPtr, Signature};
use crate::types::PixelFormat;

/// `opengl32.dll` once loaded.
static OPENGL32: SpinLock<Option<Module>> = SpinLock::new(None);

const NAME: [u16; 12] = units(b"opengl32.dll");

/// `opengl32.dll`'s export `name`, loading the DLL the first time (the
/// loader's search, as Windows' gdi32 loads it by name).
pub(crate) fn wgl<F: Signature>(name: &str) -> Result<GuestFn<F>, Win32> {
    let found = match find(name) {
        // The program freed the DLL more often than it loaded it, and
        // gdi32's reference went with its own: loaded again, once.
        Err(NtStatus::DLL_NOT_FOUND) => {
            *OPENGL32.lock() = None;
            find(name)
        }
        r => r,
    };
    found.map_err(|s| k::RtlNtStatusToDosError(s.to_raw()))
}

fn find<F: Signature>(name: &str) -> Result<GuestFn<F>, NtStatus> {
    let known = *OPENGL32.lock();
    let module = match known {
        Some(m) => m,
        None => {
            // Its initialization's error is not the caller's.
            let error = last();
            let loaded = module::load(&NAME);
            set_last(error);
            // A second thread's load adds a reference to the same module; one
            // handle is kept.
            *OPENGL32.lock().get_or_insert(loaded?)
        }
    };
    export(module, name)
}

/// What a DC is to OpenGL.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dc {
    /// NULL, no DC, deleted, released, or its window is destroyed.
    Invalid,
    /// A memory DC.
    Memory,
    /// A window's, or the screen's.
    Window,
}

pub(crate) fn kind(hdc: HDc) -> Dc {
    match host(op::PACE_SWAP, (hdc, op::swap::KIND)).value() {
        op::swap::WINDOW_DC => Dc::Window,
        op::swap::MEMORY_DC => Dc::Memory,
        _ => Dc::Invalid,
    }
}

const INVALID_PIXEL_FORMAT: Win32 = Win32(2000);

/// The functions of `opengl32.dll` that these stand for, as `wingdi.h` has them.
type Choose = extern "system" fn(HDc, GuestPtr<PixelFormat>) -> i32;
type Describe = extern "system" fn(HDc, i32, u32, GuestPtr<PixelFormat>) -> i32;
pub(crate) type Get = extern "system" fn(HDc) -> i32;
type Set = extern "system" fn(HDc, i32, GuestPtr<PixelFormat>) -> u32;

/// The program called SetPixelFormat, whatever came of it: from then on
/// GetPixelFormat has an error for a DC without a format.
static SET: AtomicBool = AtomicBool::new(false);

/// `int ChoosePixelFormat(HDC hdc, const PIXELFORMATDESCRIPTOR *ppfd)`:
/// `wglChoosePixelFormat`'s answer; 0 with the error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn ChoosePixelFormat(hdc: HDc, pfd: GuestPtr<PixelFormat>) -> i32 {
    match wgl::<Choose>("wglChoosePixelFormat") {
        Ok(_) if kind(hdc) == Dc::Invalid => fail(Win32::INVALID_HANDLE),
        Ok(f) => f.call((hdc, pfd)),
        Err(e) => fail(e),
    }
}

/// `int DescribePixelFormat(HDC hdc, int iPixelFormat, UINT nBytes,
/// LPPIXELFORMATDESCRIPTOR ppfd)`: `wglDescribePixelFormat`'s answer, the
/// number of formats; 0 with the error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn DescribePixelFormat(hdc: HDc, format: i32, bytes: u32, pfd: GuestPtr<PixelFormat>) -> i32 {
    let f = match wgl::<Describe>("wglDescribePixelFormat") {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    if kind(hdc) == Dc::Invalid {
        return fail(Win32::INVALID_HANDLE);
    }
    let count = f.call((hdc, format, bytes, pfd));
    // Without a descriptor any index gives the count.
    if !pfd.is_null() && (format < 1 || format > count) {
        return fail(Win32::INVALID_PARAMETER);
    }
    count
}

/// `int GetPixelFormat(HDC hdc)`: `wglGetPixelFormat`'s answer; 0 with the
/// error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn GetPixelFormat(hdc: HDc) -> i32 {
    let f = match wgl::<Get>("wglGetPixelFormat") {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    // Mesa keeps the format of a window that is gone.
    let format = if kind(hdc) == Dc::Invalid { 0 } else { f.call((hdc,)) };
    if format == 0 && SET.load(Ordering::Relaxed) {
        return fail(INVALID_PIXEL_FORMAT);
    }
    format
}

/// `BOOL SetPixelFormat(HDC hdc, int format, const PIXELFORMATDESCRIPTOR
/// *ppfd)`: `wglSetPixelFormat`'s answer; FALSE with the error when there
/// is none. A window keeps its first format: again that one is TRUE.
#[unsafe(no_mangle)]
pub extern "system" fn SetPixelFormat(hdc: HDc, format: i32, pfd: GuestPtr<PixelFormat>) -> u32 {
    let functions = || {
        Ok((
            wgl::<Set>("wglSetPixelFormat")?,
            wgl::<Get>("wglGetPixelFormat")?,
            wgl::<Describe>("wglDescribePixelFormat")?,
        ))
    };
    let (set, get, describe) = match functions() {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    SET.store(true, Ordering::Relaxed);
    let dc = kind(hdc);
    if dc == Dc::Invalid {
        return fail(Win32::INVALID_HANDLE);
    }
    if format < 1 || format > describe.call((hdc, 1, 0, GuestPtr::null())) {
        return fail(Win32::INVALID_PARAMETER);
    }
    // No format of Mesa's draws to a bitmap; the error stays as it was.
    if dc == Dc::Memory {
        return 0;
    }
    match get.call((hdc,)) {
        0 => set.call((hdc, format, pfd)),
        first if first == format => 1,
        _ => fail(INVALID_PIXEL_FORMAT),
    }
}
