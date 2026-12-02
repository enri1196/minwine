//! What the common-control window classes share (D440): the per-window
//! block, item arrays, notifications to the parent, text copies (ANSI
//! and Unicode) and classic drawing.
//!
//! Each class has 8 window extra bytes holding the address of its block, a
//! zeroed heap block of 8-byte slots made at WM_NCCREATE and freed at
//! WM_NCDESTROY. Slots 0 to 3 are common: the window notifications go to
//! (CREATESTRUCT's parent, as Windows' controls keep it), the font, the
//! parent's notification format and the window itself.

use crate::imports::{self as im, HeapBlock};
use controls::theme::Rect;
use guest_common::ptr;

pub(crate) const WM_CREATE: u32 = 0x01;
pub(crate) const WM_DESTROY: u32 = 0x02;
pub(crate) const WM_SIZE: u32 = 0x05;
pub(crate) const WM_SETFOCUS: u32 = 0x07;
pub(crate) const WM_KILLFOCUS: u32 = 0x08;
pub(crate) const WM_SETTEXT: u32 = 0x0C;
pub(crate) const WM_GETTEXT: u32 = 0x0D;
pub(crate) const WM_GETTEXTLENGTH: u32 = 0x0E;
pub(crate) const WM_PAINT: u32 = 0x0F;
pub(crate) const WM_ERASEBKGND: u32 = 0x14;
pub(crate) const WM_MOUSEACTIVATE: u32 = 0x21;
pub(crate) const WM_DRAWITEM: u32 = 0x2B;
pub(crate) const WM_SETFONT: u32 = 0x30;
pub(crate) const WM_GETFONT: u32 = 0x31;
pub(crate) const WM_NOTIFY: u32 = 0x4E;
pub(crate) const WM_NOTIFYFORMAT: u32 = 0x55;
pub(crate) const WM_STYLECHANGED: u32 = 0x7D;
pub(crate) const WM_NCCREATE: u32 = 0x81;
pub(crate) const WM_NCDESTROY: u32 = 0x82;
pub(crate) const WM_NCHITTEST: u32 = 0x84;
pub(crate) const WM_GETDLGCODE: u32 = 0x87;
pub(crate) const WM_KEYDOWN: u32 = 0x100;
pub(crate) const WM_COMMAND: u32 = 0x111;
pub(crate) const WM_TIMER: u32 = 0x113;
pub(crate) const WM_HSCROLL: u32 = 0x114;
pub(crate) const WM_MOUSEFIRST: u32 = 0x200;
pub(crate) const WM_MOUSEMOVE: u32 = 0x200;
pub(crate) const WM_LBUTTONDOWN: u32 = 0x201;
pub(crate) const WM_LBUTTONUP: u32 = 0x202;
pub(crate) const WM_LBUTTONDBLCLK: u32 = 0x203;
pub(crate) const WM_RBUTTONDOWN: u32 = 0x204;
pub(crate) const WM_RBUTTONUP: u32 = 0x205;
pub(crate) const WM_RBUTTONDBLCLK: u32 = 0x206;
pub(crate) const WM_MBUTTONDOWN: u32 = 0x207;
pub(crate) const WM_MOUSELAST: u32 = 0x20E;
pub(crate) const WM_CAPTURECHANGED: u32 = 0x215;
pub(crate) const WM_MOUSELEAVE: u32 = 0x2A3;
pub(crate) const WM_PRINTCLIENT: u32 = 0x318;

pub(crate) const CCM_SETBKCOLOR: u32 = 0x2001;
pub(crate) const CCM_SETUNICODEFORMAT: u32 = 0x2005;
pub(crate) const CCM_GETUNICODEFORMAT: u32 = 0x2006;
pub(crate) const CCM_GETVERSION: u32 = 0x2008;
pub(crate) const CCM_SETWINDOWTHEME: u32 = 0x200B;

pub(crate) const NM_CLICK: i32 = -2;
pub(crate) const NM_DBLCLK: i32 = -3;
pub(crate) const NM_RCLICK: i32 = -5;
pub(crate) const NM_RDBLCLK: i32 = -6;
pub(crate) const NM_CUSTOMDRAW: i32 = -12;
pub(crate) const NM_RELEASEDCAPTURE: i32 = -16;
pub(crate) const NM_TOOLTIPSCREATED: i32 = -19;
pub(crate) const NM_LDOWN: i32 = -20;

pub(crate) const CDDS_PREPAINT: u32 = 0x1;
pub(crate) const CDDS_POSTPAINT: u32 = 0x2;
pub(crate) const CDDS_PREERASE: u32 = 0x3;
pub(crate) const CDDS_POSTERASE: u32 = 0x4;
pub(crate) const CDDS_ITEM: u32 = 0x10000;
pub(crate) const CDRF_SKIPDEFAULT: u64 = 0x4;
pub(crate) const CDRF_NOTIFYPOSTPAINT: u64 = 0x10;
pub(crate) const CDRF_NOTIFYITEMDRAW: u64 = 0x20;
pub(crate) const CDRF_NOTIFYPOSTERASE: u64 = 0x40;
pub(crate) const CDIS_SELECTED: u32 = 0x1;
pub(crate) const CDIS_DISABLED: u32 = 0x4;
pub(crate) const CDIS_CHECKED: u32 = 0x8;
pub(crate) const CDIS_HOT: u32 = 0x40;
pub(crate) const CDIS_MARKED: u32 = 0x80;
pub(crate) const CDIS_INDETERMINATE: u32 = 0x100;

pub(crate) const GWL_STYLE: i32 = -16;
pub(crate) const GWL_EXSTYLE: i32 = -20;
pub(crate) const WS_DISABLED: u32 = 0x0800_0000;

pub(crate) const COLOR_HIGHLIGHT: i32 = 13;
pub(crate) const COLOR_HIGHLIGHTTEXT: i32 = 14;
pub(crate) const COLOR_BTNFACE: i32 = 15;
pub(crate) const COLOR_BTNSHADOW: i32 = 16;
pub(crate) const COLOR_GRAYTEXT: i32 = 17;
pub(crate) const COLOR_BTNTEXT: i32 = 18;
pub(crate) const COLOR_BTNHIGHLIGHT: i32 = 20;
pub(crate) const COLOR_INFOTEXT: i32 = 23;
pub(crate) const COLOR_INFOBK: i32 = 24;

pub(crate) const BDR_RAISEDOUTER: u32 = 0x1;
pub(crate) const BDR_SUNKENOUTER: u32 = 0x2;
pub(crate) const EDGE_RAISED: u32 = 0x5;
pub(crate) const EDGE_SUNKEN: u32 = 0xA;
pub(crate) const EDGE_ETCHED: u32 = 0x6;
pub(crate) const BF_LEFT: u32 = 0x1;
pub(crate) const BF_TOP: u32 = 0x2;
pub(crate) const BF_RIGHT: u32 = 0x4;
pub(crate) const BF_BOTTOM: u32 = 0x8;
pub(crate) const BF_RECT: u32 = 0xF;
pub(crate) const BF_SOFT: u32 = 0x1000;

pub(crate) const DT_CENTER: u32 = 0x1;
pub(crate) const DT_RIGHT: u32 = 0x2;
pub(crate) const DT_VCENTER: u32 = 0x4;
pub(crate) const DT_WORDBREAK: u32 = 0x10;
pub(crate) const DT_SINGLELINE: u32 = 0x20;
pub(crate) const DT_NOCLIP: u32 = 0x100;
pub(crate) const DT_CALCRECT: u32 = 0x400;
pub(crate) const DT_NOPREFIX: u32 = 0x800;
pub(crate) const DT_END_ELLIPSIS: u32 = 0x8000;

pub(crate) const TRANSPARENT: i32 = 1;

/// `LPSTR_TEXTCALLBACK`.
pub(crate) const TEXT_CALLBACK: u64 = u64::MAX;

// ------------------------------------------------------------ the block

/// Slots every block has.
pub(crate) const S_PARENT: u64 = 0;
pub(crate) const S_FONT: u64 = 1;
/// 1 when the parent asked for ANSI notifications (NFR_ANSI).
pub(crate) const S_ANSI: u64 = 2;
pub(crate) const S_SELF: u64 = 3;
/// The first slot of a class's own.
pub(crate) const S_FIRST: u64 = 4;

/// The window's block (0 before WM_NCCREATE and after WM_NCDESTROY).
pub(crate) fn block(h: u64) -> u64 {
    im::GetWindowLongPtrW(h, 0)
}

pub(crate) fn get(b: u64, slot: u64) -> u64 {
    if b == 0 { 0 } else { ptr::read_u64(b + 8 * slot) }
}

pub(crate) fn set(b: u64, slot: u64, v: u64) {
    if b != 0 {
        ptr::write_u64(b + 8 * slot, v);
    }
}

/// WM_NCCREATE: a block of `slots` slots, the parent from CREATESTRUCT
/// (`cs`), and the notification format the parent asks for
/// (WM_NOTIFYFORMAT NF_QUERY). False when there is no memory.
pub(crate) fn create_block(h: u64, cs: u64, slots: u64) -> bool {
    let Some(b) = HeapBlock::new_zeroed(8 * slots) else { return false };
    // The window's until WM_NCDESTROY (`destroy_block`).
    let b = b.into_raw();
    im::SetWindowLongPtrW(h, 0, b);
    let parent = ptr::read_u64(cs + 24);
    set(b, S_PARENT, parent);
    set(b, S_SELF, h);
    if parent != 0 {
        // NF_QUERY; NFR_ANSI is 1.
        let f = im::SendMessageW(parent, WM_NOTIFYFORMAT, h, 3);
        set(b, S_ANSI, u64::from(f == 1));
    }
    true
}

/// WM_NCDESTROY: the block goes.
pub(crate) fn destroy_block(h: u64) {
    let b = HeapBlock::from_raw(block(h));
    im::SetWindowLongPtrW(h, 0, 0);
    drop(b);
}

/// The font a control draws with: WM_SETFONT's, else DEFAULT_GUI_FONT.
pub(crate) fn font(b: u64) -> u64 {
    match get(b, S_FONT) {
        0 => im::GetStockObject(17),
        f => f,
    }
}

/// WM_NOTIFYFORMAT for a control: NF_QUERY from a child of its own (a
/// tooltip) answers what the control's parent asked for; NF_REQUERY asks
/// the parent again.
pub(crate) fn notify_format(h: u64, b: u64, lp: u64) -> u64 {
    if lp == 4 {
        let parent = get(b, S_PARENT);
        let f = if parent != 0 { im::SendMessageW(parent, WM_NOTIFYFORMAT, h, 3) } else { 2 };
        set(b, S_ANSI, u64::from(f == 1));
    }
    if get(b, S_ANSI) != 0 { 1 } else { 2 }
}

// ------------------------------------------------------------ item arrays

/// A growable array of `size`-byte zeroed items whose address, count and
/// capacity live in slots `slot`, `slot + 1` and `slot + 2` of a block.
#[derive(Clone, Copy)]
pub(crate) struct Arr {
    pub b: u64,
    pub slot: u64,
    pub size: u64,
}

impl Arr {
    pub(crate) fn len(&self) -> usize {
        get(self.b, self.slot + 1) as usize
    }

    pub(crate) fn at(&self, i: usize) -> u64 {
        get(self.b, self.slot) + self.size * i as u64
    }

    /// A zeroed item inserted at `i` (clamped to the end); `None` without
    /// memory.
    pub(crate) fn insert(&self, i: usize) -> Option<u64> {
        let n = self.len();
        let i = i.min(n);
        let cap = get(self.b, self.slot + 2) as usize;
        if n == cap {
            let new_cap = (cap * 2).max(8);
            let items = HeapBlock::new_zeroed(self.size * new_cap as u64)?;
            if let Some(old) = HeapBlock::from_raw(get(self.b, self.slot)) {
                ptr::copy(items.addr(), old.addr(), self.size * n as u64);
            }
            // The block's slot owns the items until `clear`.
            set(self.b, self.slot, items.into_raw());
            set(self.b, self.slot + 2, new_cap as u64);
        }
        let at = self.at(i);
        ptr::copy(at + self.size, at, self.size * (n - i) as u64);
        ptr::fill(at, self.size, 0);
        set(self.b, self.slot + 1, n as u64 + 1);
        Some(at)
    }

    /// Item `i` out (the caller freed what it owned).
    pub(crate) fn remove(&self, i: usize) {
        let n = self.len();
        if i >= n {
            return;
        }
        let at = self.at(i);
        ptr::copy(at, at + self.size, self.size * (n - i - 1) as u64);
        set(self.b, self.slot + 1, n as u64 - 1);
    }

    /// Every item out and the memory freed.
    pub(crate) fn clear(&self) {
        drop(HeapBlock::from_raw(get(self.b, self.slot)));
        set(self.b, self.slot, 0);
        set(self.b, self.slot + 1, 0);
        set(self.b, self.slot + 2, 0);
    }

    /// Move item `from` to `to`.
    pub(crate) fn shift(&self, from: usize, to: usize) {
        let n = self.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let mut tmp = [0u8; 256];
        let s = (self.size as usize).min(256);
        tmp[..s].copy_from_slice(ptr::bytes(self.at(from), s));
        if from < to {
            ptr::copy(self.at(from), self.at(from + 1), self.size * (to - from) as u64);
        } else {
            ptr::copy(self.at(to + 1), self.at(to), self.size * (from - to) as u64);
        }
        ptr::copy(self.at(to), tmp.as_ptr() as u64, s as u64);
    }
}

// ------------------------------------------------------------ text

/// A heap copy of the NUL-terminated string at `p`: Unicode, or ANSI
/// converted (code page CP_ACP). 0 for a NULL or callback pointer, or
/// without memory. The copy is the item's that stores it, until
/// [`free_text`].
pub(crate) fn dup(p: u64, ansi: bool) -> u64 {
    if p == 0 || p == TEXT_CALLBACK {
        return 0;
    }
    let copy = if ansi {
        let n = im::MultiByteToWideChar(0, 0, p, -1, 0, 0);
        if n <= 0 {
            return 0;
        }
        HeapBlock::new_zeroed(2 * n as u64).inspect(|w| {
            im::MultiByteToWideChar(0, 0, p, -1, w.addr(), n);
        })
    } else {
        HeapBlock::from_units((0..ptr::wcslen(p) as u64).map(|i| ptr::read_u16(p + 2 * i)))
    };
    copy.map_or(0, HeapBlock::into_raw)
}

/// A [`dup`] copy freed (not a callback marker).
pub(crate) fn free_text(p: u64) {
    if p != TEXT_CALLBACK {
        drop(HeapBlock::from_raw(p));
    }
}

/// The length of a heap string (0 for none).
pub(crate) fn len(p: u64) -> usize {
    if p == 0 || p == TEXT_CALLBACK { 0 } else { ptr::wcslen(p) }
}

/// Copy heap string `src` into the caller's buffer `dst` of `max`
/// characters (Unicode, or ANSI converted), NUL-terminated and cut to
/// fit; the characters copied.
pub(crate) fn put(dst: u64, max: i32, src: u64, ansi: bool) -> usize {
    if dst == 0 || max <= 0 {
        return 0;
    }
    let n = len(src).min(max as usize - 1);
    if ansi {
        let w = if n > 0 { im::WideCharToMultiByte(0, 0, src, n as i32, dst, max - 1, 0, 0) } else { 0 };
        let w = w.max(0) as u64;
        ptr::write_u8(dst + w, 0);
        return w as usize;
    }
    if n > 0 {
        ptr::copy(dst, src, 2 * n as u64);
    }
    ptr::write_u16(dst + 2 * n as u64, 0);
    n
}

/// A string's width and height in `font`.
pub(crate) fn extent(h: u64, font: u64, s: u64, n: usize) -> (i32, i32) {
    let hdc = im::GetDC(h);
    let old = im::SelectObject(hdc, font);
    let mut size = [0i32; 2];
    if n > 0 {
        im::GetTextExtentPoint32W(hdc, s, n as i32, ptr::addr_of(&mut size));
    }
    let mut tm = [0u8; 64];
    im::GetTextMetricsW(hdc, ptr::addr_of(&mut tm));
    im::SelectObject(hdc, old);
    im::ReleaseDC(h, hdc);
    (size[0], i32::from_le_bytes(tm[0..4].try_into().expect("4 bytes")))
}

/// The font's height (TEXTMETRIC.tmHeight).
pub(crate) fn font_height(h: u64, font: u64) -> i32 {
    extent(h, font, 0, 0).1
}

// ------------------------------------------------------------ rectangles and points

pub(crate) fn read_rect(p: u64) -> Rect {
    Rect {
        l: ptr::read_u32(p) as i32,
        t: ptr::read_u32(p + 4) as i32,
        r: ptr::read_u32(p + 8) as i32,
        b: ptr::read_u32(p + 12) as i32,
    }
}

pub(crate) fn write_rect(p: u64, r: Rect) {
    ptr::write_u32(p, r.l as u32);
    ptr::write_u32(p + 4, r.t as u32);
    ptr::write_u32(p + 8, r.r as u32);
    ptr::write_u32(p + 12, r.b as u32);
}

pub(crate) fn arr(r: Rect) -> [i32; 4] {
    [r.l, r.t, r.r, r.b]
}

pub(crate) fn client(h: u64) -> Rect {
    let mut r = [0i32; 4];
    im::GetClientRect(h, ptr::addr_of(&mut r));
    Rect { l: r[0], t: r[1], r: r[2], b: r[3] }
}

/// A mouse message's point.
pub(crate) fn point(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

pub(crate) fn pack(x: i32, y: i32) -> u64 {
    u64::from(x as u16) | (u64::from(y as u16) << 16)
}

/// The cursor in `h`'s client coordinates.
pub(crate) fn cursor_in(h: u64) -> (i32, i32) {
    let mut pt = [0i32; 2];
    im::GetCursorPos(ptr::addr_of(&mut pt));
    im::ScreenToClient(h, ptr::addr_of(&mut pt));
    (pt[0], pt[1])
}

pub(crate) fn style(h: u64) -> u32 {
    im::GetWindowLongW(h, GWL_STYLE)
}

// ------------------------------------------------------------ notifications

/// NMHDR at `nm`: from `h`, its control id, `code`; sent as WM_NOTIFY to
/// the block's parent. The answer.
pub(crate) fn notify(h: u64, nm: u64, code: i32) -> u64 {
    let b = block(h);
    let parent = get(b, S_PARENT);
    let id = im::GetDlgCtrlID(h) as u32 as u64;
    ptr::write_u64(nm, h);
    ptr::write_u64(nm + 8, id);
    ptr::write_u32(nm + 16, code as u32);
    if parent == 0 {
        return 0;
    }
    im::SendMessageW(parent, WM_NOTIFY, id, nm)
}

/// A bare NMHDR notification.
pub(crate) fn notify_code(h: u64, code: i32) -> u64 {
    let mut nm = [0u8; 24];
    notify(h, ptr::addr_of(&mut nm), code)
}

/// NM_CLICK and the others with an NMMOUSE: the item, its data and the
/// point.
pub(crate) fn notify_mouse(h: u64, code: i32, item: u64, data: u64, pt: (i32, i32), hit: u64) -> u64 {
    let mut nm = [0u8; 56];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u64(p + 24, item);
    ptr::write_u64(p + 32, data);
    ptr::write_u32(p + 40, pt.0 as u32);
    ptr::write_u32(p + 44, pt.1 as u32);
    ptr::write_u64(p + 48, hit);
    notify(h, p, code)
}

/// One NM_CUSTOMDRAW stage with an NMCUSTOMDRAW of `size` bytes at `nm`
/// (the caller's larger structure begins with it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn custom_draw(h: u64, nm: u64, stage: u32, hdc: u64, r: Rect, item: u64, state: u32, lparam: u64) -> u64 {
    ptr::write_u32(nm + 24, stage);
    ptr::write_u64(nm + 32, hdc);
    write_rect(nm + 40, r);
    ptr::write_u64(nm + 56, item);
    ptr::write_u32(nm + 64, state);
    ptr::write_u64(nm + 72, lparam);
    notify(h, nm, NM_CUSTOMDRAW)
}

/// Forward a notification or command from a window of the control's own
/// (its tooltip, a band's child) to the control's parent.
pub(crate) fn forward(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let parent = get(block(h), S_PARENT);
    if parent == 0 { 0 } else { im::SendMessageW(parent, m, wp, lp) }
}

// ------------------------------------------------------------ drawing

/// Paint through `f(hdc)`: in wParam's DC when there is one (WM_PRINTCLIENT,
/// and WM_PAINT with a DC as Windows' common controls take it), else
/// between BeginPaint and EndPaint.
pub(crate) fn paint(h: u64, wp: u64, f: impl FnOnce(u64)) -> u64 {
    if wp != 0 {
        f(wp);
        return 0;
    }
    let mut ps = [0u8; 72];
    let hdc = im::BeginPaint(h, ptr::addr_of(&mut ps));
    if hdc != 0 {
        f(hdc);
    }
    im::EndPaint(h, ptr::addr_of(&mut ps));
    0
}

pub(crate) fn fill(hdc: u64, r: Rect, color: i32) {
    let mut a = arr(r);
    im::FillRect(hdc, ptr::addr_of(&mut a), im::GetSysColorBrush(color));
}

pub(crate) fn fill_rgb(hdc: u64, r: Rect, rgb: u32) {
    let brush = im::CreateSolidBrush(rgb);
    let mut a = arr(r);
    im::FillRect(hdc, ptr::addr_of(&mut a), brush);
    im::DeleteObject(brush);
}

pub(crate) fn edge(hdc: u64, r: Rect, kind: u32, flags: u32) {
    let mut a = arr(r);
    im::DrawEdge(hdc, ptr::addr_of(&mut a), kind, flags);
}

pub(crate) fn frame(hdc: u64, r: Rect, color: i32) {
    let mut a = arr(r);
    im::FrameRect(hdc, ptr::addr_of(&mut a), im::GetSysColorBrush(color));
}

/// Text `s` (`n` characters) in `r` with DrawText `format`, transparent.
pub(crate) fn text(hdc: u64, r: Rect, s: u64, n: usize, format: u32, color: u32) {
    if s == 0 || n == 0 {
        return;
    }
    let mut a = arr(r);
    im::SetBkMode(hdc, TRANSPARENT);
    im::SetTextColor(hdc, color);
    im::DrawTextW(hdc, s, n as i32, ptr::addr_of(&mut a), format);
}

/// Disabled text: the highlight under, shifted, then the shadow.
pub(crate) fn text_disabled(hdc: u64, r: Rect, s: u64, n: usize, format: u32) {
    let moved = Rect { l: r.l + 1, t: r.t + 1, r: r.r + 1, b: r.b + 1 };
    text(hdc, moved, s, n, format, im::GetSysColor(COLOR_BTNHIGHLIGHT));
    text(hdc, r, s, n, format, im::GetSysColor(COLOR_BTNSHADOW));
}

/// A line from (x0, y0) to (x1, y1) in a system colour.
pub(crate) fn line(hdc: u64, x0: i32, y0: i32, x1: i32, y1: i32, color: i32) {
    let pen = im::CreatePen(0, 1, im::GetSysColor(color));
    let old = im::SelectObject(hdc, pen);
    im::MoveToEx(hdc, x0, y0, 0);
    im::LineTo(hdc, x1, y1);
    im::SelectObject(hdc, old);
    im::DeleteObject(pen);
}

/// A small down-pointing arrow centred on (cx, cy): rows of 7, 5, 3 and 1
/// pixels.
pub(crate) fn down_arrow(hdc: u64, cx: i32, cy: i32, color: i32) {
    for i in 0..4 {
        let w = 3 - i;
        let y = cy - 2 + i;
        fill(hdc, Rect { l: cx - w, t: y, r: cx + w + 1, b: y + 1 }, color);
    }
}

/// The parent's background under the control: WM_ERASEBKGND and
/// WM_PRINTCLIENT sent to the parent with the DC's origin at the
/// parent's client origin (as uxtheme's DrawThemeParentBackground).
pub(crate) fn parent_background(h: u64, hdc: u64) {
    let parent = im::GetParent(h);
    if parent == 0 {
        return;
    }
    let mut origin = [0i32; 2];
    im::MapWindowPoints(h, parent, ptr::addr_of(&mut origin), 1);
    let saved = im::SaveDC(hdc);
    im::OffsetWindowOrgEx(hdc, origin[0], origin[1], 0);
    im::SendMessageW(parent, WM_ERASEBKGND, hdc, 0);
    im::SendMessageW(parent, WM_PRINTCLIENT, hdc, 4);
    im::RestoreDC(hdc, saved);
}

/// Invalidate the whole control (erased).
pub(crate) fn redraw(h: u64) {
    im::InvalidateRect(h, 0, 1);
}

pub(crate) fn redraw_rect(h: u64, r: Rect) {
    let mut a = arr(r);
    im::InvalidateRect(h, ptr::addr_of(&mut a), 1);
}

/// Ask for WM_MOUSELEAVE (TME_LEAVE).
pub(crate) fn track_leave(h: u64) {
    let mut tme = [0u8; 24];
    tme[..4].copy_from_slice(&24u32.to_le_bytes());
    tme[4..8].copy_from_slice(&2u32.to_le_bytes());
    tme[8..16].copy_from_slice(&h.to_le_bytes());
    im::TrackMouseEvent(ptr::addr_of(&mut tme));
}

// ------------------------------------------------------------ tooltips of the controls

/// TTM_ADDTOOLW, TTM_DELTOOLW, TTM_NEWTOOLRECTW, TTM_RELAYEVENT.
pub(crate) const TTM_ADDTOOLW: u32 = 0x432;
pub(crate) const TTM_DELTOOLW: u32 = 0x433;
pub(crate) const TTM_NEWTOOLRECTW: u32 = 0x434;
pub(crate) const TTM_RELAYEVENT: u32 = 0x407;
pub(crate) const TTM_GETTOOLCOUNT: u32 = 0x40D;
pub(crate) const TTM_ENUMTOOLSW: u32 = 0x43A;

/// Make a control's own tooltip window (TCS_TOOLTIPS, TBSTYLE_TOOLTIPS,
/// RBS_TOOLTIPS): owned by the control, never activated.
pub(crate) fn make_tooltip(h: u64) -> u64 {
    let class: [u16; 17] = crate::tooltip::CLASS;
    let inst = im::GetWindowLongPtrW(h, -6);
    im::CreateWindowExW(0, class.as_ptr() as u64, 0, 0x2, 0, 0, 0, 0, h, 0, inst, 0)
}

/// A tool of window `h`, id `id`, at `r`, with its text asked of `h`
/// (LPSTR_TEXTCALLBACK): added, or its rectangle updated.
pub(crate) fn set_tool(tip: u64, h: u64, id: u64, r: Rect, add: bool) {
    if tip == 0 {
        return;
    }
    let mut ti = [0u8; 72];
    let p = ptr::addr_of(&mut ti);
    ptr::write_u32(p, 72);
    ptr::write_u64(p + 8, h);
    ptr::write_u64(p + 16, id);
    write_rect(p + 24, r);
    ptr::write_u64(p + 48, TEXT_CALLBACK);
    im::SendMessageW(tip, if add { TTM_ADDTOOLW } else { TTM_NEWTOOLRECTW }, 0, p);
}

pub(crate) fn del_tool(tip: u64, h: u64, id: u64) {
    if tip == 0 {
        return;
    }
    let mut ti = [0u8; 72];
    let p = ptr::addr_of(&mut ti);
    ptr::write_u32(p, 72);
    ptr::write_u64(p + 8, h);
    ptr::write_u64(p + 16, id);
    im::SendMessageW(tip, TTM_DELTOOLW, 0, p);
}

/// Hand a mouse message to the control's tooltip (TTM_RELAYEVENT's MSG).
pub(crate) fn relay(tip: u64, h: u64, m: u32, wp: u64, lp: u64) {
    if tip == 0 || !(WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        return;
    }
    let mut msg = [0u8; 48];
    let p = ptr::addr_of(&mut msg);
    ptr::write_u64(p, h);
    ptr::write_u32(p + 8, m);
    ptr::write_u64(p + 16, wp);
    ptr::write_u64(p + 24, lp);
    im::SendMessageW(tip, TTM_RELAYEVENT, 0, p);
}

// ------------------------------------------------------------ classes

/// Register class `name` (CS_GLOBALCLASS, so any module of the process
/// finds it, Learn "About Window Classes") with 8 window extra bytes.
/// True when it registered or already was.
pub(crate) fn register_class(name: &[u16], style: u32, proc: u64, cursor: u64, brush: u64) -> bool {
    let mut wc = [0u8; 80];
    wc[..4].copy_from_slice(&80u32.to_le_bytes());
    wc[4..8].copy_from_slice(&(style | 0x4000).to_le_bytes());
    wc[8..16].copy_from_slice(&proc.to_le_bytes());
    wc[20..24].copy_from_slice(&8u32.to_le_bytes());
    wc[24..32].copy_from_slice(&crate::instance().to_le_bytes());
    let cursor = im::LoadCursorW(0, cursor);
    wc[40..48].copy_from_slice(&cursor.to_le_bytes());
    wc[48..56].copy_from_slice(&brush.to_le_bytes());
    wc[64..72].copy_from_slice(&(name.as_ptr() as u64).to_le_bytes());
    im::RegisterClassExW(ptr::addr_of(&mut wc)) != 0 || ptr::last_error() == 1410
}
