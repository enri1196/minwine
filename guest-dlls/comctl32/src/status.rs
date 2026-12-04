//! `msctls_statusbar32` (D440): parts, their text, icons, tips and
//! owner-drawn parts, simple mode, the size grip, sizing itself to its
//! parent and the classic look.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::status as sb;
use controls::theme::Rect;
use guest_common::ptr;

/// "msctls_statusbar32".
pub(crate) const CLASS: [u16; 19] =
    [109, 115, 99, 116, 108, 115, 95, 115, 116, 97, 116, 117, 115, 98, 97, 114, 51, 50, 0];

const SB_SETTEXTA: u32 = 0x401;
const SB_GETTEXTA: u32 = 0x402;
const SB_GETTEXTLENGTHA: u32 = 0x403;
const SB_SETPARTS: u32 = 0x404;
const SB_GETPARTS: u32 = 0x406;
const SB_GETBORDERS: u32 = 0x407;
const SB_SETMINHEIGHT: u32 = 0x408;
const SB_SIMPLE: u32 = 0x409;
const SB_GETRECT: u32 = 0x40A;
const SB_SETTEXTW: u32 = 0x40B;
const SB_GETTEXTLENGTHW: u32 = 0x40C;
const SB_GETTEXTW: u32 = 0x40D;
const SB_ISSIMPLE: u32 = 0x40E;
const SB_SETICON: u32 = 0x40F;
const SB_SETTIPTEXTA: u32 = 0x410;
const SB_SETTIPTEXTW: u32 = 0x411;
const SB_GETTIPTEXTA: u32 = 0x412;
const SB_GETTIPTEXTW: u32 = 0x413;
const SB_GETICON: u32 = 0x414;

const SBN_SIMPLEMODECHANGE: i32 = -880;
const CLR_DEFAULT: u64 = 0xFF00_0000;

// The block.
const PARTS: u64 = S_FIRST; // 3 slots
const S_SIMPLE: u64 = S_FIRST + 3;
/// The simple mode's part (a part record in the block's own memory).
const S_SIMPLE_PART: u64 = S_FIRST + 4; // PART / 8 slots
const S_MINH: u64 = S_FIRST + 10;
const S_BK: u64 = S_FIRST + 11;
const S_PLACING: u64 = S_FIRST + 12;
const SLOTS: u64 = S_FIRST + 13;

// A part: right edge, SBT_* type, text (or owner-draw data), icon, tip.
const P_EDGE: u64 = 0;
const P_TYPE: u64 = 4;
const P_TEXT: u64 = 8;
const P_ICON: u64 = 16;
const P_TIP: u64 = 24;
const PART: u64 = 48;

fn parts(b: u64) -> Arr {
    Arr { b, slot: PARTS, size: PART }
}

fn simple(b: u64) -> bool {
    get(b, S_SIMPLE) != 0
}

/// The part SB_SETTEXT's index names: SB_SIMPLEID is the simple part.
fn part_at(b: u64, i: u32) -> Option<u64> {
    if i == sb::SB_SIMPLEID {
        return Some(b + 8 * S_SIMPLE_PART);
    }
    let a = parts(b);
    ((i as usize) < a.len()).then(|| a.at(i as usize))
}

/// The part messages read: the simple part in simple mode.
fn shown_part(b: u64, i: usize) -> Option<u64> {
    if simple(b) {
        return (i == 0 || i == sb::SB_SIMPLEID as usize).then_some(b + 8 * S_SIMPLE_PART);
    }
    let a = parts(b);
    (i < a.len()).then(|| a.at(i))
}

fn owner_drawn(p: u64) -> bool {
    ptr::read_u32(p + P_TYPE) & sb::SBT_OWNERDRAW != 0
}

fn free_part(p: u64) {
    if !owner_drawn(p) {
        ctl::free_text(ptr::read_u64(p + P_TEXT));
    }
    ctl::free_text(ptr::read_u64(p + P_TIP));
}

fn rect_of(h: u64, b: u64, i: usize) -> Rect {
    let c = ctl::client(h);
    if simple(b) {
        return sb::part(c.width(), c.height(), 0, &|_| -1, 0);
    }
    let a = parts(b);
    sb::part(c.width(), c.height(), a.len(), &|k| ptr::read_u32(a.at(k) + P_EDGE) as i32, i)
}

fn height(h: u64, b: u64) -> i32 {
    sb::height(ctl::font_height(h, ctl::font(b)), get(b, S_MINH) as i32)
}

/// WM_SIZE: the bar goes to the bottom of its parent's client (the top
/// with CCS_TOP), as wide as it, as high as its font and minimum ask;
/// CCS_NOPARENTALIGN keeps its place and width, CCS_NORESIZE its size.
fn place(h: u64, b: u64) {
    let style = ctl::style(h);
    if style & 0x4 != 0 {
        return;
    }
    let parent = im::GetParent(h);
    let ch = height(h, b);
    let mut r = [0i32, 0, 0, ch];
    im::AdjustWindowRectEx(ptr::addr_of(&mut r), style, 0, im::GetWindowLongW(h, GWL_EXSTYLE));
    let wh = r[3] - r[1];
    if style & 0x8 != 0 || parent == 0 {
        let mut w = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut w));
        im::SetWindowPos(h, 0, 0, 0, w[2] - w[0], wh, 0x2 | 0x4 | 0x10);
        return;
    }
    let pc = ctl::client(parent);
    let y = if style & 3 == 1 { 0 } else { pc.b - wh };
    im::SetWindowPos(h, 0, 0, y, pc.width(), wh, 0x4 | 0x10);
}

fn set_text(h: u64, b: u64, wp: u64, lp: u64, ansi: bool) -> u64 {
    let i = (wp & 0xFF) as u32;
    let kind = (wp & 0xFF00) as u32;
    let Some(p) = part_at(b, i) else { return 0 };
    free_part(p);
    ptr::write_u32(p + P_TYPE, kind);
    if kind & sb::SBT_OWNERDRAW != 0 {
        ptr::write_u64(p + P_TEXT, lp);
    } else {
        ptr::write_u64(p + P_TEXT, ctl::dup(lp, ansi));
    }
    ptr::write_u64(p + P_TIP, 0);
    if i == sb::SB_SIMPLEID || !simple(b) {
        let r = if i == sb::SB_SIMPLEID { ctl::client(h) } else { rect_of(h, b, i as usize) };
        ctl::redraw_rect(h, r);
    }
    1
}

/// SB_GETTEXT's answer: the length and type, or an owner-drawn part's data
/// (Learn).
fn get_text(b: u64, wp: u64, lp: u64, ansi: bool) -> u64 {
    let Some(p) = shown_part(b, wp as usize) else { return 0 };
    if owner_drawn(p) {
        return ptr::read_u64(p + P_TEXT);
    }
    let s = ptr::read_u64(p + P_TEXT);
    let n = if lp != 0 { ctl::put(lp, 0x1_0000, s, ansi) } else { ctl::len(s) };
    let n = if ansi && lp == 0 {
        im::WideCharToMultiByte(0, 0, s, ctl::len(s) as i32, 0, 0, 0, 0).max(0) as usize
    } else {
        n
    };
    (n.min(0xFFFF) as u64) | (u64::from(ptr::read_u32(p + P_TYPE) & 0xFF00) << 16)
}

fn text_length(b: u64, wp: u64, ansi: bool) -> u64 {
    let Some(p) = shown_part(b, wp as usize) else { return 0 };
    if owner_drawn(p) {
        return u64::from(ptr::read_u32(p + P_TYPE) & 0xFF00) << 16;
    }
    let s = ptr::read_u64(p + P_TEXT);
    let n = if ansi {
        im::WideCharToMultiByte(0, 0, s, ctl::len(s) as i32, 0, 0, 0, 0).max(0) as usize
    } else {
        ctl::len(s)
    };
    (n.min(0xFFFF) as u64) | (u64::from(ptr::read_u32(p + P_TYPE) & 0xFF00) << 16)
}

fn set_parts(h: u64, b: u64, n: usize, edges: u64) -> u64 {
    if n == 0 || n > sb::MAX_PARTS || edges == 0 {
        return 0;
    }
    let a = parts(b);
    while a.len() > n {
        free_part(a.at(a.len() - 1));
        a.remove(a.len() - 1);
    }
    while a.len() < n {
        if a.insert(a.len()).is_none() {
            return 0;
        }
    }
    for k in 0..n {
        ptr::write_u32(a.at(k) + P_EDGE, ptr::read_u32(edges + 4 * k as u64));
    }
    ctl::redraw(h);
    1
}

// ------------------------------------------------------------ drawing

fn draw_part(h: u64, b: u64, hdc: u64, p: u64, r: Rect, i: u32) {
    let kind = ptr::read_u32(p + P_TYPE);
    if kind & sb::SBT_NOBORDERS == 0 {
        ctl::edge(hdc, r, if kind & sb::SBT_POPOUT != 0 { 0x4 } else { BDR_SUNKENOUTER }, BF_RECT);
    }
    let inner = Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
    if kind & sb::SBT_OWNERDRAW != 0 {
        // DRAWITEMSTRUCT: the part's index, the bar, its rectangle inside
        // the border, the 32 bits of data (Learn, "Owner-Drawn Status
        // Bars").
        let mut dis = [0u8; 64];
        let d = ptr::addr_of(&mut dis);
        let id = im::GetDlgCtrlID(h) as u32;
        ptr::write_u32(d + 4, id);
        ptr::write_u32(d + 8, i);
        ptr::write_u32(d + 12, 1);
        ptr::write_u64(d + 24, h);
        ptr::write_u64(d + 32, hdc);
        ctl::write_rect(d + 40, inner);
        ptr::write_u64(d + 56, ptr::read_u64(p + P_TEXT));
        let parent = common(b, cc::parent);
        if parent != 0 {
            im::SendMessageW(parent, WM_DRAWITEM, u64::from(id), d);
        }
        return;
    }
    let mut x = inner.l + sb::TEXT_MARGIN - 1;
    let icon = ptr::read_u64(p + P_ICON);
    if icon != 0 {
        let s = im::GetSystemMetrics(49).max(16);
        im::DrawIconEx(hdc, x, inner.t + (inner.height() - s) / 2, icon, s, s, 0, 0, 3);
        x += s + 2;
    }
    let s = ptr::read_u64(p + P_TEXT);
    let n = ctl::len(s);
    if n == 0 {
        return;
    }
    let text = Rect { l: x, t: inner.t, r: inner.r - sb::TEXT_MARGIN + 1, b: inner.b };
    let units = ptr::u16_slice_mut(s, n);
    let runs = sb::runs(units, kind & sb::SBT_NOTABPARSING == 0);
    let color = im::GetSysColor(COLOR_BTNTEXT);
    for (k, (a, z)) in runs.into_iter().enumerate() {
        let align = [0, DT_CENTER, DT_RIGHT][k];
        ctl::text(
            hdc,
            text,
            s + 2 * a as u64,
            z - a,
            align | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            color,
        );
    }
}

/// The size grip's diagonal lines at the bottom right.
fn draw_grip(hdc: u64, c: Rect) {
    let g = sb::grip(c.height()).min(16);
    let (r, bt) = (c.r - 1, c.b - 1);
    let mut k = 3;
    while k < g {
        ctl::line(hdc, r - k, bt, r + 1, bt - k - 1, COLOR_BTNHIGHLIGHT);
        ctl::line(hdc, r - k + 1, bt, r + 1, bt - k, COLOR_BTNSHADOW);
        ctl::line(hdc, r - k + 2, bt, r + 1, bt - k + 1, COLOR_BTNSHADOW);
        k += 4;
    }
}

fn background(b: u64) -> Option<u32> {
    let v = get(b, S_BK);
    (v != 0 && v != CLR_DEFAULT).then_some(v as u32)
}

fn paint(h: u64, b: u64, hdc: u64) {
    let c = ctl::client(h);
    let old = im::SelectObject(hdc, ctl::font(b));
    if simple(b) {
        draw_part(h, b, hdc, b + 8 * S_SIMPLE_PART, rect_of(h, b, 0), sb::SB_SIMPLEID);
    } else {
        let a = parts(b);
        for i in 0..a.len() {
            draw_part(h, b, hdc, a.at(i), rect_of(h, b, i), i as u32);
        }
    }
    if ctl::style(h) & sb::SBARS_SIZEGRIP != 0 {
        draw_grip(hdc, c);
    }
    im::SelectObject(hdc, old);
}

fn click(h: u64, b: u64, code: i32, lp: u64) {
    let (x, y) = ctl::point(lp);
    let c = ctl::client(h);
    let i = if simple(b) {
        Some(sb::SB_SIMPLEID as usize)
    } else {
        let a = parts(b);
        sb::part_at(c.width(), c.height(), a.len(), &|k| ptr::read_u32(a.at(k) + P_EDGE) as i32, x)
    };
    let i = i.map_or(u64::MAX, |i| i as u64);
    ctl::notify_mouse(h, code, i, 0, (x, y), 0);
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let b = ctl::block(h);
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, SLOTS) {
                return 0;
            }
            let b = ctl::block(h);
            // One part across the bar, its text the window name.
            if let Some(p) = parts(b).insert(0) {
                ptr::write_u32(p + P_EDGE, u32::MAX);
                ptr::write_u64(p + P_TEXT, ctl::dup(ptr::read_u64(lp + 56), false));
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            place(h, b);
            0
        }
        WM_DESTROY => {
            let a = parts(b);
            for i in 0..a.len() {
                free_part(a.at(i));
            }
            a.clear();
            free_part(b + 8 * S_SIMPLE_PART);
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_SIZE => {
            // The parent's WM_SIZE handed on (or the bar's own): fit it
            // again; the WM_SIZE that fitting sends is not.
            if get(b, S_PLACING) == 0 {
                set(b, S_PLACING, 1);
                place(h, b);
                set(b, S_PLACING, 0);
            }
            ctl::redraw(h);
            0
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => {
            match background(b) {
                Some(c) => ctl::fill_rgb(wp, ctl::client(h), c),
                None => ctl::fill(wp, ctl::client(h), COLOR_BTNFACE),
            }
            1
        }
        WM_SETFONT => {
            set_common(b, cc::font, wp);
            if lp & 0xFFFF != 0 {
                ctl::redraw(h);
            }
            0
        }
        WM_GETFONT => common(b, cc::font),
        WM_SETTEXT => set_text(h, b, 0, lp, false),
        WM_GETTEXT => match shown_part(b, 0) {
            Some(p) if !owner_drawn(p) => ctl::put(lp, wp as i32, ptr::read_u64(p + P_TEXT), false) as u64,
            _ => 0,
        },
        WM_GETTEXTLENGTH => match shown_part(b, 0) {
            Some(p) if !owner_drawn(p) => ctl::len(ptr::read_u64(p + P_TEXT)) as u64,
            _ => 0,
        },
        WM_NCHITTEST => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            if ctl::style(h) & sb::SBARS_SIZEGRIP != 0 && r == 1 {
                let mut pt = [ctl::point(lp).0, ctl::point(lp).1];
                im::ScreenToClient(h, ptr::addr_of(&mut pt));
                let c = ctl::client(h);
                let root = im::GetAncestor(h, 2);
                // HTBOTTOMRIGHT on the grip of a parent that is not
                // maximized.
                if sb::on_grip(c.width(), c.height(), pt[0], pt[1])
                    && root != 0
                    && im::GetWindowLongW(root, GWL_STYLE) & 0x0100_0000 == 0
                {
                    return 17;
                }
            }
            r
        }
        0xA1 if wp == 17 => {
            // A press on the grip sizes the toplevel (SC_SIZE from the
            // bottom right).
            let root = im::GetAncestor(h, 2);
            if root != 0 {
                im::SendMessageW(root, 0x112, 0xF008, lp);
            }
            0
        }
        WM_LBUTTONUP => {
            click(h, b, NM_CLICK, lp);
            0
        }
        WM_LBUTTONDBLCLK => {
            click(h, b, NM_DBLCLK, lp);
            0
        }
        WM_RBUTTONUP => {
            click(h, b, NM_RCLICK, lp);
            0
        }
        WM_RBUTTONDBLCLK => {
            click(h, b, NM_RDBLCLK, lp);
            0
        }
        WM_NOTIFYFORMAT => ctl::notify_format(h, b, lp),
        SB_SETTEXTA | SB_SETTEXTW => set_text(h, b, wp, lp, m == SB_SETTEXTA),
        SB_GETTEXTA | SB_GETTEXTW => get_text(b, wp, lp, m == SB_GETTEXTA),
        SB_GETTEXTLENGTHA | SB_GETTEXTLENGTHW => text_length(b, wp, m == SB_GETTEXTLENGTHA),
        SB_SETPARTS => set_parts(h, b, wp as usize, lp),
        SB_GETPARTS => {
            let a = parts(b);
            if lp != 0 {
                for k in 0..a.len().min(wp as usize) {
                    ptr::write_u32(lp + 4 * k as u64, ptr::read_u32(a.at(k) + P_EDGE));
                }
            }
            if simple(b) { 1 } else { a.len() as u64 }
        }
        SB_GETBORDERS => {
            if lp == 0 {
                return 0;
            }
            for (k, v) in sb::BORDERS.iter().enumerate() {
                ptr::write_u32(lp + 4 * k as u64, *v as u32);
            }
            1
        }
        SB_SETMINHEIGHT => {
            set(b, S_MINH, wp & 0xFFFF_FFFF);
            0
        }
        SB_SIMPLE => {
            let on = wp & 0xFF != 0;
            if on != simple(b) {
                set(b, S_SIMPLE, u64::from(on));
                ctl::redraw(h);
                ctl::notify_code(h, SBN_SIMPLEMODECHANGE);
            }
            0
        }
        SB_ISSIMPLE => u64::from(simple(b)),
        SB_GETRECT => {
            let i = wp as usize;
            let n = if simple(b) { 1 } else { parts(b).len() };
            if i >= n || lp == 0 {
                return 0;
            }
            ctl::write_rect(lp, rect_of(h, b, i));
            1
        }
        SB_SETICON => {
            let p = if wp as i32 == -1 { Some(b + 8 * S_SIMPLE_PART) } else { part_at(b, wp as u32) };
            match p {
                Some(p) => {
                    ptr::write_u64(p + P_ICON, lp);
                    ctl::redraw(h);
                    1
                }
                None => 0,
            }
        }
        SB_GETICON => {
            let p = if wp as i32 == -1 { Some(b + 8 * S_SIMPLE_PART) } else { part_at(b, wp as u32) };
            p.map_or(0, |p| ptr::read_u64(p + P_ICON))
        }
        SB_SETTIPTEXTA | SB_SETTIPTEXTW => {
            if let Some(p) = part_at(b, wp as u32) {
                ctl::free_text(ptr::read_u64(p + P_TIP));
                ptr::write_u64(p + P_TIP, ctl::dup(lp, m == SB_SETTIPTEXTA));
            }
            0
        }
        SB_GETTIPTEXTA | SB_GETTIPTEXTW => {
            let (i, n) = (wp as u16 as u32, (wp >> 16) as u16 as i32);
            if let Some(p) = part_at(b, i) {
                ctl::put(lp, n, ptr::read_u64(p + P_TIP), m == SB_GETTIPTEXTA);
            }
            0
        }
        CCM_SETBKCOLOR => {
            let old = match get(b, S_BK) {
                0 => CLR_DEFAULT,
                v => v,
            };
            set(b, S_BK, lp & 0xFFFF_FFFF);
            ctl::redraw(h);
            old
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
