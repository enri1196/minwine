//! Original user32 (D233–D236; M9 Task 23 D329 to D334). Window, class and queue
//! state lives behind the private bridge; window procedures are called
//! here, in guest code (`proc.rs`), with A/W conversion and Windows'
//! exception policies.
#![no_std]
#![allow(non_snake_case)]

extern crate alloc;
guest_common::explicit_allocators_only!();

mod accel;
mod broadcast;
mod caption;
mod clipboard;
mod combo;
mod controls;
mod cursor;
mod dde;
mod ddeconv;
mod ddeml;
mod desktop;
mod devnotify;
mod dialog;
mod dirlist;
mod display_config;
mod dpihost;
mod draw;
mod drawstate;
mod edit;
mod focus;
mod geometry;
mod hooks;
mod iconfile;
mod iconinfo;
mod idle;
mod imports;
mod inject;
mod keyboard;
mod layered;
mod listbox;
mod mask;
mod mdi;
mod menu;
mod meta;
mod mouse;
mod msgbox;
mod pointer;
mod proc;
mod props;
mod ptr;
mod query;
mod rawinput;
mod rect;
mod scroll;
mod settings;
mod shape;
mod shutdown;
mod state;
mod station;
mod surface;
mod tabbed;
mod text;
mod winevents;

use guest_common::field;
use imports::{self as k, HeapBlock};
use nt_types::{Ptr, SPtr, winevent as we};
use nt_types::{
    RawCall, Sysno,
    abi::{CbtCreateWnd, CreateStructW, MinMaxInfo, Msg, PaintStruct, Rect, WndClassExW, WndClassW},
    window::{self as op, CreateGeometry, MessageRecord, MoveSize, PaintRecord, record as rec, send as sf},
};
use proc::{Guard, call_proc, convert_char};
use ptr::{GuestPtr, GuestSlice};

/// One bridge call: the value and the Win32 error (0 for none).
fn call_e(operation: u32, args: &[u64]) -> (u64, u32) {
    if let Some(r) = meta::call(operation, args) {
        return r;
    }
    let mut request = op::WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != nt_types::NtStatus::SUCCESS {
        return (if operation == op::GET { u64::MAX } else { 0 }, 998);
    }
    (result.value, result.error)
}

/// One bridge call; an error becomes the thread's last error.
fn call(operation: u32, args: &[u64]) -> u64 {
    let (v, e) = call_e(operation, args);
    if e != 0 {
        ptr::set_last_error(e);
    }
    v
}

/// The record's message arm (D694), a zeroed local whose address an
/// operation takes.
type Record = MessageRecord;

/// A served sent message's id and result (D600); id 0 is none.
type Receipt = (u64, u64);
const NO_RECEIPT: Receipt = (0, 0);

fn unicode_of(r: &Record) -> bool {
    r.flags & rec::FLAG_UNICODE != 0
}

fn ansi_source(r: &Record) -> bool {
    r.flags & rec::FLAG_ANSI_SOURCE != 0
}

/// The record says the thread is in the window's DPI context already
/// (D600): entering it would change nothing.
fn same_dpi(r: &Record) -> bool {
    r.flags & rec::FLAG_SAME_DPI != 0
}

/// Run sent work (`rec::SENT`) or a callback result (`rec::CALLBACK`) the
/// bridge handed out. Sent work comes from another thread: Windows calls it
/// back from the kernel (`Guard::Fatal`). Sent work's id and result are
/// returned, for the caller's next retrieval or wait to hand in (D600).
fn serve(r: &Record) -> Receipt {
    match r.kind {
        rec::SENT => {
            // The host's own geometry work (M9 Task 25, D341) is user32's,
            // done as the system does, in the window's context (its
            // coordinates are in the window's view).
            let message = r.message as u32;
            let res = if r.hwnd == 0 {
                // A hook call addressed to this thread (M9 Task 46, D442).
                hooks::serve(message, r.wparam)
            } else if message == nt_types::window::private::DDE {
                // From another process (P13, D1316).
                dde::arrived(r.hwnd, r.wparam, r.lparam)
            } else if message == nt_types::window::private::WIN_EVENT {
                winevents::arrived(r.hwnd, r.wparam, r.lparam)
            } else if message >= nt_types::window::private::FIRST {
                in_window_context_unless(same_dpi(r), r.hwnd, || {
                    geometry::serve_private(r.hwnd, message, r.wparam, r.lparam)
                })
            } else {
                // Sent by another thread: WH_CALLWNDPROC's wParam is 0.
                hooks::around_sent(r.hwnd, message, r.wparam, r.lparam, false, ansi_source(r), |hooked| {
                    let entered = same_dpi(r) && !hooked;
                    call_window_in(
                        entered,
                        Guard::Fatal,
                        r.proc,
                        unicode_of(r),
                        r.hwnd,
                        message,
                        r.wparam,
                        r.lparam,
                        ansi_source(r),
                    )
                })
            };
            (r.extra, res)
        }
        rec::CALLBACK => {
            // SENDASYNCPROC(hwnd, msg, data, result)
            ptr::call4(r.proc, r.hwnd, r.message, r.extra, r.lparam);
            NO_RECEIPT
        }
        _ => NO_RECEIPT,
    }
}

// ------------------------------------------------------------ classes

/// WNDCLASSW/WNDCLASSA (72 bytes) to WNDCLASSEXW (80): the same fields
/// from the procedure on, `cbSize` and the style in front, `hIconSm` NULL.
/// The A form has the W form's layout (its names are pointers too).
fn class_ex(wc: u64) -> WndClassExW {
    let wc = GuestPtr::<WndClassW>::new(wc).read();
    WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        style: wc.style,
        wnd_proc: wc.wnd_proc,
        cls_extra: wc.cls_extra,
        wnd_extra: wc.wnd_extra,
        instance: wc.instance,
        icon: wc.icon,
        cursor: wc.cursor,
        background: wc.background,
        menu_name: wc.menu_name,
        class_name: wc.class_name,
        icon_sm: 0,
    }
}

fn register(ex: &mut WndClassExW, ansi: bool) -> u16 {
    let mut name_buf = None;
    if ansi {
        let name = ex.class_name;
        if name > 0xFFFF {
            name_buf = proc::a_to_w(nt_types::wide(name));
            let Some(b) = &name_buf else {
                ptr::set_last_error(8);
                return 0;
            };
            ex.class_name = nt_types::narrow(b.addr());
        }
    }
    // The class has its own copy of the menu's name (run r1, cl-get-menuname).
    let Some((menu, block)) = state::menu_name(nt_types::wide(ex.menu_name), ansi) else {
        ptr::set_last_error(8);
        return 0;
    };
    ex.menu_name = nt_types::narrow(menu);
    let atom = call(op::REGISTER, &[ptr::addr_of(ex), u64::from(ansi)]) as u16;
    drop(name_buf);
    if atom != 0 {
        block.map(HeapBlock::into_raw);
    }
    atom
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassExW(class: Ptr) -> u16 {
    let class = nt_types::wide(class);
    let at = GuestPtr::<WndClassExW>::new(class);
    if at.is_null() || field!(at, WndClassExW.cb_size).read() != size_of::<WndClassExW>() as u32 {
        // The host answers with the error.
        return call(op::REGISTER, &[class, 0]) as u16;
    }
    register(&mut at.read(), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassExA(class: Ptr) -> u16 {
    let class = nt_types::wide(class);
    let class = GuestPtr::<WndClassExW>::new(class);
    if class.is_null() || field!(class, WndClassExW.cb_size).read() != size_of::<WndClassExW>() as u32 {
        ptr::set_last_error(87);
        return 0;
    }
    // WNDCLASSEXA has WNDCLASSEXW's layout.
    register(&mut class.read(), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassW(class: Ptr) -> u16 {
    let class = nt_types::wide(class);
    if class == 0 {
        ptr::set_last_error(998);
        return 0;
    }
    register(&mut class_ex(class), false)
}

#[unsafe(no_mangle)]
pub extern "system" fn RegisterClassA(class: Ptr) -> u16 {
    let class = nt_types::wide(class);
    if class == 0 {
        ptr::set_last_error(998);
        return 0;
    }
    register(&mut class_ex(class), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterClassW(class: Ptr, instance: Ptr) -> u32 {
    let class = nt_types::wide(class);
    let instance = nt_types::wide(instance);
    call(op::UNREGISTER, &[class, instance]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn UnregisterClassA(class: Ptr, instance: Ptr) -> u32 {
    let class = nt_types::wide(class);
    let instance = nt_types::wide(instance);
    if class <= 0xFFFF {
        return UnregisterClassW(nt_types::narrow(class), nt_types::narrow(instance));
    }
    let Some(name) = proc::a_to_w(class) else { return 0 };
    call(op::UNREGISTER, &[name.addr(), instance]) as u32
}

// ------------------------------------------------------------ windows

/// The procedure of window `hwnd`: (procedure, Unicode).
fn proc_of(hwnd: u64) -> Option<(u64, bool)> {
    let mut r = Record::default();
    let (v, _) = call_e(op::PROC, &[hwnd, ptr::addr_of(&mut r)]);
    (v != 0).then(|| (r.proc, unicode_of(&r)))
}

/// [`call_proc`] for a call the system makes: the thread runs the procedure
/// in the window's DPI awareness context and gets its own back after
/// (M9 Task 25, D339).
#[allow(clippy::too_many_arguments)]
fn call_window(guard: Guard, proc: u64, unicode: bool, hwnd: u64, msg: u32, wp: u64, lp: u64, ansi: bool) -> u64 {
    call_window_in(false, guard, proc, unicode, hwnd, msg, wp, lp, ansi)
}

/// [`call_window`], with the thread in the window's DPI context already
/// when `entered`, as a record's [`same_dpi`] says (D600).
#[allow(clippy::too_many_arguments)]
fn call_window_in(
    entered: bool,
    guard: Guard,
    proc: u64,
    unicode: bool,
    hwnd: u64,
    msg: u32,
    wp: u64,
    lp: u64,
    ansi: bool,
) -> u64 {
    in_window_context_unless(entered, hwnd, || call_proc(guard, proc, unicode, hwnd, msg, wp, lp, ansi))
}

/// [`in_window_context`], or `f` alone when the thread is in the context
/// already (`entered`, D600).
fn in_window_context_unless(entered: bool, hwnd: u64, f: impl FnOnce() -> u64) -> u64 {
    if entered { f() } else { in_window_context(hwnd, f) }
}

/// `f` with the thread in window `hwnd`'s DPI awareness context.
fn in_window_context(hwnd: u64, f: impl FnOnce() -> u64) -> u64 {
    let old = call_e(op::DPI, &[nt_types::window::dpi::ENTER, hwnd]).0;
    let v = f();
    if old != 0 {
        call_e(op::DPI, &[nt_types::window::dpi::SET_THREAD, old]);
    }
    v
}

/// Send `msg` to a window of this thread as Windows' kernel does during
/// creation and destruction.
fn notify(hwnd: u64, msg: u32, wp: u64, lp: u64) -> Option<u64> {
    let (p, u) = proc_of(hwnd)?;
    let call = |_| call_window(Guard::Fatal, p, u, hwnd, msg, wp, lp, false);
    Some(hooks::around_sent(hwnd, msg, wp, lp, true, false, call))
}

/// The common creation path: CREATESTRUCTW `cs` on this stack (D235's
/// order: WM_NCCREATE, WM_CREATE; a rejection rolls back).
fn create(cs: u64) -> u64 {
    let hwnd = call(op::CREATE, &[cs]);
    if hwnd == 0 {
        return 0;
    }
    // WH_CBT's HCBT_CREATEWND before any message (M9 Task 46, D442): a
    // veto destroys the window without WM_DESTROY; the hook may move or
    // size it through the CREATESTRUCT, or place it with hwndInsertAfter.
    // Nothing else it writes there counts: WM_NCCREATE and WM_CREATE show the
    // caller's name, styles and parameter (native run 51442191743, D1093).
    let at = GuestPtr::<CreateStructW>::new(cs);
    if hooks::installed(hooks::WH_CBT) {
        let geometry = || {
            [
                field!(at, CreateStructW.cy).read(),
                field!(at, CreateStructW.cx).read(),
                field!(at, CreateStructW.y).read(),
                field!(at, CreateStructW.x).read(),
            ]
        };
        let before = geometry();
        let was = at.read();
        let mut cbt = CbtCreateWnd { lpcs: nt_types::narrow(cs), hwnd_insert_after: 0 };
        let cbt = GuestPtr::of(&mut cbt);
        if hooks::cbt(hooks::HCBT_CREATEWND, hwnd, cbt.addr()) {
            call(op::CREATE_DONE, &[hwnd, 0]);
            return 0;
        }
        let [cy, cx, y, x] = geometry();
        at.write(CreateStructW { cy, cx, y, x, ..was });
        let moved = geometry() != before;
        let after = field!(cbt, CbtCreateWnd.hwnd_insert_after).read();
        if moved || after != 0 {
            call(op::CREATE_GEOMETRY, &[hwnd, 3, cs, nt_types::wide_s(after), u64::from(moved)]);
        }
    }
    // WM_GETMINMAXINFO before WM_NCCREATE, for overlapped and sizing
    // windows, whose size it bounds (M9 Task 25, run r2 create-trace-*).
    let mut mm = MinMaxInfo::default();
    let mut rect = Rect::default();
    let mm_at = if call(op::POS_MINMAX, &[hwnd, ptr::addr_of(&mut mm)]) == 1 {
        let _ = notify(hwnd, 0x24, 0, ptr::addr_of(&mut mm));
        ptr::addr_of(&mut mm)
    } else {
        0
    };
    let mut slots = CreateGeometry { rect: ptr::addr_of(&mut rect), minmax: mm_at };
    call(op::CREATE_GEOMETRY, &[hwnd, 0, ptr::addr_of(&mut slots)]);
    match notify(hwnd, proc::WM_NCCREATE, 0, cs) {
        None => {
            // Destroyed during WM_NCCREATE.
            ptr::set_last_error(1400);
            return 0;
        }
        Some(0) => {
            // WM_NCCREATE rejection still releases the nonclient lifetime.
            let _ = notify(hwnd, 0x82, 0, 0);
            call(op::CREATE_DONE, &[hwnd, 0]);
            return 0;
        }
        Some(_) => {}
    }
    // WM_NCCALCSIZE(FALSE) of the window rectangle gives the client.
    let _ = notify(hwnd, 0x83, 0, ptr::addr_of(&mut rect));
    call(op::CREATE_GEOMETRY, &[hwnd, 1, ptr::addr_of(&mut rect)]);
    match notify(hwnd, proc::WM_CREATE, 0, cs) {
        None => {
            ptr::set_last_error(1400);
            return 0;
        }
        Some(r) if r as i64 == -1 => {
            DestroyWindow(nt_types::narrow(hwnd));
            return 0;
        }
        Some(_) => {}
    }
    let h = call(op::CREATE_DONE, &[hwnd, 1]);
    if h == 0 {
        return 0;
    }
    // WM_SIZE and WM_MOVE now, unless the window waits for its first
    // WM_WINDOWPOSCHANGED (an overlapped window, run r2).
    let mut r = MoveSize::default();
    let bits = call(op::CREATE_GEOMETRY, &[h, 2, ptr::addr_of(&mut r)]);
    if bits & nt_types::window::pos::SIZE != 0 {
        SendMessageW(nt_types::narrow(h), 0x05, nt_types::narrow(r.size_wparam), nt_types::narrow(r.size_lparam));
    }
    if bits & nt_types::window::pos::MOVE != 0 {
        SendMessageW(nt_types::narrow(h), 0x03, 0, nt_types::narrow(r.move_lparam));
    }
    // A child tells its ancestors (M9 Task 26, run r3
    // own-create-child-visible-trace: A.pnotify:0x1,101 before the show).
    if field!(at, CreateStructW.style).read() as u32 & WS_CHILD != 0 {
        parent_notify(h, 0x01);
    }
    winevents::window(we::event::CREATE, h, we::shell::WINDOW_CREATED);
    // WS_MAXIMIZE or WS_MINIMIZE, then WS_VISIBLE's ShowWindow, whose
    // WM_NCPAINT and WM_ERASEBKGND come before it returns (Task 24 run r1,
    // nobrush-trace).
    let style = field!(at, CreateStructW.style).read() as u32;
    geometry::create_states(h, style);
    // A child made visible tells of its place too (native run r2, D1419).
    const WS_VISIBLE: u32 = 0x1000_0000;
    if style & (WS_CHILD | WS_VISIBLE) == WS_CHILD | WS_VISIBLE {
        winevents::raise(we::event::LOCATION_CHANGE, h, we::objid::WINDOW);
    }
    // A window made leaves the last error 0 (Task 04 follow-up run r2,
    // created-no-nccreate).
    ptr::set_last_error(0);
    h
}

#[allow(clippy::too_many_arguments)]
fn create_struct(
    ex_style: u32,
    class: u64,
    title: u64,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: u64,
    menu: u64,
    instance: u64,
    param: u64,
) -> CreateStructW {
    CreateStructW {
        create_params: nt_types::narrow(param),
        instance: nt_types::narrow(instance),
        menu: nt_types::narrow(menu),
        hwnd_parent: nt_types::narrow(parent),
        cy: height,
        cx: width,
        y,
        x,
        style: style as i32,
        name: nt_types::narrow(title),
        class: nt_types::narrow(class),
        ex_style,
        ..CreateStructW::default()
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowExW(
    ex_style: u32,
    class: Ptr,
    title: Ptr,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: SPtr,
    menu: SPtr,
    instance: Ptr,
    param: Ptr,
) -> u64 {
    let class = nt_types::wide(class);
    let title = nt_types::wide(title);
    let parent = nt_types::wide_s(parent);
    let menu = nt_types::wide_s(menu);
    let instance = nt_types::wide(instance);
    let param = nt_types::wide(param);
    // CREATESTRUCTW stays on this Windows thread's guest stack until callbacks return.
    if ex_style & mdi::WS_EX_MDICHILD != 0 && mdi::is_client(parent) {
        let place = [x, y, width, height];
        return mdi::create_child(parent, class, title, style, ex_style, place, instance, param);
    }
    let ex_style = settings::with_layout(ex_style, parent);
    let loaded = class_menu(style, menu, class, instance);
    let mut cs = create_struct(ex_style, class, title, style, x, y, width, height, parent, loaded.0, instance, param);
    created(create(ptr::addr_of(&mut cs)), loaded)
}

/// A top-level window created without an hMenu gets its class's menu
/// (Windows documentation of WNDCLASS.lpszMenuName, M9 Task 26, D370);
/// the second value says it was loaded here.
fn class_menu(style: u32, menu: u64, class: u64, instance: u64) -> (u64, bool) {
    if style & WS_CHILD != 0 || menu != 0 {
        return (menu, false);
    }
    let error = ptr::last_error();
    let mut wc = WndClassExW { cb_size: size_of::<WndClassExW>() as u32, ..WndClassExW::default() };
    let mut loaded = 0;
    let request = [op::class::INFO, instance, class, ptr::addr_of(&mut wc), op::class::INFO_CREATE];
    if call(op::CLASS, &request) != 0 && wc.menu_name != 0 {
        loaded = menu::LoadMenuW(wc.instance, wc.menu_name);
    }
    ptr::set_last_error(error);
    (loaded, loaded != 0)
}

/// A class menu loaded for a window that was not made goes again.
fn created(hwnd: u64, loaded: (u64, bool)) -> u64 {
    if hwnd == 0 && loaded.1 {
        let error = ptr::last_error();
        menu::DestroyMenu(nt_types::narrow(loaded.0));
        ptr::set_last_error(error);
    }
    hwnd
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateWindowExA(
    ex_style: u32,
    class: Ptr,
    title: Ptr,
    style: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    parent: SPtr,
    menu: SPtr,
    instance: Ptr,
    param: Ptr,
) -> u64 {
    let class = nt_types::wide(class);
    let title = nt_types::wide(title);
    let parent = nt_types::wide_s(parent);
    let menu = nt_types::wide_s(menu);
    let instance = nt_types::wide(instance);
    let param = nt_types::wide(param);
    let class_w = if class > 0xFFFF { proc::a_to_w(class) } else { None };
    let title_w = if title != 0 { proc::a_to_w(title) } else { None };
    let c = class_w.as_ref().map_or(class, |b| b.addr());
    let t = title_w.as_ref().map_or(0, |b| b.addr());
    if ex_style & mdi::WS_EX_MDICHILD != 0 && mdi::is_client(parent) {
        let place = [x, y, width, height];
        return mdi::create_child(parent, c, t, style, ex_style, place, instance, param);
    }
    let ex_style = settings::with_layout(ex_style, parent);
    let loaded = class_menu(style, menu, c, instance);
    let mut cs = create_struct(ex_style, c, t, style, x, y, width, height, parent, loaded.0, instance, param);
    created(create(ptr::addr_of(&mut cs)), loaded)
}

const WS_CHILD: u32 = 0x4000_0000;
const WS_EX_NOPARENTNOTIFY: u32 = 0x4;
const WM_PARENTNOTIFY: u32 = 0x210;

fn style_of(hwnd: u64, index: i32) -> u32 {
    call_e(op::LONG, &[hwnd, index as i64 as u64, 0, 0, 4, 0]).0 as u32
}

/// WM_PARENTNOTIFY(`event`, the child's id) to the parent of child
/// `hwnd` unless it has WS_EX_NOPARENTNOTIFY; creation and destruction
/// tell the parent only (M9 Task 26, run r3 own-create-grandchild-trace:
/// C1.pnotify, none to A; D379).
fn parent_notify(hwnd: u64, event: u32) {
    if style_of(hwnd, -16) & WS_CHILD == 0 || style_of(hwnd, -20) & WS_EX_NOPARENTNOTIFY != 0 {
        return;
    }
    let id = call_e(op::QUERY, &[hwnd, nt_types::window::query::CONTROL_ID]).0 as u32;
    let wp = u64::from(event & 0xFFFF) | (u64::from(id & 0xFFFF) << 16);
    let p = state::GetParent(nt_types::narrow(hwnd));
    if p != 0 {
        SendMessageW(nt_types::narrow(p), WM_PARENTNOTIFY, nt_types::narrow(wp), nt_types::narrow(hwnd));
    }
}

/// A message the system sends (creation, destruction, an owner's
/// minimize): called directly for a window of this thread, sent to another
/// thread's (D366: children of other threads go with their parent).
pub(crate) fn kernel_send(hwnd: u64, msg: u32, wp: u64, lp: u64) {
    let tid = call_e(op::QUERY, &[hwnd, nt_types::window::query::THREAD]).0 as u32;
    if tid == k::GetCurrentThreadId() {
        let _ = notify(hwnd, msg, wp, lp);
    } else {
        SendMessageW(nt_types::narrow(hwnd), msg, nt_types::narrow(wp), nt_types::narrow(lp));
    }
}

/// The direct children or owned windows of `hwnd` (a snapshot): the block
/// the host wrote them into and its handles (D694).
pub(crate) fn listed(hwnd: u64, selector: u64) -> Option<(HeapBlock, GuestSlice<u64>)> {
    let n = call_e(op::RELATION, &[hwnd, selector, 0, 0]).0;
    let b = crate::proc::buf(8 * n.max(1))?;
    let m = call_e(op::RELATION, &[hwnd, selector, b.addr(), n]).0.min(n);
    let list = GuestSlice::new(GuestPtr::new(b.addr()), m as usize);
    Some((b, list))
}

/// WM_DESTROY to `hwnd` and its descendants in pre-order.
fn destroy_pre(hwnd: u64) {
    kernel_send(hwnd, 0x02, 0, 0);
    if let Some((_b, list)) = listed(hwnd, nt_types::window::relation::CHILDREN) {
        for h in list.iter() {
            destroy_pre(h);
        }
    }
}

/// WM_NCDESTROY to `hwnd`'s descendants in post-order, then to it.
fn ncdestroy_post(hwnd: u64) {
    if let Some((_b, list)) = listed(hwnd, nt_types::window::relation::CHILDREN) {
        for h in list.iter() {
            ncdestroy_post(h);
        }
    }
    kernel_send(hwnd, 0x82, 0, 0);
    winevents::destroyed(hwnd);
    pointer::destroyed(hwnd);
}

/// DestroyWindow (D366, run r3 own-destroy-owner-trace,
/// act-destroy-focus-child-trace): a child tells its parent first; the
/// window is hidden (a child with WM_SHOWWINDOW); its owned windows are
/// destroyed completely; activation and focus leave it; WM_DESTROY goes to
/// it and its descendants in pre-order, WM_NCDESTROY in post-order.
#[unsafe(no_mangle)]
pub extern "system" fn DestroyWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    // WH_CBT's HCBT_DESTROYWND first, for a window of this thread; a veto
    // keeps the window (M9 Task 46, D442).
    if hooks::installed(hooks::WH_CBT)
        && state::IsWindow(nt_types::narrow(hwnd)) != 0
        && call_e(op::QUERY, &[hwnd, nt_types::window::query::THREAD]).0 as u32 == k::GetCurrentThreadId()
        && hooks::cbt(hooks::HCBT_DESTROYWND, hwnd, 0)
    {
        return 0;
    }
    if call(op::DESTROY, &[hwnd]) == 0 {
        return 0;
    }
    let style = style_of(hwnd, -16);
    let child = style & WS_CHILD != 0 && state::GetParent(nt_types::narrow(hwnd)) != 0;
    if child {
        parent_notify(hwnd, 0x02);
    }
    // A visible window is hidden first (M9 Task 25, run r2 geometry-destroy).
    if style & 0x1000_0000 != 0 {
        if child {
            let _ = notify(hwnd, 0x18, 0, 0);
        }
        geometry::set_window_pos(hwnd, 0, 0, 0, 0, 0, 0x97, 0);
    }
    if let Some((_b, list)) = listed(hwnd, nt_types::window::relation::OWNED) {
        for h in list.iter() {
            DestroyWindow(nt_types::narrow(h));
        }
    }
    // Activation leaves the window before its WM_DESTROY (M9 Task 26, run
    // r3 act-destroy-active-trace); a focused child gives the focus to its
    // parent.
    focus::plan_of(nt_types::window::focus::LEAVE, hwnd, 0);
    // A clipboard owner renders its delayed formats (M9 Task 26, D368).
    clipboard::owner_destroying(hwnd);
    destroy_pre(hwnd);
    ncdestroy_post(hwnd);
    // The children go without an event of their own (native run r2, D1419).
    winevents::window(we::event::DESTROY, hwnd, we::shell::WINDOW_DESTROYED);
    call(op::DESTROY_DONE, &[hwnd]);
    // As CreateWindowEx: the last error is 0 (run r2, destroy).
    ptr::set_last_error(0);
    1
}

fn default_proc(hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> u64 {
    match message {
        // The window text (M9 Task 04 follow-up, D344): CREATESTRUCT's name.
        proc::WM_NCCREATE => {
            state::default_nccreate(hwnd, lparam, ansi);
            1
        }
        proc::WM_SETTEXT => {
            let v = state::default_settext(hwnd, lparam, ansi);
            caption::repaint(hwnd, None);
            if v != 0 {
                winevents::window(we::event::NAME_CHANGE, hwnd, we::shell::REDRAW);
            }
            v
        }
        proc::WM_GETTEXT => state::default_gettext(hwnd, wparam, lparam, ansi),
        0x0E => state::default_gettextlength(hwnd, ansi),
        // BeginPaint and EndPaint validate (Task 23 run r1, paint-validated).
        WM_PAINT => {
            let mut ps = [0u8; 72];
            if BeginPaint(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut ps))) != 0 {
                EndPaint(nt_types::narrow(hwnd), nt_types::narrow(ptr::addr_of(&mut ps)));
            }
            0
        }
        // WM_CLOSE's default destroys only that window (D235).
        0x10 => {
            DestroyWindow(nt_types::narrow(hwnd));
            0
        }
        // M9 Task 25 (D341, run r2): the client is the window less its
        // frame; WM_WINDOWPOSCHANGED sends WM_MOVE and WM_SIZE; a minimized
        // window may open; WM_DPICHANGED and WM_GETDPISCALEDSIZE do nothing
        // (run r3, dpichanged-*).
        0x83 => {
            geometry::default_nccalc(hwnd, lparam);
            0
        }
        0x47 => {
            geometry::default_poschanged(hwnd, lparam);
            0
        }
        0x13 => 1,
        // WM_INPUTLANGCHANGEREQUEST: the layout is taken (D407, r2
        // `dp-ilcreq`); WM_INPUTLANGCHANGE needs nothing.
        0x50 => {
            keyboard::activate(lparam, 0, hwnd);
            0
        }
        0x51 => 0,
        // IME messages (M9 Task 27, D410, D417, r3 `dp-ime*`).
        0x286 | 0x290 | 0x291 | 0x10F | 0x10D | 0x10E | 0x281 | 0x282 => {
            keyboard::default_ime(hwnd, message, wparam, lparam, ansi)
        }
        // Keys and system commands (M9 Task 27, D415).
        0x100 | 0x101 | 0x104 | 0x105 | 0x106 => keyboard::default_key(hwnd, message, wparam, lparam).unwrap_or(0),
        // WH_CBT's HCBT_SYSCOMMAND first: a veto skips the command (D442).
        0x112 if hooks::installed(hooks::WH_CBT) && hooks::cbt(hooks::HCBT_SYSCOMMAND, wparam, lparam) => 0,
        0x112 => keyboard::default_syscommand(hwnd, wparam, lparam)
            .unwrap_or_else(|| call(op::DEFAULT, &[hwnd, u64::from(message), wparam, lparam])),
        // Cursors and window icons (M9 Task 26, D369).
        0x20 => cursor::default_setcursor(hwnd, lparam),
        0x80 => cursor::default_icon(hwnd, wparam, true, lparam),
        0x7F => cursor::default_icon(hwnd, wparam, false, 0),
        // WM_CTLCOLOR*: the window text colour on the button face, or on
        // the window colour for edits and list boxes, and that brush (M9
        // Task 26, D387; Windows documentation of DefWindowProc).
        0x132..=0x138 => draw::default_ctlcolor(message, wparam),
        // WM_NCPAINT draws the menu bar (M9 Task 26, D370), a child's frame
        // and the scroll bars (D395).
        0x85 => {
            menu::paint_bar(hwnd);
            scroll::paint_nonclient(hwnd);
            0
        }
        // The scroll bars are HTVSCROLL and HTHSCROLL, and a click there
        // tracks them (D395).
        0x84 => scroll::hit_test(hwnd, lparam).unwrap_or_else(|| mouse::default_hit_test(hwnd, lparam)),
        // The mouse (M9 Task 28, D430).
        0x21 | 0x7B | 0x200 | 0x205 | 0x20A | 0x20C | 0x20E | 0x319 => {
            mouse::default_mouse(hwnd, message, wparam, lparam).unwrap_or(0)
        }
        // A press on a scroll bar is a system command first (M9 Task 28,
        // D430; r1 `C.syscmd:0xf080`), which then tracks the bar.
        0xA1 if matches!(wparam, 6 | 7) => {
            SendMessageW(nt_types::narrow(hwnd), 0x112, nt_types::narrow(0xF080 | wparam), nt_types::narrow(lparam));
            0
        }
        // A double click there is SC_VSCROLL with the hit code (0xF070 even
        // for the vertical bar, as the press's 0xF080 is), which tracks the
        // bar as a press does (M9 Task 28, D449; r5 `t-sb-win-arrow-dbl`:
        // `W.ncldbl:0x7 W.syscmd:0xf070+7 W.vscroll:1`).
        0xA3 if matches!(wparam, 6 | 7) => {
            SendMessageW(nt_types::narrow(hwnd), 0x112, nt_types::narrow(0xF070 | wparam), nt_types::narrow(lparam));
            0
        }
        // A press on the menu bar is SC_MOUSEMENU with HTMENU and the screen
        // point (M9 Task 28, D446; r4 `M.syscmd:0xf090+5`), which runs the
        // bar's loop.
        0xA1 if wparam == 5 => {
            SendMessageW(nt_types::narrow(hwnd), 0x112, nt_types::narrow(0xF090 | wparam), nt_types::narrow(lparam));
            0
        }
        // The frame of a child that user32 draws (D1314).
        0xA1 if caption::button_down(hwnd, wparam, lparam) => 0,
        0xA3 if caption::double_click(hwnd, wparam, lparam) => 0,
        0x86 => {
            // TRUE lets the change go on (Learn, WM_NCACTIVATE).
            caption::repaint(hwnd, Some(wparam != 0));
            1
        }
        // The keyboard cues' UI state (M9 Task 26, D397).
        0x127 => dialog::change_ui_state(hwnd, wparam),
        0x128 => dialog::update_ui_state(hwnd, wparam),
        0x129 => dialog::query_ui_state(hwnd),
        // WM_PRINT (D440, Learn's DefWindowProc for WM_PRINT): nothing for
        // a hidden window under PRF_CHECKVISIBLE; WM_ERASEBKGND under
        // PRF_ERASEBKGND, then WM_PRINTCLIENT under PRF_CLIENT, with the
        // DC. PRF_NONCLIENT, PRF_CHILDREN and PRF_OWNED are not drawn.
        0x317 => {
            if lparam & 0x1 != 0 && style_of(hwnd, -16) & 0x1000_0000 == 0 {
                return 0;
            }
            if lparam & 0x8 != 0 {
                SendMessageW(nt_types::narrow(hwnd), 0x14, nt_types::narrow(wparam), 0);
            }
            if lparam & 0x4 != 0 {
                SendMessageW(nt_types::narrow(hwnd), 0x318, nt_types::narrow(wparam), nt_types::narrow(lparam));
            }
            0
        }
        // WM_CANCELMODE releases the window's capture (M9 Task 26, run r3
        // cap-disable-capture-trace).
        0x1F => {
            focus::cancel_mode(hwnd);
            // And ends a menu (Windows documentation of WM_CANCELMODE).
            menu::EndMenu();
            0
        }
        _ => call(op::DEFAULT, &[hwnd, u64::from(message), wparam, lparam]),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcW(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    default_proc(hwnd, message, wparam, lparam, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DefWindowProcA(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    default_proc(hwnd, message, wparam, lparam, true)
}

/// `SW_SHOWDEFAULT`: what the program that started this one asked for.
const SW_SHOWDEFAULT: i32 = 10;

/// `STARTUPINFO.wShowWindow` where the creator gave one, else
/// `SW_SHOWDEFAULT` itself (Learn's ShowWindow, D1138).
fn default_show() -> i32 {
    use nt_types::{abi::StartupInfoW, create_process::STARTF_USESHOWWINDOW};
    let mut si = StartupInfoW::default();
    imports::GetStartupInfoW(ptr::addr_of(&mut si));
    if si.flags & STARTF_USESHOWWINDOW != 0 { i32::from(si.show_window) } else { SW_SHOWDEFAULT }
}

/// ShowWindow (M9 Task 25, run r2 sw-*): WM_SHOWWINDOW and the
/// SetWindowPos of the new state; a hidden window shown gets WM_NCPAINT and
/// WM_ERASEBKGND before it returns (Task 24 run r1, show-trace). The value
/// is 24 for a window that was visible, 0 otherwise.
#[unsafe(no_mangle)]
pub extern "system" fn ShowWindow(hwnd: SPtr, command: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let command = if command == SW_SHOWDEFAULT { default_show() } else { command };
    // WH_CBT's HCBT_MINMAX before a minimize, a maximize, or a restore of
    // a minimized or maximized window (M9 Task 46, D442): a veto leaves the
    // window as it is, and the value says whether it was visible.
    if hooks::installed(hooks::WH_CBT) && state::IsWindow(nt_types::narrow(hwnd)) != 0 {
        let changes = match command {
            2 | 3 | 6 | 7 | 11 => true,
            1 | 9 => geometry::IsIconic(nt_types::narrow(hwnd)) != 0 || geometry::IsZoomed(nt_types::narrow(hwnd)) != 0,
            _ => false,
        };
        if changes && hooks::cbt(hooks::HCBT_MINMAX, hwnd, command as u32 as u64) {
            return if state::IsWindowVisible(nt_types::narrow(hwnd)) != 0 { 24 } else { 0 };
        }
    }
    geometry::show_window(hwnd, command as u32, 0)
}

/// `BOOL AnimateWindow(HWND, DWORD ms, DWORD flags)`: the window is shown
/// (activated with AW_ACTIVATE) or, with AW_HIDE, hidden, at once: no
/// animation is played (D1139). A window that is so already fails, as Learn
/// has it.
#[unsafe(no_mangle)]
pub extern "system" fn AnimateWindow(hwnd: SPtr, _ms: u32, flags: u32) -> u32 {
    const AW_HIDE: u32 = 0x1_0000;
    const AW_ACTIVATE: u32 = 0x2_0000;
    let (hide, visible) = (flags & AW_HIDE != 0, state::IsWindowVisible(hwnd) != 0);
    if state::IsWindow(hwnd) == 0 || hide != visible {
        return 0;
    }
    // SW_HIDE, SW_SHOW, SW_SHOWNA.
    ShowWindow(
        hwnd,
        if hide {
            0
        } else if flags & AW_ACTIVATE != 0 {
            5
        } else {
            8
        },
    );
    1
}

/// `BOOL CloseWindow(HWND hWnd)` (M11, D993): minimizes the window and does
/// not destroy it (Learn), as ShowWindow's SW_MINIMIZE does. TRUE for a
/// window; for a handle that is no window FALSE with
/// ERROR_INVALID_WINDOW_HANDLE (inferred: no native run observes it).
#[unsafe(no_mangle)]
pub extern "system" fn CloseWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    if state::IsWindow(nt_types::narrow(hwnd)) == 0 {
        ptr::set_last_error(ERROR_INVALID_WINDOW_HANDLE);
        return 0;
    }
    ShowWindow(nt_types::narrow(hwnd), SW_MINIMIZE);
    1
}

const ERROR_INVALID_WINDOW_HANDLE: u32 = 1400;
const SW_MINIMIZE: i32 = 6;

#[unsafe(no_mangle)]
pub extern "system" fn IsWindowUnicode(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    call_e(op::IS_UNICODE, &[hwnd]).0 as u32
}

fn call_window_proc(prev: u64, hwnd: u64, message: u32, wparam: u64, lparam: u64, ansi: bool) -> u64 {
    if prev == 0 {
        return 0;
    }
    let mut r = Record::default();
    let (v, _) = call_e(op::CALL_PROC, &[prev, ptr::addr_of(&mut r)]);
    // In the window's DPI context, a procedure handle or not (M9 Task 25,
    // run r5 proc-ctx-*-callwindowproc).
    in_window_context(hwnd, || {
        if v != 0 {
            call_proc(Guard::None, r.proc, unicode_of(&r), hwnd, message, wparam, lparam, ansi)
        } else {
            // A procedure, not a handle: called as it is (run r1,
            // aw-callproc-w-direct-a).
            ptr::call4(prev, hwnd, u64::from(message), wparam, lparam)
        }
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn CallWindowProcW(prev: Ptr, hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let prev = nt_types::wide(prev);
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    call_window_proc(prev, hwnd, message, wparam, lparam, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn CallWindowProcA(prev: Ptr, hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let prev = nt_types::wide(prev);
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    call_window_proc(prev, hwnd, message, wparam, lparam, true)
}

// ------------------------------------------------------------ longs

/// The bytes a `Get`/`SetWindowLongPtr` or `ClassLongPtr` call moves: a
/// pointer. The host takes 8 for every index that names a value of its own
/// (a negative one) and the caller's pointer size for the extra bytes.
pub(crate) fn ptr_width(index: i32) -> u64 {
    if cfg!(target_arch = "x86") && index >= 0 { 4 } else { 8 }
}

/// The bytes a `Get`/`SetWindowLong` or `ClassLong` call moves: 4; in the
/// 32-bit user32, where these are the only form, as [`ptr_width`].
pub(crate) fn long_width(index: i32) -> u64 {
    if cfg!(target_arch = "x86") { ptr_width(index) } else { 4 }
}

fn long(hwnd: u64, index: i32, set: bool, value: u64, width: u64, ansi: bool) -> u64 {
    // A style change is announced with WM_STYLECHANGING, which may alter
    // it, and WM_STYLECHANGED (M9 Task 25, run r2 fs-style-trace).
    if set && (index == -16 || index == -20) {
        let (old, e) = call_e(op::LONG, &[hwnd, index as u64, 0, 0, 4, u64::from(ansi)]);
        if e == 0 {
            let mut ss = [(old as u32) as u64 | (value << 32)];
            let _ = notify(hwnd, 0x7C, index as i64 as u64, ptr::addr_of(&mut ss));
            let new = ss[0] >> 32;
            let r = call(op::LONG, &[hwnd, index as u64, 1, new, width, u64::from(ansi)]);
            let _ = notify(hwnd, 0x7D, index as i64 as u64, ptr::addr_of(&mut ss));
            return r;
        }
    }
    call(op::LONG, &[hwnd, index as u64, u64::from(set), value, width, u64::from(ansi)])
}

fn class_long(hwnd: u64, index: i32, width: u64, ansi: bool) -> u64 {
    let value = call(op::CLASS_LONG, &[hwnd, index as u64, 0, 0, width, u64::from(ansi)]);
    if index == state::GCLP_MENUNAME { state::menu_name_for(value, ansi) } else { value }
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "system" fn GetWindowLongPtrW(hwnd: u64, index: i32) -> u64 {
    long(hwnd, index, false, 0, ptr_width(index), false)
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "system" fn GetWindowLongPtrA(hwnd: u64, index: i32) -> u64 {
    long(hwnd, index, false, 0, ptr_width(index), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowLongW(hwnd: SPtr, index: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    long(hwnd, index, false, 0, long_width(index), false) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetWindowLongA(hwnd: SPtr, index: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    long(hwnd, index, false, 0, long_width(index), true) as u32
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "system" fn SetWindowLongPtrW(hwnd: u64, index: i32, value: u64) -> u64 {
    long(hwnd, index, true, value, ptr_width(index), false)
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "system" fn SetWindowLongPtrA(hwnd: u64, index: i32, value: u64) -> u64 {
    long(hwnd, index, true, value, ptr_width(index), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowLongW(hwnd: SPtr, index: i32, value: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    long(hwnd, index, true, u64::from(value), long_width(index), false) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn SetWindowLongA(hwnd: SPtr, index: i32, value: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    long(hwnd, index, true, u64::from(value), long_width(index), true) as u32
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "system" fn GetClassLongPtrW(hwnd: u64, index: i32) -> u64 {
    class_long(hwnd, index, ptr_width(index), false)
}

// The 32-bit user32 does not export it: its programs use the `Long` form.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "system" fn GetClassLongPtrA(hwnd: u64, index: i32) -> u64 {
    class_long(hwnd, index, ptr_width(index), true)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassLongW(hwnd: SPtr, index: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    class_long(hwnd, index, long_width(index), false) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClassLongA(hwnd: SPtr, index: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    class_long(hwnd, index, long_width(index), true) as u32
}

// ------------------------------------------------------------ posting

#[unsafe(no_mangle)]
pub extern "system" fn PostMessageW(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    // P13 (D1316): atoms and global memory do not go to another process.
    if ::dde::is_dde(message)
        && let Some(sent) = dde::posted_elsewhere(hwnd, message, wparam, lparam)
    {
        return u32::from(sent);
    }
    call(op::POST, &[hwnd, u64::from(message), wparam, lparam]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PostMessageA(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    // Queues hold Unicode characters; GetMessageA converts back.
    PostMessageW(
        nt_types::narrow(hwnd),
        message,
        nt_types::narrow(convert_char(message, wparam, false)),
        nt_types::narrow(lparam),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn PostThreadMessageW(thread: u32, message: u32, wparam: Ptr, lparam: SPtr) -> u32 {
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    call(op::POST_THREAD, &[u64::from(thread), u64::from(message), wparam, lparam]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PostThreadMessageA(thread: u32, message: u32, wparam: Ptr, lparam: SPtr) -> u32 {
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    PostThreadMessageW(
        thread,
        message,
        nt_types::narrow(convert_char(message, wparam, false)),
        nt_types::narrow(lparam),
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn PostQuitMessage(code: i32) {
    let _ = call(op::QUIT, &[code as u32 as u64]);
}

// ------------------------------------------------------------ retrieval

/// GetMessage/PeekMessage: serve sent work and callback results until a
/// message (or, for PeekMessage, nothing) is found.
fn retrieve(msg: u64, hwnd: u64, min: u32, max: u32, flags: u32, get: bool, ansi: bool) -> u64 {
    let operation = if get { op::GET } else { op::PEEK };
    let remove = get || flags & 1 != 0;
    // GetMessage tells WH_FOREGROUNDIDLE before it waits (D442).
    // The first wait also ends WaitForInputIdle (D1201).
    let idle_hook = || get && (hooks::installed(hooks::WH_FOREGROUNDIDLE) || idle::untold());
    let mut idle = idle_hook();
    let mut receipt = NO_RECEIPT;
    loop {
        let mut r = Record::default();
        let (v, e) = call_e(
            operation,
            &[
                msg,
                hwnd,
                u64::from(min),
                u64::from(max),
                u64::from(flags),
                ptr::addr_of(&mut r),
                u64::from(idle),
                receipt.0,
                receipt.1,
            ],
        );
        receipt = NO_RECEIPT;
        if e != 0 {
            ptr::set_last_error(e);
            return v;
        }
        match r.kind {
            rec::SENT | rec::CALLBACK => {
                receipt = serve(&r);
                idle = idle_hook();
            }
            rec::IDLE => {
                idle = false;
                idle::tell();
                if hooks::installed(hooks::WH_FOREGROUNDIDLE) {
                    foreground_idle();
                }
            }
            // The caret's blink: user32's own timer (M9 Task 26, D369).
            rec::CARET => cursor::caret_blink(),
            // A pointer record: hit test, activation, WM_SETCURSOR (M9
            // Task 28, D430), then retrieve again.
            rec::POINTER => mouse::complete(&r),
            rec::MESSAGE_KIND => {
                // WH_KEYBOARD or WH_MOUSE for hardware input, then
                // WH_GETMESSAGE, which may change the MSG (D442).
                if hooks::input_blocked(msg, &r, remove) {
                    continue;
                }
                if hooks::installed(hooks::WH_GETMESSAGE) {
                    hooks::call(hooks::WH_GETMESSAGE, hooks::HC_ACTION, u64::from(remove), msg);
                }
                if ansi {
                    let p = GuestPtr::<Msg>::new(msg);
                    let m = field!(p, Msg.message).read();
                    let wp = field!(p, Msg.w_param).read();
                    field!(p, Msg.w_param).write(nt_types::narrow(convert_char(m, nt_types::wide(wp), true)));
                }
                return v;
            }
            _ => {
                if v == 0 && !get {
                    idle::tell();
                }
                return v;
            }
        }
    }
}

/// WH_FOREGROUNDIDLE when this thread is the foreground thread (Learn,
/// ForegroundIdleProc: "the foreground thread is about to become idle").
fn foreground_idle() {
    let fg = focus::GetForegroundWindow();
    if fg != 0 && call_e(op::QUERY, &[fg, nt_types::window::query::THREAD]).0 as u32 == k::GetCurrentThreadId() {
        hooks::call(hooks::WH_FOREGROUNDIDLE, hooks::HC_ACTION, 0, 0);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn PeekMessageW(msg: Ptr, hwnd: SPtr, min: u32, max: u32, flags: u32) -> u32 {
    let msg = nt_types::wide(msg);
    let hwnd = nt_types::wide_s(hwnd);
    retrieve(msg, hwnd, min, max, flags, false, false) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn PeekMessageA(msg: Ptr, hwnd: SPtr, min: u32, max: u32, flags: u32) -> u32 {
    let msg = nt_types::wide(msg);
    let hwnd = nt_types::wide_s(hwnd);
    retrieve(msg, hwnd, min, max, flags, false, true) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageW(msg: Ptr, hwnd: SPtr, min: u32, max: u32) -> i32 {
    let msg = nt_types::wide(msg);
    let hwnd = nt_types::wide_s(hwnd);
    retrieve(msg, hwnd, min, max, 1, true, false) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageA(msg: Ptr, hwnd: SPtr, min: u32, max: u32) -> i32 {
    let msg = nt_types::wide(msg);
    let hwnd = nt_types::wide_s(hwnd);
    retrieve(msg, hwnd, min, max, 1, true, true) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn TranslateMessage(msg: Ptr) -> u32 {
    let msg = nt_types::wide(msg);
    // A NULL or bad MSG faults in the caller, as on Windows (r2
    // `tm-null-exception`). black_box keeps the read: its value is unused.
    core::hint::black_box(field!(GuestPtr::<Msg>::new(msg), Msg.message).read());
    call(op::TRANSLATE, &[msg]) as u32
}

fn dispatch(msg: u64, ansi: bool) -> u64 {
    if msg == 0 {
        ptr::set_last_error(998);
        return 0;
    }
    let p = GuestPtr::<Msg>::new(msg);
    let (hwnd, message, wp, lp, time) = (
        field!(p, Msg.hwnd).read(),
        field!(p, Msg.message).read(),
        field!(p, Msg.w_param).read(),
        field!(p, Msg.l_param).read(),
        field!(p, Msg.time).read(),
    );
    let mut r = Record::default();
    let (_, e) = call_e(
        op::DISPATCH,
        &[nt_types::wide_s(hwnd), u64::from(message), nt_types::wide(wp), nt_types::wide(lp), ptr::addr_of(&mut r)],
    );
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    match r.kind {
        // TIMERPROC(hwnd, WM_TIMER, id, time); an exception is swallowed.
        rec::TIMER => proc::call4(
            station::timer_guard(),
            r.proc,
            nt_types::wide_s(hwnd),
            u64::from(message),
            nt_types::wide(wp),
            u64::from(time),
        ),
        rec::LOCAL => call_window_in(
            same_dpi(&r),
            Guard::None,
            r.proc,
            unicode_of(&r),
            nt_types::wide_s(hwnd),
            message,
            nt_types::wide(wp),
            nt_types::wide(lp),
            ansi,
        ),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DispatchMessageW(msg: Ptr) -> u64 {
    let msg = nt_types::wide(msg);
    dispatch(msg, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DispatchMessageA(msg: Ptr) -> u64 {
    let msg = nt_types::wide(msg);
    dispatch(msg, true)
}

// ------------------------------------------------------------ sending

/// A send of any kind: `Some(result)`, or `None` with the last error set
/// (or, for SendMessageTimeout's unknown flags, unset).
#[allow(clippy::too_many_arguments)]
fn send(
    hwnd: u64,
    message: u32,
    wp: u64,
    lp: u64,
    kind: u64,
    smto: u32,
    timeout: u32,
    cb: u64,
    data: u64,
    ansi: bool,
) -> Option<u64> {
    // P13 (D1316): WM_DDE_INITIATE and its answer to another process.
    if ::dde::is_dde(message)
        && let Some(answer) = dde::sent(hwnd, message, wp, lp, kind, smto, timeout)
    {
        return answer;
    }
    let flags = u64::from(ansi) | (kind << sf::KIND_SHIFT) | (u64::from(smto) << sf::SMTO_SHIFT);
    let mut r = Record::default();
    let (v, e) = call_e(
        op::SEND,
        &[hwnd, u64::from(message), wp, lp, flags, u64::from(timeout), cb, data, ptr::addr_of(&mut r)],
    );
    if e != 0 {
        ptr::set_last_error(e);
        return None;
    }
    match r.kind {
        rec::LOCAL => {
            let result = hooks::around_sent(hwnd, message, wp, lp, true, ansi, |hooked| {
                let entered = same_dpi(&r) && !hooked;
                call_window_in(entered, Guard::None, r.proc, unicode_of(&r), hwnd, message, wp, lp, ansi)
            });
            // A callback send to this thread calls back at once (run r1,
            // send-callback-same-order).
            if kind == sf::CALLBACK && cb != 0 {
                ptr::call4(cb, hwnd, u64::from(message), data, result);
            }
            Some(result)
        }
        rec::QUEUED => Some(0),
        rec::PENDING => wait_reply(r.extra, r.lparam, r.flags),
        _ => (v != 0).then_some(0),
    }
}

/// Wait for send `id`'s reply, serving sent work and callback results
/// meanwhile (not under SMTO_BLOCK, which the bridge applies).
fn wait_reply(id: u64, deadline: u64, block: u64) -> Option<u64> {
    let mut receipt = NO_RECEIPT;
    loop {
        let mut r = Record::default();
        let (_, e) = call_e(op::SEND_WAIT, &[id, deadline, block, ptr::addr_of(&mut r), receipt.0, receipt.1]);
        if e != 0 {
            ptr::set_last_error(e);
            return None;
        }
        match r.kind {
            rec::DONE => return Some(r.extra),
            rec::SENT | rec::CALLBACK => receipt = serve(&r),
            _ => return None,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageW(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    send(hwnd, message, wparam, lparam, sf::SYNC, 0, 0, 0, 0, false).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageA(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    send(hwnd, message, wparam, lparam, sf::SYNC, 0, 0, 0, 0, true).unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn send_timeout(hwnd: u64, message: u32, wp: u64, lp: u64, flags: u32, timeout: u32, result: u64, ansi: bool) -> u64 {
    match send(hwnd, message, wp, lp, sf::TIMEOUT, flags, timeout, 0, 0, ansi) {
        Some(r) => {
            if result != 0 {
                ptr::write_ptr(result, r);
            }
            1
        }
        None => {
            if result != 0 && flags & !0x2B == 0 {
                ptr::write_ptr(result, 0);
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageTimeoutW(
    hwnd: SPtr,
    message: u32,
    wparam: Ptr,
    lparam: SPtr,
    flags: u32,
    timeout: u32,
    result: Ptr,
) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    let result = nt_types::wide(result);
    send_timeout(hwnd, message, wparam, lparam, flags, timeout, result, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageTimeoutA(
    hwnd: SPtr,
    message: u32,
    wparam: Ptr,
    lparam: SPtr,
    flags: u32,
    timeout: u32,
    result: Ptr,
) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    let result = nt_types::wide(result);
    send_timeout(hwnd, message, wparam, lparam, flags, timeout, result, true)
}

#[unsafe(no_mangle)]
pub extern "system" fn SendNotifyMessageW(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    u32::from(send(hwnd, message, wparam, lparam, sf::NOTIFY, 0, 0, 0, 0, false).is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn SendNotifyMessageA(hwnd: SPtr, message: u32, wparam: Ptr, lparam: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    u32::from(send(hwnd, message, wparam, lparam, sf::NOTIFY, 0, 0, 0, 0, true).is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageCallbackW(
    hwnd: SPtr,
    message: u32,
    wparam: Ptr,
    lparam: SPtr,
    callback: Ptr,
    data: Ptr,
) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    let callback = nt_types::wide(callback);
    let data = nt_types::wide(data);
    u32::from(send(hwnd, message, wparam, lparam, sf::CALLBACK, 0, 0, callback, data, false).is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn SendMessageCallbackA(
    hwnd: SPtr,
    message: u32,
    wparam: Ptr,
    lparam: SPtr,
    callback: Ptr,
    data: Ptr,
) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let wparam = nt_types::wide(wparam);
    let lparam = nt_types::wide_s(lparam);
    let callback = nt_types::wide(callback);
    let data = nt_types::wide(data);
    u32::from(send(hwnd, message, wparam, lparam, sf::CALLBACK, 0, 0, callback, data, true).is_some())
}

#[unsafe(no_mangle)]
pub extern "system" fn ReplyMessage(result: SPtr) -> u32 {
    let result = nt_types::wide_s(result);
    call_e(op::REPLY, &[result]).0 as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn InSendMessageEx(_reserved: Ptr) -> u32 {
    let _reserved = nt_types::wide(_reserved);
    call_e(op::IN_SEND, &[]).0 as u32
}

/// TRUE while processing a message another thread sent with SendMessage
/// or SendMessageTimeout (ISMEX_SEND).
#[unsafe(no_mangle)]
pub extern "system" fn InSendMessage() -> u32 {
    u32::from(InSendMessageEx(0) & 1 != 0)
}

// ------------------------------------------------------------ waits

const WAIT_FAILED: u32 = u32::MAX;
const STATUS_USER_APC: u32 = 0xC0;
const STATUS_ALERTED: u32 = 0x101;
const STATUS_TIMEOUT: u32 = 0x102;

#[unsafe(no_mangle)]
pub extern "system" fn MsgWaitForMultipleObjectsEx(count: u32, handles: Ptr, ms: u32, mask: u32, flags: u32) -> u32 {
    let handles = nt_types::wide(handles);
    let (v, e) = call_e(op::MSGWAIT, &[u64::from(count), handles, u64::from(ms), u64::from(mask), u64::from(flags)]);
    if e != 0 {
        ptr::set_last_error(e);
        return WAIT_FAILED;
    }
    let s = v as u32;
    match s {
        // WAIT_OBJECT_0 + i (the queue at i == count) and WAIT_ABANDONED_0 + i.
        _ if s <= count || (0x80..=0x80 + count).contains(&s) => s,
        STATUS_USER_APC => {
            // Queued user APCs run before the call returns (D245, D249).
            k::NtTestAlert();
            0xC0
        }
        STATUS_ALERTED => 0xC0,
        STATUS_TIMEOUT => 258,
        _ => {
            ptr::set_last_error(k::RtlNtStatusToDosError(s));
            WAIT_FAILED
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn MsgWaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32, mask: u32) -> u32 {
    let handles = nt_types::wide(handles);
    MsgWaitForMultipleObjectsEx(count, nt_types::narrow(handles), ms, mask, if all != 0 { 1 } else { 0 })
}

/// Wait for new input (any `QS_ALLINPUT` kind).
#[unsafe(no_mangle)]
pub extern "system" fn WaitMessage() -> u32 {
    u32::from(MsgWaitForMultipleObjectsEx(0, 0, u32::MAX, 0x1CFF, 0) != WAIT_FAILED)
}

#[unsafe(no_mangle)]
pub extern "system" fn GetQueueStatus(flags: u32) -> u32 {
    call(op::QUEUE_STATUS, &[u64::from(flags)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetInputState() -> u32 {
    call(op::INPUT_STATE, &[]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageTime() -> i32 {
    call(op::MESSAGE_INFO, &[0]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessagePos() -> u32 {
    call(op::MESSAGE_INFO, &[1]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetMessageExtraInfo() -> u64 {
    call(op::MESSAGE_INFO, &[2])
}

/// `LPARAM SetMessageExtraInfo(LPARAM lParam)`: the thread's value, which
/// GetMessageExtraInfo answers until the next message; the one before.
#[unsafe(no_mangle)]
pub extern "system" fn SetMessageExtraInfo(value: SPtr) -> u64 {
    call(op::MESSAGE_INFO, &[3, nt_types::wide_s(value)])
}

/// `void SetLastErrorEx(DWORD dwErrCode, DWORD dwType)`: SetLastError; the
/// type is ignored (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SetLastErrorEx(error: u32, _kind: u32) {
    ptr::set_last_error(error);
}

// ------------------------------------------------------------ timers

#[unsafe(no_mangle)]
pub extern "system" fn SetTimer(hwnd: SPtr, id: Ptr, elapse: u32, proc: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let id = nt_types::wide(id);
    let proc = nt_types::wide(proc);
    call(op::SET_TIMER, &[hwnd, id, u64::from(elapse), proc])
}

/// `UINT_PTR SetCoalescableTimer(HWND, UINT_PTR id, UINT elapse, TIMERPROC,
/// ULONG tolerance)` (D1314): SetTimer, which may fire up to `tolerance` later
/// to save power. Here it fires on time, which every tolerance allows. Learn:
/// a tolerance past 0x7FFFFFF5 other than TIMERV_NO_COALESCING, or a sum past
/// 0x7FFFFFFF, is ERROR_INVALID_PARAMETER.
#[unsafe(no_mangle)]
pub extern "system" fn SetCoalescableTimer(hwnd: SPtr, id: Ptr, elapse: u32, proc: Ptr, tolerance: u32) -> u64 {
    const NO_COALESCING: u32 = u32::MAX;
    const LONGEST: u32 = 0x7FFF_FFFF;
    let most = LONGEST - 10;
    if tolerance != NO_COALESCING
        && (tolerance > most || elapse.checked_add(tolerance).is_none_or(|t| tolerance != 0 && t > LONGEST))
    {
        ptr::set_last_error(87);
        return 0;
    }
    SetTimer(hwnd, id, elapse, proc)
}

#[unsafe(no_mangle)]
pub extern "system" fn KillTimer(hwnd: SPtr, id: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let id = nt_types::wide(id);
    call(op::KILL_TIMER, &[hwnd, id]) as u32
}

guest_common::dll_entry!(dll_main);

/// user32's DllMain: at process attach it registers its system classes
/// (M9 Task 26, D371, D386).
extern "system" fn dll_main(instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    let instance = nt_types::wide(instance);
    let _reserved = nt_types::wide(_reserved);
    if reason == 1 {
        state::set_module(instance);
        menu::register_system_classes(instance);
    }
    1
}
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// ------------------------------------------------------------ painting (M9 Task 24, D336)

const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_NCPAINT: u32 = 0x85;
const RDW_INVALIDATE: u32 = 0x1;
const RDW_ERASE: u32 = 0x4;
const RDW_VALIDATE: u32 = 0x8;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const RDW_NOCHILDREN: u32 = 0x40;
const RDW_ALLCHILDREN: u32 = 0x80;
const RDW_UPDATENOW: u32 = 0x100;
const RDW_ERASENOW: u32 = 0x200;

/// A pending WM_NCPAINT and background erase, sent now to a window of this
/// thread (Windows sends them from the kernel: `notify`'s guard).
fn erase_now(hwnd: u64) {
    let mut r = PaintRecord::default();
    let (ok, _) = call_e(op::ERASE_NOW, &[hwnd, ptr::addr_of(&mut r)]);
    if ok == 0 {
        return;
    }
    if r.ncpaint != 0 {
        let _ = notify(hwnd, WM_NCPAINT, 1, 0);
    }
    if r.hdc != 0 {
        let erased = notify(hwnd, WM_ERASEBKGND, r.hdc, 0).is_some_and(|v| v != 0);
        call_e(op::ERASE_DONE, &[hwnd, r.hdc, u64::from(erased)]);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetClientRect(hwnd: SPtr, rect: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    call(op::CLIENT_RECT, &[hwnd, rect]) as u32
}

/// GetDC: GetDCEx's client DC with the clipping the window's styles and
/// its class's CS_PARENTDC give (M9 Task 46, D443).
#[unsafe(no_mangle)]
pub extern "system" fn GetDC(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::GET_DC, &[hwnd, 0, 0, 1])
}

/// GetWindowDC: GetDCEx's window DC (DCX_WINDOW) with the styles' clipping.
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowDC(hwnd: SPtr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    call(op::GET_DC, &[hwnd, DCX_WINDOW, 0, 1])
}

/// GetDCEx (D443): the DCX_* flags choose the DC and its clipping; under
/// DCX_INTERSECTRGN or DCX_EXCLUDERGN the system owns `hrgn` once the call
/// succeeds and deletes it when the DC is released.
#[unsafe(no_mangle)]
pub extern "system" fn GetDCEx(hwnd: SPtr, hrgn: SPtr, flags: u32) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let hrgn = nt_types::wide_s(hrgn);
    call(op::GET_DC, &[hwnd, u64::from(flags), hrgn, 0])
}

const DCX_WINDOW: u64 = 0x1;

#[unsafe(no_mangle)]
pub extern "system" fn ReleaseDC(hwnd: SPtr, hdc: SPtr) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let hdc = nt_types::wide_s(hdc);
    call(op::RELEASE_DC, &[hwnd, hdc]) as i32
}

/// BeginPaint: the host takes the update region and gives a DC clipped to
/// it; WM_NCPAINT (after RDW_FRAME) and WM_ERASEBKGND follow here, and a
/// background nobody erased sets fErase (run r1, nobrush-ps).
#[unsafe(no_mangle)]
pub extern "system" fn BeginPaint(hwnd: SPtr, ps: Ptr) -> u64 {
    let hwnd = nt_types::wide_s(hwnd);
    let ps = nt_types::wide(ps);
    // The caret is erased before its window paints (D369).
    cursor::caret_before_paint(hwnd);
    let mut r = PaintRecord::default();
    let hdc = call(op::BEGIN_PAINT, &[hwnd, ps, ptr::addr_of(&mut r)]);
    if hdc == 0 {
        return 0;
    }
    if r.ncpaint != 0 {
        let _ = notify(hwnd, WM_NCPAINT, 1, 0);
    }
    if (r.erase != 0 && notify(hwnd, WM_ERASEBKGND, hdc, 0) == Some(0)) || r.unerased != 0 {
        field!(GuestPtr::<PaintStruct>::new(ps), PaintStruct.erase).write(1);
    }
    hdc
}

/// EndPaint answers TRUE; a DC it cannot release leaves the error (run r1,
/// endpaint-zero-ps: ERROR_DC_NOT_FOUND).
#[unsafe(no_mangle)]
pub extern "system" fn EndPaint(hwnd: SPtr, ps: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let ps = nt_types::wide(ps);
    let (_, e) = call_e(op::END_PAINT, &[hwnd, ps]);
    if e != 0 {
        ptr::set_last_error(e);
    }
    1
}

/// InvalidateRect answers TRUE even for a window that does not exist,
/// with ERROR_INVALID_WINDOW_HANDLE (run r1, invalidate-invalid-hwnd).
#[unsafe(no_mangle)]
pub extern "system" fn InvalidateRect(hwnd: SPtr, rect: Ptr, erase: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    let flags = RDW_INVALIDATE | if erase != 0 { RDW_ERASE } else { 0 };
    let (v, e) = call_e(op::INVALIDATE, &[hwnd, rect, 0, u64::from(flags)]);
    if e != 0 {
        ptr::set_last_error(e);
        return u32::from(e == 1400);
    }
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn ValidateRect(hwnd: SPtr, rect: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    call(op::INVALIDATE, &[hwnd, rect, 0, u64::from(RDW_VALIDATE)]) as u32
}

/// InvalidateRgn (M9 Task 46, D443): `hrgn` in client coordinates joins
/// the update region (NULL: the whole client), children as InvalidateRect
/// takes them; the answer is always nonzero (Learn), an error is only the
/// last error.
#[unsafe(no_mangle)]
pub extern "system" fn InvalidateRgn(hwnd: SPtr, hrgn: SPtr, erase: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let hrgn = nt_types::wide_s(hrgn);
    let flags = RDW_INVALIDATE | if erase != 0 { RDW_ERASE } else { 0 };
    let (_, e) = call_e(op::INVALIDATE, &[hwnd, 0, hrgn, u64::from(flags)]);
    if e != 0 {
        ptr::set_last_error(e);
    }
    1
}

/// ValidateRgn (D443): `hrgn` in client coordinates leaves the update
/// region (NULL: all of it).
#[unsafe(no_mangle)]
pub extern "system" fn ValidateRgn(hwnd: SPtr, hrgn: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let hrgn = nt_types::wide_s(hrgn);
    call(op::INVALIDATE, &[hwnd, 0, hrgn, u64::from(RDW_VALIDATE)]) as u32
}

/// The messages RDW_ERASENOW and RDW_UPDATENOW (`flags`) are for, sent now
/// to `hwnd` and then to its children in z-order: with RDW_ALLCHILDREN,
/// without RDW_NOCHILDREN if the window does not clip its children (Learn,
/// RedrawWindow; D1141).
fn update_now(hwnd: u64, flags: u32) {
    if flags & RDW_ERASENOW != 0 {
        erase_now(hwnd);
    }
    if flags & RDW_UPDATENOW != 0 && call_e(op::PAINT_PENDING, &[hwnd]).0 != 0 {
        SendMessageW(nt_types::narrow(hwnd), WM_PAINT, 0, 0);
    }
    let children = flags & RDW_ALLCHILDREN != 0
        || flags & RDW_NOCHILDREN == 0 && GetWindowLongW(nt_types::narrow(hwnd), -16) & WS_CLIPCHILDREN == 0;
    if children {
        focus::own_children(hwnd, |child| update_now(child, flags));
    }
}

/// UpdateWindow sends WM_PAINT now if the update region is not empty, and
/// to the children that have one (D1141: not documented; Wine and ReactOS
/// agree on it).
#[unsafe(no_mangle)]
pub extern "system" fn UpdateWindow(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let (_, e) = call_e(op::PAINT_PENDING, &[hwnd]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    update_now(hwnd, RDW_UPDATENOW | RDW_ALLCHILDREN);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn RedrawWindow(hwnd: SPtr, rect: Ptr, region: SPtr, flags: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    let region = nt_types::wide_s(region);
    let (_, e) = call_e(op::INVALIDATE, &[hwnd, rect, region, u64::from(flags)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    if hwnd != 0 && flags & (RDW_ERASENOW | RDW_UPDATENOW) != 0 {
        // An update erases too.
        update_now(hwnd, flags | RDW_ERASENOW);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn GetUpdateRect(hwnd: SPtr, rect: Ptr, erase: u32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let rect = nt_types::wide(rect);
    if erase != 0 {
        erase_now(hwnd);
    }
    call(op::UPDATE_RECT, &[hwnd, rect]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetUpdateRgn(hwnd: SPtr, region: SPtr, erase: u32) -> i32 {
    let hwnd = nt_types::wide_s(hwnd);
    let region = nt_types::wide_s(region);
    if erase != 0 {
        erase_now(hwnd);
    }
    call(op::UPDATE_RGN, &[hwnd, region]) as i32
}

/// FillRect: user32's, drawn by the host's GDI (a brush handle or
/// `COLOR_* + 1`).
#[unsafe(no_mangle)]
pub extern "system" fn FillRect(hdc: SPtr, rect: Ptr, brush: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let rect = nt_types::wide(rect);
    let brush = nt_types::wide_s(brush);
    call(op::GDI_FILL_RECT, &[hdc, rect, brush]) as i32
}
