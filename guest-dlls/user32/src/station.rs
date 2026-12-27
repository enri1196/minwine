//! The process's window station, touch registration and window display
//! affinity (D905, Clair Obscur's imports).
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

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use nt_types::Ptr;
use nt_types::SPtr;

use crate::imports::{self as k, HeapBlock};
use crate::ptr::{self, GuestPtr};
use crate::state::{GetWindowThreadProcessId, IsWindow};
use guest_common::sync::SpinLock;
use nt_types::abi::Plain;

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const NO_MEMORY: u32 = nt_types::NtStatus::NO_MEMORY.0;
const BUFFER_TOO_SMALL: u32 = nt_types::NtStatus::BUFFER_TOO_SMALL.0;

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
    information(h, index, info, length, needed, false)
}

/// GetUserObjectInformationA (D1314): the names in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetUserObjectInformationA(h: SPtr, index: i32, info: Ptr, length: u32, needed: Ptr) -> u32 {
    information(h, index, info, length, needed, true)
}

fn information(h: SPtr, index: i32, info: Ptr, length: u32, needed: Ptr, ansi: bool) -> u32 {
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
            let mut flags = 0u32;
            k::GetHandleInformation(h, ptr::addr_of(&mut flags));
            let inherit = flags & HANDLE_FLAG_INHERIT;
            UserObjectFlags { inherit, flags: WSF_VISIBLE, ..UserObjectFlags::default() }.write_to(&mut data);
            UserObjectFlags::SIZE
        }
        UOI_NAME | UOI_TYPE => {
            let s: &[u8] = if index as u32 == UOI_NAME { b"WinSta0" } else { b"WindowStation" };
            let unit = if ansi { 1 } else { 2 };
            for (i, &c) in s.iter().enumerate() {
                data[unit * i] = c;
            }
            unit * (s.len() + 1)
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

const HANDLE_FLAG_INHERIT: u32 = 1;
/// `UOI_TIMERPROC_EXCEPTION_SUPPRESSION`: of the process, not a station.
const UOI_TIMERPROC: u32 = 7;

/// A TIMERPROC's exceptions are discarded (Learn: the default).
static SUPPRESS: AtomicBool = AtomicBool::new(true);

/// What guards the call of a TIMERPROC.
pub(crate) fn timer_guard() -> crate::proc::Guard {
    if SUPPRESS.load(Ordering::Relaxed) { crate::proc::Guard::Swallow } else { crate::proc::Guard::None }
}

/// `BOOL SetUserObjectInformationW(HANDLE, int index, PVOID info, DWORD
/// length)` (D1314): UOI_FLAGS sets whether a child process inherits the
/// window station's handle; its visibility is not a program's to change
/// (inferred). UOI_TIMERPROC_EXCEPTION_SUPPRESSION takes the current process's
/// pseudo handle. Another index is ERROR_INVALID_PARAMETER, a short buffer
/// ERROR_INSUFFICIENT_BUFFER (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SetUserObjectInformationW(h: SPtr, index: i32, info: Ptr, length: u32) -> u32 {
    let (h, info) = (nt_types::wide_s(h), nt_types::wide(info));
    let index = index as u32;
    let size = match index {
        UOI_FLAGS => UserObjectFlags::SIZE,
        UOI_TIMERPROC => 4,
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    let known = if index == UOI_TIMERPROC { u64::MAX } else { STATION.load(Ordering::Acquire) };
    if h == 0 || h != known {
        return fail(ERROR_INVALID_HANDLE);
    }
    if info == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if (length as usize) < size {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    // USEROBJECTFLAGS starts with fInherit.
    let first = GuestPtr::<u32>::new(info).read();
    if index == UOI_TIMERPROC {
        SUPPRESS.store(first != 0, Ordering::Relaxed);
        return 1;
    }
    k::SetHandleInformation(h, HANDLE_FLAG_INHERIT, if first != 0 { HANDLE_FLAG_INHERIT } else { 0 })
}

#[unsafe(no_mangle)]
pub extern "system" fn SetUserObjectInformationA(h: SPtr, index: i32, info: Ptr, length: u32) -> u32 {
    SetUserObjectInformationW(h, index, info, length)
}

/// The window station's security descriptor, a block of ntdll's (0: not made
/// yet). It is this process's: no other one can open the station (D1314).
static SECURITY: SpinLock<u64> = SpinLock::new(0);

/// What the generic rights mean for the interactive window station (Learn,
/// "Window Station Security and Access Rights"): read, write, execute, all.
const RIGHTS: [u32; 4] = [0x2_0303, 0x2_001C, 0x2_0060, 0xF_037F];

/// Work on the station's descriptor, as the user in `f`'s second argument, a
/// token; the error of an NTSTATUS. The first use makes it, with the token's
/// owner, group and default DACL. `f` touches no memory of the program's: a
/// fault there would leave the station locked.
fn with_security(h: u64, f: impl FnOnce(&mut u64, u64) -> u32) -> u32 {
    if h == 0 || h != STATION.load(Ordering::Acquire) {
        return fail(ERROR_INVALID_HANDLE);
    }
    const TOKEN_QUERY: u32 = 8;
    let mut token = 0u64;
    let mut status = k::NtOpenProcessToken(u64::MAX, TOKEN_QUERY, ptr::addr_of(&mut token));
    if status == 0 {
        let mut object = SECURITY.lock();
        if *object == 0 {
            let mut rights = RIGHTS;
            status = k::RtlNewSecurityObject(0, 0, ptr::addr_of(&mut *object), 0, token, ptr::addr_of(&mut rights));
        }
        if status == 0 {
            status = f(&mut object, token);
        }
        drop(object);
        k::NtClose(token);
    }
    if status == 0 { 1 } else { fail(k::RtlNtStatusToDosError(status)) }
}

/// The SECURITY_INFORMATION at `which`.
fn asked(which: Ptr) -> Option<u32> {
    let which = nt_types::wide(which);
    (which != 0).then(|| GuestPtr::<u32>::new(which).read())
}

/// `BOOL GetUserObjectSecurity(HANDLE, PSECURITY_INFORMATION,
/// PSECURITY_DESCRIPTOR out, DWORD length, LPDWORD needed)` (D1314): of the
/// window station; no other user object has a descriptor here.
#[unsafe(no_mangle)]
pub extern "system" fn GetUserObjectSecurity(h: SPtr, which: Ptr, out: Ptr, length: u32, needed: Ptr) -> u32 {
    let Some(which) = asked(which) else { return fail(ERROR_INVALID_PARAMETER) };
    let (out, needed) = (nt_types::wide(out), nt_types::wide(needed));
    let (mut need, mut answer) = (0u32, None);
    let done = with_security(nt_types::wide_s(h), |object, _| {
        let at = ptr::addr_of(&mut need);
        let status = k::RtlQuerySecurityObject(*object, which, 0, 0, at);
        if status != BUFFER_TOO_SMALL || length < need || out == 0 {
            return status;
        }
        let Some(block) = HeapBlock::new_zeroed(need.into()) else { return NO_MEMORY };
        let status = k::RtlQuerySecurityObject(*object, which, block.addr(), need, at);
        answer = Some(block);
        status
    });
    if needed != 0 && need != 0 {
        GuestPtr::<u32>::new(needed).write(need);
    }
    if let Some(block) = answer.filter(|_| done != 0) {
        ptr::copy(out, block.addr(), need.into());
    }
    done
}

/// `BOOL SetUserObjectSecurity(HANDLE, PSECURITY_INFORMATION,
/// PSECURITY_DESCRIPTOR)`.
#[unsafe(no_mangle)]
pub extern "system" fn SetUserObjectSecurity(h: SPtr, which: Ptr, descriptor: Ptr) -> u32 {
    let descriptor = nt_types::wide(descriptor);
    let Some(which) = asked(which).filter(|_| descriptor != 0) else { return fail(ERROR_INVALID_PARAMETER) };
    let mut rights = RIGHTS;
    let rights = ptr::addr_of(&mut rights);
    // A copy in one piece: the first call only says its size.
    let mut size = 0u32;
    let mut status = k::RtlMakeSelfRelativeSD(descriptor, 0, ptr::addr_of(&mut size));
    let copy = if status == BUFFER_TOO_SMALL { HeapBlock::new_zeroed(size.into()) } else { None };
    if let Some(copy) = &copy {
        status = k::RtlMakeSelfRelativeSD(descriptor, copy.addr(), ptr::addr_of(&mut size));
    }
    with_security(nt_types::wide_s(h), |object, token| match &copy {
        Some(copy) if status == 0 => k::RtlSetSecurityObject(which, copy.addr(), ptr::addr_of(object), rights, token),
        _ if status == BUFFER_TOO_SMALL => NO_MEMORY,
        _ => status,
    })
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
