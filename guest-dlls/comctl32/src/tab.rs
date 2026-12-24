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
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{self, DrawItemStruct, NmTcKeyDown, TcHitTestInfo, TcItemW};
use nt_types::{Ptr, SPtr};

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

nt_types::abi_struct! {
    // Before, in slots after `S_FIRST` 4: `ITEMS` + 0 (3 slots), `S_EXTRA` +
    // 3, `S_SEL` + 4, `S_FOCUS` + 5, `S_IMAGES` + 6, `S_TIP` + 7, `S_OWN_TIP`
    // + 8, `S_PADDING` + 9, `S_ITEMSIZE` + 10, `S_MINW` + 11, `S_FIRST_SHOWN`
    // + 12, `S_ROWS` + 13, `S_SCROLL` + 14, `S_EXSTYLE` + 15, `S_HOT` + 16,
    // `S_TABH` + 17, `S_TOOLS` + 18, `S_DOWN` + 19 and `SLOTS` + 20.
    #[layout(size = 192, no_padding)]
    /// The tab control's block (`ctl.rs`): [`ControlCommon`], then the
    /// control's own fields in 8-byte slots as before. A program can reach it
    /// through the window's extra bytes, so its size stays (D688 rule 3). It
    /// is reached through `GuestPtr` projections and each field is read again
    /// where it is used (D688 rule 1): the notifications and WM_DRAWITEM go to
    /// the parent, which may send messages back or destroy the control.
    #[repr(C)]
    struct TabCtl {
        common: ControlCommon = 0,
        /// The tabs ([`Tab`], each with its program data after it).
        items: ItemSlots = 32,
        /// TCM_SETITEMEXTRA (0: the default, an LPARAM's size).
        extra: u64 = 56,
        /// The selection and the focus, as i64 (-1: none).
        sel: u64 = 64,
        focus: u64 = 72,
        images: u64 = 80,
        tip: u64 = 88,
        /// The tooltip is the control's own (TCS_TOOLTIPS): destroyed with it.
        own_tip: u64 = 96,
        /// TCM_SETPADDING (0: the default) and TCM_SETITEMSIZE, packed.
        padding: u64 = 104,
        item_size: u64 = 112,
        /// TCM_SETMINTABWIDTH as i64 (-1: the default).
        min_w: u64 = 120,
        first_shown: u64 = 128,
        rows: u64 = 136,
        scroll: u64 = 144,
        ex_style: u64 = 152,
        /// The hot tab, index + 1 (TCS_HOTTRACK).
        hot: u64 = 160,
        tab_h: u64 = 168,
        /// The tools the tooltip has (one a tab).
        tools: u64 = 176,
        /// The left button went down in the control (NM_CLICK on its release).
        down: u64 = 184,
    }
}

type Block = GuestPtr<TabCtl>;

/// Field `$f` of block `$b`; 0 without a block (as `ctl::get`).
macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, TabCtl.$f).read() }
    }};
}

/// Set field `$f` of block `$b`; nothing without a block (as `ctl::set`).
macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, TabCtl.$f).write(v);
        }
    }};
}

nt_types::abi_struct! {
    // Before: `I_TEXT` 0, `I_IMAGE` 8, `I_STATE` 12, `I_RECT` 16 and `I_DATA`
    // 32.
    #[layout(size = 32, no_padding)]
    /// A tab (32 bytes): an item of the tabs' items block, which is
    /// comctl32's own. The program's data (TCM_SETITEMEXTRA's size, by
    /// default the lParam's) follows each tab in the items block, its bytes
    /// copied raw ([`Items::tail`]).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Tab {
        /// A heap copy of the label ([`ctl::dup`], 0 for none).
        text: u64 = 0,
        /// The image list index (-1: none), as TCITEM's `iImage`.
        image: i32 = 8,
        /// TCIS_*.
        state: u32 = 12,
        rect: abi::Rect = 16,
    }
}

type Ti = GuestPtr<TcItemW>;

const MAX_EXTRA: u64 = 200;

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

/// The tabs (of a block there is: an index the caller checked), each with
/// its program data.
fn items(b: Block) -> Items<Tab> {
    Items::with_tail(field!(b, TabCtl.items), extra(b))
}

/// How many tabs there are; 0 without a block.
fn count(b: Block) -> usize {
    if b.is_null() { 0 } else { items(b).len() }
}

fn extra(b: Block) -> u64 {
    match get!(b, extra) {
        0 => size_of::<usize>() as u64,
        n => n,
    }
}

fn sel(b: Block) -> Option<usize> {
    let s = get!(b, sel) as i64;
    (s >= 0 && (s as usize) < count(b)).then_some(s as usize)
}

fn padding(b: Block) -> (i32, i32) {
    match get!(b, padding) {
        0 => tl::PADDING,
        v => (v as u16 as i32, (v >> 16) as u16 as i32),
    }
}

fn icon_size(b: Block) -> (i32, i32) {
    let il = get!(b, images);
    let (mut cx, mut cy) = (0i32, 0i32);
    if il != 0 {
        crate::imagelist::ImageList_GetIconSize(
            nt_types::narrow(il),
            nt_types::narrow(ptr::addr_of(&mut cx)),
            nt_types::narrow(ptr::addr_of(&mut cy)),
        );
    }
    (cx, cy)
}

fn item_rect(b: Block, i: usize) -> Rect {
    ctl::read_rect(field!(items(b).at(i), Tab.rect).addr())
}

fn metrics(h: u64, b: Block) -> Metrics {
    let c = ctl::client(h);
    let size = get!(b, item_size);
    let minw = get!(b, min_w) as i64;
    Metrics {
        width: c.width(),
        height: c.height(),
        style: ctl::style(h),
        tab_height: get!(b, tab_h) as i32,
        fixed_width: size as u16 as i32,
        min_width: if minw < 0 { tl::MIN_WIDTH } else { minw as i32 },
        first: get!(b, first_shown) as usize,
        arrow: im::GetSystemMetrics(21).max(16),
    }
}

/// The image of item `i` and whether it is drawn.
fn image(b: Block, i: usize) -> Option<i32> {
    let img = field!(items(b).at(i), Tab.image).read();
    (img >= 0 && get!(b, images) != 0).then_some(img)
}

/// Tab `i`'s natural width (its label, its image and the padding).
fn natural(h: u64, b: Block, i: usize) -> i32 {
    let s = field!(items(b).at(i), Tab.text).read();
    let (w, _) = ctl::extent(h, ctl::font(b.addr()), s, ctl::len(s));
    let icon = if image(b, i).is_some() { icon_size(b).0 } else { 0 };
    tl::natural_width(w, icon, padding(b).0)
}

/// Lay the tabs out again: each tab's width from its label and image,
/// the rows, and the tooltip's tools.
fn relayout(h: u64, b: Block) {
    let font = ctl::font(b.addr());
    let (_, pad_y) = padding(b);
    let (_, icy) = icon_size(b);
    let fixed_h = (get!(b, item_size) >> 16) as u16 as i32;
    let tab_h = if fixed_h > 0 { fixed_h } else { tl::tab_height(ctl::font_height(h, font), icy, pad_y) };
    set!(b, tab_h, tab_h as u64);
    let m = metrics(h, b);
    let n = count(b);
    let placed = tl::layout(&m, n, sel(b), &|i| natural(h, b, i), &mut |i, r| {
        ctl::write_rect(field!(items(b).at(i), Tab.rect).addr(), r)
    });
    set!(b, rows, u64::from(placed.rows));
    set!(b, scroll, u64::from(placed.scroll));
    set!(b, first_shown, placed.first as u64);
    // The tooltip's tools: one a tab, its id the tab's index.
    let tip = get!(b, tip);
    if tip != 0 {
        let had = get!(b, tools) as usize;
        for i in 0..n {
            ctl::set_tool(tip, h, i as u64, item_rect(b, i), i >= had);
        }
        for i in n..had {
            ctl::del_tool(tip, h, i as u64);
        }
        set!(b, tools, n as u64);
    }
}

fn changed(h: u64, b: Block) {
    relayout(h, b);
    ctl::redraw(h);
}

/// Select tab `i` as the user does: TCN_SELCHANGING (TRUE keeps the old
/// tab), the new selection, TCN_SELCHANGE (Learn, TCN_SELCHANGING).
fn user_select(h: u64, b: Block, i: usize) {
    if sel(b) == Some(i) {
        return;
    }
    if ctl::notify_code(h, TCN_SELCHANGING) != 0 {
        return;
    }
    set!(b, sel, i as u64);
    set!(b, focus, i as u64);
    reveal(h, b, i);
    changed(h, b);
    ctl::notify_code(h, TCN_SELCHANGE);
}

/// A scrolled line shows tab `i`.
fn reveal(h: u64, b: Block, i: usize) {
    if get!(b, scroll) == 0 {
        return;
    }
    let first = get!(b, first_shown) as usize;
    if i < first {
        set!(b, first_shown, i as u64);
        return;
    }
    relayout(h, b);
    let m = metrics(h, b);
    let limit = m.width - 2 * m.arrow;
    let mut f = first;
    while f < i && item_rect(b, i).r > limit {
        f += 1;
        set!(b, first_shown, f as u64);
        relayout(h, b);
    }
}

/// The program's data in a TCITEM: TCM_SETITEMEXTRA's bytes from
/// `lParam`'s offset on.
fn ti_data(ti: Ti) -> u64 {
    field!(ti, TcItemW.lparam).addr()
}

/// TCITEM's text pointer and size, image, param, state. Field stores of
/// the fields the mask names, as before (D688 rule 10).
fn set_item(b: Block, i: usize, ti: Ti, ansi: bool) {
    let at = items(b).at(i);
    let mask = field!(ti, TcItemW.mask).read();
    if mask & TCIF_TEXT != 0 {
        ctl::free_text(field!(at, Tab.text).read());
        field!(at, Tab.text).write(ctl::dup(nt_types::wide(field!(ti, TcItemW.text).read()), ansi));
    }
    if mask & TCIF_IMAGE != 0 {
        field!(at, Tab.image).write(field!(ti, TcItemW.image).read());
    }
    if mask & TCIF_PARAM != 0 {
        ptr::copy(items(b).tail(i).addr(), ti_data(ti), extra(b));
    }
    if mask & TCIF_STATE != 0 {
        let keep = field!(ti, TcItemW.state_mask).read();
        let old = field!(at, Tab.state).read();
        field!(at, Tab.state).write((old & !keep) | (field!(ti, TcItemW.state).read() & keep));
    }
}

fn get_item(b: Block, i: usize, ti: Ti, ansi: bool) {
    let at = items(b).at(i);
    let mask = field!(ti, TcItemW.mask).read();
    if mask & TCIF_TEXT != 0 {
        ctl::put(
            nt_types::wide(field!(ti, TcItemW.text).read()),
            field!(ti, TcItemW.cch_text_max).read(),
            field!(at, Tab.text).read(),
            ansi,
        );
    }
    if mask & TCIF_IMAGE != 0 {
        field!(ti, TcItemW.image).write(field!(at, Tab.image).read());
    }
    if mask & TCIF_PARAM != 0 {
        ptr::copy(ti_data(ti), items(b).tail(i).addr(), extra(b));
    }
    if mask & TCIF_STATE != 0 {
        let m = field!(ti, TcItemW.state_mask).read();
        field!(ti, TcItemW.state).write(field!(at, Tab.state).read() & m);
    }
}

fn insert(h: u64, b: Block, i: i64, ti: Ti, ansi: bool) -> u64 {
    if ti.is_null() || i < 0 {
        return u64::MAX;
    }
    let a = items(b);
    let i = (i as usize).min(a.len());
    let Some(at) = a.insert(i) else { return u64::MAX };
    field!(at, Tab.image).write(-1);
    set_item(b, i, ti, ansi);
    // Indexes after it move; the first tab of an empty control is
    // selected.
    for s in [field!(b, TabCtl.sel), field!(b, TabCtl.focus)] {
        let v = s.read() as i64;
        if v >= i as i64 {
            s.write((v + 1) as u64);
        }
    }
    if a.len() == 1 {
        set!(b, sel, 0);
        set!(b, focus, 0);
    }
    changed(h, b);
    i as u64
}

fn delete(h: u64, b: Block, i: usize) -> u64 {
    if i >= count(b) {
        return 0;
    }
    let a = items(b);
    ctl::free_text(field!(a.at(i), Tab.text).read());
    a.remove(i);
    for s in [field!(b, TabCtl.sel), field!(b, TabCtl.focus)] {
        let v = s.read() as i64;
        if v == i as i64 {
            s.write(u64::MAX);
        } else if v > i as i64 {
            s.write((v - 1) as u64);
        }
    }
    let first = get!(b, first_shown) as usize;
    if first > 0 && first >= a.len() {
        set!(b, first_shown, a.len().saturating_sub(1) as u64);
    }
    set!(b, hot, 0);
    changed(h, b);
    1
}

/// Every tab's label freed and the tabs gone.
fn free_all(b: Block) {
    if b.is_null() {
        return;
    }
    let a = items(b);
    for i in 0..a.len() {
        ctl::free_text(field!(a.at(i), Tab.text).read());
    }
    a.clear();
}

fn delete_all(h: u64, b: Block) {
    free_all(b);
    set!(b, sel, u64::MAX);
    set!(b, focus, u64::MAX);
    set!(b, first_shown, 0);
    set!(b, hot, 0);
    changed(h, b);
}

// ------------------------------------------------------------ drawing

/// Owner-drawn tab `i`: WM_DRAWITEM to the parent with ODT_TAB, the
/// selection state and the tab's data (Learn, "Owner-Drawn Tabs"). Every
/// hole is zero, as the zeroed buffer before had it.
fn draw_owner(h: u64, b: Block, hdc: u64, i: usize, r: Rect, selected: bool, focus: bool) {
    let id = im::GetDlgCtrlID(h) as u32;
    let mut dis = DrawItemStruct {
        // ODT_TAB.
        ctl_type: 101,
        ctl_id: id,
        item_id: i as u32,
        // ODA_DRAWENTIRE.
        item_action: 1,
        item_state: u32::from(selected) | if focus { 0x10 } else { 0 },
        hwnd_item: nt_types::narrow(h),
        hdc: nt_types::narrow(hdc),
        rc_item: abi::Rect { left: r.l, top: r.t, right: r.r, bottom: r.b },
        // The data's first pointer-sized value.
        item_data: items(b).tail(i).cast::<nt_types::Ptr>().read(),
        ..DrawItemStruct::default()
    };
    let parent = common(b.addr(), cc::parent);
    if parent != 0 {
        im::SendMessageW(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
    }
}

/// One tab's frame and contents.
fn draw_tab(h: u64, b: Block, hdc: u64, i: usize, style: u32, focused: bool) {
    let selected = sel(b) == Some(i);
    let at = items(b).at(i);
    let state = field!(at, Tab.state).read();
    let r = item_rect(b, i);
    let buttons = style & tl::TCS_BUTTONS != 0;
    let r = if selected { tl::selected_rect(style, r) } else { r };
    // The face, then the edge on the three sides away from the panel.
    let hot = get!(b, hot) == i as u64 + 1 && style & tl::TCS_HOTTRACK != 0;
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
    let focus = focused && get!(b, focus) == i as u64 && style & tl::TCS_FOCUSNEVER == 0;
    if style & tl::TCS_OWNERDRAWFIXED != 0 {
        draw_owner(h, b, hdc, i, inner, selected, focus);
        return;
    }
    let (pad_x, _) = padding(b);
    let (icx, icy) = icon_size(b);
    let mut text_r = Rect { l: inner.l + pad_x - 2, r: inner.r - pad_x + 2, ..inner };
    if let Some(img) = image(b, i) {
        let y = inner.t + (inner.height() - icy) / 2;
        crate::imagelist::ImageList_Draw(nt_types::narrow(get!(b, images)), img, nt_types::narrow(hdc), text_r.l, y, 0);
        text_r.l += icx + tl::ICON_GAP;
    }
    let s = field!(at, Tab.text).read();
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

fn paint(h: u64, b: Block, hdc: u64) {
    let style = ctl::style(h);
    let m = metrics(h, b);
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    let rows = get!(b, rows) as u32;
    if style & tl::TCS_BUTTONS == 0 {
        let panel = tl::panel(&m, rows);
        ctl::edge(hdc, panel, EDGE_RAISED, BF_RECT | BF_SOFT);
    }
    let focused = im::GetFocus() == h;
    let n = count(b);
    let s = sel(b);
    for i in (0..n).filter(|&i| Some(i) != s) {
        draw_tab(h, b, hdc, i, style, focused);
    }
    if let Some(s) = s {
        draw_tab(h, b, hdc, s, style, focused);
    }
    if get!(b, scroll) != 0 {
        let (left, right) = tl::arrows(&m);
        let first = get!(b, first_shown) as usize;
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

fn hit(h: u64, b: Block, x: i32, y: i32) -> Option<usize> {
    let n = count(b);
    let style = ctl::style(h);
    if get!(b, scroll) != 0 {
        let (left, right) = tl::arrows(&metrics(h, b));
        if tl::contains(Rect { l: left.l, r: right.r, ..left }, x, y) {
            return None;
        }
    }
    tl::hit(n, sel(b), style, &|i| item_rect(b, i), x, y)
}

/// A press on a scroll arrow moves the first tab shown.
fn arrow_press(h: u64, b: Block, x: i32, y: i32) -> bool {
    if get!(b, scroll) == 0 {
        return false;
    }
    let m = metrics(h, b);
    let (left, right) = tl::arrows(&m);
    let first = get!(b, first_shown) as usize;
    if tl::contains(left, x, y) {
        if first > 0 {
            set!(b, first_shown, first as u64 - 1);
            changed(h, b);
        }
        return true;
    }
    if tl::contains(right, x, y) {
        // On while tabs are cut at the right.
        if tl::more_right(&m, count(b), first, &|i| natural(h, b, i)) {
            set!(b, first_shown, first as u64 + 1);
        }
        changed(h, b);
        return true;
    }
    false
}

fn key(h: u64, b: Block, vk: u64, lp: u64) {
    // NMTCKEYDOWN, packed: wVKey at 24, flags (lParam's high word) at 26,
    // as Windows writes them (D710, run ctl-defects r1). Field stores into
    // the zeroed 32 bytes the notification always had (D688 rules 3 and
    // 10): NMHDR's 24, then 24 to 30; 30 and 31 are not written and stay
    // zero, as the run reads them.
    let mut nm = [0u8; 32];
    let p = GuestPtr::<NmTcKeyDown>::new(ptr::addr_of(&mut nm));
    field!(p, NmTcKeyDown.vkey).write(vk as u16);
    field!(p, NmTcKeyDown.flags).write((lp >> 16) as u32);
    ctl::notify(h, p.addr(), TCN_KEYDOWN);
    let n = count(b);
    if n == 0 {
        return;
    }
    let cur = get!(b, focus) as i64;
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
    let p = proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    // CS_DBLCLKS | CS_GLOBALCLASS, the class style Windows' has.
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    if !b.is_null() && (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        ctl::relay(get!(b, tip), h, m, wp, lp);
    }
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, (size_of::<TabCtl>() / 8) as u64) {
                return 0;
            }
            let b = block(h);
            set!(b, sel, u64::MAX);
            set!(b, focus, u64::MAX);
            set!(b, min_w, u64::MAX);
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            if ctl::style(h) & tl::TCS_TOOLTIPS != 0 {
                let tip = ctl::make_tooltip(h);
                set!(b, tip, tip);
                set!(b, own_tip, 1);
            }
            relayout(h, b);
            0
        }
        WM_DESTROY => {
            if get!(b, own_tip) != 0 && get!(b, tip) != 0 {
                im::DestroyWindow(get!(b, tip));
            }
            set!(b, tip, 0);
            free_all(b);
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
            set_common(b.addr(), cc::font, wp);
            relayout(h, b);
            if lp & 0xFFFF != 0 {
                ctl::redraw(h);
            }
            0
        }
        WM_GETFONT => common(b.addr(), cc::font),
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
            set!(b, down, 1);
            if let Some(i) = hit(h, b, x, y) {
                user_select(h, b, i);
            }
            0
        }
        WM_LBUTTONUP => {
            if get!(b, down) != 0 {
                set!(b, down, 0);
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
                if hot != get!(b, hot) {
                    set!(b, hot, hot);
                    ctl::redraw(h);
                    ctl::track_leave(h);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            if get!(b, hot) != 0 {
                set!(b, hot, 0);
                ctl::redraw(h);
            }
            0
        }
        WM_HSCROLL => {
            // SB_THUMBPOSITION: the tab to start the line with.
            if wp & 0xFFFF == 4 && get!(b, scroll) != 0 {
                let pos = ((wp >> 16) & 0xFFFF) as usize;
                set!(b, first_shown, pos.min(count(b).saturating_sub(1)) as u64);
                changed(h, b);
            }
            0
        }
        WM_NOTIFY => ctl::forward(h, m, wp, lp),
        WM_NOTIFYFORMAT => ctl::notify_format(h, b.addr(), lp),
        TCM_GETIMAGELIST => get!(b, images),
        TCM_SETIMAGELIST => {
            let old = get!(b, images);
            set!(b, images, lp);
            changed(h, b);
            old
        }
        TCM_GETITEMCOUNT => count(b) as u64,
        TCM_GETITEMA | TCM_GETITEMW => {
            if lp == 0 || wp as usize >= count(b) {
                return 0;
            }
            get_item(b, wp as usize, Ti::new(lp), m == TCM_GETITEMA);
            1
        }
        TCM_SETITEMA | TCM_SETITEMW => {
            if lp == 0 || wp as usize >= count(b) {
                return 0;
            }
            set_item(b, wp as usize, Ti::new(lp), m == TCM_SETITEMA);
            changed(h, b);
            1
        }
        TCM_INSERTITEMA | TCM_INSERTITEMW => insert(h, b, wp as i32 as i64, Ti::new(lp), m == TCM_INSERTITEMA),
        TCM_DELETEITEM => delete(h, b, wp as usize),
        TCM_DELETEALLITEMS => {
            delete_all(h, b);
            1
        }
        TCM_GETITEMRECT => {
            if wp as usize >= count(b) {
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
            if i < 0 || i as usize >= count(b) {
                return u64::MAX;
            }
            let old = sel(b).map_or(u64::MAX, |s| s as u64);
            set!(b, sel, i as u64);
            set!(b, focus, i as u64);
            reveal(h, b, i as usize);
            changed(h, b);
            old
        }
        TCM_HITTEST => {
            if lp == 0 {
                return u64::MAX;
            }
            let p = GuestPtr::<TcHitTestInfo>::new(lp);
            let pt = field!(p, TcHitTestInfo.pt).read();
            let (x, y) = (pt.x, pt.y);
            // A field store: the flags alone, as before.
            match hit(h, b, x, y) {
                Some(i) => {
                    let has_icon = image(b, i).is_some();
                    let flags =
                        tl::hit_flags(item_rect(b, i), if has_icon { icon_size(b).0 } else { 0 }, padding(b).0, x, y);
                    let flags = if flags == tl::TCHT_NOWHERE { tl::TCHT_ONITEMLABEL } else { flags };
                    field!(p, TcHitTestInfo.flags).write(flags);
                    i as u64
                }
                None => {
                    field!(p, TcHitTestInfo.flags).write(tl::TCHT_NOWHERE);
                    u64::MAX
                }
            }
        }
        TCM_SETITEMEXTRA => {
            // Only while the control has no tabs (Learn).
            if count(b) != 0 || wp > MAX_EXTRA {
                return 0;
            }
            set!(b, extra, if wp == 0 { 0 } else { wp });
            1
        }
        TCM_ADJUSTRECT => {
            if lp != 0 {
                let r = ctl::read_rect(lp);
                ctl::write_rect(lp, tl::adjust(&metrics(h, b), get!(b, rows) as u32, r, wp != 0));
            }
            0
        }
        TCM_SETITEMSIZE => {
            // The tabs' old size (the first tab's, or the size set).
            let old = match count(b) {
                0 => get!(b, item_size),
                _ => {
                    let r = item_rect(b, 0);
                    ctl::pack(r.width(), r.height())
                }
            };
            set!(b, item_size, lp & 0xFFFF_FFFF);
            changed(h, b);
            old
        }
        TCM_REMOVEIMAGE => {
            let il = get!(b, images);
            if il != 0 {
                crate::imagelist::ImageList_Remove(nt_types::narrow(il), wp as i32);
            }
            for i in 0..count(b) {
                let img = field!(items(b).at(i), Tab.image);
                let v = img.read();
                if v == wp as i32 {
                    img.write(-1);
                } else if v > wp as i32 {
                    img.write(v - 1);
                }
            }
            changed(h, b);
            0
        }
        TCM_SETPADDING => {
            set!(b, padding, lp & 0xFFFF_FFFF);
            changed(h, b);
            0
        }
        TCM_GETROWCOUNT => get!(b, rows).max(1),
        TCM_GETTOOLTIPS => get!(b, tip),
        TCM_SETTOOLTIPS => {
            set!(b, tip, wp);
            set!(b, own_tip, 0);
            set!(b, tools, 0);
            relayout(h, b);
            0
        }
        TCM_GETCURFOCUS => {
            let f = get!(b, focus) as i64;
            if f >= 0 && (f as usize) < count(b) { f as u64 } else { u64::MAX }
        }
        TCM_SETCURFOCUS => {
            let i = wp as i32 as i64;
            if i < 0 || i as usize >= count(b) {
                return 0;
            }
            if ctl::style(h) & tl::TCS_BUTTONS != 0 {
                // A button control's focus is apart from its selection.
                set!(b, focus, i as u64);
                ctl::redraw(h);
            } else {
                user_select(h, b, i as usize);
            }
            0
        }
        TCM_SETMINTABWIDTH => {
            let old = get!(b, min_w) as i64;
            let old = if old < 0 { tl::MIN_WIDTH as i64 } else { old };
            set!(b, min_w, i64::from(lp as u32 as i32) as u64);
            changed(h, b);
            old as u64
        }
        TCM_DESELECTALL => {
            for i in 0..count(b) {
                if wp != 0 && get!(b, focus) == i as u64 {
                    continue;
                }
                let st = field!(items(b).at(i), Tab.state);
                st.write(st.read() & !TCIS_BUTTONPRESSED);
            }
            ctl::redraw(h);
            0
        }
        TCM_HIGHLIGHTITEM => {
            if wp as usize >= count(b) {
                return 0;
            }
            let st = field!(items(b).at(wp as usize), Tab.state);
            let s = st.read();
            let s = if lp & 0xFFFF != 0 { s | TCIS_HIGHLIGHTED } else { s & !TCIS_HIGHLIGHTED };
            st.write(s);
            ctl::redraw(h);
            1
        }
        TCM_SETEXTENDEDSTYLE => {
            let old = get!(b, ex_style);
            let mask = if wp == 0 { u64::MAX } else { wp };
            set!(b, ex_style, (old & !mask) | (lp & mask));
            old
        }
        TCM_GETEXTENDEDSTYLE => get!(b, ex_style),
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
