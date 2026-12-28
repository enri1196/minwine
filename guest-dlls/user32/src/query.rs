//! What a program asks about windows, threads and their input state, and the
//! small calls that act on one window (D1314): GetGUIThreadInfo,
//! GetTitleBarInfo, RealGetWindowClass, IsHungAppWindow, OpenIcon, EndTask and
//! the rest. The rules are Learn's; for functions Learn does not have, phnt's
//! declarations, and what neither says is marked as inferred. An export
//! without A or W is the A one (inferred), an alias in `exports.def`.

use controls::caption as bar;
use guest_common::field;
use nt_types::abi::{GuiThreadInfo, Point, Rect, TitleBarInfo};
use nt_types::narrow;
use nt_types::window::{self as op, ThreadInput, focus as f, note as about, relation as rel};

use crate::bridge::{Answer, Slot, Win32, ask, fail};
use crate::handle::{HModule, HRgn, Handle, Hwnd, PointArg};
use crate::imports as k;
use crate::longs::{ptr_width, window_long};
use crate::message::{Charset, LParam, LResult, Message, WParam, wm};
use crate::ptr::{GuestPtr, GuestSlice};
use crate::send::{How, send};
use crate::strings::{Text, Unit, Wide};
use crate::window::{Relatives, Window, ws};
use crate::{caption, class, focus, geometry};

/// `op::MESSAGE_INFO`'s questions of this file.
mod info {
    /// `[convert]`: IsGUIThread.
    pub(super) const IS_GUI: u32 = 4;
    /// `[thread]`: does it hang?
    pub(super) const HUNG: u32 = 5;
    /// The device and the origin of the message the thread works on.
    pub(super) const SOURCE: u32 = 6;
    /// `[thread]`: the window whose answer it waits for.
    pub(super) const RECEIVER: u32 = 7;
}

fn message_info<T: Answer>(which: u32, of: impl Slot) -> T {
    ask(op::MESSAGE_INFO, (which, of)).quiet()
}

/// A number kept for window `hwnd`: its bits in `mask` become `value`'s; the one
/// before, or the error.
pub(crate) fn note(hwnd: Hwnd, which: u64, mask: u32, value: u32) -> Result<u32, Win32> {
    ask(op::RELATION, (hwnd, rel::NOTE, which, mask, value)).ok()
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

/// The number of the system control that the window is, 0 for none.
fn control_of(hwnd: Hwnd) -> u32 {
    note(hwnd, about::CONTROL, 0, 0).unwrap_or(0)
}

/// Window `hwnd` gets message `m` by the procedure of `control`.
pub(crate) fn told(hwnd: Hwnd, m: u32, control: Control) {
    // ComboLBox's procedure goes on in ListBox's: the first one counts.
    if m == wm::NCCREATE && control_of(hwnd) == 0 {
        let _ = note(hwnd, about::CONTROL, u32::MAX, control as u32);
    }
}

/// RealGetWindowClass: "the window type" (Learn), which is the system control
/// a window of a class made from one still is; any other window's is its class,
/// which `class` gives.
fn real_class<U: Unit>(hwnd: Hwnd, to: GuestSlice<U>, class: impl FnOnce(i32) -> i32) -> u32 {
    let Some(name) = (control_of(hwnd) as usize).checked_sub(1).and_then(|i| NAMES.get(i)) else {
        return class(to.len().min(i32::MAX as usize) as i32) as u32;
    };
    if to.is_empty() {
        return 0;
    }
    let n = name.len().min(to.len() - 1);
    for (i, c) in name.bytes().take(n).chain([0]).enumerate() {
        to.set(i, U::from(c));
    }
    n as u32
}

/// `UINT RealGetWindowClassW(HWND hwnd, LPWSTR ptszClassName, UINT
/// cchClassNameMax)`: the characters copied; 0 for a bad window.
#[unsafe(no_mangle)]
pub extern "system" fn RealGetWindowClassW(hwnd: Hwnd, buf: GuestPtr<u16>, count: u32) -> u32 {
    real_class(hwnd, GuestSlice::new(buf, count as usize), |n| class::class_name_w(hwnd, buf, n))
}

#[unsafe(no_mangle)]
pub extern "system" fn RealGetWindowClassA(hwnd: Hwnd, buf: GuestPtr<u8>, count: u32) -> u32 {
    real_class(hwnd, GuestSlice::new(buf, count as usize), |n| class::class_name_a(hwnd, buf, n))
}

/// `HWND RealChildWindowFromPoint(HWND hwndParent, POINT
/// ptParentClientCoords)`: the direct child at the point as
/// ChildWindowFromPoint finds it, but the one behind where a group box lets
/// the point through (Learn). Hidden children are left out (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn RealChildWindowFromPoint(parent: Hwnd, pt: PointArg) -> Hwnd {
    const BS_TYPEMASK: u32 = 0xF;
    const BS_GROUPBOX: u32 = 7;
    // The parent, NULL outside it, or an error.
    let first = Hwnd::from_wide(focus::ChildWindowFromPointEx(parent.raw(), pt.raw(), 0));
    if first.is_null() || first == parent {
        return first;
    }
    let mut at: Point = pt.point();
    geometry::ClientToScreen(parent.raw(), GuestPtr::of(&mut at).arg());
    let behind = |h: Hwnd| {
        let (style, r) = (h.style(), caption::screen_rect(h.wide()));
        let inside = at.x >= r.l && at.x < r.r && at.y >= r.t && at.y < r.b;
        let group = style & BS_TYPEMASK == BS_GROUPBOX && control_of(h) == Control::Button as u32;
        inside && style & ws::VISIBLE != 0 && !group
    };
    parent.relatives(Relatives::Children).into_iter().flatten().find(|h| behind(*h)).unwrap_or(parent)
}

// ------------------------------------------------------------ names

/// `UINT GetWindowModuleFileNameW(HWND hwnd, LPWSTR pszFileName, UINT
/// cchFileNameMax)`: the path of the module the window's instance is, the
/// characters copied. Another process's window has none here: 0 with
/// ERROR_ACCESS_DENIED (inferred; the instance is an address there). The desktop window's
/// is none of this process's (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowModuleFileNameW(hwnd: Hwnd, buf: GuestPtr<u16>, count: u32) -> u32 {
    const MOD_NOT_FOUND: Win32 = Win32(126);
    const GWLP_HINSTANCE: i32 = -6;
    if hwnd.is_desktop() {
        return fail(MOD_NOT_FOUND);
    }
    if !hwnd.is_valid() {
        return 0;
    }
    if hwnd.is_foreign() {
        return fail(Win32::ACCESS_DENIED);
    }
    let instance = window_long(hwnd, GWLP_HINSTANCE, ptr_width(GWLP_HINSTANCE), Charset::Unicode);
    k::GetModuleFileNameW(HModule::from_wide(instance.wide()), buf, count)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowModuleFileNameA(hwnd: Hwnd, buf: GuestPtr<u8>, count: u32) -> u32 {
    const LONGEST: u32 = 32768;
    let Some(mut path) = Wide::room(LONGEST as usize - 1) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    if GetWindowModuleFileNameW(hwnd, path.ptr(), LONGEST) == 0 || count == 0 {
        return 0;
    }
    path.cut();
    let Some(path) = Text::<u8>::converted(path.all()) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    path.give(GuestSlice::new(buf, count as usize)) as u32
}

// ------------------------------------------------------------ input state

/// `BOOL GetGUIThreadInfo(DWORD idThread, PGUITHREADINFO pgui)`: the windows
/// a thread's input state names and its caret, whose rectangle is in the
/// caret window's client; thread 0 is the foreground's. A wrong cbSize, a
/// thread without a message queue and another process's thread, whose state
/// minwine does not see, are ERROR_INVALID_PARAMETER.
#[unsafe(no_mangle)]
pub extern "system" fn GetGUIThreadInfo(thread: u32, info: GuestPtr<GuiThreadInfo>) -> u32 {
    const SIZE: u32 = size_of::<GuiThreadInfo>() as u32;
    if info.is_null() || field!(info, GuiThreadInfo.cb_size).read() != SIZE {
        return fail(Win32::INVALID_PARAMETER);
    }
    let mut t = ThreadInput::default();
    if !ask(op::FOCUS, (f::THREAD_INPUT, thread, GuestPtr::of(&mut t))).told::<bool>() {
        return 0;
    }
    info.write(GuiThreadInfo {
        cb_size: SIZE,
        flags: t.flags as u32,
        active: narrow(t.active),
        focus: narrow(t.focus),
        capture: narrow(t.capture),
        menu_owner: narrow(t.menu_owner),
        move_size: narrow(t.move_size),
        caret: narrow(t.caret),
        caret_rect: t.caret_rect,
    });
    1
}

/// `BOOL IsGUIThread(BOOL bConvert)`: whether the thread has a message queue;
/// with `bConvert` it gets one.
#[unsafe(no_mangle)]
pub extern "system" fn IsGUIThread(convert: u32) -> u32 {
    message_info(info::IS_GUI, convert != 0)
}

/// `BOOL IsHungAppWindow(HWND hwnd)`: the window's thread neither waits for
/// input nor starts nor looked for messages for five seconds (Learn). A
/// window of another process, whose threads minwine does not see, never
/// hangs.
#[unsafe(no_mangle)]
pub extern "system" fn IsHungAppWindow(hwnd: Hwnd) -> u32 {
    if !hwnd.is_valid() || hwnd.is_foreign() {
        return 0;
    }
    message_info(info::HUNG, hwnd.thread())
}

/// `INPUT_MESSAGE_SOURCE`: the device type and the origin.
type InputSource = [u32; 2];

/// `BOOL GetCurrentInputMessageSource(INPUT_MESSAGE_SOURCE *)`: the device
/// type and the origin of the message the thread works on; both 0 while it
/// answers a SendMessage (Learn) and for a message that is no input.
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentInputMessageSource(source: GuestPtr<InputSource>) -> u32 {
    if source.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let both: u64 = message_info(info::SOURCE, 0u32);
    source.write([both as u32, (both >> 32) as u32]);
    1
}

/// `LONG GetUnpredictedMessagePos(void)`: GetMessagePos before touch
/// prediction, which minwine has none of.
#[unsafe(no_mangle)]
pub extern "system" fn GetUnpredictedMessagePos() -> u32 {
    crate::queue::GetMessagePos()
}

/// `HWND GetSendMessageReceiver(HANDLE ThreadId)` (phnt): the window whose
/// answer the thread waits for in SendMessage, or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetSendMessageReceiver(thread: Handle) -> Hwnd {
    message_info(info::RECEIVER, thread)
}

/// `LOGICAL IsThreadMessageQueueAttached(ULONG ThreadId)` (phnt): does the
/// thread share its input state with the caller; for 0, the caller with
/// anyone.
#[unsafe(no_mangle)]
pub extern "system" fn IsThreadMessageQueueAttached(thread: u32) -> u32 {
    ask(op::FOCUS, (f::ATTACHED, thread)).quiet()
}

// ------------------------------------------------------------ one window

/// `BOOL GetTitleBarInfo(HWND hwnd, PTITLEBARINFO pti)`: the bar on the
/// screen without the window menu's icon (Learn), and the state of it and of
/// its minimize, maximize, help and close buttons. The bar says that it can
/// have the focus, with or without a caption; a button the style has not is
/// invisible, one that is grayed unavailable (inferred). A window's buttons
/// are never said to be pressed.
#[unsafe(no_mangle)]
pub extern "system" fn GetTitleBarInfo(hwnd: Hwnd, info: GuestPtr<TitleBarInfo>) -> u32 {
    const SIZE: u32 = size_of::<TitleBarInfo>() as u32;
    const UNAVAILABLE: u32 = 0x1;
    const INVISIBLE: u32 = 0x8000;
    const FOCUSABLE: u32 = 0x10_0000;
    const WS_EX_CONTEXTHELP: u32 = 0x400;
    if !hwnd.is_valid() {
        return 0;
    }
    if info.is_null() || field!(info, TitleBarInfo.cb_size).read() != SIZE {
        return fail(Win32::INVALID_PARAMETER);
    }
    let (st, ex) = (hwnd.style(), hwnd.ex_style());
    let mut title_bar = Rect::default();
    let mut states = [FOCUSABLE, 0, INVISIBLE, INVISIBLE, INVISIBLE, INVISIBLE];
    if bar::has_caption(st) {
        let b = caption::bar_of(hwnd.wide(), st, ex);
        let left = bar::icon(b, st, ex).map_or(b[0], |i| i[2]);
        let w = caption::screen_rect(hwnd.wide());
        title_bar = Rect { left: w.l + left, top: w.t + b[1], right: w.l + b[2], bottom: w.t + b[3] };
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
    info.write(TitleBarInfo { cb_size: SIZE, title_bar, states });
    1
}

/// `BOOL AnyPopup(void)`: is an owned, visible top-level window on the
/// screen, of any program (Learn)?
#[unsafe(no_mangle)]
pub extern "system" fn AnyPopup() -> u32 {
    const GW_OWNER: u32 = 4;
    let Some((_block, list)) = focus::top_level() else { return 0 };
    let popup = |h: Hwnd| {
        let owner: Hwnd = ask(op::RELATION, (h, rel::GET_WINDOW, GW_OWNER)).quiet();
        h.is_visible() && !owner.is_null()
    };
    u32::from(list.iter().any(|h| popup(Hwnd::from_wide(h))))
}

/// `BOOL IsWindowArranged(HWND hwnd)`: a window the user snapped. The
/// compositor does not tell programs that it did, so none is.
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowArranged(hwnd: Hwnd) -> u32 {
    let _ = hwnd.is_valid();
    0
}

/// `HWND GetTopLevelWindow(HWND)` (phnt): the top-level window that `hwnd`
/// is in or is, or NULL.
#[unsafe(no_mangle)]
pub extern "system" fn GetTopLevelWindow(hwnd: Hwnd) -> Hwnd {
    const GA_ROOT: u32 = 2;
    Hwnd::from_wide(focus::GetAncestor(hwnd.raw(), GA_ROOT))
}

/// `LOGICAL IsTopLevelWindow(HWND)` (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn IsTopLevelWindow(hwnd: Hwnd) -> u32 {
    let root = GetTopLevelWindow(hwnd);
    u32::from(!root.is_null() && root == hwnd && !root.is_desktop())
}

/// `BOOL IsWindowInDestroy(HWND)` (phnt): 0x80 once DestroyWindow works on
/// the window, not TRUE.
#[unsafe(no_mangle)]
pub extern "system" fn IsWindowInDestroy(hwnd: Hwnd) -> u32 {
    const DESTROYING: u32 = 0x80;
    if ask(op::RELATION, (hwnd, rel::DESTROYING)).told() { DESTROYING } else { 0 }
}

/// `BOOL IsServerSideWindow(HWND)` (phnt): a window whose procedure runs in
/// the system. All of minwine's run in their program, so 0.
#[unsafe(no_mangle)]
pub extern "system" fn IsServerSideWindow(hwnd: Hwnd) -> u32 {
    let _ = hwnd.is_valid();
    0
}

/// `int GetWindowRgnEx(HWND, HRGN, LONG Flags)` (phnt): GetWindowRgn; what
/// the flags ask for is not known.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowRgnEx(hwnd: Hwnd, region: HRgn, _flags: i32) -> i32 {
    crate::shape::GetWindowRgn(hwnd.raw(), region.raw())
}

/// `int SetWindowRgnEx(HWND, HRGN, CHAR Redraw)` (phnt): SetWindowRgn, the
/// region the system's afterwards.
#[unsafe(no_mangle)]
pub extern "system" fn SetWindowRgnEx(hwnd: Hwnd, region: HRgn, redraw: u8) -> i32 {
    crate::shape::SetWindowRgn(hwnd.raw(), region.raw(), u32::from(redraw != 0))
}

/// `BOOL OpenIcon(HWND hWnd)`: a minimized window gets its size and place
/// back and is activated, after its WM_QUERYOPEN (Learn); any other is left
/// as it is (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn OpenIcon(hwnd: Hwnd) -> u32 {
    if !hwnd.is_valid() {
        return 0;
    }
    if geometry::IsIconic(hwnd.raw()) != 0 {
        crate::default::ShowWindow(hwnd, crate::default::sw::SHOWNORMAL);
    }
    1
}

/// `void SwitchToThisWindow(HWND hwnd, BOOL fUnknown)`: the window comes to
/// the foreground; TRUE says that ALT+TAB asks for it, which opens a
/// minimized one too (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToThisWindow(hwnd: Hwnd, alt_tab: u32) {
    if alt_tab != 0 && geometry::IsIconic(hwnd.raw()) != 0 {
        OpenIcon(hwnd);
    }
    focus::SetForegroundWindow(hwnd.raw());
}

/// A process this DLL opened.
struct Process(Handle);

impl Drop for Process {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

/// `BOOL EndTask(HWND hWnd, BOOL fShutDown, BOOL fForce)`: WM_CLOSE; TRUE
/// when the window is gone. With `fForce` a window that stays is destroyed
/// (Learn): the caller's own by DestroyWindow, another process's with its
/// process (inferred). `fShutDown` is ignored: Learn has it be FALSE. No window is
/// ERROR_INVALID_HANDLE (native run D36).
#[unsafe(no_mangle)]
pub extern "system" fn EndTask(hwnd: Hwnd, _shutdown: u32, force: u32) -> u32 {
    /// SMTO_ABORTIFHUNG, and how long the window may take over WM_CLOSE (inferred).
    const PATIENTLY: How = How::Timeout { flags: 2, ms: 5000 };
    const PROCESS_TERMINATE: u32 = 1;
    if hwnd.is_desktop() || !hwnd.exists() {
        return fail(Win32::INVALID_HANDLE);
    }
    // Before it can be another's.
    let owner = hwnd.process();
    let _: Option<LResult> =
        send(Message::new(hwnd, wm::CLOSE, WParam::ZERO, LParam::ZERO), PATIENTLY, Charset::Unicode);
    if !hwnd.exists() {
        return 1;
    }
    if force == 0 {
        return 0;
    }
    if owner == k::GetCurrentProcessId() {
        return crate::create::DestroyWindow(hwnd);
    }
    let process = Process(k::OpenProcess(PROCESS_TERMINATE, 0, owner));
    if process.0.is_null() {
        return 0;
    }
    k::TerminateProcess(process.0, 1)
}

/// `ALTTABINFO`, which nobody fills in.
type AltTabInfo = u8;

/// GetAltTabInfo: about an ALT+TAB window, of which there is none: the
/// compositor's switcher is not a window of Windows programs.
fn alt_tab(hwnd: Hwnd) -> u32 {
    if hwnd.is_null() || hwnd.is_valid() { fail(Win32::INVALID_PARAMETER) } else { 0 }
}

/// `BOOL GetAltTabInfoW(HWND, int iItem, PALTTABINFO, LPWSTR, UINT)`: fails,
/// as Learn has it for a window that is not the ALT+TAB one.
#[unsafe(no_mangle)]
pub extern "system" fn GetAltTabInfoW(
    hwnd: Hwnd,
    _item: i32,
    _info: GuestPtr<AltTabInfo>,
    _text: GuestPtr<u16>,
    _count: u32,
) -> u32 {
    alt_tab(hwnd)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetAltTabInfoA(
    hwnd: Hwnd,
    _item: i32,
    _info: GuestPtr<AltTabInfo>,
    _text: GuestPtr<u8>,
    _count: u32,
) -> u32 {
    alt_tab(hwnd)
}
