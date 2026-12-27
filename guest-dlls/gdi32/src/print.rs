//! Print jobs, escapes and font resource files (P11, D1312). There is no
//! printer and no print spooler, and every DC is the display's, a bitmap's or
//! a metafile's: a job cannot start on one of these, and nothing is sent
//! anywhere. The return values are Learn's for a failure; the errors are
//! inferred, but for the one Learn names.

use crate::dc::state;
use crate::font::NtPath;
use crate::picture::{ERROR_INVALID_HANDLE, ERROR_INVALID_PARAMETER};
use crate::{ptr, record};
use metafile::op::Op;
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const SP_ERROR: i32 = -1;

fn no_job() -> i32 {
    ptr::set_last_error(ERROR_INVALID_HANDLE);
    SP_ERROR
}

/// `int StartDocW(HDC, const DOCINFOW *)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartDocW(_hdc: SPtr, _about: Ptr) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn StartDocA(_hdc: SPtr, _about: Ptr) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn EndDoc(_hdc: SPtr) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn AbortDoc(_hdc: SPtr) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn StartPage(_hdc: SPtr) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn EndPage(_hdc: SPtr) -> i32 {
    no_job()
}

/// `int SetAbortProc(HDC, ABORTPROC)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetAbortProc(_hdc: SPtr, _proc: Ptr) -> i32 {
    no_job()
}

/// `HDC ResetDCW(HDC, const DEVMODEW *)`: for the DC of a printer or plotter.
#[unsafe(no_mangle)]
pub extern "system" fn ResetDCW(_hdc: SPtr, _mode: Ptr) -> u64 {
    ptr::set_last_error(ERROR_INVALID_HANDLE);
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn ResetDCA(hdc: SPtr, mode: Ptr) -> u64 {
    ResetDCW(hdc, mode)
}

/// `int ExtEscape(HDC, int, int, LPCSTR, int, LPSTR)`: 0, no driver here
/// implements an escape, QUERYESCSUPPORT included (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn ExtEscape(hdc: SPtr, _escape: i32, _cin: i32, _in: Ptr, _cout: i32, _out: Ptr) -> i32 {
    if state(wide_s(hdc), 0, None).is_some() { 0 } else { SP_ERROR }
}

/// `int Escape(HDC, int, int, LPCSTR, LPVOID)`: on a Windows metafile's DC a
/// record, which is where the metafile's comments (MFCOMMENT) come from.
#[unsafe(no_mangle)]
pub extern "system" fn Escape(hdc: SPtr, escape: i32, cin: i32, input: Ptr, output: Ptr) -> i32 {
    const QUERYESCSUPPORT: i32 = 8;
    // A record counts its words in 32 bits, the escape's bytes in 16.
    let n = u16::try_from(cin).ok().filter(|&n| n == 0 || wide(input) != 0);
    let recorded = record::with(wide_s(hdc), |r| {
        let can = r.wmf && r.converting.is_none() && escape != QUERYESCSUPPORT;
        if let Some(n) = n.filter(|_| can) {
            let b = if n == 0 { &[] } else { ptr::bytes(wide(input), n.into()) };
            r.emit(&Op::Escape(escape as u32, b));
        }
        can
    });
    match (recorded, n) {
        (Some(true), Some(_)) => 1,
        (Some(true), None) => {
            ptr::set_last_error(ERROR_INVALID_PARAMETER);
            0
        }
        _ => ExtEscape(hdc, escape, cin, input, 0, output),
    }
}

/// `BOOL CreateScalableFontResourceW(DWORD hidden, LPCWSTR resource, LPCWSTR
/// font, LPCWSTR path)`: a font resource file's layout is not published, so
/// none is written.
#[unsafe(no_mangle)]
pub extern "system" fn CreateScalableFontResourceW(_hidden: u32, resource: Ptr, font: Ptr, path: Ptr) -> u32 {
    const ERROR_FILE_EXISTS: u32 = 80;
    const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
    // The font's file comes first: without one it is ERROR_INVALID_PARAMETER,
    // though there is such a resource file (run 52106714478).
    let no_font = wide(path) == 0 && NtPath::of(wide(font)).and_then(|mut p| p.open()).is_none();
    let error = if wide(resource) == 0 || wide(font) == 0 || no_font {
        ERROR_INVALID_PARAMETER
    } else if NtPath::of(wide(resource)).and_then(|mut p| p.open()).is_some() {
        // Learn's.
        ERROR_FILE_EXISTS
    } else {
        ERROR_CALL_NOT_IMPLEMENTED
    };
    ptr::set_last_error(error);
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateScalableFontResourceA(hidden: u32, resource: Ptr, font: Ptr, path: Ptr) -> u32 {
    // Only the first name is looked at.
    crate::ext_font::widen_z(resource).map_or(0, |w| CreateScalableFontResourceW(hidden, narrow(w.addr()), font, path))
}
