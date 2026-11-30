//! Original dwmapi (D437): the functions Notepad++ 8.9.9 and SumatraPDF
//! 3.6.1 import, with desktop composition always on, as on Windows 10 and
//! later; the attribute set is 10.0.26100's (D599).
//!
//! The compositor draws minwine's window frames outside the window's
//! surface (D341), so the attributes that change how Windows' DWM draws a
//! frame, a transition or a taskbar preview are accepted as Windows accepts
//! them and have no effect: each kind is written once as a D376
//! restriction line. The attribute table is `controls::dwm`'s.
#![no_std]
#![allow(non_snake_case)]

mod imports;

use controls::dwm::{self, Effect, Refusal};
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::ptr;
use imports as im;
use nt_types::{RawCall, Sysno};

guest_common::dll_entry!();

const S_OK: u32 = 0;
const E_HANDLE: u32 = 0x8007_0006;
const E_INVALIDARG: u32 = 0x8007_0057;
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`.
const E_INSUFFICIENT_BUFFER: u32 = 0x8007_007A;
const E_NOTIMPL: u32 = 0x8000_4001;
const E_POINTER: u32 = 0x8000_4003;

/// One `MinwineLog` line (D66).
fn log(parts: &[&[u8]]) {
    let mut buf = [0u8; 256];
    let mut n = 0;
    for &b in parts.iter().flat_map(|p| p.iter()) {
        if n < buf.len() {
            buf[n] = b;
            n += 1;
        }
    }
    let _ = ptr::gate_call(&RawCall::new(Sysno::MinwineLog, &[buf.as_ptr() as u64, n as u64]));
}

/// Lines already written, one bit per restriction row or attribute.
static NOTED: AtomicU32 = AtomicU32::new(0);

fn once(bit: u32) -> bool {
    NOTED.fetch_or(bit, Ordering::Relaxed) & bit == 0
}

/// A D376 restriction met, logged once per process and row.
fn restriction(row: &str, what: &str) {
    let bit = match row {
        "dwm-frame-rendering" => 1,
        "dwm-transitions" => 2,
        "dwm-taskbar-preview" => 4,
        "dwm-backdrop" => 64,
        _ => 8,
    };
    if !once(bit) {
        return;
    }
    let detail: &[u8] = match bit {
        1 => b"the compositor draws the window frame; no protocol sets its colours or rendering (D437)",
        2 => b"window transitions are the compositor's; no protocol turns them off (D437)",
        4 => b"no protocol offers taskbar thumbnails or peek (D437)",
        64 => b"no protocol gives a window a backdrop material behind its surface (D599)",
        _ => {
            b"the compositor draws the window frame outside the window's surface; the client area is shown as \
               drawn (D437)"
        }
    };
    log(&[b"restriction ", row.as_bytes(), b" absent (protocol): ", what.as_bytes(), b" asked; ", detail]);
}

/// `HRESULT DwmSetWindowAttribute(HWND, DWORD dwAttribute, LPCVOID
/// pvAttribute, DWORD cbAttribute)`, as 10.0.26100 answers (D437, D599): a
/// window that does not exist is E_HANDLE; a buffer smaller than a RECT
/// for the two bounds attributes (and a DWORD for 40) is
/// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`; an attribute that
/// cannot be set (one only DwmGetWindowAttribute takes, an unknown one), a
/// NULL value, a size other than 4 or a value out of range is
/// E_INVALIDARG. The attributes are not kept: none has an effect here and
/// minwine has no DwmGetWindowAttribute.
#[unsafe(no_mangle)]
pub extern "system" fn DwmSetWindowAttribute(hwnd: u64, attribute: u32, value: u64, size: u32) -> u32 {
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    if value == 0 {
        return E_INVALIDARG;
    }
    let name = dwm::name(attribute).unwrap_or("");
    match dwm::set_attribute(attribute, size, || ptr::read_u32(value)) {
        Err(Refusal::InvalidArg) => E_INVALIDARG,
        Err(Refusal::TooSmall) => E_INSUFFICIENT_BUFFER,
        Ok(Effect::None) => S_OK,
        Ok(Effect::Restriction(row)) => {
            restriction(row, name);
            S_OK
        }
        Ok(Effect::NotImplemented) => {
            // DWMWA_CLOAK (13), DWMWA_PASSIVE_UPDATE_MODE (16) or 39.
            let bit = match attribute {
                13 => 16,
                16 => 32,
                _ => 128,
            };
            if once(bit) {
                log(&[b"dwmapi: DwmSetWindowAttribute: ", name.as_bytes(), b" is not implemented (D437, D599)"]);
            }
            E_NOTIMPL
        }
    }
}

/// `HRESULT DwmExtendFrameIntoClientArea(HWND, const MARGINS *)`: S_OK, as
/// with composition on; margins other than zero are a restriction, since
/// the frame is the compositor's (D437). A window that does not exist is
/// E_HANDLE, NULL margins E_INVALIDARG.
#[unsafe(no_mangle)]
pub extern "system" fn DwmExtendFrameIntoClientArea(hwnd: u64, margins: u64) -> u32 {
    if im::IsWindow(hwnd) == 0 {
        return E_HANDLE;
    }
    if margins == 0 {
        return E_INVALIDARG;
    }
    let m = [0u64, 4, 8, 12].map(|o| ptr::read_u32(margins + o) as i32);
    if dwm::extends_frame(m) {
        restriction("dwm-frame-extend", "DwmExtendFrameIntoClientArea");
    }
    S_OK
}

/// `HRESULT DwmGetColorizationColor(DWORD *pcrColorization, BOOL
/// *pfOpaqueBlend)`: 10.0.26100's default theme colour, 0xE3006FC4, with
/// an opaque blend (D606, amending D437's 0xC40078D7); a NULL output is
/// E_POINTER.
#[unsafe(no_mangle)]
pub extern "system" fn DwmGetColorizationColor(color: u64, opaque: u64) -> u32 {
    if color == 0 || opaque == 0 {
        return E_POINTER;
    }
    let (c, o) = dwm::COLORIZATION;
    ptr::write_u32(color, c);
    ptr::write_u32(opaque, u32::from(o));
    S_OK
}
