//! Making and destroying windows: the messages, hooks and events of both in Windows'
//! order (D235, D366; M9 Tasks 23, 25, 26 and 46).
//!
//! A window procedure or a hook may destroy the window, its parent or its children at any
//! message here, so every step asks for the window anew (native runs D35 and D36).

use nt_types::abi::{CbtCreateWnd, CreateStructW, MinMaxInfo, Rect, WndClassExW};
use nt_types::window::{self as op, CreateGeometry, MoveSize, class as sel, focus as plan, pos};
use nt_types::winevent as we;

use crate::bridge::{Win32, ask, error, fail, set_last, unnoticed};
use crate::handle::{HMenu, HModule, Hwnd};
use crate::hooks;
use crate::list::List;
use crate::message::{LParam, LResult, Message, WParam, wm};
use crate::ptr::{GuestPtr, Monitor};
use crate::send::{kernel_send, notify};
use crate::strings::{Name, Unit};
use crate::window::{Relatives, Window, ws, ws_ex};
use crate::{clipboard, focus, geometry, mdi, menu, pointer, settings, winevents};

/// The steps of a creation the host does (`op::CREATE_GEOMETRY`).
mod step {
    /// The rectangle, from the CREATESTRUCT and a MINMAXINFO.
    pub(super) const PLACE: u32 = 0;
    /// The client, from WM_NCCALCSIZE's answer.
    pub(super) const CLIENT: u32 = 1;
    /// What WM_SIZE and WM_MOVE tell.
    pub(super) const TELL: u32 = 2;
    /// The place that WH_CBT's hook chose.
    pub(super) const HOOKED: u32 = 3;
}

/// How `op::CREATE_DONE` ends a creation.
const MADE: bool = true;
const REFUSED: bool = false;

/// WH_CBT's HCBT_CREATEWND before any message (M9 Task 46, D442): false for a veto. The
/// hook may move or size the window through the CREATESTRUCT, or place it with
/// hwndInsertAfter. Nothing else it writes there counts: WM_NCCREATE and WM_CREATE show
/// the caller's name, styles and parameter (native run 51442191743, D1093).
fn shown_to_hook(hwnd: Hwnd, cs: &mut CreateStructW) -> bool {
    if !hooks::installed(hooks::WH_CBT) {
        return true;
    }
    let mut shown = *cs;
    let mut cbt = CbtCreateWnd { lpcs: GuestPtr::of(&mut shown).arg(), hwnd_insert_after: 0 };
    let cbt = GuestPtr::of(&mut cbt);
    if hooks::cbt(hooks::HCBT_CREATEWND, WParam::window(hwnd), LParam::at(cbt)) {
        return false;
    }
    let (at, shown) = (cbt.read(), GuestPtr::of(&mut shown).read());
    let moved = (shown.x, shown.y, shown.cx, shown.cy) != (cs.x, cs.y, cs.cx, cs.cy);
    *cs = CreateStructW { x: shown.x, y: shown.y, cx: shown.cx, cy: shown.cy, ..*cs };
    let after = Hwnd::new(at.hwnd_insert_after);
    if moved || !after.is_null() {
        let _: u64 = ask(op::CREATE_GEOMETRY, (hwnd, step::HOOKED, GuestPtr::of(cs), after, moved)).told();
    }
    true
}

/// The common creation path (D235's order: WM_NCCREATE, WM_CREATE; a rejection rolls
/// back): the window of `cs`, NULL for one that is refused or that the program destroyed
/// meanwhile.
///
/// The last error of a window that is made is what its procedure left, or the caller's, or 0
/// ([`clears_error`]; native runs D36 and D37).
pub(crate) fn create(mut cs: CreateStructW) -> Hwnd {
    let hwnd: Hwnd = ask(op::CREATE, (GuestPtr::of(&mut cs),)).told();
    if hwnd.is_null() {
        return hwnd;
    }
    if !shown_to_hook(hwnd, &mut cs) {
        let _: u64 = ask(op::CREATE_DONE, (hwnd, REFUSED)).told();
        return Hwnd::NULL;
    }
    // WM_GETMINMAXINFO before WM_NCCREATE, for overlapped and sizing windows, whose size it
    // bounds (M9 Task 25, run r2 create-trace-*).
    let mut bounds = MinMaxInfo::default();
    let bounds = GuestPtr::of(&mut bounds);
    let bounded = ask(op::POS_MINMAX, (hwnd, bounds)).told::<u32>() == 1;
    if bounded {
        let _ = notify(Message::new(hwnd, wm::GETMINMAXINFO, WParam::ZERO, LParam::at(bounds)));
    }
    let mut rect = Rect::default();
    let rect = GuestPtr::of(&mut rect);
    let mut slots = CreateGeometry { rect: rect.addr(), minmax: if bounded { bounds.addr() } else { 0 } };
    let _: u64 = ask(op::CREATE_GEOMETRY, (hwnd, step::PLACE, GuestPtr::of(&mut slots))).told();
    // Each message has a CREATESTRUCT of its own: what a procedure writes there is seen by
    // nobody after it (native run D35).
    let told = |id| {
        let mut shown = cs;
        notify(Message::new(hwnd, id, WParam::ZERO, LParam::at(GuestPtr::of(&mut shown))))
    };
    match told(wm::NCCREATE) {
        None => return fail(error::INVALID_WINDOW_HANDLE),
        Some(LResult::ZERO) => {
            // WM_NCCREATE rejection still releases the nonclient lifetime.
            let _ = notify(Message::plain(hwnd, wm::NCDESTROY));
            let _: u64 = ask(op::CREATE_DONE, (hwnd, REFUSED)).told();
            return Hwnd::NULL;
        }
        Some(_) => {}
    }
    // WM_NCCALCSIZE(FALSE) of the window rectangle gives the client.
    let _ = notify(Message::new(hwnd, wm::NCCALCSIZE, WParam::ZERO, LParam::at(rect)));
    let _: u64 = ask(op::CREATE_GEOMETRY, (hwnd, step::CLIENT, rect)).told();
    match told(wm::CREATE) {
        None => return fail(error::INVALID_WINDOW_HANDLE),
        Some(r) if r == LResult::signed(-1) => {
            DestroyWindow(hwnd);
            return fail(Win32::SUCCESS);
        }
        Some(_) => {}
    }
    if !ask(op::CREATE_DONE, (hwnd, MADE)).told::<bool>() {
        return Hwnd::NULL;
    }
    if clears_error(cs.style as u32) {
        set_last(Win32::SUCCESS);
    }
    if made(hwnd, cs.style as u32) { hwnd } else { Hwnd::NULL }
}

/// Does making a window of `style`, seen or not, leave the last error 0? One with a caption,
/// as every overlapped window has, or with a scroll bar does; another popup or a child does
/// not touch it (native run D37 and r2 of m9_wnd_state_probe; WS_HSCROLL is inferred from
/// WS_VSCROLL).
fn clears_error(style: u32) -> bool {
    let captioned = style & ws::POPUP == 0 || style & ws::CAPTION == ws::CAPTION;
    style & ws::CHILD == 0 && (captioned || style & (ws::VSCROLL | ws::HSCROLL) != 0)
}

/// What follows WM_CREATE. False when the program destroyed the window meanwhile: the
/// last error is then what it left (native run D35).
fn made(hwnd: Hwnd, style: u32) -> bool {
    // WM_SIZE and WM_MOVE now, unless the window waits for its first WM_WINDOWPOSCHANGED
    // (an overlapped window, run r2).
    let mut tell = MoveSize::default();
    let bits: u64 = ask(op::CREATE_GEOMETRY, (hwnd, step::TELL, GuestPtr::of(&mut tell))).told();
    if bits & pos::SIZE != 0 {
        hwnd.send(wm::SIZE, WParam::number(tell.size_wparam), LParam::number(tell.size_lparam));
    }
    if bits & pos::MOVE != 0 && hwnd.exists() {
        hwnd.send(wm::MOVE, WParam::ZERO, LParam::number(tell.move_lparam));
    }
    if !hwnd.exists() {
        return false;
    }
    // A child tells its ancestors (M9 Task 26, run r3 own-create-child-visible-trace:
    // A.pnotify:0x1,101 before the show).
    let child = style & ws::CHILD != 0;
    if child {
        parent_notify(hwnd, wm::CREATE);
    }
    if !hwnd.exists() {
        return false;
    }
    winevents::window(we::event::CREATE, hwnd, we::shell::WINDOW_CREATED);
    // WS_MAXIMIZE or WS_MINIMIZE, then WS_VISIBLE's ShowWindow, whose WM_NCPAINT and
    // WM_ERASEBKGND come before it returns (Task 24 run r1, nobrush-trace).
    geometry::create_states(hwnd.wide(), style);
    if !hwnd.exists() {
        return false;
    }
    // A child made visible tells of its place too (native run r2, D1419).
    if child && style & ws::VISIBLE != 0 {
        winevents::raise(we::event::LOCATION_CHANGE, hwnd, we::objid::WINDOW);
    }
    true
}

/// What CreateWindowEx is asked for, beside the names.
struct Asked {
    ex_style: u32,
    style: u32,
    /// x, y, width and height.
    place: [i32; 4],
    parent: Hwnd,
    menu: HMenu,
    instance: HModule,
    param: GuestPtr<u8>,
}

/// The menu of a window's class, loaded for a window that is not made yet: it goes again
/// when that is not made.
struct ClassMenu(HMenu);

impl ClassMenu {
    /// A top-level window created without an hMenu gets its class's menu (Windows
    /// documentation of WNDCLASS.lpszMenuName, M9 Task 26, D370).
    fn load(asked: &Asked, class: GuestPtr<u16>) -> ClassMenu {
        if asked.style & ws::CHILD != 0 || !asked.menu.is_null() {
            return ClassMenu(HMenu::NULL);
        }
        unnoticed(|| {
            let mut wc = WndClassExW { cb_size: size_of::<WndClassExW>() as u32, ..WndClassExW::default() };
            let request = (sel::INFO, asked.instance, class, GuestPtr::of(&mut wc), sel::INFO_CREATE);
            if !ask(op::CLASS, request).quiet::<bool>() || wc.menu_name == 0 {
                return ClassMenu(HMenu::NULL);
            }
            ClassMenu(HMenu::from_wide(menu::LoadMenuW(wc.instance, wc.menu_name)))
        })
    }
}

impl Drop for ClassMenu {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unnoticed(|| menu::DestroyMenu(self.0.raw()));
        }
    }
}

fn create_window<U: Unit>(class: GuestPtr<U>, title: GuestPtr<U>, mut asked: Asked) -> Hwnd {
    let class = Name::of(class);
    let (class, title) = crate::ptr::keeping(class, |_| Name::text(title));
    let (Some(class), Some(title)) = (class, title) else { return fail(Win32::NOT_ENOUGH_MEMORY) };
    if asked.ex_style & mdi::WS_EX_MDICHILD != 0 && mdi::is_client(asked.parent.wide()) {
        return Hwnd::from_wide(mdi::create_child(
            asked.parent.wide(),
            class.ptr().addr(),
            title.ptr().addr(),
            asked.style,
            asked.ex_style,
            asked.place,
            asked.instance.wide(),
            asked.param.addr(),
        ));
    }
    asked.ex_style = settings::with_layout(asked.ex_style, asked.parent.wide());
    let loaded = ClassMenu::load(&asked, class.ptr());
    let [x, y, cx, cy] = asked.place;
    let hwnd = create(CreateStructW {
        create_params: asked.param.arg(),
        instance: nt_types::narrow(asked.instance.wide()),
        menu: if loaded.0.is_null() { asked.menu.raw() } else { loaded.0.raw() },
        hwnd_parent: asked.parent.raw(),
        x,
        y,
        cx,
        cy,
        style: asked.style as i32,
        name: title.ptr().arg(),
        class: class.ptr().arg(),
        ex_style: asked.ex_style,
        ..CreateStructW::default()
    });
    if !hwnd.is_null() {
        // The window has it now.
        core::mem::forget(loaded);
    }
    hwnd
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowExW(
    ex_style: u32,
    class: GuestPtr<u16>,
    title: GuestPtr<u16>,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: Hwnd,
    menu: HMenu,
    instance: HModule,
    param: GuestPtr<u8>,
) -> Hwnd {
    let place = [x, y, width, height];
    create_window(class, title, Asked { ex_style, style, place, parent, menu, instance, param })
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowExA(
    ex_style: u32,
    class: GuestPtr<u8>,
    title: GuestPtr<u8>,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: Hwnd,
    menu: HMenu,
    instance: HModule,
    param: GuestPtr<u8>,
) -> Hwnd {
    let place = [x, y, width, height];
    create_window(class, title, Asked { ex_style, style, place, parent, menu, instance, param })
}

/// `ULONG_PTR CreateWindowIndirect(PVOID CreateStruct)` (phnt): the window of a
/// CREATESTRUCTW (inferred: phnt calls it an internal structure).
#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowIndirect(cs: GuestPtr<CreateStructW>) -> Hwnd {
    if cs.is_null() {
        return fail(Win32::INVALID_PARAMETER);
    }
    let cs = cs.read();
    create_window::<u16>(
        GuestPtr::new(nt_types::wide(cs.class)),
        GuestPtr::new(nt_types::wide(cs.name)),
        Asked {
            ex_style: cs.ex_style,
            style: cs.style as u32,
            place: [cs.x, cs.y, cs.cx, cs.cy],
            parent: Hwnd::new(cs.hwnd_parent),
            menu: HMenu::new(cs.menu),
            instance: HModule::from_wide(nt_types::wide(cs.instance)),
            param: GuestPtr::new(nt_types::wide(cs.create_params)),
        },
    )
}

/// WM_PARENTNOTIFY(`event`, the child's id) to the parent of child `hwnd` unless it has
/// WS_EX_NOPARENTNOTIFY; creation and destruction tell the parent only (M9 Task 26, run r3
/// own-create-grandchild-trace: C1.pnotify, none to A; D379).
pub(crate) fn parent_notify(hwnd: Hwnd, event: u32) {
    if !hwnd.is_child() || hwnd.ex_style() & ws_ex::NOPARENTNOTIFY != 0 {
        return;
    }
    let parent = hwnd.parent();
    if !parent.is_null() {
        let which = WParam::pair(event as u16, hwnd.control_id() as u16);
        parent.send(wm::PARENTNOTIFY, which, LParam::window(hwnd));
    }
}

// ------------------------------------------------------------ destroying

/// WM_DESTROY to `hwnd` and its descendants in pre-order.
fn destroy_pre(hwnd: Hwnd) {
    kernel_send(Message::plain(hwnd, wm::DESTROY));
    for child in hwnd.relatives(Relatives::Children).into_iter().flatten() {
        destroy_pre(child);
    }
}

/// The windows that are getting their WM_NCDESTROY.
static LEAVING: Monitor<List<Hwnd>> = Monitor::new(List::new());

/// Is `hwnd` getting its WM_NCDESTROY, or are its children?
pub(crate) fn is_leaving(hwnd: Hwnd) -> bool {
    LEAVING.with(|all| all.contains(&hwnd)) == Some(true)
}

/// WM_NCDESTROY to `hwnd`'s descendants in post-order, then to it. A child is gone when its
/// parent gets it (native run D35).
fn ncdestroy_post(hwnd: Hwnd) {
    let known = LEAVING.with(|all| all.push(hwnd)) == Some(true);
    for child in hwnd.relatives(Relatives::Children).into_iter().flatten() {
        ncdestroy_post(child);
        // One of another thread goes with its parent.
        let _ = ask(op::DESTROY_DONE, (child,));
    }
    kernel_send(Message::plain(hwnd, wm::NCDESTROY));
    if known {
        LEAVING.with(|all| all.take_last(|h| *h == hwnd));
    }
    winevents::destroyed(hwnd);
    crate::shutdown::destroyed(hwnd);
    pointer::destroyed(hwnd.wide());
}

/// The windows of the DestroyWindow calls that a window's own messages made while it was
/// being destroyed, once for each call.
static AGAIN: Monitor<List<Hwnd>> = Monitor::new(List::new());

/// Such a call. A procedure that always makes one gets no further than Windows lets it
/// (native run D36: 31 levels with the first).
struct Again(Hwnd);

impl Again {
    fn enter(hwnd: Hwnd) -> Option<Again> {
        const MOST: usize = 30;
        let entered = AGAIN.with(|calls| calls.iter().filter(|h| **h == hwnd).count() < MOST && calls.push(hwnd));
        (entered == Some(true)).then_some(Again(hwnd))
    }
}

impl Drop for Again {
    fn drop(&mut self) {
        AGAIN.with(|calls| calls.take_last(|h| *h == self.0));
    }
}

/// DestroyWindow (D366, run r3 own-destroy-owner-trace, act-destroy-focus-child-trace): a
/// child tells its parent first; the window is hidden (a child with WM_SHOWWINDOW); its
/// owned windows are destroyed completely; activation and focus leave it; WM_DESTROY goes
/// to it and its descendants in pre-order, WM_NCDESTROY in post-order.
///
/// The window's own messages may call it again: that call destroys the window, and this
/// one ends with ERROR_INVALID_WINDOW_HANDLE and TRUE (native run D35).
#[unsafe(no_mangle)]
pub extern "system" fn DestroyWindow(hwnd: Hwnd) -> u32 {
    // WH_CBT's HCBT_DESTROYWND first, for a window of this thread; a veto keeps the window
    // (M9 Task 46, D442).
    if hooks::installed(hooks::WH_CBT)
        && hwnd.is_of_this_thread()
        && hooks::cbt(hooks::HCBT_DESTROYWND, WParam::window(hwnd), LParam::ZERO)
    {
        return fail(Win32::SUCCESS);
    }
    let mut again = None;
    if let Err(e) = ask(op::DESTROY, (hwnd,)).ok::<bool>() {
        let nested = e == error::INVALID_WINDOW_HANDLE && hwnd.is_of_this_thread() && hwnd.is_being_destroyed();
        again = if nested { Again::enter(hwnd) } else { None };
        if again.is_none() {
            return fail(e);
        }
    }
    let style = hwnd.style();
    let child = style & ws::CHILD != 0 && !hwnd.parent().is_null();
    if child {
        parent_notify(hwnd, wm::DESTROY);
    }
    // A visible window is hidden first (M9 Task 25, run r2 geometry-destroy).
    if style & ws::VISIBLE != 0 {
        /// SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE and SWP_HIDEWINDOW.
        const HIDE: u32 = 0x1 | 0x2 | 0x4 | 0x10 | 0x80;
        if child {
            let _ = notify(Message::plain(hwnd, wm::SHOWWINDOW));
        }
        geometry::set_window_pos(hwnd.wide(), 0, 0, 0, 0, 0, HIDE, 0);
    }
    for owned in hwnd.relatives(Relatives::Owned).into_iter().flatten() {
        DestroyWindow(owned);
    }
    // Activation leaves the window before its WM_DESTROY (M9 Task 26, run r3
    // act-destroy-active-trace); a focused child gives the focus to its parent.
    focus::plan_of(plan::LEAVE, hwnd.wide(), 0);
    // A clipboard owner renders its delayed formats (M9 Task 26, D368).
    clipboard::owner_destroying(hwnd.wide());
    if !child {
        // What its procedure sets from here on stays (native run D36).
        set_last(Win32::SUCCESS);
    }
    destroy_pre(hwnd);
    ncdestroy_post(hwnd);
    // The children go without an event of their own (native run r2, D1419).
    winevents::window(we::event::DESTROY, hwnd, we::shell::WINDOW_DESTROYED);
    let _: u64 = ask(op::DESTROY_DONE, (hwnd,)).told();
    drop(again);
    1
}

/// The desktop window is nobody's to change.
pub(crate) fn not_desktop(hwnd: Hwnd) -> bool {
    let changes = !hwnd.is_desktop();
    if !changes {
        set_last(Win32::ACCESS_DENIED);
    }
    changes
}
