//! `SysTabControl32` (D440): tabs with text, images and data, the
//! selection and its notifications, the TCS_* layouts, owner-drawn tabs,
//! tooltips and the classic look.
//!
//! A single line too long for the control scrolls with two arrows drawn
//! by the control itself (Windows uses an up-down child window, which
//! minwine does not have); WM_HSCROLL with SB_THUMBPOSITION moves the
//! first tab shown as it does on Windows.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::tabs::{self as tl, Metrics};
use controls::theme::Rect;
use guest_common::ptr;

/// "SysTabControl32".
pub(crate) const CLASS: [u16; 16] = [83, 121, 115, 84, 97, 98, 67, 111, 110, 116, 114, 111, 108, 51, 50, 0];

const TCM_GETIMAGELIST: u32 = 0x1302;
const TCM_SETIMAGELIST: u32 = 0x1303;
const TCM_GETITEMCOUNT: u32 = 0x1304;
const TCM_GETITEMA: u32 = 0x1305;
const TCM_SETITEMA: u32 = 0x1306;
const TCM_INSERTITEMA: u32 = 0x1307;
const TCM_DELETEITEM: u32 = 0x1308;
const TCM_DELETEALLITEMS: u32 = 0x1309;
const TCM_GETITEMRECT: u32 = 0x130A;
const TCM_GETCURSEL: u32 = 0x130B;
const TCM_SETCURSEL: u32 = 0x130C;
const TCM_HITTEST: u32 = 0x130D;
const TCM_SETITEMEXTRA: u32 = 0x130E;
const TCM_ADJUSTRECT: u32 = 0x1328;
const TCM_SETITEMSIZE: u32 = 0x1329;
const TCM_REMOVEIMAGE: u32 = 0x132A;
const TCM_SETPADDING: u32 = 0x132B;
const TCM_GETROWCOUNT: u32 = 0x132C;
const TCM_GETTOOLTIPS: u32 = 0x132D;
const TCM_SETTOOLTIPS: u32 = 0x132E;
const TCM_GETCURFOCUS: u32 = 0x132F;
const TCM_SETCURFOCUS: u32 = 0x1330;
const TCM_SETMINTABWIDTH: u32 = 0x1331;
const TCM_DESELECTALL: u32 = 0x1332;
const TCM_HIGHLIGHTITEM: u32 = 0x1333;
const TCM_SETEXTENDEDSTYLE: u32 = 0x1334;
const TCM_GETEXTENDEDSTYLE: u32 = 0x1335;
const TCM_GETITEMW: u32 = 0x133C;
const TCM_SETITEMW: u32 = 0x133D;
const TCM_INSERTITEMW: u32 = 0x133E;

const TCN_KEYDOWN: i32 = -550;
const TCN_SELCHANGE: i32 = -551;
const TCN_SELCHANGING: i32 = -552;

const TCIF_TEXT: u32 = 0x1;
const TCIF_IMAGE: u32 = 0x2;
const TCIF_PARAM: u32 = 0x8;
const TCIF_STATE: u32 = 0x10;
const TCIS_BUTTONPRESSED: u32 = 0x1;
const TCIS_HIGHLIGHTED: u32 = 0x2;

// The block.
const ITEMS: u64 = S_FIRST; // 3 slots
const S_EXTRA: u64 = S_FIRST + 3;
/// The selection and the focus, as i64 (-1: none).
const S_SEL: u64 = S_FIRST + 4;
const S_FOCUS: u64 = S_FIRST + 5;
const S_IMAGES: u64 = S_FIRST + 6;
const S_TIP: u64 = S_FIRST + 7;
/// The tooltip is the control's own (TCS_TOOLTIPS): destroyed with it.
const S_OWN_TIP: u64 = S_FIRST + 8;
/// TCM_SETPADDING (0: the default) and TCM_SETITEMSIZE, packed.
const S_PADDING: u64 = S_FIRST + 9;
const S_ITEMSIZE: u64 = S_FIRST + 10;
/// TCM_SETMINTABWIDTH as i64 (-1: the default).
const S_MINW: u64 = S_FIRST + 11;
const S_FIRST_SHOWN: u64 = S_FIRST + 12;
const S_ROWS: u64 = S_FIRST + 13;
const S_SCROLL: u64 = S_FIRST + 14;
const S_EXSTYLE: u64 = S_FIRST + 15;
/// The hot tab, index + 1 (TCS_HOTTRACK).
const S_HOT: u64 = S_FIRST + 16;
const S_TABH: u64 = S_FIRST + 17;
/// The tools the tooltip has (one a tab).
const S_TOOLS: u64 = S_FIRST + 18;
/// The left button went down in the control (NM_CLICK on its release).
const S_DOWN: u64 = S_FIRST + 19;
const SLOTS: u64 = S_FIRST + 20;

// An item: text, image, state, rectangle, then the application's bytes
// (TCM_SETITEMEXTRA, 8 by default: the lParam).
const I_TEXT: u64 = 0;
const I_IMAGE: u64 = 8;
const I_STATE: u64 = 12;
const I_RECT: u64 = 16;
const I_DATA: u64 = 32;
const MAX_EXTRA: u64 = 200;

fn items(b: u64) -> Arr {
    Arr { b, slot: ITEMS, size: I_DATA + extra(b) }
}

fn extra(b: u64) -> u64 {
    match get(b, S_EXTRA) {
        0 => 8,
        n => n,
    }
}

fn sel(b: u64) -> Option<usize> {
    let s = get(b, S_SEL) as i64;
    (s >= 0 && (s as usize) < items(b).len()).then_some(s as usize)
}

fn padding(b: u64) -> (i32, i32) {
    match get(b, S_PADDING) {
        0 => tl::PADDING,
        v => (v as u16 as i32, (v >> 16) as u16 as i32),
    }
}

fn icon_size(b: u64) -> (i32, i32) {
    let il = get(b, S_IMAGES);
    let (mut cx, mut cy) = (0i32, 0i32);
    if il != 0 {
        crate::imagelist::ImageList_GetIconSize(il, ptr::addr_of(&mut cx), ptr::addr_of(&mut cy));
    }
    (cx, cy)
}

fn item_rect(b: u64, i: usize) -> Rect {
    ctl::read_rect(items(b).at(i) + I_RECT)
}

fn metrics(h: u64, b: u64) -> Metrics {
    let c = ctl::client(h);
    let size = get(b, S_ITEMSIZE);
    let minw = get(b, S_MINW) as i64;
    Metrics {
        width: c.width(),
        height: c.height(),
        style: ctl::style(h),
        tab_height: get(b, S_TABH) as i32,
        fixed_width: size as u16 as i32,
        min_width: if minw < 0 { tl::MIN_WIDTH } else { minw as i32 },
        first: get(b, S_FIRST_SHOWN) as usize,
        arrow: im::GetSystemMetrics(21).max(16),
    }
}

/// The image of item `i` and whether it is drawn.
fn image(b: u64, i: usize) -> Option<i32> {
    let img = ptr::read_u32(items(b).at(i) + I_IMAGE) as i32;
    (img >= 0 && get(b, S_IMAGES) != 0).then_some(img)
}

/// Tab `i`'s natural width (its label, its image and the padding).
fn natural(h: u64, b: u64, i: usize) -> i32 {
    let s = ptr::read_u64(items(b).at(i) + I_TEXT);
    let (w, _) = ctl::extent(h, ctl::font(b), s, ctl::len(s));
    let icon = if image(b, i).is_some() { icon_size(b).0 } else { 0 };
    tl::natural_width(w, icon, padding(b).0)
}

/// Lay the tabs out again: each tab's width from its label and image,
/// the rows, and the tooltip's tools.
fn relayout(h: u64, b: u64) {
    let font = ctl::font(b);
    let (_, pad_y) = padding(b);
    let (_, icy) = icon_size(b);
    let fixed_h = (get(b, S_ITEMSIZE) >> 16) as u16 as i32;
    let tab_h = if fixed_h > 0 { fixed_h } else { tl::tab_height(ctl::font_height(h, font), icy, pad_y) };
    set(b, S_TABH, tab_h as u64);
    let m = metrics(h, b);
    let a = items(b);
    let n = a.len();
    let placed = tl::layout(&m, n, sel(b), &|i| natural(h, b, i), &mut |i, r| ctl::write_rect(a.at(i) + I_RECT, r));
    set(b, S_ROWS, u64::from(placed.rows));
    set(b, S_SCROLL, u64::from(placed.scroll));
    set(b, S_FIRST_SHOWN, placed.first as u64);
    // The tooltip's tools: one a tab, its id the tab's index.
    let tip = get(b, S_TIP);
    if tip != 0 {
        let had = get(b, S_TOOLS) as usize;
        for i in 0..n {
            ctl::set_tool(tip, h, i as u64, item_rect(b, i), i >= had);
        }
        for i in n..had {
            ctl::del_tool(tip, h, i as u64);
        }
        set(b, S_TOOLS, n as u64);
    }
}

fn changed(h: u64, b: u64) {
    relayout(h, b);
    ctl::redraw(h);
}

/// Select tab `i` as the user does: TCN_SELCHANGING (TRUE keeps the old
/// tab), the new selection, TCN_SELCHANGE (Learn, TCN_SELCHANGING).
fn user_select(h: u64, b: u64, i: usize) {
    if sel(b) == Some(i) {
        return;
    }
    if ctl::notify_code(h, TCN_SELCHANGING) != 0 {
        return;
    }
    set(b, S_SEL, i as u64);
    set(b, S_FOCUS, i as u64);
    reveal(h, b, i);
    changed(h, b);
    ctl::notify_code(h, TCN_SELCHANGE);
}

/// A scrolled line shows tab `i`.
fn reveal(h: u64, b: u64, i: usize) {
    if get(b, S_SCROLL) == 0 {
        return;
    }
    let first = get(b, S_FIRST_SHOWN) as usize;
    if i < first {
        set(b, S_FIRST_SHOWN, i as u64);
        return;
    }
    relayout(h, b);
    let m = metrics(h, b);
    let limit = m.width - 2 * m.arrow;
    let mut f = first;
    while f < i && item_rect(b, i).r > limit {
        f += 1;
        set(b, S_FIRST_SHOWN, f as u64);
        relayout(h, b);
    }
}

/// TCITEM's text pointer and size, image, param, state.
fn set_item(b: u64, i: usize, ti: u64, ansi: bool) {
    let at = items(b).at(i);
    let mask = ptr::read_u32(ti);
    if mask & TCIF_TEXT != 0 {
        ctl::free_text(ptr::read_u64(at + I_TEXT));
        ptr::write_u64(at + I_TEXT, ctl::dup(ptr::read_u64(ti + 16), ansi));
    }
    if mask & TCIF_IMAGE != 0 {
        ptr::write_u32(at + I_IMAGE, ptr::read_u32(ti + 28));
    }
    if mask & TCIF_PARAM != 0 {
        ptr::copy(at + I_DATA, ti + 32, extra(b));
    }
    if mask & TCIF_STATE != 0 {
        let keep = ptr::read_u32(ti + 8);
        let old = ptr::read_u32(at + I_STATE);
        ptr::write_u32(at + I_STATE, (old & !keep) | (ptr::read_u32(ti + 4) & keep));
    }
}

fn get_item(b: u64, i: usize, ti: u64, ansi: bool) {
    let at = items(b).at(i);
    let mask = ptr::read_u32(ti);
    if mask & TCIF_TEXT != 0 {
        ctl::put(ptr::read_u64(ti + 16), ptr::read_u32(ti + 24) as i32, ptr::read_u64(at + I_TEXT), ansi);
    }
    if mask & TCIF_IMAGE != 0 {
        ptr::write_u32(ti + 28, ptr::read_u32(at + I_IMAGE));
    }
    if mask & TCIF_PARAM != 0 {
        ptr::copy(ti + 32, at + I_DATA, extra(b));
    }
    if mask & TCIF_STATE != 0 {
        let m = ptr::read_u32(ti + 8);
        ptr::write_u32(ti + 4, ptr::read_u32(at + I_STATE) & m);
    }
}

fn insert(h: u64, b: u64, i: i64, ti: u64, ansi: bool) -> u64 {
    if ti == 0 || i < 0 {
        return u64::MAX;
    }
    let a = items(b);
    let i = (i as usize).min(a.len());
    if a.insert(i).is_none() {
        return u64::MAX;
    }
    ptr::write_u32(a.at(i) + I_IMAGE, u32::MAX);
    set_item(b, i, ti, ansi);
    // Indexes after it move; the first tab of an empty control is
    // selected.
    for slot in [S_SEL, S_FOCUS] {
        let s = get(b, slot) as i64;
        if s >= i as i64 {
            set(b, slot, (s + 1) as u64);
        }
    }
    if a.len() == 1 {
        set(b, S_SEL, 0);
        set(b, S_FOCUS, 0);
    }
    changed(h, b);
    i as u64
}

fn delete(h: u64, b: u64, i: usize) -> u64 {
    let a = items(b);
    if i >= a.len() {
        return 0;
    }
    ctl::free_text(ptr::read_u64(a.at(i) + I_TEXT));
    a.remove(i);
    for slot in [S_SEL, S_FOCUS] {
        let s = get(b, slot) as i64;
        if s == i as i64 {
            set(b, slot, u64::MAX);
        } else if s > i as i64 {
            set(b, slot, (s - 1) as u64);
        }
    }
    let first = get(b, S_FIRST_SHOWN) as usize;
    if first > 0 && first >= a.len() {
        set(b, S_FIRST_SHOWN, a.len().saturating_sub(1) as u64);
    }
    set(b, S_HOT, 0);
    changed(h, b);
    1
}

fn delete_all(h: u64, b: u64) {
    let a = items(b);
    for i in 0..a.len() {
        ctl::free_text(ptr::read_u64(a.at(i) + I_TEXT));
    }
    a.clear();
    set(b, S_SEL, u64::MAX);
    set(b, S_FOCUS, u64::MAX);
    set(b, S_FIRST_SHOWN, 0);
    set(b, S_HOT, 0);
    changed(h, b);
}

// ------------------------------------------------------------ drawing

/// Owner-drawn tab `i`: WM_DRAWITEM to the parent with ODT_TAB, the
/// selection state and the tab's data (Learn, "Owner-Drawn Tabs").
fn draw_owner(h: u64, b: u64, hdc: u64, i: usize, r: Rect, selected: bool, focus: bool) {
    let mut dis = [0u8; 64];
    let p = ptr::addr_of(&mut dis);
    let id = im::GetDlgCtrlID(h) as u32;
    ptr::write_u32(p, 101);
    ptr::write_u32(p + 4, id);
    ptr::write_u32(p + 8, i as u32);
    ptr::write_u32(p + 12, 1);
    ptr::write_u32(p + 16, u32::from(selected) | if focus { 0x10 } else { 0 });
    ptr::write_u64(p + 24, h);
    ptr::write_u64(p + 32, hdc);
    ctl::write_rect(p + 40, r);
    ptr::write_u64(p + 56, ptr::read_u64(items(b).at(i) + I_DATA));
    let parent = common(b, cc::parent);
    if parent != 0 {
        im::SendMessageW(parent, WM_DRAWITEM, u64::from(id), p);
    }
}

/// One tab's frame and contents.
fn draw_tab(h: u64, b: u64, hdc: u64, i: usize, style: u32, focused: bool) {
    let selected = sel(b) == Some(i);
    let at = items(b).at(i);
    let state = ptr::read_u32(at + I_STATE);
    let r = item_rect(b, i);
    let buttons = style & tl::TCS_BUTTONS != 0;
    let r = if selected { tl::selected_rect(style, r) } else { r };
    // The face, then the edge on the three sides away from the panel.
    let hot = get(b, S_HOT) == i as u64 + 1 && style & tl::TCS_HOTTRACK != 0;
    if buttons {
        let pressed = selected || state & TCIS_BUTTONPRESSED != 0;
        let face = if state & TCIS_HIGHLIGHTED != 0 { COLOR_HIGHLIGHT } else { COLOR_BTNFACE };
        ctl::fill(hdc, r, face);
        if pressed {
            ctl::edge(hdc, r, EDGE_SUNKEN, BF_RECT);
        } else if style & tl::TCS_FLATBUTTONS == 0 || hot {
            ctl::edge(hdc, r, if style & tl::TCS_FLATBUTTONS != 0 { BDR_RAISEDOUTER } else { EDGE_RAISED }, BF_RECT);
        }
    } else {
        let face = if state & TCIS_HIGHLIGHTED != 0 { COLOR_HIGHLIGHT } else { COLOR_BTNFACE };
        ctl::fill(hdc, r, face);
        let sides = match (style & tl::TCS_VERTICAL != 0, style & tl::TCS_BOTTOM != 0) {
            (false, false) => BF_LEFT | BF_TOP | BF_RIGHT,
            (false, true) => BF_LEFT | BF_BOTTOM | BF_RIGHT,
            (true, false) => BF_LEFT | BF_TOP | BF_BOTTOM,
            (true, true) => BF_RIGHT | BF_TOP | BF_BOTTOM,
        };
        ctl::edge(hdc, r, EDGE_RAISED, sides | BF_SOFT);
    }
    // The inside of the edge.
    let inner = Rect { l: r.l + 2, t: r.t + 2, r: r.r - 2, b: r.b - if buttons { 2 } else { 0 } };
    let focus = focused && get(b, S_FOCUS) == i as u64 && style & tl::TCS_FOCUSNEVER == 0;
    if style & tl::TCS_OWNERDRAWFIXED != 0 {
        draw_owner(h, b, hdc, i, inner, selected, focus);
        return;
    }
    let (pad_x, _) = padding(b);
    let (icx, icy) = icon_size(b);
    let mut text_r = Rect { l: inner.l + pad_x - 2, r: inner.r - pad_x + 2, ..inner };
    if let Some(img) = image(b, i) {
        let y = inner.t + (inner.height() - icy) / 2;
        crate::imagelist::ImageList_Draw(get(b, S_IMAGES), img, hdc, text_r.l, y, 0);
        text_r.l += icx + tl::ICON_GAP;
    }
    let s = ptr::read_u64(at + I_TEXT);
    let mut format = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    if style & (tl::TCS_FORCELABELLEFT | tl::TCS_FORCEICONLEFT) == 0 {
        format |= DT_CENTER;
    }
    if ctl::style(h) & WS_DISABLED != 0 {
        ctl::text_disabled(hdc, text_r, s, ctl::len(s), format);
    } else {
        let color = if state & TCIS_HIGHLIGHTED != 0 { COLOR_HIGHLIGHTTEXT } else { COLOR_BTNTEXT };
        ctl::text(hdc, text_r, s, ctl::len(s), format, im::GetSysColor(color));
    }
    if focus {
        let f = Rect { l: inner.l + 1, t: inner.t + 1, r: inner.r - 1, b: inner.b - 1 };
        let mut a = ctl::arr(f);
        im::DrawFocusRect(hdc, ptr::addr_of(&mut a));
    }
}

fn paint(h: u64, b: u64, hdc: u64) {
    let style = ctl::style(h);
    let m = metrics(h, b);
    let old = im::SelectObject(hdc, ctl::font(b));
    let rows = get(b, S_ROWS) as u32;
    if style & tl::TCS_BUTTONS == 0 {
        let panel = tl::panel(&m, rows);
        ctl::edge(hdc, panel, EDGE_RAISED, BF_RECT | BF_SOFT);
    }
    let focused = im::GetFocus() == h;
    let n = items(b).len();
    let s = sel(b);
    for i in (0..n).filter(|&i| Some(i) != s) {
        draw_tab(h, b, hdc, i, style, focused);
    }
    if let Some(s) = s {
        draw_tab(h, b, hdc, s, style, focused);
    }
    if get(b, S_SCROLL) != 0 {
        let (left, right) = tl::arrows(&m);
        let first = get(b, S_FIRST_SHOWN) as usize;
        let more = tl::more_right(&m, n, first, &|i| natural(h, b, i));
        // DFC_SCROLL: DFCS_SCROLLLEFT, DFCS_SCROLLRIGHT, DFCS_INACTIVE.
        let mut l = ctl::arr(Rect { l: left.l, t: left.t, r: right.r, b: left.b });
        im::FillRect(hdc, ptr::addr_of(&mut l), im::GetSysColorBrush(COLOR_BTNFACE));
        let mut l = ctl::arr(left);
        im::DrawFrameControl(hdc, ptr::addr_of(&mut l), 3, 2 | if first == 0 { 0x100 } else { 0 });
        let mut r = ctl::arr(right);
        im::DrawFrameControl(hdc, ptr::addr_of(&mut r), 3, 3 | if more { 0 } else { 0x100 });
    }
    im::SelectObject(hdc, old);
}

// ------------------------------------------------------------ input

fn hit(h: u64, b: u64, x: i32, y: i32) -> Option<usize> {
    let n = items(b).len();
    let style = ctl::style(h);
    if get(b, S_SCROLL) != 0 {
        let (left, right) = tl::arrows(&metrics(h, b));
        if tl::contains(Rect { l: left.l, r: right.r, ..left }, x, y) {
            return None;
        }
    }
    tl::hit(n, sel(b), style, &|i| item_rect(b, i), x, y)
}

/// A press on a scroll arrow moves the first tab shown.
fn arrow_press(h: u64, b: u64, x: i32, y: i32) -> bool {
    if get(b, S_SCROLL) == 0 {
        return false;
    }
    let m = metrics(h, b);
    let (left, right) = tl::arrows(&m);
    let first = get(b, S_FIRST_SHOWN) as usize;
    if tl::contains(left, x, y) {
        if first > 0 {
            set(b, S_FIRST_SHOWN, first as u64 - 1);
            changed(h, b);
        }
        return true;
    }
    if tl::contains(right, x, y) {
        // On while tabs are cut at the right.
        if tl::more_right(&m, items(b).len(), first, &|i| natural(h, b, i)) {
            set(b, S_FIRST_SHOWN, first as u64 + 1);
        }
        changed(h, b);
        return true;
    }
    false
}

fn key(h: u64, b: u64, vk: u64, lp: u64) {
    // NMTCKEYDOWN: wVKey at 24, flags at 28.
    let mut nm = [0u8; 32];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u16(p + 24, vk as u16);
    ptr::write_u32(p + 28, (lp >> 16) as u32);
    ctl::notify(h, p, TCN_KEYDOWN);
    let n = items(b).len();
    if n == 0 {
        return;
    }
    let cur = get(b, S_FOCUS) as i64;
    let to = match vk {
        0x25 | 0x26 => (cur - 1).max(0),
        0x27 | 0x28 => (cur + 1).min(n as i64 - 1),
        0x24 => 0,
        0x23 => n as i64 - 1,
        _ => return,
    };
    if to >= 0 && to != cur || sel(b).is_none() {
        user_select(h, b, to.max(0) as usize);
    }
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    // CS_DBLCLKS | CS_GLOBALCLASS, the class style Windows' has.
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let b = ctl::block(h);
    if b != 0 && (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        ctl::relay(get(b, S_TIP), h, m, wp, lp);
    }
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, SLOTS) {
                return 0;
            }
            let b = ctl::block(h);
            set(b, S_SEL, u64::MAX);
            set(b, S_FOCUS, u64::MAX);
            set(b, S_MINW, u64::MAX);
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            if ctl::style(h) & tl::TCS_TOOLTIPS != 0 {
                let tip = ctl::make_tooltip(h);
                set(b, S_TIP, tip);
                set(b, S_OWN_TIP, 1);
            }
            relayout(h, b);
            0
        }
        WM_DESTROY => {
            if get(b, S_OWN_TIP) != 0 && get(b, S_TIP) != 0 {
                im::DestroyWindow(get(b, S_TIP));
            }
            set(b, S_TIP, 0);
            let a = items(b);
            for i in 0..a.len() {
                ctl::free_text(ptr::read_u64(a.at(i) + I_TEXT));
            }
            a.clear();
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => {
            ctl::fill(wp, ctl::client(h), COLOR_BTNFACE);
            1
        }
        WM_SIZE | WM_STYLECHANGED => {
            changed(h, b);
            0
        }
        WM_SETFONT => {
            set_common(b, cc::font, wp);
            relayout(h, b);
            if lp & 0xFFFF != 0 {
                ctl::redraw(h);
            }
            0
        }
        WM_GETFONT => common(b, cc::font),
        WM_SETFOCUS | WM_KILLFOCUS => {
            ctl::redraw(h);
            0
        }
        WM_GETDLGCODE => 0x1, // DLGC_WANTARROWS
        WM_KEYDOWN => {
            key(h, b, wp, lp);
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = ctl::point(lp);
            if arrow_press(h, b, x, y) {
                return 0;
            }
            let style = ctl::style(h);
            if style & tl::TCS_FOCUSONBUTTONDOWN != 0 && style & tl::TCS_FOCUSNEVER == 0 {
                im::SetFocus(h);
            }
            set(b, S_DOWN, 1);
            if let Some(i) = hit(h, b, x, y) {
                user_select(h, b, i);
            }
            0
        }
        WM_LBUTTONUP => {
            if get(b, S_DOWN) != 0 {
                set(b, S_DOWN, 0);
                ctl::notify_code(h, NM_CLICK);
            }
            0
        }
        WM_RBUTTONUP => {
            ctl::notify_code(h, NM_RCLICK);
            0
        }
        WM_MOUSEMOVE => {
            if ctl::style(h) & tl::TCS_HOTTRACK != 0 {
                let (x, y) = ctl::point(lp);
                let hot = hit(h, b, x, y).map_or(0, |i| i as u64 + 1);
                if hot != get(b, S_HOT) {
                    set(b, S_HOT, hot);
                    ctl::redraw(h);
                    ctl::track_leave(h);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if get(b, S_HOT) != 0 {
                set(b, S_HOT, 0);
                ctl::redraw(h);
            }
            0
        }
        WM_HSCROLL => {
            // SB_THUMBPOSITION: the tab to start the line with.
            if wp & 0xFFFF == 4 && get(b, S_SCROLL) != 0 {
                let pos = ((wp >> 16) & 0xFFFF) as usize;
                set(b, S_FIRST_SHOWN, pos.min(items(b).len().saturating_sub(1)) as u64);
                changed(h, b);
            }
            0
        }
        WM_NOTIFY => ctl::forward(h, m, wp, lp),
        WM_NOTIFYFORMAT => ctl::notify_format(h, b, lp),
        TCM_GETIMAGELIST => get(b, S_IMAGES),
        TCM_SETIMAGELIST => {
            let old = get(b, S_IMAGES);
            set(b, S_IMAGES, lp);
            changed(h, b);
            old
        }
        TCM_GETITEMCOUNT => items(b).len() as u64,
        TCM_GETITEMA | TCM_GETITEMW => {
            if lp == 0 || wp as usize >= items(b).len() {
                return 0;
            }
            get_item(b, wp as usize, lp, m == TCM_GETITEMA);
            1
        }
        TCM_SETITEMA | TCM_SETITEMW => {
            if lp == 0 || wp as usize >= items(b).len() {
                return 0;
            }
            set_item(b, wp as usize, lp, m == TCM_SETITEMA);
            changed(h, b);
            1
        }
        TCM_INSERTITEMA | TCM_INSERTITEMW => insert(h, b, wp as i32 as i64, lp, m == TCM_INSERTITEMA),
        TCM_DELETEITEM => delete(h, b, wp as usize),
        TCM_DELETEALLITEMS => {
            delete_all(h, b);
            1
        }
        TCM_GETITEMRECT => {
            if wp as usize >= items(b).len() {
                return 0;
            }
            if lp != 0 {
                ctl::write_rect(lp, item_rect(b, wp as usize));
            }
            1
        }
        TCM_GETCURSEL => sel(b).map_or(u64::MAX, |s| s as u64),
        TCM_SETCURSEL => {
            // No notification (Learn, TCM_SETCURSEL).
            let i = wp as i32 as i64;
            if i < 0 || i as usize >= items(b).len() {
                return u64::MAX;
            }
            let old = sel(b).map_or(u64::MAX, |s| s as u64);
            set(b, S_SEL, i as u64);
            set(b, S_FOCUS, i as u64);
            reveal(h, b, i as usize);
            changed(h, b);
            old
        }
        TCM_HITTEST => {
            if lp == 0 {
                return u64::MAX;
            }
            let (x, y) = (ptr::read_u32(lp) as i32, ptr::read_u32(lp + 4) as i32);
            match hit(h, b, x, y) {
                Some(i) => {
                    let has_icon = image(b, i).is_some();
                    let flags =
                        tl::hit_flags(item_rect(b, i), if has_icon { icon_size(b).0 } else { 0 }, padding(b).0, x, y);
                    let flags = if flags == tl::TCHT_NOWHERE { tl::TCHT_ONITEMLABEL } else { flags };
                    ptr::write_u32(lp + 8, flags);
                    i as u64
                }
                None => {
                    ptr::write_u32(lp + 8, tl::TCHT_NOWHERE);
                    u64::MAX
                }
            }
        }
        TCM_SETITEMEXTRA => {
            // Only while the control has no tabs (Learn).
            if items(b).len() != 0 || wp > MAX_EXTRA {
                return 0;
            }
            set(b, S_EXTRA, if wp == 0 { 0 } else { wp });
            1
        }
        TCM_ADJUSTRECT => {
            if lp != 0 {
                let r = ctl::read_rect(lp);
                ctl::write_rect(lp, tl::adjust(&metrics(h, b), get(b, S_ROWS) as u32, r, wp != 0));
            }
            0
        }
        TCM_SETITEMSIZE => {
            // The tabs' old size (the first tab's, or the size set).
            let old = match items(b).len() {
                0 => get(b, S_ITEMSIZE),
                _ => {
                    let r = item_rect(b, 0);
                    ctl::pack(r.width(), r.height())
                }
            };
            set(b, S_ITEMSIZE, lp & 0xFFFF_FFFF);
            changed(h, b);
            old
        }
        TCM_REMOVEIMAGE => {
            let il = get(b, S_IMAGES);
            if il != 0 {
                crate::imagelist::ImageList_Remove(il, wp as i32);
            }
            let a = items(b);
            for i in 0..a.len() {
                let img = ptr::read_u32(a.at(i) + I_IMAGE) as i32;
                if img == wp as i32 {
                    ptr::write_u32(a.at(i) + I_IMAGE, u32::MAX);
                } else if img > wp as i32 {
                    ptr::write_u32(a.at(i) + I_IMAGE, (img - 1) as u32);
                }
            }
            changed(h, b);
            0
        }
        TCM_SETPADDING => {
            set(b, S_PADDING, lp & 0xFFFF_FFFF);
            changed(h, b);
            0
        }
        TCM_GETROWCOUNT => get(b, S_ROWS).max(1),
        TCM_GETTOOLTIPS => get(b, S_TIP),
        TCM_SETTOOLTIPS => {
            set(b, S_TIP, wp);
            set(b, S_OWN_TIP, 0);
            set(b, S_TOOLS, 0);
            relayout(h, b);
            0
        }
        TCM_GETCURFOCUS => {
            let f = get(b, S_FOCUS) as i64;
            if f >= 0 && (f as usize) < items(b).len() { f as u64 } else { u64::MAX }
        }
        TCM_SETCURFOCUS => {
            let i = wp as i32 as i64;
            if i < 0 || i as usize >= items(b).len() {
                return 0;
            }
            if ctl::style(h) & tl::TCS_BUTTONS != 0 {
                // A button control's focus is apart from its selection.
                set(b, S_FOCUS, i as u64);
                ctl::redraw(h);
            } else {
                user_select(h, b, i as usize);
            }
            0
        }
        TCM_SETMINTABWIDTH => {
            let old = get(b, S_MINW) as i64;
            let old = if old < 0 { tl::MIN_WIDTH as i64 } else { old };
            set(b, S_MINW, i64::from(lp as u32 as i32) as u64);
            changed(h, b);
            old as u64
        }
        TCM_DESELECTALL => {
            let a = items(b);
            for i in 0..a.len() {
                if wp != 0 && get(b, S_FOCUS) == i as u64 {
                    continue;
                }
                let s = ptr::read_u32(a.at(i) + I_STATE);
                ptr::write_u32(a.at(i) + I_STATE, s & !TCIS_BUTTONPRESSED);
            }
            ctl::redraw(h);
            0
        }
        TCM_HIGHLIGHTITEM => {
            if wp as usize >= items(b).len() {
                return 0;
            }
            let at = items(b).at(wp as usize);
            let s = ptr::read_u32(at + I_STATE);
            let s = if lp & 0xFFFF != 0 { s | TCIS_HIGHLIGHTED } else { s & !TCIS_HIGHLIGHTED };
            ptr::write_u32(at + I_STATE, s);
            ctl::redraw(h);
            1
        }
        TCM_SETEXTENDEDSTYLE => {
            let old = get(b, S_EXSTYLE);
            let mask = if wp == 0 { u64::MAX } else { wp };
            set(b, S_EXSTYLE, (old & !mask) | (lp & mask));
            old
        }
        TCM_GETEXTENDEDSTYLE => get(b, S_EXSTYLE),
        CCM_SETUNICODEFORMAT => 1,
        CCM_GETUNICODEFORMAT => 1,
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
