//! DefWindowProc, and ShowWindow with its relatives (M9 Tasks 04, 23 to 28 and 46).

use nt_types::abi::{PaintStruct, StartupInfoW};
use nt_types::create_process::STARTF_USESHOWWINDOW;
use nt_types::window as op;
use nt_types::winevent as we;

use crate::bridge::{Win32, ask, error, fail};
use crate::handle::Hwnd;
use crate::message::{Charset, LAST_MESSAGE, LParam, LResult, Message, WParam, wm};
use crate::paint::{BeginPaint, EndPaint};
use crate::ptr::GuestPtr;
use crate::window::{Window, ws};
use crate::{
    caption, cursor, dialog, draw, focus, geometry, hooks, imports as k, keyboard, menu, mouse, scroll, state,
    winevents,
};

/// `HT*`, `WM_NCHITTEST`'s answers.
mod ht {
    pub(super) const MENU: u64 = 5;
    pub(super) const HSCROLL: u64 = 6;
    pub(super) const VSCROLL: u64 = 7;
}

/// `SC_*`, `WM_SYSCOMMAND`'s commands.
mod sc {
    pub(super) const VSCROLL: u64 = 0xF070;
    pub(super) const HSCROLL: u64 = 0xF080;
    pub(super) const MOUSEMENU: u64 = 0xF090;
}

/// The system command `command` for the part of the frame `m` is about.
fn command(m: Message, command: u64) -> LResult {
    m.hwnd.send(wm::SYSCOMMAND, WParam::number(command | m.wp.wide()), m.lp);
    LResult::ZERO
}

/// What a message that has none answers.
const TRUE: LResult = LResult::TRUE;
const NONE: LResult = LResult::ZERO;

pub(crate) fn default_proc(m: Message, from: Charset) -> LResult {
    if m.id > LAST_MESSAGE {
        return NONE;
    }
    if !m.hwnd.exists() {
        return fail(error::INVALID_WINDOW_HANDLE);
    }
    // The handlers of the other files still take numbers.
    let (hwnd, wp, lp) = (m.hwnd.wide(), m.wp.wide(), m.lp.wide());
    let or_none = |answer: Option<u64>| LResult::number(answer.unwrap_or(0));
    let hosts = || ask(op::DEFAULT, (m.hwnd, m.id, m.wp, m.lp)).told();
    match m.id {
        // The window text (M9 Task 04 follow-up, D344): CREATESTRUCT's name.
        wm::NCCREATE => {
            state::default_nccreate(m, from);
            TRUE
        }
        wm::SETTEXT => {
            let set = state::default_settext(m, from);
            caption::repaint(hwnd, None);
            if set {
                winevents::window(we::event::NAME_CHANGE, m.hwnd, we::shell::REDRAW);
            }
            LResult::from(set)
        }
        wm::GETTEXT => LResult::number(state::default_gettext(m, from) as u64),
        wm::GETTEXTLENGTH => LResult::number(state::default_gettextlength(m.hwnd, from) as u64),
        // BeginPaint and EndPaint validate (Task 23 run r1, paint-validated).
        wm::PAINT => {
            let mut ps = PaintStruct::default();
            let ps = GuestPtr::of(&mut ps);
            if !BeginPaint(m.hwnd, ps).is_null() {
                EndPaint(m.hwnd, ps);
            }
            NONE
        }
        // WM_CLOSE's default destroys only that window (D235).
        wm::CLOSE => {
            crate::create::DestroyWindow(m.hwnd);
            NONE
        }
        // M9 Task 25 (D341, run r2): the client is the window less its frame;
        // WM_WINDOWPOSCHANGED sends WM_MOVE and WM_SIZE; a minimized window may open;
        // WM_DPICHANGED and WM_GETDPISCALEDSIZE do nothing (run r3, dpichanged-*).
        wm::NCCALCSIZE => {
            geometry::default_nccalc(hwnd, lp);
            NONE
        }
        wm::WINDOWPOSCHANGED => {
            geometry::default_poschanged(hwnd, lp);
            NONE
        }
        wm::QUERYOPEN => TRUE,
        // WM_INPUTLANGCHANGEREQUEST: the layout is taken (D407, r2 `dp-ilcreq`);
        // WM_INPUTLANGCHANGE needs nothing.
        wm::INPUTLANGCHANGEREQUEST => {
            keyboard::activate(lp, 0, hwnd);
            NONE
        }
        wm::INPUTLANGCHANGE => NONE,
        // IME messages (M9 Task 27, D410, D417, r3 `dp-ime*`).
        wm::IME_STARTCOMPOSITION..=wm::IME_COMPOSITION
        | wm::IME_SETCONTEXT
        | wm::IME_NOTIFY
        | wm::IME_CHAR
        | wm::IME_KEYDOWN
        | wm::IME_KEYUP => LResult::number(keyboard::default_ime(hwnd, m.id, wp, lp, from.is_ansi())),
        // Keys and system commands (M9 Task 27, D415).
        wm::KEYDOWN | wm::KEYUP | wm::SYSKEYDOWN | wm::SYSKEYUP | wm::SYSCHAR => {
            or_none(keyboard::default_key(hwnd, m.id, wp, lp))
        }
        // WH_CBT's HCBT_SYSCOMMAND first: a veto skips the command (D442).
        wm::SYSCOMMAND if hooks::installed(hooks::WH_CBT) && hooks::cbt(hooks::HCBT_SYSCOMMAND, m.wp, m.lp) => NONE,
        wm::SYSCOMMAND => keyboard::default_syscommand(hwnd, wp, lp).map_or_else(hosts, LResult::number),
        // Cursors and window icons (M9 Task 26, D369).
        wm::SETCURSOR => LResult::number(cursor::default_setcursor(hwnd, lp)),
        wm::SETICON => LResult::number(cursor::default_icon(hwnd, wp, true, lp)),
        wm::GETICON => LResult::number(cursor::default_icon(hwnd, wp, false, 0)),
        // WM_CTLCOLOR*: the window text colour on the button face, or on the window colour
        // for edits and list boxes, and that brush (M9 Task 26, D387; Windows documentation
        // of DefWindowProc).
        wm::CTLCOLORMSGBOX..=wm::CTLCOLORSTATIC => LResult::number(draw::default_ctlcolor(m.id, wp)),
        // WM_NCPAINT draws the menu bar (M9 Task 26, D370), a child's frame and the scroll
        // bars (D395).
        wm::NCPAINT => {
            menu::paint_bar(hwnd);
            scroll::paint_nonclient(hwnd);
            NONE
        }
        // The scroll bars are HTVSCROLL and HTHSCROLL, and a click there tracks them
        // (D395).
        wm::NCHITTEST => {
            LResult::number(scroll::hit_test(hwnd, lp).unwrap_or_else(|| mouse::default_hit_test(hwnd, lp)))
        }
        // The mouse (M9 Task 28, D430).
        wm::MOUSEACTIVATE
        | wm::CONTEXTMENU
        | wm::MOUSEMOVE
        | wm::RBUTTONUP
        | wm::MOUSEWHEEL
        | wm::XBUTTONUP
        | wm::MOUSEHWHEEL
        | wm::APPCOMMAND => or_none(mouse::default_mouse(hwnd, m.id, wp, lp)),
        // A press on a scroll bar is a system command first (M9 Task 28, D430; r1
        // `C.syscmd:0xf080`), which then tracks the bar.
        wm::NCLBUTTONDOWN if matches!(wp, ht::HSCROLL | ht::VSCROLL) => command(m, sc::HSCROLL),
        // A double click there is SC_VSCROLL with the hit code (0xF070 even for the
        // vertical bar, as the press's 0xF080 is), which tracks the bar as a press does (M9
        // Task 28, D449; r5 `t-sb-win-arrow-dbl`: `W.ncldbl:0x7 W.syscmd:0xf070+7
        // W.vscroll:1`).
        wm::NCLBUTTONDBLCLK if matches!(wp, ht::HSCROLL | ht::VSCROLL) => command(m, sc::VSCROLL),
        // A press on the menu bar is SC_MOUSEMENU with HTMENU and the screen point (M9 Task
        // 28, D446; r4 `M.syscmd:0xf090+5`), which runs the bar's loop.
        wm::NCLBUTTONDOWN if wp == ht::MENU => command(m, sc::MOUSEMENU),
        // The frame of a child that user32 draws (D1314).
        wm::NCLBUTTONDOWN if caption::button_down(hwnd, wp, lp) => NONE,
        wm::NCLBUTTONDBLCLK if caption::double_click(hwnd, wp, lp) => NONE,
        wm::NCACTIVATE => {
            // TRUE lets the change go on (Learn, WM_NCACTIVATE).
            caption::repaint(hwnd, Some(m.wp.is_true()));
            TRUE
        }
        // The keyboard cues' UI state (M9 Task 26, D397).
        wm::CHANGEUISTATE => LResult::number(dialog::change_ui_state(hwnd, wp)),
        wm::UPDATEUISTATE => LResult::number(dialog::update_ui_state(hwnd, wp)),
        wm::QUERYUISTATE => LResult::number(dialog::query_ui_state(hwnd)),
        wm::PRINT => {
            print(m);
            NONE
        }
        // WM_CANCELMODE releases the window's capture (M9 Task 26, run r3
        // cap-disable-capture-trace).
        wm::CANCELMODE => {
            focus::cancel_mode(hwnd);
            // And ends a menu (Windows documentation of WM_CANCELMODE).
            menu::EndMenu();
            NONE
        }
        _ => hosts(),
    }
}

/// WM_PRINT (D440, Learn's DefWindowProc for WM_PRINT): nothing for a hidden window under
/// PRF_CHECKVISIBLE; WM_ERASEBKGND under PRF_ERASEBKGND, then WM_PRINTCLIENT under
/// PRF_CLIENT, with the DC. PRF_NONCLIENT, PRF_CHILDREN and PRF_OWNED are not drawn.
fn print(m: Message) {
    const PRF_CHECKVISIBLE: u32 = 0x1;
    const PRF_CLIENT: u32 = 0x4;
    const PRF_ERASEBKGND: u32 = 0x8;
    let flags = m.lp.uint();
    if flags & PRF_CHECKVISIBLE != 0 && m.hwnd.style() & ws::VISIBLE == 0 {
        return;
    }
    if flags & PRF_ERASEBKGND != 0 {
        m.hwnd.send(wm::ERASEBKGND, m.wp, LParam::ZERO);
    }
    if flags & PRF_CLIENT != 0 {
        m.hwnd.send(wm::PRINTCLIENT, m.wp, m.lp);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcW(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> LResult {
    default_proc(Message::new(hwnd, message, wp, lp), Charset::Unicode)
}

#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcA(hwnd: Hwnd, message: u32, wp: WParam, lp: LParam) -> LResult {
    default_proc(Message::new(hwnd, message, wp, lp), Charset::Ansi)
}

// ------------------------------------------------------------ ShowWindow

/// `SW_*`.
pub(crate) mod sw {
    pub(crate) const HIDE: i32 = 0;
    pub(crate) const SHOWNORMAL: i32 = 1;
    pub(crate) const SHOWMINIMIZED: i32 = 2;
    pub(crate) const SHOWMAXIMIZED: i32 = 3;
    pub(crate) const SHOW: i32 = 5;
    pub(crate) const MINIMIZE: i32 = 6;
    pub(crate) const SHOWMINNOACTIVE: i32 = 7;
    pub(crate) const SHOWNA: i32 = 8;
    pub(crate) const RESTORE: i32 = 9;
    /// What the program that started this one asked for.
    pub(crate) const SHOWDEFAULT: i32 = 10;
    pub(crate) const FORCEMINIMIZE: i32 = 11;
}

/// What ShowWindow answers for a window that was visible.
const WAS_VISIBLE: u32 = 24;

/// `STARTUPINFO.wShowWindow` where the creator gave one, else `SW_SHOWDEFAULT` itself
/// (Learn's ShowWindow, D1138).
fn default_show() -> i32 {
    let mut si = StartupInfoW::default();
    k::GetStartupInfoW(GuestPtr::of(&mut si));
    if si.flags & STARTF_USESHOWWINDOW != 0 { i32::from(si.show_window) } else { sw::SHOWDEFAULT }
}

/// Does `command` minimize or maximize the window, or restore it from that?
fn changes_state(hwnd: Hwnd, command: i32) -> bool {
    match command {
        sw::SHOWMINIMIZED | sw::SHOWMAXIMIZED | sw::MINIMIZE | sw::SHOWMINNOACTIVE | sw::FORCEMINIMIZE => true,
        sw::SHOWNORMAL | sw::RESTORE => geometry::IsIconic(hwnd.raw()) != 0 || geometry::IsZoomed(hwnd.raw()) != 0,
        _ => false,
    }
}

/// ShowWindow (M9 Task 25, run r2 sw-*): WM_SHOWWINDOW and the SetWindowPos of the new
/// state; a hidden window shown gets WM_NCPAINT and WM_ERASEBKGND before it returns (Task
/// 24 run r1, show-trace). The value is 24 for a window that was visible, 0 otherwise.
/// Nothing is done to a window that is being destroyed (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn ShowWindow(hwnd: Hwnd, command: i32) -> u32 {
    let command = if command == sw::SHOWDEFAULT { default_show() } else { command };
    if hwnd.is_being_destroyed() {
        return fail(Win32::INVALID_PARAMETER);
    }
    // WH_CBT's HCBT_MINMAX before a minimize, a maximize, or a restore of a minimized or
    // maximized window (M9 Task 46, D442): a veto leaves the window as it is, and the value
    // says whether it was visible.
    if hooks::installed(hooks::WH_CBT)
        && hwnd.exists()
        && changes_state(hwnd, command)
        && hooks::cbt(hooks::HCBT_MINMAX, WParam::window(hwnd), LParam::number(u64::from(command as u32)))
    {
        return if hwnd.is_visible() { WAS_VISIBLE } else { 0 };
    }
    geometry::show_window(hwnd.wide(), command as u32, 0)
}

/// `BOOL AnimateWindow(HWND, DWORD ms, DWORD flags)`: the window is shown
/// (activated with AW_ACTIVATE) or, with AW_HIDE, hidden, at once: no
/// animation is played (D1139). A window that is so already fails, as Learn
/// has it.
#[unsafe(no_mangle)]
pub extern "system" fn AnimateWindow(hwnd: Hwnd, _ms: u32, flags: u32) -> u32 {
    const AW_HIDE: u32 = 0x1_0000;
    const AW_ACTIVATE: u32 = 0x2_0000;
    let hide = flags & AW_HIDE != 0;
    if !hwnd.exists() || hide != hwnd.is_visible() {
        return 0;
    }
    let command = match flags {
        _ if hide => sw::HIDE,
        f if f & AW_ACTIVATE != 0 => sw::SHOW,
        _ => sw::SHOWNA,
    };
    ShowWindow(hwnd, command);
    1
}

/// `BOOL CloseWindow(HWND hWnd)` (M11, D993): minimizes the window and does
/// not destroy it (Learn), as ShowWindow's SW_MINIMIZE does. TRUE for a
/// window; for a handle that is no window FALSE with
/// ERROR_INVALID_WINDOW_HANDLE (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn CloseWindow(hwnd: Hwnd) -> u32 {
    if !hwnd.is_valid() {
        return 0;
    }
    ShowWindow(hwnd, sw::MINIMIZE);
    1
}
