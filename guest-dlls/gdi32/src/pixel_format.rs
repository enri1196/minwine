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

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use nt_types::{NtStatus, Ptr, SPtr};
use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};
use nt_types::window as op;

use crate::imports;
use crate::ptr;

/// `opengl32.dll`'s module handle once loaded (0: not yet).
static OPENGL32: AtomicU64 = AtomicU64::new(0);

const NAME: [u16; 12] = {
    let b = b"opengl32.dll";
    let mut w = [0u16; 12];
    let mut i = 0;
    while i < 12 {
        w[i] = b[i] as u16;
        i += 1;
    }
    w
};

/// `opengl32.dll`'s export `name`, loading the DLL the first time (the
/// loader's search, as Windows' gdi32 loads it by name). `Err` is the
/// Win32 error.
pub(crate) fn wgl(name: &str) -> Result<u64, u32> {
    match find(name) {
        // The program freed the DLL more often than it loaded it, and
        // gdi32's reference went with its own: loaded again, once.
        Err(NtStatus::DLL_NOT_FOUND) => {
            OPENGL32.store(0, Ordering::Release);
            find(name)
        }
        r => r,
    }
    .map_err(|s| imports::RtlNtStatusToDosError(s.to_raw()))
}

fn find(name: &str) -> Result<u64, NtStatus> {
    let mut module = OPENGL32.load(Ordering::Acquire);
    if module == 0 {
        let mut us = UnicodeString::counted(BuffPtr::of(&NAME), NAME.len());
        let mut h = 0u64;
        // Its initialization's error is not the caller's.
        let error = ptr::last_error();
        let s = imports::LdrLoadDll(0, 0, ptr::addr_of(&mut us), ptr::addr_of(&mut h));
        ptr::set_last_error(error);
        if s != 0 {
            return Err(NtStatus(s));
        }
        // A second thread's load adds a reference to the same module; one
        // handle is kept.
        module = match OPENGL32.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => h,
            Err(first) => first,
        };
    }
    let mut a = AnsiString {
        length: name.len() as u16,
        maximum_length: name.len() as u16,
        buffer: BuffPtr::of(name.as_bytes()),
    };
    let mut addr = 0u64;
    let s = imports::LdrGetProcedureAddress(module, ptr::addr_of(&mut a), 0, ptr::addr_of(&mut addr));
    if s != 0 {
        return Err(NtStatus(s));
    }
    if addr == 0 {
        return Err(NtStatus::PROCEDURE_NOT_FOUND);
    }
    Ok(addr)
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

pub(crate) fn kind(hdc: u64) -> Dc {
    match crate::call_e(op::PACE_SWAP, &[hdc, op::swap::KIND]).0 {
        op::swap::WINDOW_DC => Dc::Window,
        op::swap::MEMORY_DC => Dc::Memory,
        _ => Dc::Invalid,
    }
}

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_PIXEL_FORMAT: u32 = 2000;

/// A failure's value, with `error`.
pub(crate) fn fail(error: u32) -> i32 {
    ptr::set_last_error(error);
    0
}

pub(crate) fn invalid_dc() -> i32 {
    fail(ERROR_INVALID_HANDLE)
}

/// The program called SetPixelFormat, whatever came of it: from then on
/// GetPixelFormat has an error for a DC without a format.
static SET: AtomicBool = AtomicBool::new(false);

/// `int ChoosePixelFormat(HDC hdc, const PIXELFORMATDESCRIPTOR *ppfd)`:
/// `wglChoosePixelFormat`'s answer; 0 with the error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn ChoosePixelFormat(hdc: SPtr, pfd: Ptr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let pfd = nt_types::wide(pfd);
    match wgl("wglChoosePixelFormat") {
        Ok(_) if kind(hdc) == Dc::Invalid => invalid_dc(),
        Ok(f) => ptr::call2(f, hdc, pfd) as i32,
        Err(e) => fail(e),
    }
}

/// `int DescribePixelFormat(HDC hdc, int iPixelFormat, UINT nBytes,
/// LPPIXELFORMATDESCRIPTOR ppfd)`: `wglDescribePixelFormat`'s answer, the
/// number of formats; 0 with the error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn DescribePixelFormat(hdc: SPtr, format: i32, bytes: u32, pfd: Ptr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let pfd = nt_types::wide(pfd);
    let f = match wgl("wglDescribePixelFormat") {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    if kind(hdc) == Dc::Invalid {
        return invalid_dc();
    }
    let count = ptr::call4(f, hdc, format as i64 as u64, u64::from(bytes), pfd) as i32;
    // Without a descriptor any index gives the count.
    if pfd != 0 && (format < 1 || format > count) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    count
}

/// `int GetPixelFormat(HDC hdc)`: `wglGetPixelFormat`'s answer; 0 with the
/// error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn GetPixelFormat(hdc: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let f = match wgl("wglGetPixelFormat") {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    // Mesa keeps the format of a window that is gone.
    let format = if kind(hdc) == Dc::Invalid { 0 } else { ptr::call1(f, hdc) as i32 };
    if format == 0 && SET.load(Ordering::Relaxed) {
        return fail(ERROR_INVALID_PIXEL_FORMAT);
    }
    format
}

/// `BOOL SetPixelFormat(HDC hdc, int format, const PIXELFORMATDESCRIPTOR
/// *ppfd)`: `wglSetPixelFormat`'s answer; FALSE with the error when there
/// is none. A window keeps its first format: again that one is TRUE.
#[unsafe(no_mangle)]
pub extern "system" fn SetPixelFormat(hdc: SPtr, format: i32, pfd: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let pfd = nt_types::wide(pfd);
    let (set, get, describe) = match (wgl("wglSetPixelFormat"), wgl("wglGetPixelFormat"), wgl("wglDescribePixelFormat"))
    {
        (Ok(s), Ok(g), Ok(d)) => (s, g, d),
        (Err(e), ..) | (_, Err(e), _) | (.., Err(e)) => return fail(e) as u32,
    };
    SET.store(true, Ordering::Relaxed);
    let dc = kind(hdc);
    if dc == Dc::Invalid {
        return invalid_dc() as u32;
    }
    if format < 1 || format > ptr::call4(describe, hdc, 1, 0, 0) as i32 {
        return fail(ERROR_INVALID_PARAMETER) as u32;
    }
    // No format of Mesa's draws to a bitmap; the error stays as it was.
    if dc == Dc::Memory {
        return 0;
    }
    match ptr::call1(get, hdc) as i32 {
        0 => ptr::call3(set, hdc, format as i64 as u64, pfd) as u32,
        first if first == format => 1,
        _ => fail(ERROR_INVALID_PIXEL_FORMAT) as u32,
    }
}
