//! What a window station or desktop answers, touch registration and window
//! display affinity (D905, Clair Obscur's imports).
//!
//! - The window stations and desktops themselves are in `desktop.rs` (D1317).
//! - No touch digitizer is modelled: a window may register for touch, and
//!   no WM_TOUCH or touch-input handle is ever made.
//! - A window's display affinity is kept and read back; minwine has no
//!   capture path another program could be kept from, so the value has
//!   nothing to act on.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;
use nt_types::SPtr;

use crate::imports as k;
use crate::ptr;
use crate::state::{GetWindowThreadProcessId, IsWindow};

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;

fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

// ------------------------------------------------------------ information

/// `BOOL GetUserObjectInformationW(HANDLE hObj, int nIndex, PVOID pvInfo,
/// DWORD nLength, LPDWORD lpnLengthNeeded)` (D905): of a window station or a
/// desktop (`desktop.rs`, D1317).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserObjectInformationW(h: SPtr, index: i32, info: Ptr, length: u32, needed: Ptr) -> u32 {
    let (h, info, needed) = (nt_types::wide_s(h), nt_types::wide(info), nt_types::wide(needed));
    crate::desktop::information(h, index as u32, info, length, needed, false)
}

// ------------------------------------------------------------ touch

/// `TWF_FINETOUCH`, `TWF_WANTPALM`.
const TWF_ALL: u32 = 0x1 | 0x2;

/// A window of this process, else the error: ERROR_INVALID_WINDOW_HANDLE
/// for no window (GetWindowThreadProcessId's), ERROR_ACCESS_DENIED for
/// another process's (inferred).
pub(crate) fn own_window(hwnd: u64) -> Result<(), u32> {
    let mut pid = 0u32;
    if GetWindowThreadProcessId(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut pid))) == 0 {
        return Err(ptr::last_error());
    }
    if pid != k::GetCurrentProcessId() {
        return Err(ERROR_ACCESS_DENIED);
    }
    Ok(())
}

/// `BOOL RegisterTouchWindow(HWND hwnd, ULONG ulFlags)` (D905): TRUE for a
/// window of this process with flags of `TWF_FINETOUCH` and
/// `TWF_WANTPALM` only (another bit ERROR_INVALID_PARAMETER, inferred).
/// The registration chooses WM_TOUCH over gesture messages; minwine has no
/// touch digitizer and sends neither, so nothing else changes.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterTouchWindow(hwnd: SPtr, flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if let Err(e) = own_window(hwnd) {
        return fail(e);
    }
    if flags & !TWF_ALL != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    // For IsTouchWindow (D1317).
    crate::pointer::touch_registered(hwnd, flags).map_or_else(fail, |()| 1)
}

/// `BOOL GetTouchInputInfo(HTOUCHINPUT hTouchInput, UINT cInputs,
/// PTOUCHINPUT pInputs, int cbSize)` (D905): the handle comes from a
/// WM_TOUCH's lParam, and minwine sends none, so every handle is unknown:
/// FALSE with ERROR_INVALID_HANDLE (Learn's error for a bad handle).
#[unsafe(no_mangle)]
pub extern "system" fn GetTouchInputInfo(_h: SPtr, _count: u32, _inputs: Ptr, _size: i32) -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

/// `BOOL CloseTouchInputHandle(HTOUCHINPUT hTouchInput)` (D905): no handle
/// minwine gave exists, so FALSE with ERROR_INVALID_HANDLE.
#[unsafe(no_mangle)]
pub extern "system" fn CloseTouchInputHandle(_h: SPtr) -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

// ------------------------------------------------------------ display affinity

/// `WDA_NONE`, `WDA_MONITOR`, `WDA_EXCLUDEFROMCAPTURE`.
const WDA_NONE: u32 = 0;
const WDA_MONITOR: u32 = 1;
const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
const WS_CHILD: u32 = 0x4000_0000;

/// The windows given an affinity other than WDA_NONE: (hwnd, value)
/// pairs, a slot free when its hwnd is 0.
const SLOTS: usize = 64;
static AFFINITY_WINDOW: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static AFFINITY_VALUE: [AtomicU32; SLOTS] = [const { AtomicU32::new(0) }; SLOTS];

fn slot_of(hwnd: u64) -> Option<usize> {
    AFFINITY_WINDOW.iter().position(|w| w.load(Ordering::Acquire) == hwnd)
}

/// `BOOL SetWindowDisplayAffinity(HWND hWnd, DWORD dwAffinity)` (D905):
/// kept for a top-level window of this process. Learn names WDA_NONE,
/// WDA_MONITOR and WDA_EXCLUDEFROMCAPTURE; another value, or a child
/// window, is ERROR_INVALID_PARAMETER (inferred), another process's window
/// ERROR_ACCESS_DENIED (inferred). Up to 64 windows keep a value other
/// than WDA_NONE at once (ERROR_NOT_ENOUGH_MEMORY past that; a destroyed
/// window's slot is reused).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowDisplayAffinity(hwnd: SPtr, affinity: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if let Err(e) = own_window(hwnd) {
        return fail(e);
    }
    if !matches!(affinity, WDA_NONE | WDA_MONITOR | WDA_EXCLUDEFROMCAPTURE)
        || crate::GetWindowLongW(nt_types::narrow(hwnd), -16) & WS_CHILD != 0
    {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if let Some(i) = slot_of(hwnd) {
        if affinity == WDA_NONE {
            AFFINITY_VALUE[i].store(WDA_NONE, Ordering::Release);
            AFFINITY_WINDOW[i].store(0, Ordering::Release);
        } else {
            AFFINITY_VALUE[i].store(affinity, Ordering::Release);
        }
        return 1;
    }
    if affinity == WDA_NONE {
        return 1;
    }
    for i in 0..SLOTS {
        let w = AFFINITY_WINDOW[i].load(Ordering::Acquire);
        let free = w == 0 || IsWindow(nt_types::narrow(w)) == 0;
        if free && AFFINITY_WINDOW[i].compare_exchange(w, hwnd, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            AFFINITY_VALUE[i].store(affinity, Ordering::Release);
            return 1;
        }
    }
    fail(ERROR_NOT_ENOUGH_MEMORY)
}

/// `BOOL GetWindowDisplayAffinity(HWND hWnd, DWORD *pdwAffinity)` (D905):
/// the value SetWindowDisplayAffinity kept, WDA_NONE by default. A bad
/// window is ERROR_INVALID_WINDOW_HANDLE, a NULL pointer
/// ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDisplayAffinity(hwnd: SPtr, affinity: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let affinity = nt_types::wide(affinity);
    if let Err(e) = own_window(hwnd) {
        return fail(e);
    }
    if affinity == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let v = slot_of(hwnd).map_or(WDA_NONE, |i| AFFINITY_VALUE[i].load(Ordering::Acquire));
    ptr::write_u32(affinity, v);
    1
}
