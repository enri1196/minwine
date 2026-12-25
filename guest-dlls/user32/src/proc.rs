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

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr};
use controls::boxtext::{self, Text};
use controls::edittext::{self, EM_GETLINE, EM_REPLACESEL, EM_SETPASSWORDCHAR};
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{CreateStructW, ExceptionRecord, disposition as disp};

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
pub(crate) extern "system" fn fatal_handler(record: Ptr, _frame: Ptr, _context: Ptr, _dc: Ptr) -> u32 {
    let record = nt_types::wide(record);
    let _frame = nt_types::wide(_frame);
    let _context = nt_types::wide(_context);
    let _dc = nt_types::wide(_dc);
    if field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_flags).read()
        & ExceptionRecord::UNWIND
        != 0
    {
        return disp::CONTINUE_SEARCH;
    }
    k::NtTerminateProcess(u64::MAX, FATAL_CALLBACK);
    disp::CONTINUE_SEARCH
}

/// An exception leaves a timer procedure: unwound and dropped.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) extern "system" fn swallow_handler(record: Ptr, frame: Ptr, context: Ptr, _dc: Ptr) -> u32 {
    let record = nt_types::wide(record);
    let frame = nt_types::wide(frame);
    let context = nt_types::wide(context);
    let _dc = nt_types::wide(_dc);
    if field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_flags).read()
        & ExceptionRecord::UNWIND
        != 0
    {
        return disp::CONTINUE_SEARCH;
    }
    let code = field!(GuestPtr::<ExceptionRecord>::new(record), ExceptionRecord.exception_code).read();
    #[cfg(target_arch = "x86")]
    {
        let _ = context;
        k::RtlUnwind(frame, 0, record, 0);
        ptr::guarded_caught32(frame, code)
    }
    #[cfg(not(target_arch = "x86"))]
    {
        k::RtlUnwindEx(frame, ptr::caught_landing(), record, u64::from(code), context, 0);
        disp::CONTINUE_SEARCH
    }
}

/// `f(a, b, c, d)` under `guard`.
pub fn call4(guard: Guard, f: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    if guard == Guard::None {
        return ptr::call4(f, a, b, c, d);
    }
    ptr::guarded_call4(guard == Guard::Fatal, f, a, b, c, d).unwrap_or(0)
}

// ------------------------------------------------------------ text

/// A zeroed process-heap block of `size` bytes (at least 2, so an empty
/// string's NUL fits), freed on drop.
pub fn buf(size: u64) -> Option<HeapBlock> {
    HeapBlock::new_zeroed(size.max(2))
}

/// An ANSI (code page `CP_ACP`) string as a new NUL-terminated UTF-16
/// string.
pub fn a_to_w(s: u64) -> Option<HeapBlock> {
    let n = ptr::strlen(s) as i32 + 1;
    let units = k::MultiByteToWideChar(0, 0, s, n, 0, 0).max(1);
    let b = buf(2 * units as u64)?;
    k::MultiByteToWideChar(0, 0, s, n, b.addr(), units);
    Some(b)
}

/// A copy of a NUL-terminated UTF-16 string.
pub fn w_copy(s: u64) -> Option<HeapBlock> {
    let n = ptr::wcslen(s) as u64 + 1;
    let b = buf(2 * n)?;
    ptr::copy(b.addr(), s, 2 * n);
    Some(b)
}

/// A UTF-16 string as a new NUL-terminated ANSI string (`?` for what the
/// code page lacks, run r1 aw-create-w-of-a).
pub fn w_to_a(s: u64) -> Option<HeapBlock> {
    let n = ptr::wcslen(s) as i32 + 1;
    let bytes = k::WideCharToMultiByte(0, 0, s, n, 0, 0, 0, 0).max(1);
    let b = buf(bytes as u64)?;
    k::WideCharToMultiByte(0, 0, s, n, b.addr(), bytes, 0, 0);
    Some(b)
}

/// The first `max` characters of the UTF-16 or ANSI text at `s`, up to a
/// NUL, as a new string of the other character set (ANSI for `to_ansi`).
pub fn text_of(s: u64, max: u64, to_ansi: bool) -> Option<HeapBlock> {
    let unit = if to_ansi { 2 } else { 1 };
    let ended = |i: u64| {
        if to_ansi {
            GuestPtr::<u16>::new(s).add(i as usize).read() == 0
        } else {
            GuestPtr::<u8>::new(s).add(i as usize).read() == 0
        }
    };
    let n = (0..max).find(|&i| ended(i)).unwrap_or(max);
    let b = buf(unit * (n + 1))?;
    ptr::copy(b.addr(), s, unit * n);
    if to_ansi { w_to_a(b.addr()) } else { a_to_w(b.addr()) }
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
/// and r4 cp-*-sendw-imechar-to-a-3042: `?`), and an edit control's password
/// character (inferred, D1104).
fn is_char(m: u32) -> bool {
    matches!(m, WM_CHAR | WM_DEADCHAR | WM_SYSCHAR | WM_SYSDEADCHAR | WM_IME_CHAR | EM_SETPASSWORDCHAR)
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
/// CREATESTRUCT (run r1, the aw family), a list box's or combo box's
/// strings, buffers and lengths ([`box_text`]), and an edit control's string
/// and line buffer (D1104). Other messages pass unchanged.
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
        WM_GETTEXT if lp != 0 => get_text(guard, proc, hwnd, wp, lp, to_ansi),
        EM_GETLINE if lp > 0xFFFF => edit_line(lp, to_ansi, |lp| call4(guard, proc, hwnd, u64::from(msg), wp, lp)),
        _ => {
            let call = |msg: u32, wp, lp| call4(guard, proc, hwnd, u64::from(msg), wp, lp);
            match box_text(hwnd, msg) {
                Some(Text::Out { length }) if lp > 0xFFFF => box_get_text(msg, length, wp, lp, to_ansi, call),
                Some(Text::Length { text }) => box_text_length(msg, text, wp, lp, to_ansi, call),
                _ => with_text(hwnd, msg, wp, lp, to_ansi, |wp, lp| call(msg, wp, lp)),
            }
        }
    }
}

/// The text of a list box's or combo box's message, by its number and
/// `hwnd`'s style: a program's class around the system's has a name of its own,
/// and the numbers below WM_USER are the system's (Learn, WM_USER).
fn box_text(hwnd: u64, msg: u32) -> Option<Text> {
    boxtext::text_of(msg, || crate::controls::style_of(hwnd))
}

/// `f` with a copy of the string at `s` converted to ANSI (`to_ansi`) or
/// Unicode from the other; `no_memory` and no call when there is none for it.
pub fn with_string(s: u64, to_ansi: bool, no_memory: u64, f: impl FnOnce(u64) -> u64) -> u64 {
    match if to_ansi { w_to_a(s) } else { a_to_w(s) } {
        Some(b) => f(b.addr()),
        None => no_memory,
    }
}

/// `f` with a message's parameters whose text goes in converted to ANSI
/// (`to_ansi`) or Unicode from the other: WM_SETTEXT's string (0 and no call
/// when there is no memory for it), the character messages' WPARAM, the
/// names of WM_NCCREATE's and WM_CREATE's CREATESTRUCT, the string of a list
/// box's, combo box's or edit control's message (a number is none). Other
/// messages' parameters pass unchanged.
pub fn with_text(hwnd: u64, msg: u32, wp: u64, lp: u64, to_ansi: bool, f: impl FnOnce(u64, u64) -> u64) -> u64 {
    match msg {
        WM_SETTEXT if lp != 0 => with_string(lp, to_ansi, 0, |s| f(wp, s)),
        WM_NCCREATE | WM_CREATE if lp != 0 => with_names(lp, to_ansi, |cs| f(wp, cs)),
        crate::mdi::WM_MDICREATE if lp != 0 => crate::mdi::with_names(lp, to_ansi, |m| f(wp, m)),
        // EM_REPLACESEL has no answer: nothing to say without memory.
        EM_REPLACESEL if lp > 0xFFFF => with_string(lp, to_ansi, 0, |s| f(wp, s)),
        // The list box's own path, in UTF-16 always (D1314).
        m if controls::pointers::is_directory(m) && wp & nt_types::window::DIRECTORY_COPY != 0 => f(wp, lp),
        m => match box_text(hwnd, m) {
            Some(Text::In { no_memory }) if lp > 0xFFFF => with_string(lp, to_ansi, no_memory, |s| f(wp, s)),
            _ => f(convert_char(m, wp, to_ansi), lp),
        },
    }
}

/// Item `wp`'s text from a list box or combo box whose procedure `call`
/// reaches, as that procedure gives it (message `text`), in a buffer of the
/// `n` characters it says and a NUL; the error it answers, or LB_ERR without
/// memory.
fn box_item(text: u32, wp: u64, n: u64, to_ansi: bool, call: impl Fn(u32, u64, u64) -> u64) -> Result<HeapBlock, u64> {
    let unit = if to_ansi { 1 } else { 2 };
    if n > i32::MAX as u64 {
        return Err(boxtext::ERR);
    }
    let b = buf(unit * (n + 1)).ok_or(boxtext::ERR)?;
    let r = call(text, wp, b.addr());
    if (r as i64) < 0 { Err(r) } else { Ok(b) }
}

/// LB_GETTEXT and CB_GETLBTEXT (`msg`) across character sets. The caller's
/// buffer has no size: Learn has it hold the text and its NUL, so the text goes
/// in whole. The answer is its length in the caller's characters, "excluding the
/// terminating null character".
fn box_get_text(
    msg: u32,
    length: u32,
    wp: u64,
    lp: u64,
    to_ansi: bool,
    call: impl Fn(u32, u64, u64) -> u64 + Copy,
) -> u64 {
    let n = call(length, wp, 0);
    if (n as i64) < 0 {
        return n;
    }
    let item = match box_item(msg, wp, n, to_ansi, call) {
        Ok(b) => b,
        Err(e) => return e,
    };
    with_string(item.addr(), !to_ansi, boxtext::ERR, |s| {
        let (n, unit) = if to_ansi { (ptr::wcslen(s) as u64, 2) } else { (ptr::strlen(s) as u64, 1) };
        ptr::copy(lp, s, unit * (n + 1));
        n
    })
}

/// LB_GETTEXTLEN and CB_GETLBTEXTLEN (`msg`) across character sets: the
/// text's length in the caller's characters. Learn lets the answer be larger,
/// never smaller. A code page of single bytes has as many bytes as units, so the
/// procedure's own answer does; another one's text is asked for and measured.
fn box_text_length(
    msg: u32,
    text: u32,
    wp: u64,
    lp: u64,
    to_ansi: bool,
    call: impl Fn(u32, u64, u64) -> u64 + Copy,
) -> u64 {
    let n = call(msg, wp, lp);
    if n as i64 <= 0 || max_char_size() == 1 {
        return n;
    }
    let Ok(item) = box_item(text, wp, n, to_ansi, call) else { return n };
    let with_nul = if to_ansi {
        k::MultiByteToWideChar(0, 0, item.addr(), -1, 0, 0)
    } else {
        k::WideCharToMultiByte(0, 0, item.addr(), -1, 0, 0, 0, 0)
    };
    if with_nul > 0 { with_nul as u64 - 1 } else { n }
}

/// The most bytes a character of the process's ANSI code page takes.
fn max_char_size() -> u32 {
    // CPINFO, 20 bytes: MaxCharSize first.
    let mut info = [0u32; 5];
    k::GetCPInfo(0, ptr::addr_of(&mut info));
    info[0]
}

/// `f` with the address of a copy of the CREATESTRUCT at `lp`, its names
/// converted to ANSI (`to_ansi`) or Unicode from the other.
pub fn with_names(lp: u64, to_ansi: bool, f: impl FnOnce(u64) -> u64) -> u64 {
    let mut cs = GuestPtr::<CreateStructW>::new(lp).read();
    let conv = |p: u64| if to_ansi { w_to_a(p) } else { a_to_w(p) };
    let name_b = if cs.name != 0 { conv(nt_types::wide(cs.name)) } else { None };
    let class_b = if cs.class > 0xFFFF { conv(nt_types::wide(cs.class)) } else { None };
    if let Some(b) = &name_b {
        cs.name = nt_types::narrow(b.addr());
    }
    if let Some(b) = &class_b {
        cs.class = nt_types::narrow(b.addr());
    }
    // An MDI child's parameter is its MDICREATESTRUCT, with names of its own
    // (D1314).
    let mdi = cs.ex_style & crate::mdi::WS_EX_MDICHILD != 0
        && cs.create_params != 0
        && crate::mdi::is_client(nt_types::wide_s(cs.hwnd_parent));
    if mdi {
        return crate::mdi::with_names(nt_types::wide(cs.create_params), to_ansi, |m| {
            cs.create_params = nt_types::narrow(m);
            f(ptr::addr_of(&mut cs))
        });
    }
    f(ptr::addr_of(&mut cs))
}

/// EM_GETLINE across character sets, the buffer at `lp` with its size in its
/// first WORD: the line the procedure `call` reaches gives, converted, as many
/// whole characters as the buffer holds and no terminator; their number in the
/// caller's characters (D1104).
fn edit_line(lp: u64, to_ansi: bool, call: impl FnOnce(u64) -> u64) -> u64 {
    let max = ptr::read_u16(lp);
    let request = edittext::line_request(max, max_char_size(), to_ansi);
    let unit = if to_ansi { 1 } else { 2 };
    // Two bytes at least, for the WORD.
    let Some(line) = buf(unit * u64::from(request) + 2) else { return 0 };
    ptr::write_u16(line.addr(), request);
    let n = call(line.addr()).min(u64::from(request)) as i32;
    if n == 0 {
        return 0;
    }
    let max = usize::from(max);
    let wide = |at: u64, at_unit: usize| GuestPtr::<u16>::new(at).add(at_unit).read();
    if to_ansi {
        let units = k::MultiByteToWideChar(0, 0, line.addr(), n, 0, 0).max(0);
        let Some(w) = buf(2 * units as u64) else { return 0 };
        k::MultiByteToWideChar(0, 0, line.addr(), n, w.addr(), units);
        let fit = edittext::whole_characters(units as usize, max, |i| wide(w.addr(), i), |_, units| units);
        ptr::copy(lp, w.addr(), 2 * fit as u64);
        return fit as u64;
    }
    let bytes = |at: usize, units: i32| {
        k::WideCharToMultiByte(0, 0, line.addr() + 2 * at as u64, units, 0, 0, 0, 0).max(0) as usize
    };
    let fit = if bytes(0, n) <= max {
        n as usize
    } else {
        edittext::whole_characters(n as usize, max, |i| wide(line.addr(), i), |at, units| bytes(at, units as i32))
    };
    if fit == 0 {
        return 0;
    }
    k::WideCharToMultiByte(0, 0, line.addr(), fit as i32, lp, max as i32, 0, 0).max(0) as u64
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
    let Some(tmp) = buf(size + 2) else { return 0 };
    ptr::fill(tmp.addr(), size + 2, 0);
    let pass = if to_ansi { wp.saturating_mul(2) } else { wp };
    let r = call4(guard, proc, hwnd, u64::from(WM_GETTEXT), pass, tmp.addr());
    if to_ansi {
        // The ANSI text the procedure wrote, to the caller's UTF-16 buffer.
        let Some(w) = a_to_w(tmp.addr()) else { return r };
        let n = ptr::wcslen(w.addr()) as u64;
        let fit = n.min(wp);
        ptr::copy(lp, w.addr(), 2 * fit);
        if fit < wp {
            GuestPtr::<u16>::new(lp).add(fit as usize).write(0);
        }
    } else {
        let Some(a) = w_to_a(tmp.addr()) else { return r };
        let n = ptr::strlen(a.addr()) as u64;
        let fit = n.min(wp);
        ptr::copy(lp, a.addr(), fit);
        if fit < wp {
            GuestPtr::<u8>::new(lp).add(fit as usize).write(0);
        }
    }
    r
}
