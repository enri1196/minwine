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
use core::mem::{offset_of, size_of};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{self, Msg, NmHdr, NmTtDispInfoA, NmTtDispInfoW, Point, TtGetTitle, TtHitTestInfoW, TtToolInfoW};
use nt_types::{Ptr, SPtr};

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

nt_types::abi_struct! {
    // Before, in slots after `S_FIRST` 4: `TOOLS` + 0 (3 slots),
    // `S_ACTIVE_OFF` + 3, `S_CUR` + 4, `S_SHOWN` + 5, `S_INITIAL` + 6,
    // `S_AUTOPOP` + 7, `S_RESHOW` + 8, `S_DELAYS_SET` + 9, `S_MAXW` + 10,
    // `S_BK` + 11, `S_FG` + 12, `S_MARGIN` + 13, `S_TEXT` + 14, `S_TRACK` + 15,
    // `S_TRACKPOS` + 16, `S_POPPED` + 17, `S_TITLE` + 18, `S_TITLE_ICON` + 19
    // and `SLOTS` + 20.
    #[layout(size = 192, no_padding)]
    /// The tooltip's block (`ctl.rs`): [`ControlCommon`], then the tooltip's
    /// own fields, one 8-byte slot each as before. A program can reach it
    /// through the window's extra bytes, so its size stays (D688 rule 3). It
    /// is reached through `GuestPtr` projections and each field is read again
    /// where it is used (D688 rule 1): TTN_* notifications go to a tool's
    /// window, which may send messages back or destroy the tooltip.
    #[repr(C)]
    struct Tooltip {
        common: ControlCommon = 0,
        /// The tools ([`Tool`]).
        tools: ItemSlots = 32,
        /// TTM_ACTIVATE(FALSE).
        active_off: u64 = 56,
        /// The tool under the cursor or shown, index + 1.
        cur: u64 = 64,
        shown: u64 = 72,
        initial: u64 = 80,
        autopop: u64 = 88,
        reshow: u64 = 96,
        /// The delays were set (else they follow the double-click time).
        delays_set: u64 = 104,
        /// TTM_SETMAXTIPWIDTH, as an i64 (-1: none, the default).
        maxw: u64 = 112,
        /// Colours, with bit 32 set when set.
        bk: u64 = 120,
        fg: u64 = 128,
        /// TTM_SETMARGIN, four i16s.
        margin: u64 = 136,
        /// The text shown (a heap copy).
        text: u64 = 144,
        /// A tracking tool, index + 1, and the tracking position (two i32s).
        track: u64 = 152,
        trackpos: u64 = 160,
        /// When the last tip went (tick), for the reshow delay.
        popped: u64 = 168,
        title: u64 = 176,
        title_icon: u64 = 184,
    }
}

type Block = GuestPtr<Tooltip>;

/// Field `$f` of block `$b`; 0 without a block (as `ctl::get`).
macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Tooltip.$f).read() }
    }};
}

/// Set field `$f` of block `$b`; nothing without a block (as `ctl::set`).
macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Tooltip.$f).write(v);
        }
    }};
}

nt_types::abi_struct! {
    // Before: `T_FLAGS` 0, `T_HWND` 8, `T_ID` 16, `T_RECT` 24, `T_HINST` 40,
    // `T_TEXT` 48, `T_LPARAM` 56 and `TOOL` 64.
    #[layout(size = 64, no_padding)]
    /// A tool (64 bytes): TTTOOLINFO's fields from uFlags on, at TTTOOLINFO's
    /// own offsets from hwnd on. An item of the tooltip's items block, which
    /// is comctl32's own.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Tool {
        /// uFlags, with [`T_ANSI`].
        flags: u32 = 0,
        /// Never written: zero.
        _pad0: u32 = 4,
        hwnd: u64 = 8,
        id: u64 = 16,
        rect: abi::Rect = 24,
        hinst: u64 = 40,
        /// The text as kept: LPSTR_TEXTCALLBACK, a resource id (at most 0xFFFF,
        /// with `hinst`), or a heap copy ([`ctl::dup`], 0 for none). A `u64`,
        /// not an enum: the item is `Pod`, and each site tests the kinds as it
        /// did, so every getter returns the bits it stored.
        text: u64 = 48,
        /// lParam, from a TOOLINFO that has it (V2 and later).
        lparam: u64 = 56,
    }
}

/// Our own bit in [`Tool::flags`]: the tool's window wants ANSI
/// notifications.
const T_ANSI: u32 = 0x8000_0000;

type At = GuestPtr<Tool>;
type Ti = GuestPtr<TtToolInfoW>;

const TIMER_SHOW: u64 = 1;
const TIMER_POP: u64 = 2;
const TIMER_CHECK: u64 = 3;

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

/// The tools (of a block there is: an index the caller checked).
fn tools(b: Block) -> Items<Tool> {
    Items::new(field!(b, Tooltip.tools))
}

/// How many tools there are; 0 without a block.
fn count(b: Block) -> usize {
    if b.is_null() { 0 } else { tools(b).len() }
}

fn delays(b: Block) -> Delays {
    if get!(b, delays_set) == 0 {
        return Delays::automatic(im::GetDoubleClickTime());
    }
    Delays { initial: get!(b, initial) as u32, autopop: get!(b, autopop) as u32, reshow: get!(b, reshow) as u32 }
}

fn margin(b: Block) -> Rect {
    let v = get!(b, margin);
    let g = |k: u64| i32::from((v >> (16 * k)) as u16 as i16);
    Rect { l: g(0), t: g(1), r: g(2), b: g(3) }
}

/// A colour field's value: the colour set, else the system colour.
fn colour(v: u64, default: i32) -> u32 {
    if v >> 32 != 0 { v as u32 } else { im::GetSysColor(default) }
}

/// Register the class (Learn: tooltips have CS_DBLCLKS and CS_SAVEBITS).
pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    ctl::register_class(&CLASS, 0x808, p as usize as u64, 32512, 0)
}

/// The tool of window `hwnd` with id `id`.
fn find(b: Block, hwnd: u64, id: u64) -> Option<usize> {
    (0..count(b)).find(|&i| {
        let at = tools(b).at(i);
        field!(at, Tool.hwnd).read() == hwnd && field!(at, Tool.id).read() == id
    })
}

/// The TOOLINFO size that has `lParam` (V2, `TTTOOLINFOW_V2_SIZE` 64):
/// smaller ones lack it.
fn has_lparam(ti: Ti) -> bool {
    field!(ti, TtToolInfoW.cb_size).read() >= offset_of!(TtToolInfoW, reserved) as u32
}

/// A TOOLINFO whose size reaches lpszText (48).
fn valid(ti: Ti) -> bool {
    !ti.is_null() && field!(ti, TtToolInfoW.cb_size).read() >= offset_of!(TtToolInfoW, text) as u32
}

/// The tool a TOOLINFO names.
fn named(b: Block, ti: Ti) -> Option<usize> {
    if !valid(ti) {
        return None;
    }
    find(b, nt_types::wide_s(field!(ti, TtToolInfoW.hwnd).read()), nt_types::wide(field!(ti, TtToolInfoW.id).read()))
}

/// A tool's text from a TOOLINFO's lpszText: a callback, a resource id of
/// its hinst, or a copy.
fn text_of(ti: Ti, ansi: bool) -> u64 {
    let s = field!(ti, TtToolInfoW.text).read();
    let hinst = field!(ti, TtToolInfoW.hinst).read();
    if s == nt_types::narrow(TEXT_CALLBACK) || (s <= 0xFFFF && hinst != 0) {
        nt_types::wide(s)
    } else {
        ctl::dup(nt_types::wide(s), ansi)
    }
}

fn free_tool_text(t: At) {
    let s = field!(t, Tool.text).read();
    let hinst = field!(t, Tool.hinst).read();
    if !(s <= 0xFFFF && hinst != 0) {
        ctl::free_text(s);
    }
}

/// The window a tool's mouse messages come from.
fn tool_window(t: At) -> u64 {
    if field!(t, Tool.flags).read() & tt::TTF_IDISHWND != 0 {
        field!(t, Tool.id).read()
    } else {
        field!(t, Tool.hwnd).read()
    }
}

/// TTF_SUBCLASS: the tool's window relays its mouse messages.
extern "system" fn relay_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr, _id: Ptr, tip: Ptr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let _id = nt_types::wide(_id);
    let tip = nt_types::wide(tip);
    ctl::relay(tip, h, m, wp, lp);
    subclass::DefSubclassProc(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
}

fn relay_fn() -> u64 {
    let f = relay_proc
        as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr, nt_types::Ptr, nt_types::Ptr) -> u64;
    f as usize as u64
}

fn add_tool(h: u64, b: Block, ti: Ti, ansi: bool) -> u64 {
    if !valid(ti) {
        return 0;
    }
    let t = tools(b);
    let i = t.len();
    let Some(at) = t.insert(i) else { return 0 };
    // The TOOLINFO's fields as far as its size goes: lParam only from V2.
    field!(at, Tool.flags).write(field!(ti, TtToolInfoW.flags).read());
    field!(at, Tool.hwnd).write(nt_types::wide_s(field!(ti, TtToolInfoW.hwnd).read()));
    field!(at, Tool.id).write(nt_types::wide(field!(ti, TtToolInfoW.id).read()));
    field!(at, Tool.rect).write(field!(ti, TtToolInfoW.rect).read());
    field!(at, Tool.hinst).write(nt_types::wide(field!(ti, TtToolInfoW.hinst).read()));
    field!(at, Tool.text).write(text_of(ti, ansi));
    if has_lparam(ti) {
        field!(at, Tool.lparam).write(nt_types::wide(field!(ti, TtToolInfoW.lparam).read()));
    }
    // The tool's window says which notifications it reads (NF_QUERY).
    let owner = field!(at, Tool.hwnd).read();
    if owner != 0 && im::SendMessageW(owner, WM_NOTIFYFORMAT, h, 3) == 1 {
        // The tools are read again after the window's answer.
        let flags = field!(tools(b).at(i), Tool.flags);
        flags.write(flags.read() | T_ANSI);
    }
    let at = tools(b).at(i);
    let flags = field!(at, Tool.flags).read();
    if flags & tt::TTF_SUBCLASS != 0 {
        let w = tool_window(at);
        if w != 0 {
            subclass::SetWindowSubclass(
                nt_types::narrow(w),
                nt_types::narrow(relay_fn()),
                nt_types::narrow(h),
                nt_types::narrow(h),
            );
        }
    }
    1
}

fn del_tool(h: u64, b: Block, i: usize) {
    let at = tools(b).at(i);
    let w = tool_window(at);
    let sub = field!(at, Tool.flags).read() & tt::TTF_SUBCLASS != 0;
    if get!(b, cur) == i as u64 + 1 || get!(b, track) == i as u64 + 1 {
        pop(h, b);
        set!(b, cur, 0);
        set!(b, track, 0);
    }
    // The tools are read again after TTN_POP.
    let t = tools(b);
    free_tool_text(t.at(i));
    t.remove(i);
    for slot in [field!(b, Tooltip.cur), field!(b, Tooltip.track)] {
        let c = slot.read();
        if c > i as u64 + 1 {
            slot.write(c - 1);
        }
    }
    // The window's relay goes with its last subclassing tool.
    if sub && w != 0 {
        let more = (0..t.len()).any(|k| {
            let at = t.at(k);
            field!(at, Tool.flags).read() & tt::TTF_SUBCLASS != 0 && tool_window(at) == w
        });
        if !more {
            subclass::RemoveWindowSubclass(nt_types::narrow(w), nt_types::narrow(relay_fn()), nt_types::narrow(h));
        }
    }
}

/// Fill a TOOLINFO from tool `i`; a text pointer of the caller's gets the
/// text copied (at most 80 characters, Learn's TTM_GETTOOLINFO buffer).
/// Field stores, as far as the TOOLINFO's size goes (D688 rule 10).
fn fill_info(b: Block, i: usize, ti: Ti, ansi: bool) {
    let at = tools(b).at(i);
    field!(ti, TtToolInfoW.flags).write(field!(at, Tool.flags).read() & !T_ANSI);
    field!(ti, TtToolInfoW.hwnd).write(nt_types::narrow(field!(at, Tool.hwnd).read()));
    field!(ti, TtToolInfoW.id).write(nt_types::narrow(field!(at, Tool.id).read()));
    field!(ti, TtToolInfoW.rect).write(field!(at, Tool.rect).read());
    field!(ti, TtToolInfoW.hinst).write(nt_types::narrow(field!(at, Tool.hinst).read()));
    let s = field!(at, Tool.text).read();
    let dst = field!(ti, TtToolInfoW.text).read();
    if s == TEXT_CALLBACK || (s <= 0xFFFF && field!(at, Tool.hinst).read() != 0) {
        field!(ti, TtToolInfoW.text).write(nt_types::narrow(s));
    } else if dst != 0 && dst != nt_types::narrow(TEXT_CALLBACK) {
        ctl::put(nt_types::wide(dst), 80, s, ansi);
    }
    if has_lparam(ti) {
        field!(ti, TtToolInfoW.lparam).write(nt_types::narrow(field!(at, Tool.lparam).read()));
    }
}

/// The tool under point (`x`, `y`) of window `w` (its client coordinates).
fn tool_at(b: Block, w: u64, x: i32, y: i32) -> Option<usize> {
    (0..count(b)).find(|&i| {
        let at = tools(b).at(i);
        let flags = field!(at, Tool.flags).read();
        if flags & tt::TTF_TRACK != 0 && flags & tt::TTF_IDISHWND == 0 {
            // A tracking tool is shown by TTM_TRACKACTIVATE only.
            return false;
        }
        if flags & tt::TTF_IDISHWND != 0 {
            return field!(at, Tool.id).read() == w;
        }
        field!(at, Tool.hwnd).read() == w
            && controls::tabs::contains(ctl::read_rect(field!(at, Tool.rect).addr()), x, y)
    })
}

/// The text of tool `i` for showing: its own, its resource string, or
/// what its window answers to TTN_GETDISPINFO (TTF_DI_SETITEM keeps it).
/// A heap copy (0: no text).
fn fetch_text(h: u64, b: Block, i: usize) -> u64 {
    let at = tools(b).at(i);
    let s = field!(at, Tool.text).read();
    let hinst = field!(at, Tool.hinst).read();
    if s != TEXT_CALLBACK {
        if s <= 0xFFFF {
            return if hinst != 0 { load_string(hinst, s) } else { 0 };
        }
        return ctl::dup(s, false);
    }
    let ansi = field!(at, Tool.flags).read() & T_ANSI != 0;
    // NMTTDISPINFOA or NMTTDISPINFOW, as the tool's window reads, in one
    // zeroed buffer of the W form's 216 bytes as before; the A form's tail
    // starts 80 bytes earlier, after its 80-byte szText.
    let mut nm = NmTtDispInfoW::default();
    let w = GuestPtr::of(&mut nm);
    let a = w.cast::<NmTtDispInfoA>();
    let hdr = field!(w, NmTtDispInfoW.hdr);
    field!(hdr, NmHdr.hwnd_from).write(nt_types::narrow(h));
    field!(hdr, NmHdr.id_from).write(nt_types::narrow(field!(at, Tool.id).read()));
    field!(hdr, NmHdr.code).write((if ansi { TTN_GETDISPINFOA } else { TTN_GETDISPINFOW }) as u32);
    let buf = if ansi { field!(a, NmTtDispInfoA.sz_text).addr() } else { field!(w, NmTtDispInfoW.sz_text).addr() };
    let text = field!(w, NmTtDispInfoW.text);
    text.write(nt_types::narrow(buf));
    let (inst, flags, lparam) = if ansi {
        (field!(a, NmTtDispInfoA.hinst), field!(a, NmTtDispInfoA.flags), field!(a, NmTtDispInfoA.lparam))
    } else {
        (field!(w, NmTtDispInfoW.hinst), field!(w, NmTtDispInfoW.flags), field!(w, NmTtDispInfoW.lparam))
    };
    flags.write(field!(at, Tool.flags).read() & !T_ANSI);
    lparam.write(nt_types::narrow(field!(at, Tool.lparam).read()));
    let owner = field!(at, Tool.hwnd).read();
    if owner != 0 {
        im::SendMessageW(owner, WM_NOTIFY, field!(at, Tool.id).read(), w.addr());
    }
    let text = text.read();
    let inst = inst.read();
    let out = if text == 0 {
        ctl::dup(buf, ansi)
    } else if text <= 0xFFFF && inst != 0 {
        load_string(nt_types::wide(inst), nt_types::wide(text))
    } else if text == nt_types::narrow(TEXT_CALLBACK) {
        0
    } else {
        ctl::dup(nt_types::wide(text), ansi)
    };
    if flags.read() & tt::TTF_DI_SETITEM != 0 && out != 0 {
        // The tools are read again after the window's answer.
        let at = tools(b).at(i);
        free_tool_text(at);
        field!(at, Tool.hinst).write(0);
        field!(at, Tool.text).write(ctl::dup(out, false));
    }
    out
}

fn load_string(inst: u64, id: u64) -> u64 {
    let mut buf = [0u16; 512];
    let n = im::LoadStringW(inst, id as u32, buf.as_mut_ptr() as u64, 512);
    if n <= 0 { 0 } else { ctl::dup(buf.as_ptr() as u64, false) }
}

fn draw_format(h: u64, b: Block) -> u32 {
    let mut f = DT_NOCLIP;
    if ctl::style(h) & tt::TTS_NOPREFIX != 0 {
        f |= DT_NOPREFIX;
    }
    if get!(b, maxw) as i64 >= 0 { f | DT_WORDBREAK } else { f | DT_SINGLELINE }
}

/// The text's size in the tooltip's font.
fn text_size(h: u64, b: Block, s: u64) -> (i32, i32) {
    let hdc = im::GetDC(h);
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    let maxw = get!(b, maxw) as i64;
    let mut r = [0i32, 0, if maxw >= 0 { maxw as i32 } else { 0x7FFF }, 0];
    if s != 0 {
        im::DrawTextW(hdc, s, ctl::len(s) as i32, ptr::addr_of(&mut r), draw_format(h, b) | DT_CALCRECT);
    }
    let title = get!(b, title);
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
    let mut mi = abi::MonitorInfo { cb_size: size_of::<abi::MonitorInfo>() as u32, ..abi::MonitorInfo::default() };
    if m != 0 && im::GetMonitorInfoW(m, ptr::addr_of(&mut mi)) != 0 {
        return ctl::from_abi(mi.work);
    }
    Rect { l: 0, t: 0, r: im::GetSystemMetrics(0), b: im::GetSystemMetrics(1) }
}

fn notify_tool(h: u64, b: Block, i: usize, code: i32) -> u64 {
    let at = tools(b).at(i);
    let owner = field!(at, Tool.hwnd).read();
    if owner == 0 {
        return 0;
    }
    let id = field!(at, Tool.id).read();
    // A zeroed NMHDR, as before: its tail padding is the named `_pad0`.
    let mut nm =
        NmHdr { hwnd_from: nt_types::narrow(h), id_from: nt_types::narrow(id), code: code as u32, ..NmHdr::default() };
    im::SendMessageW(owner, WM_NOTIFY, id, GuestPtr::of(&mut nm).addr())
}

/// Show tool `i`'s tip: its text, size and place (below the cursor, at
/// the tracking position, or centred under the tool), TTN_SHOW (TRUE: the
/// owner placed it), shown without activation.
fn show(h: u64, b: Block, i: usize, tracking: bool) {
    let text = fetch_text(h, b, i);
    if text == 0 || ctl::len(text) == 0 {
        ctl::free_text(text);
        pop(h, b);
        return;
    }
    ctl::free_text(get!(b, text));
    set!(b, text, text);
    let size = tt::size(text_size(h, b, text), margin(b));
    let at = tools(b).at(i);
    let flags = field!(at, Tool.flags).read();
    let r = if tracking {
        let p = get!(b, trackpos);
        let (x, y) = (p as u32 as i32, (p >> 32) as u32 as i32);
        tt::place((x, y), size, false, work_area(x, y))
    } else if flags & tt::TTF_CENTERTIP != 0 {
        let w = tool_window(at);
        let tool =
            if flags & tt::TTF_IDISHWND != 0 { ctl::client(w) } else { ctl::read_rect(field!(at, Tool.rect).addr()) };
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
    if get!(b, shown) != 0 {
        im::ShowWindow(h, 0);
    }
    // SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER.
    im::SetWindowPos(h, 0, r.l, r.t, r.width(), r.height(), 0x10 | 0x4 | 0x200);
    set!(b, shown, 1);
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
fn pop(h: u64, b: Block) {
    im::KillTimer(h, TIMER_SHOW);
    im::KillTimer(h, TIMER_POP);
    if get!(b, shown) != 0 {
        set!(b, shown, 0);
        im::ShowWindow(h, 0);
        set!(b, popped, u64::from(im::GetTickCount()));
        let cur = get!(b, cur).max(get!(b, track));
        if cur != 0 && (cur as usize) <= count(b) {
            notify_tool(h, b, cur as usize - 1, TTN_POP);
        }
    }
    if get!(b, cur) == 0 {
        im::KillTimer(h, TIMER_CHECK);
    }
}

/// TTM_RELAYEVENT: a mouse move starts the delay for the tool under the
/// cursor (the reshow delay right after a tip), or moves to another tool;
/// a button press hides the tip.
fn relay_event(h: u64, b: Block, msg: GuestPtr<Msg>) {
    if msg.is_null() || get!(b, active_off) != 0 || get!(b, track) != 0 {
        return;
    }
    let (w, m, lp) = (field!(msg, Msg.hwnd).read(), field!(msg, Msg.message).read(), field!(msg, Msg.l_param).read());
    match m {
        WM_MOUSEMOVE => {
            let (x, y) = ctl::point(nt_types::wide(lp));
            let found = tool_at(b, nt_types::wide(w), x, y).map(|i| i as u64 + 1).unwrap_or(0);
            if found == get!(b, cur) {
                return;
            }
            let was_shown = get!(b, shown) != 0;
            pop(h, b);
            set!(b, cur, found);
            if found == 0 {
                im::KillTimer(h, TIMER_CHECK);
                return;
            }
            let d = delays(b);
            let recent = u64::from(im::GetTickCount()).wrapping_sub(get!(b, popped)) < u64::from(d.initial);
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
fn still_on(b: Block) -> bool {
    let cur = get!(b, cur) as usize;
    if cur == 0 || cur > count(b) {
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
    if field!(at, Tool.flags).read() & tt::TTF_IDISHWND != 0 {
        return true;
    }
    let (x, y) = ctl::cursor_in(w);
    controls::tabs::contains(ctl::read_rect(field!(at, Tool.rect).addr()), x, y)
}

fn timer(h: u64, b: Block, id: u64) {
    match id {
        TIMER_SHOW => {
            im::KillTimer(h, TIMER_SHOW);
            let cur = get!(b, cur) as usize;
            if cur != 0 && cur <= count(b) && still_on(b) {
                show(h, b, cur - 1, false);
            } else {
                set!(b, cur, 0);
                pop(h, b);
            }
        }
        TIMER_POP => {
            pop(h, b);
        }
        _ => {
            if !still_on(b) {
                set!(b, cur, 0);
                pop(h, b);
                im::KillTimer(h, TIMER_CHECK);
            }
        }
    }
}

fn paint(h: u64, b: Block, hdc: u64) {
    let c = ctl::client(h);
    ctl::fill_rgb(hdc, c, colour(get!(b, bk), COLOR_INFOBK));
    ctl::frame(hdc, c, COLOR_INFOTEXT);
    let size = (c.width(), c.height());
    let mut r = tt::text_rect(size, margin(b));
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    let fg = colour(get!(b, fg), COLOR_INFOTEXT);
    let title = get!(b, title);
    if title != 0 {
        ctl::text(hdc, r, title, ctl::len(title), DT_SINGLELINE, fg);
        let (_, th) = ctl::extent(h, ctl::font(b.addr()), title, ctl::len(title));
        r.t += th + 2;
    }
    let s = get!(b, text);
    ctl::text(hdc, r, s, ctl::len(s), draw_format(h, b), fg);
    im::SelectObject(hdc, old);
}

/// TTM_TRACKACTIVATE: show or hide a tracking tool's tip at once.
fn track(h: u64, b: Block, on: bool, ti: Ti) {
    if !on {
        pop(h, b);
        set!(b, track, 0);
        return;
    }
    let Some(i) = named(b, ti) else { return };
    set!(b, track, i as u64 + 1);
    set!(b, cur, 0);
    show(h, b, i, true);
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, (size_of::<Tooltip>() / 8) as u64) {
                return 0;
            }
            let b = block(h);
            set!(b, maxw, u64::MAX);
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
            while count(b) > 0 {
                del_tool(h, b, count(b) - 1);
            }
            if !b.is_null() {
                tools(b).clear();
            }
            ctl::free_text(get!(b, text));
            ctl::free_text(get!(b, title));
            set!(b, text, 0);
            set!(b, title, 0);
            0
        }
        // The cursor goes through the tip; it never activates.
        WM_NCHITTEST => u64::MAX,
        WM_MOUSEACTIVATE => 3,
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => 1,
        WM_SETFONT => {
            set_common(b.addr(), cc::font, wp);
            0
        }
        WM_GETFONT => ctl::font(b.addr()),
        WM_TIMER => {
            timer(h, b, wp);
            0
        }
        WM_NOTIFYFORMAT => 2,
        WM_GETTEXT => ctl::put(lp, wp as i32, get!(b, text), false) as u64,
        WM_GETTEXTLENGTH => ctl::len(get!(b, text)) as u64,
        TTM_ACTIVATE => {
            set!(b, active_off, u64::from(wp == 0));
            if wp == 0 {
                set!(b, cur, 0);
                pop(h, b);
            }
            0
        }
        TTM_SETDELAYTIME => {
            let mut d = delays(b);
            d.set(wp as u32, i32::from(lp as u16 as i16), im::GetDoubleClickTime());
            set!(b, initial, u64::from(d.initial));
            set!(b, autopop, u64::from(d.autopop));
            set!(b, reshow, u64::from(d.reshow));
            set!(b, delays_set, u64::from(!(wp as u32 == tt::TTDT_AUTOMATIC && (lp as u16 as i16) < 0)));
            0
        }
        TTM_GETDELAYTIME => u64::from(delays(b).get(wp as u32)),
        TTM_ADDTOOLA | TTM_ADDTOOLW => add_tool(h, b, Ti::new(lp), m == TTM_ADDTOOLA),
        TTM_DELTOOLA | TTM_DELTOOLW => {
            if let Some(i) = named(b, Ti::new(lp)) {
                del_tool(h, b, i);
            }
            0
        }
        TTM_NEWTOOLRECTA | TTM_NEWTOOLRECTW => {
            let ti = Ti::new(lp);
            if let Some(i) = named(b, ti) {
                field!(tools(b).at(i), Tool.rect).write(field!(ti, TtToolInfoW.rect).read());
            }
            0
        }
        TTM_GETTOOLINFOA | TTM_GETTOOLINFOW => match named(b, Ti::new(lp)) {
            Some(i) => {
                fill_info(b, i, Ti::new(lp), m == TTM_GETTOOLINFOA);
                1
            }
            None => 0,
        },
        TTM_SETTOOLINFOA | TTM_SETTOOLINFOW => {
            let ti = Ti::new(lp);
            if let Some(i) = named(b, ti) {
                let at = tools(b).at(i);
                let ansi_bit = field!(at, Tool.flags).read() & T_ANSI;
                field!(at, Tool.flags).write(field!(ti, TtToolInfoW.flags).read() | ansi_bit);
                field!(at, Tool.rect).write(field!(ti, TtToolInfoW.rect).read());
                free_tool_text(at);
                field!(at, Tool.hinst).write(nt_types::wide(field!(ti, TtToolInfoW.hinst).read()));
                field!(at, Tool.text).write(text_of(ti, m == TTM_SETTOOLINFOA));
                if has_lparam(ti) {
                    field!(at, Tool.lparam).write(nt_types::wide(field!(ti, TtToolInfoW.lparam).read()));
                }
            }
            0
        }
        TTM_HITTESTA | TTM_HITTESTW => {
            if lp == 0 {
                return 0;
            }
            let hit = GuestPtr::<TtHitTestInfoW>::new(lp);
            let pt = field!(hit, TtHitTestInfoW.pt);
            let (w, x, y) =
                (field!(hit, TtHitTestInfoW.hwnd).read(), field!(pt, Point.x).read(), field!(pt, Point.y).read());
            match tool_at(b, nt_types::wide(w), x, y) {
                Some(i) => {
                    let ti = field!(hit, TtHitTestInfoW.ti);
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
            let ti = Ti::new(lp);
            if let Some(i) = named(b, ti) {
                let at = tools(b).at(i);
                let dst = field!(ti, TtToolInfoW.text).read();
                let s = field!(at, Tool.text).read();
                let n = if wp == 0 { 80 } else { wp as i32 };
                if s == TEXT_CALLBACK || s <= 0xFFFF {
                    let t = fetch_text(h, b, i);
                    ctl::put(nt_types::wide(dst), n, t, m == TTM_GETTEXTA);
                    ctl::free_text(t);
                } else {
                    ctl::put(nt_types::wide(dst), n, s, m == TTM_GETTEXTA);
                }
            }
            0
        }
        TTM_UPDATETIPTEXTA | TTM_UPDATETIPTEXTW => {
            let ti = Ti::new(lp);
            if let Some(i) = named(b, ti) {
                let at = tools(b).at(i);
                free_tool_text(at);
                field!(at, Tool.hinst).write(nt_types::wide(field!(ti, TtToolInfoW.hinst).read()));
                field!(at, Tool.text).write(text_of(ti, m == TTM_UPDATETIPTEXTA));
                if get!(b, shown) != 0 && (get!(b, cur) == i as u64 + 1 || get!(b, track) == i as u64 + 1) {
                    show(h, b, i, get!(b, track) != 0);
                }
            }
            0
        }
        ctl::TTM_GETTOOLCOUNT => count(b) as u64,
        TTM_ENUMTOOLSA | ctl::TTM_ENUMTOOLSW => {
            let ti = Ti::new(lp);
            if (wp as usize) < count(b) && valid(ti) {
                fill_info(b, wp as usize, ti, m == TTM_ENUMTOOLSA);
                1
            } else {
                0
            }
        }
        TTM_GETCURRENTTOOLA | TTM_GETCURRENTTOOLW => {
            let cur = if get!(b, shown) != 0 { get!(b, cur).max(get!(b, track)) } else { 0 };
            if cur == 0 {
                return 0;
            }
            let ti = Ti::new(lp);
            if valid(ti) {
                fill_info(b, cur as usize - 1, ti, m == TTM_GETCURRENTTOOLA);
            }
            1
        }
        TTM_WINDOWFROMPOINT => {
            let pt = GuestPtr::<Point>::new(lp);
            let (x, y) = (field!(pt, Point.x).read() as u32 as u64, field!(pt, Point.y).read() as u32 as u64);
            im::WindowFromPoint(x | (y << 32))
        }
        ctl::TTM_RELAYEVENT => {
            relay_event(h, b, GuestPtr::new(lp));
            0
        }
        TTM_TRACKACTIVATE => {
            track(h, b, wp != 0, Ti::new(lp));
            0
        }
        TTM_TRACKPOSITION => {
            let (x, y) = ctl::point(lp);
            set!(b, trackpos, u64::from(x as u32) | (u64::from(y as u32) << 32));
            let t = get!(b, track) as usize;
            if t != 0 && get!(b, shown) != 0 {
                show(h, b, t - 1, true);
            }
            0
        }
        TTM_SETTIPBKCOLOR => {
            set!(b, bk, (wp & 0xFFFF_FFFF) | 1 << 32);
            ctl::redraw(h);
            0
        }
        TTM_SETTIPTEXTCOLOR => {
            set!(b, fg, (wp & 0xFFFF_FFFF) | 1 << 32);
            ctl::redraw(h);
            0
        }
        TTM_GETTIPBKCOLOR => u64::from(colour(get!(b, bk), COLOR_INFOBK)),
        TTM_GETTIPTEXTCOLOR => u64::from(colour(get!(b, fg), COLOR_INFOTEXT)),
        TTM_SETMAXTIPWIDTH => {
            let old = get!(b, maxw);
            set!(b, maxw, i64::from(lp as u32 as i32) as u64);
            i64::from(old as i64 as i32) as u64
        }
        TTM_GETMAXTIPWIDTH => i64::from(get!(b, maxw) as i64 as i32) as u64,
        TTM_SETMARGIN => {
            if lp != 0 {
                let r = ctl::read_rect(lp);
                let v = u64::from(r.l as u16)
                    | u64::from(r.t as u16) << 16
                    | u64::from(r.r as u16) << 32
                    | u64::from(r.b as u16) << 48;
                set!(b, margin, v);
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
            set!(b, cur, 0);
            pop(h, b);
            0
        }
        TTM_POPUP => {
            let cur = get!(b, cur) as usize;
            if cur != 0 && cur <= count(b) {
                show(h, b, cur - 1, false);
            }
            0
        }
        TTM_UPDATE => {
            let cur = get!(b, cur).max(get!(b, track)) as usize;
            if cur != 0 && cur <= count(b) && get!(b, shown) != 0 {
                show(h, b, cur - 1, get!(b, track) != 0);
            }
            0
        }
        TTM_GETBUBBLESIZE => match named(b, Ti::new(lp)) {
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
            ctl::free_text(get!(b, title));
            set!(b, title, ctl::dup(lp, m == TTM_SETTITLEA));
            set!(b, title_icon, wp);
            1
        }
        TTM_GETTITLE => {
            if lp != 0 {
                let gt = GuestPtr::<TtGetTitle>::new(lp);
                field!(gt, TtGetTitle.bitmap).write(get!(b, title_icon) as u32);
                let n = field!(gt, TtGetTitle.cch).read() as i32;
                ctl::put(nt_types::wide(field!(gt, TtGetTitle.title).read()), n, get!(b, title), false);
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
