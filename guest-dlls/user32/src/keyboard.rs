//! Key state (M9 Task 27, D406): the calling thread's input state's keys
//! and the process's asynchronous view, through bridge operation 104.

use crate::old::imports::HeapBlock;
use crate::old::ptr::{GuestPtr, GuestSlice};
use crate::old::{SendMessageW, call};
use core::mem::size_of;
use nt_types::abi::{CompositionForm, LogFontW, Point};
use nt_types::window::{self as op, keyboard as k};
use nt_types::{Ptr, SPtr};

/// A key-state byte as GetKeyState's SHORT: down -128, toggled 1 (run r2
/// `ks-q -127`).
fn short(b: u8) -> i16 {
    let down = if b & 0x80 != 0 { -128 } else { 0 };
    down | i16::from(b & 1)
}

/// `BOOL RegisterHotKey(HWND hWnd, int id, UINT fsModifiers, UINT vk)`
/// (D798): recorded for the calling thread; the keystroke registered
/// already is `ERROR_HOTKEY_ALREADY_REGISTERED`, another thread's window
/// `ERROR_WINDOW_OF_OTHER_THREAD` (Learn). The hot key posts `WM_HOTKEY`
/// only while a window of the process has the keyboard focus (D803): no
/// keystroke is taken from the desktop (`limit hotkey-delivery`, nt-layer
/// `hotkeys.rs`).
#[unsafe(no_mangle)]
pub extern "system" fn RegisterHotKey(hwnd: SPtr, id: i32, modifiers: u32, vk: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::KEYBOARD, &[k::HOTKEY_REGISTER, hwnd, i64::from(id) as u64, u64::from(modifiers), u64::from(vk)]) as u32
}

/// `BOOL UnregisterHotKey(HWND hWnd, int id)` (D798): the newest
/// registration of the window and id (with no window, the thread's own);
/// none is `ERROR_HOTKEY_NOT_REGISTERED` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn UnregisterHotKey(hwnd: SPtr, id: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::KEYBOARD, &[k::HOTKEY_UNREGISTER, hwnd, i64::from(id) as u64]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyState(vk: i32) -> i16 {
    short(call(op::KEYBOARD, &[k::GET_KEY_STATE, i64::from(vk) as u64]) as u8)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAsyncKeyState(vk: i32) -> i16 {
    call(op::KEYBOARD, &[k::GET_ASYNC, i64::from(vk) as u64]) as u16 as i16
}

/// FALSE and ERROR_NOACCESS for a bad buffer.
#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardState(keys: Ptr) -> u32 {
    let keys = nt_types::wide(keys);
    call(op::KEYBOARD, &[k::GET_STATE, keys]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetKeyboardState(keys: Ptr) -> u32 {
    let keys = nt_types::wide(keys);
    call(op::KEYBOARD, &[k::SET_STATE, keys]) as u32
}

// ------------------------------------------------------------ layouts (D407)

const WM_IME_NOTIFY: u32 = 0x282;
const IMN_CLOSESTATUSWINDOW: u64 = 1;
const IMN_OPENSTATUSWINDOW: u64 = 2;
const WM_INPUTLANGCHANGE: u32 = 0x51;
const KLF_ACTIVATE: u32 = 0x1;
const KLF_SETFORPROCESS: u32 = 0x100;

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardLayout(thread: u32) -> u64 {
    call(op::KEYBOARD, &[k::GET_LAYOUT, u64::from(thread)])
}

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardLayoutList(count: i32, list: Ptr) -> i32 {
    let list = nt_types::wide(list);
    call(op::KEYBOARD, &[k::LAYOUT_LIST, count.max(0) as u64, list]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardLayoutNameW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    call(op::KEYBOARD, &[k::LAYOUT_NAME, name]) as u32
}

/// GetKeyboardLayoutNameA (M10 target program, D775): the KLID's eight hex
/// digits as bytes, written by the host as W's units are. A bad buffer
/// faults in the caller, an access violation it can catch, as on Windows
/// (D781: observed for NULL, native run 48535403403): the buffer's first
/// byte is written here first.
#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardLayoutNameA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    GuestPtr::<u8>::new(name).write(0);
    call(op::KEYBOARD, &[k::LAYOUT_NAME, name, 1]) as u32
}

/// GetKeyboardType (r1 `kbtype-*`): an enhanced 101/102-key keyboard.
#[unsafe(no_mangle)]
pub extern "system" fn GetKeyboardType(kind: i32) -> i32 {
    match kind {
        0 => 4,
        2 => 12,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadKeyboardLayoutW(klid: Ptr, flags: u32) -> u64 {
    let klid = nt_types::wide(klid);
    let h = call(op::KEYBOARD, &[k::LOAD, klid, u64::from(flags)]);
    if h != 0 && flags & KLF_ACTIVATE != 0 {
        activate(h, flags & KLF_SETFORPROCESS, 0);
    }
    h
}

#[unsafe(no_mangle)]
pub extern "system" fn LoadKeyboardLayoutA(klid: Ptr, flags: u32) -> u64 {
    let klid = nt_types::wide(klid);
    // A KLID is hex digits: each byte is its character.
    let klid = GuestPtr::<u8>::new(klid);
    let mut w = [0u16; 33];
    for (i, slot) in w.iter_mut().take(32).enumerate() {
        let b = klid.add(i).read();
        if b == 0 {
            break;
        }
        *slot = crate::old::proc::byte_to_w(b);
    }
    LoadKeyboardLayoutW(nt_types::narrow(crate::old::ptr::addr_of(&mut w)), flags)
}

/// `HKL LoadKeyboardLayoutEx(HKL hkl, PCWSTR pwszKLID, UINT Flags)`:
/// undocumented; phnt says that it loads a layout "onto an existing layout
/// handle". The layout asked for is loaded, and the existing one unloaded
/// when it is another (inferred: the new one takes its place).
#[unsafe(no_mangle)]
pub extern "system" fn LoadKeyboardLayoutEx(hkl: SPtr, klid: Ptr, flags: u32) -> u64 {
    let h = LoadKeyboardLayoutW(klid, flags);
    let old = nt_types::wide_s(hkl);
    if h != 0 && old != 0 && old != h {
        call(op::KEYBOARD, &[k::UNLOAD, old]);
    }
    h
}

/// Activate `hkl` for the calling thread: its previous layout. A change
/// tells the thread's focus window (else its active window), or the window
/// `requested` that asked through WM_INPUTLANGCHANGEREQUEST, which hears
/// only the status window's opening (r1 `kl-activate-*-trace`, r2
/// `dp-ilcreq`).
pub fn activate(hkl: u64, flags: u32, requested: u64) -> u64 {
    let previous = call(op::KEYBOARD, &[k::ACTIVATE, hkl, u64::from(flags)]);
    if previous == 0 {
        return 0;
    }
    // Success clears the last error (r2 `dp-ilcreq 0x0 0`).
    crate::old::ptr::set_last_error(0);
    let now = GetKeyboardLayout(0);
    if now == previous {
        return previous;
    }
    let to = if requested != 0 {
        requested
    } else {
        match crate::old::focus::GetFocus() {
            0 => crate::old::focus::GetActiveWindow(),
            f => f,
        }
    };
    if to != 0 {
        if requested == 0 {
            SendMessageW(nt_types::narrow(to), WM_IME_NOTIFY, nt_types::narrow(IMN_CLOSESTATUSWINDOW), 0);
        }
        SendMessageW(nt_types::narrow(to), WM_IME_NOTIFY, nt_types::narrow(IMN_OPENSTATUSWINDOW), 0);
        SendMessageW(nt_types::narrow(to), WM_INPUTLANGCHANGE, 0, nt_types::narrow(now));
    }
    previous
}

#[unsafe(no_mangle)]
pub extern "system" fn ActivateKeyboardLayout(hkl: SPtr, flags: u32) -> u64 {
    let hkl = nt_types::wide_s(hkl);
    activate(hkl, flags, 0)
}

/// UnloadKeyboardLayout: success clears the last error, failure leaves it
/// (r2 `kl-unload-de 1 0`, `kl-unload-de-again 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn UnloadKeyboardLayout(hkl: SPtr) -> u32 {
    let hkl = nt_types::wide_s(hkl);
    let ok = call(op::KEYBOARD, &[k::UNLOAD, hkl]) as u32;
    if ok != 0 {
        crate::old::ptr::set_last_error(0);
    }
    ok
}

// ------------------------------------------------------------ characters (D407, D408)

#[unsafe(no_mangle)]
pub extern "system" fn ToUnicodeEx(
    vk: u32,
    scan: u32,
    keys: Ptr,
    buffer: Ptr,
    size: i32,
    flags: u32,
    hkl: SPtr,
) -> i32 {
    let keys = nt_types::wide(keys);
    let buffer = nt_types::wide(buffer);
    let hkl = nt_types::wide_s(hkl);
    let a = [k::TO_UNICODE, u64::from(vk), u64::from(scan), keys, buffer, size.max(0) as u64, u64::from(flags), hkl];
    call(op::KEYBOARD, &a) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn ToUnicode(vk: u32, scan: u32, keys: Ptr, buffer: Ptr, size: i32, flags: u32) -> i32 {
    let keys = nt_types::wide(keys);
    let buffer = nt_types::wide(buffer);
    ToUnicodeEx(vk, scan, nt_types::narrow(keys), nt_types::narrow(buffer), size, flags, 0)
}

/// ToAscii: ToUnicode's characters through the system code page (D408),
/// one byte each (r2 `toascii-*`).
#[unsafe(no_mangle)]
pub extern "system" fn ToAscii(vk: u32, scan: u32, keys: Ptr, out: Ptr, flags: u32) -> i32 {
    ToAsciiEx(vk, scan, keys, out, flags, 0)
}

/// `int ToAsciiEx(UINT uVirtKey, UINT uScanCode, const BYTE *lpKeyState,
/// LPWORD lpChar, UINT uFlags, HKL dwhkl)`: ToAscii in the layout `dwhkl`
/// (D1314).
#[unsafe(no_mangle)]
pub extern "system" fn ToAsciiEx(vk: u32, scan: u32, keys: Ptr, out: Ptr, flags: u32, hkl: SPtr) -> i32 {
    let mut w = [0u16; 2];
    let rc = ToUnicodeEx(vk, scan, keys, nt_types::narrow(crate::old::ptr::addr_of(&mut w)), 2, flags, hkl);
    let n = if rc == -1 { 1 } else { rc.clamp(0, 2) as usize };
    let out = GuestPtr::<u8>::new(nt_types::wide(out));
    for (i, u) in w.iter().take(n).enumerate() {
        out.add(i).write(crate::old::proc::w_to_byte(*u));
    }
    rc
}

#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyExW(code: u32, mode: u32, hkl: SPtr) -> u32 {
    let hkl = nt_types::wide_s(hkl);
    call(op::KEYBOARD, &[k::MAP_VK, u64::from(code), u64::from(mode), hkl]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyW(code: u32, mode: u32) -> u32 {
    MapVirtualKeyExW(code, mode, 0)
}

/// MapVirtualKeyA: MAPVK_VK_TO_CHAR's character through the system code
/// page (D408), the dead-key bit kept.
#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyA(code: u32, mode: u32) -> u32 {
    MapVirtualKeyExA(code, mode, 0)
}

/// MapVirtualKeyExA: MapVirtualKeyExW's answer for `hkl`, MAPVK_VK_TO_CHAR's
/// character through the system code page as MapVirtualKeyA's (D408; the
/// same conversion for the Ex form is inferred, D790).
#[unsafe(no_mangle)]
pub extern "system" fn MapVirtualKeyExA(code: u32, mode: u32, hkl: SPtr) -> u32 {
    let hkl = nt_types::wide_s(hkl);
    let v = MapVirtualKeyExW(code, mode, nt_types::narrow(hkl));
    if mode == 2 && v & 0xFFFF != 0 { (v & 0x8000_0000) | u32::from(crate::old::proc::w_to_byte(v as u16)) } else { v }
}

#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanExW(ch: u16, hkl: SPtr) -> i16 {
    let hkl = nt_types::wide_s(hkl);
    call(op::KEYBOARD, &[k::VK_SCAN, u64::from(ch), hkl]) as u16 as i16
}

#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanW(ch: u16) -> i16 {
    VkKeyScanExW(ch, 0)
}

/// VkKeyScanA: the byte through the system code page (D408; r2
/// `vkscan-a-it-e8`).
#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanA(ch: i8) -> i16 {
    VkKeyScanW(crate::old::proc::byte_to_w(ch as u8))
}

/// `SHORT VkKeyScanExA(CHAR ch, HKL dwhkl)`: VkKeyScanA in the layout
/// `dwhkl` (D1314).
#[unsafe(no_mangle)]
pub extern "system" fn VkKeyScanExA(ch: i8, hkl: SPtr) -> i16 {
    VkKeyScanExW(crate::old::proc::byte_to_w(ch as u8), hkl)
}

/// `DWORD OemKeyScan(WORD wOemChar)`: the scan code of the key that types an
/// OEM character in the low word and VkKeyScan's shift state in the high one;
/// -1 for a character past 0xFF, one no key types, and one that takes
/// CTRL+ALT (Learn), whose shift state has the bits 2 and 4.
#[unsafe(no_mangle)]
pub extern "system" fn OemKeyScan(ch: u16) -> u32 {
    const NONE: u32 = u32::MAX;
    if ch > 0xFF {
        return NONE;
    }
    let (mut byte, mut w) = (ch as u8, 0u16);
    let to = crate::old::ptr::addr_of(&mut w);
    if crate::old::imports::MultiByteToWideChar(1, 0, crate::old::ptr::addr_of(&mut byte), 1, to, 1) != 1 {
        return NONE;
    }
    let key = VkKeyScanW(GuestPtr::of(&mut w).read()) as u16;
    let (vk, shift) = (u32::from(key & 0xFF), u32::from(key >> 8));
    if key == 0xFFFF || shift & 6 == 6 {
        return NONE;
    }
    MapVirtualKeyW(vk, 0) & 0xFFFF | shift << 16
}

#[unsafe(no_mangle)]
pub extern "system" fn GetKeyNameTextW(lparam: i32, buffer: Ptr, size: i32) -> i32 {
    let buffer = nt_types::wide(buffer);
    call(op::KEYBOARD, &[k::KEY_NAME, lparam as u32 as u64, buffer, size.max(0) as u64]) as i32
}

/// GetKeyNameTextA: the name through the system code page (D408; r2
/// `kn-a-it-1a-bytes`).
#[unsafe(no_mangle)]
pub extern "system" fn GetKeyNameTextA(lparam: i32, buffer: Ptr, size: i32) -> i32 {
    let buffer = nt_types::wide(buffer);
    let mut w = [0u16; 64];
    let n = GetKeyNameTextW(lparam, nt_types::narrow(crate::old::ptr::addr_of(&mut w)), size.clamp(0, 64));
    if n <= 0 {
        return 0;
    }
    let buffer = GuestPtr::<u8>::new(buffer);
    for (i, u) in w.iter().take(n as usize).enumerate() {
        buffer.add(i).write(crate::old::proc::w_to_byte(*u));
    }
    buffer.add(n as usize).write(0);
    n
}

// ------------------------------------------------------------ DefWindowProc (D415)

const VK_SHIFT: i32 = 0x10;
const VK_MENU: u64 = 0x12;
const VK_F4: u64 = 0x73;
const VK_F10: u64 = 0x79;
const WM_KEYDOWN: u32 = 0x100;
const WM_KEYUP: u32 = 0x101;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_SYSKEYUP: u32 = 0x105;
const WM_SYSCHAR: u32 = 0x106;
pub(crate) const WM_SYSCOMMAND: u32 = 0x112;
const WM_CONTEXTMENU: u32 = 0x7B;
const SC_MINIMIZE: u64 = 0xF020;
const SC_MAXIMIZE: u64 = 0xF030;
const SC_CLOSE: u64 = 0xF060;
pub(crate) const SC_RESTORE: u64 = 0xF120;
const SC_KEYMENU: u64 = 0xF100;
const SC_MOUSEMENU: u64 = 0xF090;
const CONTEXT: u64 = 1 << 29;

/// The last key-down DefWindowProc saw: thread id in the high half, the
/// virtual key in the low (D415: F10 or Alt released after it sends
/// SC_KEYMENU).
static LAST_DOWN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn root(hwnd: u64) -> u64 {
    match crate::old::focus::GetAncestor(nt_types::narrow(hwnd), 2) {
        0 => hwnd,
        r => r,
    }
}

/// DefWindowProc's key messages (D415; r2 `dp-*`): `None` for a message
/// it does not handle here.
pub fn default_key(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> Option<u64> {
    use core::sync::atomic::Ordering::Relaxed;
    let tid = u64::from(crate::old::imports::GetCurrentThreadId());
    let vk = wparam & 0xFF;
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            LAST_DOWN.store(tid << 32 | vk, Relaxed);
            if message == WM_SYSKEYDOWN {
                if vk == VK_F4 && lparam & CONTEXT != 0 {
                    SendMessageW(nt_types::narrow(root(hwnd)), WM_SYSCOMMAND, nt_types::narrow(SC_CLOSE), 0);
                } else if vk == VK_F10 && GetKeyState(VK_SHIFT) < 0 {
                    SendMessageW(nt_types::narrow(hwnd), WM_CONTEXTMENU, nt_types::narrow(hwnd), 0xFFFF_FFFF);
                }
            }
            Some(0)
        }
        WM_KEYUP | WM_SYSKEYUP => {
            let seen = LAST_DOWN.swap(0, Relaxed);
            // Alt's own release is WM_SYSKEYUP only when no key went down
            // while it was held (D406), whoever handled that key (r3
            // cc-combo-alt-down: no SC_KEYMENU).
            let alone = vk != VK_MENU || message == WM_SYSKEYUP;
            if (vk == VK_F10 || vk == VK_MENU) && alone && seen == tid << 32 | vk {
                SendMessageW(nt_types::narrow(root(hwnd)), WM_SYSCOMMAND, nt_types::narrow(SC_KEYMENU), 0);
            }
            Some(0)
        }
        WM_SYSCHAR => {
            if lparam & CONTEXT != 0 {
                SendMessageW(
                    nt_types::narrow(root(hwnd)),
                    WM_SYSCOMMAND,
                    nt_types::narrow(SC_KEYMENU),
                    nt_types::narrow(wparam & 0xFFFF),
                );
            }
            Some(0)
        }
        _ => None,
    }
}

/// DefWindowProc's WM_SYSCOMMAND: the menu bar's keyboard loop and the
/// close command (D415), and minimize, maximize and restore (D1206); `None`
/// for another command.
pub fn default_syscommand(hwnd: u64, wparam: u64, lparam: u64) -> Option<u64> {
    match wparam & 0xFFF0 {
        SC_KEYMENU => {
            crate::old::menu::bar_loop(hwnd, lparam & 0xFFFF);
            Some(0)
        }
        SC_CLOSE => {
            SendMessageW(nt_types::narrow(hwnd), 0x10, 0, 0);
            Some(0)
        }
        SC_MINIMIZE | SC_MAXIMIZE | SC_RESTORE => {
            let show = match wparam & 0xFFF0 {
                SC_MINIMIZE => 6,
                SC_MAXIMIZE => 3,
                _ => 9,
            };
            crate::old::geometry::show_window(hwnd, show, 0);
            Some(0)
        }
        // SC_MOUSEMENU: the bar's loop from a press at screen point
        // `lparam` (M9 Task 28, D446).
        SC_MOUSEMENU => {
            crate::old::menu::bar_mouse_loop(hwnd, lparam);
            Some(0)
        }
        // SC_SIZE and SC_MOVE of a child, whose frame is user32's (D1314).
        0xF000 | 0xF010 if crate::old::caption::move_size(hwnd, wparam, lparam) => Some(0),
        // SC_VSCROLL and SC_HSCROLL with the hit code: the bar's tracking
        // (M9 Task 28, D430; Windows sends 0xF080 with HTVSCROLL, r1).
        0xF070 | 0xF080 if matches!(wparam & 0xF, 6 | 7) => {
            crate::old::scroll::nc_button_down(hwnd, wparam & 0xF, lparam);
            Some(0)
        }
        _ => None,
    }
}

// ------------------------------------------------------------ IME messages (D410, D417)

const WM_CHAR: u32 = 0x102;
const WM_IME_COMPOSITION: u32 = 0x10F;
const WM_IME_CHAR: u32 = 0x286;
const WM_IME_KEYDOWN: u32 = 0x290;
const WM_IME_KEYUP: u32 = 0x291;
const GCS_RESULTSTR: u64 = 0x800;

/// DefWindowProc's IME messages (r3 `dp-ime*`): WM_IME_CHAR, WM_IME_KEYDOWN
/// and WM_IME_KEYUP post WM_CHAR, WM_KEYDOWN and WM_KEYUP as given, the
/// last error left alone; WM_IME_COMPOSITION with a result sends
/// WM_IME_CHAR for each UTF-16 unit of the context's result string; the
/// composition and context messages set the last error to 0.
pub fn default_ime(hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> u64 {
    let post = |m: u32| {
        if ansi {
            crate::old::PostMessageA(nt_types::narrow(hwnd), m, nt_types::narrow(wparam), nt_types::narrow(lparam));
        } else {
            crate::old::PostMessageW(nt_types::narrow(hwnd), m, nt_types::narrow(wparam), nt_types::narrow(lparam));
        }
    };
    match message {
        WM_IME_CHAR => post(WM_CHAR),
        WM_IME_KEYDOWN => post(WM_KEYDOWN),
        WM_IME_KEYUP => post(WM_KEYUP),
        WM_IME_COMPOSITION if lparam & GCS_RESULTSTR != 0 => {
            send_result(hwnd);
            crate::old::ptr::set_last_error(0);
        }
        _ => crate::old::ptr::set_last_error(0),
    }
    0
}

/// WM_IME_CHAR, lParam 1, for each unit of the window's context's result
/// string (D410), surrogates one by one.
fn send_result(hwnd: u64) {
    use nt_types::window::imm as i;
    let (ctx, e) = crate::old::call_e(op::IMM, &[i::GET_CONTEXT, hwnd]);
    if e != 0 || ctx == 0 {
        return;
    }
    let (size, e) = crate::old::call_e(op::IMM, &[i::GET_STRING, ctx, GCS_RESULTSTR, 0, 0]);
    if e != 0 || size as i64 <= 0 {
        return;
    }
    let Some(result) = HeapBlock::new(size) else { return };
    let (n, e) = crate::old::call_e(op::IMM, &[i::GET_STRING, ctx, GCS_RESULTSTR, result.addr(), size]);
    if e == 0 {
        // Each unit read from the scratch block after the last send: no
        // view of it across the program's WM_IME_CHAR handlers.
        let units = GuestSlice::new(GuestPtr::<u16>::new(result.addr()), (n.min(size) / 2) as usize);
        for k in 0..units.len() {
            SendMessageW(nt_types::narrow(hwnd), WM_IME_CHAR, nt_types::narrow(u64::from(units.get(k))), 1);
        }
    }
}

/// The composition events waiting for this thread (D418), each sent to
/// its window in order; a composition event's strings are in its context
/// once taken.
pub fn send_compositions() {
    use nt_types::window::imm as i;
    for _ in 0..4096 {
        let mut r = op::ImeEvent::default();
        let (got, e) = crate::old::call_e(op::IMM, &[i::TAKE, crate::old::ptr::addr_of(&mut r)]);
        if e != 0 || got == 0 {
            return;
        }
        SendMessageW(
            nt_types::narrow(r.hwnd),
            r.message as u32,
            nt_types::narrow(r.wparam),
            nt_types::narrow(r.lparam),
        );
    }
}

// ------------------------------------------------------------ the IME's forms of a control (D418)

const IMN_SETCOMPOSITIONFONT: u64 = 0xA;
const IMN_SETCOMPOSITIONWINDOW: u64 = 0xB;
const CFS_POINT: u32 = 0x2;
const SYSTEM_FONT: u64 = 13;

/// The context of `hwnd`, if any.
fn context(hwnd: u64) -> Option<u64> {
    use nt_types::window::imm as i;
    let (ctx, e) = crate::old::call_e(op::IMM, &[i::GET_CONTEXT, hwnd]);
    (e == 0 && ctx != 0).then_some(ctx)
}

/// WM_IME_NOTIFY(`n`) to the context's window, as imm32's setters send it.
fn notify_context(ctx: u64, n: u64) {
    use nt_types::window::imm as i;
    let (window, e) = crate::old::call_e(op::IMM, &[i::WINDOW, ctx]);
    if e == 0 && window != 0 {
        SendMessageW(nt_types::narrow(window), WM_IME_NOTIFY, nt_types::narrow(n), 0);
    }
}

/// A control's composition font (ImmSetCompositionFontW of its font, the
/// system font for none; D418, r3 `ctl-edit-setfocus-trace`).
pub fn ime_font(hwnd: u64, font: u64) {
    use nt_types::window::imm as i;
    let Some(ctx) = context(hwnd) else { return };
    let font = if font != 0 { font } else { crate::old::call_e(op::GDI_STOCK, &[SYSTEM_FONT]).0 };
    let mut lf = LogFontW::default();
    let lp = GuestPtr::of(&mut lf);
    let (n, e) = crate::old::call_e(op::GDI_OBJECT, &[font, size_of::<LogFontW>() as u64, lp.addr(), 0]);
    if e != 0 || n == 0 {
        return;
    }
    let (r, e) = crate::old::call_e(op::IMM, &[i::SET_FONT, ctx, lp.addr()]);
    if e == 0 && r & (1 << IMN_SETCOMPOSITIONFONT) != 0 {
        notify_context(ctx, IMN_SETCOMPOSITIONFONT);
    }
}

/// A control's composition window at its caret (ImmSetCompositionWindow
/// with CFS_POINT; D410, D418).
pub fn ime_caret(hwnd: u64, x: i32, y: i32) {
    use nt_types::window::imm as i;
    let Some(ctx) = context(hwnd) else { return };
    let mut form = CompositionForm { style: CFS_POINT, current_pos: Point { x, y }, ..CompositionForm::default() };
    let (r, e) = crate::old::call_e(op::IMM, &[i::SET_COMP_FORM, ctx, GuestPtr::of(&mut form).addr()]);
    if e == 0 && r & (1 << IMN_SETCOMPOSITIONWINDOW) != 0 {
        notify_context(ctx, IMN_SETCOMPOSITIONWINDOW);
    }
}

/// `BOOL CheckDBCSEnabledExt(void)` (phnt: "whether DBCS input is enabled in
/// the current session"): SM_DBCSENABLED's answer (inferred), FALSE for the
/// code pages there are (D314).
#[unsafe(no_mangle)]
pub extern "system" fn CheckDBCSEnabledExt() -> u32 {
    u32::from(crate::old::geometry::GetSystemMetrics(42) != 0)
}
