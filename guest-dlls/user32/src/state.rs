//! Window state, text and parents (M9 Task 04 follow-up, D344): IsWindow,
//! IsWindowVisible, EnableWindow and IsWindowEnabled, GetWindowThreadProcessId, GetParent
//! and SetParent, and the window text with DefWindowProc's part of it. The rules are
//! native run r1/r2 of `m9_wnd_state_probe`.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::abi::{CreateStructW, Point};
use nt_types::window::{self as op, class, focus as plan, query as q, text as t};
use nt_types::winevent as we;

use crate::bridge::{Win32, ask, error, fail, set_last};
use crate::create::{is_leaving, not_desktop};
use crate::handle::{HModule, Hwnd};
use crate::message::{Charset, LParam, Message, WParam, wm};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::send::sent;
use crate::strings::{Name, Text, Unit, Wide, converted_len};
use crate::window::{Window, desktop};
use crate::{focus, geometry, winevents};

/// user32's own module, the instance of the system classes.
static MODULE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn set_module(instance: HModule) {
    MODULE.store(instance.wide(), Ordering::Relaxed);
}

pub(crate) fn module() -> HModule {
    HModule::from_wide(MODULE.load(Ordering::Relaxed))
}

#[unsafe(no_mangle)]
pub extern "system" fn IsWindow(hwnd: Hwnd) -> u32 {
    ask(op::QUERY, (hwnd, q::IS_WINDOW)).told()
}

/// `void DisableProcessWindowsGhosting(void)` (M10 target program, D775):
/// nothing to turn off. minwine never replaces a window that stops
/// pumping messages with a ghost (it has no hung-window detection), so
/// every process behaves as if ghosting were already off. The last error
/// is left alone (inferred; m10_witcher_imports observes it).
#[unsafe(no_mangle)]
pub extern "system" fn DisableProcessWindowsGhosting() {}

#[unsafe(no_mangle)]
pub extern "system" fn IsWindowVisible(hwnd: Hwnd) -> u32 {
    ask(op::QUERY, (hwnd, q::VISIBLE)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn IsWindowEnabled(hwnd: Hwnd) -> u32 {
    ask(op::QUERY, (hwnd, q::ENABLED)).told()
}

/// Is the window's procedure one for UTF-16?
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowUnicode(hwnd: Hwnd) -> u32 {
    u32::from(hwnd.is_valid() && (hwnd.is_unicode() || hwnd.is_desktop()))
}

/// EnableWindow: WM_CANCELMODE before any disabling, the style change and WM_ENABLE only
/// when the state changes (run r1 enable-*); the value is nonzero if the window was
/// disabled. What counts is the state before WM_CANCELMODE, which may change it (native
/// run D35).
#[unsafe(no_mangle)]
pub extern "system" fn EnableWindow(hwnd: Hwnd, enable: u32) -> u32 {
    let was_disabled = match ask(op::QUERY, (hwnd, q::ENABLED)).ok::<bool>() {
        Ok(enabled) => !enabled,
        Err(e) => return fail(e),
    };
    // The desktop window is not this process's.
    if !not_desktop(hwnd) {
        return 0;
    }
    let (answer, enable) = (u32::from(was_disabled), enable != 0);
    if !enable {
        hwnd.send(wm::CANCELMODE, WParam::ZERO, LParam::ZERO);
        // The focus leaves a window being disabled and its descendants; the activation
        // stays (M9 Task 26, run r3 act-disable-focus-trace).
        if !was_disabled {
            focus::plan_of(plan::DROP_FOCUS, hwnd.wide(), 0);
        }
    }
    if enable == was_disabled {
        if let Err(e) = ask(op::ENABLE, (hwnd, enable)).ok::<u64>() {
            set_last(e);
            return answer;
        }
        hwnd.send(wm::ENABLE, WParam::number(u64::from(enable)), LParam::ZERO);
        winevents::raise(we::event::STATE_CHANGE, hwnd, we::objid::WINDOW);
    } else if !enable {
        // Its procedure may have enabled it: it is disabled again, and not told.
        match ask(op::QUERY, (hwnd, q::ENABLED)).ok() {
            Ok(false) => {}
            Ok(true) => {
                let _: u64 = ask(op::ENABLE, (hwnd, enable)).told();
            }
            Err(e) => set_last(e),
        }
    }
    answer
}

/// GetWindowThreadProcessId: the thread, and the process if `process` is not NULL; 0 and
/// ERROR_INVALID_WINDOW_HANDLE (`process` unchanged) for a bad window.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowThreadProcessId(hwnd: Hwnd, process: GuestPtr<u32>) -> u32 {
    let of = |which| ask(op::QUERY, (hwnd, which)).ok::<u32>();
    match of(q::THREAD).and_then(|thread| Ok((thread, of(q::PROCESS)?))) {
        Ok((thread, id)) => {
            if !process.is_null() {
                process.write(id);
            }
            thread
        }
        Err(e) => fail(e),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetParent(hwnd: Hwnd) -> Hwnd {
    ask(op::QUERY, (hwnd, q::PARENT)).told()
}

/// SetParent (D344, D366): the previous parent. A child that moves to a real parent keeps
/// its position in the new parent's client: SetWindowPos with SWP_NOSIZE | SWP_NOZORDER
/// (run r3 own-setparent-child-trace). A window that got its WM_NCDESTROY moves nowhere
/// any more (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn SetParent(hwnd: Hwnd, parent: Hwnd) -> Hwnd {
    if is_leaving(hwnd) {
        return fail(Win32::INVALID_PARAMETER);
    }
    // D719: the window's position in its new parent's client.
    let mut at = Point::default();
    let old = match ask(op::SET_PARENT, (hwnd, parent, GuestPtr::of(&mut at))).ok() {
        Ok(old) => old,
        Err(e) => return fail(e),
    };
    if !parent.is_null() && parent != desktop() && hwnd.is_child() {
        /// SWP_NOSIZE and SWP_NOZORDER.
        const MOVE: u32 = 0x1 | 0x4;
        geometry::set_window_pos(hwnd.wide(), 0, at.x, at.y, 0, 0, MOVE, 0);
    }
    winevents::raise(we::event::PARENT_CHANGE, hwnd, we::objid::WINDOW);
    old
}

/// GetDlgItem: the direct child with that id (ERROR_CONTROL_ID_NOT_FOUND). The desktop
/// window has none for a program (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItem(hwnd: Hwnd, id: i32) -> Hwnd {
    match ask(op::CLASS, (class::DLG_ITEM, hwnd, id)).ok() {
        Ok(item) => item,
        Err(error::INVALID_WINDOW_HANDLE) if hwnd.is_desktop() => fail(error::CONTROL_ID_NOT_FOUND),
        Err(e) => fail(e),
    }
}

// ------------------------------------------------------------ text

/// DefWindowProc's WM_NCCREATE (run r1 text-get-created): the window's text is
/// CREATESTRUCT's name (an ANSI one for DefWindowProcA, whose CREATESTRUCT user32
/// converted).
pub(crate) fn default_nccreate(m: Message, from: Charset) {
    /// Before a resource's ordinal, which names nothing here.
    const ORDINAL: u16 = 0xFFFF;
    let cs = m.lp.ptr::<CreateStructW>();
    if cs.is_null() {
        return;
    }
    let name = GuestPtr::<u16>::new(nt_types::wide(field!(cs, CreateStructW.name).read()));
    if name.is_null() || (!from.is_ansi() && name.read() == ORDINAL) {
        return;
    }
    default_settext(m.with_lp(LParam::at(name)), from);
}

/// DefWindowProc's WM_SETTEXT: TRUE.
pub(crate) fn default_settext(m: Message, from: Charset) -> bool {
    let text = if from.is_ansi() { Name::text(m.lp.ptr::<u8>()) } else { Name::text(m.lp.ptr::<u16>()) };
    let Some(text) = text else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    ask(op::TEXT, (m.hwnd, t::SET, text.ptr())).told()
}

/// The first units of the window's text, as the host keeps it, in the buffer `to` with a
/// NUL; how many.
fn stored_text(hwnd: Hwnd, to: GuestPtr<u16>, room: u64) -> usize {
    ask(op::TEXT, (hwnd, t::GET, to, room)).told::<u64>() as usize
}

/// DefWindowProc's WM_GETTEXT (run r1 text-def-gettext*): at most `count - 1` characters
/// and a NUL; the characters copied. ANSI: the text in the ANSI code page, in bytes.
pub(crate) fn default_gettext(m: Message, to: Charset) -> usize {
    let room = m.wp.wide();
    if !to.is_ansi() {
        return stored_text(m.hwnd, m.lp.ptr(), room);
    }
    if room == 0 {
        return 0;
    }
    // A size of -1 has room for the NUL (native runs D35 and D37).
    if m.wp.int() == -1 {
        let to = m.lp.ptr::<u8>();
        if !to.is_null() {
            to.write(0);
        }
        return 0;
    }
    stored_ansi(m.hwnd).map_or(0, |text| text.give(GuestSlice::new(m.lp.ptr(), room as usize)))
}

/// The window's text in the ANSI code page.
fn stored_ansi(hwnd: Hwnd) -> Option<Text<u8>> {
    Text::converted(hwnd.stored_text()?.all())
}

/// DefWindowProc's WM_GETTEXTLENGTH: characters, bytes for ANSI.
pub(crate) fn default_gettextlength(hwnd: Hwnd, to: Charset) -> usize {
    if !to.is_ansi() {
        return ask(op::TEXT, (hwnd, t::LENGTH)).told::<u64>() as usize;
    }
    hwnd.stored_text().map_or(0, |text: Wide| converted_len(text.all()))
}

/// SetWindowText sends WM_SETTEXT (run r1, text-set-trace) and answers TRUE whatever the
/// procedure returns, even for a bad window, whose error is ERROR_INVALID_WINDOW_HANDLE
/// (run r2 text-set-*).
fn set_text<U: Unit>(hwnd: Hwnd, text: GuestPtr<U>) -> u32 {
    if hwnd.is_valid() {
        sent(Message::new(hwnd, wm::SETTEXT, WParam::ZERO, LParam::at(text)), U::SET);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTextW(hwnd: Hwnd, text: GuestPtr<u16>) -> u32 {
    set_text(hwnd, text)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowTextA(hwnd: Hwnd, text: GuestPtr<u8>) -> u32 {
    set_text(hwnd, text)
}

/// GetWindowText (run r2 text-get-*): a count of 0 copies nothing; otherwise the buffer
/// starts empty, also for a bad window (ERROR_INVALID_WINDOW_HANDLE) and the desktop
/// window (no text, no error); then WM_GETTEXT with the caller's buffer and count (run r1
/// text-get-trace). Another process's window: its stored title, with no message, as on
/// Windows (D538).
fn get_text<U: Unit>(hwnd: Hwnd, buf: GuestPtr<U>, count: i32, foreign: impl FnOnce() -> usize) -> i32 {
    if count == 0 {
        return 0;
    }
    if !buf.is_null() {
        buf.write(U::default());
    }
    if !hwnd.is_valid() || hwnd.is_desktop() {
        return 0;
    }
    if hwnd.is_foreign() {
        return foreign() as i32;
    }
    let count = WParam::number(i64::from(count) as u64);
    sent(Message::new(hwnd, wm::GETTEXT, count, LParam::at(buf)), U::SET).int()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextW(hwnd: Hwnd, buf: GuestPtr<u16>, count: i32) -> i32 {
    get_text(hwnd, buf, count, || stored_text(hwnd, buf, i64::from(count) as u64))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextA(hwnd: Hwnd, buf: GuestPtr<u8>, count: i32) -> i32 {
    get_text(hwnd, buf, count, || {
        // The bytes that fit, whatever character they cut (native run D35); a negative
        // count has room for none.
        let Ok(room) = usize::try_from(count) else { return 0 };
        stored_ansi(hwnd).map_or(0, |text| text.give(GuestSlice::new(buf, room)))
    })
}

fn text_length(hwnd: Hwnd, to: Charset) -> i32 {
    // The desktop window has no text, which is no error (native run D36).
    if !hwnd.is_valid() || hwnd.is_desktop() {
        return 0;
    }
    if hwnd.is_foreign() {
        return default_gettextlength(hwnd, to) as i32;
    }
    sent(Message::plain(hwnd, wm::GETTEXTLENGTH), to).int()
}

/// GetWindowTextLength: WM_GETTEXTLENGTH; a procedure of the other character set is asked
/// for its text, which is measured (run r1, text-length-a-window-trace).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextLengthW(hwnd: Hwnd) -> i32 {
    text_length(hwnd, Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowTextLengthA(hwnd: Hwnd) -> i32 {
    text_length(hwnd, Charset::Ansi)
}

/// `int InternalGetWindowText(HWND hWnd, LPWSTR pString, int cchMaxCount)`: the text
/// minwine keeps for the window, of any process, with no message; cut to the buffer. 0
/// without one.
#[unsafe(no_mangle)]
pub extern "system" fn InternalGetWindowText(hwnd: Hwnd, buf: GuestPtr<u16>, count: i32) -> i32 {
    if count <= 0 {
        // No error (native run D36).
        return fail(Win32::SUCCESS);
    }
    if buf.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    buf.write(0);
    if !hwnd.is_valid() || hwnd.is_desktop() {
        return 0;
    }
    stored_text(hwnd, buf, count as u64) as i32
}
