//! `ReBarWindow32` (D440): bands holding child windows, their rows and
//! sizes, headers, background bitmaps, chevrons, the rebar's height and
//! its notifications, and the classic look.
//!
//! A band's child window becomes the rebar's child, and the rebar hands
//! its children's WM_NOTIFY and WM_COMMAND on to its own parent (as
//! Windows' rebar does: a toolbar in a band reports to the rebar's
//! parent).

use crate::ctl::{self, *};
use crate::imagelist as il;
use crate::imports as im;
use controls::rebar::{self as rl, Band, Metrics};
use controls::theme::Rect;
use guest_common::ptr;

/// "ReBarWindow32".
pub(crate) const CLASS: [u16; 14] = [82, 101, 66, 97, 114, 87, 105, 110, 100, 111, 119, 51, 50, 0];

const RB_INSERTBANDA: u32 = 0x401;
const RB_DELETEBAND: u32 = 0x402;
const RB_GETBARINFO: u32 = 0x403;
const RB_SETBARINFO: u32 = 0x404;
const RB_SETBANDINFOA: u32 = 0x406;
const RB_SETPARENT: u32 = 0x407;
const RB_HITTEST: u32 = 0x408;
const RB_GETRECT: u32 = 0x409;
const RB_INSERTBANDW: u32 = 0x40A;
const RB_SETBANDINFOW: u32 = 0x40B;
const RB_GETBANDCOUNT: u32 = 0x40C;
const RB_GETROWCOUNT: u32 = 0x40D;
const RB_GETROWHEIGHT: u32 = 0x40E;
const RB_IDTOINDEX: u32 = 0x410;
const RB_GETTOOLTIPS: u32 = 0x411;
const RB_SETTOOLTIPS: u32 = 0x412;
const RB_SETBKCOLOR: u32 = 0x413;
const RB_GETBKCOLOR: u32 = 0x414;
const RB_SETTEXTCOLOR: u32 = 0x415;
const RB_GETTEXTCOLOR: u32 = 0x416;
const RB_SIZETORECT: u32 = 0x417;
const RB_BEGINDRAG: u32 = 0x418;
const RB_ENDDRAG: u32 = 0x419;
const RB_DRAGMOVE: u32 = 0x41A;
const RB_GETBARHEIGHT: u32 = 0x41B;
const RB_GETBANDINFOW: u32 = 0x41C;
const RB_GETBANDINFOA: u32 = 0x41D;
const RB_MINIMIZEBAND: u32 = 0x41E;
const RB_MAXIMIZEBAND: u32 = 0x41F;
const RB_GETBANDBORDERS: u32 = 0x422;
const RB_SHOWBAND: u32 = 0x423;
const RB_SETPALETTE: u32 = 0x425;
const RB_GETPALETTE: u32 = 0x426;
const RB_MOVEBAND: u32 = 0x427;
const RB_GETBANDMARGINS: u32 = 0x428;
const RB_SETEXTENDEDSTYLE: u32 = 0x429;
const RB_GETEXTENDEDSTYLE: u32 = 0x42A;
const RB_PUSHCHEVRON: u32 = 0x42B;
const RB_SETBANDWIDTH: u32 = 0x42C;

const RBN_HEIGHTCHANGE: i32 = -831;
const RBN_DELETINGBAND: i32 = -837;
const RBN_DELETEDBAND: i32 = -838;
const RBN_CHEVRONPUSHED: i32 = -841;

const RBBIM_STYLE: u32 = 0x1;
const RBBIM_COLORS: u32 = 0x2;
const RBBIM_TEXT: u32 = 0x4;
const RBBIM_IMAGE: u32 = 0x8;
const RBBIM_CHILD: u32 = 0x10;
const RBBIM_CHILDSIZE: u32 = 0x20;
const RBBIM_SIZE: u32 = 0x40;
const RBBIM_BACKGROUND: u32 = 0x80;
const RBBIM_ID: u32 = 0x100;
const RBBIM_IDEALSIZE: u32 = 0x200;
const RBBIM_LPARAM: u32 = 0x400;
const RBBIM_HEADERSIZE: u32 = 0x800;
const RBBIM_CHEVRONLOCATION: u32 = 0x1000;
const RBBIM_CHEVRONSTATE: u32 = 0x2000;

const RBHT_NOWHERE: u32 = 1;
const RBHT_CAPTION: u32 = 2;
const RBHT_CLIENT: u32 = 3;
const RBHT_GRABBER: u32 = 4;
const RBHT_CHEVRON: u32 = 8;

const STATE_SYSTEM_PRESSED: u32 = 0x8;
const STATE_SYSTEM_HOTTRACKED: u32 = 0x80;
const CLR_NONE: u64 = 0xFFFF_FFFF;
const CLR_DEFAULT: u64 = 0xFF00_0000;

// The block.
const BANDS: u64 = S_FIRST; // 3 slots
const S_HIML: u64 = S_FIRST + 3;
/// Colours with bit 32 set when set.
const S_BK: u64 = S_FIRST + 4;
const S_FG: u64 = S_FIRST + 5;
const S_HEIGHT: u64 = S_FIRST + 6;
const S_ROWS: u64 = S_FIRST + 7;
const S_TIP: u64 = S_FIRST + 8;
const S_EXSTYLE: u64 = S_FIRST + 9;
const S_PALETTE: u64 = S_FIRST + 10;
/// The band whose chevron is hot, index + 1.
const S_HOT: u64 = S_FIRST + 11;
const S_SIZING: u64 = S_FIRST + 12;
const SLOTS: u64 = S_FIRST + 13;

// A band.
const D_STYLE: u64 = 0;
const D_FORE: u64 = 4;
const D_BACK: u64 = 8;
/// Our flags: bit 0 the colours were set, bit 1 cxHeader was set.
const D_FLAGS: u64 = 12;
const D_TEXT: u64 = 16;
const D_IMAGE: u64 = 24;
const D_CHILD: u64 = 32;
const D_MINCX: u64 = 40;
const D_MINCY: u64 = 44;
const D_CX: u64 = 48;
const D_CY: u64 = 52;
const D_MAXCY: u64 = 56;
const D_INTEGRAL: u64 = 60;
const D_IDEAL: u64 = 64;
const D_HEADER: u64 = 68;
const D_BITMAP: u64 = 72;
const D_ID: u64 = 80;
const D_CHEVSTATE: u64 = 84;
const D_LPARAM: u64 = 88;
const D_RECT: u64 = 96;
const D_CHILDRECT: u64 = 112;
const D_CHEVRON: u64 = 128;
const D_HASCHEV: u64 = 144;
const BAND: u64 = 152;

fn bands(b: u64) -> Arr {
    Arr { b, slot: BANDS, size: BAND }
}

fn u(p: u64) -> u32 {
    ptr::read_u32(p)
}

/// The band's header text and image width.
fn header_width(h: u64, b: u64, at: u64) -> i32 {
    if u(at + D_FLAGS) & 2 != 0 {
        return u(at + D_HEADER) as i32;
    }
    let s = ptr::read_u64(at + D_TEXT);
    let mut w = 0;
    if ctl::len(s) > 0 {
        w += ctl::extent(h, ctl::font(b), s, ctl::len(s)).0;
    }
    let img = u(at + D_IMAGE) as i32;
    let himl = get(b, S_HIML);
    if img >= 0 && himl != 0 {
        let (mut cx, mut cy) = (0i32, 0i32);
        il::ImageList_GetIconSize(himl, ptr::addr_of(&mut cx), ptr::addr_of(&mut cy));
        w += cx + if w > 0 { 2 } else { 0 };
    }
    w
}

fn band_of(h: u64, b: u64, i: usize) -> Band {
    let at = bands(b).at(i);
    Band {
        style: u(at + D_STYLE),
        cx: u(at + D_CX) as i32,
        min_cx: u(at + D_MINCX) as i32,
        min_cy: u(at + D_MINCY) as i32,
        max_cy: u(at + D_MAXCY) as i32,
        cy: u(at + D_CY) as i32,
        ideal: u(at + D_IDEAL) as i32,
        header: header_width(h, b, at),
        has_child: ptr::read_u64(at + D_CHILD) != 0,
    }
}

fn metrics(h: u64, b: u64) -> Metrics {
    let a = bands(b);
    let shown = (0..a.len()).filter(|&i| u(a.at(i) + D_STYLE) & rl::RBBS_HIDDEN == 0).count();
    Metrics { width: ctl::client(h).width(), style: ctl::style(h), shown }
}

/// Lay the bands out, move their children, and fit the rebar's height
/// (RBN_HEIGHTCHANGE when it changed).
fn relayout(h: u64, b: u64) {
    let m = metrics(h, b);
    let a = bands(b);
    for i in 0..a.len() {
        ptr::write_u32(a.at(i) + D_HASCHEV, 0);
    }
    let (height, rows) = rl::layout(&m, a.len(), &|i| band_of(h, b, i), &mut |i, p| {
        let at = a.at(i);
        ctl::write_rect(at + D_RECT, p.band);
        ctl::write_rect(at + D_CHILDRECT, p.child);
        if let Some(c) = p.chevron {
            ctl::write_rect(at + D_CHEVRON, c);
            ptr::write_u32(at + D_HASCHEV, 1);
        }
    });
    set(b, S_ROWS, u64::from(rows));
    for i in 0..a.len() {
        let at = a.at(i);
        let child = ptr::read_u64(at + D_CHILD);
        if child == 0 {
            continue;
        }
        if u(at + D_STYLE) & rl::RBBS_HIDDEN != 0 {
            im::ShowWindow(child, 0);
            continue;
        }
        let r = ctl::read_rect(at + D_CHILDRECT);
        // SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW.
        im::SetWindowPos(child, 0, r.l, r.t, r.width().max(0), r.height().max(0), 0x4 | 0x10 | 0x40);
    }
    let old = get(b, S_HEIGHT) as i32;
    set(b, S_HEIGHT, height as u64);
    if old != height && get(b, S_SIZING) == 0 {
        set(b, S_SIZING, 1);
        fit(h, b, height);
        set(b, S_SIZING, 0);
        ctl::notify_code(h, RBN_HEIGHTCHANGE);
    }
    ctl::redraw(h);
}

/// The rebar takes its bands' height: at its place with
/// CCS_NOPARENTALIGN, else at the parent's top (or bottom) across it;
/// CCS_NORESIZE keeps its size.
fn fit(h: u64, b: u64, height: i32) {
    let style = ctl::style(h);
    if style & 0x4 != 0 {
        return;
    }
    let mut r = [0i32, 0, 0, height];
    im::AdjustWindowRectEx(ptr::addr_of(&mut r), style, 0, im::GetWindowLongW(h, GWL_EXSTYLE));
    let wh = r[3] - r[1];
    let parent = im::GetParent(h);
    if style & 0x8 != 0 || parent == 0 {
        let mut w = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut w));
        im::SetWindowPos(h, 0, 0, 0, w[2] - w[0], wh, 0x2 | 0x4 | 0x10);
    } else {
        let pc = ctl::client(parent);
        let y = if style & 3 == 3 { pc.b - wh } else { 0 };
        im::SetWindowPos(h, 0, 0, y, pc.width(), wh, 0x4 | 0x10);
    }
    let _ = b;
}

/// REBARBANDINFO's fields under its mask into band `at` (fields past
/// cbSize are not read).
fn set_band(h: u64, at: u64, p: u64, ansi: bool) {
    let size = u(p);
    let mask = u(p + 4);
    let has = |end: u32| size >= end;
    if mask & RBBIM_STYLE != 0 {
        ptr::write_u32(at + D_STYLE, u(p + 8));
    }
    if mask & RBBIM_COLORS != 0 {
        ptr::write_u32(at + D_FORE, u(p + 12));
        ptr::write_u32(at + D_BACK, u(p + 16));
        ptr::write_u32(at + D_FLAGS, u(at + D_FLAGS) | 1);
    }
    if mask & RBBIM_TEXT != 0 {
        ctl::free_text(ptr::read_u64(at + D_TEXT));
        ptr::write_u64(at + D_TEXT, ctl::dup(ptr::read_u64(p + 24), ansi));
    }
    if mask & RBBIM_IMAGE != 0 {
        ptr::write_u32(at + D_IMAGE, u(p + 36));
    }
    if mask & RBBIM_CHILD != 0 {
        let old = ptr::read_u64(at + D_CHILD);
        let child = ptr::read_u64(p + 40);
        if old != 0 && old != child {
            im::ShowWindow(old, 0);
        }
        ptr::write_u64(at + D_CHILD, child);
        if child != 0 && im::GetParent(child) != h {
            im::SetParent(child, h);
        }
    }
    if mask & RBBIM_CHILDSIZE != 0 {
        ptr::write_u32(at + D_MINCX, u(p + 48));
        ptr::write_u32(at + D_MINCY, u(p + 52));
        if has(88) {
            ptr::write_u32(at + D_CY, u(p + 76));
            ptr::write_u32(at + D_MAXCY, u(p + 80));
            ptr::write_u32(at + D_INTEGRAL, u(p + 84));
        }
    }
    if mask & RBBIM_SIZE != 0 {
        ptr::write_u32(at + D_CX, u(p + 56));
    }
    if mask & RBBIM_BACKGROUND != 0 {
        ptr::write_u64(at + D_BITMAP, ptr::read_u64(p + 64));
    }
    if mask & RBBIM_ID != 0 {
        ptr::write_u32(at + D_ID, u(p + 72));
    }
    if mask & RBBIM_IDEALSIZE != 0 && has(92) {
        ptr::write_u32(at + D_IDEAL, u(p + 88));
    }
    if mask & RBBIM_LPARAM != 0 && has(104) {
        ptr::write_u64(at + D_LPARAM, ptr::read_u64(p + 96));
    }
    if mask & RBBIM_HEADERSIZE != 0 && has(108) {
        ptr::write_u32(at + D_HEADER, u(p + 104));
        ptr::write_u32(at + D_FLAGS, u(at + D_FLAGS) | 2);
    }
}

fn get_band(h: u64, b: u64, at: u64, p: u64, ansi: bool) {
    let size = u(p);
    let mask = u(p + 4);
    let has = |end: u32| size >= end;
    if mask & RBBIM_STYLE != 0 {
        ptr::write_u32(p + 8, u(at + D_STYLE));
    }
    if mask & RBBIM_COLORS != 0 {
        let set_c = u(at + D_FLAGS) & 1 != 0;
        ptr::write_u32(p + 12, if set_c { u(at + D_FORE) } else { im::GetSysColor(COLOR_BTNTEXT) });
        ptr::write_u32(p + 16, if set_c { u(at + D_BACK) } else { im::GetSysColor(COLOR_BTNFACE) });
    }
    if mask & RBBIM_TEXT != 0 {
        ctl::put(ptr::read_u64(p + 24), u(p + 32) as i32, ptr::read_u64(at + D_TEXT), ansi);
    }
    if mask & RBBIM_IMAGE != 0 {
        ptr::write_u32(p + 36, u(at + D_IMAGE));
    }
    if mask & RBBIM_CHILD != 0 {
        ptr::write_u64(p + 40, ptr::read_u64(at + D_CHILD));
    }
    if mask & RBBIM_CHILDSIZE != 0 {
        ptr::write_u32(p + 48, u(at + D_MINCX));
        ptr::write_u32(p + 52, u(at + D_MINCY));
        if has(88) {
            ptr::write_u32(p + 76, u(at + D_CY));
            ptr::write_u32(p + 80, u(at + D_MAXCY));
            ptr::write_u32(p + 84, u(at + D_INTEGRAL));
        }
    }
    if mask & RBBIM_SIZE != 0 {
        let r = ctl::read_rect(at + D_RECT);
        let cx = if r.is_empty() { u(at + D_CX) } else { r.width() as u32 };
        ptr::write_u32(p + 56, cx);
    }
    if mask & RBBIM_BACKGROUND != 0 {
        ptr::write_u64(p + 64, ptr::read_u64(at + D_BITMAP));
    }
    if mask & RBBIM_ID != 0 {
        ptr::write_u32(p + 72, u(at + D_ID));
    }
    if mask & RBBIM_IDEALSIZE != 0 && has(92) {
        ptr::write_u32(p + 88, u(at + D_IDEAL));
    }
    if mask & RBBIM_LPARAM != 0 && has(104) {
        ptr::write_u64(p + 96, ptr::read_u64(at + D_LPARAM));
    }
    if mask & RBBIM_HEADERSIZE != 0 && has(108) {
        let m = metrics(h, b);
        ptr::write_u32(p + 104, rl::header(&m, &band_of_at(h, b, at)) as u32);
    }
    if mask & RBBIM_CHEVRONLOCATION != 0 && has(124) {
        let r = if u(at + D_HASCHEV) != 0 { ctl::read_rect(at + D_CHEVRON) } else { Rect::default() };
        ctl::write_rect(p + 108, r);
    }
    if mask & RBBIM_CHEVRONSTATE != 0 && has(128) {
        ptr::write_u32(p + 124, u(at + D_CHEVSTATE));
    }
}

fn band_of_at(h: u64, b: u64, at: u64) -> Band {
    let a = bands(b);
    let i = ((at - a.at(0)) / BAND) as usize;
    band_of(h, b, i)
}

fn valid_info(p: u64) -> bool {
    // REBARBANDINFO_V3_SIZE (through wID) at least.
    p != 0 && u(p) >= 76
}

fn insert(h: u64, b: u64, i: i64, p: u64, ansi: bool) -> u64 {
    if !valid_info(p) {
        return 0;
    }
    let a = bands(b);
    let at_index = if i < 0 { a.len() } else { (i as usize).min(a.len()) };
    let Some(at) = a.insert(at_index) else { return 0 };
    ptr::write_u32(at + D_IMAGE, u32::MAX);
    set_band(h, at, p, ansi);
    relayout(h, b);
    1
}

/// RB_DELETEBAND: RBN_DELETINGBAND, the band out (its child hidden, not
/// destroyed), RBN_DELETEDBAND.
fn delete(h: u64, b: u64, i: usize) -> u64 {
    let a = bands(b);
    if i >= a.len() {
        return 0;
    }
    let notify = |code: i32, b: u64| {
        let at = bands(b).at(i.min(bands(b).len().saturating_sub(1)));
        let mut nm = [0u8; 48];
        let p = ptr::addr_of(&mut nm);
        ptr::write_u32(p + 24, RBBIM_STYLE | RBBIM_ID | RBBIM_LPARAM);
        ptr::write_u32(p + 28, i as u32);
        if code == RBN_DELETINGBAND {
            ptr::write_u32(p + 32, u(at + D_STYLE));
            ptr::write_u32(p + 36, u(at + D_ID));
            ptr::write_u64(p + 40, ptr::read_u64(at + D_LPARAM));
        }
        ctl::notify(h, p, code);
    };
    notify(RBN_DELETINGBAND, b);
    let at = a.at(i);
    let child = ptr::read_u64(at + D_CHILD);
    if child != 0 {
        im::ShowWindow(child, 0);
    }
    ctl::free_text(ptr::read_u64(at + D_TEXT));
    a.remove(i);
    let mut nm = [0u8; 48];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u32(p + 28, i as u32);
    ctl::notify(h, p, RBN_DELETEDBAND);
    set(b, S_HOT, 0);
    relayout(h, b);
    1
}

fn index_of(b: u64, id: u64) -> Option<usize> {
    let a = bands(b);
    (0..a.len()).find(|&i| u(a.at(i) + D_ID) == id as u32)
}

fn hit(h: u64, b: u64, x: i32, y: i32) -> (Option<usize>, u32) {
    let a = bands(b);
    let m = metrics(h, b);
    for i in 0..a.len() {
        let at = a.at(i);
        if u(at + D_STYLE) & rl::RBBS_HIDDEN != 0 {
            continue;
        }
        let r = ctl::read_rect(at + D_RECT);
        if !controls::tabs::contains(r, x, y) {
            continue;
        }
        if u(at + D_HASCHEV) != 0 && controls::tabs::contains(ctl::read_rect(at + D_CHEVRON), x, y) {
            return (Some(i), RBHT_CHEVRON);
        }
        let band = band_of(h, b, i);
        let g = if rl::gripper(&m, &band) { rl::GRIPPER } else { 0 };
        let flags = if x < r.l + g {
            RBHT_GRABBER
        } else if x < r.l + rl::header(&m, &band) {
            RBHT_CAPTION
        } else {
            RBHT_CLIENT
        };
        return (Some(i), flags);
    }
    (None, RBHT_NOWHERE)
}

fn chevron(h: u64, b: u64, i: usize, app: u64) {
    let a = bands(b);
    if i >= a.len() || u(a.at(i) + D_HASCHEV) == 0 {
        return;
    }
    let at = a.at(i);
    ptr::write_u32(at + D_CHEVSTATE, u(at + D_CHEVSTATE) | STATE_SYSTEM_PRESSED);
    ctl::redraw(h);
    // NMREBARCHEVRON: uBand, wID, lParam, rc, lParamNM.
    let mut nm = [0u8; 64];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u32(p + 24, i as u32);
    ptr::write_u32(p + 28, u(at + D_ID));
    ptr::write_u64(p + 32, ptr::read_u64(at + D_LPARAM));
    ctl::write_rect(p + 40, ctl::read_rect(at + D_CHEVRON));
    ptr::write_u64(p + 56, app);
    ctl::notify(h, p, RBN_CHEVRONPUSHED);
    if i < bands(b).len() {
        let at = bands(b).at(i);
        ptr::write_u32(at + D_CHEVSTATE, u(at + D_CHEVSTATE) & !STATE_SYSTEM_PRESSED);
        ctl::redraw(h);
    }
}

// ------------------------------------------------------------ drawing

fn colour(b: u64, slot: u64) -> Option<u32> {
    let v = get(b, slot);
    (v >> 32 != 0 && v as u32 != CLR_NONE as u32 && v as u32 != CLR_DEFAULT as u32).then_some(v as u32)
}

fn draw_band(h: u64, b: u64, hdc: u64, m: &Metrics, i: usize) {
    let at = bands(b).at(i);
    let style = u(at + D_STYLE);
    if style & rl::RBBS_HIDDEN != 0 {
        return;
    }
    let r = ctl::read_rect(at + D_RECT);
    let bitmap = ptr::read_u64(at + D_BITMAP);
    if bitmap != 0 {
        let brush = im::CreatePatternBrush(bitmap);
        let mut a = ctl::arr(r);
        im::FillRect(hdc, ptr::addr_of(&mut a), brush);
        im::DeleteObject(brush);
    } else if u(at + D_FLAGS) & 1 != 0 {
        ctl::fill_rgb(hdc, r, u(at + D_BACK));
    }
    let band = band_of(h, b, i);
    let mut x = r.l;
    if rl::gripper(m, &band) {
        let g = Rect { l: r.l + 2, t: r.t + 2, r: r.l + 5, b: r.b - 2 };
        ctl::edge(hdc, g, 0x4, BF_RECT);
        x += rl::GRIPPER;
    }
    let s = ptr::read_u64(at + D_TEXT);
    if band.header > 0 && style & rl::RBBS_HIDETITLE == 0 {
        x += rl::HEADER_MARGIN;
        let img = u(at + D_IMAGE) as i32;
        let himl = get(b, S_HIML);
        if img >= 0 && himl != 0 {
            let (mut cx, mut cy) = (0i32, 0i32);
            il::ImageList_GetIconSize(himl, ptr::addr_of(&mut cx), ptr::addr_of(&mut cy));
            il::ImageList_Draw(himl, img, hdc, x, r.t + (r.height() - cy) / 2, 1);
            x += cx + 2;
        }
        if ctl::len(s) > 0 {
            let fg = if u(at + D_FLAGS) & 1 != 0 {
                u(at + D_FORE)
            } else {
                colour(b, S_FG).unwrap_or(im::GetSysColor(COLOR_BTNTEXT))
            };
            let tr = Rect { l: x, t: r.t, r: r.l + rl::header(m, &band), b: r.b };
            ctl::text(hdc, tr, s, ctl::len(s), DT_SINGLELINE | DT_VCENTER, fg);
        }
    }
    if style & rl::RBBS_CHILDEDGE != 0 {
        let c = ctl::read_rect(at + D_CHILDRECT);
        ctl::edge(hdc, Rect { l: c.l - 1, t: c.t - 1, r: c.r + 1, b: c.b + 1 }, BDR_SUNKENOUTER, BF_TOP | BF_BOTTOM);
    }
    if u(at + D_HASCHEV) != 0 {
        let c = ctl::read_rect(at + D_CHEVRON);
        let st = u(at + D_CHEVSTATE);
        if st & STATE_SYSTEM_PRESSED != 0 {
            ctl::edge(hdc, c, BDR_SUNKENOUTER, BF_RECT);
        } else if st & STATE_SYSTEM_HOTTRACKED != 0 {
            ctl::edge(hdc, c, 0x4, BF_RECT);
        }
        // The chevron: two small right-pointing arrows.
        let (cx, cy) = (c.l + c.width() / 2 - 3, c.t + 6);
        for k in 0..2 {
            let x0 = cx + 4 * k;
            for d in 0..3 {
                ctl::fill(hdc, Rect { l: x0 + d, t: cy + d, r: x0 + d + 1, b: cy + d + 1 }, COLOR_BTNTEXT);
                ctl::fill(hdc, Rect { l: x0 + d, t: cy + 4 - d, r: x0 + d + 1, b: cy + 5 - d }, COLOR_BTNTEXT);
            }
        }
    }
}

fn paint(h: u64, b: u64, hdc: u64) {
    let c = ctl::client(h);
    let mut nm = [0u8; 80];
    let p = ptr::addr_of(&mut nm);
    let first = ctl::custom_draw(h, p, CDDS_PREPAINT, hdc, c, 0, 0, 0);
    if first & CDRF_SKIPDEFAULT != 0 {
        return;
    }
    let old = im::SelectObject(hdc, ctl::font(b));
    let m = metrics(h, b);
    let a = bands(b);
    let borders = m.style & rl::RBS_BANDBORDERS != 0;
    for i in 0..a.len() {
        let at = a.at(i);
        let r = ctl::read_rect(at + D_RECT);
        let mut answer = 0;
        if first & CDRF_NOTIFYITEMDRAW != 0 {
            answer =
                ctl::custom_draw(h, p, CDDS_ITEM | CDDS_PREPAINT, hdc, r, i as u64, 0, ptr::read_u64(at + D_LPARAM));
        }
        if answer & CDRF_SKIPDEFAULT == 0 {
            draw_band(h, b, hdc, &m, i);
        }
        if borders && u(at + D_STYLE) & rl::RBBS_HIDDEN == 0 {
            // The etched lines after a band and under its row.
            if r.r < c.r {
                ctl::edge(hdc, Rect { l: r.r, t: r.t, r: r.r + rl::BORDER, b: r.b }, EDGE_ETCHED, BF_LEFT);
            }
            if r.b < c.b {
                ctl::edge(hdc, Rect { l: r.l, t: r.b, r: r.r + rl::BORDER, b: r.b + rl::BORDER }, EDGE_ETCHED, BF_TOP);
            }
        }
        if answer & CDRF_NOTIFYPOSTPAINT != 0 {
            ctl::custom_draw(h, p, CDDS_ITEM | CDDS_POSTPAINT, hdc, r, i as u64, 0, ptr::read_u64(at + D_LPARAM));
        }
    }
    if first & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(h, p, CDDS_POSTPAINT, hdc, c, 0, 0, 0);
    }
    im::SelectObject(hdc, old);
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn limited(what: &[u8]) {
    static NOTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
    if !NOTED.swap(true, core::sync::atomic::Ordering::Relaxed) {
        crate::log(&[b"comctl32: rebar ", what, b" (band dragging) is not implemented (D440)"]);
    }
}

extern "system" fn proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let b = ctl::block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, SLOTS) {
                return 0;
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            relayout(h, b);
            0
        }
        WM_DESTROY => {
            let a = bands(b);
            for i in 0..a.len() {
                ctl::free_text(ptr::read_u64(a.at(i) + D_TEXT));
            }
            a.clear();
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_SIZE => {
            if get(b, S_SIZING) == 0 {
                relayout(h, b);
            }
            0
        }
        WM_STYLECHANGED => {
            relayout(h, b);
            0
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => {
            match colour(b, S_BK) {
                Some(c) => ctl::fill_rgb(wp, ctl::client(h), c),
                None => ctl::fill(wp, ctl::client(h), COLOR_BTNFACE),
            }
            1
        }
        WM_SETFONT => {
            set_common(b, cc::font, wp);
            relayout(h, b);
            0
        }
        WM_GETFONT => common(b, cc::font),
        // The children's notifications and commands go to the parent.
        WM_NOTIFY | WM_COMMAND => ctl::forward(h, m, wp, lp),
        WM_NOTIFYFORMAT => ctl::notify_format(h, b, lp),
        WM_LBUTTONDOWN => {
            let (x, y) = ctl::point(lp);
            if let (Some(i), RBHT_CHEVRON) = hit(h, b, x, y) {
                chevron(h, b, i, 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ctl::point(lp);
            let hot = match hit(h, b, x, y) {
                (Some(i), RBHT_CHEVRON) => i as u64 + 1,
                _ => 0,
            };
            let old = get(b, S_HOT);
            if hot != old {
                let a = bands(b);
                for (k, on) in [(old, false), (hot, true)] {
                    if k != 0 && (k as usize) <= a.len() {
                        let at = a.at(k as usize - 1);
                        let s = u(at + D_CHEVSTATE);
                        ptr::write_u32(
                            at + D_CHEVSTATE,
                            if on { s | STATE_SYSTEM_HOTTRACKED } else { s & !STATE_SYSTEM_HOTTRACKED },
                        );
                    }
                }
                set(b, S_HOT, hot);
                ctl::redraw(h);
                ctl::track_leave(h);
            }
            0
        }
        WM_MOUSELEAVE => {
            let hot = get(b, S_HOT) as usize;
            if hot != 0 && hot <= bands(b).len() {
                let at = bands(b).at(hot - 1);
                ptr::write_u32(at + D_CHEVSTATE, u(at + D_CHEVSTATE) & !STATE_SYSTEM_HOTTRACKED);
                ctl::redraw(h);
            }
            set(b, S_HOT, 0);
            0
        }
        RB_INSERTBANDA | RB_INSERTBANDW => insert(h, b, wp as i32 as i64, lp, m == RB_INSERTBANDA),
        RB_DELETEBAND => delete(h, b, wp as usize),
        RB_GETBARINFO => {
            if lp != 0 && u(lp) >= 16 {
                ptr::write_u64(lp + 8, get(b, S_HIML));
                1
            } else {
                0
            }
        }
        RB_SETBARINFO => {
            if lp == 0 || u(lp) < 16 {
                return 0;
            }
            if u(lp + 4) & 1 != 0 {
                set(b, S_HIML, ptr::read_u64(lp + 8));
            }
            relayout(h, b);
            1
        }
        RB_SETBANDINFOA | RB_SETBANDINFOW => {
            if !valid_info(lp) || wp as usize >= bands(b).len() {
                return 0;
            }
            set_band(h, bands(b).at(wp as usize), lp, m == RB_SETBANDINFOA);
            relayout(h, b);
            1
        }
        RB_GETBANDINFOA | RB_GETBANDINFOW => {
            if !valid_info(lp) || wp as usize >= bands(b).len() {
                return 0;
            }
            get_band(h, b, bands(b).at(wp as usize), lp, m == RB_GETBANDINFOA);
            1
        }
        RB_SETPARENT => {
            let old = common(b, cc::parent);
            set_common(b, cc::parent, wp);
            old
        }
        RB_HITTEST => {
            if lp == 0 {
                return u64::MAX;
            }
            let (x, y) = (u(lp) as i32, u(lp + 4) as i32);
            let (i, flags) = hit(h, b, x, y);
            ptr::write_u32(lp + 8, flags);
            let i = i.map_or(-1, |i| i as i32);
            ptr::write_u32(lp + 12, i as u32);
            i as i64 as u64
        }
        RB_GETRECT => {
            if wp as usize >= bands(b).len() || lp == 0 {
                return 0;
            }
            ctl::write_rect(lp, ctl::read_rect(bands(b).at(wp as usize) + D_RECT));
            1
        }
        RB_GETBANDCOUNT => bands(b).len() as u64,
        RB_GETROWCOUNT => get(b, S_ROWS),
        RB_GETROWHEIGHT => {
            if wp as usize >= bands(b).len() {
                return 0;
            }
            ctl::read_rect(bands(b).at(wp as usize) + D_RECT).height() as u64
        }
        RB_IDTOINDEX => index_of(b, wp).map_or(u64::MAX, |i| i as u64),
        RB_GETTOOLTIPS => get(b, S_TIP),
        RB_SETTOOLTIPS => {
            set(b, S_TIP, wp);
            0
        }
        RB_SETBKCOLOR | RB_SETTEXTCOLOR => {
            let slot = if m == RB_SETBKCOLOR { S_BK } else { S_FG };
            let old = get(b, slot);
            set(b, slot, (lp & 0xFFFF_FFFF) | 1 << 32);
            ctl::redraw(h);
            if old >> 32 != 0 { old & 0xFFFF_FFFF } else { CLR_NONE }
        }
        RB_GETBKCOLOR => colour(b, S_BK).map_or(CLR_NONE, u64::from),
        RB_GETTEXTCOLOR => colour(b, S_FG).map_or(CLR_NONE, u64::from),
        RB_SIZETORECT => {
            if lp != 0 {
                let r = ctl::read_rect(lp);
                im::SetWindowPos(h, 0, 0, 0, r.width(), r.height(), 0x2 | 0x4 | 0x10);
            }
            relayout(h, b);
            1
        }
        RB_GETBARHEIGHT => get(b, S_HEIGHT),
        RB_MINIMIZEBAND | RB_MAXIMIZEBAND => {
            let i = wp as usize;
            if i >= bands(b).len() {
                return 0;
            }
            let at = bands(b).at(i);
            let band = band_of(h, b, i);
            let mt = metrics(h, b);
            let cx = if m == RB_MINIMIZEBAND {
                rl::min_width(&mt, &band)
            } else if lp != 0 && band.ideal > 0 {
                rl::header(&mt, &band) + band.ideal
            } else {
                mt.width
            };
            ptr::write_u32(at + D_CX, cx as u32);
            relayout(h, b);
            0
        }
        RB_GETBANDBORDERS => {
            let i = wp as usize;
            if i >= bands(b).len() || lp == 0 {
                return 0;
            }
            let band = band_of(h, b, i);
            let edge = if band.style & rl::RBBS_CHILDEDGE != 0 { rl::CHILD_EDGE } else { 0 };
            ctl::write_rect(lp, Rect { l: rl::header(&metrics(h, b), &band), t: edge, r: 0, b: edge });
            0
        }
        RB_SHOWBAND => {
            let i = wp as usize;
            if i >= bands(b).len() {
                return 0;
            }
            let at = bands(b).at(i);
            let s = u(at + D_STYLE);
            ptr::write_u32(at + D_STYLE, if lp != 0 { s & !rl::RBBS_HIDDEN } else { s | rl::RBBS_HIDDEN });
            relayout(h, b);
            1
        }
        RB_SETPALETTE => {
            let old = get(b, S_PALETTE);
            set(b, S_PALETTE, lp);
            old
        }
        RB_GETPALETTE => get(b, S_PALETTE),
        RB_MOVEBAND => {
            let n = bands(b).len();
            if wp as usize >= n || lp as usize >= n {
                return 0;
            }
            bands(b).shift(wp as usize, lp as usize);
            relayout(h, b);
            1
        }
        RB_GETBANDMARGINS => {
            if lp != 0 {
                ptr::fill(lp, 16, 0);
            }
            0
        }
        RB_SETEXTENDEDSTYLE => {
            let old = get(b, S_EXSTYLE);
            let mask = if wp == 0 { 0xFFFF_FFFF } else { wp };
            set(b, S_EXSTYLE, (old & !mask) | (lp & mask));
            old
        }
        RB_GETEXTENDEDSTYLE => get(b, S_EXSTYLE),
        RB_PUSHCHEVRON => {
            chevron(h, b, wp as usize, lp);
            0
        }
        RB_SETBANDWIDTH => {
            let i = wp as usize;
            if i >= bands(b).len() {
                return 0;
            }
            ptr::write_u32(bands(b).at(i) + D_CX, lp as u32);
            relayout(h, b);
            1
        }
        RB_BEGINDRAG | RB_ENDDRAG | RB_DRAGMOVE => {
            limited(b"RB_BEGINDRAG, RB_DRAGMOVE and RB_ENDDRAG");
            0
        }
        CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => 1,
        CCM_GETVERSION => {
            if crate::v6() {
                6
            } else {
                5
            }
        }
        CCM_SETWINDOWTHEME => 0,
        _ => im::DefWindowProcW(h, m, wp, lp),
    }
}
