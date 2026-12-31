//! Print jobs, escapes and font resource files (P11, D1312). There is no
//! printer and no print spooler, and every DC is the display's, a bitmap's or
//! a metafile's: a job cannot start on one of these, and nothing is sent
//! anywhere. The return values are Learn's for a failure; the errors are
//! inferred, but for the one Learn names.

use metafile::op::Op;

use crate::bridge::{Win32, error, fail, set_last};
use crate::font::NtPath;
use crate::handle::HDc;
use crate::ptr::{self, FnPtr, GuestPtr, keeping};
use crate::record::{self, is_dc};
use crate::text::AnsiName;
use crate::types::Unread;

const SP_ERROR: i32 = -1;

fn no_job() -> i32 {
    set_last(Win32::INVALID_HANDLE);
    SP_ERROR
}

/// The answer for a DC that is not a printer's, which has no error; without a DC
/// the handle is wrong (run C51 asked a memory DC).
fn no_printer(hdc: HDc) -> i32 {
    if is_dc(hdc) { SP_ERROR } else { no_job() }
}

/// `int StartDocW(HDC, const DOCINFOW *)`.
#[unsafe(no_mangle)]
pub extern "system" fn StartDocW(hdc: HDc, _about: GuestPtr<Unread>) -> i32 {
    no_printer(hdc)
}

#[unsafe(no_mangle)]
pub extern "system" fn StartDocA(hdc: HDc, _about: GuestPtr<Unread>) -> i32 {
    no_printer(hdc)
}

#[unsafe(no_mangle)]
pub extern "system" fn EndDoc(_hdc: HDc) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn AbortDoc(_hdc: HDc) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn StartPage(_hdc: HDc) -> i32 {
    no_job()
}

#[unsafe(no_mangle)]
pub extern "system" fn EndPage(_hdc: HDc) -> i32 {
    no_job()
}

/// `ABORTPROC`: the DC and an error.
pub type AbortProc = FnPtr<extern "system" fn(HDc, i32) -> i32>;

/// `int SetAbortProc(HDC, ABORTPROC)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetAbortProc(hdc: HDc, _proc: AbortProc) -> i32 {
    no_printer(hdc)
}

/// `HDC ResetDCW(HDC, const DEVMODEW *)`: for the DC of a printer or plotter.
#[unsafe(no_mangle)]
pub extern "system" fn ResetDCW(hdc: HDc, _mode: GuestPtr<Unread>) -> HDc {
    no_printer(hdc);
    HDc::NULL
}

#[unsafe(no_mangle)]
pub extern "system" fn ResetDCA(hdc: HDc, mode: GuestPtr<Unread>) -> HDc {
    ResetDCW(hdc, mode)
}

/// `int ExtEscape(HDC, int, int, LPCSTR, int, LPSTR)`: 0, no driver here
/// implements an escape, QUERYESCSUPPORT included (D1200).
#[unsafe(no_mangle)]
pub extern "system" fn ExtEscape(
    hdc: HDc,
    _escape: i32,
    _cin: i32,
    _in: GuestPtr<u8>,
    _cout: i32,
    _out: GuestPtr<u8>,
) -> i32 {
    if is_dc(hdc) { 0 } else { SP_ERROR }
}

/// `int Escape(HDC, int, int, LPCSTR, LPVOID)`: on a Windows metafile's DC a
/// record, which is where the metafile's comments (MFCOMMENT) come from.
#[unsafe(no_mangle)]
pub extern "system" fn Escape(hdc: HDc, escape: i32, cin: i32, input: GuestPtr<u8>, output: GuestPtr<u8>) -> i32 {
    const QUERYESCSUPPORT: i32 = 8;
    let recording = |r: &mut record::Recorder| r.wmf && r.converting.is_none();
    if !hdc.is_meta() || escape == QUERYESCSUPPORT || record::with(hdc, recording) != Some(true) {
        return ExtEscape(hdc, escape, cin, input, 0, output);
    }
    if cin < 0 {
        return 0; // and no error (run C51)
    }
    // A record counts its words in 32 bits, the escape's bytes in 16.
    let Some(n) = u16::try_from(cin).ok().filter(|&n| n == 0 || !input.is_null()) else {
        return fail(Win32::INVALID_PARAMETER);
    };
    let Some(copy) = crate::picture::zeroed(n.into()) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    let (b, ()) = keeping(copy, |b| ptr::read_bytes_into(input, b));
    record::with(hdc, |r| r.emit(&Op::Escape(escape as u32, &b)));
    1
}

/// `BOOL CreateScalableFontResourceW(DWORD hidden, LPCWSTR resource, LPCWSTR
/// font, LPCWSTR path)`: a font resource file's layout is not published, so
/// none is written.
#[unsafe(no_mangle)]
pub extern "system" fn CreateScalableFontResourceW(
    _hidden: u32,
    resource: GuestPtr<u16>,
    font: GuestPtr<u16>,
    path: GuestPtr<u16>,
) -> u32 {
    resource_file(resource, font, path.is_null())
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateScalableFontResourceA(
    _hidden: u32,
    resource: GuestPtr<u8>,
    font: GuestPtr<u8>,
    path: GuestPtr<u8>,
) -> u32 {
    let resource = match AnsiName::read(resource) {
        Ok(name) => name,
        Err(e) => return fail(e),
    };
    // A bad second name leaves nothing of the first behind.
    match keeping(resource, |_| AnsiName::read(font)) {
        (resource, Ok(font)) => resource_file(resource.at(), font.at(), path.is_null()),
        (_, Err(e)) => fail(e),
    }
}

/// The error there is. Without a path `font` is the whole one.
fn resource_file(resource: GuestPtr<u16>, font: GuestPtr<u16>, pathless: bool) -> u32 {
    let there = |name| NtPath::of(name).and_then(|mut p| p.open()).is_some();
    // The font's file comes first: without one it is ERROR_INVALID_PARAMETER,
    // though there is such a resource file (run 52106714478).
    let error = if resource.is_null() || font.is_null() || pathless && !there(font) {
        Win32::INVALID_PARAMETER
    } else if there(resource) {
        // Learn's.
        error::FILE_EXISTS
    } else {
        Win32::CALL_NOT_IMPLEMENTED
    };
    fail(error)
}
