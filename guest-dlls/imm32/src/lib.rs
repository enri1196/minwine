//! Original imm32 (M9 Task 27, D410, D417): the IMM functions over input
//! contexts the host keeps (window-bridge operation 106). The rules are
//! the `imm-*` lines of `m9_keyboard_probe` runs r2 and r3; what needs
//! Windows' text services answers as D410's restriction rows say.
#![no_std]
#![allow(non_snake_case)]

use nt_types::Ptr;
use nt_types::SPtr;
mod imports;

use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use imports::{self as im, HeapBlock};
use nt_types::{
    RawCall, Sysno,
    abi::{CandidateForm, LogFontA, LogFontW},
    window::{
        self as op,
        imm::{self as sel, LockedImc},
    },
};

guest_common::dll_entry!();

const INVALID_HANDLE: u32 = 6;
const WM_IME_SETCONTEXT: u32 = 0x281;
const WM_IME_NOTIFY: u32 = 0x282;
const WM_IME_ENDCOMPOSITION: u32 = 0x10E;
const WM_IME_COMPOSITION: u32 = 0x10F;
/// GCS_RESULTSTR | GCS_RESULTCLAUSE | GCS_RESULTREADCLAUSE (D410).
const RESULT_FLAGS: u64 = 0x1C00;
const ISC_SHOWUIALL: u64 = 0xC000_000F;
const IMN_SETCANDIDATEPOS: u32 = 9;
/// The setters' notification bits (`imm::imn`): 6 to 0xC.
const IMN_FIRST: u32 = 6;
const IMN_LAST: u32 = 0xC;
const IACE_CHILDREN: u32 = 0x1;
const IACE_DEFAULT: u32 = 0x10;
const IACE_IGNORENOCONTEXT: u32 = 0x20;
/// ASSOCIATE's mode bits (`nt_types::window::imm::ASSOCIATE`).
const MODE_DEFAULT: u64 = 1;
const MODE_CHILDREN: u64 = 2;
const MODE_SKIP_NONE: u64 = 4;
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

/// One bridge call: the value and the Win32 error (0 for none).
fn bridge(selector: u64, args: &[u64]) -> (u64, u32) {
    let mut request = op::WindowCall::default();
    request.args[0] = selector;
    request.args[1..1 + args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::IMM), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != nt_types::NtStatus::SUCCESS {
        return (0, 998);
    }
    (result.value, result.error)
}

/// Free a context's INPUTCONTEXT block the host hands back (1 or 0: none
/// to free).
fn free_locked(v: u64) {
    if v > 1 {
        // `ImmLockIMC`'s block, the context's until now.
        drop(HeapBlock::from_raw(v));
    }
}

/// Whether `ctx` is a live context (no error touched).
fn live(ctx: u64) -> bool {
    ctx != 0 && bridge(sel::LOCK_COUNT, &[ctx]).1 == 0
}

/// A getter (D417): a live context sets the last error to 0; a NULL or
/// dead one leaves it.
fn getter(selector: u64, args: &[u64]) -> u64 {
    let (v, e) = bridge(selector, args);
    match e {
        0 => {
            ptr::set_last_error(0);
            v
        }
        INVALID_HANDLE => 0,
        e => {
            ptr::set_last_error(e);
            0
        }
    }
}

/// A setter (D417): ERROR_INVALID_HANDLE for a NULL or dead context; a
/// refusal (0) leaves the last error; else 0 and the notifications.
fn setter(selector: u64, ctx: u64, args: &[u64], cand_index: u32) -> u32 {
    let mut v = [0u64; 4];
    v[0] = ctx;
    v[1..1 + args.len()].copy_from_slice(args);
    let (r, e) = bridge(selector, &v[..1 + args.len()]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if r == 0 {
        return 0;
    }
    ptr::set_last_error(0);
    notify(ctx, r as u32, cand_index);
    1
}

/// WM_IME_NOTIFY for each bit of a setter's answer, to the context's
/// window (D410, D417).
fn notify(ctx: u64, mask: u32, cand_index: u32) {
    if mask >> IMN_FIRST == 0 {
        return;
    }
    let (window, e) = bridge(sel::WINDOW, &[ctx]);
    if e != 0 || window == 0 {
        return;
    }
    for n in IMN_FIRST..=IMN_LAST {
        if mask & (1 << n) != 0 {
            let lp = if n == IMN_SETCANDIDATEPOS { 1u64 << cand_index } else { 0 };
            im::SendMessageW(window, WM_IME_NOTIFY, u64::from(n), lp);
        }
    }
    ptr::set_last_error(0);
}

/// One UTF-16 unit as one byte of the system code page (D408, D417).
fn to_byte(u: u16) -> u8 {
    let w = [u];
    let mut b = [0u8; 4];
    let n = im::WideCharToMultiByte(SYSTEM_CP, 0, w.as_ptr() as u64, 1, b.as_mut_ptr() as u64, 4, 0, 0);
    if n > 0 { b[0] } else { b'?' }
}

fn to_unit(b: u8) -> u16 {
    let s = [b];
    let mut w = [0u16; 2];
    let n = im::MultiByteToWideChar(SYSTEM_CP, 0, s.as_ptr() as u64, 1, w.as_mut_ptr() as u64, 2);
    if n > 0 { w[0] } else { u16::from(b) }
}

// ------------------------------------------------------------ contexts

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetContext(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let (v, e) = bridge(sel::GET_CONTEXT, &[hwnd]);
    ptr::set_last_error(e);
    if e == 0 { v } else { 0 }
}

/// TRUE whatever it is given, the last error left alone (r2
/// `imm-release-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmReleaseContext(_hwnd: SPtr, _ctx: Ptr) -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmCreateContext() -> u64 {
    let (v, e) = bridge(sel::CREATE, &[]);
    ptr::set_last_error(e);
    if e == 0 { v } else { 0 }
}

/// A default context is refused with the last error left alone (r2
/// `imm-destroy-default 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmDestroyContext(ctx: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let (v, e) = bridge(sel::DESTROY, &[ctx]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if v == 0 {
        return 0;
    }
    free_locked(v);
    ptr::set_last_error(0);
    1
}

/// WM_IME_SETCONTEXT(0) then (1) to the focus window when the call covers
/// it, whether anything changed or not (r2 `imm-associateex-trace`).
fn associate(hwnd: u64, ctx: u64, mode: u64) -> Option<u64> {
    let (previous, e) = bridge(sel::ASSOCIATE, &[hwnd, ctx, mode]);
    if e != 0 {
        ptr::set_last_error(e);
        return None;
    }
    let focus = im::GetFocus();
    if focus != 0 && (focus == hwnd || (mode & MODE_CHILDREN != 0 && im::IsChild(hwnd, focus) != 0)) {
        im::SendMessageW(focus, WM_IME_SETCONTEXT, 0, ISC_SHOWUIALL);
        im::SendMessageW(focus, WM_IME_SETCONTEXT, 1, ISC_SHOWUIALL);
    }
    ptr::set_last_error(0);
    Some(previous)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmAssociateContext(hwnd: SPtr, ctx: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let ctx = nt_types::wide(ctx);
    associate(hwnd, ctx, 0).unwrap_or(0)
}

/// IACE_DEFAULT restores the default context, IACE_CHILDREN covers the
/// descendants, IACE_IGNORENOCONTEXT skips windows with none; other flags
/// associate the window alone (D417).
#[unsafe(no_mangle)]
pub extern "system" fn ImmAssociateContextEx(hwnd: SPtr, ctx: Ptr, flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let ctx = nt_types::wide(ctx);
    let children = if flags & IACE_CHILDREN != 0 { MODE_CHILDREN } else { 0 };
    let mode = if flags & IACE_DEFAULT != 0 {
        MODE_DEFAULT | children
    } else if children != 0 && flags & IACE_IGNORENOCONTEXT != 0 {
        children | MODE_SKIP_NONE
    } else {
        children
    };
    u32::from(associate(hwnd, ctx, mode).is_some())
}

/// No default IME window (D410).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetDefaultIMEWnd(_hwnd: SPtr) -> u64 {
    0
}

/// ImmLockIMC: the INPUTCONTEXT in a block of this process's heap, kept
/// current by the host while locked (D417).
#[unsafe(no_mangle)]
pub extern "system" fn ImmLockIMC(ctx: Ptr) -> u64 {
    let ctx = nt_types::wide(ctx);
    if ctx == 0 {
        return 0;
    }
    // D696: 608 bytes, the host's to write, the program's to read.
    let Some(block) = HeapBlock::new_zeroed(size_of::<LockedImc>() as u64) else { return 0 };
    let (v, e) = bridge(sel::LOCK, &[ctx, block.addr()]);
    if e != 0 {
        return 0;
    }
    if v == block.addr() {
        // The context's until its last unlock or its destruction.
        let _ = block.into_raw();
    }
    v
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmUnlockIMC(ctx: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    if ctx == 0 {
        return 0;
    }
    let (v, e) = bridge(sel::UNLOCK, &[ctx]);
    if e != 0 || v == 0 {
        return 0;
    }
    free_locked(v);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetIMCLockCount(ctx: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    if ctx == 0 {
        return 0;
    }
    let (v, e) = bridge(sel::LOCK_COUNT, &[ctx]);
    if e != 0 { 0 } else { v as u32 }
}

// ------------------------------------------------------------ the stored state

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionWindow(ctx: Ptr, form: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let form = nt_types::wide(form);
    getter(sel::GET_COMP_FORM, &[ctx, form]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionWindow(ctx: Ptr, form: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let form = nt_types::wide(form);
    setter(sel::SET_COMP_FORM, ctx, &[form], 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateWindow(ctx: Ptr, index: u32, form: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let form = nt_types::wide(form);
    getter(sel::GET_CAND_FORM, &[ctx, u64::from(index), form]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCandidateWindow(ctx: Ptr, form: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let form = nt_types::wide(form);
    let index = if form != 0 && ctx != 0 { field!(GuestPtr::new(form), CandidateForm.index).read() } else { 0 };
    setter(sel::SET_CAND_FORM, ctx, &[form], index.min(31))
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionFontW(ctx: Ptr, font: SPtr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let font = nt_types::wide_s(font);
    getter(sel::GET_FONT, &[ctx, font]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionFontW(ctx: Ptr, font: SPtr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let font = nt_types::wide_s(font);
    setter(sel::SET_FONT, ctx, &[font], 0)
}

/// LOGFONTA: LOGFONTW's fixed part, then each of the 32 face units as a
/// byte of the system code page (a NUL as 0).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionFontA(ctx: Ptr, font: SPtr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let font = nt_types::wide_s(font);
    let mut w = LogFontW::default();
    let r = getter(sel::GET_FONT, &[ctx, GuestPtr::of(&mut w).addr()]) as u32;
    if r != 0 {
        let mut a = LogFontA {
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
            face_name: [0; 32],
        };
        for (b, &u) in a.face_name.iter_mut().zip(&w.face_name) {
            *b = if u == 0 { 0 } else { to_byte(u) };
        }
        GuestPtr::new(font).write(a);
    }
    r
}

/// LOGFONTW from the program's LOGFONTA: its fixed part, then each of the
/// 32 face bytes as a unit (a NUL as 0).
#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionFontA(ctx: Ptr, font: SPtr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let font = nt_types::wide_s(font);
    let mut w = LogFontW::default();
    if font != 0 {
        let a: LogFontA = GuestPtr::new(font).read();
        w = LogFontW {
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
            face_name: [0; 32],
        };
        for (u, &b) in w.face_name.iter_mut().zip(&a.face_name) {
            *u = if b == 0 { 0 } else { to_unit(b) };
        }
    }
    let p = if font == 0 { 0 } else { GuestPtr::of(&mut w).addr() };
    setter(sel::SET_FONT, ctx, &[p], 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetOpenStatus(ctx: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    getter(sel::GET_OPEN, &[ctx]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetOpenStatus(ctx: Ptr, open: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    setter(sel::SET_OPEN, ctx, &[u64::from(open != 0)], 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetConversionStatus(ctx: Ptr, conversion: Ptr, sentence: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let conversion = nt_types::wide(conversion);
    let sentence = nt_types::wide(sentence);
    getter(sel::GET_CONVERSION, &[ctx, conversion, sentence]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetConversionStatus(ctx: Ptr, conversion: u32, sentence: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    setter(sel::SET_CONVERSION, ctx, &[u64::from(conversion), u64::from(sentence)], 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetStatusWindowPos(ctx: Ptr, point: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let point = nt_types::wide(point);
    getter(sel::GET_STATUS, &[ctx, point]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetStatusWindowPos(ctx: Ptr, point: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let point = nt_types::wide(point);
    setter(sel::SET_STATUS, ctx, &[point], 0)
}

// ------------------------------------------------------------ strings

/// ImmGetCompositionStringW: bytes; IMM_ERROR_GENERAL (-2) for another
/// index; a NULL context 0 with the last error left alone (r2
/// `imm-compstr-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionStringW(ctx: Ptr, index: u32, buffer: Ptr, length: u32) -> i32 {
    let ctx = nt_types::wide(ctx);
    let buffer = nt_types::wide(buffer);
    getter(sel::GET_STRING, &[ctx, u64::from(index), buffer, u64::from(length)]) as i32
}

/// ImmGetCompositionStringA: each UTF-16 unit of a string is one byte of
/// the system code page, so the other answers are the W form's (D417).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCompositionStringA(ctx: Ptr, index: u32, buffer: Ptr, length: u32) -> i32 {
    let ctx = nt_types::wide(ctx);
    let buffer = nt_types::wide(buffer);
    if !STRING_INDEXES.contains(&index) {
        return ImmGetCompositionStringW(nt_types::narrow(ctx), index, nt_types::narrow(buffer), length);
    }
    let size = getter(sel::GET_STRING, &[ctx, u64::from(index), 0, 0]) as i32;
    if size <= 0 {
        return size;
    }
    let units = size as u64 / 2;
    if buffer == 0 || length == 0 {
        return units as i32;
    }
    let Some(wide) = HeapBlock::new_zeroed(size as u64) else { return 0 };
    let w = wide.addr();
    getter(sel::GET_STRING, &[ctx, u64::from(index), w, size as u64]);
    let n = units.min(u64::from(length));
    let (src, dst) = (
        GuestSlice::<u16>::new(GuestPtr::new(w), n as usize),
        GuestSlice::<u8>::new(GuestPtr::new(buffer), n as usize),
    );
    for i in 0..n as usize {
        dst.set(i, to_byte(src.get(i)));
    }
    ptr::set_last_error(0);
    n as i32
}

/// Setting the composition string is not supported (D410's row): FALSE.
fn set_string(ctx: u64) -> u32 {
    if live(ctx) {
        ptr::set_last_error(0);
    } else {
        ptr::set_last_error(INVALID_HANDLE);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionStringW(ctx: Ptr, _i: u32, _c: Ptr, _cl: u32, _r: Ptr, _rl: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    set_string(ctx)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmSetCompositionStringA(ctx: Ptr, _i: u32, _c: Ptr, _cl: u32, _r: Ptr, _rl: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    set_string(ctx)
}

// ------------------------------------------------------------ candidates and conversions

/// No candidate list reaches minwine (D410's row): 0, the last error 0
/// for a live context.
fn no_list(ctx: u64) -> u32 {
    if live(ctx) {
        ptr::set_last_error(0);
    }
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListW(ctx: Ptr, _index: u32, _list: Ptr, _length: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    no_list(ctx)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListA(ctx: Ptr, _index: u32, _list: Ptr, _length: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    no_list(ctx)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListCountW(ctx: Ptr, count: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let count = nt_types::wide(count);
    if count != 0 {
        ptr::write_u32(count, 0);
    }
    no_list(ctx)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetCandidateListCountA(ctx: Ptr, count: Ptr) -> u32 {
    let ctx = nt_types::wide(ctx);
    let count = nt_types::wide(count);
    ImmGetCandidateListCountW(nt_types::narrow(ctx), nt_types::narrow(count))
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetConversionListW(_hkl: SPtr, _ctx: Ptr, _s: Ptr, _l: Ptr, _n: u32, _f: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetConversionListA(_hkl: SPtr, _ctx: Ptr, _s: Ptr, _l: Ptr, _n: u32, _f: u32) -> u32 {
    0
}

// ------------------------------------------------------------ the engine

#[unsafe(no_mangle)]
pub extern "system" fn ImmIsIME(hkl: SPtr) -> u32 {
    let hkl = nt_types::wide_s(hkl);
    let (v, e) = bridge(sel::IS_IME, &[hkl]);
    u32::from(e == 0 && v != 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetProperty(_hkl: SPtr, index: u32) -> u32 {
    match index {
        IGP_GETIMEVERSION => IME_VERSION,
        IGP_PROPERTY => IME_PROPERTY,
        _ => 0,
    }
}

/// NI_COMPOSITIONSTR with CPS_COMPLETE or CPS_CANCEL is accepted, the rest
/// refused; the last error is 0 even for a NULL context (r2
/// `imm-notify-*`). A running composition ends: the result (or nothing)
/// as WM_IME_COMPOSITION, then WM_IME_ENDCOMPOSITION (D418).
#[unsafe(no_mangle)]
pub extern "system" fn ImmNotifyIME(ctx: Ptr, action: u32, index: u32, _value: u32) -> u32 {
    let ctx = nt_types::wide(ctx);
    let ok = live(ctx) && action == NI_COMPOSITIONSTR && matches!(index, CPS_COMPLETE | CPS_CANCEL);
    if ok {
        let complete = index == CPS_COMPLETE;
        let (r, e) = bridge(sel::END, &[ctx, u64::from(complete)]);
        if e == 0 && r != 0 {
            let (window, e) = bridge(sel::WINDOW, &[ctx]);
            if e == 0 && window != 0 {
                let first = r - 1;
                let (wp, lp) = if complete && first != 0 { (first, RESULT_FLAGS) } else { (0, 0) };
                im::SendMessageW(window, WM_IME_COMPOSITION, wp, lp);
                im::SendMessageW(window, WM_IME_ENDCOMPOSITION, 0, 0);
            }
        }
    }
    ptr::set_last_error(0);
    u32::from(ok)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmGetIMEFileNameA(_hkl: SPtr, _buffer: Ptr, _length: u32) -> u32 {
    0
}

/// `UINT ImmGetIMEFileNameW(HKL, LPWSTR, UINT)` (D905): 0 with the last
/// error left alone, as the A form answers (D410, r2 `imm-imefilename`):
/// minwine's layouts have no IME file (the W form's answer is inferred
/// from the A form's).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetIMEFileNameW(_hkl: SPtr, _buffer: Ptr, _length: u32) -> u32 {
    0
}

/// `UINT ImmGetDescriptionW(HKL, LPWSTR, UINT)` (D905): 0 with the last
/// error left alone. Learn: the description is an IME's; minwine's layouts
/// have no IME engine behind them (D410), so there is none to copy
/// (inferred, as ImmGetIMEFileNameA's observed 0).
#[unsafe(no_mangle)]
pub extern "system" fn ImmGetDescriptionW(_hkl: SPtr, _buffer: Ptr, _length: u32) -> u32 {
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn ImmEscapeW(_hkl: SPtr, _ctx: Ptr, _escape: u32, _data: Ptr) -> u64 {
    0
}
