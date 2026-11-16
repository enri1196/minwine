//! Calling window procedures (M9 Task 23): user32 calls every procedure in
//! guest code, converting text and character messages between the
//! caller's character set and the procedure's (D3xx), under the exception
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
use guest_common::ptr;
use nt_types::layout::{disposition as disp, exception_record as er};

pub const WM_CREATE: u32 = 0x01;
pub const WM_SETTEXT: u32 = 0x0C;
pub const WM_GETTEXT: u32 = 0x0D;
pub const WM_CHAR: u32 = 0x102;
pub const WM_DEADCHAR: u32 = 0x103;
pub const WM_SYSCHAR: u32 = 0x106;
pub const WM_SYSDEADCHAR: u32 = 0x107;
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

#[cfg(windows)]
core::arch::global_asm!(
    r#"
    .text

    // u64 minwine_user32_call_fatal(u64 *args) and
    // u64 minwine_user32_call_swallow(u64 *args): args[0](args[1], ...,
    // args[4]) under a frame whose handler applies the policy. The
    // swallowing handler unwinds to minwine_user32_caught: args[5]
    // becomes 1 and the exception code is returned.
    .globl minwine_user32_call_fatal
    .def minwine_user32_call_fatal; .scl 2; .type 32; .endef
    .p2align 4
minwine_user32_call_fatal:
    .seh_proc minwine_user32_call_fatal
    .seh_handler {fatal}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, rcx
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc

    .globl minwine_user32_call_swallow
    .def minwine_user32_call_swallow; .scl 2; .type 32; .endef
    .p2align 4
minwine_user32_call_swallow:
    .seh_proc minwine_user32_call_swallow
    .seh_handler {swallow}, @except
    push rbx
    .seh_pushreg rbx
    sub rsp, 0x20
    .seh_stackalloc 0x20
    .seh_endprologue
    mov rbx, rcx
    mov rcx, [rbx + 8]
    mov rdx, [rbx + 16]
    mov r8, [rbx + 24]
    mov r9, [rbx + 32]
    call qword ptr [rbx]
    nop
    add rsp, 0x20
    pop rbx
    ret
    .globl minwine_user32_caught
minwine_user32_caught:
    mov qword ptr [rbx + 40], 1
    add rsp, 0x20
    pop rbx
    ret
    .seh_endproc
"#,
    fatal = sym fatal_handler,
    swallow = sym swallow_handler,
);

#[cfg(windows)]
unsafe extern "system" {
    fn minwine_user32_call_fatal(args: *mut [u64; 6]) -> u64;
    fn minwine_user32_call_swallow(args: *mut [u64; 6]) -> u64;
    fn minwine_user32_caught();
}

/// An exception leaves a procedure Windows calls back from the kernel: the
/// process ends (run r2, fatal 3 and 4: exit code 0xC000041D, and the
/// receiver's own handler around its GetMessage loop never runs).
#[cfg_attr(not(windows), allow(dead_code))]
extern "system" fn fatal_handler(record: u64, _frame: u64, _context: u64, _dc: u64) -> u32 {
    if ptr::read_u32(record + er::FLAGS as u64) & er::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    k::NtTerminateProcess(u64::MAX, FATAL_CALLBACK);
    disp::CONTINUE_SEARCH
}

/// An exception leaves a timer procedure: unwound and dropped.
#[cfg_attr(not(windows), allow(dead_code))]
extern "system" fn swallow_handler(record: u64, frame: u64, context: u64, _dc: u64) -> u32 {
    if ptr::read_u32(record + er::FLAGS as u64) & er::UNWIND != 0 {
        return disp::CONTINUE_SEARCH;
    }
    let code = ptr::read_u32(record + er::CODE as u64);
    k::RtlUnwindEx(frame, caught_landing(), record, u64::from(code), context, 0);
    disp::CONTINUE_SEARCH
}

#[cfg_attr(not(windows), allow(dead_code))]
fn caught_landing() -> u64 {
    #[cfg(windows)]
    {
        minwine_user32_caught as unsafe extern "system" fn() as usize as u64
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// `f(a, b, c, d)` under `guard`.
pub fn call4(guard: Guard, f: u64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    if guard == Guard::None {
        return ptr::call4(f, a, b, c, d);
    }
    #[cfg(windows)]
    {
        let mut args = [f, a, b, c, d, 0];
        // SAFETY: the stubs call `f` with the Win64 convention and four
        // register arguments, restore RBX and RSP, and return normally or
        // through their landing point; `f` is a window or timer procedure
        // the program registered, called under the guest-pointer contract.
        let r = unsafe {
            if guard == Guard::Fatal {
                minwine_user32_call_fatal(&mut args)
            } else {
                minwine_user32_call_swallow(&mut args)
            }
        };
        if args[5] != 0 { 0 } else { r }
    }
    #[cfg(not(windows))]
    {
        let _ = (f, a, b, c, d);
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    }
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

/// A UTF-16 string as a new NUL-terminated ANSI string (`?` for what the
/// code page lacks, run r1 aw-create-w-of-a).
pub fn w_to_a(s: u64) -> Option<Buf> {
    let n = ptr::wcslen(s) as i32 + 1;
    let bytes = k::WideCharToMultiByte(0, 0, s, n, 0, 0, 0, 0).max(1);
    let b = Buf::new(bytes as u64)?;
    k::WideCharToMultiByte(0, 0, s, n, b.0, bytes, 0, 0);
    Some(b)
}

/// A character message's WPARAM, ANSI to Unicode: the low byte converts;
/// the bits above it move up a byte (run r1, aw-send-a-char-high-to-w:
/// 0x1E9 is 0x100E9).
pub fn char_a_to_w(wp: u64) -> u64 {
    let mut b = [wp as u8];
    let mut w = [0u16; 2];
    let n = k::MultiByteToWideChar(0, 0, ptr::addr_of(&mut b), 1, ptr::addr_of(&mut w), 2);
    let c = if n > 0 { u64::from(w[0]) } else { wp & 0xFF };
    ((wp & !0xFF) << 8) | c
}

/// A character message's WPARAM, Unicode to ANSI: `?` for a character the
/// code page lacks (run r1, aw-send-w-char-cjk-to-a).
pub fn char_w_to_a(wp: u64) -> u64 {
    let mut w = [wp as u16];
    let mut b = [0u8; 4];
    let n = k::WideCharToMultiByte(0, 0, ptr::addr_of(&mut w), 1, ptr::addr_of(&mut b), 4, 0, 0);
    let c = if n > 0 { u64::from(b[0]) } else { u64::from(b'?') };
    ((wp >> 16) << 8) | c
}

fn is_char(m: u32) -> bool {
    matches!(m, WM_CHAR | WM_DEADCHAR | WM_SYSCHAR | WM_SYSDEADCHAR)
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
