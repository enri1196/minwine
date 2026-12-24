//! The process's window station, touch registration, window display
//! affinity and SendInput (D905, Clair Obscur's imports).
//!
//! - minwine has one interactive window station, `WinSta0`, visible
//!   (`WSF_VISIBLE`), as a desktop session on Windows has. It is not an NT
//!   object of its own: its handle is an event's, made once (`limit
//!   user32-winsta`: NtQueryObject names it an event, and no desktop,
//!   OpenWindowStation or SetProcessWindowStation exists).
//! - No touch digitizer is modelled: a window may register for touch, and
//!   no WM_TOUCH or touch-input handle is ever made.
//! - A window's display affinity is kept and read back; minwine has no
//!   capture path another program could be kept from, so the value has
//!   nothing to act on.
//! - SendInput fails closed: synthetic input stays out of minwine (D405,
//!   D428).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;
use nt_types::SPtr;

use crate::imports as k;
use crate::ptr::{self, GuestPtr};
use crate::state::{GetWindowThreadProcessId, IsWindow};
use nt_types::abi::Plain;

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

// ------------------------------------------------------------ the window station

/// The process's window station handle (0: not made yet).
static STATION: AtomicU64 = AtomicU64::new(0);

/// `HWINSTA GetProcessWindowStation(void)`: the handle of `WinSta0`, the
/// same at every call; the caller does not close it (Learn). NULL with the
/// error when the handle cannot be made.
#[unsafe(no_mangle)]
pub extern "system" fn GetProcessWindowStation() -> u64 {
    let h = STATION.load(Ordering::Acquire);
    if h != 0 {
        return h;
    }
    // A manual-reset event, never signalled: a handle value of this
    // process's table that nothing else can be given (D905).
    let made = k::CreateEventW(0, 1, 0, 0);
    if made == 0 {
        return 0;
    }
    match STATION.compare_exchange(0, made, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => made,
        Err(first) => {
            k::CloseHandle(made);
            first
        }
    }
}

/// `UOI_*` indexes.
const UOI_FLAGS: u32 = 1;
const UOI_NAME: u32 = 2;
const UOI_TYPE: u32 = 3;
const UOI_USER_SID: u32 = 4;
/// `WSF_VISIBLE`: the window station has visible display surfaces.
const WSF_VISIBLE: u32 = 1;

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `USEROBJECTFLAGS` (`winuser.h`): GetUserObjectInformationW's
    /// `UOI_FLAGS` answer.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct UserObjectFlags {
        inherit: u32 = 0,
        reserved: u32 = 4,
        flags: u32 = 8,
    }
}

/// `BOOL GetUserObjectInformationW(HANDLE hObj, int nIndex, PVOID pvInfo,
/// DWORD nLength, LPDWORD lpnLengthNeeded)` (D905) for the window station:
/// `UOI_FLAGS` (a USEROBJECTFLAGS of `WSF_VISIBLE`, not inheritable),
/// `UOI_NAME` "WinSta0" and `UOI_TYPE` "WindowStation", with Learn's size
/// rule: a buffer shorter than the data is ERROR_INSUFFICIENT_BUFFER with
/// the size needed in `lpnLengthNeeded` (optional). Any other handle is
/// ERROR_INVALID_HANDLE (minwine has no desktop objects); `UOI_USER_SID`
/// (the logon session's SID, not modelled) is ERROR_NOT_SUPPORTED, and the
/// desktop-only and unknown indexes ERROR_INVALID_PARAMETER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetUserObjectInformationW(h: SPtr, index: i32, info: Ptr, length: u32, needed: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    let needed = nt_types::wide(needed);
    let station = STATION.load(Ordering::Acquire);
    if h == 0 || h != station {
        return fail(ERROR_INVALID_HANDLE);
    }
    let mut data = [0u8; 28];
    let size = match index as u32 {
        UOI_FLAGS => {
            UserObjectFlags { flags: WSF_VISIBLE, ..UserObjectFlags::default() }.write_to(&mut data);
            UserObjectFlags::SIZE
        }
        UOI_NAME | UOI_TYPE => {
            let s: &[u8] = if index as u32 == UOI_NAME { b"WinSta0" } else { b"WindowStation" };
            for (i, &c) in s.iter().enumerate() {
                data[2 * i] = c;
            }
            2 * (s.len() + 1)
        }
        UOI_USER_SID => return fail(ERROR_NOT_SUPPORTED),
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    if needed != 0 {
        ptr::write_u32(needed, size as u32);
    }
    if (length as usize) < size {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    ptr::write_bytes(GuestPtr::new(info), &data[..size]);
    1
}

// ------------------------------------------------------------ touch

/// `TWF_FINETOUCH`, `TWF_WANTPALM`.
const TWF_ALL: u32 = 0x1 | 0x2;

/// A window of this process, else the error: ERROR_INVALID_WINDOW_HANDLE
/// for no window (GetWindowThreadProcessId's), ERROR_ACCESS_DENIED for
/// another process's (inferred).
fn own_window(hwnd: u64) -> Result<(), u32> {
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
    1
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

// ------------------------------------------------------------ SendInput

/// `sizeof(INPUT)`: 40 on x64, 28 on x86.
const INPUT_SIZE: i32 = nt_types::pick(40, 28) as i32;

static SEND_INPUT_LOGGED: AtomicU32 = AtomicU32::new(0);

/// `UINT SendInput(UINT cInputs, LPINPUT pInputs, int cbSize)` (D905):
/// fails closed. Synthetic input is left out of minwine (D405, D428): no
/// event is inserted, and the answer is 0 with ERROR_NOT_SUPPORTED, logged
/// once. A `cbSize` other than `sizeof(INPUT)` is ERROR_INVALID_PARAMETER
/// first (inferred, as Windows checks the size before the inputs).
#[unsafe(no_mangle)]
pub extern "system" fn SendInput(count: u32, _inputs: Ptr, size: i32) -> u32 {
    if size != INPUT_SIZE {
        return fail(ERROR_INVALID_PARAMETER);
    }
    refuse_input(b"SendInput", count);
    0
}

/// `void keybd_event(BYTE, BYTE, DWORD, ULONG_PTR)`: one key through
/// SendInput's path (Learn: superseded by it), so refused as it is (D1201).
#[unsafe(no_mangle)]
pub extern "system" fn keybd_event(_key: u8, _scan: u8, _flags: u32, _extra: Ptr) {
    refuse_input(b"keybd_event", 1);
}

/// `count` synthetic inputs refused: logged once, ERROR_NOT_SUPPORTED.
fn refuse_input(function: &[u8], count: u32) {
    if SEND_INPUT_LOGGED.swap(1, Ordering::Relaxed) == 0 {
        let mut n = [0u8; 10];
        let mut i = n.len();
        let mut v = count;
        loop {
            i -= 1;
            n[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        guest_common::log::log(&[
            b"user32: ",
            function,
            b" of ",
            &n[i..],
            b" inputs refused: synthetic input is not implemented (D405, D428, D905)",
        ]);
    }
    ptr::set_last_error(ERROR_NOT_SUPPORTED);
}
