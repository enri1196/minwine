//! DPI beyond the thread's and window's awareness (D1314): the hosting
//! behaviour of threads and windows, the dialogs' behaviour on a DPI change,
//! the DPI of a process, and the point functions of Windows before 8.1.

use nt_types::abi::{Point, Rect};
use nt_types::window::{self as op, dpi as sel, note};

use crate::bridge::{OrLast, Win32, ask, fail};
use crate::handle::{DpiContext, Handle, Hwnd, PointArg};
use crate::ptr::GuestPtr;
use crate::query::note;
use crate::window::Window;
use crate::{geometry, imports as k, station};

/// DPI_HOSTING_BEHAVIOR's INVALID, DEFAULT and MIXED.
const HOSTING_INVALID: i32 = -1;
const HOSTING_MIXED: i32 = 1;

/// `DPI_HOSTING_BEHAVIOR SetThreadDpiHostingBehavior(DPI_HOSTING_BEHAVIOR)`:
/// the one before; an invalid value changes nothing and answers INVALID.
#[unsafe(no_mangle)]
pub extern "system" fn SetThreadDpiHostingBehavior(value: i32) -> i32 {
    const SET: bool = true;
    if !(0..=HOSTING_MIXED).contains(&value) {
        return HOSTING_INVALID;
    }
    ask(op::DPI, (sel::HOSTING, SET, value)).quiet()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetThreadDpiHostingBehavior() -> i32 {
    const SET: bool = false;
    ask(op::DPI, (sel::HOSTING, SET)).quiet()
}

/// `DPI_HOSTING_BEHAVIOR GetWindowDpiHostingBehavior(HWND)`: its thread's when
/// it was made.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDpiHostingBehavior(hwnd: Hwnd) -> i32 {
    note(hwnd, note::DPI_HOSTING, 0, 0).map_or(HOSTING_INVALID, |v| v as i32)
}

/// A window, and a dialog for a dialog's behaviour, or the error. Learn names
/// ERROR_INVALID_HANDLE for a window that is none, and Windows gives another
/// one (native run r2, D1419): user32's own (inferred). The same run refused
/// the dialogs' functions for a window that is no dialog; ERROR_WINDOW_NOT_DIALOG
/// is inferred.
fn asked(hwnd: Hwnd, which: u64) -> Result<(), Win32> {
    const WINDOW_NOT_DIALOG: Win32 = Win32(1420);
    hwnd.checked()?;
    if which == note::DIALOG_DPI && !crate::dialog::is_dialog(hwnd.wide()) { Err(WINDOW_NOT_DIALOG) } else { Ok(()) }
}

/// Learn: another process's window is ERROR_ACCESS_DENIED; a bit past `known`
/// in the mask is ERROR_INVALID_PARAMETER (inferred).
fn set_behavior(hwnd: Hwnd, which: u64, known: u32, mask: u32, values: u32) -> u32 {
    let set = || {
        asked(hwnd, which)?;
        station::own_window(hwnd.wide()).map_err(Win32)?;
        if mask & !known != 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        note(hwnd, which, mask, values).map(|_| ())
    };
    set().or_last()
}

fn behavior(hwnd: Hwnd, which: u64) -> u32 {
    asked(hwnd, which).and_then(|()| note(hwnd, which, 0, 0)).or_last()
}

/// DDC_DISABLE_ALL, DDC_DISABLE_RESIZE and DDC_DISABLE_CONTROL_RELAYOUT.
const DIALOG_FLAGS: u32 = 7;
/// DCDC_DISABLE_FONT_UPDATE and DCDC_DISABLE_RELAYOUT.
const CONTROL_FLAGS: u32 = 3;

/// `BOOL SetDialogDpiChangeBehavior(HWND, DIALOG_DPI_CHANGE_BEHAVIORS mask,
/// DIALOG_DPI_CHANGE_BEHAVIORS values)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetDialogDpiChangeBehavior(dialog: Hwnd, mask: u32, values: u32) -> u32 {
    set_behavior(dialog, note::DIALOG_DPI, DIALOG_FLAGS, mask, values)
}

/// `DIALOG_DPI_CHANGE_BEHAVIORS GetDialogDpiChangeBehavior(HWND)`: 0 also for
/// a window that is none (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetDialogDpiChangeBehavior(dialog: Hwnd) -> u32 {
    behavior(dialog, note::DIALOG_DPI)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDialogControlDpiChangeBehavior(control: Hwnd, mask: u32, values: u32) -> u32 {
    set_behavior(control, note::CONTROL_DPI, CONTROL_FLAGS, mask, values)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDialogControlDpiChangeBehavior(control: Hwnd) -> u32 {
    behavior(control, note::CONTROL_DPI)
}

/// `process` is this one, or NULL.
fn this_process(process: Handle) -> Result<(), Win32> {
    /// `GetCurrentProcess()`.
    const CURRENT: Handle = Handle::from_wide(u64::MAX);
    if process.is_null() || process == CURRENT {
        return Ok(());
    }
    match k::GetProcessId(process) {
        0 => Err(Win32::INVALID_HANDLE),
        id if id == k::GetCurrentProcessId() => Ok(()),
        // Another process does not tell its awareness.
        _ => Err(Win32::NOT_SUPPORTED),
    }
}

/// `UINT GetSystemDpiForProcess(HANDLE)`: the system DPI the process sees, 96
/// when it is unaware; NULL is GetDpiForSystem (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDpiForProcess(process: Handle) -> u32 {
    if process.is_null() {
        return geometry::GetDpiForSystem();
    }
    this_process(process).map(|()| ask(op::DPI, (sel::PROCESS_DPI,)).quiet::<u32>()).or_last()
}

/// `DPI_AWARENESS_CONTEXT GetDpiAwarenessContextForProcess(HANDLE)`: the
/// process's default; NULL is this process.
#[unsafe(no_mangle)]
pub extern "system" fn GetDpiAwarenessContextForProcess(process: Handle) -> DpiContext {
    this_process(process).map(|()| ask(op::DPI, (sel::PROCESS_CONTEXT,)).quiet::<DpiContext>()).or_last()
}

/// Learn, for both point functions: since Windows 8.1 they "no longer
/// transform points", they fail on a window that has 0 width or height, and
/// the point has to be inside the client area. It is a point of the screen:
/// native run r2 (D1419) refused (5, 6) for a window at (10, 20) (inferred from
/// that).
fn unconverted(hwnd: Hwnd, pt: GuestPtr<Point>) -> u32 {
    if !hwnd.is_valid() {
        return 0;
    }
    if pt.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let (mut r, mut p) = (Rect::default(), pt.read());
    crate::paint::GetClientRect(hwnd, GuestPtr::of(&mut r));
    geometry::ScreenToClient(hwnd.raw(), GuestPtr::of(&mut p).arg());
    u32::from((0..r.right).contains(&p.x) && (0..r.bottom).contains(&p.y))
}

#[unsafe(no_mangle)]
pub extern "system" fn LogicalToPhysicalPoint(hwnd: Hwnd, pt: GuestPtr<Point>) -> u32 {
    unconverted(hwnd, pt)
}

#[unsafe(no_mangle)]
pub extern "system" fn PhysicalToLogicalPoint(hwnd: Hwnd, pt: GuestPtr<Point>) -> u32 {
    unconverted(hwnd, pt)
}

/// `HWND WindowFromPhysicalPoint(POINT)`: WindowFromPoint for a point in
/// pixels, whatever the thread's awareness. Learn says of both that they do
/// not find a disabled window; WindowFromPoint's rules, from native runs, hold
/// for both here.
#[unsafe(no_mangle)]
pub extern "system" fn WindowFromPhysicalPoint(pt: PointArg) -> Hwnd {
    /// DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE.
    const PER_MONITOR: DpiContext = DpiContext::from_wide(-3i64 as u64);
    let set = |to: DpiContext| ask(op::DPI, (sel::SET_THREAD, to)).quiet::<DpiContext>();
    let old = set(PER_MONITOR);
    let h = crate::focus::WindowFromPoint(pt.raw());
    set(old);
    Hwnd::from_wide(h)
}
