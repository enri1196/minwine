//! `SysHeader32` (D1142): the items, their order, the dividers and the
//! notifications. The list view reads its columns here too.
//!
//! Dragging an item to another place (HDS_DRAGDROP) and the filter bar are
//! not here yet.

use crate::ctl::*;
use crate::imports as im;
use controls::listview as rules;
use controls::theme::Rect;
use guest_common::field;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{self, DrawItemStruct, HdHitTestInfo, HdItemW, HdLayout, NmCustomDraw, NmHeaderW, WindowPos};

/// "SysHeader32".
#[rustfmt::skip]
pub(crate) const CLASS: &[u16] = &[83, 121, 115, 72, 101, 97, 100, 101, 114, 51, 50, 0];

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

/// What the mouse does: nothing, an item is pressed, a divider dragged.
const TRACKING_NONE: u32 = 0;
const TRACKING_ITEM: u32 = 1;
const TRACKING_DIVIDER: u32 = 2;

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// A header item. `order` is its place among the shown ones.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        text: Slot<ItemText> = 0,
        lparam: Slot<LParam> = 8,
        bitmap: Slot<HBitmap> = 16,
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
    pub(crate) struct Header {
        common: ControlCommon = 0,
        items: ItemSlots = 32,
        images: Slot<HImageList> = 56,
        /// One of `TRACKING_*`.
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

impl Ctl<Header> {
    fn items(self) -> Items<Item> {
        Items::new(field!(self.block, Header.items))
    }

    // -------------------------------------------------------- what the list view asks

    pub(crate) fn count(self) -> i32 {
        self.items().len() as i32
    }

    pub(crate) fn item(self, i: i32) -> Option<Item> {
        self.items().get(usize::try_from(i).ok()?)
    }

    /// The item shown at place `k`.
    pub(crate) fn at_order(self, k: i32) -> Option<i32> {
        (0..self.count()).find(|&i| self.item(i).is_some_and(|x| x.order == k))
    }

    /// The items as they are shown: their index and width.
    pub(crate) fn shown(self) -> impl Iterator<Item = (i32, i32)> {
        (0..self.count()).map_while(move |k| self.at_order(k).and_then(|i| Some((i, self.item(i)?.width))))
    }

    /// Item `i`'s left and right.
    pub(crate) fn span(self, i: i32) -> (i32, i32) {
        let mut l = 0;
        for (j, w) in self.shown() {
            if i == j {
                return (l, l + w);
            }
            l += w;
        }
        (l, l)
    }

    pub(crate) fn total(self) -> i32 {
        self.shown().fold(0, |a, (_, w)| a.saturating_add(w))
    }

    /// Item `i`'s text.
    pub(crate) fn item_text(self, i: i32) -> Text {
        Text::stored(self.item(i).map_or(ItemText::NONE, |x| x.text.get()))
    }

    /// The header's height for its font.
    pub(crate) fn height(self) -> i32 {
        self.font_height(self.font()) + 6
    }

    // -------------------------------------------------------- changes

    /// Set what `mask` names from a program's HDITEM.
    fn assign(self, i: usize, p: GuestPtr<HdItemW>, ansi: bool) {
        let mask = field!(p, HdItemW.mask).read();
        let at = self.items().at(i);
        if mask & HDI_WIDTH != 0 {
            field!(at, Item.width).write(field!(p, HdItemW.cxy).read().max(0));
        }
        if mask & HDI_TEXT != 0 {
            let text = field!(at, Item.text);
            text.get().free();
            text.set(ItemText::copy(GuestPtr::new(nt_types::wide(field!(p, HdItemW.text).read())), ansi));
            if mask & HDI_FORMAT == 0 {
                let f = field!(at, Item.format);
                f.write(f.read() | HDF_STRING);
            }
        }
        if mask & HDI_FORMAT != 0 {
            field!(at, Item.format).write(field!(p, HdItemW.fmt).read());
        }
        if mask & HDI_LPARAM != 0 {
            field!(at, Item.lparam).set(LParam::new(field!(p, HdItemW.lparam).read()));
        }
        if mask & HDI_BITMAP != 0 {
            field!(at, Item.bitmap).set(HBitmap::new(field!(p, HdItemW.bitmap).read()));
        }
        if mask & HDI_IMAGE != 0 {
            field!(at, Item.image).write(field!(p, HdItemW.image).read());
        }
        if mask & HDI_ORDER != 0 {
            self.reorder(i, field!(p, HdItemW.order).read());
        }
    }

    /// Move item `i` to place `to`; the ones between make room.
    fn reorder(self, i: usize, to: i32) {
        let to = to.clamp(0, self.count() - 1);
        let from = field!(self.items().at(i), Item.order).read();
        for at in self.items().places() {
            let o = field!(at, Item.order);
            let v = o.read();
            if from < v && v <= to {
                o.write(v - 1);
            } else if to <= v && v < from {
                o.write(v + 1);
            }
        }
        field!(self.items().at(i), Item.order).write(to);
    }

    /// Insert the program's `p` at `at`; its index.
    fn insert(self, at: i32, p: GuestPtr<HdItemW>, ansi: bool) -> Option<i32> {
        let all = self.items();
        let n = all.len();
        let at = usize::try_from(at).ok()?.min(n);
        let new = all.insert(at)?;
        field!(new, Item.order).write(n as i32);
        // Without HDI_ORDER an item shows before the one it pushed away.
        let place = (at < n).then(|| field!(all.at(at + 1), Item.order).read());
        if let Some(k) = place {
            self.reorder(at, k);
        }
        self.assign(at, p, ansi);
        self.redraw();
        Some(at as i32)
    }

    fn delete(self, i: i32) -> bool {
        let Some(old) = self.item(i) else { return false };
        let i = i as usize;
        self.reorder(i, i32::MAX);
        old.text.get().free();
        self.items().remove(i);
        self.redraw();
        true
    }

    /// Fill in what the mask of the program's `p` names.
    fn tell(self, i: i32, p: GuestPtr<HdItemW>, ansi: bool) -> bool {
        let Some(x) = self.item(i) else { return false };
        let mask = field!(p, HdItemW.mask).read();
        if mask & HDI_WIDTH != 0 {
            field!(p, HdItemW.cxy).write(x.width);
        }
        if mask & HDI_TEXT != 0 {
            let at = GuestPtr::new(nt_types::wide(field!(p, HdItemW.text).read()));
            x.text.get().put(Buffer { at, max: field!(p, HdItemW.cch_text_max).read(), ansi });
        }
        if mask & HDI_FORMAT != 0 {
            field!(p, HdItemW.fmt).write(x.format);
        }
        if mask & HDI_LPARAM != 0 {
            field!(p, HdItemW.lparam).write(x.lparam.get().raw());
        }
        if mask & HDI_BITMAP != 0 {
            field!(p, HdItemW.bitmap).write(x.bitmap.get().raw());
        }
        if mask & HDI_IMAGE != 0 {
            field!(p, HdItemW.image).write(x.image);
        }
        if mask & HDI_ORDER != 0 {
            field!(p, HdItemW.order).write(x.order);
        }
        true
    }

    // -------------------------------------------------------- notifications and the mouse

    /// NMHEADER about item `i`, with its new width as HDITEM when there is one.
    fn notify_item(self, code: Code, i: i32, width: Option<i32>) -> Alive<LResult> {
        let mut data = HdItemW { mask: HDI_WIDTH, cxy: width.unwrap_or(0), ..HdItemW::default() };
        let data = if width.is_some() { GuestPtr::of(&mut data) } else { GuestPtr::null() };
        self.notify(&mut NmHeaderW { item: i, button: 0, data: data.arg(), ..NmHeaderW::default() }, self.code(code))
    }

    /// A new width, told before and after.
    fn resize(self, i: i32, width: i32) -> Alive {
        if self.notify_item(HDN_ITEMCHANGING, i, Some(width))?.is_true() {
            return Ok(());
        }
        if let Some(at) = self.items().find(i as usize) {
            field!(at, Item.width).write(width);
            self.redraw();
            self.notify_item(HDN_ITEMCHANGED, i, Some(width))?;
        }
        Ok(())
    }

    fn hit(self, (x, y): (i32, i32)) -> Option<(i32, bool)> {
        let c = self.client();
        (y >= c.t && y < c.b).then(|| rules::header_hit(self.shown(), x)).flatten()
    }

    fn press(self, pt: (i32, i32)) -> Alive {
        let Some((i, divider)) = self.hit(pt) else { return Ok(()) };
        let (l, r) = self.span(i);
        if divider {
            if self.has(HDS_NOSIZING) || self.notify_item(HDN_BEGINTRACK, i, Some(r - l))?.is_true() {
                return Ok(());
            }
            set!(self, Header.grab, pt.0 - r);
            set!(self, Header.was, r - l);
        } else if !self.has(HDS_BUTTONS) {
            return Ok(());
        }
        set!(self, Header.tracking, if divider { TRACKING_DIVIDER } else { TRACKING_ITEM });
        set!(self, Header.item, i);
        set!(self, Header.down, 1);
        self.capture();
        self.redraw();
        Ok(())
    }

    fn drag(self, pt: (i32, i32)) -> Alive {
        let i = get!(self, Header.item);
        match get!(self, Header.tracking) {
            TRACKING_ITEM => {
                let down = u32::from(self.hit(pt).is_some_and(|(j, _)| i == j));
                if down != get!(self, Header.down) {
                    set!(self, Header.down, down);
                    self.redraw();
                }
            }
            TRACKING_DIVIDER => {
                let (l, r) = self.span(i);
                let width = (pt.0 - get!(self, Header.grab) - l).max(0);
                if width != r - l {
                    self.resize(i, width)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn release(self) -> Alive {
        let (tracking, i, down) = (get!(self, Header.tracking), get!(self, Header.item), get!(self, Header.down));
        if tracking == TRACKING_NONE {
            return Ok(());
        }
        set!(self, Header.tracking, TRACKING_NONE);
        im::ReleaseCapture();
        self.redraw();
        match tracking {
            TRACKING_ITEM if down != 0 => {
                self.notify_item(HDN_ITEMCLICK, i, None)?;
            }
            TRACKING_DIVIDER => {
                let (l, r) = self.span(i);
                self.notify_item(HDN_ENDTRACK, i, Some(r - l))?;
            }
            _ => {}
        }
        Ok(())
    }

    // -------------------------------------------------------- drawing

    fn paint(self, dc: HDc) -> Alive {
        let c = self.client();
        dc.fill(c, COLOR_BTNFACE);
        let mut nm = NmCustomDraw::default();
        let first = self.custom_draw(&mut nm, CDDS_PREPAINT, dc, c, Drawn::ALL)?;
        if first & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        {
            let _font = dc.select(self.font());
            let mut l = 0;
            for k in 0..self.count() {
                let Some((i, x)) = self.at_order(k).and_then(|i| Some((i, self.item(i)?))) else { break };
                let r = Rect { l, r: l + x.width, ..c };
                l = r.r;
                if r.is_empty() || r.l >= c.r {
                    continue;
                }
                let pressed = get!(self, Header.tracking) == TRACKING_ITEM
                    && get!(self, Header.item) == i
                    && get!(self, Header.down) != 0;
                let state = if pressed { CDIS_SELECTED } else { 0 };
                let drawn = Drawn { item: u64::from(i as u32), state, data: x.lparam.get() };
                let answer = if first & CDRF_NOTIFYITEMDRAW != 0 {
                    self.custom_draw(&mut nm, CDDS_ITEM | CDDS_PREPAINT, dc, r, drawn)?
                } else {
                    0
                };
                if answer & CDRF_SKIPDEFAULT == 0 {
                    self.draw_item(dc, i, r, pressed)?;
                }
                if answer & CDRF_NOTIFYPOSTPAINT != 0 {
                    self.custom_draw(&mut nm, CDDS_ITEM | CDDS_POSTPAINT, dc, r, drawn)?;
                }
            }
            let rest = Rect { l, ..c };
            if !rest.is_empty() {
                dc.edge(rest, EDGE_RAISED, BF_TOP | BF_BOTTOM | BF_LEFT | BF_SOFT);
            }
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            self.custom_draw(&mut nm, CDDS_POSTPAINT, dc, c, Drawn::ALL)?;
        }
        Ok(())
    }

    fn draw_item(self, dc: HDc, i: i32, r: Rect, pressed: bool) -> Alive {
        let Some(x) = self.item(i) else { return Ok(()) };
        if x.format & HDF_OWNERDRAW != 0 {
            let id = self.id();
            let mut dis = DrawItemStruct {
                // ODT_HEADER, ODA_DRAWENTIRE, ODS_SELECTED.
                ctl_type: 100,
                ctl_id: id,
                item_id: i as u32,
                item_action: 1,
                item_state: u32::from(pressed),
                hwnd_item: self.window.raw(),
                hdc: dc.raw(),
                rc_item: to_abi(r),
                item_data: x.lparam.get().raw(),
                ..DrawItemStruct::default()
            };
            self.parent().send(WM_DRAWITEM, WParam::number(id.into()), LParam::at(GuestPtr::of(&mut dis)));
            return self.alive();
        }
        if pressed {
            dc.frame(r, COLOR_BTNSHADOW);
        } else {
            dc.edge(r, EDGE_RAISED, BF_RECT | BF_SOFT);
        }
        let by = i32::from(pressed);
        let mut inner = Rect { l: r.l + 6 + by, t: r.t + by, r: r.r - 6 + by, b: r.b + by };
        if x.format & (HDF_SORTUP | HDF_SORTDOWN) != 0 && inner.width() > 10 {
            sort_mark(dc, inner.r - 5, (inner.t + inner.b) / 2, x.format & HDF_SORTUP != 0);
            inner.r -= 12;
        }
        let list = get!(self, Header.images);
        let size = list.image_size();
        if x.format & HDF_IMAGE != 0 && size.0 > 0 && inner.width() >= size.0 {
            let y = inner.t + (inner.height() - size.1) / 2;
            if x.format & HDF_BITMAP_ON_RIGHT != 0 {
                list.draw(x.image, dc, inner.r - size.0, y);
                inner.r -= size.0 + 4;
            } else {
                list.draw(x.image, dc, inner.l, y);
                inner.l += size.0 + 4;
            }
        }
        if inner.is_empty() || x.format & HDF_STRING == 0 {
            return Ok(());
        }
        let align = match x.format & HDF_JUSTIFYMASK {
            1 => DT_RIGHT,
            2 => DT_CENTER,
            _ => 0,
        };
        let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align;
        dc.text(inner, x.text.get().chars(), flags, sys_color(COLOR_BTNTEXT));
        Ok(())
    }

    // -------------------------------------------------------- messages

    /// HDM_LAYOUT: where the header goes in a rectangle, and what is left.
    fn layout(self, p: GuestPtr<HdLayout>) {
        let p = p.read();
        let rect = GuestPtr::<abi::Rect>::new(nt_types::wide(p.rect));
        let mut r = from_abi(rect.read());
        let cy = if self.has(HDS_HIDDEN) { 0 } else { self.height() };
        GuestPtr::<WindowPos>::new(nt_types::wide(p.pos)).write(WindowPos {
            hwnd: self.window.raw(),
            x: r.l,
            y: r.t,
            cx: r.width(),
            cy,
            // SWP_NOZORDER | SWP_NOACTIVATE.
            flags: 0x14,
            ..WindowPos::default()
        });
        r.t += cy;
        rect.write(to_abi(r));
    }

    /// HDM_HITTEST: the item at a point, -1 for none, and where on it.
    fn hit_test(self, p: GuestPtr<HdHitTestInfo>) -> i32 {
        let pt = field!(p, HdHitTestInfo.pt).read();
        // HHT_NOWHERE 1, ONHEADER 2, ONDIVIDER 4, ONDIVOPEN 8, ABOVE
        // 0x100, BELOW 0x200, TORIGHT 0x400, TOLEFT 0x800.
        let c = self.client();
        let outside = [(pt.y < c.t, 0x100), (pt.y >= c.b, 0x200), (pt.x >= c.r, 0x400), (pt.x < c.l, 0x800)]
            .into_iter()
            .fold(0, |a, (out, bit)| if out { a | bit } else { a });
        let (at, flags) = match self.hit((pt.x, pt.y)) {
            _ if outside != 0 => (-1, outside),
            Some((i, false)) => (i, 2),
            Some((i, true)) if self.item(i).is_some_and(|x| x.width == 0) => (i, 8),
            Some((i, true)) => (i, 4),
            None => (-1, 1),
        };
        field!(p, HdHitTestInfo.flags).write(flags);
        field!(p, HdHitTestInfo.item).write(at);
        at
    }

    /// HDM_SETITEM, told before and after with the program's own structure.
    fn change(self, i: i32, p: GuestPtr<HdItemW>, ansi: bool) -> Alive<bool> {
        if self.item(i).is_none() {
            return Ok(false);
        }
        let mut nm = NmHeaderW { item: i, data: p.arg(), ..NmHeaderW::default() };
        if self.notify(&mut nm, self.code(HDN_ITEMCHANGING))?.is_true() || self.item(i).is_none() {
            return Ok(false);
        }
        self.assign(i as usize, p, ansi);
        self.redraw();
        self.notify(&mut nm, self.code(HDN_ITEMCHANGED))?;
        Ok(true)
    }

    /// HDM_GETORDERARRAY and HDM_SETORDERARRAY.
    fn order_array(self, set: bool, n: u64, list: GuestPtr<i32>) -> bool {
        let count = self.items().len();
        if list.is_null() || n as usize != count {
            return false;
        }
        for k in 0..count {
            let at = list.add(k);
            if !set {
                at.write(self.at_order(k as i32).unwrap_or(k as i32));
            } else if let Ok(i) = usize::try_from(at.read())
                && i < count
            {
                self.reorder(i, k as i32);
            }
        }
        if set {
            self.redraw();
        }
        true
    }
}

/// The small triangle of HDF_SORTUP and HDF_SORTDOWN.
fn sort_mark(dc: HDc, cx: i32, cy: i32, up: bool) {
    for i in 0..4 {
        let (w, y) = (i, if up { cy - 2 + i } else { cy + 1 - i });
        dc.fill(Rect { l: cx - w, t: y, r: cx + w + 1, b: y + 1 }, COLOR_BTNSHADOW);
    }
}

impl Control for Header {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x8;

    fn message(c: Ctl<Header>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        let i = wp.int();
        Ok(match m.id {
            WM_DESTROY => {
                c.items().places().for_each(|at| field!(at, Item.text).get().free());
                c.items().clear();
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            WM_ERASEBKGND => LResult::TRUE,
            WM_LBUTTONDOWN => {
                c.press(lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONDBLCLK => {
                if let Some((i, divider)) = c.hit(lp.point()) {
                    c.notify_item(if divider { HDN_DIVIDERDBLCLICK } else { HDN_ITEMDBLCLICK }, i, None)?;
                }
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                c.drag(lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONUP => {
                c.release()?;
                LResult::ZERO
            }
            WM_RBUTTONUP => {
                c.notify_code(NM_RCLICK)?;
                c.default_proc(m)
            }
            WM_CAPTURECHANGED => {
                set!(c, Header.tracking, TRACKING_NONE);
                c.redraw();
                LResult::ZERO
            }
            // The cursor over a divider.
            WM_SETCURSOR if lp.low() == HTCLIENT => {
                if c.hit(c.cursor()).is_some_and(|(_, divider)| divider) && !c.has(HDS_NOSIZING) {
                    HCursor::system(IDC_SIZEWE).set();
                    return Ok(LResult::TRUE);
                }
                c.default_proc(m)
            }
            HDM_GETITEMCOUNT => LResult::signed(c.count()),
            HDM_INSERTITEMA | HDM_INSERTITEMW => {
                LResult::signed(c.insert(i, lp.ptr(), m.id == HDM_INSERTITEMA).unwrap_or(-1))
            }
            HDM_DELETEITEM => c.delete(i).into(),
            HDM_GETITEMA | HDM_GETITEMW => c.tell(i, lp.ptr(), m.id == HDM_GETITEMA).into(),
            HDM_SETITEMA | HDM_SETITEMW => c.change(i, lp.ptr(), m.id == HDM_SETITEMA)?.into(),
            HDM_LAYOUT => {
                c.layout(lp.ptr());
                LResult::TRUE
            }
            HDM_HITTEST => LResult::signed(c.hit_test(lp.ptr())),
            HDM_GETITEMRECT => {
                if lp.is_zero() || c.item(i).is_none() {
                    return Ok(LResult::ZERO);
                }
                let (l, r) = c.span(i);
                lp.ptr().write(to_abi(Rect { l, r, ..c.client() }));
                LResult::TRUE
            }
            HDM_SETIMAGELIST => {
                let old = field!(c.block, Header.images).swap(HImageList::from_wide(lp.wide()));
                c.redraw();
                LResult::number(old.wide())
            }
            HDM_GETIMAGELIST => LResult::number(get!(c, Header.images).wide()),
            HDM_ORDERTOINDEX => LResult::signed(c.at_order(i).unwrap_or(i)),
            HDM_GETORDERARRAY | HDM_SETORDERARRAY => {
                c.order_array(m.id == HDM_SETORDERARRAY, wp.wide(), lp.ptr()).into()
            }
            _ => c.default(m),
        })
    }
}
