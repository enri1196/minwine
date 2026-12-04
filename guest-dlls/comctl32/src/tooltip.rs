//! `tooltips_class32` (D440): tools, the delays, TTN_GETDISPINFO, the
//! tip window and tracking tips.
//!
//! The tooltip is a WS_POPUP, WS_EX_TOOLWINDOW window whatever its creator
//! asked (Learn, "Tooltip Styles"). minwine shows it as a compositor
//! tooltip over its owner's toplevel, made when it shows and gone when it
//! hides (the runtime knows the class by name, D440). Its owner relays
//! mouse messages (TTM_RELAYEVENT), or TTF_SUBCLASS subclasses the tool's
//! window to relay them; while a tip is pending or shown a timer checks
//! that the cursor is still on the tool.

use crate::ctl::{self, *};
use crate::{imports as im, subclass};
use controls::theme::Rect;
use controls::tooltip::{self as tt, Delays};
use guest_common::ptr;

/// "tooltips_class32".
pub(crate) const CLASS: [u16; 17] = [116, 111, 111, 108, 116, 105, 112, 115, 95, 99, 108, 97, 115, 115, 51, 50, 0];

const TTM_ACTIVATE: u32 = 0x401;
const TTM_SETDELAYTIME: u32 = 0x403;
const TTM_ADDTOOLA: u32 = 0x404;
const TTM_DELTOOLA: u32 = 0x405;
const TTM_NEWTOOLRECTA: u32 = 0x406;
const TTM_GETTOOLINFOA: u32 = 0x408;
const TTM_SETTOOLINFOA: u32 = 0x409;
const TTM_HITTESTA: u32 = 0x40A;
const TTM_GETTEXTA: u32 = 0x40B;
const TTM_UPDATETIPTEXTA: u32 = 0x40C;
const TTM_ENUMTOOLSA: u32 = 0x40E;
const TTM_GETCURRENTTOOLA: u32 = 0x40F;
const TTM_WINDOWFROMPOINT: u32 = 0x410;
const TTM_TRACKACTIVATE: u32 = 0x411;
const TTM_TRACKPOSITION: u32 = 0x412;
const TTM_SETTIPBKCOLOR: u32 = 0x413;
const TTM_SETTIPTEXTCOLOR: u32 = 0x414;
const TTM_GETDELAYTIME: u32 = 0x415;
const TTM_GETTIPBKCOLOR: u32 = 0x416;
const TTM_GETTIPTEXTCOLOR: u32 = 0x417;
const TTM_SETMAXTIPWIDTH: u32 = 0x418;
const TTM_GETMAXTIPWIDTH: u32 = 0x419;
const TTM_SETMARGIN: u32 = 0x41A;
const TTM_GETMARGIN: u32 = 0x41B;
const TTM_POP: u32 = 0x41C;
const TTM_UPDATE: u32 = 0x41D;
const TTM_GETBUBBLESIZE: u32 = 0x41E;
const TTM_ADJUSTRECT: u32 = 0x41F;
const TTM_SETTITLEA: u32 = 0x420;
const TTM_SETTITLEW: u32 = 0x421;
const TTM_POPUP: u32 = 0x422;
const TTM_GETTITLE: u32 = 0x423;
const TTM_GETTOOLINFOW: u32 = 0x435;
const TTM_SETTOOLINFOW: u32 = 0x436;
const TTM_HITTESTW: u32 = 0x437;
const TTM_GETTEXTW: u32 = 0x438;
const TTM_UPDATETIPTEXTW: u32 = 0x439;
const TTM_GETCURRENTTOOLW: u32 = 0x43B;

const TTN_GETDISPINFOA: i32 = -520;
const TTN_GETDISPINFOW: i32 = -530;
const TTN_SHOW: i32 = -521;
const TTN_POP: i32 = -522;

// The block.
const TOOLS: u64 = S_FIRST; // 3 slots
const S_ACTIVE_OFF: u64 = S_FIRST + 3;
/// The tool under the cursor or shown, index + 1.
const S_CUR: u64 = S_FIRST + 4;
const S_SHOWN: u64 = S_FIRST + 5;
const S_INITIAL: u64 = S_FIRST + 6;
const S_AUTOPOP: u64 = S_FIRST + 7;
const S_RESHOW: u64 = S_FIRST + 8;
/// The delays were set (else they follow the double-click time).
const S_DELAYS_SET: u64 = S_FIRST + 9;
/// TTM_SETMAXTIPWIDTH, as an i64 (-1: none, the default).
const S_MAXW: u64 = S_FIRST + 10;
/// Colours, with bit 32 set when set.
const S_BK: u64 = S_FIRST + 11;
const S_FG: u64 = S_FIRST + 12;
/// TTM_SETMARGIN, four i16s.
const S_MARGIN: u64 = S_FIRST + 13;
/// The text shown (a heap copy).
const S_TEXT: u64 = S_FIRST + 14;
/// A tracking tool, index + 1, and the tracking position (two i32s).
const S_TRACK: u64 = S_FIRST + 15;
const S_TRACKPOS: u64 = S_FIRST + 16;
/// When the last tip went (tick), for the reshow delay.
const S_POPPED: u64 = S_FIRST + 17;
const S_TITLE: u64 = S_FIRST + 18;
const S_TITLE_ICON: u64 = S_FIRST + 19;
const SLOTS: u64 = S_FIRST + 20;

// A tool (64 bytes): TTTOOLINFO's fields from uFlags on.
const T_FLAGS: u64 = 0;
/// Our own bit in T_FLAGS: the tool's window wants ANSI notifications.
const T_ANSI: u32 = 0x8000_0000;
const T_HWND: u64 = 8;
const T_ID: u64 = 16;
const T_RECT: u64 = 24;
const T_HINST: u64 = 40;
const T_TEXT: u64 = 48;
const T_LPARAM: u64 = 56;
const TOOL: u64 = 64;

const TIMER_SHOW: u64 = 1;
const TIMER_POP: u64 = 2;
const TIMER_CHECK: u64 = 3;

fn tools(b: u64) -> Arr {
    Arr { b, slot: TOOLS, size: TOOL }
}

fn delays(b: u64) -> Delays {
    if get(b, S_DELAYS_SET) == 0 {
        return Delays::automatic(im::GetDoubleClickTime());
    }
    Delays { initial: get(b, S_INITIAL) as u32, autopop: get(b, S_AUTOPOP) as u32, reshow: get(b, S_RESHOW) as u32 }
}

fn margin(b: u64) -> Rect {
    let v = get(b, S_MARGIN);
    let g = |k: u64| i32::from((v >> (16 * k)) as u16 as i16);
    Rect { l: g(0), t: g(1), r: g(2), b: g(3) }
}

fn colour(b: u64, slot: u64, default: i32) -> u32 {
    let v = get(b, slot);
    if v >> 32 != 0 { v as u32 } else { im::GetSysColor(default) }
}

/// Register the class (Learn: tooltips have CS_DBLCLKS and CS_SAVEBITS).
pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    ctl::register_class(&CLASS, 0x808, p as usize as u64, 32512, 0)
}

/// The tool of window `hwnd` with id `id`.
fn find(b: u64, hwnd: u64, id: u64) -> Option<usize> {
    let t = tools(b);
    (0..t.len()).find(|&i| ptr::read_u64(t.at(i) + T_HWND) == hwnd && ptr::read_u64(t.at(i) + T_ID) == id)
}

/// The TOOLINFO size that has `lParam` (V2): smaller ones lack it.
fn has_lparam(ti: u64) -> bool {
    ptr::read_u32(ti) >= 64
}

fn valid(ti: u64) -> bool {
    ti != 0 && ptr::read_u32(ti) >= 48
}

/// The tool a TOOLINFO names.
fn named(b: u64, ti: u64) -> Option<usize> {
    if !valid(ti) {
        return None;
    }
    find(b, ptr::read_u64(ti + 8), ptr::read_u64(ti + 16))
}

/// A tool's text from a TOOLINFO's lpszText: a callback, a resource id of
/// its hinst, or a copy.
fn text_of(ti: u64, ansi: bool) -> u64 {
    let s = ptr::read_u64(ti + 48);
    let hinst = ptr::read_u64(ti + 40);
    if s == TEXT_CALLBACK || (s <= 0xFFFF && hinst != 0) { s } else { ctl::dup(s, ansi) }
}

fn free_tool_text(t: u64) {
    let s = ptr::read_u64(t + T_TEXT);
    let hinst = ptr::read_u64(t + T_HINST);
    if !(s <= 0xFFFF && hinst != 0) {
        ctl::free_text(s);
    }
}

/// The window a tool's mouse messages come from.
fn tool_window(t: u64) -> u64 {
    if ptr::read_u32(t + T_FLAGS) & tt::TTF_IDISHWND != 0 { ptr::read_u64(t + T_ID) } else { ptr::read_u64(t + T_HWND) }
}

/// TTF_SUBCLASS: the tool's window relays its mouse messages.
extern "system" fn relay_proc(h: u64, m: u32, wp: u64, lp: u64, _id: u64, tip: u64) -> u64 {
    ctl::relay(tip, h, m, wp, lp);
    subclass::DefSubclassProc(h, m, wp, lp)
}

fn relay_fn() -> u64 {
    let f = relay_proc as extern "system" fn(u64, u32, u64, u64, u64, u64) -> u64;
    f as usize as u64
}

fn add_tool(h: u64, b: u64, ti: u64, ansi: bool) -> u64 {
    if !valid(ti) {
        return 0;
    }
    let t = tools(b);
    let Some(at) = t.insert(t.len()) else { return 0 };
    ptr::copy(at + T_FLAGS, ti + 4, 4);
    ptr::write_u64(at + T_HWND, ptr::read_u64(ti + 8));
    ptr::write_u64(at + T_ID, ptr::read_u64(ti + 16));
    ptr::copy(at + T_RECT, ti + 24, 16);
    ptr::write_u64(at + T_HINST, ptr::read_u64(ti + 40));
    ptr::write_u64(at + T_TEXT, text_of(ti, ansi));
    if has_lparam(ti) {
        ptr::write_u64(at + T_LPARAM, ptr::read_u64(ti + 56));
    }
    // The tool's window says which notifications it reads (NF_QUERY).
    let owner = ptr::read_u64(at + T_HWND);
    if owner != 0 && im::SendMessageW(owner, WM_NOTIFYFORMAT, h, 3) == 1 {
        ptr::write_u32(at + T_FLAGS, ptr::read_u32(at + T_FLAGS) | T_ANSI);
    }
    let flags = ptr::read_u32(at + T_FLAGS);
    if flags & tt::TTF_SUBCLASS != 0 {
        let w = tool_window(at);
        if w != 0 {
            subclass::SetWindowSubclass(w, relay_fn(), h, h);
        }
    }
    1
}

fn del_tool(h: u64, b: u64, i: usize) {
    let t = tools(b);
    let at = t.at(i);
    let w = tool_window(at);
    let sub = ptr::read_u32(at + T_FLAGS) & tt::TTF_SUBCLASS != 0;
    if get(b, S_CUR) == i as u64 + 1 || get(b, S_TRACK) == i as u64 + 1 {
        pop(h, b);
        set(b, S_CUR, 0);
        set(b, S_TRACK, 0);
    }
    free_tool_text(at);
    t.remove(i);
    for slot in [S_CUR, S_TRACK] {
        let c = get(b, slot);
        if c > i as u64 + 1 {
            set(b, slot, c - 1);
        }
    }
    // The window's relay goes with its last subclassing tool.
    if sub && w != 0 {
        let more =
            (0..t.len()).any(|k| ptr::read_u32(t.at(k) + T_FLAGS) & tt::TTF_SUBCLASS != 0 && tool_window(t.at(k)) == w);
        if !more {
            subclass::RemoveWindowSubclass(w, relay_fn(), h);
        }
    }
}

/// Fill a TOOLINFO from tool `i`; a text pointer of the caller's gets the
/// text copied (at most 80 characters, Learn's TTM_GETTOOLINFO buffer).
fn fill_info(b: u64, i: usize, ti: u64, ansi: bool) {
    let at = tools(b).at(i);
    ptr::write_u32(ti + 4, ptr::read_u32(at + T_FLAGS) & !T_ANSI);
    ptr::write_u64(ti + 8, ptr::read_u64(at + T_HWND));
    ptr::write_u64(ti + 16, ptr::read_u64(at + T_ID));
    ptr::copy(ti + 24, at + T_RECT, 16);
    ptr::write_u64(ti + 40, ptr::read_u64(at + T_HINST));
    let s = ptr::read_u64(at + T_TEXT);
    let dst = ptr::read_u64(ti + 48);
    if s == TEXT_CALLBACK || (s <= 0xFFFF && ptr::read_u64(at + T_HINST) != 0) {
        ptr::write_u64(ti + 48, s);
    } else if dst != 0 && dst != TEXT_CALLBACK {
        ctl::put(dst, 80, s, ansi);
    }
    if has_lparam(ti) {
        ptr::write_u64(ti + 56, ptr::read_u64(at + T_LPARAM));
    }
}

/// The tool under point (`x`, `y`) of window `w` (its client coordinates).
fn tool_at(b: u64, w: u64, x: i32, y: i32) -> Option<usize> {
    let t = tools(b);
    (0..t.len()).find(|&i| {
        let at = t.at(i);
        let flags = ptr::read_u32(at + T_FLAGS);
        if flags & tt::TTF_TRACK != 0 && flags & tt::TTF_IDISHWND == 0 {
            // A tracking tool is shown by TTM_TRACKACTIVATE only.
            return false;
        }
        if flags & tt::TTF_IDISHWND != 0 {
            return ptr::read_u64(at + T_ID) == w;
        }
        ptr::read_u64(at + T_HWND) == w && controls::tabs::contains(ctl::read_rect(at + T_RECT), x, y)
    })
}

/// The text of tool `i` for showing: its own, its resource string, or
/// what its window answers to TTN_GETDISPINFO (TTF_DI_SETITEM keeps it).
/// A heap copy (0: no text).
fn fetch_text(h: u64, b: u64, i: usize) -> u64 {
    let at = tools(b).at(i);
    let s = ptr::read_u64(at + T_TEXT);
    let hinst = ptr::read_u64(at + T_HINST);
    if s != TEXT_CALLBACK {
        if s <= 0xFFFF {
            return if hinst != 0 { load_string(hinst, s) } else { 0 };
        }
        return ctl::dup(s, false);
    }
    let ansi = ptr::read_u32(at + T_FLAGS) & T_ANSI != 0;
    // NMTTDISPINFO: lpszText at 24, szText[80] at 32, hinst, uFlags, lParam.
    let mut nm = [0u8; 216];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u64(p, h);
    ptr::write_u64(p + 8, ptr::read_u64(at + T_ID));
    ptr::write_u32(p + 16, (if ansi { TTN_GETDISPINFOA } else { TTN_GETDISPINFOW }) as u32);
    ptr::write_u64(p + 24, p + 32);
    let sz = if ansi { 80 } else { 160 };
    let after = p + 32 + sz;
    // The A form's tail starts after its 80-byte buffer.
    ptr::write_u32(after + 8, ptr::read_u32(at + T_FLAGS) & !T_ANSI);
    ptr::write_u64(after + 16, ptr::read_u64(at + T_LPARAM));
    let owner = ptr::read_u64(at + T_HWND);
    if owner != 0 {
        im::SendMessageW(owner, WM_NOTIFY, ptr::read_u64(at + T_ID), p);
    }
    let text = ptr::read_u64(p + 24);
    let inst = ptr::read_u64(after);
    let out = if text == 0 {
        ctl::dup(p + 32, ansi)
    } else if text <= 0xFFFF && inst != 0 {
        load_string(inst, text)
    } else if text == TEXT_CALLBACK {
        0
    } else {
        ctl::dup(text, ansi)
    };
    if ptr::read_u32(after + 8) & tt::TTF_DI_SETITEM != 0 && out != 0 {
        free_tool_text(at);
        ptr::write_u64(at + T_HINST, 0);
        ptr::write_u64(at + T_TEXT, ctl::dup(out, false));
    }
    out
}

fn load_string(inst: u64, id: u64) -> u64 {
    let mut buf = [0u16; 512];
    let n = im::LoadStringW(inst, id as u32, buf.as_mut_ptr() as u64, 512);
    if n <= 0 { 0 } else { ctl::dup(buf.as_ptr() as u64, false) }
}

fn draw_format(h: u64, b: u64) -> u32 {
    let mut f = DT_NOCLIP;
    if ctl::style(h) & tt::TTS_NOPREFIX != 0 {
        f |= DT_NOPREFIX;
    }
    if get(b, S_MAXW) as i64 >= 0 { f | DT_WORDBREAK } else { f | DT_SINGLELINE }
}

/// The text's size in the tooltip's font.
fn text_size(h: u64, b: u64, s: u64) -> (i32, i32) {
    let hdc = im::GetDC(h);
    let old = im::SelectObject(hdc, ctl::font(b));
    let maxw = get(b, S_MAXW) as i64;
    let mut r = [0i32, 0, if maxw >= 0 { maxw as i32 } else { 0x7FFF }, 0];
    if s != 0 {
        im::DrawTextW(hdc, s, ctl::len(s) as i32, ptr::addr_of(&mut r), draw_format(h, b) | DT_CALCRECT);
    }
    let title = get(b, S_TITLE);
    if title != 0 {
        let mut t = [0i32; 4];
        im::DrawTextW(hdc, title, ctl::len(title) as i32, ptr::addr_of(&mut t), DT_SINGLELINE | DT_CALCRECT);
        r[2] = r[2].max(t[2]);
        r[3] += t[3] + 2;
    }
    im::SelectObject(hdc, old);
    im::ReleaseDC(h, hdc);
    (r[2] - r[0], r[3] - r[1])
}

/// The screen's work area around a point.
fn work_area(x: i32, y: i32) -> Rect {
    let m = im::MonitorFromPoint(u64::from(x as u32) | (u64::from(y as u32) << 32), 2);
    let mut mi = [0u8; 40];
    mi[..4].copy_from_slice(&40u32.to_le_bytes());
    if m != 0 && im::GetMonitorInfoW(m, ptr::addr_of(&mut mi)) != 0 {
        return ctl::read_rect(ptr::addr_of(&mut mi) + 20);
    }
    Rect { l: 0, t: 0, r: im::GetSystemMetrics(0), b: im::GetSystemMetrics(1) }
}

fn notify_tool(h: u64, b: u64, i: usize, code: i32) -> u64 {
    let at = tools(b).at(i);
    let owner = ptr::read_u64(at + T_HWND);
    if owner == 0 {
        return 0;
    }
    let mut nm = [0u8; 24];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u64(p, h);
    ptr::write_u64(p + 8, ptr::read_u64(at + T_ID));
    ptr::write_u32(p + 16, code as u32);
    im::SendMessageW(owner, WM_NOTIFY, ptr::read_u64(at + T_ID), p)
}

/// Show tool `i`'s tip: its text, size and place (below the cursor, at
/// the tracking position, or centred under the tool), TTN_SHOW (TRUE: the
/// owner placed it), shown without activation.
fn show(h: u64, b: u64, i: usize, tracking: bool) {
    let text = fetch_text(h, b, i);
    if text == 0 || ctl::len(text) == 0 {
        ctl::free_text(text);
        pop(h, b);
        return;
    }
    ctl::free_text(get(b, S_TEXT));
    set(b, S_TEXT, text);
    let size = tt::size(text_size(h, b, text), margin(b));
    let at = tools(b).at(i);
    let flags = ptr::read_u32(at + T_FLAGS);
    let r = if tracking {
        let p = get(b, S_TRACKPOS);
        let (x, y) = (p as u32 as i32, (p >> 32) as u32 as i32);
        tt::place((x, y), size, false, work_area(x, y))
    } else if flags & tt::TTF_CENTERTIP != 0 {
        let w = tool_window(at);
        let tool = if flags & tt::TTF_IDISHWND != 0 { ctl::client(w) } else { ctl::read_rect(at + T_RECT) };
        let mut a = ctl::arr(tool);
        im::MapWindowPoints(w, 0, ptr::addr_of(&mut a), 2);
        let tool = Rect { l: a[0], t: a[1], r: a[2], b: a[3] };
        tt::centred(tool, size, work_area(tool.l, tool.b))
    } else {
        let mut pt = [0i32; 2];
        im::GetCursorPos(ptr::addr_of(&mut pt));
        tt::place((pt[0], pt[1]), size, true, work_area(pt[0], pt[1]))
    };
    // Hidden first so the compositor's tooltip is made again at the new
    // place.
    if get(b, S_SHOWN) != 0 {
        im::ShowWindow(h, 0);
    }
    // SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER.
    im::SetWindowPos(h, 0, r.l, r.t, r.width(), r.height(), 0x10 | 0x4 | 0x200);
    set(b, S_SHOWN, 1);
    if notify_tool(h, b, i, TTN_SHOW) == 0 {
        // The owner did not move it.
    }
    im::ShowWindow(h, 4);
    ctl::redraw(h);
    if !tracking {
        let d = delays(b);
        im::SetTimer(h, TIMER_POP, d.autopop.max(1), 0);
        im::SetTimer(h, TIMER_CHECK, 100, 0);
    }
}

/// Hide the tip (TTN_POP to its tool).
fn pop(h: u64, b: u64) {
    im::KillTimer(h, TIMER_SHOW);
    im::KillTimer(h, TIMER_POP);
    if get(b, S_SHOWN) != 0 {
        set(b, S_SHOWN, 0);
        im::ShowWindow(h, 0);
        set(b, S_POPPED, u64::from(im::GetTickCount()));
        let cur = get(b, S_CUR).max(get(b, S_TRACK));
        if cur != 0 && (cur as usize) <= tools(b).len() {
            notify_tool(h, b, cur as usize - 1, TTN_POP);
        }
    }
    if get(b, S_CUR) == 0 {
        im::KillTimer(h, TIMER_CHECK);
    }
}

/// TTM_RELAYEVENT: a mouse move starts the delay for the tool under the
/// cursor (the reshow delay right after a tip), or moves to another tool;
/// a button press hides the tip.
fn relay_event(h: u64, b: u64, msg: u64) {
    if msg == 0 || get(b, S_ACTIVE_OFF) != 0 || get(b, S_TRACK) != 0 {
        return;
    }
    let (w, m, lp) = (ptr::read_u64(msg), ptr::read_u32(msg + 8), ptr::read_u64(msg + 24));
    match m {
        WM_MOUSEMOVE => {
            let (x, y) = ctl::point(lp);
            let found = tool_at(b, w, x, y).map(|i| i as u64 + 1).unwrap_or(0);
            if found == get(b, S_CUR) {
                return;
            }
            let was_shown = get(b, S_SHOWN) != 0;
            pop(h, b);
            set(b, S_CUR, found);
            if found == 0 {
                im::KillTimer(h, TIMER_CHECK);
                return;
            }
            let d = delays(b);
            let recent = u64::from(im::GetTickCount()).wrapping_sub(get(b, S_POPPED)) < u64::from(d.initial);
            let wait = if was_shown || recent { d.reshow } else { d.initial };
            im::SetTimer(h, TIMER_SHOW, wait.max(1), 0);
            im::SetTimer(h, TIMER_CHECK, 100, 0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => {
            pop(h, b);
        }
        _ => {}
    }
}

/// The cursor still on the current tool (in its window, on its rectangle).
fn still_on(b: u64) -> bool {
    let cur = get(b, S_CUR) as usize;
    if cur == 0 || cur > tools(b).len() {
        return false;
    }
    let at = tools(b).at(cur - 1);
    let w = tool_window(at);
    let mut pt = [0i32; 2];
    im::GetCursorPos(ptr::addr_of(&mut pt));
    let under = im::WindowFromPoint(u64::from(pt[0] as u32) | (u64::from(pt[1] as u32) << 32));
    if under != w && im::IsChild(w, under) == 0 {
        return false;
    }
    if ptr::read_u32(at + T_FLAGS) & tt::TTF_IDISHWND != 0 {
        return true;
    }
    let (x, y) = ctl::cursor_in(w);
    controls::tabs::contains(ctl::read_rect(at + T_RECT), x, y)
}

fn timer(h: u64, b: u64, id: u64) {
    match id {
        TIMER_SHOW => {
            im::KillTimer(h, TIMER_SHOW);
            let cur = get(b, S_CUR) as usize;
            if cur != 0 && cur <= tools(b).len() && still_on(b) {
                show(h, b, cur - 1, false);
            } else {
                set(b, S_CUR, 0);
                pop(h, b);
            }
        }
        TIMER_POP => {
            pop(h, b);
        }
        _ => {
            if !still_on(b) {
                set(b, S_CUR, 0);
                pop(h, b);
                im::KillTimer(h, TIMER_CHECK);
            }
        }
    }
}

fn paint(h: u64, b: u64, hdc: u64) {
    let c = ctl::client(h);
    ctl::fill_rgb(hdc, c, colour(b, S_BK, COLOR_INFOBK));
    ctl::frame(hdc, c, COLOR_INFOTEXT);
    let size = (c.width(), c.height());
    let mut r = tt::text_rect(size, margin(b));
    let old = im::SelectObject(hdc, ctl::font(b));
    let fg = colour(b, S_FG, COLOR_INFOTEXT);
    let title = get(b, S_TITLE);
    if title != 0 {
        ctl::text(hdc, r, title, ctl::len(title), DT_SINGLELINE, fg);
        let (_, th) = ctl::extent(h, ctl::font(b), title, ctl::len(title));
        r.t += th + 2;
    }
    let s = get(b, S_TEXT);
    ctl::text(hdc, r, s, ctl::len(s), draw_format(h, b), fg);
    im::SelectObject(hdc, old);
}

/// TTM_TRACKACTIVATE: show or hide a tracking tool's tip at once.
fn track(h: u64, b: u64, on: bool, ti: u64) {
    if !on {
        pop(h, b);
        set(b, S_TRACK, 0);
        return;
    }
    let Some(i) = named(b, ti) else { return };
    set(b, S_TRACK, i as u64 + 1);
    set(b, S_CUR, 0);
    show(h, b, i, true);
}

extern "system" fn proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let b = ctl::block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, SLOTS) {
                return 0;
            }
            let b = ctl::block(h);
            set(b, S_MAXW, u64::MAX);
            // WS_POPUP and WS_EX_TOOLWINDOW whatever was asked; the
            // creator's tooltip styles kept.
            let style = (ctl::style(h) & 0xFFFF) | 0x8000_0000;
            im::SetWindowLongPtrW(h, GWL_STYLE, u64::from(style));
            let ex = im::GetWindowLongW(h, GWL_EXSTYLE) | 0x80 | 0x8;
            im::SetWindowLongPtrW(h, GWL_EXSTYLE, u64::from(ex));
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_DESTROY => {
            for id in [TIMER_SHOW, TIMER_POP, TIMER_CHECK] {
                im::KillTimer(h, id);
            }
            while tools(b).len() > 0 {
                del_tool(h, b, tools(b).len() - 1);
            }
            tools(b).clear();
            ctl::free_text(get(b, S_TEXT));
            ctl::free_text(get(b, S_TITLE));
            set(b, S_TEXT, 0);
            set(b, S_TITLE, 0);
            0
        }
        // The cursor goes through the tip; it never activates.
        WM_NCHITTEST => u64::MAX,
        WM_MOUSEACTIVATE => 3,
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => 1,
        WM_SETFONT => {
            set_common(b, cc::font, wp);
            0
        }
        WM_GETFONT => ctl::font(b),
        WM_TIMER => {
            timer(h, b, wp);
            0
        }
        WM_NOTIFYFORMAT => 2,
        WM_GETTEXT => ctl::put(lp, wp as i32, get(b, S_TEXT), false) as u64,
        WM_GETTEXTLENGTH => ctl::len(get(b, S_TEXT)) as u64,
        TTM_ACTIVATE => {
            set(b, S_ACTIVE_OFF, u64::from(wp == 0));
            if wp == 0 {
                set(b, S_CUR, 0);
                pop(h, b);
            }
            0
        }
        TTM_SETDELAYTIME => {
            let mut d = delays(b);
            d.set(wp as u32, i32::from(lp as u16 as i16), im::GetDoubleClickTime());
            set(b, S_INITIAL, u64::from(d.initial));
            set(b, S_AUTOPOP, u64::from(d.autopop));
            set(b, S_RESHOW, u64::from(d.reshow));
            set(b, S_DELAYS_SET, u64::from(!(wp as u32 == tt::TTDT_AUTOMATIC && (lp as u16 as i16) < 0)));
            0
        }
        TTM_GETDELAYTIME => u64::from(delays(b).get(wp as u32)),
        TTM_ADDTOOLA | TTM_ADDTOOLW => add_tool(h, b, lp, m == TTM_ADDTOOLA),
        TTM_DELTOOLA | TTM_DELTOOLW => {
            if let Some(i) = named(b, lp) {
                del_tool(h, b, i);
            }
            0
        }
        TTM_NEWTOOLRECTA | TTM_NEWTOOLRECTW => {
            if let Some(i) = named(b, lp) {
                ptr::copy(tools(b).at(i) + T_RECT, lp + 24, 16);
            }
            0
        }
        TTM_GETTOOLINFOA | TTM_GETTOOLINFOW => match named(b, lp) {
            Some(i) => {
                fill_info(b, i, lp, m == TTM_GETTOOLINFOA);
                1
            }
            None => 0,
        },
        TTM_SETTOOLINFOA | TTM_SETTOOLINFOW => {
            if let Some(i) = named(b, lp) {
                let at = tools(b).at(i);
                let ansi_bit = ptr::read_u32(at + T_FLAGS) & T_ANSI;
                ptr::write_u32(at + T_FLAGS, ptr::read_u32(lp + 4) | ansi_bit);
                ptr::copy(at + T_RECT, lp + 24, 16);
                free_tool_text(at);
                ptr::write_u64(at + T_HINST, ptr::read_u64(lp + 40));
                ptr::write_u64(at + T_TEXT, text_of(lp, m == TTM_SETTOOLINFOA));
                if has_lparam(lp) {
                    ptr::write_u64(at + T_LPARAM, ptr::read_u64(lp + 56));
                }
            }
            0
        }
        TTM_HITTESTA | TTM_HITTESTW => {
            if lp == 0 {
                return 0;
            }
            let (w, x, y) = (ptr::read_u64(lp), ptr::read_u32(lp + 8) as i32, ptr::read_u32(lp + 12) as i32);
            match tool_at(b, w, x, y) {
                Some(i) => {
                    let ti = lp + 16;
                    if valid(ti) {
                        fill_info(b, i, ti, m == TTM_HITTESTA);
                    }
                    1
                }
                None => 0,
            }
        }
        TTM_GETTEXTA | TTM_GETTEXTW => {
            // wParam: the buffer's size in characters (version 6).
            if let Some(i) = named(b, lp) {
                let at = tools(b).at(i);
                let dst = ptr::read_u64(lp + 48);
                let s = ptr::read_u64(at + T_TEXT);
                let n = if wp == 0 { 80 } else { wp as i32 };
                if s == TEXT_CALLBACK || s <= 0xFFFF {
                    let t = fetch_text(h, b, i);
                    ctl::put(dst, n, t, m == TTM_GETTEXTA);
                    ctl::free_text(t);
                } else {
                    ctl::put(dst, n, s, m == TTM_GETTEXTA);
                }
            }
            0
        }
        TTM_UPDATETIPTEXTA | TTM_UPDATETIPTEXTW => {
            if let Some(i) = named(b, lp) {
                let at = tools(b).at(i);
                free_tool_text(at);
                ptr::write_u64(at + T_HINST, ptr::read_u64(lp + 40));
                ptr::write_u64(at + T_TEXT, text_of(lp, m == TTM_UPDATETIPTEXTA));
                if get(b, S_SHOWN) != 0 && (get(b, S_CUR) == i as u64 + 1 || get(b, S_TRACK) == i as u64 + 1) {
                    show(h, b, i, get(b, S_TRACK) != 0);
                }
            }
            0
        }
        ctl::TTM_GETTOOLCOUNT => tools(b).len() as u64,
        TTM_ENUMTOOLSA | ctl::TTM_ENUMTOOLSW => {
            if (wp as usize) < tools(b).len() && valid(lp) {
                fill_info(b, wp as usize, lp, m == TTM_ENUMTOOLSA);
                1
            } else {
                0
            }
        }
        TTM_GETCURRENTTOOLA | TTM_GETCURRENTTOOLW => {
            let cur = if get(b, S_SHOWN) != 0 { get(b, S_CUR).max(get(b, S_TRACK)) } else { 0 };
            if cur == 0 {
                return 0;
            }
            if valid(lp) {
                fill_info(b, cur as usize - 1, lp, m == TTM_GETCURRENTTOOLA);
            }
            1
        }
        TTM_WINDOWFROMPOINT => {
            let (x, y) = (ptr::read_u32(lp) as u64, ptr::read_u32(lp + 4) as u64);
            im::WindowFromPoint(x | (y << 32))
        }
        ctl::TTM_RELAYEVENT => {
            relay_event(h, b, lp);
            0
        }
        TTM_TRACKACTIVATE => {
            track(h, b, wp != 0, lp);
            0
        }
        TTM_TRACKPOSITION => {
            let (x, y) = ctl::point(lp);
            set(b, S_TRACKPOS, u64::from(x as u32) | (u64::from(y as u32) << 32));
            let t = get(b, S_TRACK) as usize;
            if t != 0 && get(b, S_SHOWN) != 0 {
                show(h, b, t - 1, true);
            }
            0
        }
        TTM_SETTIPBKCOLOR => {
            set(b, S_BK, (wp & 0xFFFF_FFFF) | 1 << 32);
            ctl::redraw(h);
            0
        }
        TTM_SETTIPTEXTCOLOR => {
            set(b, S_FG, (wp & 0xFFFF_FFFF) | 1 << 32);
            ctl::redraw(h);
            0
        }
        TTM_GETTIPBKCOLOR => u64::from(colour(b, S_BK, COLOR_INFOBK)),
        TTM_GETTIPTEXTCOLOR => u64::from(colour(b, S_FG, COLOR_INFOTEXT)),
        TTM_SETMAXTIPWIDTH => {
            let old = get(b, S_MAXW);
            set(b, S_MAXW, i64::from(lp as u32 as i32) as u64);
            i64::from(old as i64 as i32) as u64
        }
        TTM_GETMAXTIPWIDTH => i64::from(get(b, S_MAXW) as i64 as i32) as u64,
        TTM_SETMARGIN => {
            if lp != 0 {
                let r = ctl::read_rect(lp);
                let v = u64::from(r.l as u16)
                    | u64::from(r.t as u16) << 16
                    | u64::from(r.r as u16) << 32
                    | u64::from(r.b as u16) << 48;
                set(b, S_MARGIN, v);
            }
            0
        }
        TTM_GETMARGIN => {
            if lp != 0 {
                ctl::write_rect(lp, margin(b));
            }
            0
        }
        TTM_POP => {
            set(b, S_CUR, 0);
            pop(h, b);
            0
        }
        TTM_POPUP => {
            let cur = get(b, S_CUR) as usize;
            if cur != 0 && cur <= tools(b).len() {
                show(h, b, cur - 1, false);
            }
            0
        }
        TTM_UPDATE => {
            let cur = get(b, S_CUR).max(get(b, S_TRACK)) as usize;
            if cur != 0 && cur <= tools(b).len() && get(b, S_SHOWN) != 0 {
                show(h, b, cur - 1, get(b, S_TRACK) != 0);
            }
            0
        }
        TTM_GETBUBBLESIZE => match named(b, lp) {
            Some(i) => {
                let t = fetch_text(h, b, i);
                let (w, ht) = tt::size(text_size(h, b, t), margin(b));
                ctl::free_text(t);
                ctl::pack(w, ht) & 0xFFFF_FFFF
            }
            None => 0,
        },
        TTM_ADJUSTRECT => {
            if lp == 0 {
                return 0;
            }
            // Text rectangle to window rectangle (TRUE) or back.
            let r = ctl::read_rect(lp);
            let mg = margin(b);
            let (dl, dt) = (1 + tt::INSET.0 + mg.l, 1 + tt::INSET.1 + mg.t);
            let (dr, db) = (1 + tt::INSET.0 + mg.r, 1 + tt::INSET.1 + mg.b);
            let s = if wp != 0 { 1 } else { -1 };
            ctl::write_rect(lp, Rect { l: r.l - s * dl, t: r.t - s * dt, r: r.r + s * dr, b: r.b + s * db });
            1
        }
        TTM_SETTITLEA | TTM_SETTITLEW => {
            ctl::free_text(get(b, S_TITLE));
            set(b, S_TITLE, ctl::dup(lp, m == TTM_SETTITLEA));
            set(b, S_TITLE_ICON, wp);
            1
        }
        TTM_GETTITLE => {
            // TTGETTITLE: dwSize, uTitleBitmap, cch, pszTitle.
            if lp != 0 {
                ptr::write_u32(lp + 4, get(b, S_TITLE_ICON) as u32);
                let n = ptr::read_u32(lp + 8) as i32;
                ctl::put(ptr::read_u64(lp + 16), n, get(b, S_TITLE), false);
            }
            0
        }
        CCM_SETWINDOWTHEME => 0,
        CCM_GETVERSION => {
            if crate::v6() {
                6
            } else {
                5
            }
        }
        _ => im::DefWindowProcW(h, m, wp, lp),
    }
}
