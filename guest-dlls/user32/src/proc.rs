//! Calling window procedures (M9 Task 23): user32 calls every procedure in
//! guest code, converting text and character messages between the
//! caller's character set and the procedure's (D332), under the exception
//! policy of the path that calls it (run r2's fatal family):
//! - `DispatchMessage` and a send to a window of the calling thread call
//!   the procedure as a plain call: an exception reaches the caller's
//!   handlers (fatal 1, 2);
//! - sent work from another thread and the creation and destruction
//!   notifications arrive as Windows' kernel callbacks do: an exception
//!   leaving the procedure ends the process with
//!   `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (fatal 3, 4);
//! - a timer procedure's exception is swallowed (fatal 5).

use crate::imports as k;
use crate::ptr;
use nt_types::layout::{disposition as disp, exception_record as er};

pub const WM_CREATE: u32 = 0x01;
pub const WM_SETTEXT: u32 = 0x0C;
pub const WM_GETTEXT: u32 = 0x0D;
pub const WM_CHAR: u32 = 0x102;
pub const WM_DEADCHAR: u32 = 0x103;
pub const WM_SYSCHAR: u32 = 0x106;
pub const WM_SYSDEADCHAR: u32 = 0x107;
pub const WM_IME_CHAR: u32 = 0x286;
pub const WM_NCCREATE: u32 = 0x81;

/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION`.
const FATAL_CALLBACK: u32 = 0xC000_041D;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guard {
    /// A plain call.
    None,
    /// A callback Windows makes from the kernel: an exception ends the
    /// process.
    Fatal,
    /// A timer procedure: an exception is swallowed.
    Swallow,
}

/// An exception leaves a procedure Windows calls back from the kernel: the
/// process ends (run r2, fatal 3 and 4: exit code 0xC000041D, and the
/// receiver's own handler around its GetMessage loop never runs).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) extern "system" fn fatal_handler(record: u64, _frame: u64, _context: u64, _dc: u64) -> u32 {
    if ptr::read_u32(record + er::FLAGS as u64) & er::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    k::NtTerminateProcess(u64::MAX, FATAL_CALLBACK);
    disp::CONTINUE_SEARCH
}

/// An exception leaves a timer procedure: unwound and dropped.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) extern "system" fn swallow_handler(record: u64, frame: u64, context: u64, _dc: u64) -> u32 {
    if ptr::read_u32(record + er::FLAGS as u64) & er::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let code = ptr::read_u32(record + er::CODE as u64);
    k::RtlUnwindEx(frame, ptr::caught_landing(), record, u64::from(code), context, 0);
    disp::CONTINUE_SEARCH
}

/// `f(a, b, c, d)` under `guard`.
pub fn call4(guard: Guard, f: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    if guard == Guard::None {
        return ptr::call4(f, a, b, c, d);
    }
    ptr::guarded_call4(guard == Guard::Fatal, f, a, b, c, d).unwrap_or(0)
}

// ------------------------------------------------------------ text

/// A block of the process heap, freed when dropped.
pub struct Buf(pub u64);

impl Buf {
    pub fn new(size: u64) -> Option<Buf> {
        let p = k::RtlAllocateHeap(k::GetProcessHeap(), 8, size.max(2));
        (p != 0).then_some(Buf(p))
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        k::RtlFreeHeap(k::GetProcessHeap(), 0, self.0);
    }
}

/// An ANSI (code page `CP_ACP`) string as a new NUL-terminated UTF-16
/// string.
pub fn a_to_w(s: u64) -> Option<Buf> {
    let n = ptr::strlen(s) as i32 + 1;
    let units = k::MultiByteToWideChar(0, 0, s, n, 0, 0).max(1);
    let b = Buf::new(2 * units as u64)?;
    k::MultiByteToWideChar(0, 0, s, n, b.0, units);
    Some(b)
}

/// A copy of a NUL-terminated UTF-16 string.
pub fn w_copy(s: u64) -> Option<Buf> {
    let n = ptr::wcslen(s) as u64 + 1;
    let b = Buf::new(2 * n)?;
    ptr::copy(b.0, s, 2 * n);
    Some(b)
}

/// A UTF-16 string as a new NUL-terminated ANSI string (`?` for what the
/// code page lacks, run r1 aw-create-w-of-a).
pub fn w_to_a(s: u64) -> Option<Buf> {
    let n = ptr::wcslen(s) as i32 + 1;
    let bytes = k::WideCharToMultiByte(0, 0, s, n, 0, 0, 0, 0).max(1);
    let b = Buf::new(bytes as u64)?;
    k::WideCharToMultiByte(0, 0, s, n, b.0, bytes, 0, 0);
    Some(b)
}

/// The system ANSI code page: character messages and the keyboard
/// functions' A forms convert through it, not the process's (M9 Task 27,
/// D408: a manifest's `activeCodePage` does not change it).
pub const SYSTEM_CP: u32 = 1252;

/// One byte of the system code page as a UTF-16 unit.
pub fn byte_to_w(b: u8) -> u16 {
    let mut b = [b];
    let mut w = [0u16; 2];
    let n = k::MultiByteToWideChar(SYSTEM_CP, 0, ptr::addr_of(&mut b), 1, ptr::addr_of(&mut w), 2);
    if n > 0 { w[0] } else { u16::from(b[0]) }
}

/// One UTF-16 unit as a byte of the system code page, with its best fit,
/// `?` for a character it lacks (D408: U+3042 and each surrogate are `?`).
pub fn w_to_byte(u: u16) -> u8 {
    let mut w = [u];
    let mut b = [0u8; 4];
    let n = k::WideCharToMultiByte(SYSTEM_CP, 0, ptr::addr_of(&mut w), 1, ptr::addr_of(&mut b), 4, 0, 0);
    if n > 0 { b[0] } else { b'?' }
}

/// A character message's WPARAM, ANSI to Unicode: each of its two low
/// bytes converts through the system code page, the second into the high
/// word (D408, D420; run r1 aw-send-a-char-high-to-w: 0x1E9 is 0x100E9;
/// r2 and r4 cp-*-senda-to-w-82a0: 0x201A00A0, -a082: 0xA0201A).
pub fn char_a_to_w(wp: u64) -> u64 {
    let high = (wp >> 8) as u8;
    let high = if high == 0 { 0 } else { u64::from(byte_to_w(high)) };
    (high << 16) | u64::from(byte_to_w(wp as u8))
}

/// A character message's WPARAM, Unicode to ANSI through the system code
/// page (D408): `?` for a character it lacks (run r1,
/// aw-send-w-char-cjk-to-a).
pub fn char_w_to_a(wp: u64) -> u64 {
    // The high word back to its byte, as [`char_a_to_w`] made it: an ANSI
    // character message posted and retrieved as ANSI keeps its WPARAM
    // (r2 and r4 cp-*-defa-imechar-82a0: 0x82A0).
    let high = (wp >> 16) as u16;
    let high = if high == 0 { 0 } else { u64::from(w_to_byte(high)) };
    (high << 8) | u64::from(w_to_byte(wp as u16))
}

/// The messages whose WPARAM is a character (D408): WM_IME_CHAR too (r2
/// and r4 cp-*-sendw-imechar-to-a-3042: `?`).
fn is_char(m: u32) -> bool {
    matches!(m, WM_CHAR | WM_DEADCHAR | WM_SYSCHAR | WM_SYSDEADCHAR | WM_IME_CHAR)
}

/// Convert a posted message's character WPARAM for the retrieving
/// function's character set.
pub fn convert_char(m: u32, wp: u64, to_ansi: bool) -> u64 {
    if !is_char(m) {
        wp
    } else if to_ansi {
        char_w_to_a(wp)
    } else {
        char_a_to_w(wp)
    }
}

/// Call window procedure `proc` (Unicode or not) with a message whose text
/// is ANSI (`from_ansi`) or Unicode, converting what the character sets
/// change: WM_SETTEXT's string, WM_GETTEXT's buffer, the character
/// messages' WPARAM, the names of WM_NCCREATE's and WM_CREATE's
/// CREATESTRUCT (run r1, the aw family). Other messages pass unchanged.
#[allow(clippy::too_many_arguments)]
pub fn call_proc(
    guard: Guard,
    proc: u64,
    unicode: bool,
    hwnd: u64,
    msg: u32,
    wp: u64,
    lp: u64,
    from_ansi: bool,
) -> u64 {
    let to_ansi = !unicode;
    if to_ansi == from_ansi || proc == 0 {
        return call4(guard, proc, hwnd, u64::from(msg), wp, lp);
    }
    match msg {
        WM_SETTEXT if lp != 0 => {
            let Some(b) = (if to_ansi { w_to_a(lp) } else { a_to_w(lp) }) else { return 0 };
            call4(guard, proc, hwnd, u64::from(msg), wp, b.0)
        }
        WM_GETTEXT if lp != 0 => get_text(guard, proc, hwnd, wp, lp, to_ansi),
        // The Edit class's messages with text (D394): its string, its line
        // buffer and its password character, from an ANSI caller.
        m if from_ansi && crate::edit::is_edit_proc(proc) && m == crate::edit::EM_REPLACESEL && lp != 0 => {
            let Some(b) = a_to_w(lp) else { return 0 };
            call4(guard, proc, hwnd, u64::from(msg), wp, b.0)
        }
        m if from_ansi && crate::edit::is_edit_proc(proc) && m == crate::edit::EM_GETLINE && lp != 0 => {
            edit_line_a(guard, proc, hwnd, wp, lp)
        }
        m if from_ansi && crate::edit::is_edit_proc(proc) && m == crate::edit::EM_SETPASSWORDCHAR => {
            call4(guard, proc, hwnd, u64::from(msg), char_a_to_w(wp & 0xFF), lp)
        }
        m if is_char(m) => call4(guard, proc, hwnd, u64::from(msg), convert_char(m, wp, to_ansi), lp),
        WM_NCCREATE | WM_CREATE if lp != 0 => {
            // A copy of the CREATESTRUCT with its names converted.
            let mut cs = [0u8; 80];
            ptr::copy(ptr::addr_of(&mut cs), lp, 80);
            let conv = |p: u64| if to_ansi { w_to_a(p) } else { a_to_w(p) };
            let name = u64::from_le_bytes(cs[56..64].try_into().expect("8 bytes"));
            let class = u64::from_le_bytes(cs[64..72].try_into().expect("8 bytes"));
            let name_b = if name != 0 { conv(name) } else { None };
            let class_b = if class > 0xFFFF { conv(class) } else { None };
            if let Some(b) = &name_b {
                cs[56..64].copy_from_slice(&b.0.to_le_bytes());
            }
            if let Some(b) = &class_b {
                cs[64..72].copy_from_slice(&b.0.to_le_bytes());
            }
            call4(guard, proc, hwnd, u64::from(msg), wp, ptr::addr_of(&mut cs))
        }
        _ => call4(guard, proc, hwnd, u64::from(msg), wp, lp),
    }
}

/// EM_GETLINE from an ANSI caller: the line in UTF-16, then as many ANSI
/// bytes as the caller's buffer (its first word) holds; the bytes copied.
fn edit_line_a(guard: Guard, proc: u64, hwnd: u64, wp: u64, lp: u64) -> u64 {
    let max = u64::from(ptr::read_u16(lp));
    let Some(tmp) = Buf::new(2 * max + 4) else { return 0 };
    ptr::write_u16(tmp.0, max as u16);
    let n = call4(guard, proc, hwnd, u64::from(crate::edit::EM_GETLINE), wp, tmp.0);
    if n == 0 {
        return 0;
    }
    let bytes = k::WideCharToMultiByte(0, 0, tmp.0, n as i32, lp, max as i32, 0, 0);
    bytes.max(0) as u64
}

/// WM_GETTEXT across character sets (run r1): an ANSI procedure gets a
/// buffer of twice the units in bytes, a Unicode one the same count; the
/// text is converted into the caller's buffer as far as it fits, with a
/// terminator only if one fits, and the procedure's result is returned
/// unchanged.
fn get_text(guard: Guard, proc: u64, hwnd: u64, wp: u64, lp: u64, to_ansi: bool) -> u64 {
    // Either way the buffer holds 2 * wp bytes: wp UTF-16 units, or the
    // ANSI procedure's 2 * wp bytes.
    let size = wp.saturating_mul(2);
    let Some(tmp) = Buf::new(size + 2) else { return 0 };
    ptr::fill(tmp.0, size + 2, 0);
    let pass = if to_ansi { wp.saturating_mul(2) } else { wp };
    let r = call4(guard, proc, hwnd, u64::from(WM_GETTEXT), pass, tmp.0);
    if to_ansi {
        // The ANSI text the procedure wrote, to the caller's UTF-16 buffer.
        let Some(w) = a_to_w(tmp.0) else { return r };
        let n = ptr::wcslen(w.0) as u64;
        let fit = n.min(wp);
        ptr::copy(lp, w.0, 2 * fit);
        if fit < wp {
            ptr::write_u16(lp + 2 * fit, 0);
        }
    } else {
        let Some(a) = w_to_a(tmp.0) else { return r };
        let n = ptr::strlen(a.0) as u64;
        let fit = n.min(wp);
        ptr::copy(lp, a.0, fit);
        if fit < wp {
            ptr::write_u8(lp + fit, 0);
        }
    }
    r
}
