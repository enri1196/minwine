//! What a program asks about windows, threads and their input state, and the
//! small calls that act on one window (D1314): GetGUIThreadInfo,
//! GetTitleBarInfo, RealGetWindowClass, IsHungAppWindow, OpenIcon, EndTask and
//! the rest. The rules are Learn's; for functions Learn does not have, phnt's
//! declarations, and what neither says is marked as inferred. An export
//! without A or W is the A one (inferred), an alias in `exports.def`.

use crate::ptr::{self, GuestPtr};
use crate::state::{IsWindow, foreign, valid};
use crate::{call, call_e, caption, focus, geometry, imports as k, proc};
use controls::caption as bar;
use guest_common::field;
use nt_types::abi::{CreateStructW, GuiThreadInfo, Plain, Rect, TitleBarInfo};
use nt_types::window::{self as op, ThreadInput, focus as f, note, relation as rel};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_PARAMETER: u32 = 87;
pub(crate) const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const ERROR_INVALID_INDEX: u32 = 1413;

const GWL_STYLE: i32 = -16;
const GWLP_HINSTANCE: i32 = -6;
const WS_VISIBLE: u32 = 0x1000_0000;

pub(crate) fn fail(error: u32) -> u32 {
    ptr::set_last_error(error);
    0
}

fn message_info(which: u64, a: u64) -> u64 {
    call_e(op::MESSAGE_INFO, &[which, a]).0
}

/// A number kept for window `h`: its bits in `mask` become `value`'s; the one
/// before, or the error.
pub(crate) fn note(h: u64, which: u64, mask: u32, value: u32) -> (u32, u32) {
    let (old, e) = call_e(op::RELATION, &[h, rel::NOTE, which, u64::from(mask), u64::from(value)]);
    (old as u32, e)
}

// ------------------------------------------------------------ window classes

/// The system controls, whose procedures tell at WM_NCCREATE that the window
/// is one of theirs, whatever class it has.
#[derive(Clone, Copy)]
pub(crate) enum Control {
    Button = 1,
    Static,
    Edit,
    ScrollBar,
    ListBox,
    ComboBox,
    ComboLBox,
    Dialog,
    MdiClient,
}

const NAMES: [&str; 9] =
    ["Button", "Static", "Edit", "ScrollBar", "ListBox", "ComboBox", "ComboLBox", "#32770", "MDIClient"];

/// Window `h` gets message `m` by the procedure of `control`.
pub(crate) fn told(h: u64, m: u32, control: Control) {
    const WM_NCCREATE: u32 = 0x81;
    // ComboLBox's procedure goes on in ListBox's: the first one counts.
    if m == WM_NCCREATE && note(h, note::CONTROL, 0, 0).0 == 0 {
        note(h, note::CONTROL, u32::MAX, control as u32);
    }
}

/// RealGetWindowClass: "the window type" (Learn), which is the system control
/// a window of a class made from one still is; any other window's is its class.
fn real_class(hwnd: u64, buf: u64, count: u32, ansi: bool) -> u32 {
    let (n, _) = note(hwnd, note::CONTROL, 0, 0);
    let Some(name) = (n as usize).checked_sub(1).and_then(|i| NAMES.get(i)) else {
        return crate::state::class_name(hwnd, buf, count.min(i32::MAX as u32) as i32, ansi) as u32;
    };
    if count == 0 {
        return 0;
    }
    let n = name.len().min(count as usize - 1);
    let units = name.bytes().take(n).chain([0]);
    for (i, c) in units.enumerate() {
        if ansi {
            GuestPtr::<u8>::new(buf).add(i).write(c);
        } else {
            GuestPtr::<u16>::new(buf).add(i).write(u16::from(c));
        }
    }
    n as u32
}

/// `UINT RealGetWindowClassW(HWND hwnd, LPWSTR ptszClassName, UINT
/// cchClassNameMax)`: the characters copied; 0 for a bad window.
#[unsafe(no_mangle)]
pub extern "system" fn RealGetWindowClassW(hwnd: SPtr, buf: Ptr, count: u32) -> u32 {
    real_class(wide_s(hwnd), wide(buf), count, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RealGetWindowClassA(hwnd: SPtr, buf: Ptr, count: u32) -> u32 {
    real_class(wide_s(hwnd), wide(buf), count, true)
}

/// `HWND RealChildWindowFromPoint(HWND hwndParent, POINT
/// ptParentClientCoords)`: the direct child at the point as
/// ChildWindowFromPoint finds it, but the one behind where a group box lets
/// the point through (Learn). Hidden children are left out (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RealChildWindowFromPoint(parent: SPtr, pt: u64) -> u64 {
    const BS_TYPEMASK: u32 = 0xF;
    const BS_GROUPBOX: u32 = 7;
    let parent = wide_s(parent);
    // The parent, NULL outside it, or an error.
    let first = focus::ChildWindowFromPointEx(narrow(parent), pt, 0);
    if first == 0 || first == parent {
        return first;
    }
    let mut at = nt_types::abi::Point { x: pt as u32 as i32, y: (pt >> 32) as u32 as i32 };
    geometry::ClientToScreen(narrow(parent), narrow(ptr::addr_of(&mut at)));
    let mut h = focus::GetTopWindow(narrow(parent));
    while h != 0 {
        let style = crate::style_of(h, GWL_STYLE);
        let r = caption::screen_rect(h);
        let inside = at.x >= r.l && at.x < r.r && at.y >= r.t && at.y < r.b;
        if inside && style & WS_VISIBLE != 0 {
            let group = style & BS_TYPEMASK == BS_GROUPBOX && note(h, note::CONTROL, 0, 0).0 == Control::Button as u32;
            if !group {
                return h;
            }
        }
        h = focus::GetWindow(narrow(h), 2);
    }
    parent
}

// ------------------------------------------------------------ words

/// The 16-bit window values behind negative indexes: GWW_HINSTANCE,
/// GWW_HWNDPARENT and GWW_ID.
fn word_index(index: i32) -> bool {
    index >= 0 || matches!(index, -6 | -8 | -12)
}

fn window_word(hwnd: u64, index: i32, set: bool, value: u16) -> u16 {
    if !word_index(index) {
        fail(if valid(hwnd) { ERROR_INVALID_INDEX } else { ERROR_INVALID_WINDOW_HANDLE });
        return 0;
    }
    let width = if index >= 0 { 2 } else { crate::ptr_width(index) };
    // A whole value takes the word in its low half (inferred).
    let value = if set && index < 0 {
        crate::long(hwnd, index, false, 0, width, false) & !0xFFFF | u64::from(value)
    } else {
        u64::from(value)
    };
    crate::long(hwnd, index, set, value, width, false) as u16
}

/// `WORD GetWindowWord(HWND hWnd, int nIndex)`: 16 bits of the extra window
/// memory at a byte offset, or the low word of the instance (-6), the parent
/// (-8) or the identifier (-12).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowWord(hwnd: SPtr, index: i32) -> u16 {
    window_word(wide_s(hwnd), index, false, 0)
}

/// `WORD SetWindowWord(HWND hWnd, int nIndex, WORD wNewWord)`: the value
/// before.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowWord(hwnd: SPtr, index: i32, value: u16) -> u16 {
    window_word(wide_s(hwnd), index, true, value)
}

/// `WORD GetClassWord(HWND hWnd, int nIndex)`: 16 bits of the class's extra
/// memory, or its atom for GCW_ATOM (-32), the only other index (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetClassWord(hwnd: SPtr, index: i32) -> u16 {
    const GCW_ATOM: i32 = -32;
    let hwnd = wide_s(hwnd);
    if index < 0 && index != GCW_ATOM {
        return fail(if valid(hwnd) { ERROR_INVALID_INDEX } else { ERROR_INVALID_WINDOW_HANDLE }) as u16;
    }
    let width = if index < 0 { crate::ptr_width(index) } else { 2 };
    crate::class_long(hwnd, index, width, false) as u16
}

/// `WORD SetClassWord(HWND hWnd, int nIndex, WORD wNewWord)`: the value
/// before; the extra memory only (Learn: use GetClassWord for the atom).
#[unsafe(no_mangle)]
pub extern "system" fn SetClassWord(hwnd: SPtr, index: i32, value: u16) -> u16 {
    let hwnd = wide_s(hwnd);
    if index < 0 {
        return fail(if valid(hwnd) { ERROR_INVALID_INDEX } else { ERROR_INVALID_WINDOW_HANDLE }) as u16;
    }
    crate::state::set_class_long(hwnd, index, u64::from(value), 2, false) as u16
}

// ------------------------------------------------------------ text and names

/// `int InternalGetWindowText(HWND hWnd, LPWSTR pString, int cchMaxCount)`:
/// the text minwine keeps for the window, of any process, with no message;
/// cut to the buffer. 0 without one.
#[unsafe(no_mangle)]
pub extern "system" fn InternalGetWindowText(hwnd: SPtr, buf: Ptr, count: i32) -> i32 {
    let (hwnd, buf) = (wide_s(hwnd), wide(buf));
    if count <= 0 || buf == 0 {
        return fail(ERROR_INVALID_PARAMETER) as i32;
    }
    ptr::write_u16(buf, 0);
    if !valid(hwnd) || hwnd == geometry::GetDesktopWindow() {
        return 0;
    }
    call(op::TEXT, &[hwnd, op::text::GET, buf, count as u64]) as i32
}

/// `UINT GetWindowModuleFileNameW(HWND hwnd, LPWSTR pszFileName, UINT
/// cchFileNameMax)`: the path of the module the window's instance is, the
/// characters copied. Another process's window has none here: 0 with
/// ERROR_ACCESS_DENIED (inferred; the instance is an address there).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowModuleFileNameW(hwnd: SPtr, buf: Ptr, count: u32) -> u32 {
    let h = wide_s(hwnd);
    if !valid(h) {
        return 0;
    }
    if foreign(h) {
        return fail(ERROR_ACCESS_DENIED);
    }
    let instance = crate::long(h, GWLP_HINSTANCE, false, 0, crate::ptr_width(GWLP_HINSTANCE), false);
    k::GetModuleFileNameW(instance, wide(buf), count)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowModuleFileNameA(hwnd: SPtr, buf: Ptr, count: u32) -> u32 {
    const LONGEST: u32 = 32768;
    let Some(w) = proc::buf(2 * u64::from(LONGEST)) else { return 0 };
    if GetWindowModuleFileNameW(hwnd, narrow(w.addr()), LONGEST) == 0 || count == 0 {
        return 0;
    }
    let Some(a) = proc::w_to_a(w.addr()) else { return 0 };
    let n = (ptr::strlen(a.addr()) as u64).min(u64::from(count) - 1);
    ptr::copy(wide(buf), a.addr(), n);
    GuestPtr::<u8>::new(wide(buf)).add(n as usize).write(0);
    n as u32
}

// ------------------------------------------------------------ input state

/// `BOOL GetGUIThreadInfo(DWORD idThread, PGUITHREADINFO pgui)`: the windows
/// a thread's input state names and its caret, whose rectangle is in the
/// caret window's client; thread 0 is the foreground's. A wrong cbSize, a
/// thread without a message queue and another process's thread, whose state
/// minwine does not see, are ERROR_INVALID_PARAMETER.
#[unsafe(no_mangle)]
pub extern "system" fn GetGUIThreadInfo(thread: u32, info: Ptr) -> u32 {
    let info = GuestPtr::<GuiThreadInfo>::new(wide(info));
    if info.is_null() || field!(info, GuiThreadInfo.cb_size).read() != size_of::<GuiThreadInfo>() as u32 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut t = ThreadInput::default();
    if call(op::FOCUS, &[f::THREAD_INPUT, u64::from(thread), ptr::addr_of(&mut t)]) == 0 {
        return 0;
    }
    let answer = GuiThreadInfo {
        cb_size: size_of::<GuiThreadInfo>() as u32,
        flags: t.flags as u32,
        active: narrow(t.active),
        focus: narrow(t.focus),
        capture: narrow(t.capture),
        menu_owner: narrow(t.menu_owner),
        move_size: narrow(t.move_size),
        caret: narrow(t.caret),
        caret_rect: t.caret_rect,
    };
    let mut b = [0u8; GuiThreadInfo::SIZE];
    answer.write_to(&mut b);
    ptr::write_bytes(GuestPtr::new(info.addr()), &b);
    1
}

/// `BOOL IsGUIThread(BOOL bConvert)`: whether the thread has a message queue;
/// with `bConvert` it gets one.
#[unsafe(no_mangle)]
pub extern "system" fn IsGUIThread(convert: u32) -> u32 {
    message_info(4, u64::from(convert != 0)) as u32
}

/// `BOOL IsHungAppWindow(HWND hwnd)`: the window's thread neither waits for
/// input nor starts nor looked for messages for five seconds (Learn). A
/// window of another process, whose threads minwine does not see, never
/// hangs.
#[unsafe(no_mangle)]
pub extern "system" fn IsHungAppWindow(hwnd: SPtr) -> u32 {
    let h = wide_s(hwnd);
    if IsWindow(hwnd) == 0 || foreign(h) {
        return 0;
    }
    let thread = call_e(op::QUERY, &[h, op::query::THREAD]).0;
    message_info(5, thread) as u32
}

/// `BOOL GetCurrentInputMessageSource(INPUT_MESSAGE_SOURCE *)`: the device
/// type and the origin of the message the thread works on; both 0 while it
/// answers a SendMessage (Learn) and for a message that is no input.
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentInputMessageSource(source: Ptr) -> u32 {
    let source = wide(source);
    if source == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let v = message_info(6, 0);
    GuestPtr::<[u32; 2]>::new(source).write([v as u32, (v >> 32) as u32]);
    1
}

/// `LONG GetUnpredictedMessagePos(void)`: GetMessagePos before touch
/// prediction, which minwine has none of.
#[unsafe(no_mangle)]
pub extern "system" fn GetUnpredictedMessagePos() -> u32 {
    crate::GetMessagePos()
}

/// `HWND GetSendMessageReceiver(HANDLE ThreadId)` (phnt): the window whose
/// answer the thread waits for in SendMessage, or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetSendMessageReceiver(thread: SPtr) -> u64 {
    message_info(7, wide_s(thread))
}

/// `LOGICAL IsThreadMessageQueueAttached(ULONG ThreadId)` (phnt): does the
/// thread share its input state with the caller; for 0, the caller with
/// anyone.
#[unsafe(no_mangle)]
pub extern "system" fn IsThreadMessageQueueAttached(thread: u32) -> u32 {
    call_e(op::FOCUS, &[f::ATTACHED, u64::from(thread)]).0 as u32
}

// ------------------------------------------------------------ one window

/// `BOOL GetTitleBarInfo(HWND hwnd, PTITLEBARINFO pti)`: the bar on the
/// screen without the window menu's icon (Learn), and the state of it and of
/// its minimize, maximize, help and close buttons. The bar says that it can
/// have the focus, with or without a caption; a button the style has not is
/// invisible, one that is grayed unavailable (inferred). A window's buttons
/// are never said to be pressed.
#[unsafe(no_mangle)]
pub extern "system" fn GetTitleBarInfo(hwnd: SPtr, info: Ptr) -> u32 {
    const UNAVAILABLE: u32 = 0x1;
    const INVISIBLE: u32 = 0x8000;
    const FOCUSABLE: u32 = 0x10_0000;
    const WS_EX_CONTEXTHELP: u32 = 0x400;
    let h = wide_s(hwnd);
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    let info = GuestPtr::<TitleBarInfo>::new(wide(info));
    if info.is_null() || field!(info, TitleBarInfo.cb_size).read() != size_of::<TitleBarInfo>() as u32 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (st, ex) = caption::style(h);
    let mut r = Rect::default();
    let mut states = [FOCUSABLE, 0, INVISIBLE, INVISIBLE, INVISIBLE, INVISIBLE];
    if bar::has_caption(st) {
        let b = caption::bar_of(h, st, ex);
        let left = bar::icon(b, st, ex).map_or(b[0], |i| i[2]);
        let w = caption::screen_rect(h);
        r = Rect { left: w.l + left, top: w.t + b[1], right: w.l + b[2], bottom: w.t + b[3] };
        for (code, _) in bar::buttons(b, st, ex) {
            let i = match code {
                bar::ht::MINBUTTON => 2,
                bar::ht::MAXBUTTON => 3,
                _ => 5,
            };
            states[i] = if bar::enabled(code, st) { 0 } else { UNAVAILABLE };
        }
        // The help button takes the place of the sizing buttons.
        if ex & WS_EX_CONTEXTHELP != 0 && states[2] == INVISIBLE && states[5] != INVISIBLE {
            states[4] = 0;
        }
    } else {
        states[0] |= INVISIBLE;
    }
    let mut b = [0u8; TitleBarInfo::SIZE];
    TitleBarInfo { cb_size: size_of::<TitleBarInfo>() as u32, title_bar: r, states }.write_to(&mut b);
    ptr::write_bytes(GuestPtr::new(info.addr()), &b);
    1
}

/// `BOOL AnyPopup(void)`: is an owned, visible top-level window on the
/// screen, of any program (Learn)?
#[unsafe(no_mangle)]
pub extern "system" fn AnyPopup() -> u32 {
    let Some((_block, list)) = focus::top_level() else { return 0 };
    let popup =
        |h: u64| crate::state::IsWindowVisible(narrow(h)) != 0 && call_e(op::RELATION, &[h, rel::GET_WINDOW, 4]).0 != 0;
    u32::from(list.iter().any(popup))
}

/// `BOOL IsWindowArranged(HWND hwnd)`: a window the user snapped. The
/// compositor does not tell programs that it did, so none is.
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowArranged(hwnd: SPtr) -> u32 {
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    0
}

/// `HWND GetTopLevelWindow(HWND)` (phnt): the top-level window that `hwnd`
/// is in or is, or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetTopLevelWindow(hwnd: SPtr) -> u64 {
    const GA_ROOT: u32 = 2;
    focus::GetAncestor(hwnd, GA_ROOT)
}

/// `LOGICAL IsTopLevelWindow(HWND)` (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn IsTopLevelWindow(hwnd: SPtr) -> u32 {
    let root = GetTopLevelWindow(hwnd);
    u32::from(root != 0 && root == wide_s(hwnd) && root != geometry::GetDesktopWindow())
}

/// `BOOL IsWindowInDestroy(HWND)` (phnt): 0x80 once DestroyWindow works on
/// the window, not TRUE.
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowInDestroy(hwnd: SPtr) -> u32 {
    const DESTROYING: u32 = 0x80;
    if call(op::RELATION, &[wide_s(hwnd), rel::DESTROYING]) != 0 { DESTROYING } else { 0 }
}

/// `BOOL IsServerSideWindow(HWND)` (phnt): a window whose procedure runs in
/// the system. All of minwine's run in their program, so 0.
#[unsafe(no_mangle)]
pub extern "system" fn IsServerSideWindow(hwnd: SPtr) -> u32 {
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    0
}

/// `int GetWindowRgnEx(HWND, HRGN, LONG Flags)` (phnt): GetWindowRgn; what
/// the flags ask for is not known.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowRgnEx(hwnd: SPtr, hrgn: SPtr, _flags: i32) -> i32 {
    crate::shape::GetWindowRgn(hwnd, hrgn)
}

/// `int SetWindowRgnEx(HWND, HRGN, CHAR Redraw)` (phnt): SetWindowRgn, the
/// region the system's afterwards.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowRgnEx(hwnd: SPtr, hrgn: SPtr, redraw: u8) -> i32 {
    crate::shape::SetWindowRgn(hwnd, hrgn, u32::from(redraw != 0))
}

/// `BOOL OpenIcon(HWND hWnd)`: a minimized window gets its size and place
/// back and is activated, after its WM_QUERYOPEN (Learn); any other is left
/// as it is (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenIcon(hwnd: SPtr) -> u32 {
    const SW_SHOWNORMAL: i32 = 1;
    if IsWindow(hwnd) == 0 {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    if geometry::IsIconic(hwnd) != 0 {
        crate::ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    1
}

/// `void SwitchToThisWindow(HWND hwnd, BOOL fUnknown)`: the window comes to
/// the foreground; TRUE says that ALT+TAB asks for it, which opens a
/// minimized one too (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToThisWindow(hwnd: SPtr, alt_tab: u32) {
    if alt_tab != 0 && geometry::IsIconic(hwnd) != 0 {
        OpenIcon(hwnd);
    }
    focus::SetForegroundWindow(hwnd);
}

/// `ULONG_PTR CreateWindowIndirect(PVOID CreateStruct)` (phnt): the window of
/// a CREATESTRUCTW (inferred: phnt calls it an internal structure).
#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowIndirect(cs: Ptr) -> u64 {
    let cs = GuestPtr::<CreateStructW>::new(wide(cs));
    if cs.is_null() {
        return u64::from(fail(ERROR_INVALID_PARAMETER));
    }
    crate::CreateWindowExW(
        field!(cs, CreateStructW.ex_style).read(),
        field!(cs, CreateStructW.class).read(),
        field!(cs, CreateStructW.name).read(),
        field!(cs, CreateStructW.style).read() as u32,
        field!(cs, CreateStructW.x).read(),
        field!(cs, CreateStructW.y).read(),
        field!(cs, CreateStructW.cx).read(),
        field!(cs, CreateStructW.cy).read(),
        field!(cs, CreateStructW.hwnd_parent).read(),
        wide(field!(cs, CreateStructW.menu).read()) as SPtr,
        field!(cs, CreateStructW.instance).read(),
        field!(cs, CreateStructW.create_params).read(),
    )
}

/// `BOOL EndTask(HWND hWnd, BOOL fShutDown, BOOL fForce)`: WM_CLOSE; TRUE
/// when the window is gone. With `fForce` a window that stays is destroyed
/// (Learn): the caller's own by DestroyWindow, another process's with its
/// process (inferred). `fShutDown` is ignored: Learn has it be FALSE.
#[unsafe(no_mangle)]
pub extern "system" fn EndTask(hwnd: SPtr, _shutdown: u32, force: u32) -> u32 {
    const WM_CLOSE: u32 = 0x10;
    const SMTO_ABORTIFHUNG: u32 = 2;
    /// How long the window may take over WM_CLOSE (inferred).
    const PATIENCE: u32 = 5000;
    const PROCESS_TERMINATE: u32 = 1;
    let h = wide_s(hwnd);
    if IsWindow(hwnd) == 0 || h == geometry::GetDesktopWindow() {
        return fail(ERROR_INVALID_WINDOW_HANDLE);
    }
    let mut result = 0u64;
    let at = narrow(ptr::addr_of(&mut result));
    crate::SendMessageTimeoutW(hwnd, WM_CLOSE, 0, 0, SMTO_ABORTIFHUNG, PATIENCE, at);
    if IsWindow(hwnd) == 0 {
        return 1;
    }
    if force == 0 {
        return 0;
    }
    if !foreign(h) {
        return crate::DestroyWindow(hwnd);
    }
    let pid = call_e(op::QUERY, &[h, op::query::PROCESS]).0 as u32;
    let process = k::OpenProcess(PROCESS_TERMINATE, 0, pid);
    if process == 0 {
        return 0;
    }
    let done = k::TerminateProcess(process, 1);
    k::CloseHandle(process);
    done
}

/// GetAltTabInfo: about an ALT+TAB window, of which there is none: the
/// compositor's switcher is not a window of Windows programs.
fn alt_tab(hwnd: SPtr) -> u32 {
    fail(if hwnd != 0 && IsWindow(hwnd) == 0 { ERROR_INVALID_WINDOW_HANDLE } else { ERROR_INVALID_PARAMETER })
}

/// `BOOL GetAltTabInfoW(HWND, int iItem, PALTTABINFO, LPWSTR, UINT)`: fails,
/// as Learn has it for a window that is not the ALT+TAB one.
#[unsafe(no_mangle)]
pub extern "system" fn GetAltTabInfoW(hwnd: SPtr, _item: i32, _info: Ptr, _text: Ptr, _count: u32) -> u32 {
    alt_tab(hwnd)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAltTabInfoA(hwnd: SPtr, _item: i32, _info: Ptr, _text: Ptr, _count: u32) -> u32 {
    alt_tab(hwnd)
}
