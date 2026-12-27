//! Window state, text and parents (M9 Task 04 follow-up, D344): IsWindow,
//! IsWindowVisible, EnableWindow and IsWindowEnabled,
//! GetWindowThreadProcessId, GetParent and SetParent, the window text
//! (DefWindowProc's part is in `lib.rs`) and SetClassLong(Ptr). The rules
//! are native run r1/r2 of `m9_wnd_state_probe`.

use crate::imports::HeapBlock;
use crate::proc;
use crate::ptr::GuestPtr;
use crate::{SendMessageA, SendMessageW, call, call_e, ptr};
use core::sync::atomic::{AtomicU64, Ordering};
use guest_common::field;
use nt_types::abi::{CreateStructW, Point, WndClassExW, WndClassW};
use nt_types::window::{self as op, class, query as q, text as t};
use nt_types::{Ptr, SPtr, winevent as we};

const WM_ENABLE: u32 = 0x0A;
const WM_SETTEXT: u32 = 0x0C;
const WM_GETTEXT: u32 = 0x0D;
const WM_GETTEXTLENGTH: u32 = 0x0E;
const WM_CANCELMODE: u32 = 0x1F;

fn query(hwnd: u64, which: u64) -> u64 {
    call(op::QUERY, &[hwnd, which])
}

#[unsafe(no_mangle)]
pub extern "system" fn IsWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    query(hwnd, q::IS_WINDOW) as u32
}

/// `void DisableProcessWindowsGhosting(void)` (M10 target program, D775):
/// nothing to turn off. minwine never replaces a window that stops
/// pumping messages with a ghost (it has no hung-window detection), so
/// every process behaves as if ghosting were already off. The last error
/// is left alone (inferred; m10_witcher_imports observes it).
#[unsafe(no_mangle)]
pub extern "system" fn DisableProcessWindowsGhosting() {}

#[unsafe(no_mangle)]
pub extern "system" fn IsWindowVisible(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    query(hwnd, q::VISIBLE) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn IsWindowEnabled(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    query(hwnd, q::ENABLED) as u32
}

/// EnableWindow: WM_CANCELMODE before any disabling, the style change and
/// WM_ENABLE only when the state changes (run r1 enable-*); the value is
/// nonzero if the window was disabled.
#[unsafe(no_mangle)]
pub extern "system" fn EnableWindow(hwnd: SPtr, enable: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let (enabled, e) = call_e(op::QUERY, &[hwnd, q::ENABLED]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    // The desktop window is not this process's (not observed natively).
    if hwnd == crate::geometry::GetDesktopWindow() {
        ptr::set_last_error(5);
        return 0;
    }
    let was_disabled = enabled == 0;
    let enable = enable != 0;
    if !enable {
        SendMessageW(nt_types::narrow(hwnd), WM_CANCELMODE, 0, 0);
        // The focus leaves a window being disabled and its descendants;
        // the activation stays (M9 Task 26, run r3 act-disable-focus-trace).
        if !was_disabled {
            crate::focus::plan_of(nt_types::window::focus::DROP_FOCUS, hwnd, 0);
        }
    }
    if enable == was_disabled {
        let (_, e) = call_e(op::ENABLE, &[hwnd, u64::from(enable)]);
        if e != 0 {
            ptr::set_last_error(e);
            return u32::from(was_disabled);
        }
        SendMessageW(nt_types::narrow(hwnd), WM_ENABLE, nt_types::narrow(u64::from(enable)), 0);
        crate::winevents::raise(we::event::STATE_CHANGE, hwnd, we::objid::WINDOW);
    }
    u32::from(was_disabled)
}

/// GetWindowThreadProcessId: the thread, and the process if `pid` is not
/// NULL; 0 and ERROR_INVALID_WINDOW_HANDLE (pid unchanged) for a bad window.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowThreadProcessId(hwnd: SPtr, pid: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let pid = nt_types::wide(pid);
    let (tid, e) = call_e(op::QUERY, &[hwnd, q::THREAD]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if pid != 0 {
        ptr::write_u32(pid, call(op::QUERY, &[hwnd, q::PROCESS]) as u32);
    }
    tid as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetParent(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    query(hwnd, q::PARENT)
}

/// SetParent (D344, D366): the previous parent. A child that moves to a
/// real parent keeps its position in the new parent's client: SetWindowPos
/// with SWP_NOSIZE | SWP_NOZORDER (run r3 own-setparent-child-trace).
#[unsafe(no_mangle)]
pub extern "system" fn SetParent(hwnd: SPtr, parent: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let parent = nt_types::wide_s(parent);
    // D719: the window's position in its new parent's client.
    let mut at = Point::default();
    let (old, e) = call_e(op::SET_PARENT, &[hwnd, parent, ptr::addr_of(&mut at)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let desktop = crate::geometry::GetDesktopWindow();
    let child = call_e(op::LONG, &[hwnd, (-16i64) as u64, 0, 0, 4, 0]).0 & 0x4000_0000 != 0;
    if parent != 0 && parent != desktop && child {
        crate::geometry::set_window_pos(hwnd, 0, at.x, at.y, 0, 0, 0x5, 0);
    }
    crate::winevents::raise(we::event::PARENT_CHANGE, hwnd, we::objid::WINDOW);
    old
}

/// GetDlgItem: the direct child with that id (ERROR_CONTROL_ID_NOT_FOUND).
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItem(hwnd: SPtr, id: i32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::CLASS, &[class::DLG_ITEM, hwnd, id as i64 as u64])
}

pub(crate) fn class_name(hwnd: u64, buf: u64, count: i32, ansi: bool) -> i32 {
    if !ansi {
        return call(op::CLASS, &[class::NAME, hwnd, buf, count.max(0) as u64]) as i32;
    }
    if count <= 0 {
        return call(op::CLASS, &[class::NAME, hwnd, buf, 0]) as i32;
    }
    let Some(w) = crate::proc::buf(2 * 257) else { return 0 };
    let n = call(op::CLASS, &[class::NAME, hwnd, w.addr(), 257]);
    if n == 0 {
        return 0;
    }
    let Some(a) = proc::w_to_a(w.addr()) else { return 0 };
    let k = (ptr::strlen(a.addr()) as u64).min(count as u64 - 1);
    ptr::copy(buf, a.addr(), k);
    GuestPtr::<u8>::new(buf).add(k as usize).write(0);
    k as i32
}

/// GetClassName: at most `count - 1` characters and a NUL; a count of 0 is
/// ERROR_INSUFFICIENT_BUFFER (run r3 own-classname-*); the A form counts
/// bytes.
#[unsafe(no_mangle)]
pub extern "system" fn GetClassNameW(hwnd: SPtr, buf: Ptr, count: i32) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let buf = nt_types::wide(buf);
    class_name(hwnd, buf, count, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassNameA(hwnd: SPtr, buf: Ptr, count: i32) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let buf = nt_types::wide(buf);
    class_name(hwnd, buf, count, true)
}

/// user32's own module handle, the instance of the system classes.
static MODULE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn set_module(instance: u64) {
    MODULE.store(instance, Ordering::Relaxed);
}

pub(crate) fn module() -> u64 {
    MODULE.load(Ordering::Relaxed)
}

/// GetClassInfo's and GetClassInfoEx's common part (D366, D1103): the class's
/// fields in the WNDCLASSEX at `wcx`, whose cbSize is neither read nor
/// written; lpszClassName is the caller's name (run r3 own-classinfo-name
/// same), lpfnWndProc one for the caller's character set, hInstance the one
/// asked for, NULL for user32's own. The class's atom, or 0 with
/// ERROR_CLASS_DOES_NOT_EXIST for a class unknown or of another instance.
fn class_info(instance: u64, name: u64, wcx: u64, ansi: bool) -> u32 {
    let w = if ansi && name > 0xFFFF {
        let Some(b) = proc::a_to_w(name) else {
            ptr::set_last_error(8);
            return 0;
        };
        Some(b)
    } else {
        None
    };
    let n = w.as_ref().map_or(name, |b| b.addr());
    let flags = if ansi { class::INFO_ANSI } else { 0 };
    let atom = call(op::CLASS, &[class::INFO, instance, n, wcx, flags]) as u32;
    if atom != 0 {
        // WNDCLASSEXA has WNDCLASSEXW's layout.
        let wc = GuestPtr::<WndClassExW>::new(wcx);
        field!(wc, WndClassExW.class_name).write(nt_types::narrow(name));
        let menu = field!(wc, WndClassExW.menu_name);
        menu.write(nt_types::narrow(menu_name_for(nt_types::wide(menu.read()), ansi)));
        if instance == MODULE.load(Ordering::Relaxed) {
            field!(wc, WndClassExW.instance).write(0);
        }
    }
    atom
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoExW(instance: Ptr, name: Ptr, wcx: Ptr) -> u32 {
    class_info(nt_types::wide(instance), nt_types::wide(name), nt_types::wide(wcx), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoExA(instance: Ptr, name: Ptr, wcx: Ptr) -> u32 {
    class_info(nt_types::wide(instance), nt_types::wide(name), nt_types::wide(wcx), true)
}

/// GetClassInfo: [`class_info`] in a WNDCLASS, which has no cbSize and no small
/// icon. A failure leaves the caller's alone; a bad pointer is an access
/// violation, not an error as GetClassInfoEx's (D1103).
fn class_info_short(instance: u64, name: u64, wc: u64, ansi: bool) -> u32 {
    let mut ex = WndClassExW { cb_size: size_of::<WndClassExW>() as u32, ..WndClassExW::default() };
    let atom = class_info(instance, name, ptr::addr_of(&mut ex), ansi);
    if atom != 0 {
        GuestPtr::<WndClassW>::new(wc).write(WndClassW {
            style: ex.style,
            wnd_proc: ex.wnd_proc,
            cls_extra: ex.cls_extra,
            wnd_extra: ex.wnd_extra,
            instance: ex.instance,
            icon: ex.icon,
            cursor: ex.cursor,
            background: ex.background,
            menu_name: ex.menu_name,
            class_name: ex.class_name,
            ..WndClassW::default()
        });
    }
    atom
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoW(instance: Ptr, name: Ptr, wc: Ptr) -> u32 {
    class_info_short(nt_types::wide(instance), nt_types::wide(name), nt_types::wide(wc), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassInfoA(instance: Ptr, name: Ptr, wc: Ptr) -> u32 {
    class_info_short(nt_types::wide(instance), nt_types::wide(name), nt_types::wide(wc), true)
}

fn find(parent: u64, after: u64, class: u64, title: u64, ansi: bool) -> u64 {
    let cw = if ansi && class > 0xFFFF { proc::a_to_w(class) } else { None };
    let tw = if ansi && title != 0 { proc::a_to_w(title) } else { None };
    let c = cw.as_ref().map_or(class, |b| b.addr());
    let t = tw.as_ref().map_or(title, |b| b.addr());
    call(op::CLASS, &[class::FIND, parent, after, c, t])
}

/// FindWindow: the top-level windows by class and title (case-insensitive,
/// D366).
#[unsafe(no_mangle)]
pub extern "system" fn FindWindowW(class: Ptr, title: Ptr) -> u64 {
    let class = nt_types::wide(class);
    let title = nt_types::wide(title);
    find(0, 0, class, title, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn FindWindowA(class: Ptr, title: Ptr) -> u64 {
    let class = nt_types::wide(class);
    let title = nt_types::wide(title);
    find(0, 0, class, title, true)
}

/// FindWindowEx: a parent's direct children after `after`.
#[unsafe(no_mangle)]
pub extern "system" fn FindWindowExW(parent: SPtr, after: SPtr, class: Ptr, title: Ptr) -> u64 {
    let parent = nt_types::wide_s(parent);
    let after = nt_types::wide_s(after);
    let class = nt_types::wide(class);
    let title = nt_types::wide(title);
    find(parent, after, class, title, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn FindWindowExA(parent: SPtr, after: SPtr, class: Ptr, title: Ptr) -> u64 {
    let parent = nt_types::wide_s(parent);
    let after = nt_types::wide_s(after);
    let class = nt_types::wide(class);
    let title = nt_types::wide(title);
    find(parent, after, class, title, true)
}

// ------------------------------------------------------------ text

/// DefWindowProc's WM_NCCREATE (run r1 text-get-created): the window's
/// text is CREATESTRUCT's name (an ANSI one for DefWindowProcA, whose
/// CREATESTRUCT user32 converted).
pub(crate) fn default_nccreate(hwnd: u64, cs: u64, ansi: bool) {
    if cs == 0 {
        return;
    }
    let name = field!(GuestPtr::<CreateStructW>::new(cs), CreateStructW.name).read();
    // A resource ordinal (0xFFFF, id) names nothing here.
    if name == 0 || (!ansi && ptr::read_u16(nt_types::wide(name)) == 0xFFFF) {
        return;
    }
    default_settext(hwnd, nt_types::wide(name), ansi);
}

/// DefWindowProc's WM_SETTEXT: TRUE.
pub(crate) fn default_settext(hwnd: u64, text: u64, ansi: bool) -> u64 {
    if ansi && text != 0 {
        let Some(w) = proc::a_to_w(text) else {
            ptr::set_last_error(8);
            return 0;
        };
        return call(op::TEXT, &[hwnd, t::SET, w.addr()]);
    }
    call(op::TEXT, &[hwnd, t::SET, text])
}

/// The window's text as a new NUL-terminated UTF-16 string.
fn text_copy(hwnd: u64) -> Option<HeapBlock> {
    let n = call(op::TEXT, &[hwnd, t::LENGTH]);
    let b = crate::proc::buf(2 * (n + 1))?;
    call(op::TEXT, &[hwnd, t::GET, b.addr(), n + 1]);
    Some(b)
}

/// DefWindowProc's WM_GETTEXT (run r1 text-def-gettext*): at most
/// `count - 1` characters and a NUL; the characters copied. ANSI: the text
/// in the ANSI code page, in bytes.
pub(crate) fn default_gettext(hwnd: u64, count: u64, buf: u64, ansi: bool) -> u64 {
    if !ansi {
        return call(op::TEXT, &[hwnd, t::GET, buf, count]);
    }
    if count == 0 {
        return 0;
    }
    let Some(w) = text_copy(hwnd) else { return 0 };
    let Some(a) = proc::w_to_a(w.addr()) else { return 0 };
    let n = (ptr::strlen(a.addr()) as u64).min(count - 1);
    ptr::copy(buf, a.addr(), n);
    GuestPtr::<u8>::new(buf).add(n as usize).write(0);
    n
}

/// DefWindowProc's WM_GETTEXTLENGTH: characters, bytes for ANSI.
pub(crate) fn default_gettextlength(hwnd: u64, ansi: bool) -> u64 {
    if !ansi {
        return call(op::TEXT, &[hwnd, t::LENGTH]);
    }
    let Some(w) = text_copy(hwnd) else { return 0 };
    proc::w_to_a(w.addr()).map_or(0, |a| ptr::strlen(a.addr()) as u64)
}

/// A valid window of this process, else ERROR_INVALID_WINDOW_HANDLE.
pub(crate) fn valid(hwnd: u64) -> bool {
    if call_e(op::QUERY, &[hwnd, q::IS_WINDOW]).0 == 0 {
        ptr::set_last_error(1400);
        return false;
    }
    true
}

/// SetWindowTextW sends WM_SETTEXT (run r1, text-set-trace) and answers
/// TRUE whatever the procedure returns, even for a bad window, whose error
/// is ERROR_INVALID_WINDOW_HANDLE (run r2 text-set-*).
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTextW(hwnd: SPtr, text: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let text = nt_types::wide(text);
    if valid(hwnd) {
        SendMessageW(nt_types::narrow(hwnd), WM_SETTEXT, 0, nt_types::narrow(text));
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTextA(hwnd: SPtr, text: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let text = nt_types::wide(text);
    if valid(hwnd) {
        SendMessageA(nt_types::narrow(hwnd), WM_SETTEXT, 0, nt_types::narrow(text));
    }
    1
}

/// GetWindowText's common part (run r2 text-get-*): a count of 0 copies
/// nothing; otherwise the buffer starts empty, also for a bad window
/// (ERROR_INVALID_WINDOW_HANDLE) and the desktop window (no text, no
/// error); then WM_GETTEXT with the caller's buffer and count (run r1
/// text-get-trace). Every window is this process's (D334).
fn get_text(hwnd: u64, buf: u64, count: i32, ansi: bool) -> i32 {
    if count == 0 {
        return 0;
    }
    if buf != 0 {
        if ansi {
            ptr::write_u8(buf, 0);
        } else {
            ptr::write_u16(buf, 0);
        }
    }
    if !valid(hwnd) || hwnd == crate::geometry::GetDesktopWindow() {
        return 0;
    }
    // Another process's window: its stored title, with no message, as on
    // Windows (D538).
    if foreign(hwnd) {
        return foreign_text(hwnd, buf, count, ansi);
    }
    let wp = count as i64 as u64;
    (if ansi {
        SendMessageA(nt_types::narrow(hwnd), WM_GETTEXT, nt_types::narrow(wp), nt_types::narrow(buf))
    } else {
        SendMessageW(nt_types::narrow(hwnd), WM_GETTEXT, nt_types::narrow(wp), nt_types::narrow(buf))
    }) as i32
}

/// Is `hwnd` a window of another process (D538)?
pub(crate) fn foreign(hwnd: u64) -> bool {
    hwnd != crate::geometry::GetDesktopWindow()
        && call(op::QUERY, &[hwnd, q::PROCESS]) as u32 != crate::imports::GetCurrentProcessId()
}

/// Another process's window title from the window table (D538), into
/// `buf` (`count` units or bytes, with a NUL).
fn foreign_text(hwnd: u64, buf: u64, count: i32, ansi: bool) -> i32 {
    if !ansi {
        return call(op::TEXT, &[hwnd, t::GET, buf, count as i64 as u64]) as i32;
    }
    let n = call(op::TEXT, &[hwnd, t::LENGTH]);
    let Some(w) = crate::proc::buf(2 * (n + 1)) else { return 0 };
    let got = call(op::TEXT, &[hwnd, t::GET, w.addr(), n + 1]);
    let bytes = crate::imports::WideCharToMultiByte(0, 0, w.addr(), got as i32, buf, count - 1, 0, 0).max(0);
    GuestPtr::<u8>::new(buf).add(bytes as usize).write(0);
    bytes
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextW(hwnd: SPtr, buf: Ptr, count: i32) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let buf = nt_types::wide(buf);
    get_text(hwnd, buf, count, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextA(hwnd: SPtr, buf: Ptr, count: i32) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let buf = nt_types::wide(buf);
    get_text(hwnd, buf, count, true)
}

/// GetWindowTextLengthW: WM_GETTEXTLENGTH; for an ANSI procedure, its
/// text is fetched with WM_GETTEXT and measured in UTF-16 (run r1,
/// text-length-a-window-trace).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextLengthW(hwnd: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    if !valid(hwnd) {
        return 0;
    }
    if foreign(hwnd) {
        return call(op::TEXT, &[hwnd, t::LENGTH]) as i32;
    }
    let n = SendMessageW(nt_types::narrow(hwnd), WM_GETTEXTLENGTH, 0, 0);
    if crate::IsWindowUnicode(nt_types::narrow(hwnd)) != 0 || n == 0 {
        return n as i32;
    }
    let Some(b) = crate::proc::buf(n + 1) else { return n as i32 };
    ptr::fill(b.addr(), n + 1, 0);
    let got = SendMessageA(nt_types::narrow(hwnd), WM_GETTEXT, nt_types::narrow(n + 1), nt_types::narrow(b.addr()));
    let units = crate::imports::MultiByteToWideChar(0, 0, b.addr(), got as i32, 0, 0);
    units.max(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextLengthA(hwnd: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    if !valid(hwnd) {
        return 0;
    }
    SendMessageA(nt_types::narrow(hwnd), WM_GETTEXTLENGTH, 0, 0) as i32
}

// ------------------------------------------------------------ class longs

pub(crate) const GCLP_MENUNAME: i32 = -8;

/// The value a class keeps for a menu name: a copy of a string (run r1
/// cl-get-menuname: not the caller's pointer), a resource ordinal as it is.
/// The copy is the block that comes with it, which is to live as long as the
/// process: a program may hold the pointer after the class is gone. It has the
/// string in UTF-16 and, after its NUL, in ANSI, for the A functions
/// ([`menu_name_for`], D1103).
pub(crate) fn menu_name(value: u64, ansi: bool) -> Option<(u64, Option<HeapBlock>)> {
    if value <= 0xFFFF {
        return Some((value, None));
    }
    let (w, a) = if ansi { (proc::a_to_w(value)?, None) } else { (proc::w_copy(value)?, Some(proc::w_to_a(value)?)) };
    let a = a.as_ref().map_or(value, |b| b.addr());
    let (wide, narrow) = (2 * (ptr::wcslen(w.addr()) as u64 + 1), ptr::strlen(a) as u64 + 1);
    let both = proc::buf(wide + narrow)?;
    ptr::copy(both.addr(), w.addr(), wide);
    ptr::copy(both.addr() + wide, a, narrow);
    Some((both.addr(), Some(both)))
}

/// A class's menu name `value`, as [`menu_name`] made it, for an ANSI or a
/// Unicode caller.
pub(crate) fn menu_name_for(value: u64, ansi: bool) -> u64 {
    if ansi && value > 0xFFFF { value + 2 * (ptr::wcslen(value) as u64 + 1) } else { value }
}

pub(crate) fn set_class_long(hwnd: u64, index: i32, value: u64, width: u64, ansi: bool) -> u64 {
    // A cursor or icon index with a value that is no such object keeps the
    // class's value and answers it, with the error (M9 Task 26, run r3
    // cur-class-set-garbage 0x10005 1402, icon-class-set-garbage).
    // (A 32-bit setter of these pointer-sized indices is
    // ERROR_INVALID_INDEX first, run r1 cl-setw-cursor.)
    if width == 8 && matches!(index, -12 | -14 | -34) && value != 0 && !crate::cursor::is_image(value) {
        let old = call_e(op::CLASS_LONG, &[hwnd, index as u64, 0, 0, width, u64::from(ansi)]);
        ptr::set_last_error(if old.1 != 0 {
            old.1
        } else if index == -12 {
            1402
        } else {
            1414
        });
        return old.0;
    }
    if index != GCLP_MENUNAME {
        return call(op::CLASS_LONG, &[hwnd, index as u64, 1, value, width, u64::from(ansi)]);
    }
    let Some((value, block)) = menu_name(value, ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    let (old, error) = call_e(op::CLASS_LONG, &[hwnd, index as u64, 1, value, width, u64::from(ansi)]);
    if error != 0 {
        ptr::set_last_error(error);
        return old;
    }
    block.map(HeapBlock::into_raw);
    menu_name_for(old, ansi)
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn SetClassLongPtrW(hwnd: u64, index: i32, value: u64) -> u64 {
    set_class_long(hwnd, index, value, crate::ptr_width(index), false)
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn SetClassLongPtrA(hwnd: u64, index: i32, value: u64) -> u64 {
    set_class_long(hwnd, index, value, crate::ptr_width(index), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetClassLongW(hwnd: SPtr, index: i32, value: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    set_class_long(hwnd, index, u64::from(value), crate::long_width(index), false) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetClassLongA(hwnd: SPtr, index: i32, value: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    set_class_long(hwnd, index, u64::from(value), crate::long_width(index), true) as u32
}
