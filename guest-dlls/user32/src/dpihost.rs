//! DPI beyond the thread's and window's awareness (D1314): the hosting
//! behaviour of threads and windows, the dialogs' behaviour on a DPI change,
//! the DPI of a process, and the point functions of Windows before 8.1.

use crate::ptr::GuestPtr;
use crate::query::{self, fail};
use crate::state::IsWindow;
use crate::{call_e, geometry, imports as k, station};
use nt_types::abi::{Point, Rect};
use nt_types::window::{self as op, dpi as sel, note};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;

fn dpi(args: &[u64]) -> u64 {
    call_e(op::DPI, args).0
}

/// DPI_HOSTING_BEHAVIOR's INVALID, DEFAULT and MIXED.
const HOSTING_INVALID: i32 = -1;
const HOSTING_MIXED: i32 = 1;

/// `DPI_HOSTING_BEHAVIOR SetThreadDpiHostingBehavior(DPI_HOSTING_BEHAVIOR)`:
/// the one before; an invalid value changes nothing and answers INVALID.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDpiHostingBehavior(value: i32) -> i32 {
    if !(0..=HOSTING_MIXED).contains(&value) {
        return HOSTING_INVALID;
    }
    dpi(&[sel::HOSTING, 1, value as u64]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDpiHostingBehavior() -> i32 {
    dpi(&[sel::HOSTING, 0]) as i32
}

/// `DPI_HOSTING_BEHAVIOR GetWindowDpiHostingBehavior(HWND)`: its thread's when
/// it was made.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDpiHostingBehavior(hwnd: SPtr) -> i32 {
    let (v, e) = query::note(wide_s(hwnd), note::DPI_HOSTING, 0, 0);
    if e != 0 { HOSTING_INVALID } else { v as i32 }
}

/// Learn: a window that is none is ERROR_INVALID_HANDLE, another process's
/// ERROR_ACCESS_DENIED; a bit past `known` in the mask is
/// ERROR_INVALID_PARAMETER (inferred).
fn set_behavior(hwnd: SPtr, which: u64, known: u32, mask: u32, values: u32) -> u32 {
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    if let Err(e) = station::own_window(wide_s(hwnd)) {
        return fail(e);
    }
    if mask & !known != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (_, e) = query::note(wide_s(hwnd), which, mask, values);
    if e != 0 { fail(e) } else { 1 }
}

fn behavior(hwnd: SPtr, which: u64) -> u32 {
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    query::note(wide_s(hwnd), which, 0, 0).0
}

/// DDC_DISABLE_ALL, DDC_DISABLE_RESIZE and DDC_DISABLE_CONTROL_RELAYOUT.
const DIALOG_FLAGS: u32 = 7;
/// DCDC_DISABLE_FONT_UPDATE and DCDC_DISABLE_RELAYOUT.
const CONTROL_FLAGS: u32 = 3;

/// `BOOL SetDialogDpiChangeBehavior(HWND, DIALOG_DPI_CHANGE_BEHAVIORS mask,
/// DIALOG_DPI_CHANGE_BEHAVIORS values)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetDialogDpiChangeBehavior(dialog: SPtr, mask: u32, values: u32) -> u32 {
    set_behavior(dialog, note::DIALOG_DPI, DIALOG_FLAGS, mask, values)
}

/// `DIALOG_DPI_CHANGE_BEHAVIORS GetDialogDpiChangeBehavior(HWND)`: 0 also for
/// a window that is none (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetDialogDpiChangeBehavior(dialog: SPtr) -> u32 {
    behavior(dialog, note::DIALOG_DPI)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDialogControlDpiChangeBehavior(control: SPtr, mask: u32, values: u32) -> u32 {
    set_behavior(control, note::CONTROL_DPI, CONTROL_FLAGS, mask, values)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDialogControlDpiChangeBehavior(control: SPtr) -> u32 {
    behavior(control, note::CONTROL_DPI)
}

/// `process` is this one, or NULL.
fn this_process(process: SPtr) -> Result<(), u32> {
    let p = wide_s(process);
    let id = if p == 0 || p == u64::MAX { k::GetCurrentProcessId() } else { k::GetProcessId(p) };
    match id {
        0 => Err(ERROR_INVALID_HANDLE),
        id if id == k::GetCurrentProcessId() => Ok(()),
        // Another process does not tell its awareness.
        _ => Err(ERROR_NOT_SUPPORTED),
    }
}

/// `UINT GetSystemDpiForProcess(HANDLE)`: the system DPI the process sees, 96
/// when it is unaware; NULL is GetDpiForSystem (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDpiForProcess(process: SPtr) -> u32 {
    if wide_s(process) == 0 {
        return geometry::GetDpiForSystem();
    }
    match this_process(process) {
        Ok(()) => dpi(&[sel::PROCESS_DPI]) as u32,
        Err(e) => fail(e),
    }
}

/// `DPI_AWARENESS_CONTEXT GetDpiAwarenessContextForProcess(HANDLE)`: the
/// process's default; NULL is this process.
#[unsafe(no_mangle)]
pub extern "system" fn GetDpiAwarenessContextForProcess(process: SPtr) -> u64 {
    match this_process(process) {
        Ok(()) => dpi(&[sel::PROCESS_CONTEXT]),
        Err(e) => u64::from(fail(e)),
    }
}

/// Learn, for both point functions: since Windows 8.1 they "no longer
/// transform points", they fail on a window that has 0 width or height, and
/// the point has to be inside the client area.
fn unconverted(hwnd: SPtr, pt: Ptr) -> u32 {
    if IsWindow(hwnd) == 0 {
        return fail(crate::query::ERROR_INVALID_WINDOW_HANDLE);
    }
    if wide(pt) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut r = Rect::default();
    crate::GetClientRect(hwnd, narrow(crate::ptr::addr_of(&mut r)));
    let p = GuestPtr::<Point>::new(wide(pt)).read();
    u32::from((0..r.right).contains(&p.x) && (0..r.bottom).contains(&p.y))
}

#[unsafe(no_mangle)]
pub extern "system" fn LogicalToPhysicalPoint(hwnd: SPtr, pt: Ptr) -> u32 {
    unconverted(hwnd, pt)
}

#[unsafe(no_mangle)]
pub extern "system" fn PhysicalToLogicalPoint(hwnd: SPtr, pt: Ptr) -> u32 {
    unconverted(hwnd, pt)
}

/// DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE.
const PER_MONITOR: u64 = -3i64 as u64;

/// `HWND WindowFromPhysicalPoint(POINT)`: WindowFromPoint for a point in
/// pixels, whatever the thread's awareness. Learn says of both that they do
/// not find a disabled window; WindowFromPoint's rules, from native runs, hold
/// for both here.
#[unsafe(no_mangle)]
pub extern "system" fn WindowFromPhysicalPoint(pt: u64) -> u64 {
    let old = geometry::SetThreadDpiAwarenessContext(narrow(PER_MONITOR));
    let h = crate::focus::WindowFromPoint(pt);
    geometry::SetThreadDpiAwarenessContext(narrow(old));
    h
}
