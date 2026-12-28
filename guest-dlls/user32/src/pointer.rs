//! Pointer, touch and gesture functions as on a PC without a touch screen or
//! a pen, the mouse's history and BlockInput (M11, P13, D1317).
//!
//! minwine gives a pen or a finger on the host as the mouse (D429), so no
//! pointer device is listed, no WM_POINTER*, WM_TOUCH or WM_GESTURE message
//! is sent and there is no pointer to ask about. What a window asked for is
//! kept and read back.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use guest_common::field;
use guest_common::sync::SpinLock;
use nt_types::window::{self as op, MovePoint, mouse as sel, query as q};
use nt_types::{Ptr, SPtr};

use crate::old::imports::{self as k, HeapBlock, ProcessHeap};
use crate::old::ptr::{self, GuestPtr};
use crate::old::query::note;
use crate::old::station::own_window;
use crate::old::{call, call_e, focus, state};

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOACCESS: u32 = 998;

fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

// ------------------------------------------------------------ pointer devices

/// `BOOL GetPointerDevices(UINT32 *count, POINTER_DEVICE_INFO *)`: none.
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerDevices(count: Ptr, _devices: Ptr) -> u32 {
    if count == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    ptr::write_u32(nt_types::wide(count), 0);
    1
}

/// `BOOL GetPointerDevice(HANDLE, POINTER_DEVICE_INFO *)`: no handle is a
/// pointer device's, ERROR_INVALID_HANDLE (native run r2), as for
/// GetPointerDeviceProperties and GetPointerDeviceCursors.
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerDevice(_device: SPtr, _info: Ptr) -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

/// `BOOL GetPointerDeviceProperties(HANDLE, UINT32 *,
/// POINTER_DEVICE_PROPERTY *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerDeviceProperties(_device: SPtr, _count: Ptr, _properties: Ptr) -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

/// `BOOL GetPointerDeviceRects(HANDLE, RECT *device, RECT *display)`: another
/// error than its neighbours (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerDeviceRects(_device: SPtr, _range: Ptr, _display: Ptr) -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL GetPointerDeviceCursors(HANDLE, UINT32 *,
/// POINTER_DEVICE_CURSOR_INFO *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerDeviceCursors(_device: SPtr, _count: Ptr, _cursors: Ptr) -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

/// `BOOL RegisterPointerDeviceNotifications(HWND, BOOL range)`: TRUE for a
/// window of the process; no device comes or goes, so nothing is sent.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterPointerDeviceNotifications(hwnd: SPtr, _range: u32) -> u32 {
    own_window(nt_types::wide_s(hwnd)).map_or_else(fail, |()| 1)
}

// ------------------------------------------------------------ pointers

/// No pointer has any id: ERROR_INVALID_PARAMETER (native run r2, for the
/// mouse's id too).
fn no_pointer() -> u32 {
    fail(ERROR_INVALID_PARAMETER)
}

/// `BOOL f(UINT32 pointerId, void *)`.
macro_rules! about_a_pointer {
    ($($name:ident)*) => { $(
        #[doc = concat!("`BOOL ", stringify!($name), "(UINT32 pointerId, void *)`.")]
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_id: u32, _out: Ptr) -> u32 {
            no_pointer()
        }
    )* };
}
/// `BOOL f(UINT32 pointerId, UINT32 *, void *)`.
macro_rules! about_pointers {
    ($($name:ident)*) => { $(
        #[doc = concat!("`BOOL ", stringify!($name), "(UINT32 pointerId, UINT32 *count, void *)`.")]
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_id: u32, _count: Ptr, _out: Ptr) -> u32 {
            no_pointer()
        }
    )* };
}
/// `BOOL f(UINT32 pointerId, UINT32 *, UINT32 *, void *)`.
macro_rules! about_frames {
    ($($name:ident)*) => { $(
        #[doc = concat!("`BOOL ", stringify!($name), "(UINT32 pointerId, UINT32 *entries, UINT32 *pointers, void *)`.")]
        #[unsafe(no_mangle)]
        pub extern "system" fn $name(_id: u32, _entries: Ptr, _pointers: Ptr, _out: Ptr) -> u32 {
            no_pointer()
        }
    )* };
}
about_a_pointer!(GetPointerCursorId GetPointerInfo GetPointerPenInfo GetPointerTouchInfo);
about_pointers!(
    GetPointerInfoHistory GetPointerPenInfoHistory GetPointerTouchInfoHistory
    GetPointerFrameInfo GetPointerFramePenInfo GetPointerFrameTouchInfo
);
about_frames!(GetPointerFrameInfoHistory GetPointerFramePenInfoHistory GetPointerFrameTouchInfoHistory);

/// `BOOL GetPointerType(UINT32 pointerId, POINTER_INPUT_TYPE *)`: the mouse has
/// an id and a type also while it sends no pointer messages. Native run r2
/// (D1419) has no failure for id 1; that this is the mouse, PT_MOUSE, is
/// inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerType(id: u32, out: Ptr) -> u32 {
    const MOUSE_POINTER: u32 = 1;
    const PT_MOUSE: u32 = 4;
    if id != MOUSE_POINTER || out == 0 {
        return no_pointer();
    }
    ptr::write_u32(nt_types::wide(out), PT_MOUSE);
    1
}

/// `BOOL GetPointerInputTransform(UINT32 pointerId, UINT32 count,
/// INPUT_TRANSFORM *)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetPointerInputTransform(_id: u32, _count: u32, _out: Ptr) -> u32 {
    no_pointer()
}

/// `BOOL SkipPointerFrameMessages(UINT32 pointerId)`: ERROR_ACCESS_DENIED, as
/// the thread is handling no pointer message (native run r2, D1419; the reason
/// is inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SkipPointerFrameMessages(_id: u32) -> u32 {
    fail(ERROR_ACCESS_DENIED)
}

/// `BOOL EnableMouseInPointer(BOOL)`: the mouse sends no WM_POINTER*
/// messages, so TRUE is refused, with ERROR_NOT_SUPPORTED and a line in the
/// log: a program then stays with the mouse messages it gets. FALSE is how it
/// is, and decides: TRUE after it is ERROR_ACCESS_DENIED (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn EnableMouseInPointer(enable: u32) -> u32 {
    static NOTED: AtomicBool = AtomicBool::new(false);
    static DECIDED: AtomicBool = AtomicBool::new(false);
    if enable == 0 {
        DECIDED.store(true, Ordering::Relaxed);
        return 1;
    }
    if DECIDED.load(Ordering::Relaxed) {
        return fail(ERROR_ACCESS_DENIED);
    }
    if !NOTED.swap(true, Ordering::Relaxed) {
        guest_common::log::log(&[b"EnableMouseInPointer: refused, the mouse sends no WM_POINTER messages"]);
    }
    fail(ERROR_NOT_SUPPORTED)
}

/// `BOOL IsMouseInPointerEnabled(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn IsMouseInPointerEnabled() -> u32 {
    0
}

// ------------------------------------------------------------ touch windows

nt_types::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `GESTURECONFIG` (`winuser.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct GestureConfig {
        id: u32 = 0,
        want: u32 = 4,
        block: u32 = 8,
    }
}

/// SetGestureConfig's settings by window.
type Gestures = Vec<(u64, GestureConfig), ProcessHeap>;

static GESTURES: SpinLock<Option<Gestures>> = SpinLock::new(None);

fn gestures<R>(f: impl FnOnce(&mut Gestures) -> R) -> R {
    GESTURES.with(|t| f(t.get_or_insert_with(|| Vec::new_in(ProcessHeap::new()))))
}

/// The bit of [`note::TOUCH`] beside the `TWF_*` flags.
const REGISTERED: u32 = 1 << 31;

/// Window `hwnd` is registered for touch.
pub(crate) fn touch_registered(hwnd: u64, flags: u32) -> Result<(), u32> {
    match note(hwnd, op::note::TOUCH, u32::MAX, flags | REGISTERED) {
        (_, 0) => Ok(()),
        (_, e) => Err(e),
    }
}

/// Window `hwnd` is being destroyed.
pub(crate) fn destroyed(hwnd: u64) {
    gestures(|t| t.retain(|g| g.0 != hwnd));
}

/// `BOOL UnregisterTouchWindow(HWND)`: TRUE for a window that was not
/// registered too; ERROR_ACCESS_DENIED on another thread than the window's
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterTouchWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if let Err(e) = own_window(hwnd) {
        return fail(e);
    }
    if call_e(op::QUERY, &[hwnd, q::THREAD]).0 as u32 != k::GetCurrentThreadId() {
        return fail(ERROR_ACCESS_DENIED);
    }
    note(hwnd, op::note::TOUCH, u32::MAX, 0);
    1
}

/// `BOOL IsTouchWindow(HWND, PULONG flags)`. The flags of a window that is not
/// registered are not written (native run r2, D1419). Another process's
/// registrations are not known here: ERROR_ACCESS_DENIED for its windows.
#[unsafe(no_mangle)]
pub extern "system" fn IsTouchWindow(hwnd: SPtr, flags: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if let Err(e) = own_window(hwnd) {
        return fail(e);
    }
    let (kept, _) = note(hwnd, op::note::TOUCH, 0, 0);
    if flags != 0 && kept & REGISTERED != 0 {
        ptr::write_u32(nt_types::wide(flags), kept & !REGISTERED);
    }
    u32::from(kept & REGISTERED != 0)
}

// ------------------------------------------------------------ gestures

const GID_ZOOM: u32 = 3;
const GID_PAN: u32 = 4;
const GID_PRESSANDTAP: u32 = 7;
const GC_ALLGESTURES: u32 = 1;

/// A gesture's setting in a window that has none of its own: nothing wanted and
/// nothing blocked (native run r2 on a machine without a touch screen, D1419).
fn default_gesture(id: u32) -> GestureConfig {
    GestureConfig { id, want: 0, block: 0 }
}

/// All of a gesture's flags.
fn whole(id: u32) -> u32 {
    if id == GID_PAN { 0x1F } else { 1 }
}

/// The arguments the two functions share: `count` GESTURECONFIGs.
fn gesture_arguments(hwnd: u64, reserved: u32, count: u32, at: Ptr, size: u32) -> Result<(), u32> {
    own_window(hwnd)?;
    if reserved != 0 || count == 0 || at == 0 || size as usize != size_of::<GestureConfig>() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    Ok(())
}

fn config_at(at: Ptr, i: u32) -> GuestPtr<GestureConfig> {
    GuestPtr::<GestureConfig>::new(nt_types::wide(at)).add(i as usize)
}

fn read_config(p: GuestPtr<GestureConfig>) -> GestureConfig {
    GestureConfig {
        id: field!(p, GestureConfig.id).read(),
        want: field!(p, GestureConfig.want).read(),
        block: field!(p, GestureConfig.block).read(),
    }
}

/// `BOOL SetGestureConfig(HWND, DWORD, UINT count, PGESTURECONFIG, UINT
/// cbSize)`: kept for GetGestureConfig; no gesture is ever recognized. Id 0
/// sets all of them and stands alone (Learn; native run r2). An unknown id is
/// ERROR_INVALID_PARAMETER (inferred), and nothing is set. The reserved value
/// is not looked at (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn SetGestureConfig(hwnd: SPtr, _reserved: u32, count: u32, configs: Ptr, size: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let set = |g: GestureConfig| -> Result<(), u32> {
        gestures(|t| {
            t.retain(|x| (x.0, x.1.id) != (hwnd, g.id));
            t.try_reserve(1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            t.push((hwnd, g));
            Ok(())
        })
    };
    let all = || {
        gesture_arguments(hwnd, 0, count, configs, size)?;
        for i in 0..count {
            let id = read_config(config_at(configs, i)).id;
            if !(GID_ZOOM..=GID_PRESSANDTAP).contains(&id) && !(id == 0 && count == 1) {
                return Err(ERROR_INVALID_PARAMETER);
            }
        }
        for i in 0..count {
            let g = read_config(config_at(configs, i));
            if g.id != 0 {
                set(g)?;
                continue;
            }
            for id in GID_ZOOM..=GID_PRESSANDTAP {
                let on = |flags: u32| if flags & GC_ALLGESTURES != 0 { whole(id) } else { 0 };
                set(GestureConfig { id, want: on(g.want), block: on(g.block) })?;
            }
        }
        Ok(())
    };
    all().map_or_else(fail, |()| 1)
}

/// `BOOL GetGestureConfig(HWND, DWORD, DWORD flags, PUINT count,
/// PGESTURECONFIG, UINT cbSize)`: fills in the entries whose id the caller
/// set. With GCF_INCLUDE_ANCESTORS a window without a setting has its nearest
/// ancestor's (inferred: Learn has a "consolidated configuration").
#[unsafe(no_mangle)]
pub extern "system" fn GetGestureConfig(
    hwnd: SPtr,
    reserved: u32,
    flags: u32,
    count: Ptr,
    configs: Ptr,
    size: u32,
) -> u32 {
    const GCF_INCLUDE_ANCESTORS: u32 = 1;
    let hwnd = nt_types::wide_s(hwnd);
    let get = || {
        if count == 0 || flags & !GCF_INCLUDE_ANCESTORS != 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let count = ptr::read_u32(nt_types::wide(count));
        gesture_arguments(hwnd, reserved, count, configs, size)?;
        for i in 0..count {
            let at = config_at(configs, i);
            let id = field!(at, GestureConfig.id).read();
            if !(GID_ZOOM..=GID_PRESSANDTAP).contains(&id) {
                return Err(ERROR_INVALID_PARAMETER);
            }
            let own = |h: u64| gestures(|t| t.iter().find(|g| (g.0, g.1.id) == (h, id)).map(|g| g.1));
            let mut h = hwnd;
            let mut found = own(h);
            while found.is_none() && flags & GCF_INCLUDE_ANCESTORS != 0 {
                // GA_PARENT; the desktop window ends the chain.
                h = focus::GetAncestor(nt_types::narrow(h), 1);
                if h == 0 || h == crate::old::geometry::GetDesktopWindow() {
                    break;
                }
                found = own(h);
            }
            let g = found.unwrap_or_else(|| default_gesture(id));
            field!(at, GestureConfig.want).write(g.want);
            field!(at, GestureConfig.block).write(g.block);
        }
        Ok(())
    };
    get().map_or_else(fail, |()| 1)
}

/// `BOOL GetGestureInfo(HGESTUREINFO, PGESTUREINFO)`: a handle comes with
/// WM_GESTURE only, so none is good; a wrong `cbSize` is
/// ERROR_INVALID_PARAMETER first (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetGestureInfo(_h: SPtr, info: Ptr) -> u32 {
    /// `sizeof(GESTUREINFO)`.
    const SIZE: usize = nt_types::pick(56, 48);
    if info == 0 || ptr::read_u32(nt_types::wide(info)) as usize != SIZE {
        return fail(ERROR_INVALID_PARAMETER);
    }
    fail(ERROR_INVALID_HANDLE)
}

/// `BOOL GetGestureExtraArgs(HGESTUREINFO, UINT, PBYTE)`: ERROR_NO_DATA for
/// what is no handle (native run r2, D1419).
#[unsafe(no_mangle)]
pub extern "system" fn GetGestureExtraArgs(_h: SPtr, _size: u32, _out: Ptr) -> u32 {
    const ERROR_NO_DATA: u32 = 232;
    fail(ERROR_NO_DATA)
}

/// `BOOL CloseGestureInfoHandle(HGESTUREINFO)`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseGestureInfoHandle(_h: SPtr) -> u32 {
    fail(ERROR_INVALID_HANDLE)
}

// ------------------------------------------------------------ the mouse

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 16)]
    /// `MOUSEMOVEPOINT` (`winuser.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    struct MouseMovePoint {
        x: i32 = 0 | 0,
        y: i32 = 4 | 4,
        time: u32 = 8 | 8,
        extra: Ptr = 16 | 12,
    }
}

/// `int GetMouseMovePointsEx(UINT cbSize, LPMOUSEMOVEPOINT, LPMOUSEMOVEPOINT
/// out, int count, DWORD resolution)`: from the last 64 points the mouse was
/// at over the process's windows (`limit mouse-history-own-surfaces`), the
/// given one first, then older ones (inferred: Learn has "the last nBufPoints
/// prior to and including the supplied point"). -1 with ERROR_POINT_NOT_FOUND
/// for a point that is not there; the other errors are inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetMouseMovePointsEx(size: u32, point: Ptr, out: Ptr, count: i32, resolution: u32) -> i32 {
    const MOST: i32 = 64;
    const GMMP_USE_DISPLAY_POINTS: u32 = 1;
    const GMMP_USE_HIGH_RESOLUTION_POINTS: u32 = 2;
    let refused = |e: u32| {
        ptr::set_last_error(e);
        -1
    };
    if size as usize != size_of::<MouseMovePoint>()
        || !(0..=MOST).contains(&count)
        || !matches!(resolution, GMMP_USE_DISPLAY_POINTS | GMMP_USE_HIGH_RESOLUTION_POINTS)
    {
        return refused(ERROR_INVALID_PARAMETER);
    }
    if point == 0 || (out == 0 && count != 0) {
        return refused(ERROR_NOACCESS);
    }
    let at = GuestPtr::<MouseMovePoint>::new(nt_types::wide(point));
    let Some(block) = HeapBlock::new(size_of::<MovePoint>() as u64 * count.max(1) as u64) else {
        return refused(ERROR_NOT_ENOUGH_MEMORY);
    };
    let (n, e) = call_e(
        op::MOUSE,
        &[
            sel::HISTORY,
            field!(at, MouseMovePoint.x).read() as u32 as u64,
            field!(at, MouseMovePoint.y).read() as u32 as u64,
            u64::from(field!(at, MouseMovePoint.time).read()),
            block.addr(),
            count as u64,
            u64::from(resolution == GMMP_USE_HIGH_RESOLUTION_POINTS),
        ],
    );
    if e != 0 {
        return refused(e);
    }
    for i in 0..n as usize {
        let from = GuestPtr::<MovePoint>::new(block.addr()).add(i);
        let to = GuestPtr::<MouseMovePoint>::new(nt_types::wide(out)).add(i);
        field!(to, MouseMovePoint.x).write(field!(from, MovePoint.x).read());
        field!(to, MouseMovePoint.y).write(field!(from, MovePoint.y).read());
        field!(to, MouseMovePoint.time).write(field!(from, MovePoint.time).read());
        field!(to, MouseMovePoint.extra).write(nt_types::narrow(field!(from, MovePoint.extra).read()));
    }
    n as i32
}

/// `BOOL BlockInput(BOOL)`: the user's keyboard and mouse input reaches no
/// window of this process until the same thread unblocks it or ends. Other
/// programs, of the prefix or the host's, are not touched
/// (`limit blockinput-own-windows`).
#[unsafe(no_mangle)]
pub extern "system" fn BlockInput(block: u32) -> u32 {
    let done = call(op::MOUSE, &[sel::BLOCK, u64::from(block != 0)]) as u32;
    if done != 0 && block != 0 {
        guest_common::log::log(&[b"BlockInput: the user's input is blocked for this process's windows only"]);
    }
    done
}

/// `LRESULT DefRawInputProc(PRAWINPUT *, INT, UINT cbSizeHeader)`: only the
/// header's size is looked at (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn DefRawInputProc(_input: Ptr, _count: i32, header: u32) -> u64 {
    /// `sizeof(RAWINPUTHEADER)`.
    const SIZE: usize = nt_types::pick(24, 16);
    if header as usize == SIZE { 0 } else { u64::MAX }
}

// ------------------------------------------------------------ the shell's

/// `BOOL WinHelpW(HWND, LPCWSTR, UINT command, ULONG_PTR)`: starts Windows
/// Help, which minwine has not: ERROR_FILE_NOT_FOUND. On Windows it succeeds
/// (native run r2, D1419), where a program that only says that Help is gone
/// is started (inferred). HELP_QUIT, with no help program to close, is TRUE (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn WinHelpW(_hwnd: SPtr, _file: Ptr, command: u32, _data: Ptr) -> u32 {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const HELP_QUIT: u32 = 2;
    if command == HELP_QUIT {
        return 1;
    }
    guest_common::log::log(&[b"WinHelp: there is no Windows Help program"]);
    fail(ERROR_FILE_NOT_FOUND)
}

/// `BOOL WinHelpA(HWND, LPCSTR, UINT, ULONG_PTR)`.
#[unsafe(no_mangle)]
pub extern "system" fn WinHelpA(hwnd: SPtr, file: Ptr, command: u32, data: Ptr) -> u32 {
    WinHelpW(hwnd, file, command, data)
}

static SHELL: AtomicU64 = AtomicU64::new(0);

/// `HWND GetShellWindow(void)`: the window this process set, else NULL:
/// minwine has no shell process (Learn's answer then).
#[unsafe(no_mangle)]
pub extern "system" fn GetShellWindow() -> u64 {
    let shell = SHELL.load(Ordering::Acquire);
    if state::IsWindow(nt_types::narrow(shell)) != 0 { shell } else { 0 }
}

/// `BOOL SetShellWindowEx(HWND shell, HWND list)`. Neither Learn, the SDK nor
/// phnt has it; its two words are the import library's, and what follows is
/// inferred: a window of the caller's becomes the shell window, once, until it
/// is gone. Only this process sees it (`limit shell-window-own-process`).
#[unsafe(no_mangle)]
pub extern "system" fn SetShellWindowEx(hwnd: SPtr, _list: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if let Err(e) = own_window(hwnd) {
        return fail(e);
    }
    let before = SHELL.load(Ordering::Acquire);
    let free = state::IsWindow(nt_types::narrow(before)) == 0;
    if free && SHELL.compare_exchange(before, hwnd, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        return 1;
    }
    fail(ERROR_ACCESS_DENIED)
}

/// `BOOL SetShellWindow(HWND)`: [`SetShellWindowEx`] with one window.
#[unsafe(no_mangle)]
pub extern "system" fn SetShellWindow(hwnd: SPtr) -> u32 {
    SetShellWindowEx(hwnd, hwnd)
}

/// `BOOL PaintDesktop(HDC)`: the desktop's colour over the clipping region;
/// minwine has no wallpaper of its own, and shows none of the host's.
#[unsafe(no_mangle)]
pub extern "system" fn PaintDesktop(hdc: SPtr) -> u32 {
    const COLOR_DESKTOP: SPtr = 1;
    let mut r = nt_types::abi::Rect::default();
    let r = GuestPtr::of(&mut r);
    if call(op::GDI_DC, &[op::gdi_dc::CLIP_BOX, nt_types::wide_s(hdc), r.addr()]) as u32 == 0 {
        return fail(ERROR_INVALID_HANDLE);
    }
    u32::from(crate::old::FillRect(hdc, nt_types::narrow(r.addr()), COLOR_DESKTOP + 1) != 0)
}
