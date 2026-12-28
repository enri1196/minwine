//! The multiple-document interface (D1314): the MDICLIENT class, DefFrameProc,
//! DefMDIChildProc, CreateMDIWindow and TranslateMDISysAccel, as Learn's
//! "Multiple Document Interface" pages describe them; and the arranging of
//! windows, which works on any parent. The places are `controls::mdi`'s.
//!
//! A client keeps a [`Client`] block, whose address is in its first extra
//! bytes with [`MARK`] after it: a class a program makes from MDICLIENT keeps
//! those bytes, so its windows are clients too. DefMDIChildProc for a child of
//! any other window is DefWindowProc (native run 51756426351, D1241).

use crate::old::imports::HeapBlock;
use crate::old::ptr::{self, GuestPtr, GuestSlice};
use crate::old::rect::Rc;
use crate::old::state::{GetDlgItem, GetParent, IsWindowEnabled};
use crate::old::{SendMessageW, default_proc, geometry, menu};
use controls::mdi::{self as places, Command, Place};
use guest_common::field;
use nt_types::abi::{CreateStructW, MinMaxInfo, Msg, Point, Rect};
use nt_types::window::relation as rel;
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

const WM_DESTROY: u32 = 0x02;
const WM_MOVE: u32 = 0x03;
const WM_SIZE: u32 = 0x05;
const WM_SETFOCUS: u32 = 0x07;
const WM_SETTEXT: u32 = 0x0C;
const WM_PAINT: u32 = 0x0F;
const WM_CLOSE: u32 = 0x10;
const WM_CHILDACTIVATE: u32 = 0x22;
const WM_GETMINMAXINFO: u32 = 0x24;
const WM_NCCREATE: u32 = 0x81;
const WM_NCDESTROY: u32 = 0x82;
const WM_NCACTIVATE: u32 = 0x86;
const WM_KEYDOWN: u32 = 0x100;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
const WM_SYSCOMMAND: u32 = 0x112;
const WM_HSCROLL: u32 = 0x114;
const WM_VSCROLL: u32 = 0x115;
const WM_MENUCHAR: u32 = 0x120;
const WM_PARENTNOTIFY: u32 = 0x210;
pub(crate) const WM_MDICREATE: u32 = 0x220;
const WM_MDIDESTROY: u32 = 0x221;
const WM_MDIACTIVATE: u32 = 0x222;
const WM_MDIRESTORE: u32 = 0x223;
const WM_MDINEXT: u32 = 0x224;
const WM_MDIMAXIMIZE: u32 = 0x225;
const WM_MDITILE: u32 = 0x226;
const WM_MDICASCADE: u32 = 0x227;
const WM_MDIICONARRANGE: u32 = 0x228;
const WM_MDIGETACTIVE: u32 = 0x229;
const WM_MDISETMENU: u32 = 0x230;
const WM_MDIREFRESHMENU: u32 = 0x234;

const SC_SIZE: u64 = 0xF000;
const SC_MOVE: u64 = 0xF010;
const SC_MINIMIZE: u64 = 0xF020;
const SC_MAXIMIZE: u64 = 0xF030;
const SC_NEXTWINDOW: u64 = 0xF040;
const SC_PREVWINDOW: u64 = 0xF050;
const SC_CLOSE: u64 = 0xF060;
const SC_KEYMENU: u64 = 0xF100;
const SC_RESTORE: u64 = 0xF120;

const SW_SHOWNORMAL: u32 = 1;
const SW_MAXIMIZE: u32 = 3;
const SW_SHOWNOACTIVATE: u32 = 4;
const SW_HIDE: u32 = 0;
const GWL_STYLE: i32 = -16;
const GWL_EXSTYLE: i32 = -20;
const GWLP_ID: i32 = -12;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
pub(crate) const WS_EX_MDICHILD: u32 = 0x40;
/// WS_EX_TOPMOST | WS_EX_TOOLWINDOW.
const NOT_ARRANGED: u32 = 0x88;
const HWND_BOTTOM: u64 = 1;
/// SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE: a z-order move.
const ORDER_ONLY: u32 = 0x13;
/// SWP_NOZORDER | SWP_NOACTIVATE.
const PLACE_ONLY: u32 = 0x14;
const MF_BYPOSITION: u32 = 0x400;
const MF_SEPARATOR: u32 = 0x800;
const MF_CHECKED: u32 = 0x8;
const MF_POPUP: u32 = 0x10;
const MF_BITMAP: u32 = 0x4;
const MF_RIGHTJUSTIFY: u32 = 0x4000;
const ERROR_INVALID_WINDOW: u32 = 1400;
const ERROR_NON_MDICHILD: u32 = 1445;

/// "MDIC" after the block's address in a client's extra bytes.
const MARK: u32 = u32::from_le_bytes(*b"MDIC");
const MARK_AT: i32 = 8;
const EXTRA: u32 = 16;

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 0x8, no_padding)]
    /// `CLIENTCREATESTRUCT` (`winuser.h`).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct ClientCreateStruct {
        pub window_menu: SPtr = 0 | 0x0,
        pub first_child: u32 = 8 | 0x4,
        pub _pad0: [u8; nt_types::pick(4, 0)] = 12 | 0x8,
    }
}

nt_types::abi_struct! {
    #[layout(size = 56, x86 = 0x24, no_padding)]
    /// `MDICREATESTRUCTW` (`winuser.h`), and the ANSI one, laid out alike.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct MdiCreateStruct {
        pub class: Ptr = 0 | 0x0,
        pub title: Ptr = 8 | 0x4,
        pub owner: Ptr = 16 | 0x8,
        pub x: i32 = 24 | 0xC,
        pub y: i32 = 28 | 0x10,
        pub cx: i32 = 32 | 0x14,
        pub cy: i32 = 36 | 0x18,
        pub style: u32 = 40 | 0x1C,
        pub _pad0: [u8; nt_types::pick(4, 0)] = 44 | 0x20,
        pub param: SPtr = 48 | 0x20,
    }
}

nt_types::abi_struct! {
    #[layout(size = 56, no_padding)]
    /// What an MDI client keeps, in a process-heap block.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct Client {
        /// The frame's window menu, where the children are listed.
        pub menu: u64 = 0,
        pub active: u64 = 8,
        /// The menu that shows a maximized child's window menu and buttons, and
        /// that window menu; 0 while none does.
        pub bar: u64 = 16,
        pub bar_popup: u64 = 24,
        /// The frame's own title (a block of UTF-16), while the frame's text
        /// names a maximized child too.
        pub title: u64 = 32,
        /// The identifier of the first child.
        pub first: u32 = 40,
        /// The children made so far, for the next one's default place.
        pub made: u32 = 44,
        /// [`LISTS`], [`BUSY`], and the scroll bars the client was made with.
        pub flags: u32 = 48,
        pub _pad0: u32 = 52,
    }
}

/// The window menu has our separator and the children after it.
const LISTS: u32 = 1;
/// The scroll bars are being set, which sizes the client.
const BUSY: u32 = 2;

fn send(hwnd: u64, message: u32, wparam: u64, lparam: u64) -> u64 {
    SendMessageW(narrow(hwnd), message, narrow(wparam), narrow(lparam))
}

fn style(hwnd: u64) -> u32 {
    crate::old::style_of(hwnd, GWL_STYLE)
}

fn zoomed(hwnd: u64) -> bool {
    geometry::IsZoomed(narrow(hwnd)) != 0
}

fn iconic(hwnd: u64) -> bool {
    geometry::IsIconic(narrow(hwnd)) != 0
}

fn visible(hwnd: u64) -> bool {
    // The window's own style: a hidden frame hides none of its children.
    style(hwnd) & WS_VISIBLE != 0
}

fn client_size(hwnd: u64) -> (i32, i32) {
    let r = crate::old::controls::rect_of(hwnd);
    (r.r, r.b)
}

/// The place of child `hwnd` in its parent's client area.
fn place_of(hwnd: u64, parent: u64) -> Rc {
    let mut r = Rect::default();
    let at = ptr::addr_of(&mut r);
    geometry::GetWindowRect(narrow(hwnd), narrow(at));
    geometry::MapWindowPoints(0, narrow(parent), narrow(at), 2);
    Rc::from(r)
}

fn set_place(hwnd: u64, p: Place, flags: u32) {
    geometry::set_window_pos(hwnd, 0, p.x, p.y, p.cx, p.cy, flags, 0);
}

// ------------------------------------------------------------ the client

/// Window `h`'s block, when it is an MDI client.
fn client(h: u64) -> Option<GuestPtr<Client>> {
    if h == 0 {
        return None;
    }
    let error = ptr::last_error();
    let marked = crate::old::GetWindowLongW(narrow(h), MARK_AT) == MARK;
    let block = if marked { crate::old::long(h, 0, false, 0, crate::old::ptr_width(0), false) } else { 0 };
    ptr::set_last_error(error);
    (block != 0).then(|| GuestPtr::new(block))
}

/// What client `h` keeps now; nothing at all once the client is gone. A call that
/// reaches a window procedure may end any window, the client too, and frees
/// its block: what was read before such a call is read again after it, and no
/// address of the block is kept over one.
fn state(h: u64) -> Client {
    client(h).map_or_else(Client::default, |c| c.read())
}

/// Change what client `h` keeps, if it still is one. `f` calls nothing.
fn update(h: u64, f: impl FnOnce(&mut Client)) {
    if let Some(c) = client(h) {
        let mut s = c.read();
        f(&mut s);
        c.write(s);
    }
}

/// The frame's own title out of client `h`'s block, its caller's from now on.
fn take_title(h: u64) -> Option<HeapBlock> {
    let title = state(h).title;
    update(h, |s| s.title = 0);
    HeapBlock::from_raw(title)
}

pub(crate) fn is_client(h: u64) -> bool {
    client(h).is_some()
}

/// Is `h` the active child of an MDI client?
pub(crate) fn is_active(h: u64) -> bool {
    h != 0 && state(GetParent(narrow(h))).active == h
}

/// The client's children, from the top of the z-order.
fn children(h: u64) -> Option<(HeapBlock, GuestSlice<u64>)> {
    crate::old::listed(h, rel::CHILDREN)
}

/// Was `w` made an MDI child? Another window in the client is none: it has no
/// identifier of the client's, no place in the window menu, and is never the
/// active child (inferred from Learn, WS_EX_MDICHILD).
fn is_mdi(w: u64) -> bool {
    crate::old::style_of(w, GWL_EXSTYLE) & WS_EX_MDICHILD != 0
}

fn count(h: u64) -> u32 {
    children(h).map_or(0, |c| c.1.iter().filter(|w| is_mdi(*w)).count() as u32)
}

fn is_child(h: u64, child: u64) -> bool {
    child != 0 && children(h).is_some_and(|c| c.1.iter().any(|w| w == child)) && is_mdi(child)
}

/// Child `i` in the order of the window menu: that of the identifiers.
fn nth(h: u64, first: u32, i: u32) -> u64 {
    GetDlgItem(narrow(h), first.wrapping_add(i) as i32)
}

const MDICLIENT: &[u16] = &[77, 68, 73, 67, 76, 73, 69, 78, 84, 0];

/// Register MDICLIENT, whose background is the application workspace's.
pub(crate) fn register(instance: u64) {
    let p = client_window as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    crate::old::controls::class(MDICLIENT, 0, p as usize as u64, instance, crate::old::controls::ARROW, EXTRA);
}

pub(crate) extern "system" fn client_window(h: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    client_proc(wide_s(h), message, wide(wparam), wide_s(lparam))
}

fn client_create(h: u64, cs: u64) -> bool {
    let cs = GuestPtr::<CreateStructW>::new(cs);
    let asked = wide(field!(cs, CreateStructW.create_params).read());
    let asked =
        if asked == 0 { ClientCreateStruct::default() } else { GuestPtr::<ClientCreateStruct>::new(asked).read() };
    let bars = field!(cs, CreateStructW.style).read() as u32 & (WS_HSCROLL | WS_VSCROLL);
    let Some(block) = HeapBlock::new_zeroed(size_of::<Client>() as u64) else {
        ptr::set_last_error(8);
        return false;
    };
    let c = Client { menu: wide_s(asked.window_menu), first: asked.first_child, flags: bars, ..Client::default() };
    GuestPtr::<Client>::new(block.addr()).write(c);
    crate::old::long(h, 0, true, block.into_raw(), crate::old::ptr_width(0), false);
    crate::old::SetWindowLongW(narrow(h), MARK_AT, MARK);
    // The bars show when a child is outside the client (Learn, WM_MDICREATE's
    // scroll styles are the client's to use).
    if bars != 0 {
        crate::old::scroll::ShowScrollBar(narrow(h), 3, 0);
    }
    true
}

fn client_proc(h: u64, message: u32, wparam: u64, lparam: u64) -> u64 {
    crate::old::query::told(h, message, crate::old::query::Control::MdiClient);
    if client(h).is_none() {
        if message == WM_NCCREATE && !client_create(h, lparam) {
            return 0;
        }
        return client_default(h, message, wparam, lparam);
    }
    match message {
        WM_NCDESTROY => {
            let r = client_default(h, message, wparam, lparam);
            drop(take_title(h));
            let block = client(h);
            crate::old::SetWindowLongW(narrow(h), MARK_AT, 0);
            drop(block.and_then(|c| HeapBlock::from_raw(c.addr())));
            r
        }
        WM_DESTROY => {
            clear_bar(h);
            clear_list(h);
            0
        }
        WM_SETFOCUS => {
            let a = state(h).active;
            if a != 0 && !iconic(a) {
                crate::old::focus::SetFocus(narrow(a));
            }
            0
        }
        WM_NCACTIVATE => {
            let a = state(h).active;
            if a != 0 {
                send(a, WM_NCACTIVATE, wparam, lparam);
            }
            1
        }
        WM_SIZE => {
            sized(h);
            client_default(h, message, wparam, lparam)
        }
        WM_HSCROLL | WM_VSCROLL => {
            scroll(h, message == WM_VSCROLL, wparam);
            0
        }
        WM_PARENTNOTIFY => {
            if wparam as u32 & 0xFFFF == WM_DESTROY {
                leaving(h, lparam);
            }
            0
        }
        WM_MDICREATE => {
            let m = GuestPtr::<MdiCreateStruct>::new(lparam);
            if m.is_null() { 0 } else { spawn(h, m, 0) }
        }
        WM_MDIDESTROY => {
            if is_child(h, wparam) {
                geometry::show_window(wparam, SW_HIDE, 0);
                crate::old::DestroyWindow(narrow(wparam));
            }
            0
        }
        WM_MDIACTIVATE => {
            if is_child(h, wparam) {
                activate(h, wparam, false);
            }
            0
        }
        WM_MDIRESTORE | WM_MDIMAXIMIZE => {
            if is_child(h, wparam) {
                geometry::show_window(wparam, if message == WM_MDIMAXIMIZE { SW_MAXIMIZE } else { SW_SHOWNORMAL }, 0);
                activate(h, wparam, false);
            }
            0
        }
        WM_MDINEXT => {
            next(h, wparam, lparam != 0);
            0
        }
        WM_MDITILE | WM_MDICASCADE => {
            let n = arrange_children(h, message == WM_MDITILE, wparam as u32);
            u64::from(n != 0)
        }
        WM_MDIICONARRANGE => {
            ArrangeIconicWindows(narrow(h));
            scroll_bars(h);
            0
        }
        WM_MDIGETACTIVE => {
            let a = state(h).active;
            if lparam != 0 {
                GuestPtr::<u32>::new(lparam).write(u32::from(a != 0 && zoomed(a)));
            }
            a
        }
        WM_MDISETMENU => set_menus(h, wparam, lparam),
        WM_MDIREFRESHMENU => {
            list(h, 0);
            menu::GetMenu(narrow(GetParent(narrow(h))))
        }
        _ => client_default(h, message, wparam, lparam),
    }
}

/// DefWindowProc, and the client's background: the brush of the application
/// workspace colour (COLOR_APPWORKSPACE), which a system class has no way to
/// name when user32 starts.
fn client_default(h: u64, message: u32, wparam: u64, lparam: u64) -> u64 {
    if message == 0x14 {
        crate::old::draw::fill_color(wparam, crate::old::controls::rect_of(h), 12);
        return 1;
    }
    let r = default_proc(h, message, wparam, lparam, false);
    // A minimized child is a title bar without a client area, so it gets no
    // WM_PAINT of its own.
    if message == WM_PAINT
        && let Some((_b, l)) = children(h)
    {
        l.iter().filter(|w| iconic(*w)).for_each(|w| crate::old::caption::repaint(w, None));
    }
    r
}

/// The client has a new size: a maximized child fills it again, and the
/// minimized ones go back to its lower edge.
fn sized(h: u64) {
    let a = state(h).active;
    if a != 0 && zoomed(a) {
        let r = maximized(h, a);
        set_place(a, Place { x: r.l, y: r.t, cx: r.r - r.l, cy: r.b - r.t }, PLACE_ONLY);
    }
    icons(h);
    scroll_bars(h);
}

/// A maximized child's place: its client area fills the MDI client's (Learn,
/// "Child Window Size and Arrangement").
fn maximized(h: u64, child: u64) -> Rc {
    let mut r = Rect::default();
    let at = GuestPtr::of(&mut r);
    crate::old::GetClientRect(narrow(h), at.arg());
    geometry::AdjustWindowRectEx(at.arg(), style(child), 0, crate::old::style_of(child, GWL_EXSTYLE));
    Rc::from(at.read())
}

// ------------------------------------------------------------ the scroll bars

/// The edges of the visible children along one side, for the client's bars.
fn ranges(h: u64) -> [Option<(i32, i32)>; 2] {
    let Some((_b, l)) = children(h) else { return [None; 2] };
    if l.iter().any(zoomed) {
        return [None; 2];
    }
    let (cx, cy) = client_size(h);
    let shown = || l.iter().filter(|w| visible(*w)).map(|w| place_of(w, h));
    [places::scroll_range(shown().map(|r| (r.l, r.r)), cx), places::scroll_range(shown().map(|r| (r.t, r.b)), cy)]
}

/// Show the client's bars, those it was made with, while a child is outside.
fn scroll_bars(h: u64) {
    let s = state(h);
    if s.flags & BUSY != 0 || s.flags & (WS_HSCROLL | WS_VSCROLL) == 0 {
        return;
    }
    update(h, |s| s.flags |= BUSY);
    let (cx, cy) = client_size(h);
    let want = ranges(h);
    for (bar, (range, page)) in want.into_iter().zip([cx, cy]).enumerate() {
        if s.flags & [WS_HSCROLL, WS_VSCROLL][bar] == 0 {
            continue;
        }
        let bar = bar as i32;
        match range {
            Some((low, high)) => {
                crate::old::scroll::set_bar_range(
                    h,
                    bar as u32,
                    (low, high.saturating_sub(1)),
                    page.max(0) as u32,
                    0,
                    false,
                );
                crate::old::scroll::ShowScrollBar(narrow(h), bar, 1);
            }
            None => {
                crate::old::scroll::ShowScrollBar(narrow(h), bar, 0);
            }
        }
    }
    update(h, |s| s.flags &= !BUSY);
    if client_size(h) != (cx, cy) {
        icons(h);
    }
}

/// The minimized children, if there are any, back at the lower edge.
fn icons(h: u64) {
    if children(h).is_some_and(|l| l.1.iter().any(iconic)) {
        ArrangeIconicWindows(narrow(h));
    }
}

/// WM_HSCROLL and WM_VSCROLL: the children move against the bar.
fn scroll(h: u64, vertical: bool, wparam: u64) {
    let (cx, cy) = client_size(h);
    let page = if vertical { cy } else { cx };
    let Some((low, high)) = ranges(h)[usize::from(vertical)] else { return };
    let line = geometry::GetSystemMetrics(4).max(1);
    let to = match wparam as u32 & 0xFFFF {
        0 => -line,
        1 => line,
        2 => -page,
        3 => page,
        // The thumb's position.
        4 => i32::from((wparam >> 16) as u16 as i16),
        6 => low,
        7 => high,
        _ => return,
    };
    let last = high.saturating_sub(page).max(low);
    let by = to.clamp(low, last);
    if by == 0 {
        return;
    }
    let Some((_b, l)) = children(h) else { return };
    for w in l.iter() {
        let r = place_of(w, h);
        let (dx, dy) = if vertical { (0, by) } else { (by, 0) };
        geometry::set_window_pos(w, 0, r.l - dx, r.t - dy, 0, 0, PLACE_ONLY | 0x1, 0);
    }
    scroll_bars(h);
}

// ------------------------------------------------------------ making and ending children

/// CreateWindowEx with WS_EX_MDICHILD in client `h`: what CreateMDIWindow does.
/// The names are UTF-16.
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_child(
    h: u64,
    class: u64,
    title: u64,
    style: u32,
    ex: u32,
    place: [i32; 4],
    instance: u64,
    param: u64,
) -> u64 {
    if !is_client(h) {
        ptr::set_last_error(ERROR_NON_MDICHILD);
        return 0;
    }
    let [x, y, cx, cy] = place;
    let mut m = MdiCreateStruct {
        class: narrow(class),
        title: narrow(title),
        owner: narrow(instance),
        x,
        y,
        cx,
        cy,
        style,
        param: narrow(param),
        ..MdiCreateStruct::default()
    };
    spawn(h, GuestPtr::of(&mut m), ex)
}

/// The step of a stack of children: a title bar and its border.
fn step(h: u64) -> i32 {
    let dpi = geometry::GetDpiForWindow(narrow(h));
    let metric = |i| geometry::GetSystemMetricsForDpi(i, dpi);
    // SM_CYCAPTION, SM_CYFRAME, SM_CXPADDEDBORDER.
    (metric(4) + metric(33) + metric(92)).max(1)
}

/// Make a child from `m`, whose address the child's CREATESTRUCT carries
/// (Learn, MDICREATESTRUCT).
fn spawn(h: u64, m: GuestPtr<MdiCreateStruct>, ex: u32) -> u64 {
    const CW_USEDEFAULT: i32 = i32::MIN;
    let v = m.read();
    let s = places::child_style(v.style, style(h) & places::ALL_CHILD_STYLES != 0);
    let (cx, cy) = client_size(h);
    let before = state(h);
    let default = places::cascade(before.made as usize, Place { x: 0, y: 0, cx, cy }, step(h));
    let pick = |v: i32, d: i32| if v == CW_USEDEFAULT { d } else { v };
    let id = before.first.wrapping_add(count(h));
    let mut cs = crate::old::create_struct(
        ex | WS_EX_MDICHILD,
        wide(v.class),
        wide(v.title),
        s,
        pick(v.x, default.x),
        pick(v.y, default.y),
        pick(v.cx, default.cx),
        pick(v.cy, default.cy),
        h,
        u64::from(id),
        wide(v.owner),
        m.addr(),
    );
    let child = crate::old::create(ptr::addr_of(&mut cs));
    if child == 0 || !is_client(h) || !is_child(h, child) {
        return child;
    }
    update(h, |s| s.made = s.made.wrapping_add(1));
    system_items(child);
    list(h, 0);
    if visible(child) && !iconic(child) {
        activate(h, child, false);
    }
    scroll_bars(h);
    child
}

/// An MDI child's window menu has Next, and the keys of
/// [`TranslateMDISysAccel`] (Learn, "Child Window Activation").
fn system_items(child: u64) {
    const CLOSE: &[u16] = &[38, 67, 108, 111, 115, 101, 9, 67, 116, 114, 108, 43, 70, 52, 0];
    const NEXT: &[u16] = &[78, 101, 120, 38, 116, 9, 67, 116, 114, 108, 43, 70, 54, 0];
    let m = menu::GetSystemMenu(narrow(child), 0);
    if m == 0 {
        return;
    }
    menu::ModifyMenuW(narrow(m), SC_CLOSE as u32, 0, SC_CLOSE as Ptr, narrow(CLOSE.as_ptr() as u64));
    menu::AppendMenuW(narrow(m), MF_SEPARATOR, 0, 0);
    menu::AppendMenuW(narrow(m), 0, SC_NEXTWINDOW as Ptr, narrow(NEXT.as_ptr() as u64));
}

/// A child is being destroyed: another becomes the active one, the
/// identifiers close up (Learn, CLIENTCREATESTRUCT: "reassigns the identifiers
/// so that they are contiguous") and it leaves the window menu.
fn leaving(h: u64, child: u64) {
    if !is_child(h, child) {
        return;
    }
    if state(h).active == child {
        let to = neighbour(h, child, false);
        activate(h, to, true);
    }
    let first = state(h).first;
    let gone = crate::old::focus::GetDlgCtrlID(narrow(child)) as u32;
    let n = count(h);
    for i in gone.wrapping_sub(first).saturating_add(1)..n {
        let w = nth(h, first, i);
        if w != 0 && w != child {
            crate::old::SetWindowLongW(narrow(w), GWLP_ID, first.wrapping_add(i - 1));
        }
    }
    list(h, child);
}

// ------------------------------------------------------------ activation

/// The child after `from` in the z-order that can be active, or the one before
/// it: the ends meet. 0 for none but `from`.
fn neighbour(h: u64, from: u64, previous: bool) -> u64 {
    let Some((_b, l)) = children(h) else { return 0 };
    let fits = |w: &u64| *w != from && is_mdi(*w) && visible(*w) && IsWindowEnabled(narrow(*w)) != 0;
    if previous {
        let before = l.iter().take_while(|w| *w != from).filter(fits).last();
        before.or_else(|| l.iter().filter(fits).last()).unwrap_or(0)
    } else {
        let after = l.iter().skip_while(|w| *w != from).find(fits);
        after.or_else(|| l.iter().find(fits)).unwrap_or(0)
    }
}

/// WM_MDINEXT: the next child becomes active and `from` (0: the active one)
/// goes behind the others; or the previous one does, in front of `from`.
fn next(h: u64, from: u64, previous: bool) {
    let from = if from != 0 { from } else { state(h).active };
    let to = neighbour(h, from, previous);
    if to == 0 {
        return;
    }
    if activate(h, to, false) && !previous && is_child(h, from) {
        geometry::set_window_pos(from, HWND_BOTTOM, 0, 0, 0, 0, ORDER_ONLY, 0);
    }
}

/// Make `child` (0: none) the active child, telling the old one and it, and
/// taking the focus along in an active frame. A child that answers FALSE to
/// WM_NCACTIVATE(FALSE) stays active (Learn, WM_NCACTIVATE), unless it is going
/// (`force`). A maximized child hands that on (Learn, WM_MDINEXT). The order of
/// these steps is inferred. A window procedure told on the way may end windows
/// or activate another child: the rest of the way is then not this child's.
fn activate(h: u64, child: u64, force: bool) -> bool {
    let old = state(h).active;
    if old == child {
        // Active already: to the front, with the focus.
        if child != 0 {
            geometry::set_window_pos(child, 0, 0, 0, 0, 0, ORDER_ONLY, 0);
            focus(h, child);
        }
        return true;
    }
    let fits = || child == 0 || is_child(h, child) && visible(child);
    if !fits() {
        return false;
    }
    let frame = crate::old::focus::GetAncestor(narrow(h), 2);
    let frame_active = crate::old::focus::GetActiveWindow() == frame;
    if old != 0 && frame_active {
        let kept = send(old, WM_NCACTIVATE, 0, 0) == 0 && !force;
        if kept || state(h).active != old || !fits() {
            return false;
        }
    }
    let was_zoomed = old != 0 && zoomed(old);
    update(h, |s| s.active = child);
    if old != 0 {
        send(old, WM_MDIACTIVATE, old, child);
    }
    let still = || child != 0 && state(h).active == child && is_child(h, child);
    if still() && was_zoomed && !zoomed(child) && style(child) & WS_MAXIMIZEBOX != 0 {
        geometry::show_window(child, SW_MAXIMIZE, 0);
    }
    if still() {
        geometry::set_window_pos(child, 0, 0, 0, 0, 0, ORDER_ONLY, 0);
    }
    if still() && frame_active {
        send(child, WM_NCACTIVATE, 1, 0);
    }
    if still() {
        send(child, WM_MDIACTIVATE, old, child);
    }
    if still() {
        focus(h, child);
    }
    if was_zoomed && !force && state(h).active != old && is_child(h, old) && zoomed(old) {
        geometry::show_window(old, SW_SHOWNOACTIVATE, 0);
    }
    list(h, if force { old } else { 0 });
    bar(h);
    true
}

/// The focus goes to active child `child` when the frame is the active window
/// (a minimized child leaves it with the client).
fn focus(h: u64, child: u64) {
    if crate::old::focus::GetActiveWindow() != crate::old::focus::GetAncestor(narrow(h), 2) {
        return;
    }
    let to = if iconic(child) { h } else { child };
    let now = crate::old::focus::GetFocus();
    if now != to && crate::old::focus::IsChild(narrow(child), narrow(now)) == 0 {
        crate::old::focus::SetFocus(narrow(to));
    }
}

// ------------------------------------------------------------ the window menu

/// Take the children's items out of the window menu.
fn clear_list(h: u64) {
    let s = state(h);
    if s.flags & LISTS == 0 {
        return;
    }
    update(h, |s| s.flags &= !LISTS);
    let n = menu::GetMenuItemCount(narrow(s.menu));
    let ours = |i: i32| {
        let id = menu::GetMenuItemID(narrow(s.menu), i);
        id.wrapping_sub(s.first) <= places::LISTED as u32
    };
    let Some(at) = (0..n).find(|i| ours(*i)) else { return };
    while menu::GetMenuItemCount(narrow(s.menu)) > at && ours(at) {
        if menu::DeleteMenu(narrow(s.menu), at as u32, MF_BYPOSITION) == 0 {
            break;
        }
    }
    let line = at - 1;
    if line >= 0 && menu::GetMenuState(narrow(s.menu), line as u32, MF_BYPOSITION) & MF_SEPARATOR != 0 {
        menu::DeleteMenu(narrow(s.menu), line as u32, MF_BYPOSITION);
    }
}

/// The window menu lists the children anew, all but `without`.
fn list(h: u64, without: u64) {
    const MORE: &[u16] = &[38, 77, 111, 114, 101, 32, 87, 105, 110, 100, 111, 119, 115, 46, 46, 46, 0];
    clear_list(h);
    let s = state(h);
    if s.menu == 0 || menu::IsMenu(narrow(s.menu)) == 0 {
        return;
    }
    let mut n = 0;
    for i in 0..count(h) {
        let w = nth(h, s.first, i);
        if w == 0 || w == without {
            continue;
        }
        if n == 0 {
            menu::AppendMenuW(narrow(s.menu), MF_SEPARATOR, 0, 0);
            update(h, |s| s.flags |= LISTS);
        }
        if n == places::LISTED {
            let id = s.first.wrapping_add(places::LISTED as u32);
            menu::AppendMenuW(narrow(s.menu), 0, id as Ptr, narrow(MORE.as_ptr() as u64));
            break;
        }
        // As much of the title as a menu can show.
        let mut text = [0u16; 128];
        let mut title = [0u16; 120];
        crate::old::state::default_gettext(w, title.len() as u64, ptr::addr_of(&mut title), false);
        places::item_text(n, &title, &mut text[..127]);
        let check = if w == s.active { MF_CHECKED } else { 0 };
        let id = s.first.wrapping_add(i - u32::from(without != 0 && i as usize != n));
        menu::AppendMenuW(narrow(s.menu), check, id as Ptr, narrow(ptr::addr_of(&mut text)));
        n += 1;
    }
}

/// WM_MDISETMENU: the frame's menu and the window menu, either 0 to stay; the
/// frame's old menu.
fn set_menus(h: u64, frame_menu: u64, window_menu: u64) -> u64 {
    let frame = GetParent(narrow(h));
    let old = menu::GetMenu(narrow(frame));
    clear_bar(h);
    if window_menu != 0 {
        clear_list(h);
        update(h, |s| s.menu = window_menu);
    }
    if frame_menu != 0 && frame_menu != old {
        menu::SetMenu(narrow(frame), narrow(frame_menu));
    }
    list(h, 0);
    bar(h);
    old
}

// ------------------------------------------------------------ a maximized child in the frame

/// The frame's title is its own again, and its menu bar.
fn clear_bar(h: u64) {
    let s = state(h);
    if s.bar == 0 && s.title == 0 {
        return;
    }
    let title = take_title(h);
    update(h, |s| (s.bar, s.bar_popup) = (0, 0));
    if s.bar != 0 && menu::IsMenu(narrow(s.bar)) != 0 {
        if menu::GetSubMenu(narrow(s.bar), 0) == s.bar_popup {
            menu::RemoveMenu(narrow(s.bar), 0, MF_BYPOSITION);
        }
        for id in [SC_MINIMIZE, SC_RESTORE, SC_CLOSE] {
            let n = menu::GetMenuItemCount(narrow(s.bar));
            if let Some(i) = (0..n).rev().find(|i| menu::GetMenuItemID(narrow(s.bar), *i) == id as u32) {
                menu::RemoveMenu(narrow(s.bar), i as u32, MF_BYPOSITION);
            }
        }
    }
    let frame = GetParent(narrow(h));
    if let Some(title) = title {
        crate::old::state::default_settext(frame, title.addr(), false);
    }
    if s.bar != 0 {
        menu::DrawMenuBar(narrow(frame));
    }
}

/// While the active child is maximized, the frame's menu bar has its window
/// menu and buttons (Learn, "Child Window Size and Arrangement") and the frame's
/// title its title (Windows' look; inferred).
fn bar(h: u64) {
    let frame = GetParent(narrow(h));
    let s = state(h);
    let a = s.active;
    if a == 0 || !zoomed(a) || frame == 0 {
        clear_bar(h);
        return;
    }
    let popup = menu::GetSystemMenu(narrow(a), 0);
    let now = if style(frame) & WS_CHILD == 0 { menu::GetMenu(narrow(frame)) } else { 0 };
    if s.bar != now || s.bar_popup != popup {
        clear_bar(h);
        let s = state(h);
        // Drawing the bar told the frame: it may be shown for another child by
        // now, or for none.
        if s.active != a || s.bar != 0 {
            return;
        }
        if now != 0 && popup != 0 {
            let first = MF_BYPOSITION | MF_POPUP | MF_BITMAP;
            menu::InsertMenuW(narrow(now), 0, first, narrow(popup), 1);
            // HBMMENU_MBAR_MINIMIZE, _RESTORE, _CLOSE.
            for (id, bitmap) in [(SC_MINIMIZE, 3), (SC_RESTORE, 2), (SC_CLOSE, 5)] {
                menu::AppendMenuW(narrow(now), MF_BITMAP | MF_RIGHTJUSTIFY, id as Ptr, bitmap);
            }
            update(h, |s| (s.bar, s.bar_popup) = (now, popup));
            menu::DrawMenuBar(narrow(frame));
        }
    }
    frame_title(frame, h);
}

/// `Frame - [Child]` while the active child of `h` is maximized. Nothing here
/// reaches a window procedure: the texts are read and set as the windows keep
/// them.
fn frame_title(frame: u64, h: u64) {
    let s = state(h);
    if s.active == 0 || !zoomed(s.active) {
        return;
    }
    if s.title == 0 {
        let Some((own, _)) = crate::old::controls::text_of(frame) else { return };
        update(h, |s| s.title = own.into_raw());
    }
    let own = state(h).title;
    let Some((title, n)) = crate::old::controls::text_of(s.active) else { return };
    if own == 0 {
        return;
    }
    if n == 0 {
        crate::old::state::default_settext(frame, own, false);
        return;
    }
    let len = ptr::wcslen(own);
    let n = n as usize;
    let Some(text) = crate::old::proc::buf(2 * (len + n + 6) as u64) else { return };
    let out = GuestPtr::<u16>::new(text.addr());
    ptr::copy(out.addr(), own, 2 * len as u64);
    for (i, u) in [32u16, 45, 32, 91].into_iter().enumerate() {
        out.add(len + i).write(u);
    }
    ptr::copy(out.add(len + 4).addr(), title.addr(), 2 * n as u64);
    out.add(len + 4 + n).write(93);
    crate::old::state::default_settext(frame, text.addr(), false);
}

// ------------------------------------------------------------ the list of all children

const LIST_ID: u16 = 100;

/// The Select Window dialog (Learn, "Multiple Document Menus"): the chosen
/// child, 0 for none.
fn choose(h: u64) -> u64 {
    let Some(b) = crate::old::proc::buf(1024) else { return 0 };
    let mut w = crate::old::msgbox::Writer::new(b, 512);
    // WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_SETFONT | DS_MODALFRAME | DS_CENTER.
    w.dw(0x80C8_08C0);
    w.dw(0);
    w.w(3);
    for v in [0u16, 0, 170, 130, 0, 0] {
        w.w(v);
    }
    w.s("Select Window");
    w.w(8);
    w.s("MS Shell Dlg");
    // WS_CHILD | WS_VISIBLE | WS_TABSTOP, with LBS_NOTIFY | WS_VSCROLL | WS_BORDER,
    // and BS_DEFPUSHBUTTON.
    let items: [(u32, [u16; 4], u16, u16, &str); 3] = [
        (0x50A1_0001, [7, 7, 156, 92], LIST_ID, 0x83, ""),
        (0x5001_0001, [32, 108, 50, 14], 1, 0x80, "OK"),
        (0x5001_0000, [88, 108, 50, 14], 2, 0x80, "Cancel"),
    ];
    for (style, at, id, class, text) in items {
        w.align();
        w.dw(style);
        w.dw(0);
        for v in at {
            w.w(v);
        }
        w.w(id);
        w.w(0xFFFF);
        w.w(class);
        w.s(text);
        w.w(0);
    }
    let p = choose_proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    let frame = crate::old::focus::GetAncestor(narrow(h), 2);
    crate::old::dialog::modal(0, w.addr(), frame, p as usize as u64, h, false).max(0) as u64
}

pub(crate) extern "system" fn choose_proc(d: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    const LB_ADDSTRING: u32 = 0x180;
    const LB_SETCURSEL: u32 = 0x186;
    const LB_GETCURSEL: u32 = 0x188;
    const LB_GETITEMDATA: u32 = 0x199;
    const LB_SETITEMDATA: u32 = 0x19A;
    const LBN_DBLCLK: u64 = 2;
    let list = GetDlgItem(d, i32::from(LIST_ID));
    match message {
        WM_INITDIALOG => {
            let h = wide_s(lparam);
            for i in 0..count(h) {
                let w = nth(h, state(h).first, i);
                let Some((title, _)) = crate::old::controls::text_of(w) else { continue };
                let at = send(list, LB_ADDSTRING, 0, title.addr());
                send(list, LB_SETITEMDATA, at, w);
                if w == state(h).active {
                    send(list, LB_SETCURSEL, at, 0);
                }
            }
            1
        }
        WM_COMMAND => {
            let wparam = wide(wparam);
            let (id, code) = (wparam & 0xFFFF, (wparam >> 16) & 0xFFFF);
            if id == 1 || id == u64::from(LIST_ID) && code == LBN_DBLCLK {
                let at = send(list, LB_GETCURSEL, 0, 0);
                let w = if at as i32 >= 0 { send(list, LB_GETITEMDATA, at, 0) } else { 0 };
                crate::old::dialog::EndDialog(d, narrow(w));
            } else if id == 2 {
                crate::old::dialog::EndDialog(d, 0);
            } else {
                return 0;
            }
            1
        }
        _ => 0,
    }
}

// ------------------------------------------------------------ the frame

fn frame_proc(frame: u64, h: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> u64 {
    // Learn: without a client the answer is DefWindowProc's.
    if !is_client(h) {
        return default_proc(frame, message, wparam, lparam, ansi);
    }
    match message {
        WM_COMMAND => {
            let id = wparam as u32 & 0xFFFF;
            match places::command(id, state(h).first) {
                Command::Child(id) => {
                    let w = GetDlgItem(narrow(h), id as i32);
                    if w != 0 {
                        send(h, WM_MDIACTIVATE, w, 0);
                        return 0;
                    }
                }
                Command::More => {
                    let w = choose(h);
                    if w != 0 {
                        send(h, WM_MDIACTIVATE, w, 0);
                    }
                    return 0;
                }
                Command::System(id) => {
                    let a = state(h).active;
                    if a != 0 && zoomed(a) {
                        return send(a, WM_SYSCOMMAND, u64::from(id), lparam);
                    }
                }
                Command::Other => {}
            }
            default_proc(frame, message, wparam, lparam, ansi)
        }
        WM_NCACTIVATE => {
            send(h, message, wparam, lparam);
            default_proc(frame, message, wparam, lparam, ansi)
        }
        WM_SETTEXT => {
            let r = default_proc(frame, message, wparam, lparam, ansi);
            // The frame's own title is the new one.
            drop(take_title(h));
            frame_title(frame, h);
            r
        }
        WM_SETFOCUS => {
            crate::old::focus::SetFocus(narrow(h));
            0
        }
        WM_SIZE => {
            // SIZE_MINIMIZED leaves the client as it is.
            if wparam != 1 {
                let (cx, cy) = (i32::from(lparam as u16), i32::from((lparam >> 16) as u16));
                geometry::MoveWindow(narrow(h), 0, 0, cx, cy, 1);
            }
            default_proc(frame, message, wparam, lparam, ansi)
        }
        WM_MENUCHAR if wparam & 0xFFFF == u64::from(b'-') => {
            const MNC_CLOSE: u64 = 1 << 16;
            const MNC_EXECUTE: u64 = 2 << 16;
            let s = state(h);
            if s.active == 0 {
                return default_proc(frame, message, wparam, lparam, ansi);
            }
            if s.bar != 0 {
                // The child's window menu is the bar's first item.
                return MNC_EXECUTE;
            }
            crate::old::PostMessageW(narrow(s.active), WM_SYSCOMMAND, SC_KEYMENU as Ptr, narrow(u64::from(b'-')));
            MNC_CLOSE
        }
        _ => default_proc(frame, message, wparam, lparam, ansi),
    }
}

/// `LRESULT DefFrameProcW(HWND, HWND client, UINT, WPARAM, LPARAM)`.
#[unsafe(no_mangle)]
pub extern "system" fn DefFrameProcW(hwnd: SPtr, client: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    frame_proc(wide_s(hwnd), wide_s(client), message, wide(wparam), wide_s(lparam), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DefFrameProcA(hwnd: SPtr, client: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    frame_proc(wide_s(hwnd), wide_s(client), message, wide(wparam), wide_s(lparam), true)
}

// ------------------------------------------------------------ the children

fn child_proc(hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> u64 {
    let h = GetParent(narrow(hwnd));
    let default = || default_proc(hwnd, message, wparam, lparam, ansi);
    // Learn: the function "assumes that the parent window [...] was created
    // with the MDICLIENT class".
    if !is_client(h) {
        return default();
    }
    match message {
        WM_SETFOCUS | WM_CHILDACTIVATE => {
            if state(h).active != hwnd {
                activate(h, hwnd, false);
            }
            default()
        }
        WM_GETMINMAXINFO => {
            let r = default();
            if lparam != 0 {
                let m = maximized(h, hwnd);
                let info = GuestPtr::<MinMaxInfo>::new(lparam);
                field!(info, MinMaxInfo.max_position).write(Point { x: m.l, y: m.t });
                field!(info, MinMaxInfo.max_size).write(Point { x: m.r - m.l, y: m.b - m.t });
            }
            r
        }
        WM_MENUCHAR => match GetParent(narrow(h)) {
            0 => default(),
            frame => send(frame, message, wparam, lparam),
        },
        WM_CLOSE => {
            send(h, WM_MDIDESTROY, hwnd, 0);
            0
        }
        WM_SETTEXT => {
            let r = default();
            list(h, 0);
            bar(h);
            r
        }
        WM_MOVE | WM_SIZE => {
            let r = default();
            if message == WM_SIZE && state(h).active == hwnd {
                bar(h);
            }
            scroll_bars(h);
            r
        }
        WM_SYSCOMMAND => match wparam & 0xFFF0 {
            // A maximized child fills the client; it does not move.
            SC_MOVE | SC_SIZE if zoomed(hwnd) => 0,
            SC_NEXTWINDOW | SC_PREVWINDOW => {
                send(h, WM_MDINEXT, hwnd, u64::from(wparam & 0xFFF0 == SC_PREVWINDOW));
                0
            }
            SC_MAXIMIZE => {
                send(h, WM_MDIMAXIMIZE, hwnd, 0);
                0
            }
            // Its window menu, from Alt+- or the space bar.
            SC_KEYMENU => {
                let mut p = Point::default();
                geometry::ClientToScreen(narrow(hwnd), narrow(ptr::addr_of(&mut p)));
                crate::old::caption::system_menu(hwnd, p.x, p.y);
                0
            }
            _ => default(),
        },
        _ => default(),
    }
}

/// `LRESULT DefMDIChildProcW(HWND, UINT, WPARAM, LPARAM)`.
#[unsafe(no_mangle)]
pub extern "system" fn DefMDIChildProcW(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    child_proc(wide_s(hwnd), message, wide(wparam), wide_s(lparam), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DefMDIChildProcA(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    child_proc(wide_s(hwnd), message, wide(wparam), wide_s(lparam), true)
}

/// `HWND CreateMDIWindowW(LPCWSTR, LPCWSTR, DWORD, int, int, int, int, HWND
/// client, HINSTANCE, LPARAM)`. A parent that is no MDI client is
/// ERROR_NON_MDICHILD_WINDOW (inferred from the error's text).
#[unsafe(no_mangle)]
pub extern "system" fn CreateMDIWindowW(
    class: Ptr,
    title: Ptr,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: SPtr,
    instance: Ptr,
    param: SPtr,
) -> u64 {
    if crate::old::state::IsWindow(parent) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW);
        return 0;
    }
    let place = [x, y, width, height];
    create_child(wide_s(parent), wide(class), wide(title), style, 0, place, wide(instance), wide_s(param))
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateMDIWindowA(
    class: Ptr,
    title: Ptr,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: SPtr,
    instance: Ptr,
    param: SPtr,
) -> u64 {
    let (class_w, title_w) = (name_of(wide(class), true), name_of(wide(title), true));
    let c = class_w.as_ref().map_or(class, |b| narrow(b.addr()));
    let t = title_w.as_ref().map_or(0, |b| narrow(b.addr()));
    CreateMDIWindowW(c, t, style, x, y, width, height, parent, instance, param)
}

/// A name in the other character set; `None` for none, and for an atom.
fn name_of(s: u64, to_wide: bool) -> Option<HeapBlock> {
    match (s > 0xFFFF, to_wide) {
        (false, _) => None,
        (_, true) => crate::old::proc::a_to_w(s),
        (_, false) => crate::old::proc::w_to_a(s),
    }
}

/// `f` with a copy of the MDICREATESTRUCT at `m` whose names are converted to
/// ANSI (`to_ansi`) or Unicode from the other.
pub(crate) fn with_names(m: u64, to_ansi: bool, f: impl FnOnce(u64) -> u64) -> u64 {
    let mut v = GuestPtr::<MdiCreateStruct>::new(m).read();
    let class = name_of(wide(v.class), !to_ansi);
    let title = name_of(wide(v.title), !to_ansi);
    if let Some(b) = &class {
        v.class = narrow(b.addr());
    }
    if let Some(b) = &title {
        v.title = narrow(b.addr());
    }
    f(ptr::addr_of(&mut v))
}

/// `BOOL TranslateMDISysAccel(HWND client, LPMSG)`: Alt+minus opens the active
/// child's window menu, Ctrl+F4 closes it, Ctrl+F6 goes to the next one (Learn,
/// "Multiple Document Accelerators"); with Shift to the previous one, and Tab
/// for F6 (inferred). The child gets WM_SYSCOMMAND.
#[unsafe(no_mangle)]
pub extern "system" fn TranslateMDISysAccel(hwnd: SPtr, msg: Ptr) -> u32 {
    const VK_TAB: u64 = 0x09;
    const VK_F4: u64 = 0x73;
    const VK_F6: u64 = 0x75;
    const VK_SUBTRACT: u64 = 0x6D;
    const VK_OEM_MINUS: u64 = 0xBD;
    let a = state(wide_s(hwnd)).active;
    let msg = GuestPtr::<Msg>::new(wide(msg));
    if msg.is_null() || a == 0 || IsWindowEnabled(narrow(a)) == 0 {
        return 0;
    }
    let message = field!(msg, Msg.message).read();
    let key = wide(field!(msg, Msg.w_param).read());
    let down = |vk: i32| crate::old::keyboard::GetKeyState(vk) < 0;
    let (shift, control, alt) = (down(0x10), down(0x11), down(0x12));
    let (command, lparam) = match (message, key) {
        (WM_KEYDOWN, VK_F4) if control && !alt => {
            // A grey Close closes nothing.
            let menu = menu::GetSystemMenu(narrow(a), 0);
            if menu::GetMenuState(narrow(menu), SC_CLOSE as u32, 0) & 0x3 != 0 {
                return 0;
            }
            (SC_CLOSE, 0)
        }
        (WM_KEYDOWN, VK_F6 | VK_TAB) if control && !alt => (if shift { SC_PREVWINDOW } else { SC_NEXTWINDOW }, 0),
        (WM_SYSKEYDOWN, VK_SUBTRACT | VK_OEM_MINUS) if alt && !control => (SC_KEYMENU, u64::from(b'-')),
        _ => return 0,
    };
    send(a, WM_SYSCOMMAND, command, lparam);
    1
}

// ------------------------------------------------------------ arranging windows

/// `UINT ArrangeIconicWindows(HWND)`: the minimized children in rows from the
/// lower left corner; the height of a row. The desktop has none: a minimized
/// top-level window is the compositor's.
#[unsafe(no_mangle)]
pub extern "system" fn ArrangeIconicWindows(hwnd: SPtr) -> u32 {
    let h = wide_s(hwnd);
    if h != geometry::GetDesktopWindow() && crate::old::state::IsWindow(hwnd) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW);
        return 0;
    }
    let (_, cell) = icon_cell(h);
    if h != geometry::GetDesktopWindow()
        && let Some((_b, l)) = children(h)
    {
        let client = client_size(h);
        let (size, cell) = icon_cell(h);
        for (i, w) in l.iter().filter(|w| visible(*w) && iconic(*w)).enumerate() {
            set_place(w, places::icon(i, client, size, cell), PLACE_ONLY);
        }
    }
    cell.1.max(0) as u32
}

/// A minimized window's size and what it takes with its spacing:
/// SM_CXMINIMIZED, SM_CXMINSPACING and their heights.
fn icon_cell(h: u64) -> ((i32, i32), (i32, i32)) {
    let dpi = geometry::GetDpiForWindow(narrow(h)).max(96);
    let metric = |i| geometry::GetSystemMetricsForDpi(i, dpi);
    ((metric(57), metric(58)), (metric(47), metric(48)))
}

/// WM_MDITILE and WM_MDICASCADE: a maximized child is restored first; a row is
/// left free for the minimized ones.
fn arrange_children(h: u64, tile: bool, how: u32) -> u32 {
    let a = state(h).active;
    if a != 0 && zoomed(a) {
        geometry::show_window(a, SW_SHOWNORMAL, 0);
    }
    let (cx, cy) = client_size(h);
    let mut area = Rc { l: 0, t: 0, r: cx, b: cy };
    if children(h).is_some_and(|l| l.1.iter().any(iconic)) {
        let row = ArrangeIconicWindows(narrow(h)) as i32;
        if row < cy {
            area.b -= row;
        }
    }
    // Learn: in z-order; WM_MDICASCADE takes MDITILE_ZORDER for it too.
    let n = arrange(h, tile, how | places::Z_ORDER, area, 0, 0);
    scroll_bars(h);
    n
}

/// Is `w` to be arranged among the windows of `parent`?
fn arranged(w: u64, parent: u64, how: u32) -> bool {
    let same = GetParentWindow(w) == parent;
    let skipped = how & places::SKIP_DISABLED != 0 && IsWindowEnabled(narrow(w)) == 0;
    let top = style(w) & WS_CHILD == 0 && crate::old::style_of(w, GWL_EXSTYLE) & NOT_ARRANGED != 0;
    same && visible(w) && !iconic(w) && !skipped && !top
}

#[allow(non_snake_case)]
fn GetParentWindow(w: u64) -> u64 {
    crate::old::focus::GetAncestor(narrow(w), 1)
}

/// The most windows one call arranges; its answer is a WORD.
const MOST: u32 = 0xFFFF;

/// Tile or cascade windows of `parent` in `area`: the `n` at `kids`, or all.
/// A window without a sizing border keeps its size (inferred).
fn arrange(parent: u64, tile: bool, how: u32, area: Rc, kids: u64, n: u32) -> u32 {
    let desktop = parent == geometry::GetDesktopWindow();
    let all = if desktop { crate::old::focus::top_level() } else { children(parent) };
    let given = (kids != 0).then(|| GuestSlice::<SPtr>::new(GuestPtr::new(kids), n.min(MOST) as usize));
    let among = |w: u64| given.as_ref().is_none_or(|g| g.iter().any(|k| wide_s(k) == w));
    let ordered = given.is_none() || how & places::Z_ORDER != 0;
    let total = if ordered {
        all.as_ref().map_or(0, |a| a.1.iter().count())
    } else {
        given.as_ref().map_or(0, |g| g.iter().count())
    };
    let Some(list) = crate::old::proc::buf(8 * total.max(1) as u64) else {
        ptr::set_last_error(8);
        return 0;
    };
    let at = |i: usize| GuestPtr::<u64>::new(list.addr()).add(i);
    let mut n = 0;
    let mut take = |w: u64| {
        if n < total && arranged(w, parent, how) {
            at(n).write(w);
            n += 1;
        }
    };
    if ordered {
        for w in all.iter().flat_map(|a| a.1.iter()).filter(|w| among(*w)) {
            take(w);
        }
    } else if let Some(g) = &given {
        for w in g.iter() {
            take(wide_s(w));
        }
    }
    let n = n.min(MOST as usize);
    let area = Place { x: area.l, y: area.t, cx: area.r.saturating_sub(area.l), cy: area.b.saturating_sub(area.t) };
    let step = step(if desktop { 0 } else { parent });
    for i in 0..n {
        // The bottom of a stack in z-order is at the corner.
        let w = at(if !tile && ordered { n - 1 - i } else { i }).read();
        if zoomed(w) {
            geometry::show_window(w, SW_SHOWNOACTIVATE, 0);
        }
        let p = if tile {
            places::tile(i, n, area, how & places::TILE_HORIZONTAL != 0)
        } else {
            places::cascade(i, area, step)
        };
        let keep = if style(w) & WS_THICKFRAME == 0 { 0x1 } else { 0 };
        set_place(w, p, PLACE_ONLY | keep);
    }
    n as u32
}

fn arrange_windows(parent: SPtr, how: u32, rect: Ptr, n: u32, kids: Ptr, tile: bool) -> u16 {
    let desktop = geometry::GetDesktopWindow();
    let h = if parent == 0 { desktop } else { wide_s(parent) };
    if h != desktop && crate::old::state::IsWindow(parent) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW);
        return 0;
    }
    let area = if rect != 0 {
        Rc::read(wide(rect))
    } else if h == desktop {
        let mut work = Rect::default();
        // SPI_GETWORKAREA.
        geometry::SystemParametersInfoW(0x30, 0, narrow(ptr::addr_of(&mut work)), 0);
        Rc::from(work)
    } else {
        crate::old::controls::rect_of(h)
    };
    arrange(h, tile, how, area, wide(kids), n) as u16
}

/// `WORD TileWindows(HWND parent, UINT how, const RECT *, UINT, const HWND *)`.
/// Of the desktop's windows, this process's.
#[unsafe(no_mangle)]
pub extern "system" fn TileWindows(parent: SPtr, how: u32, rect: Ptr, n: u32, kids: Ptr) -> u16 {
    arrange_windows(parent, how, rect, n, kids, true)
}

/// `WORD CascadeWindows(HWND parent, UINT how, const RECT *, UINT, const HWND *)`.
#[unsafe(no_mangle)]
pub extern "system" fn CascadeWindows(parent: SPtr, how: u32, rect: Ptr, n: u32, kids: Ptr) -> u16 {
    arrange_windows(parent, how, rect, n, kids, false)
}

/// `ULONG_PTR CascadeChildWindows(HWND parent, ULONG flags)` (phnt):
/// CascadeWindows of all children in the whole client area.
#[unsafe(no_mangle)]
pub extern "system" fn CascadeChildWindows(parent: SPtr, flags: u32) -> Ptr {
    CascadeWindows(parent, flags, 0, 0, 0) as Ptr
}

/// `ULONG_PTR TileChildWindows(HWND parent, ULONG flags)` (phnt).
#[unsafe(no_mangle)]
pub extern "system" fn TileChildWindows(parent: SPtr, flags: u32) -> Ptr {
    TileWindows(parent, flags, 0, 0, 0) as Ptr
}

/// `void ScrollChildren(HWND parent, LONG message, LONG wparam)` (phnt):
/// WM_HSCROLL or WM_VSCROLL moves the children, as an MDI client's do.
#[unsafe(no_mangle)]
pub extern "system" fn ScrollChildren(parent: SPtr, message: u32, wparam: u32) {
    if matches!(message, WM_HSCROLL | WM_VSCROLL) && crate::old::state::IsWindow(parent) != 0 {
        scroll(wide_s(parent), message == WM_VSCROLL, u64::from(wparam));
    }
}
