//! `SysTabControl32` (D440): tabs with text, images and data, the
//! selection and its notifications, the TCS_* layouts, owner-drawn tabs,
//! tooltips and the classic look.
//!
//! A single line too long for the control scrolls with two arrows drawn
//! by the control itself (Windows uses an up-down child window, which
//! minwine does not have); WM_HSCROLL with SB_THUMBPOSITION moves the
//! first tab shown as it does on Windows.

use controls::tabs::{self as tl, Metrics};
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;
use nt_types::abi::{self, CreateStructW, DrawItemStruct, NmTcKeyDown, TcHitTestInfo, TcItemW};

use crate::ctl::*;
use crate::imagelist;
use crate::imports as im;

/// "SysTabControl32".
pub(crate) const CLASS: &[u16] = &[83, 121, 115, 84, 97, 98, 67, 111, 110, 116, 114, 111, 108, 51, 50, 0];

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

/// The most bytes TCM_SETITEMEXTRA takes.
const MAX_EXTRA: u64 = 200;

nt_types::abi_struct! {
    #[layout(size = 192, no_padding)]
    /// The tab control's block: [`ControlCommon`], then the control's own
    /// fields in 8-byte slots. A program can reach it through the window's
    /// extra bytes, so its size stays (D688 rule 3).
    #[repr(C)]
    pub(crate) struct TabCtl {
        common: ControlCommon = 0,
        /// The tabs ([`Tab`], each with its program data after it).
        tabs: ItemSlots = 32,
        /// TCM_SETITEMEXTRA (0: the default, an LPARAM's size).
        extra: Slot<usize> = 56,
        sel: Slot<Option<usize>> = 64,
        focus: Slot<Option<usize>> = 72,
        images: Slot<HImageList> = 80,
        tip: Slot<Tip> = 88,
        /// The tooltip is the control's own (TCS_TOOLTIPS): destroyed with it.
        own_tip: Slot<bool> = 96,
        /// TCM_SETPADDING (0: the default) and TCM_SETITEMSIZE, two halves.
        padding: Slot<u32> = 104,
        item_size: Slot<u32> = 112,
        /// TCM_SETMINTABWIDTH (negative: the default).
        min_w: Slot<i32> = 120,
        first_shown: Slot<usize> = 128,
        rows: Slot<u32> = 136,
        /// A single line is too long and has its arrows.
        scroll: Slot<bool> = 144,
        ex_style: Slot<u32> = 152,
        /// The hot tab (TCS_HOTTRACK).
        hot: Slot<Option<usize>> = 160,
        tab_h: Slot<i32> = 168,
        /// The tools the tooltip has (one a tab).
        tools: Slot<usize> = 176,
        /// The left button went down in the control (NM_CLICK on its release).
        down: Slot<bool> = 184,
    }
}

nt_types::abi_struct! {
    #[layout(size = 32, no_padding)]
    /// A tab: an item of the tabs' items block, which is comctl32's own. The
    /// program's data (TCM_SETITEMEXTRA's size, by default the lParam's)
    /// follows each tab, its bytes copied raw ([`Items::tail`]).
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Tab {
        /// The label.
        text: Slot<ItemText> = 0,
        /// The image list index (-1: none), as TCITEM's `iImage`.
        image: i32 = 8,
        /// TCIS_*.
        state: u32 = 12,
        rect: abi::Rect = 16,
    }
}

impl Tab {
    fn rect(&self) -> Rect {
        from_abi(self.rect)
    }

    fn is(&self, state: u32) -> bool {
        self.state & state != 0
    }
}

/// Two 16-bit numbers in one.
fn halves(v: u32) -> (i32, i32) {
    ((v & 0xFFFF) as i32, (v >> 16) as i32)
}

impl Ctl<TabCtl> {
    /// The tabs, each with its program data.
    fn tabs(self) -> Items<Tab> {
        Items::with_tail(field!(self.block, TabCtl.tabs), self.extra())
    }

    fn extra(self) -> usize {
        match get!(self, TabCtl.extra) {
            0 => size_of::<Ptr>(),
            n => n,
        }
    }

    fn sel(self) -> Option<usize> {
        get!(self, TabCtl.sel).filter(|&s| s < self.tabs().len())
    }

    /// The selection and the focus, whose indexes move with the tabs.
    fn marks(self) -> [GuestPtr<Slot<Option<usize>>>; 2] {
        [field!(self.block, TabCtl.sel), field!(self.block, TabCtl.focus)]
    }

    fn mark(self, i: Option<usize>) {
        self.marks().into_iter().for_each(|m| m.set(i));
    }

    fn padding(self) -> (i32, i32) {
        match get!(self, TabCtl.padding) {
            0 => tl::PADDING,
            v => halves(v),
        }
    }

    fn icon_size(self) -> (i32, i32) {
        get!(self, TabCtl.images).image_size()
    }

    fn min_width(self) -> i32 {
        match get!(self, TabCtl.min_w) {
            ..0 => tl::MIN_WIDTH,
            w => w,
        }
    }

    fn metrics(self) -> Metrics {
        let c = self.client();
        Metrics {
            width: c.width(),
            height: c.height(),
            style: self.style(),
            tab_height: get!(self, TabCtl.tab_h),
            fixed_width: halves(get!(self, TabCtl.item_size)).0,
            min_width: self.min_width(),
            first: get!(self, TabCtl.first_shown),
            arrow: im::GetSystemMetrics(21).max(16),
        }
    }

    /// The image of `tab`, if one is drawn.
    fn image(self, tab: &Tab) -> Option<i32> {
        (tab.image >= 0 && !get!(self, TabCtl.images).is_null()).then_some(tab.image)
    }

    /// Tab `i`'s natural width (its label, its image and the padding).
    fn natural(self, i: usize) -> i32 {
        let Some(tab) = self.tabs().get(i) else { return 0 };
        let (w, _) = self.extent(self.font(), tab.text.get().chars());
        let icon = self.image(&tab).map_or(0, |_| self.icon_size().0);
        tl::natural_width(w, icon, self.padding().0)
    }

    /// Lay the tabs out again: each tab's width from its label and image,
    /// the rows, and the tooltip's tools.
    fn relayout(self) -> Alive {
        let (_, fixed_h) = halves(get!(self, TabCtl.item_size));
        let tab_h = if fixed_h > 0 {
            fixed_h
        } else {
            tl::tab_height(self.font_height(self.font()), self.icon_size().1, self.padding().1)
        };
        set!(self, TabCtl.tab_h, tab_h);
        let tabs = self.tabs();
        let n = tabs.len();
        let mut put = |i, r| field!(tabs.at(i), Tab.rect).set(to_abi(r));
        let placed = tl::layout(&self.metrics(), n, self.sel(), &|i| self.natural(i), &mut put);
        set!(self, TabCtl.rows, placed.rows);
        set!(self, TabCtl.scroll, placed.scroll);
        set!(self, TabCtl.first_shown, placed.first);
        // The tooltip's tools: one a tab, its id the tab's index.
        let tip = get!(self, TabCtl.tip);
        if tip.is_none() {
            return Ok(());
        }
        let had = field!(self.block, TabCtl.tools).swap(n);
        for i in 0..n {
            let Some(tab) = self.tabs().get(i) else { break };
            if i < had {
                tip.move_tool(self.window, i as u64, tab.rect());
            } else {
                tip.add_tool(self.window, i as u64, tab.rect());
            }
            self.alive()?;
        }
        for i in n..had {
            tip.remove_tool(self.window, i as u64);
        }
        self.alive()
    }

    fn changed(self) -> Alive {
        self.relayout()?;
        self.redraw();
        Ok(())
    }

    /// Select tab `i`, without a notification.
    fn select(self, i: usize) -> Alive {
        self.mark(Some(i));
        self.reveal(i)?;
        self.changed()
    }

    /// Select tab `i` as the user does: TCN_SELCHANGING (TRUE keeps the old
    /// tab), the new selection, TCN_SELCHANGE (Learn, TCN_SELCHANGING).
    fn user_select(self, i: usize) -> Alive {
        if self.sel() == Some(i) || !self.notify_code(TCN_SELCHANGING)?.is_zero() {
            return Ok(());
        }
        self.select(i)?;
        self.notify_code(TCN_SELCHANGE)?;
        Ok(())
    }

    /// A scrolled line shows tab `i`.
    fn reveal(self, i: usize) -> Alive {
        if !get!(self, TabCtl.scroll) {
            return Ok(());
        }
        let first = get!(self, TabCtl.first_shown);
        if i < first {
            set!(self, TabCtl.first_shown, i);
            return Ok(());
        }
        self.relayout()?;
        let m = self.metrics();
        let limit = m.width - 2 * m.arrow;
        for f in first..i {
            if self.tabs().get(i).is_none_or(|t| t.rect().r <= limit) {
                break;
            }
            set!(self, TabCtl.first_shown, f + 1);
            self.relayout()?;
        }
        Ok(())
    }

    /// Tab `i` as the TCITEM `item` says, the fields its mask names.
    fn set_tab(self, i: usize, item: GuestPtr<TcItemW>, ansi: bool) {
        let at = self.tabs().at(i);
        let mask = field!(item, TcItemW.mask).read();
        if mask & TCIF_TEXT != 0 {
            let text = GuestPtr::new(nt_types::wide(field!(item, TcItemW.text).read()));
            field!(at, Tab.text).swap(ItemText::copy(text, ansi)).free();
        }
        if mask & TCIF_IMAGE != 0 {
            field!(at, Tab.image).set(field!(item, TcItemW.image).read());
        }
        if mask & TCIF_PARAM != 0 {
            // TCM_SETITEMEXTRA's bytes from lParam's offset on.
            let data = field!(item, TcItemW.lparam);
            ptr::copy(self.tabs().tail(i).addr(), data.addr(), self.extra() as u64);
        }
        if mask & TCIF_STATE != 0 {
            let which = field!(item, TcItemW.state_mask).read();
            let new = field!(item, TcItemW.state).read();
            let state = field!(at, Tab.state);
            state.set((state.get() & !which) | (new & which));
        }
    }

    /// The fields of `item` that its mask names, from tab `i`: field stores
    /// (D688 rule 10).
    fn get_tab(self, i: usize, item: GuestPtr<TcItemW>, ansi: bool) {
        let tab = self.tabs().at(i).read();
        let mask = field!(item, TcItemW.mask).read();
        if mask & TCIF_TEXT != 0 {
            let at = GuestPtr::new(nt_types::wide(field!(item, TcItemW.text).read()));
            tab.text.get().put(Buffer { at, max: field!(item, TcItemW.cch_text_max).read(), ansi });
        }
        if mask & TCIF_IMAGE != 0 {
            field!(item, TcItemW.image).write(tab.image);
        }
        if mask & TCIF_PARAM != 0 {
            let data = field!(item, TcItemW.lparam);
            ptr::copy(data.addr(), self.tabs().tail(i).addr(), self.extra() as u64);
        }
        if mask & TCIF_STATE != 0 {
            field!(item, TcItemW.state).write(tab.state & field!(item, TcItemW.state_mask).read());
        }
    }

    /// TCM_INSERTITEM: the new tab's index.
    fn insert(self, i: usize, item: GuestPtr<TcItemW>, ansi: bool) -> Alive<Option<usize>> {
        let tabs = self.tabs();
        let i = i.min(tabs.len());
        let Some(at) = tabs.insert(i) else { return Ok(None) };
        field!(at, Tab.image).set(-1);
        self.set_tab(i, item, ansi);
        if tabs.len() == 1 {
            // The first tab of an empty control is selected.
            self.mark(Some(0));
        } else {
            for mark in self.marks() {
                mark.set(mark.get().map(|m| if m >= i { m + 1 } else { m }));
            }
        }
        self.changed()?;
        Ok(Some(i))
    }

    fn delete(self, i: usize) -> Alive<bool> {
        let tabs = self.tabs();
        let Some(tab) = tabs.get(i) else { return Ok(false) };
        tabs.remove(i);
        tab.text.get().free();
        for mark in self.marks() {
            mark.set(mark.get().filter(|&m| m != i).map(|m| if m > i { m - 1 } else { m }));
        }
        let first = get!(self, TabCtl.first_shown);
        set!(self, TabCtl.first_shown, first.min(tabs.len().saturating_sub(1)));
        set!(self, TabCtl.hot, None);
        self.changed()?;
        Ok(true)
    }

    /// Every tab gone, with its label.
    fn free_all(self) {
        let tabs = self.tabs();
        tabs.places().for_each(|at| field!(at, Tab.text).get().free());
        tabs.clear();
    }

    fn delete_all(self) -> Alive {
        self.free_all();
        self.mark(None);
        set!(self, TabCtl.first_shown, 0);
        set!(self, TabCtl.hot, None);
        self.changed()
    }

    // -------------------------------------------------------- drawing

    /// Owner-drawn tab `i`: WM_DRAWITEM to the parent with ODT_TAB, the
    /// selection state and the tab's data (Learn, "Owner-Drawn Tabs"). Every
    /// hole is zero.
    fn draw_owner(self, dc: HDc, i: usize, r: Rect, selected: bool, focus: bool) -> Alive {
        let mut dis = DrawItemStruct {
            // ODT_TAB.
            ctl_type: 101,
            ctl_id: self.id(),
            item_id: i as u32,
            // ODA_DRAWENTIRE.
            item_action: 1,
            item_state: u32::from(selected) | if focus { 0x10 } else { 0 },
            hwnd_item: self.window.raw(),
            hdc: dc.raw(),
            rc_item: to_abi(r),
            // The data's first pointer-sized value.
            item_data: self.tabs().tail(i).cast().read(),
            ..DrawItemStruct::default()
        };
        let lp = LParam::at(GuestPtr::of(&mut dis));
        self.forward(Message::new(WM_DRAWITEM, WParam::number(self.id().into()), lp))?;
        self.alive()
    }

    /// The face of a tab at `r`, then its edge: whole for a button, else on
    /// the three sides away from the panel.
    fn draw_frame(self, dc: HDc, i: usize, tab: &Tab, r: Rect, selected: bool) {
        dc.fill(r, if tab.is(TCIS_HIGHLIGHTED) { COLOR_HIGHLIGHT } else { COLOR_BTNFACE });
        if !self.has(tl::TCS_BUTTONS) {
            let sides = match (self.has(tl::TCS_VERTICAL), self.has(tl::TCS_BOTTOM)) {
                (false, false) => BF_LEFT | BF_TOP | BF_RIGHT,
                (false, true) => BF_LEFT | BF_BOTTOM | BF_RIGHT,
                (true, false) => BF_LEFT | BF_TOP | BF_BOTTOM,
                (true, true) => BF_RIGHT | BF_TOP | BF_BOTTOM,
            };
            dc.edge(r, EDGE_RAISED, sides | BF_SOFT);
            return;
        }
        let flat = self.has(tl::TCS_FLATBUTTONS);
        let hot = get!(self, TabCtl.hot) == Some(i) && self.has(tl::TCS_HOTTRACK);
        if selected || tab.is(TCIS_BUTTONPRESSED) {
            dc.edge(r, EDGE_SUNKEN, BF_RECT);
        } else if !flat || hot {
            dc.edge(r, if flat { BDR_RAISEDOUTER } else { EDGE_RAISED }, BF_RECT);
        }
    }

    /// One tab's frame and contents.
    fn draw_tab(self, dc: HDc, i: usize, focused: bool) -> Alive {
        let Some(tab) = self.tabs().get(i) else { return Ok(()) };
        let selected = self.sel() == Some(i);
        let r = if selected { tl::selected_rect(self.style(), tab.rect()) } else { tab.rect() };
        self.draw_frame(dc, i, &tab, r, selected);
        // The inside of the edge.
        let below = if self.has(tl::TCS_BUTTONS) { 2 } else { 0 };
        let inner = Rect { l: r.l + 2, t: r.t + 2, r: r.r - 2, b: r.b - below };
        let focus = focused && get!(self, TabCtl.focus) == Some(i) && !self.has(tl::TCS_FOCUSNEVER);
        if self.has(tl::TCS_OWNERDRAWFIXED) {
            return self.draw_owner(dc, i, inner, selected, focus);
        }
        let (pad_x, _) = self.padding();
        let mut text_r = Rect { l: inner.l + pad_x - 2, r: inner.r - pad_x + 2, ..inner };
        if let Some(img) = self.image(&tab) {
            let (cx, cy) = self.icon_size();
            let y = inner.t + (inner.height() - cy) / 2;
            get!(self, TabCtl.images).draw_styled(img, dc, text_r.l, y, 0);
            text_r.l += cx + tl::ICON_GAP;
        }
        let left = self.has(tl::TCS_FORCELABELLEFT | tl::TCS_FORCEICONLEFT);
        let format = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | if left { 0 } else { DT_CENTER };
        let label = tab.text.get().chars();
        if self.has(WS_DISABLED) {
            dc.text_disabled(text_r, label, format);
        } else {
            let color = if tab.is(TCIS_HIGHLIGHTED) { COLOR_HIGHLIGHTTEXT } else { COLOR_BTNTEXT };
            dc.text(text_r, label, format, sys_color(color));
        }
        if focus {
            dc.focus_rect(Rect { l: inner.l + 1, t: inner.t + 1, r: inner.r - 1, b: inner.b - 1 });
        }
        Ok(())
    }

    fn paint(self, dc: HDc) -> Alive {
        let m = self.metrics();
        let _font = dc.select(self.font());
        if !self.has(tl::TCS_BUTTONS) {
            dc.edge(tl::panel(&m, get!(self, TabCtl.rows)), EDGE_RAISED, BF_RECT | BF_SOFT);
        }
        let focused = self.has_focus();
        let n = self.tabs().len();
        // The selected tab last, over its neighbours.
        let sel = self.sel();
        for i in (0..n).filter(|&i| Some(i) != sel).chain(sel) {
            self.draw_tab(dc, i, focused)?;
        }
        if get!(self, TabCtl.scroll) {
            let (left, right) = tl::arrows(&m);
            let first = get!(self, TabCtl.first_shown);
            let more = tl::more_right(&m, n, first, &|i| self.natural(i));
            dc.fill(Rect { l: left.l, t: left.t, r: right.r, b: left.b }, COLOR_BTNFACE);
            // DFC_SCROLL: DFCS_SCROLLLEFT, DFCS_SCROLLRIGHT, DFCS_INACTIVE.
            dc.frame_control(left, 3, 2 | if first == 0 { 0x100 } else { 0 });
            dc.frame_control(right, 3, 3 | if more { 0 } else { 0x100 });
        }
        Ok(())
    }

    // -------------------------------------------------------- input

    fn hit(self, (x, y): (i32, i32)) -> Option<usize> {
        if get!(self, TabCtl.scroll) {
            let (left, right) = tl::arrows(&self.metrics());
            if tl::contains(Rect { l: left.l, r: right.r, ..left }, x, y) {
                return None;
            }
        }
        let tabs = self.tabs();
        tl::hit(tabs.len(), self.sel(), self.style(), &|i| tabs.at(i).read().rect(), x, y)
    }

    /// A press on a scroll arrow moves the first tab shown.
    fn arrow_press(self, (x, y): (i32, i32)) -> Alive<bool> {
        if !get!(self, TabCtl.scroll) {
            return Ok(false);
        }
        let m = self.metrics();
        let (left, right) = tl::arrows(&m);
        let first = get!(self, TabCtl.first_shown);
        if tl::contains(left, x, y) {
            if first > 0 {
                set!(self, TabCtl.first_shown, first - 1);
                self.changed()?;
            }
            return Ok(true);
        }
        if tl::contains(right, x, y) {
            // On while tabs are cut at the right.
            if tl::more_right(&m, self.tabs().len(), first, &|i| self.natural(i)) {
                set!(self, TabCtl.first_shown, first + 1);
            }
            self.changed()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn press(self, at: (i32, i32)) -> Alive {
        if self.arrow_press(at)? {
            return Ok(());
        }
        if self.has(tl::TCS_FOCUSONBUTTONDOWN) && !self.has(tl::TCS_FOCUSNEVER) {
            self.focus();
            self.alive()?;
        }
        set!(self, TabCtl.down, true);
        match self.hit(at) {
            Some(i) => self.user_select(i),
            None => Ok(()),
        }
    }

    fn set_hot(self, hot: Option<usize>) -> bool {
        let new = field!(self.block, TabCtl.hot).swap(hot) != hot;
        if new {
            self.redraw();
        }
        new
    }

    fn key(self, wp: WParam, lp: LParam) -> Alive {
        // NMTCKEYDOWN, packed: wVKey at 24, flags (lParam's high word) at 26,
        // as Windows writes them (D710, run ctl-defects r1). Field stores into
        // 32 zeroed bytes (D688 rules 3 and 10): NMHDR's 24, then 24 to 30; 30
        // and 31 are not written and stay zero, as the run reads them.
        let mut nm = [0u8; 32];
        let p: GuestPtr<NmTcKeyDown> = GuestPtr::of(&mut nm).cast();
        field!(p, NmTcKeyDown.vkey).write(wp.low());
        field!(p, NmTcKeyDown.flags).write(lp.high().into());
        self.notify_at(p.cast(), TCN_KEYDOWN)?;
        let Some(last) = self.tabs().len().checked_sub(1) else { return Ok(()) };
        let focus = get!(self, TabCtl.focus);
        let to = match wp.wide() {
            0x25 | 0x26 => focus.unwrap_or(0).saturating_sub(1),
            0x27 | 0x28 => focus.map_or(0, |f| f + 1).min(last),
            0x24 => 0,
            0x23 => last,
            _ => return Ok(()),
        };
        if focus != Some(to) || self.sel().is_none() { self.user_select(to) } else { Ok(()) }
    }

    /// TCM_HITTEST: the tab there, and the flags in `info`.
    fn hit_test(self, info: GuestPtr<TcHitTestInfo>) -> Option<usize> {
        let pt = field!(info, TcHitTestInfo.pt).read();
        let i = self.hit((pt.x, pt.y));
        // A field store: the flags alone.
        let flags = field!(info, TcHitTestInfo.flags);
        let Some(i) = i else {
            flags.write(tl::TCHT_NOWHERE);
            return None;
        };
        let tab = self.tabs().at(i).read();
        let icon = self.image(&tab).map_or(0, |_| self.icon_size().0);
        flags.write(match tl::hit_flags(tab.rect(), icon, self.padding().0, pt.x, pt.y) {
            tl::TCHT_NOWHERE => tl::TCHT_ONITEMLABEL,
            f => f,
        });
        Some(i)
    }

    /// TCM_REMOVEIMAGE: the image list's image `gone` out, the ones after it
    /// moved.
    fn remove_image(self, gone: i32) -> Alive {
        let images = get!(self, TabCtl.images);
        if !images.is_null() {
            imagelist::ImageList_Remove(images, gone);
        }
        for at in self.tabs().places() {
            let img = field!(at, Tab.image);
            match img.get() {
                v if v == gone => img.set(-1),
                v if v > gone => img.set(v - 1),
                _ => {}
            }
        }
        self.changed()
    }
}

/// An index answered, -1 for none.
fn index(i: Option<usize>) -> LResult {
    LResult::signed(i.map_or(-1, |i| i as i32))
}

impl Control for TabCtl {
    const CLASS: &'static [u16] = CLASS;
    // CS_DBLCLKS, the class style Windows' has.
    const STYLE: u32 = 0x8;

    fn begin(c: Ctl<TabCtl>, _made: GuestPtr<CreateStructW>) {
        c.mark(None);
        set!(c, TabCtl.hot, None);
        set!(c, TabCtl.min_w, -1);
    }

    fn message(c: Ctl<TabCtl>, m: Message) -> Alive<LResult> {
        get!(c, TabCtl.tip).relay(c.window, m);
        c.alive()?;
        let Message { wp, lp, .. } = m;
        // The tab that wParam names, where it names one.
        let i = wp.wide() as usize;
        let named = i < c.tabs().len();
        Ok(match m.id {
            WM_CREATE => {
                if c.has(tl::TCS_TOOLTIPS) {
                    set!(c, TabCtl.tip, Tip::make(c.window));
                    set!(c, TabCtl.own_tip, true);
                }
                c.relayout()?;
                LResult::ZERO
            }
            WM_DESTROY => {
                let tip = field!(c.block, TabCtl.tip).swap(Tip::NONE);
                if get!(c, TabCtl.own_tip) && !tip.is_none() {
                    tip.destroy();
                    c.alive()?;
                }
                c.free_all();
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            WM_ERASEBKGND => {
                HDc::from_wide(wp.wide()).fill(c.client(), COLOR_BTNFACE);
                LResult::TRUE
            }
            WM_SIZE | WM_STYLECHANGED => {
                c.changed()?;
                LResult::ZERO
            }
            WM_SETFONT => {
                c.set_font(HFont::from_wide(wp.wide()));
                c.relayout()?;
                if lp.low() != 0 {
                    c.redraw();
                }
                LResult::ZERO
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                c.redraw();
                LResult::ZERO
            }
            // DLGC_WANTARROWS.
            WM_GETDLGCODE => LResult::signed(1),
            WM_KEYDOWN => {
                c.key(wp, lp)?;
                LResult::ZERO
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                c.press(lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONUP => {
                if field!(c.block, TabCtl.down).swap(false) {
                    c.notify_code(NM_CLICK)?;
                }
                LResult::ZERO
            }
            WM_RBUTTONUP => {
                c.notify_code(NM_RCLICK)?;
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                if c.has(tl::TCS_HOTTRACK) && c.set_hot(c.hit(lp.point())) {
                    c.track_leave();
                }
                LResult::ZERO
            }
            WM_MOUSELEAVE => {
                c.set_hot(None);
                LResult::ZERO
            }
            WM_HSCROLL => {
                // SB_THUMBPOSITION: the tab to start the line with.
                if wp.low() == 4 && get!(c, TabCtl.scroll) {
                    let last = c.tabs().len().saturating_sub(1);
                    set!(c, TabCtl.first_shown, usize::from(wp.high()).min(last));
                    c.changed()?;
                }
                LResult::ZERO
            }
            WM_NOTIFY => return c.forward(m),
            TCM_GETIMAGELIST => LResult::number(get!(c, TabCtl.images).wide()),
            TCM_SETIMAGELIST => {
                let old = field!(c.block, TabCtl.images).swap(HImageList::from_wide(lp.wide()));
                c.changed()?;
                LResult::number(old.wide())
            }
            TCM_GETITEMCOUNT => LResult::number(c.tabs().len() as u64),
            TCM_GETITEMA | TCM_GETITEMW if named && !lp.is_zero() => {
                c.get_tab(i, lp.ptr(), m.id == TCM_GETITEMA);
                LResult::TRUE
            }
            TCM_SETITEMA | TCM_SETITEMW if named && !lp.is_zero() => {
                c.set_tab(i, lp.ptr(), m.id == TCM_SETITEMA);
                c.changed()?;
                LResult::TRUE
            }
            TCM_INSERTITEMA | TCM_INSERTITEMW => match usize::try_from(wp.int()) {
                Ok(i) if !lp.is_zero() => index(c.insert(i, lp.ptr(), m.id == TCM_INSERTITEMA)?),
                _ => index(None),
            },
            TCM_DELETEITEM => c.delete(i)?.into(),
            TCM_DELETEALLITEMS => {
                c.delete_all()?;
                LResult::TRUE
            }
            TCM_GETITEMRECT if named => {
                if !lp.is_zero() {
                    lp.ptr().write(field!(c.tabs().at(i), Tab.rect).read());
                }
                LResult::TRUE
            }
            TCM_GETCURSEL => index(c.sel()),
            TCM_SETCURSEL => {
                // No notification (Learn, TCM_SETCURSEL).
                let Some(i) = usize::try_from(wp.int()).ok().filter(|&i| i < c.tabs().len()) else {
                    return Ok(index(None));
                };
                let old = c.sel();
                c.select(i)?;
                index(old)
            }
            TCM_HITTEST if lp.is_zero() => index(None),
            TCM_HITTEST => index(c.hit_test(lp.ptr())),
            // Only while the control has no tabs (Learn).
            TCM_SETITEMEXTRA if c.tabs().is_empty() && wp.wide() <= MAX_EXTRA => {
                set!(c, TabCtl.extra, i);
                LResult::TRUE
            }
            TCM_ADJUSTRECT => {
                if !lp.is_zero() {
                    let r = from_abi(lp.ptr().read());
                    let r = tl::adjust(&c.metrics(), get!(c, TabCtl.rows), r, !wp.is_zero());
                    lp.ptr().write(to_abi(r));
                }
                LResult::ZERO
            }
            TCM_SETITEMSIZE => {
                // The tabs' old size (the first tab's, or the size set).
                let old = match c.tabs().get(0) {
                    None => LResult::from(get!(c, TabCtl.item_size)),
                    Some(tab) => LResult::pair(tab.rect().width(), tab.rect().height()),
                };
                set!(c, TabCtl.item_size, lp.uint());
                c.changed()?;
                old
            }
            TCM_REMOVEIMAGE => {
                c.remove_image(wp.int())?;
                LResult::ZERO
            }
            TCM_SETPADDING => {
                set!(c, TabCtl.padding, lp.uint());
                c.changed()?;
                LResult::ZERO
            }
            TCM_GETROWCOUNT => LResult::from(get!(c, TabCtl.rows).max(1)),
            TCM_GETTOOLTIPS => LResult::window(get!(c, TabCtl.tip).hwnd()),
            TCM_SETTOOLTIPS => {
                set!(c, TabCtl.tip, Tip::new(wp.to_window()));
                set!(c, TabCtl.own_tip, false);
                set!(c, TabCtl.tools, 0);
                c.relayout()?;
                LResult::ZERO
            }
            TCM_GETCURFOCUS => index(get!(c, TabCtl.focus).filter(|&f| f < c.tabs().len())),
            TCM_SETCURFOCUS => {
                match usize::try_from(wp.int()) {
                    Ok(i) if i >= c.tabs().len() => {}
                    // A button control's focus is apart from its selection.
                    Ok(i) if c.has(tl::TCS_BUTTONS) => {
                        set!(c, TabCtl.focus, Some(i));
                        c.redraw();
                    }
                    Ok(i) => c.user_select(i)?,
                    Err(_) => {}
                }
                LResult::ZERO
            }
            TCM_SETMINTABWIDTH => {
                let old = c.min_width();
                set!(c, TabCtl.min_w, lp.int());
                c.changed()?;
                LResult::signed(old)
            }
            TCM_DESELECTALL => {
                let keep = get!(c, TabCtl.focus).filter(|_| !wp.is_zero());
                for (i, at) in c.tabs().places().enumerate() {
                    if keep != Some(i) {
                        let state = field!(at, Tab.state);
                        state.set(state.get() & !TCIS_BUTTONPRESSED);
                    }
                }
                c.redraw();
                LResult::ZERO
            }
            TCM_HIGHLIGHTITEM if named => {
                let state = field!(c.tabs().at(i), Tab.state);
                let others = state.get() & !TCIS_HIGHLIGHTED;
                state.set(others | if lp.low() != 0 { TCIS_HIGHLIGHTED } else { 0 });
                c.redraw();
                LResult::TRUE
            }
            // No such tab, or nowhere to put the answer.
            TCM_GETITEMA | TCM_GETITEMW | TCM_SETITEMA | TCM_SETITEMW | TCM_GETITEMRECT | TCM_SETITEMEXTRA
            | TCM_HIGHLIGHTITEM => LResult::ZERO,
            TCM_SETEXTENDEDSTYLE => {
                let old = get!(c, TabCtl.ex_style);
                let mask = if wp.is_zero() { u32::MAX } else { wp.uint() };
                set!(c, TabCtl.ex_style, (old & !mask) | (lp.uint() & mask));
                LResult::from(old)
            }
            TCM_GETEXTENDEDSTYLE => LResult::from(get!(c, TabCtl.ex_style)),
            CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => LResult::TRUE,
            WM_NCDESTROY | WM_GETFONT | WM_NOTIFYFORMAT | CCM_GETVERSION | CCM_SETWINDOWTHEME => c.default(m),
            _ => c.default_proc(m),
        })
    }
}
