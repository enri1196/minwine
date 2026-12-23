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

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::NtStatus;
use nt_types::abi::{AnsiString, BuffPtr, UnicodeString};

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
        let s = imports::LdrLoadDll(0, 0, ptr::addr_of(&mut us), ptr::addr_of(&mut h));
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

/// `int ChoosePixelFormat(HDC hdc, const PIXELFORMATDESCRIPTOR *ppfd)`:
/// `wglChoosePixelFormat`'s answer; 0 with the error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn ChoosePixelFormat(hdc: u64, pfd: u64) -> i32 {
    match wgl("wglChoosePixelFormat") {
        Ok(f) => ptr::call2(f, hdc, pfd) as i32,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// `int DescribePixelFormat(HDC hdc, int iPixelFormat, UINT nBytes,
/// LPPIXELFORMATDESCRIPTOR ppfd)`: `wglDescribePixelFormat`'s answer, the
/// number of formats; 0 with the error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn DescribePixelFormat(hdc: u64, format: i32, bytes: u32, pfd: u64) -> i32 {
    match wgl("wglDescribePixelFormat") {
        Ok(f) => ptr::call4(f, hdc, format as i64 as u64, u64::from(bytes), pfd) as i32,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// `int GetPixelFormat(HDC hdc)`: `wglGetPixelFormat`'s answer; 0 with the
/// error when there is none.
#[unsafe(no_mangle)]
pub extern "system" fn GetPixelFormat(hdc: u64) -> i32 {
    match wgl("wglGetPixelFormat") {
        Ok(f) => ptr::call1(f, hdc) as i32,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// `BOOL SetPixelFormat(HDC hdc, int format, const PIXELFORMATDESCRIPTOR
/// *ppfd)`: `wglSetPixelFormat`'s answer; FALSE with the error when there
/// is none.
#[unsafe(no_mangle)]
pub extern "system" fn SetPixelFormat(hdc: u64, format: i32, pfd: u64) -> u32 {
    match wgl("wglSetPixelFormat") {
        Ok(f) => ptr::call3(f, hdc, format as i64 as u64, pfd) as u32,
        Err(e) => {
            ptr::set_last_error(e);
            0
        }
    }
}
