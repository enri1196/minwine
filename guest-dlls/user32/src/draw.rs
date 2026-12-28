//! The drawing helpers (M9 Task 26, D371, D387): system colours, DrawText,
//! DrawEdge, DrawFocusRect, FrameRect and DrawFrameControl in Windows'
//! classic look, through GDI's bridge operations and the text output of
//! D385.

use crate::old::imports::{self as k, HeapBlock};
use crate::old::ptr::{GuestPtr, GuestSlice};
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use guest_common::field;
use nt_types::abi::{DrawTextParams, TextMetricW};
use nt_types::window::{self as op, gdi_text as t};
use nt_types::{Ptr, SPtr};

const COLOR_WINDOW: u64 = 5;
const COLOR_WINDOWFRAME: u64 = 6;
const COLOR_MENUTEXT: u64 = 7;
const COLOR_WINDOWTEXT: u64 = 8;
const COLOR_3DFACE: u64 = 15;
const COLOR_3DSHADOW: u64 = 16;
const COLOR_GRAYTEXT: u64 = 17;
const COLOR_3DHILIGHT: u64 = 20;
const COLOR_3DDKSHADOW: u64 = 21;
const COLOR_3DLIGHT: u64 = 22;
const DSTINVERT: u64 = 0x0055_0009;

/// GetSysColor: COLOR_* 0 to 30 (run r3 help-syscolors); another index is
/// 0 with ERROR_INVALID_PARAMETER (help-syscolor-bad).
#[unsafe(no_mangle)]
pub extern "system" fn GetSysColor(index: i32) -> u32 {
    match crate::old::settings::color(index) {
        Some(color) => color,
        None => {
            ptr::set_last_error(87);
            0
        }
    }
}

/// GetSysColorBrush: one shared stock brush per colour; 0 with no error
/// for a bad index (run r3 help-syscolorbrush-*).
#[unsafe(no_mangle)]
pub extern "system" fn GetSysColorBrush(index: i32) -> u64 {
    call_e(op::GDI_STOCK, &[i64::from(index) as u64, 1]).0
}

/// [`fill`] for the title bars.
pub(crate) fn fill_color(hdc: u64, r: Rc, color: u64) {
    fill(hdc, r, color);
}

/// Fill `r` with system colour `color` (a `COLOR_* + 1` brush).
fn fill(hdc: u64, r: Rc, color: u64) {
    if r.empty() {
        return;
    }
    let mut b = r.abi();
    let _ = call_e(op::GDI_FILL_RECT, &[hdc, ptr::addr_of(&mut b), color + 1]);
}

fn fill_brush(hdc: u64, r: Rc, brush: u64) {
    if r.empty() {
        return;
    }
    let mut b = r.abi();
    let _ = call_e(op::GDI_FILL_RECT, &[hdc, ptr::addr_of(&mut b), brush]);
}

fn px(hdc: u64, x: i32, y: i32, color: u64) {
    fill(hdc, Rc { l: x, t: y, r: x + 1, b: y + 1 }, color);
}

// ------------------------------------------------------------ edges and frames

const BF_LEFT: u32 = 1;
const BF_TOP: u32 = 2;
const BF_RIGHT: u32 = 4;
const BF_BOTTOM: u32 = 8;
const BF_DIAGONAL: u32 = 0x10;
const BF_MIDDLE: u32 = 0x800;
const BF_SOFT: u32 = 0x1000;
const BF_ADJUST: u32 = 0x2000;
const BF_FLAT: u32 = 0x4000;
const BF_MONO: u32 = 0x8000;

/// One layer of an edge: lines on the sides `flags` names, `tl` on the
/// left and top, `br` on the right and bottom; the rectangle shrinks.
fn layer(hdc: u64, r: &mut Rc, flags: u32, tl: u64, br: u64) {
    if flags & BF_LEFT != 0 {
        fill(hdc, Rc { l: r.l, t: r.t, r: r.l + 1, b: r.b }, tl);
    }
    if flags & BF_TOP != 0 {
        fill(hdc, Rc { l: r.l, t: r.t, r: r.r, b: r.t + 1 }, tl);
    }
    if flags & BF_RIGHT != 0 {
        fill(hdc, Rc { l: r.r - 1, t: r.t, r: r.r, b: r.b }, br);
    }
    if flags & BF_BOTTOM != 0 {
        fill(hdc, Rc { l: r.l, t: r.b - 1, r: r.r, b: r.b }, br);
    }
    if flags & BF_LEFT != 0 {
        r.l += 1;
    }
    if flags & BF_TOP != 0 {
        r.t += 1;
    }
    if flags & BF_RIGHT != 0 {
        r.r -= 1;
    }
    if flags & BF_BOTTOM != 0 {
        r.b -= 1;
    }
}

fn edge(hdc: u64, r: &mut Rc, edge: u32, flags: u32) {
    let outer = edge & 3;
    let inner = (edge >> 2) & 3;
    let (o_tl, o_br, i_tl, i_br) = if flags & BF_MONO != 0 {
        (COLOR_WINDOWFRAME, COLOR_WINDOWFRAME, COLOR_WINDOW, COLOR_WINDOW)
    } else if flags & BF_FLAT != 0 {
        (COLOR_3DSHADOW, COLOR_3DSHADOW, COLOR_3DFACE, COLOR_3DFACE)
    } else {
        let soft = flags & BF_SOFT != 0;
        let o = match outer {
            1 => (if soft { COLOR_3DHILIGHT } else { COLOR_3DLIGHT }, COLOR_3DDKSHADOW),
            _ => (COLOR_3DSHADOW, COLOR_3DHILIGHT),
        };
        let i = match inner {
            1 => (if soft { COLOR_3DLIGHT } else { COLOR_3DHILIGHT }, COLOR_3DSHADOW),
            _ => (COLOR_3DDKSHADOW, COLOR_3DLIGHT),
        };
        (o.0, o.1, i.0, i.1)
    };
    if outer != 0 {
        layer(hdc, r, flags, o_tl, o_br);
    }
    if inner != 0 {
        layer(hdc, r, flags, i_tl, i_br);
    }
    if flags & BF_MIDDLE != 0 {
        fill(hdc, *r, if flags & BF_MONO != 0 { COLOR_WINDOW } else { COLOR_3DFACE });
    }
}

/// DrawEdge in the classic colours (raised: 3D light and dark shadow
/// outside, highlight and shadow inside; sunken the reverse); BF_ADJUST
/// writes back the rectangle inside the edge (run r3
/// help-drawedge-adjusted 12,12,58,38). Diagonal edges are not drawn:
/// ERROR_NOT_SUPPORTED.
#[unsafe(no_mangle)]
pub extern "system" fn DrawEdge(hdc: SPtr, rc: Ptr, kind: u32, flags: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let rc = nt_types::wide(rc);
    if rc == 0 {
        return 0;
    }
    if flags & BF_DIAGONAL != 0 {
        ptr::set_last_error(50);
        return 0;
    }
    let mut r = Rc::read(rc);
    edge(hdc, &mut r, kind, flags);
    if flags & BF_ADJUST != 0 {
        r.write(rc);
    }
    1
}

/// DrawFocusRect: a dotted outline, every other pixel inverted (drawn
/// twice it goes away, as Windows' XOR does). Only what the DC's clipping lets
/// through is visited, whatever the rectangle's size.
#[unsafe(no_mangle)]
pub extern "system" fn DrawFocusRect(hdc: SPtr, rc: Ptr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let rc = nt_types::wide(rc);
    if rc == 0 {
        return 0;
    }
    let r = Rc::read(rc);
    if r.empty() {
        return 1;
    }
    let mut shown = nt_types::abi::Rect::default();
    let (_, e) = call_e(op::GDI_DC, &[op::gdi_dc::CLIP_BOX, hdc, ptr::addr_of(&mut shown)]);
    if e != 0 {
        ptr::set_last_error(e);
        return 0;
    }
    let dot = |x: i64, y: i64| {
        let _ = call_e(op::GDI_PATBLT, &[hdc, x as u64, y as u64, 1, 1, DSTINVERT]);
    };
    let [l, t, right, bottom] = [r.l, r.t, r.r, r.b].map(i64::from);
    // The dots of `from..to` within `a` and `b`, in either order (a mapping may
    // turn the box) and a unit past them, as logical units are rounded.
    let dots = |from: i64, to: i64, a: i32, b: i32| {
        let (a, b) = (i64::from(a.min(b)) - 1, i64::from(a.max(b)) + 1);
        let first = if a > from { a + ((a - from) & 1) } else { from };
        (first..to.min(b)).step_by(2)
    };
    let (across, down) = (dots(l, right, shown.left, shown.right), dots(t + 2, bottom - 1, shown.top, shown.bottom));
    // A metafile's DC has no edge near, and each dot is a record: more of them
    // than this it does not get (D1313).
    const MOST: usize = 1 << 15;
    if crate::old::meta::is_meta(hdc) && [&across, &down].iter().any(|d| d.size_hint().0 > MOST) {
        return 0;
    }
    for x in across {
        dot(x, t);
        if bottom - 1 > t {
            dot(x, bottom - 1);
        }
    }
    for y in down {
        dot(l, y);
        if right - 1 > l {
            dot(right - 1, y);
        }
    }
    1
}

/// FrameRect: a one-pixel border in `brush`.
#[unsafe(no_mangle)]
pub extern "system" fn FrameRect(hdc: SPtr, rc: Ptr, brush: SPtr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let rc = nt_types::wide(rc);
    let brush = nt_types::wide_s(brush);
    if rc == 0 {
        return 0;
    }
    let r = Rc::read(rc);
    if r.empty() {
        return 0;
    }
    fill_brush(hdc, Rc { l: r.l, t: r.t, r: r.r, b: r.t + 1 }, brush);
    fill_brush(hdc, Rc { l: r.l, t: r.b - 1, r: r.r, b: r.b }, brush);
    fill_brush(hdc, Rc { l: r.l, t: r.t, r: r.l + 1, b: r.b }, brush);
    fill_brush(hdc, Rc { l: r.r - 1, t: r.t, r: r.r, b: r.b }, brush);
    1
}

/// `BOOL InvertRect(HDC hDC, const RECT *lprc)`: every pixel inside the
/// other way round; twice is as before (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InvertRect(hdc: SPtr, rc: Ptr) -> u32 {
    let (hdc, rc) = (nt_types::wide_s(hdc), nt_types::wide(rc));
    if rc == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    let r = Rc::read(rc);
    let s = |v: i32| i64::from(v) as u64;
    let (w, h) = (r.r.wrapping_sub(r.l), r.b.wrapping_sub(r.t));
    crate::old::call(op::GDI_PATBLT, &[hdc, s(r.l), s(r.t), s(w), s(h), DSTINVERT]) as u32
}

/// The classic 7 by 7 check mark, as the x of each lit pixel per row.
const CHECK: [&[i32]; 7] = [&[6], &[5, 6], &[0, 4, 5, 6], &[0, 1, 3, 4, 5], &[0, 1, 2, 3, 4], &[1, 2, 3], &[2]];

fn check_mark(hdc: u64, cx: i32, cy: i32, color: u64) {
    for (y, row) in CHECK.iter().enumerate() {
        for &x in row.iter() {
            px(hdc, cx - 3 + x, cy - 3 + y as i32, color);
        }
    }
}

/// A filled disc of radius `rad` at (`cx`, `cy`), by rows.
fn disc(hdc: u64, cx: i32, cy: i32, rad: i32, color: u64) {
    for dy in -rad..=rad {
        let mut w = 0;
        while (w + 1) * (w + 1) + dy * dy <= rad * rad {
            w += 1;
        }
        fill(hdc, Rc { l: cx - w, t: cy + dy, r: cx + w + 1, b: cy + dy + 1 }, color);
    }
}

/// A solid triangle pointing `dir` (0 up, 1 down, 2 left, 3 right) of half
/// size `s` centred at (`cx`, `cy`).
fn triangle(hdc: u64, cx: i32, cy: i32, s: i32, dir: u32, color: u64) {
    for i in 0..s {
        let (len, off) = (2 * (s - 1 - i) + 1, i - s / 2);
        let r = match dir {
            0 => Rc { l: cx - (len / 2), t: cy - off, r: cx + len / 2 + 1, b: cy - off + 1 },
            1 => Rc { l: cx - (len / 2), t: cy + off, r: cx + len / 2 + 1, b: cy + off + 1 },
            2 => Rc { l: cx - off, t: cy - (len / 2), r: cx - off + 1, b: cy + len / 2 + 1 },
            _ => Rc { l: cx + off, t: cy - (len / 2), r: cx + off + 1, b: cy + len / 2 + 1 },
        };
        fill(hdc, r, color);
    }
}

const DFC_CAPTION: u32 = 1;
const DFC_MENU: u32 = 2;
const DFC_SCROLL: u32 = 3;
const DFC_BUTTON: u32 = 4;
const DFC_POPUPMENU: u32 = 5;
const DFCS_INACTIVE: u32 = 0x100;
const DFCS_PUSHED: u32 = 0x200;
const DFCS_CHECKED: u32 = 0x400;
const DFCS_TRANSPARENT: u32 = 0x800;
const DFCS_ADJUSTRECT: u32 = 0x2000;
const DFCS_FLAT: u32 = 0x4000;
const DFCS_MONO: u32 = 0x8000;

/// A push button's face: raised, or sunken when pushed; the face inside.
fn push_face(hdc: u64, r: &mut Rc, state: u32) {
    let flat = if state & DFCS_FLAT != 0 { BF_FLAT } else { 0 } | if state & DFCS_MONO != 0 { BF_MONO } else { 0 };
    let kind = if state & (DFCS_PUSHED | DFCS_CHECKED) != 0 { 0xA } else { 5 };
    edge(hdc, r, kind, 0xF | BF_MIDDLE | BF_SOFT | flat);
}

/// DrawFrameControl in the classic look: buttons (push, check box, radio
/// button, three-state), menu glyphs (arrow, check, bullet), scroll arrows
/// and caption buttons; another type is FALSE with no error (run r3
/// help-drawframecontrol-bad 0 12345). It ends with no error (run r3
/// help-drawframecontrol 1 0).
#[unsafe(no_mangle)]
pub extern "system" fn DrawFrameControl(hdc: SPtr, rc: Ptr, kind: u32, state: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let rc = nt_types::wide(rc);
    if rc == 0 || !(DFC_CAPTION..=DFC_POPUPMENU).contains(&kind) {
        return 0;
    }
    let mut r = Rc::read(rc);
    let sub = state & 0xFF;
    let ink = if state & DFCS_INACTIVE != 0 { COLOR_GRAYTEXT } else { COLOR_WINDOWTEXT };
    let (cx, cy) = ((r.l + r.r) / 2, (r.t + r.b) / 2);
    match kind {
        DFC_BUTTON if sub & 0x10 != 0 => push_face(hdc, &mut r, state),
        DFC_BUTTON if sub & 0x6 != 0 => {
            // A radio button: a sunken disc, the dot when checked.
            let rad = ((r.r - r.l).min(r.b - r.t) / 2 - 1).max(2);
            disc(hdc, cx, cy, rad, COLOR_3DSHADOW);
            disc(hdc, cx + 1, cy + 1, rad - 1, COLOR_3DHILIGHT);
            disc(
                hdc,
                cx,
                cy,
                rad - 1,
                if state & (DFCS_INACTIVE | DFCS_PUSHED) != 0 { COLOR_3DFACE } else { COLOR_WINDOW },
            );
            if state & DFCS_CHECKED != 0 {
                disc(hdc, cx, cy, (rad / 3).max(1), ink);
            }
        }
        DFC_BUTTON => {
            // A check box (or three-state box): sunken, white unless
            // inactive or pushed (or the three-state box's indeterminate
            // state, gray).
            let three = sub & 0x8 != 0;
            let face = if state & (DFCS_INACTIVE | DFCS_PUSHED) != 0 || (three && state & DFCS_CHECKED != 0) {
                COLOR_3DFACE
            } else {
                COLOR_WINDOW
            };
            edge(hdc, &mut r, 0xA, 0xF);
            fill(hdc, r, face);
            if state & DFCS_CHECKED != 0 {
                check_mark(hdc, cx, cy, if three { COLOR_3DSHADOW } else { ink });
            }
        }
        DFC_MENU | DFC_POPUPMENU => {
            if state & DFCS_TRANSPARENT == 0 {
                fill(hdc, r, COLOR_WINDOW);
            }
            match sub {
                1 => check_mark(hdc, cx, cy, COLOR_MENUTEXT),
                2 => disc(hdc, cx, cy, 2, COLOR_MENUTEXT),
                _ => triangle(hdc, cx, cy, 4, 3, COLOR_MENUTEXT),
            }
        }
        DFC_SCROLL => {
            push_face(hdc, &mut r, state);
            let s = ((r.r - r.l).min(r.b - r.t) / 3).max(2);
            match sub {
                0 => triangle(hdc, cx, cy, s, 0, ink),
                1 | 5 => triangle(hdc, cx, cy, s, 1, ink),
                2 => triangle(hdc, cx, cy, s, 2, ink),
                3 => triangle(hdc, cx, cy, s, 3, ink),
                _ => {}
            }
        }
        _ => {
            // DFC_CAPTION: close, minimize, maximize, restore, help.
            push_face(hdc, &mut r, state);
            let s = ((r.r - r.l).min(r.b - r.t) / 3).max(2);
            match sub {
                0 => {
                    for i in -s..=s {
                        px(hdc, cx + i, cy + i, ink);
                        px(hdc, cx + i, cy - i, ink);
                    }
                }
                1 => fill(hdc, Rc { l: cx - s, t: cy + s - 1, r: cx + s, b: cy + s + 1 }, ink),
                2 | 3 => {
                    let b = Rc { l: cx - s, t: cy - s, r: cx + s, b: cy + s };
                    fill(hdc, Rc { b: b.t + 2, ..b }, ink);
                    fill(hdc, Rc { r: b.l + 1, ..b }, ink);
                    fill(hdc, Rc { l: b.r - 1, ..b }, ink);
                    fill(hdc, Rc { t: b.b - 1, ..b }, ink);
                }
                _ => triangle(hdc, cx, cy, s, 1, ink),
            }
        }
    }
    if state & DFCS_ADJUSTRECT != 0 {
        r.write(rc);
    }
    ptr::set_last_error(0);
    1
}

// ------------------------------------------------------------ DrawText

const DT_CENTER: u32 = 0x1;
const DT_RIGHT: u32 = 0x2;
const DT_VCENTER: u32 = 0x4;
const DT_BOTTOM: u32 = 0x8;
const DT_WORDBREAK: u32 = 0x10;
const DT_SINGLELINE: u32 = 0x20;
const DT_EXPANDTABS: u32 = 0x40;
const DT_TABSTOP: u32 = 0x80;
const DT_NOCLIP: u32 = 0x100;
const DT_EXTERNALLEADING: u32 = 0x200;
const DT_CALCRECT: u32 = 0x400;
const DT_NOPREFIX: u32 = 0x800;
const DT_EDITCONTROL: u32 = 0x2000;
const DT_PATH_ELLIPSIS: u32 = 0x4000;
const DT_END_ELLIPSIS: u32 = 0x8000;
const DT_MODIFYSTRING: u32 = 0x10000;
const DT_WORD_ELLIPSIS: u32 = 0x40000;
const DT_HIDEPREFIX: u32 = 0x10_0000;
const DT_PREFIXONLY: u32 = 0x20_0000;
const ETO_CLIPPED: u64 = 4;
const TAB: u16 = 9;
const ELLIPSIS: [u16; 3] = [0x2E, 0x2E, 0x2E];

pub(crate) struct Metrics {
    pub height: i32,
    ascent: i32,
    pub ave: i32,
    external: i32,
}

pub(crate) fn metrics(hdc: u64) -> Option<Metrics> {
    let mut tm = TextMetricW::default();
    let p = GuestPtr::of(&mut tm);
    let (ok, _) = call_e(op::GDI_TEXT, &[t::METRICS, hdc, p.addr(), 0]);
    if ok == 0 {
        return None;
    }
    let tm = p.read();
    Some(Metrics { height: tm.height, ascent: tm.ascent, ave: tm.ave_char_width, external: tm.external_leading })
}

/// The width of `n` units at `s` in `hdc`'s font, and each unit's extent
/// into `dx` (when not 0). DrawText's text is kerned, TextOut's is not (native
/// run 51923981536, D1404).
pub(crate) fn extent(hdc: u64, s: u64, n: usize, dx: u64) -> i32 {
    measure(hdc, s, n, dx, true)
}

/// The width of `n` units at `s` as TextOut draws them, without kerning.
pub(crate) fn plain_extent(hdc: u64, s: u64, n: usize) -> i32 {
    measure(hdc, s, n, 0, false)
}

fn measure(hdc: u64, s: u64, n: usize, dx: u64, kerned: bool) -> i32 {
    if n == 0 {
        return 0;
    }
    let mut size = [0i32; 2];
    let args = [t::EXTENT, hdc, s, n as u64, u64::MAX, 0, dx, ptr::addr_of(&mut size), u64::from(kerned)];
    let (ok, _) = call_e(op::GDI_TEXT, &args);
    if ok == 0 { 0 } else { size[0] }
}

/// A buffer of UTF-16 units (heap memory, user32 has no allocator): a
/// `proc::buf` scratch block whose units the host also reads (extents,
/// ExtTextOut), each reached through a GuestPtr.
struct Units {
    b: HeapBlock,
    n: usize,
}

impl Units {
    fn ptr(&self) -> GuestPtr<u16> {
        GuestPtr::new(self.b.addr())
    }
    fn at(&self, i: usize) -> u16 {
        self.ptr().add(i).read()
    }
    fn addr(&self, i: usize) -> u64 {
        self.ptr().add(i).addr()
    }
}

/// Positions of each unit's end along a line laid out from `start` to
/// `end`, tabs at multiples of `tab` (0: tabs are measured as glyphs),
/// written as i32 into `pos` (a scratch block the host's extents fill as
/// GetTextExtentExPoint's dx) from index `start`.
fn layout_line(hdc: u64, u: &Units, start: usize, end: usize, tab: i32, pos: GuestPtr<i32>) -> i32 {
    let mut pen = 0;
    let mut i = start;
    while i < end {
        if tab > 0 && u.at(i) == TAB {
            pen = (pen / tab + 1) * tab;
            pos.add(i).write(pen);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < end && !(tab > 0 && u.at(j) == TAB) {
            j += 1;
        }
        extent(hdc, u.addr(i), j - i, pos.add(i).addr());
        for k in i..j {
            let a = pos.add(k);
            a.write(a.read() + pen);
        }
        pen = pos_at(pos, j - 1);
        i = j;
    }
    pen
}

fn pos_at(pos: GuestPtr<i32>, i: usize) -> i32 {
    pos.add(i).read()
}

/// The width of units `a..b` of a laid-out line.
fn span(pos: GuestPtr<i32>, a: usize, b: usize) -> i32 {
    if b <= a {
        return 0;
    }
    pos_at(pos, b - 1) - if a == 0 { 0 } else { pos_at(pos, a - 1) }
}

struct Ctx<'a> {
    hdc: u64,
    u: &'a Units,
    pos: GuestPtr<i32>,
    m: &'a Metrics,
    flags: u32,
    rect: Rc,
    tab: i32,
    underline: Option<usize>,
    clip: bool,
}

/// Draw units `a..b` (one line, its positions from `a`'s line start
/// `line0`) at `x`, `y`; `ellipsis` follows them at `x + width`.
fn draw_line(c: &Ctx, line0: usize, a: usize, b: usize, x: i32, y: i32, ellipsis: bool) {
    let _ = line0;
    let base = if a == 0 { 0 } else { pos_at(c.pos, a - 1) };
    let mut rect = c.rect.abi();
    let options = t::KERNED | if c.clip { ETO_CLIPPED } else { 0 };
    let prect = if c.clip { ptr::addr_of(&mut rect) } else { 0 };
    let mut i = a;
    while i < b {
        if c.tab > 0 && c.u.at(i) == TAB {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b && !(c.tab > 0 && c.u.at(j) == TAB) {
            j += 1;
        }
        let rx = x + if i == 0 { 0 } else { pos_at(c.pos, i - 1) } - base;
        let _ = call_e(
            op::GDI_TEXT,
            &[t::OUT, c.hdc, rx as i64 as u64, y as i64 as u64, options, prect, c.u.addr(i), (j - i) as u64, 0],
        );
        i = j;
    }
    if ellipsis {
        let mut e = ELLIPSIS;
        let ex = x + span(c.pos, a, b);
        let _ = call_e(
            op::GDI_TEXT,
            &[t::OUT, c.hdc, ex as i64 as u64, y as i64 as u64, options, prect, ptr::addr_of(&mut e), 3, 0],
        );
    }
    // The prefixed character's underline, in the text colour.
    if let Some(k) = c.underline.filter(|&k| k >= a && k < b && c.flags & DT_HIDEPREFIX == 0) {
        let x0 = x + if k == 0 { 0 } else { pos_at(c.pos, k - 1) } - base;
        let x1 = x + pos_at(c.pos, k) - base;
        let color = call_e(op::GDI_TEXT, &[t::STATE, c.hdc, 0, 0, 0]).0;
        let brush = call_e(op::GDI_BRUSH, &[color]).0;
        if brush != 0 {
            let line = Rc { l: x0, t: y + c.m.ascent + 1, r: x1, b: y + c.m.ascent + 2 };
            let line = if c.clip { Rc { l: line.l.max(c.rect.l), r: line.r.min(c.rect.r), ..line } } else { line };
            fill_brush(c.hdc, line, brush);
            let _ = call_e(op::GDI_DELETE, &[brush, 0]);
        }
    }
}

/// DrawTextExW's work: the value DrawText returns (D387).
fn draw_text(hdc: u64, src: u64, count: i32, rc: u64, format: u32, params: u64) -> i32 {
    if rc == 0 {
        return 0;
    }
    let n = if count < 0 { ptr::wcslen(src) } else { count as usize };
    if src == 0 || n == 0 {
        // An empty string draws nothing and answers 1 (run r3
        // help-drawtext-empty 1 12345).
        if params != 0 {
            field!(GuestPtr::<DrawTextParams>::new(params), DrawTextParams.length_drawn).write(0);
        }
        return 1;
    }
    let Some(m) = metrics(hdc) else { return 0 };
    // DT_TABSTOP's tab length: DRAWTEXTPARAMS' iTabLength, else bits 8-15
    // of the format (which then are no flags), in average characters.
    let mut flags = format;
    let mut tab_chars = 8;
    let (mut lm, mut rm) = (0, 0);
    let dtp = GuestPtr::<DrawTextParams>::new(params);
    if params != 0 {
        if field!(dtp, DrawTextParams.cb_size).read() != 20 {
            ptr::set_last_error(87);
            return 0;
        }
        if format & DT_TABSTOP != 0 {
            tab_chars = field!(dtp, DrawTextParams.tab_length).read();
        }
        lm = field!(dtp, DrawTextParams.left_margin).read();
        rm = field!(dtp, DrawTextParams.right_margin).read();
    } else if format & DT_TABSTOP != 0 {
        tab_chars = ((format >> 8) & 0xFF) as i32;
        flags &= !0xFF00;
    }
    let tab = if flags & DT_EXPANDTABS != 0 { tab_chars.max(1) * m.ave.max(1) } else { 0 };
    // The text with the prefixes taken out.
    let text = GuestPtr::<u16>::new(src);
    let Some(b) = crate::old::proc::buf(2 * n as u64 + 16) else { return 0 };
    let mut u = Units { b, n: 0 };
    let mut underline = None;
    let mut i = 0;
    while i < n {
        let ch = text.add(i).read();
        if ch == u16::from(b'&') && flags & DT_NOPREFIX == 0 {
            if i + 1 < n && text.add(i + 1).read() == u16::from(b'&') {
                u.ptr().add(u.n).write(ch);
                u.n += 1;
                i += 2;
                continue;
            }
            if i + 1 < n {
                underline = Some(u.n);
            }
            i += 1;
            continue;
        }
        u.ptr().add(u.n).write(ch);
        u.n += 1;
        i += 1;
    }
    let Some(pos_block) = crate::old::proc::buf(4 * u.n as u64 + 16) else { return 0 };
    let pos = GuestPtr::<i32>::new(pos_block.addr());
    let rect = Rc::read(rc);
    let width = rect.r - rect.l - lm - rm;
    let lh = m.height + if flags & DT_EXTERNALLEADING != 0 { m.external } else { 0 };
    let single = flags & DT_SINGLELINE != 0;
    // Lines: [start, end) of the units, and the next line's start.
    let Some(lines_block) = crate::old::proc::buf(8 * (u.n as u64 + 2)) else { return 0 };
    let lines = GuestPtr::<[u32; 2]>::new(lines_block.addr());
    let mut nl = 0usize;
    let mut maxw = 0;
    let mut start = 0usize;
    while start <= u.n {
        // The paragraph: up to a line break (CR, LF or CR LF).
        let mut end = start;
        if single {
            end = u.n;
        } else {
            while end < u.n && u.at(end) != 10 && u.at(end) != 13 {
                end += 1;
            }
        }
        layout_line(hdc, &u, start, end, tab, pos);
        // Word breaking within the paragraph.
        let mut a = start;
        loop {
            let mut b2 = end;
            if flags & DT_WORDBREAK != 0 && !single && width > 0 {
                let mut k = a;
                while k < end && span(pos, a, k + 1) <= width {
                    k += 1;
                }
                if k < end {
                    // The last space within the fit; without one, the word
                    // stays whole unless DT_EDITCONTROL breaks it.
                    let mut s = k;
                    while s > a && u.at(s) != 32 {
                        s -= 1;
                    }
                    b2 = if u.at(s) == 32 && s > a {
                        s
                    } else if flags & DT_EDITCONTROL != 0 {
                        k.max(a + 1)
                    } else {
                        let mut w = k;
                        while w < end && u.at(w) != 32 {
                            w += 1;
                        }
                        w
                    };
                }
            }
            // Trailing spaces of a broken line do not count.
            let mut e = b2;
            while b2 < end && e > a && u.at(e - 1) == 32 {
                e -= 1;
            }
            lines.add(nl).write([a as u32, e as u32]);
            nl += 1;
            maxw = maxw.max(span(pos, a, e));
            if b2 >= end {
                break;
            }
            a = b2;
            while a < end && u.at(a) == 32 {
                a += 1;
            }
            if a >= end {
                break;
            }
        }
        if end >= u.n {
            break;
        }
        // Past the line break.
        start = end + if u.at(end) == 13 && end + 1 < u.n && u.at(end + 1) == 10 { 2 } else { 1 };
        if start > u.n {
            break;
        }
        if start == u.n {
            // A final line break adds an empty line.
            lines.add(nl).write([start as u32, start as u32]);
            nl += 1;
            break;
        }
    }
    let ellipsis = flags & (DT_END_ELLIPSIS | DT_WORD_ELLIPSIS | DT_PATH_ELLIPSIS) != 0;
    let total = nl as i32 * lh;
    if params != 0 {
        field!(dtp, DrawTextParams.length_drawn).write(n as u32);
    }
    if flags & DT_CALCRECT != 0 {
        let w = if ellipsis && maxw > width && width > 0 { width } else { maxw };
        Rc { r: rect.l + lm + w + rm, b: rect.t + total, ..rect }.write(rc);
        ptr::set_last_error(0);
        return total;
    }
    if flags & DT_PREFIXONLY != 0 {
        return total;
    }
    let mut y = rect.t;
    if single && flags & DT_VCENTER != 0 {
        y = rect.t + (rect.b - rect.t - lh) / 2;
    } else if single && flags & DT_BOTTOM != 0 {
        y = rect.b - lh;
    }
    let first_y = y;
    // TA_LEFT | TA_TOP while drawing.
    let old_align = call_e(op::GDI_TEXT, &[t::STATE, hdc, 3, 1, 0]).0;
    let ctx = Ctx { hdc, u: &u, pos, m: &m, flags, rect, tab, underline, clip: flags & DT_NOCLIP == 0 };
    for li in 0..nl {
        let [a, e] = lines.add(li).read();
        let (a, mut e) = (a as usize, e as usize);
        let mut w = span(pos, a, e);
        let mut dots = false;
        if ellipsis && w > width {
            // The units that fit before "...".
            let ew = extent(hdc, ELLIPSIS.as_ptr() as u64, 3, 0);
            while e > a && span(pos, a, e) + ew > width {
                e -= 1;
            }
            if flags & DT_WORD_ELLIPSIS != 0 {
                while e > a && u.at(e - 1) != 32 {
                    e -= 1;
                }
            }
            w = span(pos, a, e) + ew;
            dots = true;
            if flags & DT_MODIFYSTRING != 0 && single {
                // The shortened string back in the caller's buffer.
                for k in 0..e {
                    text.add(k).write(u.at(k));
                }
                for (k, c) in ELLIPSIS.iter().enumerate() {
                    text.add(e + k).write(*c);
                }
                text.add(e + 3).write(0);
            }
        }
        let x = if flags & DT_RIGHT != 0 {
            rect.r - rm - w
        } else if flags & DT_CENTER != 0 {
            rect.l + lm + (width - w) / 2
        } else {
            rect.l + lm
        };
        draw_line(&ctx, a, a, e, x, y, dots);
        y += lh;
    }
    let _ = call_e(op::GDI_TEXT, &[t::STATE, hdc, 3, 1, old_align]);
    ptr::set_last_error(0);
    if single && flags & (DT_VCENTER | DT_BOTTOM) != 0 {
        // The offset from the top to the drawn text's bottom (run r3
        // help-drawtext-bottom 100).
        return first_y + lh - rect.t;
    }
    total
}

/// DrawTextW: DrawTextExW without parameters.
#[unsafe(no_mangle)]
pub extern "system" fn DrawTextW(hdc: SPtr, text: Ptr, count: i32, rc: Ptr, format: u32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let rc = nt_types::wide(rc);
    draw_text(hdc, text, count, rc, format, 0)
}

/// DrawTextExW: DRAWTEXTPARAMS (cbSize 20) gives the tab length, the
/// margins, and receives the number of characters processed (run r3
/// help-drawtextex-length 3).
#[unsafe(no_mangle)]
pub extern "system" fn DrawTextExW(hdc: SPtr, text: Ptr, count: i32, rc: Ptr, format: u32, params: Ptr) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let text = nt_types::wide(text);
    let rc = nt_types::wide(rc);
    let params = nt_types::wide(params);
    draw_text(hdc, text, count, rc, format, params)
}

/// DefWindowProc's WM_CTLCOLOR* (0x132 to 0x138): COLOR_WINDOWTEXT on
/// COLOR_WINDOW for edits (0x133) and list boxes (0x134), on COLOR_3DFACE
/// otherwise; a scroll bar (0x137) gets COLOR_SCROLLBAR's brush.
pub(crate) fn default_ctlcolor(message: u32, hdc: u64) -> u64 {
    let window = matches!(message, 0x133 | 0x134);
    let back = if window { COLOR_WINDOW } else { COLOR_3DFACE };
    let _ = call_e(op::GDI_TEXT, &[t::STATE, hdc, 0, 1, u64::from(GetSysColor(COLOR_WINDOWTEXT as i32))]);
    let _ = call_e(op::GDI_TEXT, &[t::STATE, hdc, 1, 1, u64::from(GetSysColor(back as i32))]);
    let brush = if message == 0x137 { 0 } else { back };
    GetSysColorBrush(brush as i32)
}

/// DrawTextExA's work: the text in UTF-16, and with DT_MODIFYSTRING a
/// shortened one back in the caller's bytes (D1201).
fn draw_text_a(hdc: u64, src: u64, count: i32, rc: u64, format: u32, params: u64) -> i32 {
    let n = match (src, count) {
        (0, _) => 0,
        (_, c) if c < 0 => ptr::strlen(src) as i32,
        (_, c) => c,
    };
    if n == 0 {
        return draw_text(hdc, 0, 0, rc, format, params);
    }
    let units = k::MultiByteToWideChar(0, 0, src, n, 0, 0).max(0);
    // Learn: DT_MODIFYSTRING adds up to four characters.
    let size = 2 * (units as u64 + 5);
    let (Some(text), Some(kept)) = (crate::old::proc::buf(size), crate::old::proc::buf(size)) else {
        ptr::set_last_error(8);
        return 0;
    };
    k::MultiByteToWideChar(0, 0, src, n, text.addr(), units);
    ptr::copy(kept.addr(), text.addr(), size);
    let r = draw_text(hdc, text.addr(), units, rc, format, params);
    if r == 0 {
        return 0;
    }
    if params != 0 {
        field!(GuestPtr::<DrawTextParams>::new(params), DrawTextParams.length_drawn).write(n as u32);
    }
    let view = |b: &HeapBlock| GuestSlice::new(GuestPtr::<u16>::new(b.addr()), units as usize + 5);
    if format & DT_MODIFYSTRING != 0 && !view(&text).iter().eq(view(&kept).iter()) {
        k::WideCharToMultiByte(0, 0, text.addr(), -1, src, n + 4, 0, 0);
    }
    r
}

/// DrawTextA: DrawTextExA without parameters.
#[unsafe(no_mangle)]
pub extern "system" fn DrawTextA(hdc: SPtr, text: Ptr, count: i32, rc: Ptr, format: u32) -> i32 {
    draw_text_a(nt_types::wide_s(hdc), nt_types::wide(text), count, nt_types::wide(rc), format, 0)
}

#[unsafe(no_mangle)]
pub extern "system" fn DrawTextExA(hdc: SPtr, text: Ptr, count: i32, rc: Ptr, format: u32, params: Ptr) -> i32 {
    let (hdc, text, rc) = (nt_types::wide_s(hdc), nt_types::wide(text), nt_types::wide(rc));
    draw_text_a(hdc, text, count, rc, format, nt_types::wide(params))
}
