//! Original imm32 (M9 Task 27, D410, D417): the IMM functions over input
//! contexts the host keeps (window-bridge operation 106). The rules are
//! the `imm-*` lines of `m9_keyboard_probe` runs r2 and r3; what needs
//! Windows' text services answers as D410's restriction rows say.
#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

mod context;
mod handle;
mod imports;

use guest_common::field;
use guest_common::message::LResult;
use guest_common::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut};
use nt_types::abi::{CandidateForm, CompositionForm, LogFontA, LogFontW, Point};
use nt_types::window::imm::{self as sel, LockedImc};

use context::{INVALID_HANDLE, MODE_CHILDREN, MODE_DEFAULT, MODE_SKIP_NONE};
use handle::{HImc, Hkl, Hwnd};
use imports as im;

guest_common::dll_entry!();

guest_common::explicit_allocators_only!();

const IACE_CHILDREN: u32 = 0x1;
const IACE_DEFAULT: u32 = 0x10;
const IACE_IGNORENOCONTEXT: u32 = 0x20;
const SYSTEM_CP: u32 = 1252;
const NI_COMPOSITIONSTR: u32 = 0x15;
const CPS_COMPLETE: u32 = 0x1;
const CPS_CANCEL: u32 = 0x4;
const IGP_GETIMEVERSION: u32 = 0xFFFF_FFFC;
const IGP_PROPERTY: u32 = 0x4;
/// D410: IMEVER_0400 and IME_PROP_UNICODE | IME_PROP_AT_CARET (r2
/// `imm-property`).
const IME_VERSION: u32 = 0x40000;
const IME_PROPERTY: u32 = 0x90000;
/// GCS_* string indexes: their bytes convert in the A form.
const STRING_INDEXES: [u32; 4] = [0x1, 0x8, 0x200, 0x800];

/// One UTF-16 unit as one byte of the system code page (D408, D417).
fn to_byte(u: u16) -> u8 {
    let mut b = [0u8; 4];
    let n = im::WideCharToMultiByte(
        SYSTEM_CP,
        0,
        start_of(&[u]),
        1,
        start_of_mut(&mut b),
        4,
        GuestPtr::null(),
        GuestPtr::null(),
    );
    if n > 0 { b[0] } else { b'?' }
}

fn to_unit(b: u8) -> u16 {
    let mut w = [0u16; 2];
    let n = im::MultiByteToWideChar(SYSTEM_CP, 0, start_of(&[b]), 1, start_of_mut(&mut w), 2);
    if n > 0 { w[0] } else { u16::from(b) }
}

// ------------------------------------------------------------ contexts

/// `HIMC ImmGetContext(HWND)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetContext(hwnd: Hwnd) -> HImc {
    let context = HImc::of(hwnd);
    ptr::set_last_error(context.err().unwrap_or(0));
    context.unwrap_or_default()
}

/// `BOOL ImmReleaseContext(HWND, HIMC)`: TRUE whatever it is given, the last
/// error left alone (r2 `imm-release-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmReleaseContext(_hwnd: Hwnd, _ctx: HImc) -> u32 {
    1
}

/// `HIMC ImmCreateContext(void)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmCreateContext() -> HImc {
    let context = HImc::create();
    ptr::set_last_error(context.err().unwrap_or(0));
    context.unwrap_or_default()
}

/// `BOOL ImmDestroyContext(HIMC)`: a default context is refused with the last
/// error left alone (r2 `imm-destroy-default 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmDestroyContext(ctx: HImc) -> u32 {
    let destroyed = ctx.destroy();
    match destroyed {
        Ok(true) => ptr::set_last_error(0),
        Ok(false) => {}
        Err(e) => ptr::set_last_error(e),
    }
    u32::from(destroyed == Ok(true))
}

/// `HIMC ImmAssociateContext(HWND, HIMC)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmAssociateContext(hwnd: Hwnd, ctx: HImc) -> HImc {
    let previous = ctx.associate(hwnd, 0);
    ptr::set_last_error(previous.err().unwrap_or(0));
    previous.unwrap_or_default()
}

/// `BOOL ImmAssociateContextEx(HWND, HIMC, DWORD)`: IACE_DEFAULT restores the
/// default context, IACE_CHILDREN covers the descendants,
/// IACE_IGNORENOCONTEXT skips windows with none; other flags associate the
/// window alone (D417).
#[unsafe(no_mangle)]
pub extern "system" fn ImmAssociateContextEx(hwnd: Hwnd, ctx: HImc, flags: u32) -> u32 {
    let children = if flags & IACE_CHILDREN != 0 { MODE_CHILDREN } else { 0 };
    let mode = if flags & IACE_DEFAULT != 0 {
        MODE_DEFAULT | children
    } else if children != 0 && flags & IACE_IGNORENOCONTEXT != 0 {
        children | MODE_SKIP_NONE
    } else {
        children
    };
    let previous = ctx.associate(hwnd, mode);
    ptr::set_last_error(previous.err().unwrap_or(0));
    u32::from(previous.is_ok())
}

/// `HWND ImmGetDefaultIMEWnd(HWND)`: no default IME window (D410).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetDefaultIMEWnd(_hwnd: Hwnd) -> Hwnd {
    Hwnd::NULL
}

/// `LPINPUTCONTEXT ImmLockIMC(HIMC)`: the INPUTCONTEXT, in the program's own
/// layout, at the start of the block (D417).
#[unsafe(no_mangle)]
pub extern "system" fn ImmLockIMC(ctx: HImc) -> GuestPtr<LockedImc> {
    if ctx.is_null() { GuestPtr::null() } else { ctx.lock() }
}

/// `BOOL ImmUnlockIMC(HIMC)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmUnlockIMC(ctx: HImc) -> u32 {
    u32::from(!ctx.is_null() && ctx.unlock())
}

/// `DWORD ImmGetIMCLockCount(HIMC)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetIMCLockCount(ctx: HImc) -> u32 {
    if ctx.is_null() { 0 } else { ctx.lock_count() }
}

// ------------------------------------------------------------ the stored state

/// `BOOL ImmGetCompositionWindow(HIMC, LPCOMPOSITIONFORM)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionWindow(ctx: HImc, form: GuestPtr<CompositionForm>) -> u32 {
    ctx.get(sel::GET_COMP_FORM, &[form.addr()])
}

/// `BOOL ImmSetCompositionWindow(HIMC, LPCOMPOSITIONFORM)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionWindow(ctx: HImc, form: GuestPtr<CompositionForm>) -> u32 {
    ctx.set(sel::SET_COMP_FORM, &[form.addr()])
}

/// `BOOL ImmGetCandidateWindow(HIMC, DWORD, LPCANDIDATEFORM)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateWindow(ctx: HImc, index: u32, form: GuestPtr<CandidateForm>) -> u32 {
    ctx.get(sel::GET_CAND_FORM, &[u64::from(index), form.addr()])
}

/// `BOOL ImmSetCandidateWindow(HIMC, LPCANDIDATEFORM)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCandidateWindow(ctx: HImc, form: GuestPtr<CandidateForm>) -> u32 {
    let index = if ctx.is_null() || form.is_null() { 0 } else { field!(form, CandidateForm.index).read() };
    ctx.set_candidate(sel::SET_CAND_FORM, &[form.addr()], index.min(31))
}

/// `BOOL ImmGetCompositionFontW(HIMC, LPLOGFONTW)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionFontW(ctx: HImc, font: GuestPtr<LogFontW>) -> u32 {
    ctx.get(sel::GET_FONT, &[font.addr()])
}

/// `BOOL ImmSetCompositionFontW(HIMC, LPLOGFONTW)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionFontW(ctx: HImc, font: GuestPtr<LogFontW>) -> u32 {
    ctx.set(sel::SET_FONT, &[font.addr()])
}

/// `BOOL ImmGetCompositionFontA(HIMC, LPLOGFONTA)`: LOGFONTW's fixed part,
/// then each of the 32 face units as a byte of the system code page (a NUL
/// as 0).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionFontA(ctx: HImc, font: GuestPtr<LogFontA>) -> u32 {
    let mut w = LogFontW::default();
    let r = ctx.get(sel::GET_FONT, &[GuestPtr::of(&mut w).addr()]);
    if r != 0 {
        font.write(LogFontA {
            height: w.height,
            width: w.width,
            escapement: w.escapement,
            orientation: w.orientation,
            weight: w.weight,
            italic: w.italic,
            underline: w.underline,
            strike_out: w.strike_out,
            char_set: w.char_set,
            out_precision: w.out_precision,
            clip_precision: w.clip_precision,
            quality: w.quality,
            pitch_and_family: w.pitch_and_family,
            face_name: w.face_name.map(|u| if u == 0 { 0 } else { to_byte(u) }),
        });
    }
    r
}

/// `BOOL ImmSetCompositionFontA(HIMC, LPLOGFONTA)`: LOGFONTW from the
/// program's LOGFONTA: its fixed part, then each of the 32 face bytes as a
/// unit (a NUL as 0).
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionFontA(ctx: HImc, font: GuestPtr<LogFontA>) -> u32 {
    if font.is_null() {
        return ctx.set(sel::SET_FONT, &[0]);
    }
    let a = font.read();
    let mut w = LogFontW {
        height: a.height,
        width: a.width,
        escapement: a.escapement,
        orientation: a.orientation,
        weight: a.weight,
        italic: a.italic,
        underline: a.underline,
        strike_out: a.strike_out,
        char_set: a.char_set,
        out_precision: a.out_precision,
        clip_precision: a.clip_precision,
        quality: a.quality,
        pitch_and_family: a.pitch_and_family,
        face_name: a.face_name.map(|b| if b == 0 { 0 } else { to_unit(b) }),
    };
    ctx.set(sel::SET_FONT, &[GuestPtr::of(&mut w).addr()])
}

/// `BOOL ImmGetOpenStatus(HIMC)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetOpenStatus(ctx: HImc) -> u32 {
    ctx.get(sel::GET_OPEN, &[])
}

/// `BOOL ImmSetOpenStatus(HIMC, BOOL)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetOpenStatus(ctx: HImc, open: u32) -> u32 {
    ctx.set(sel::SET_OPEN, &[u64::from(open != 0)])
}

/// `BOOL ImmGetConversionStatus(HIMC, LPDWORD, LPDWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetConversionStatus(ctx: HImc, conversion: GuestPtr<u32>, sentence: GuestPtr<u32>) -> u32 {
    ctx.get(sel::GET_CONVERSION, &[conversion.addr(), sentence.addr()])
}

/// `BOOL ImmSetConversionStatus(HIMC, DWORD, DWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetConversionStatus(ctx: HImc, conversion: u32, sentence: u32) -> u32 {
    ctx.set(sel::SET_CONVERSION, &[u64::from(conversion), u64::from(sentence)])
}

/// `BOOL ImmGetStatusWindowPos(HIMC, LPPOINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetStatusWindowPos(ctx: HImc, point: GuestPtr<Point>) -> u32 {
    ctx.get(sel::GET_STATUS, &[point.addr()])
}

/// `BOOL ImmSetStatusWindowPos(HIMC, LPPOINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetStatusWindowPos(ctx: HImc, point: GuestPtr<Point>) -> u32 {
    ctx.set(sel::SET_STATUS, &[point.addr()])
}

// ------------------------------------------------------------ strings

/// `LONG ImmGetCompositionStringW(HIMC, DWORD, LPVOID, DWORD)`: bytes;
/// IMM_ERROR_GENERAL (-2) for another index; a NULL context 0 with the last
/// error left alone (r2 `imm-compstr-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionStringW(ctx: HImc, index: u32, buffer: GuestPtr<u8>, length: u32) -> i32 {
    ctx.get(sel::GET_STRING, &[u64::from(index), buffer.addr(), u64::from(length)]) as i32
}

/// `LONG ImmGetCompositionStringA(HIMC, DWORD, LPVOID, DWORD)`: each UTF-16
/// unit of a string is one byte of the system code page, so the other answers
/// are the W form's (D417).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionStringA(ctx: HImc, index: u32, buffer: GuestPtr<u8>, length: u32) -> i32 {
    if !STRING_INDEXES.contains(&index) {
        return ImmGetCompositionStringW(ctx, index, buffer, length);
    }
    let copied = ctx.string(index).map(|units| {
        if buffer.is_null() || length == 0 {
            return units.len() as u32;
        }
        let out = GuestSlice::new(buffer, units.len().min(length as usize));
        for (i, &unit) in units.iter().take(out.len()).enumerate() {
            out.set(i, to_byte(unit));
        }
        out.len() as u32
    });
    ctx.got(copied) as i32
}

/// Setting the composition string is not supported (D410's row): FALSE.
fn set_string(ctx: HImc) -> u32 {
    ptr::set_last_error(if ctx.is_live() { 0 } else { INVALID_HANDLE });
    0
}

/// `BOOL ImmSetCompositionStringW(HIMC, DWORD, LPVOID, DWORD, LPVOID, DWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionStringW(
    ctx: HImc,
    _index: u32,
    _comp: GuestPtr<u8>,
    _comp_len: u32,
    _read: GuestPtr<u8>,
    _read_len: u32,
) -> u32 {
    set_string(ctx)
}

/// `BOOL ImmSetCompositionStringA(HIMC, DWORD, LPVOID, DWORD, LPVOID, DWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionStringA(
    ctx: HImc,
    _index: u32,
    _comp: GuestPtr<u8>,
    _comp_len: u32,
    _read: GuestPtr<u8>,
    _read_len: u32,
) -> u32 {
    set_string(ctx)
}

// ------------------------------------------------------------ candidates and conversions

/// No candidate list reaches minwine (D410's row): 0, the last error 0
/// for a live context.
fn no_list(ctx: HImc) -> u32 {
    if ctx.is_live() {
        ptr::set_last_error(0);
    }
    0
}

/// `DWORD ImmGetCandidateListW(HIMC, DWORD, LPCANDIDATELIST, DWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListW(ctx: HImc, _index: u32, _list: GuestPtr<u8>, _length: u32) -> u32 {
    no_list(ctx)
}

/// `DWORD ImmGetCandidateListA(HIMC, DWORD, LPCANDIDATELIST, DWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListA(ctx: HImc, _index: u32, _list: GuestPtr<u8>, _length: u32) -> u32 {
    no_list(ctx)
}

/// `DWORD ImmGetCandidateListCountW(HIMC, LPDWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListCountW(ctx: HImc, count: GuestPtr<u32>) -> u32 {
    if !count.is_null() {
        count.write(0);
    }
    no_list(ctx)
}

/// `DWORD ImmGetCandidateListCountA(HIMC, LPDWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListCountA(ctx: HImc, count: GuestPtr<u32>) -> u32 {
    ImmGetCandidateListCountW(ctx, count)
}

/// `DWORD ImmGetConversionListW(HKL, HIMC, LPCWSTR, LPCANDIDATELIST, DWORD, UINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetConversionListW(
    _hkl: Hkl,
    _ctx: HImc,
    _text: GuestPtr<u16>,
    _list: GuestPtr<u8>,
    _length: u32,
    _flag: u32,
) -> u32 {
    0
}

/// `DWORD ImmGetConversionListA(HKL, HIMC, LPCSTR, LPCANDIDATELIST, DWORD, UINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetConversionListA(
    _hkl: Hkl,
    _ctx: HImc,
    _text: GuestPtr<u8>,
    _list: GuestPtr<u8>,
    _length: u32,
    _flag: u32,
) -> u32 {
    0
}

// ------------------------------------------------------------ the engine

/// `BOOL ImmIsIME(HKL)`: TRUE for a loaded layout (D410).
#[unsafe(no_mangle)]
pub extern "system" fn ImmIsIME(hkl: Hkl) -> u32 {
    u32::from(hkl.is_loaded())
}

/// `DWORD ImmGetProperty(HKL, DWORD)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetProperty(_hkl: Hkl, index: u32) -> u32 {
    match index {
        IGP_GETIMEVERSION => IME_VERSION,
        IGP_PROPERTY => IME_PROPERTY,
        _ => 0,
    }
}

/// `BOOL ImmNotifyIME(HIMC, DWORD, DWORD, DWORD)`: NI_COMPOSITIONSTR with
/// CPS_COMPLETE or CPS_CANCEL is accepted, the rest refused; the last error
/// is 0 even for a NULL context (r2 `imm-notify-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmNotifyIME(ctx: HImc, action: u32, index: u32, _value: u32) -> u32 {
    let ok = ctx.is_live() && action == NI_COMPOSITIONSTR && matches!(index, CPS_COMPLETE | CPS_CANCEL);
    if ok {
        ctx.end_composition(index == CPS_COMPLETE);
    }
    ptr::set_last_error(0);
    u32::from(ok)
}

/// `UINT ImmGetIMEFileNameA(HKL, LPSTR, UINT)`
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetIMEFileNameA(_hkl: Hkl, _buffer: GuestPtr<u8>, _length: u32) -> u32 {
    0
}

/// `UINT ImmGetIMEFileNameW(HKL, LPWSTR, UINT)` (D905): 0 with the last
/// error left alone, as the A form answers (D410, r2 `imm-imefilename`):
/// minwine's layouts have no IME file (the W form's answer is inferred
/// from the A form's).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetIMEFileNameW(_hkl: Hkl, _buffer: GuestPtr<u16>, _length: u32) -> u32 {
    0
}

/// `UINT ImmGetDescriptionW(HKL, LPWSTR, UINT)` (D905): 0 with the last
/// error left alone. Learn: the description is an IME's; minwine's layouts
/// have no IME engine behind them (D410), so there is none to copy
/// (inferred, as ImmGetIMEFileNameA's observed 0).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetDescriptionW(_hkl: Hkl, _buffer: GuestPtr<u16>, _length: u32) -> u32 {
    0
}

/// `LRESULT ImmEscapeW(HKL, HIMC, UINT, LPVOID)`: 0 (D410's row).
#[unsafe(no_mangle)]
pub extern "system" fn ImmEscapeW(_hkl: Hkl, _ctx: HImc, _escape: u32, _data: GuestPtr<u8>) -> LResult {
    LResult::ZERO
}
