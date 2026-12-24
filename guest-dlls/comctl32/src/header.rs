//! `SysHeader32` (D1124): the items, their order, the dividers and the
//! notifications. The list view reads its columns here too.
//!
//! Dragging an item to another place (HDS_DRAGDROP) and the filter bar are
//! not here yet.

use crate::ctl::{self, *};
use crate::imports as im;
use controls::listview as rules;
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{HdHitTestInfo, HdItemW, HdLayout, NmCustomDraw, NmHeaderW, WindowPos};
use nt_types::{Ptr, SPtr};

/// "SysHeader32".
#[rustfmt::skip]
pub(crate) const CLASS: [u16; 12] = [83, 121, 115, 72, 101, 97, 100, 101, 114, 51, 50, 0];

pub(crate) const HDM_GETITEMCOUNT: u32 = 0x1200;
const HDM_INSERTITEMA: u32 = 0x1201;
pub(crate) const HDM_DELETEITEM: u32 = 0x1202;
const HDM_GETITEMA: u32 = 0x1203;
const HDM_SETITEMA: u32 = 0x1204;
const HDM_LAYOUT: u32 = 0x1205;
const HDM_HITTEST: u32 = 0x1206;
const HDM_GETITEMRECT: u32 = 0x1207;
pub(crate) const HDM_SETIMAGELIST: u32 = 0x1208;
const HDM_GETIMAGELIST: u32 = 0x1209;
pub(crate) const HDM_INSERTITEMW: u32 = 0x120A;
const HDM_GETITEMW: u32 = 0x120B;
pub(crate) const HDM_SETITEMW: u32 = 0x120C;
const HDM_ORDERTOINDEX: u32 = 0x120F;
pub(crate) const HDM_GETORDERARRAY: u32 = 0x1211;
pub(crate) const HDM_SETORDERARRAY: u32 = 0x1212;

/// Each notification's Unicode code, and its ANSI one.
type Code = (i32, i32);
const HDN_ITEMCHANGING: Code = (-320, -300);
pub(crate) const HDN_ITEMCHANGED: Code = (-321, -301);
pub(crate) const HDN_ITEMCLICK: Code = (-322, -302);
const HDN_ITEMDBLCLICK: Code = (-323, -303);
pub(crate) const HDN_DIVIDERDBLCLICK: Code = (-325, -305);
const HDN_BEGINTRACK: Code = (-326, -306);
const HDN_ENDTRACK: Code = (-327, -307);

pub(crate) const HDI_WIDTH: u32 = 0x1;
pub(crate) const HDI_TEXT: u32 = 0x2;
pub(crate) const HDI_FORMAT: u32 = 0x4;
const HDI_LPARAM: u32 = 0x8;
const HDI_BITMAP: u32 = 0x10;
pub(crate) const HDI_IMAGE: u32 = 0x20;
pub(crate) const HDI_ORDER: u32 = 0x80;

const HDF_JUSTIFYMASK: i32 = 0x3;
const HDF_SORTDOWN: i32 = 0x200;
const HDF_SORTUP: i32 = 0x400;
pub(crate) const HDF_IMAGE: i32 = 0x800;
const HDF_BITMAP_ON_RIGHT: i32 = 0x1000;
pub(crate) const HDF_STRING: i32 = 0x4000;
const HDF_OWNERDRAW: i32 = 0x8000;

pub(crate) const HDS_BUTTONS: u32 = 0x2;
const HDS_HIDDEN: u32 = 0x8;
pub(crate) const HDS_FULLDRAG: u32 = 0x80;
const HDS_NOSIZING: u32 = 0x800;

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// A header item. `order` is its place among the shown ones.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        text: u64 = 0,
        lparam: u64 = 8,
        bitmap: u64 = 16,
        pub width: i32 = 24,
        /// `HDF_*`.
        pub format: i32 = 28,
        pub image: i32 = 32,
        pub order: i32 = 36,
        _pad: u64 = 40,
    }
}

nt_types::abi_struct! {
    #[layout(size = 96, no_padding)]
    #[repr(C)]
    struct Block {
        common: ControlCommon = 0,
        items: ItemSlots = 32,
        images: u64 = 56,
        /// 0 nothing, 1 an item pressed, 2 a divider dragged.
        tracking: u32 = 64,
        /// The item pressed or whose divider is dragged.
        item: i32 = 68,
        /// A drag: the cursor's distance from the divider, and the width
        /// before.
        grab: i32 = 72,
        was: i32 = 76,
        /// 1 while the pressed item looks so.
        down: u32 = 80,
        _pad: [u32; 3] = 84,
    }
}

type B = GuestPtr<Block>;

macro_rules! get {
    ($b:expr, $f:ident) => {
        field!($b, Block.$f).read()
    };
}

macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let v = $v;
        field!($b, Block.$f).write(v)
    }};
}

/// The header's block, if the window is one with a block.
fn block(h: u64) -> Option<B> {
    let b = B::new(ctl::block(h));
    (!b.is_null()).then_some(b)
}

fn items(b: B) -> Items<Item> {
    Items::new(field!(b, Block.items))
}

// ------------------------------------------------------------ what the list view asks

pub(crate) fn count(h: u64) -> i32 {
    block(h).map_or(0, |b| items(b).len() as i32)
}

pub(crate) fn item(h: u64, i: i32) -> Option<Item> {
    block(h).and_then(|b| items(b).get(usize::try_from(i).ok()?))
}

/// The item shown at place `k`.
pub(crate) fn at_order(h: u64, k: i32) -> Option<i32> {
    (0..count(h)).find(|&i| item(h, i).is_some_and(|x| x.order == k))
}

/// The items as they are shown: their index and width.
pub(crate) fn shown(h: u64) -> impl Iterator<Item = (i32, i32)> {
    (0..count(h)).map_while(move |k| at_order(h, k).and_then(|i| Some((i, item(h, i)?.width))))
}

/// Item `i`'s left and right.
pub(crate) fn span(h: u64, i: i32) -> (i32, i32) {
    let mut l = 0;
    for (j, w) in shown(h) {
        if i == j {
            return (l, l + w);
        }
        l += w;
    }
    (l, l)
}

pub(crate) fn total(h: u64) -> i32 {
    shown(h).fold(0, |a, (_, w)| a.saturating_add(w))
}

/// Item `i`'s text.
pub(crate) fn text(h: u64, i: i32) -> Text {
    Text::stored(item(h, i).map_or(0, |x| x.text))
}

/// The header's height for its font.
pub(crate) fn height(h: u64) -> i32 {
    ctl::font_height(h, ctl::font(ctl::block(h))) + 6
}

// ------------------------------------------------------------ changes

/// Set what `mask` names from a program's HDITEM.
fn assign(b: B, i: usize, p: GuestPtr<HdItemW>, ansi: bool) {
    let mask = field!(p, HdItemW.mask).read();
    let at = items(b).at(i);
    if mask & HDI_WIDTH != 0 {
        field!(at, Item.width).write(field!(p, HdItemW.cxy).read().max(0));
    }
    if mask & HDI_TEXT != 0 {
        let old = field!(at, Item.text);
        ctl::free_text(old.read());
        old.write(ctl::dup(nt_types::wide(field!(p, HdItemW.text).read()), ansi));
        if mask & HDI_FORMAT == 0 {
            let f = field!(at, Item.format);
            f.write(f.read() | HDF_STRING);
        }
    }
    if mask & HDI_FORMAT != 0 {
        field!(at, Item.format).write(field!(p, HdItemW.fmt).read());
    }
    if mask & HDI_LPARAM != 0 {
        field!(at, Item.lparam).write(nt_types::wide_s(field!(p, HdItemW.lparam).read()));
    }
    if mask & HDI_BITMAP != 0 {
        field!(at, Item.bitmap).write(nt_types::wide_s(field!(p, HdItemW.bitmap).read()));
    }
    if mask & HDI_IMAGE != 0 {
        field!(at, Item.image).write(field!(p, HdItemW.image).read());
    }
    if mask & HDI_ORDER != 0 {
        reorder(b, i, field!(p, HdItemW.order).read());
    }
}

/// Move item `i` to place `to`; the ones between make room.
fn reorder(b: B, i: usize, to: i32) {
    let all = items(b);
    let n = all.len() as i32;
    let to = to.clamp(0, n - 1);
    let from = field!(all.at(i), Item.order).read();
    for j in 0..all.len() {
        let o = field!(all.at(j), Item.order);
        let v = o.read();
        if from < v && v <= to {
            o.write(v - 1);
        } else if to <= v && v < from {
            o.write(v + 1);
        }
    }
    field!(all.at(i), Item.order).write(to);
}

fn insert(h: u64, b: B, at: i32, p: u64, ansi: bool) -> i32 {
    let all = items(b);
    let n = all.len();
    let Ok(at) = usize::try_from(at) else { return -1 };
    let at = at.min(n);
    if all.insert(at).is_none() {
        return -1;
    }
    field!(all.at(at), Item.order).write(n as i32);
    // Without HDI_ORDER an item shows before the one it pushed away.
    let place = (at < n).then(|| field!(all.at(at + 1), Item.order).read());
    if let Some(k) = place {
        reorder(b, at, k);
    }
    assign(b, at, GuestPtr::new(p), ansi);
    ctl::redraw(h);
    at as i32
}

fn delete(h: u64, b: B, i: i32) -> bool {
    let Some(old) = usize::try_from(i).ok().and_then(|i| items(b).get(i)) else { return false };
    reorder(b, i as usize, i32::MAX);
    ctl::free_text(old.text);
    items(b).remove(i as usize);
    ctl::redraw(h);
    true
}

fn read(b: B, i: i32, p: u64, ansi: bool) -> bool {
    let Some(x) = usize::try_from(i).ok().and_then(|i| items(b).get(i)) else { return false };
    let p = GuestPtr::<HdItemW>::new(p);
    let mask = field!(p, HdItemW.mask).read();
    if mask & HDI_WIDTH != 0 {
        field!(p, HdItemW.cxy).write(x.width);
    }
    if mask & HDI_TEXT != 0 {
        let to = nt_types::wide(field!(p, HdItemW.text).read());
        ctl::put(to, field!(p, HdItemW.cch_text_max).read(), x.text, ansi);
    }
    if mask & HDI_FORMAT != 0 {
        field!(p, HdItemW.fmt).write(x.format);
    }
    if mask & HDI_LPARAM != 0 {
        field!(p, HdItemW.lparam).write(nt_types::narrow(x.lparam));
    }
    if mask & HDI_BITMAP != 0 {
        field!(p, HdItemW.bitmap).write(nt_types::narrow(x.bitmap));
    }
    if mask & HDI_IMAGE != 0 {
        field!(p, HdItemW.image).write(x.image);
    }
    if mask & HDI_ORDER != 0 {
        field!(p, HdItemW.order).write(x.order);
    }
    true
}

// ------------------------------------------------------------ notifications and the mouse

/// NMHEADER about item `i`, with its new width as HDITEM when there is one.
fn notify(h: u64, code: Code, i: i32, width: Option<i32>) -> u64 {
    let mut data = HdItemW { mask: HDI_WIDTH, cxy: width.unwrap_or(0), ..HdItemW::default() };
    let data = if width.is_some() { GuestPtr::of(&mut data).addr() } else { 0 };
    let mut nm = NmHeaderW { item: i, button: 0, data: nt_types::narrow(data), ..NmHeaderW::default() };
    let ansi = common(ctl::block(h), cc::ansi) != 0;
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), if ansi { code.1 } else { code.0 })
}

/// A new width, told before and after.
fn resize(h: u64, i: i32, width: i32) {
    if notify(h, HDN_ITEMCHANGING, i, Some(width)) as u32 != 0 {
        return;
    }
    if let Some(b) = block(h)
        && (i as usize) < items(b).len()
    {
        field!(items(b).at(i as usize), Item.width).write(width);
        ctl::redraw(h);
        notify(h, HDN_ITEMCHANGED, i, Some(width));
    }
}

fn hit(h: u64, x: i32, y: i32) -> Option<(i32, bool)> {
    let c = ctl::client(h);
    (y >= c.t && y < c.b).then(|| rules::header_hit(shown(h), x)).flatten()
}

fn press(h: u64, b: B, pt: (i32, i32)) {
    let Some((i, divider)) = hit(h, pt.0, pt.1) else { return };
    let style = ctl::style(h);
    let (l, r) = span(h, i);
    if divider {
        if style & HDS_NOSIZING != 0 || notify(h, HDN_BEGINTRACK, i, Some(r - l)) as u32 != 0 || block(h).is_none() {
            return;
        }
        set!(b, grab, pt.0 - r);
        set!(b, was, r - l);
    } else if style & HDS_BUTTONS == 0 {
        return;
    }
    set!(b, tracking, if divider { 2 } else { 1 });
    set!(b, item, i);
    set!(b, down, 1);
    im::SetCapture(h);
    ctl::redraw(h);
}

fn drag(h: u64, b: B, pt: (i32, i32)) {
    let i = get!(b, item);
    match get!(b, tracking) {
        1 => {
            let down = u32::from(hit(h, pt.0, pt.1).is_some_and(|(j, _)| i == j));
            if down != get!(b, down) {
                set!(b, down, down);
                ctl::redraw(h);
            }
        }
        2 => {
            let (l, r) = span(h, i);
            let width = (pt.0 - get!(b, grab) - l).max(0);
            if width != r - l {
                resize(h, i, width);
            }
        }
        _ => {}
    }
}

fn release(h: u64, b: B) {
    let (tracking, i, down) = (get!(b, tracking), get!(b, item), get!(b, down));
    if tracking == 0 {
        return;
    }
    set!(b, tracking, 0);
    im::ReleaseCapture();
    ctl::redraw(h);
    match tracking {
        1 if down != 0 => {
            notify(h, HDN_ITEMCLICK, i, None);
        }
        2 => {
            let (l, r) = span(h, i);
            notify(h, HDN_ENDTRACK, i, Some(r - l));
        }
        _ => {}
    }
}

// ------------------------------------------------------------ drawing

fn paint(h: u64, b: B, hdc: u64) {
    let c = ctl::client(h);
    ctl::fill(hdc, c, COLOR_BTNFACE);
    let mut nm = NmCustomDraw::default();
    let p = GuestPtr::of(&mut nm).addr();
    let first = ctl::custom_draw(h, p, CDDS_PREPAINT, hdc, c, 0, 0, 0);
    if first & CDRF_SKIPDEFAULT != 0 || block(h).is_none() {
        return;
    }
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    let mut l = 0;
    for k in 0..count(h) {
        let Some((i, x)) = at_order(h, k).and_then(|i| Some((i, item(h, i)?))) else { break };
        let r = Rect { l, r: l + x.width, ..c };
        l = r.r;
        if r.is_empty() || r.l >= c.r {
            continue;
        }
        let pressed = get!(b, tracking) == 1 && get!(b, item) == i && get!(b, down) != 0;
        let state = if pressed { CDIS_SELECTED } else { 0 };
        let answer = if first & CDRF_NOTIFYITEMDRAW != 0 {
            ctl::custom_draw(h, p, CDDS_ITEM | CDDS_PREPAINT, hdc, r, i as u32 as u64, state, x.lparam)
        } else {
            0
        };
        if block(h).is_none() {
            return;
        }
        if answer & CDRF_SKIPDEFAULT == 0 {
            draw_item(h, b, hdc, i, r, pressed);
        }
        if answer & CDRF_NOTIFYPOSTPAINT != 0 {
            ctl::custom_draw(h, p, CDDS_ITEM | CDDS_POSTPAINT, hdc, r, i as u32 as u64, state, x.lparam);
        }
        if block(h).is_none() {
            return;
        }
    }
    let rest = Rect { l, ..c };
    if !rest.is_empty() {
        ctl::edge(hdc, rest, EDGE_RAISED, BF_TOP | BF_BOTTOM | BF_LEFT | BF_SOFT);
    }
    im::SelectObject(hdc, old);
    if first & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(h, p, CDDS_POSTPAINT, hdc, c, 0, 0, 0);
    }
}

fn draw_item(h: u64, b: B, hdc: u64, i: i32, r: Rect, pressed: bool) {
    let Some(x) = item(h, i) else { return };
    if x.format & HDF_OWNERDRAW != 0 {
        let parent = common(b.addr(), cc::parent);
        let id = im::GetDlgCtrlID(h) as u32;
        let mut dis = nt_types::abi::DrawItemStruct {
            // ODT_HEADER, ODA_DRAWENTIRE, ODS_SELECTED.
            ctl_type: 100,
            ctl_id: id,
            item_id: i as u32,
            item_action: 1,
            item_state: u32::from(pressed),
            hwnd_item: nt_types::narrow(h),
            hdc: nt_types::narrow(hdc),
            rc_item: nt_types::abi::Rect { left: r.l, top: r.t, right: r.r, bottom: r.b },
            item_data: nt_types::narrow(x.lparam),
            ..nt_types::abi::DrawItemStruct::default()
        };
        im::SendMessageW(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
        return;
    }
    if pressed {
        ctl::frame(hdc, r, COLOR_BTNSHADOW);
    } else {
        ctl::edge(hdc, r, EDGE_RAISED, BF_RECT | BF_SOFT);
    }
    let by = i32::from(pressed);
    let mut inner = Rect { l: r.l + 6 + by, t: r.t + by, r: r.r - 6 + by, b: r.b + by };
    if x.format & (HDF_SORTUP | HDF_SORTDOWN) != 0 && inner.width() > 10 {
        sort_mark(hdc, inner.r - 5, (inner.t + inner.b) / 2, x.format & HDF_SORTUP != 0);
        inner.r -= 12;
    }
    let list = get!(b, images);
    let size = ctl::image_size(list);
    if x.format & HDF_IMAGE != 0 && size.0 > 0 && inner.width() >= size.0 {
        let y = inner.t + (inner.height() - size.1) / 2;
        if x.format & HDF_BITMAP_ON_RIGHT != 0 {
            ctl::draw_image(list, x.image, hdc, inner.r - size.0, y);
            inner.r -= size.0 + 4;
        } else {
            ctl::draw_image(list, x.image, hdc, inner.l, y);
            inner.l += size.0 + 4;
        }
    }
    if inner.is_empty() || x.format & HDF_STRING == 0 {
        return;
    }
    let align = match x.format & HDF_JUSTIFYMASK {
        1 => DT_RIGHT,
        2 => DT_CENTER,
        _ => 0,
    };
    let t = Text::stored(x.text);
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align;
    ctl::text(hdc, inner, t.at, t.n, flags, im::GetSysColor(COLOR_BTNTEXT));
}

/// The small triangle of HDF_SORTUP and HDF_SORTDOWN.
fn sort_mark(hdc: u64, cx: i32, cy: i32, up: bool) {
    for i in 0..4 {
        let (w, y) = (i, if up { cy - 2 + i } else { cy + 1 - i });
        ctl::fill(hdc, Rect { l: cx - w, t: y, r: cx + w + 1, b: y + 1 }, COLOR_BTNSHADOW);
    }
}

// ------------------------------------------------------------ messages

pub(crate) fn register() -> bool {
    let p: extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64 = proc;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

/// HDM_LAYOUT: where the header goes in a rectangle, and what is left.
fn layout(h: u64, p: u64) {
    let p = GuestPtr::<HdLayout>::new(p).read();
    let (rect, pos) = (nt_types::wide(p.rect), nt_types::wide(p.pos));
    let mut r = ctl::read_rect(rect);
    let cy = if ctl::style(h) & HDS_HIDDEN != 0 { 0 } else { height(h) };
    GuestPtr::<WindowPos>::new(pos).write(WindowPos {
        hwnd: nt_types::narrow(h),
        x: r.l,
        y: r.t,
        cx: r.width(),
        cy,
        // SWP_NOZORDER | SWP_NOACTIVATE.
        flags: 0x14,
        ..WindowPos::default()
    });
    r.t += cy;
    ctl::write_rect(rect, r);
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if m == WM_NCCREATE {
        let made = ctl::create_block(h, lp, (size_of::<Block>() / 8) as u64);
        return if made { im::DefWindowProcW(h, m, wp, lp) } else { 0 };
    }
    let Some(b) = block(h) else { return im::DefWindowProcW(h, m, wp, lp) };
    let i = wp as u32 as i32;
    match m {
        WM_DESTROY => {
            let all = items(b);
            (0..all.len()).for_each(|i| ctl::free_text(field!(all.at(i), Item.text).read()));
            all.clear();
            0
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            press(h, b, ctl::point(lp));
            0
        }
        WM_LBUTTONDBLCLK => {
            let pt = ctl::point(lp);
            if let Some((i, divider)) = hit(h, pt.0, pt.1) {
                notify(h, if divider { HDN_DIVIDERDBLCLICK } else { HDN_ITEMDBLCLICK }, i, None);
            }
            0
        }
        WM_MOUSEMOVE => {
            drag(h, b, ctl::point(lp));
            0
        }
        WM_LBUTTONUP => {
            release(h, b);
            0
        }
        WM_RBUTTONUP => {
            ctl::notify_code(h, NM_RCLICK);
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CAPTURECHANGED => {
            set!(b, tracking, 0);
            ctl::redraw(h);
            0
        }
        // The cursor over a divider: IDC_SIZEWE.
        0x20 if lp as u16 == 1 => {
            let (x, y) = ctl::cursor_in(h);
            if hit(h, x, y).is_some_and(|(_, divider)| divider) && ctl::style(h) & HDS_NOSIZING == 0 {
                im::SetCursor(im::LoadCursorW(0, 32644));
                return 1;
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        HDM_GETITEMCOUNT => items(b).len() as u64,
        HDM_INSERTITEMA | HDM_INSERTITEMW => insert(h, b, i, lp, m == HDM_INSERTITEMA) as i64 as u64,
        HDM_DELETEITEM => u64::from(delete(h, b, i)),
        HDM_GETITEMA | HDM_GETITEMW => u64::from(read(b, i, lp, m == HDM_GETITEMA)),
        HDM_SETITEMA | HDM_SETITEMW => {
            if i < 0 || i as usize >= items(b).len() {
                return 0;
            }
            // What is told is the program's own structure.
            let mut nm = NmHeaderW { item: i, data: nt_types::narrow(lp), ..NmHeaderW::default() };
            let ansi = usize::from(common(b.addr(), cc::ansi) != 0);
            let mut tell = |code: Code| ctl::notify(h, GuestPtr::of(&mut nm).addr(), [code.0, code.1][ansi]);
            if tell(HDN_ITEMCHANGING) as u32 != 0 || block(h).is_none() || i as usize >= items(b).len() {
                return 0;
            }
            assign(b, i as usize, GuestPtr::new(lp), m == HDM_SETITEMA);
            ctl::redraw(h);
            tell(HDN_ITEMCHANGED);
            1
        }
        HDM_LAYOUT => {
            layout(h, lp);
            1
        }
        HDM_HITTEST => {
            let p = GuestPtr::<HdHitTestInfo>::new(lp);
            let pt = field!(p, HdHitTestInfo.pt).read();
            // HHT_NOWHERE 1, ONHEADER 2, ONDIVIDER 4, ONDIVOPEN 8, ABOVE
            // 0x100, BELOW 0x200, TORIGHT 0x400, TOLEFT 0x800.
            let c = ctl::client(h);
            let outside = [(pt.y < c.t, 0x100), (pt.y >= c.b, 0x200), (pt.x >= c.r, 0x400), (pt.x < c.l, 0x800)]
                .into_iter()
                .fold(0, |a, (out, bit)| if out { a | bit } else { a });
            let (at, flags) = match hit(h, pt.x, pt.y) {
                _ if outside != 0 => (-1, outside),
                Some((i, false)) => (i, 2),
                Some((i, true)) if item(h, i).is_some_and(|x| x.width == 0) => (i, 8),
                Some((i, true)) => (i, 4),
                None => (-1, 1),
            };
            field!(p, HdHitTestInfo.flags).write(flags);
            field!(p, HdHitTestInfo.item).write(at);
            at as i64 as u64
        }
        HDM_GETITEMRECT => {
            if lp == 0 || i < 0 || i as usize >= items(b).len() {
                return 0;
            }
            let (l, r) = span(h, i);
            ctl::write_rect(lp, Rect { l, r, ..ctl::client(h) });
            1
        }
        HDM_SETIMAGELIST => {
            let old = get!(b, images);
            set!(b, images, lp);
            ctl::redraw(h);
            old
        }
        HDM_GETIMAGELIST => get!(b, images),
        HDM_ORDERTOINDEX => at_order(h, i).unwrap_or(i) as i64 as u64,
        HDM_GETORDERARRAY | HDM_SETORDERARRAY => {
            let n = items(b).len();
            if lp == 0 || wp as usize != n {
                return 0;
            }
            let list = GuestPtr::<i32>::new(lp);
            for k in 0..n {
                if m == HDM_GETORDERARRAY {
                    list.add(k).write(at_order(h, k as i32).unwrap_or(k as i32));
                } else if let Ok(i) = usize::try_from(list.add(k).read())
                    && i < n
                {
                    reorder(b, i, k as i32);
                }
            }
            if m == HDM_SETORDERARRAY {
                ctl::redraw(h);
            }
            1
        }
        _ => ctl::default(h, m, wp, lp),
    }
}
