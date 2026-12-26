//! `SysListView32` (D1142): the items and columns, the selection and its
//! notifications, items the parent keeps (LVS_OWNERDATA), the four views,
//! scrolling, the keys, the mouse, check boxes, sorting, custom drawing and
//! the classic look. Where the items are and how the selection moves is
//! `controls::listview`'s; the columns are the header's items (`header.rs`).
//!
//! Label editing, groups, tiles, dragging a rectangle round items and
//! positions the program gives to icons are not here yet.

use controls::listview::{self as rules, Grid, LVS_ICON, LVS_LIST, LVS_REPORT, LVS_SMALLICON, Move, Select};
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestFn, GuestPtr, GuestSlice, start_of};
use nt_types::abi::{
    self, CreateStructW, DrawItemStruct, HdItemW, LvColumnW, LvFindInfoW, LvHitTestInfo, LvItemW, MeasureItemStruct,
    NmHdr, NmHeaderW, NmItemActivate, NmListView, NmLvCacheHint, NmLvCustomDraw, NmLvDispInfoW, NmLvFindItemW,
    NmLvKeyDown, Point,
};

use crate::ctl::*;
use crate::header::{self as head, Header};
use crate::imports::{self as im, HeapBlock};
use crate::window::{GWL_STYLE, callback};

/// "SysListView32".
#[rustfmt::skip]
const CLASS: &[u16] = &[83, 121, 115, 76, 105, 115, 116, 86, 105, 101, 119, 51, 50, 0];

const LVM_GETBKCOLOR: u32 = 0x1000;
const LVM_SETBKCOLOR: u32 = 0x1001;
const LVM_GETIMAGELIST: u32 = 0x1002;
const LVM_SETIMAGELIST: u32 = 0x1003;
const LVM_GETITEMCOUNT: u32 = 0x1004;
const LVM_GETITEMA: u32 = 0x1005;
const LVM_SETITEMA: u32 = 0x1006;
const LVM_INSERTITEMA: u32 = 0x1007;
const LVM_DELETEITEM: u32 = 0x1008;
const LVM_DELETEALLITEMS: u32 = 0x1009;
const LVM_GETCALLBACKMASK: u32 = 0x100A;
const LVM_SETCALLBACKMASK: u32 = 0x100B;
const LVM_GETNEXTITEM: u32 = 0x100C;
const LVM_FINDITEMA: u32 = 0x100D;
const LVM_GETITEMRECT: u32 = 0x100E;
const LVM_GETITEMPOSITION: u32 = 0x1010;
const LVM_GETSTRINGWIDTHA: u32 = 0x1011;
const LVM_HITTEST: u32 = 0x1012;
const LVM_ENSUREVISIBLE: u32 = 0x1013;
const LVM_SCROLL: u32 = 0x1014;
const LVM_REDRAWITEMS: u32 = 0x1015;
const LVM_ARRANGE: u32 = 0x1016;
const LVM_GETCOLUMNA: u32 = 0x1019;
const LVM_SETCOLUMNA: u32 = 0x101A;
const LVM_INSERTCOLUMNA: u32 = 0x101B;
const LVM_DELETECOLUMN: u32 = 0x101C;
const LVM_GETCOLUMNWIDTH: u32 = 0x101D;
const LVM_SETCOLUMNWIDTH: u32 = 0x101E;
const LVM_GETHEADER: u32 = 0x101F;
const LVM_GETVIEWRECT: u32 = 0x1022;
const LVM_GETTEXTCOLOR: u32 = 0x1023;
const LVM_SETTEXTCOLOR: u32 = 0x1024;
const LVM_GETTEXTBKCOLOR: u32 = 0x1025;
const LVM_SETTEXTBKCOLOR: u32 = 0x1026;
const LVM_GETTOPINDEX: u32 = 0x1027;
const LVM_GETCOUNTPERPAGE: u32 = 0x1028;
const LVM_GETORIGIN: u32 = 0x1029;
const LVM_UPDATE: u32 = 0x102A;
const LVM_SETITEMSTATE: u32 = 0x102B;
const LVM_GETITEMSTATE: u32 = 0x102C;
const LVM_GETITEMTEXTA: u32 = 0x102D;
const LVM_SETITEMTEXTA: u32 = 0x102E;
const LVM_SETITEMCOUNT: u32 = 0x102F;
const LVM_SORTITEMS: u32 = 0x1030;
const LVM_GETSELECTEDCOUNT: u32 = 0x1032;
const LVM_GETITEMSPACING: u32 = 0x1033;
const LVM_SETICONSPACING: u32 = 0x1035;
const LVM_SETEXTENDEDLISTVIEWSTYLE: u32 = 0x1036;
const LVM_GETEXTENDEDLISTVIEWSTYLE: u32 = 0x1037;
const LVM_GETSUBITEMRECT: u32 = 0x1038;
const LVM_SUBITEMHITTEST: u32 = 0x1039;
const LVM_SETCOLUMNORDERARRAY: u32 = 0x103A;
const LVM_GETCOLUMNORDERARRAY: u32 = 0x103B;
const LVM_GETSELECTIONMARK: u32 = 0x1042;
const LVM_SETSELECTIONMARK: u32 = 0x1043;
const LVM_GETITEMW: u32 = 0x104B;
const LVM_SETITEMW: u32 = 0x104C;
const LVM_INSERTITEMW: u32 = 0x104D;
const LVM_SETTOOLTIPS: u32 = 0x104A;
const LVM_GETTOOLTIPS: u32 = 0x104E;
const LVM_SORTITEMSEX: u32 = 0x1051;
const LVM_FINDITEMW: u32 = 0x1053;
const LVM_GETSTRINGWIDTHW: u32 = 0x1057;
const LVM_GETCOLUMNW: u32 = 0x105F;
const LVM_SETCOLUMNW: u32 = 0x1060;
const LVM_INSERTCOLUMNW: u32 = 0x1061;
const LVM_GETITEMTEXTW: u32 = 0x1073;
const LVM_SETITEMTEXTW: u32 = 0x1074;
const LVM_SETVIEW: u32 = 0x108E;
const LVM_GETVIEW: u32 = 0x108F;
const LVM_ISITEMVISIBLE: u32 = 0x10B6;

const LVN_ITEMCHANGING: i32 = -100;
const LVN_ITEMCHANGED: i32 = -101;
const LVN_INSERTITEM: i32 = -102;
const LVN_DELETEITEM: i32 = -103;
const LVN_DELETEALLITEMS: i32 = -104;
const LVN_COLUMNCLICK: i32 = -108;
const LVN_BEGINDRAG: i32 = -109;
const LVN_BEGINRDRAG: i32 = -111;
const LVN_ODCACHEHINT: i32 = -113;
const LVN_ITEMACTIVATE: i32 = -114;
const LVN_KEYDOWN: i32 = -155;
const LVN_GETDISPINFO: Code = (-177, -150);
const LVN_ODFINDITEM: Code = (-179, -152);

const LVIF_TEXT: u32 = 0x1;
const LVIF_IMAGE: u32 = 0x2;
const LVIF_PARAM: u32 = 0x4;
const LVIF_STATE: u32 = 0x8;
const LVIF_INDENT: u32 = 0x10;
const LVIF_GROUPID: u32 = 0x100;

const LVIS_FOCUSED: u32 = 0x1;
const LVIS_SELECTED: u32 = 0x2;
const LVIS_CUT: u32 = 0x4;
const LVIS_DROPHILITED: u32 = 0x8;
const LVIS_STATEIMAGEMASK: u32 = 0xF000;

const LVS_SINGLESEL: u32 = 0x4;
const LVS_SHOWSELALWAYS: u32 = 0x8;
const LVS_SORTASCENDING: u32 = 0x10;
const LVS_SORTDESCENDING: u32 = 0x20;
const LVS_SHAREIMAGELISTS: u32 = 0x40;
const LVS_NOLABELWRAP: u32 = 0x80;
const LVS_OWNERDRAWFIXED: u32 = 0x400;
const LVS_OWNERDATA: u32 = 0x1000;
const LVS_NOSCROLL: u32 = 0x2000;
const LVS_NOCOLUMNHEADER: u32 = 0x4000;
const LVS_NOSORTHEADER: u32 = 0x8000;

const LVS_EX_GRIDLINES: u32 = 0x1;
const LVS_EX_SUBITEMIMAGES: u32 = 0x2;
const LVS_EX_CHECKBOXES: u32 = 0x4;
const LVS_EX_FULLROWSELECT: u32 = 0x20;
const LVS_EX_ONECLICKACTIVATE: u32 = 0x40;

const LVCF_FMT: u32 = 0x1;
const LVCF_WIDTH: u32 = 0x2;
const LVCF_TEXT: u32 = 0x4;
const LVCF_SUBITEM: u32 = 0x8;
const LVCF_IMAGE: u32 = 0x10;
const LVCF_ORDER: u32 = 0x20;
const LVCFMT_JUSTIFYMASK: i32 = 0x3;

const LVHT_NOWHERE: u32 = 0x1;
const LVHT_ONITEMICON: u32 = 0x2;
const LVHT_ONITEMLABEL: u32 = 0x4;
const LVHT_ONITEMSTATEICON: u32 = 0x8;
const LVHT_ONITEM: u32 = LVHT_ONITEMICON | LVHT_ONITEMLABEL | LVHT_ONITEMSTATEICON;

const LVIR_BOUNDS: i32 = 0;
const LVIR_ICON: i32 = 1;
const LVIR_LABEL: i32 = 2;

/// I_IMAGECALLBACK and I_IMAGENONE.
const CALLBACK: i32 = -1;
const NO_IMAGE: i32 = -2;
const CLR_NONE: u32 = 0xFFFF_FFFF;
const CDDS_SUBITEM: u32 = 0x2_0000;
const HEADER_ID: i32 = 0;

/// LVM_GETNEXTITEM's flags besides the `LVIS_*` it looks for.
const LVNI_PREVIOUS: u32 = 0x20;
const LVNI_ABOVE: u32 = 0x100;
const LVNI_BELOW: u32 = 0x200;
const LVNI_TOLEFT: u32 = 0x400;
const LVNI_TORIGHT: u32 = 0x800;

const LVFI_PARAM: u32 = 0x1;
const LVFI_STRING: u32 = 0x2;
const LVFI_SUBSTRING: u32 = 0x4;
const LVFI_PARTIAL: u32 = 0x8;
const LVFI_WRAP: u32 = 0x20;

/// LVM_SETIMAGELIST's lists.
const LVSIL_NORMAL: u64 = 0;
const LVSIL_SMALL: u64 = 1;
const LVSIL_STATE: u64 = 2;

const WM_MEASUREITEM: u32 = 0x2C;
const WM_CHAR: u32 = 0x102;
/// ODT_LISTVIEW.
const ODT_LISTVIEW: u32 = 102;

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// An item. With LVS_OWNERDATA only its state is the list's.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        text: Slot<ItemText> = 0,
        /// `sub_count` [`Sub`]s in a heap block: columns 1 and on.
        subs: Slot<GuestPtr<Sub>> = 8,
        lparam: Slot<LParam> = 16,
        sub_count: u32 = 24,
        /// `LVIS_*`.
        state: u32 = 28,
        image: i32 = 32,
        indent: i32 = 36,
        group: i32 = 40,
        _pad: u32 = 44,
    }
}

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// An item's text and image in a further column.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Sub {
        text: Slot<ItemText> = 0,
        image: i32 = 8,
        _pad: u32 = 12,
    }
}

impl Item {
    fn subs(&self) -> GuestSlice<Sub> {
        GuestSlice::new(self.subs.get(), self.sub_count as usize)
    }

    /// The item is out of the list: its texts go.
    fn free(self) {
        self.text.get().free();
        self.subs().iter().for_each(|sub| sub.text.get().free());
        drop(HeapBlock::from_raw(self.subs.get().addr()));
    }
}

nt_types::abi_struct! {
    #[layout(size = 200, no_padding)]
    /// The list view's block, reached as the trackbar's is.
    #[repr(C)]
    pub(crate) struct ListView {
        common: ControlCommon = 0,
        items: ItemSlots = 32,
        header: Slot<Hwnd> = 56,
        /// LVSIL_NORMAL, LVSIL_SMALL and LVSIL_STATE.
        normal: Slot<HImageList> = 64,
        small: Slot<HImageList> = 72,
        states: Slot<HImageList> = 80,
        tip: Slot<Hwnd> = 88,
        /// The focused item and the one a range starts from, or -1.
        focus: i32 = 96,
        mark: i32 = 100,
        scroll_x: i32 = 104,
        scroll_y: i32 = 108,
        /// `LVS_ICON` to `LVS_LIST`.
        view: u32 = 112,
        ex_style: u32 = 116,
        text: u32 = 120,
        text_back: u32 = 124,
        back: u32 = 128,
        callbacks: u32 = 132,
        /// The width of the list and small icon views' items: the
        /// program's (LVM_SETCOLUMNWIDTH), or the widest text's (0: to be
        /// measured).
        column: i32 = 136,
        measured: i32 = 140,
        spacing_x: i32 = 144,
        spacing_y: i32 = 148,
        selected: i32 = 152,
        /// The [`MouseButton`] held, where it went down and on which item.
        button: u32 = 156,
        press_x: i32 = 160,
        press_y: i32 = 164,
        pressed: i32 = 168,
        /// 1 when the click on a selected item selects only it once the
        /// button is released.
        pending: u32 = 172,
        /// Height of a row an owner-drawn list asked for, or 0.
        row: i32 = 176,
        _pad: [u32; 5] = 180,
    }
}

/// Where the parts of an item, or of its text in one column, are.
#[derive(Clone, Copy, Default)]
struct Parts {
    bounds: Rect,
    state: Rect,
    icon: Rect,
    /// Where the text may be, and where it is.
    label: Rect,
    text: Rect,
}

/// What is at a point: the item (-1: none), its column and `LVHT_*`.
#[derive(Clone, Copy)]
struct Hit {
    item: i32,
    sub: i32,
    flags: u32,
}

impl Hit {
    fn none(flags: u32) -> Hit {
        Hit { item: -1, sub: 0, flags }
    }
}

/// How an item is drawn.
struct Look<'a> {
    g: &'a Grid,
    /// `LVIS_*`.
    state: u32,
    /// A selected item's colours.
    chosen: Option<Colours>,
    /// The selection covers the whole row (LVS_EX_FULLROWSELECT).
    full_row: bool,
}

/// An item's index is `i` in every method; -1 is none, as a program says it.
/// A send may have removed the item as well as ended the control:
/// [`valid`](Self::valid) says whether an item is there still.
impl Ctl<ListView> {
    fn items(self) -> Items<Item> {
        Items::new(field!(self.block, ListView.items))
    }

    fn count(self) -> i32 {
        self.items().len() as i32
    }

    fn valid(self, i: i32) -> bool {
        i >= 0 && i < self.count()
    }

    /// Item `i`, which is [`valid`](Self::valid).
    fn at(self, i: i32) -> GuestPtr<Item> {
        self.items().at(i as usize)
    }

    /// The state the list itself keeps for item `i`, `LVIS_*`.
    fn own_state(self, i: i32) -> u32 {
        field!(self.at(i), Item.state).get()
    }

    /// The place of item `i`'s part in column `sub`, once it has one.
    fn sub(self, i: i32, sub: i32) -> Option<GuestPtr<Sub>> {
        let item = self.at(i).read();
        (sub > 0 && sub as u32 <= item.sub_count).then(|| item.subs.get().add(sub as usize - 1))
    }

    fn ex(self, bit: u32) -> bool {
        get!(self, ListView.ex_style) & bit != 0
    }

    fn view(self) -> u32 {
        get!(self, ListView.view)
    }

    fn owner_data(self) -> bool {
        self.has(LVS_OWNERDATA)
    }

    fn redraw_item(self, i: i32) -> Alive {
        let r = self.grid()?.rect(i);
        let c = self.client();
        // In the report view a row reaches past its columns.
        self.redraw_rect(if self.view() == LVS_REPORT { Rect { l: c.l, r: c.r, ..r } } else { r });
        Ok(())
    }

    // -------------------------------------------------------- the columns

    fn header(self) -> Hwnd {
        get!(self, ListView.header)
    }

    /// The header, whose items are the columns.
    fn columns(self) -> Option<Ctl<Header>> {
        Ctl::of(self.header())
    }

    fn column_count(self) -> i32 {
        self.columns().map_or(0, |h| h.count())
    }

    fn column(self, i: i32) -> Option<head::Item> {
        self.columns()?.item(i)
    }

    /// The width of all the columns.
    fn columns_width(self) -> i32 {
        self.columns().map_or(0, |h| h.total())
    }

    /// Column `i`'s left and right.
    fn span(self, i: i32) -> (i32, i32) {
        self.columns().map_or((0, 0), |h| h.span(i))
    }

    /// Send the header HDM_INSERTITEM or HDM_SETITEM for column `i`.
    fn send_column(self, m: u32, i: i32, mut hd: HdItemW) -> LResult {
        self.header().send(m, WParam::number(i as i64 as u64), LParam::at(GuestPtr::of(&mut hd)))
    }

    // -------------------------------------------------------- notifications

    fn data(self, i: i32) -> LParam {
        if self.valid(i) { field!(self.at(i), Item.lparam).get() } else { LParam::ZERO }
    }

    /// NMLISTVIEW.
    fn tell(self, code: i32, item: i32, sub: i32, states: (u32, u32), (x, y): (i32, i32)) -> Alive<LResult> {
        let mut nm = NmListView {
            item,
            sub_item: sub,
            old_state: states.0,
            new_state: states.1,
            changed: if states.0 != states.1 { LVIF_STATE } else { 0 },
            action: Point { x, y },
            lparam: self.data(item).raw(),
            ..NmListView::default()
        };
        self.notify(&mut nm, code)
    }

    /// NMITEMACTIVATE: LVN_ITEMACTIVATE and the clicks.
    fn tell_click(self, code: i32, item: i32, sub: i32, (x, y): (i32, i32)) -> Alive {
        // LVKF_ALT, LVKF_CONTROL, LVKF_SHIFT.
        let keys = [(VK_MENU, 1), (VK_CONTROL, 2), (VK_SHIFT, 4)];
        let mut nm = NmItemActivate {
            item,
            sub_item: sub,
            action: Point { x, y },
            lparam: self.data(item).raw(),
            key_flags: keys.into_iter().filter(|&(k, _)| held(k)).fold(0, |all, (_, bit)| all | bit),
            ..NmItemActivate::default()
        };
        self.notify(&mut nm, code)?;
        Ok(())
    }

    /// LVN_GETDISPINFO for what the list leaves to the parent; the answer.
    fn ask_item(self, item: i32, sub: i32, mask: u32, buffer: GuestPtr<u16>) -> Alive<LvItemW> {
        let mut nm = NmLvDispInfoW {
            item: LvItemW {
                mask,
                item,
                sub_item: sub,
                state_mask: if mask & LVIF_STATE != 0 { get!(self, ListView.callbacks) } else { 0 },
                text: buffer.arg(),
                cch_text_max: if buffer.is_null() { 0 } else { CALLBACK_TEXT },
                lparam: self.data(item).raw(),
                ..LvItemW::default()
            },
            ..NmLvDispInfoW::default()
        };
        self.notify(&mut nm, self.code(LVN_GETDISPINFO))?;
        Ok(nm.item)
    }

    /// Item `i`'s text in column `sub`; none for an item that went.
    fn text(self, i: i32, sub: i32) -> Alive<Text> {
        if !self.valid(i) {
            return Ok(Text::stored(ItemText::NONE));
        }
        let own = if self.owner_data() {
            ItemText::CALLBACK
        } else if sub == 0 {
            field!(self.at(i), Item.text).get()
        } else {
            self.sub(i, sub).map_or(ItemText::NONE, |s| field!(s, Sub.text).get())
        };
        if !own.is_callback() {
            return Ok(Text::stored(own));
        }
        self.ask_text(|buffer, _| {
            let answer = self.ask_item(i, sub, LVIF_TEXT, buffer)?;
            Ok(GuestPtr::new(nt_types::wide(answer.text)))
        })
    }

    /// Its image there; none for an item that went.
    fn image(self, i: i32, sub: i32) -> Alive<i32> {
        if !self.valid(i) {
            return Ok(NO_IMAGE);
        }
        let own = if self.owner_data() {
            CALLBACK
        } else if sub == 0 {
            field!(self.at(i), Item.image).get()
        } else {
            self.sub(i, sub).map_or(NO_IMAGE, |s| field!(s, Sub.image).get())
        };
        Ok(if own == CALLBACK { self.ask_item(i, sub, LVIF_IMAGE, GuestPtr::null())?.image } else { own })
    }

    /// The item's state, with the bits LVM_SETCALLBACKMASK leaves to the
    /// parent.
    fn state(self, i: i32) -> Alive<u32> {
        let own = self.own_state(i);
        let asked = get!(self, ListView.callbacks);
        if asked == 0 {
            return Ok(own);
        }
        Ok(own & !asked | self.ask_item(i, 0, LVIF_STATE, GuestPtr::null())?.state & asked)
    }

    // -------------------------------------------------------- layout

    /// The image list the view draws from.
    fn images(self) -> HImageList {
        if self.view() == LVS_ICON { get!(self, ListView.normal) } else { get!(self, ListView.small) }
    }

    fn line_height(self) -> i32 {
        self.font_height(self.font())
    }

    fn shows_header(self) -> bool {
        self.view() == LVS_REPORT && !self.has(LVS_NOCOLUMNHEADER)
    }

    fn grid(self) -> Alive<Grid> {
        let mut area = self.client();
        let view = self.view();
        if self.shows_header() {
            area.t += self.columns().map_or(0, |h| h.height());
        }
        let image = self.images().image_size();
        let state = get!(self, ListView.states).image_size();
        let text = self.line_height();
        let row = (text + 4).max(image.1 + 1).max(state.1 + 1);
        let item = match view {
            LVS_REPORT => {
                let own = get!(self, ListView.row);
                (self.columns_width(), if own > 0 { own } else { row })
            }
            LVS_ICON => {
                let (x, y) = (get!(self, ListView.spacing_x), get!(self, ListView.spacing_y));
                // SM_CXICONSPACING, SM_CYICONSPACING.
                (
                    if x > 0 { x } else { im::GetSystemMetrics(38) },
                    if y > 0 { y } else { im::GetSystemMetrics(39).max(image.1 + 2 * text + 6) },
                )
            }
            _ => (self.item_width(image.0 + state.0)?, row),
        };
        Ok(Grid { view, area, item, count: self.count(), scroll: self.scrolling() })
    }

    /// How far the items are moved left and up.
    fn scrolling(self) -> (i32, i32) {
        (get!(self, ListView.scroll_x), get!(self, ListView.scroll_y))
    }

    fn set_scrolling(self, (x, y): (i32, i32)) {
        set!(self, ListView.scroll_x, x);
        set!(self, ListView.scroll_y, y);
    }

    /// The items whose texts say how wide a column is: of a list the parent
    /// keeps, the first ones.
    fn measured_count(self) -> i32 {
        if self.owner_data() { self.count().min(100) } else { self.count() }
    }

    /// The width of the list and small icon views' items: the widest text.
    fn item_width(self, images: i32) -> Alive<i32> {
        if get!(self, ListView.column) > 0 {
            return Ok(get!(self, ListView.column));
        }
        if get!(self, ListView.measured) == 0 && self.count() > 0 {
            let widest = self.widest(0, self.measured_count())?;
            set!(self, ListView.measured, widest + 10);
        }
        Ok(get!(self, ListView.measured).max(40) + images)
    }

    /// The widest text of a column in the first `n` items.
    fn widest(self, sub: i32, n: i32) -> Alive<i32> {
        let dc = self.dc();
        let _font = dc.select(self.font());
        let mut widest = 0;
        for i in 0..n {
            let text = self.text(i, sub)?;
            if text.len() > 0 {
                widest = widest.max(dc.text_size(text.chars()).0);
            }
        }
        Ok(widest)
    }

    /// The header in its place, the scrolling where the items reach, and
    /// the scroll bars with it.
    fn settle(self) -> Alive {
        for _ in 0..2 {
            let g = self.grid()?;
            let (x, y) = g.clamp(g.scroll);
            self.set_scrolling((x, y));
            if self.shows_header() {
                let r = Rect { l: -x, t: 0, r: g.item.0.max(g.area.width()), b: g.area.t };
                // SWP_NOZORDER | SWP_NOACTIVATE.
                self.header().place(Hwnd::NULL, r, 0x14);
                self.alive()?;
            }
            let before = self.client();
            if !self.has(LVS_NOSCROLL) {
                self.set_scroll_bars(&g, (x, y));
                self.alive()?;
            }
            if self.client() == before {
                break;
            }
        }
        Ok(())
    }

    fn set_scroll_bars(self, g: &Grid, (x, y): (i32, i32)) {
        let (all, whole) = (g.extent(), g.whole());
        match g.view {
            LVS_REPORT => {
                self.set_scroll(Bar::Vert, g.count, whole.1, y / g.item.1.max(1));
                self.set_scroll(Bar::Horz, all.0, g.area.width(), x);
            }
            LVS_LIST => {
                let columns = (g.count + whole.1 - 1) / whole.1;
                self.set_scroll(Bar::Vert, 0, 0, 0);
                self.set_scroll(Bar::Horz, columns, whole.0, x / g.item.0.max(1));
            }
            _ => {
                self.set_scroll(Bar::Vert, all.1, g.area.height(), y);
                self.set_scroll(Bar::Horz, 0, 0, 0);
            }
        }
    }

    fn settle_and_redraw(self) -> Alive {
        self.settle()?;
        self.redraw();
        Ok(())
    }

    fn scroll_to(self, to: (i32, i32)) -> Alive {
        let was = self.scrolling();
        self.set_scrolling(to);
        self.settle()?;
        if was != self.scrolling() {
            self.redraw();
        }
        Ok(())
    }

    fn scroll(self, bar: Bar, wp: WParam) -> Alive {
        let g = self.grid()?;
        let (x, y) = g.scroll;
        let (at, unit, page) = match (g.view, bar) {
            (LVS_REPORT, Bar::Vert) => (y, g.item.1, g.whole().1),
            (LVS_LIST, Bar::Horz) => (x, g.item.0, g.whole().0),
            (_, Bar::Vert) => (y, 1, g.area.height()),
            _ => (x, 1, g.area.width()),
        };
        // One arrow click on a bar counted in pixels.
        let line = if unit == 1 { 16 } else { 1 };
        let Some(to) = self.scrolled(bar, wp, at / unit.max(1), line, page) else { return Ok(()) };
        let to = to.saturating_mul(unit).max(0);
        self.scroll_to(if bar == Bar::Vert { (x, to) } else { (to, y) })
    }

    fn ensure_visible(self, i: i32, whole: bool) -> Alive {
        self.settle()?;
        if self.valid(i) {
            self.scroll_to(self.grid()?.show(i, whole))?;
        }
        Ok(())
    }

    /// Where the parts of item `i`, in column `sub`, are.
    fn parts(self, g: &Grid, i: i32, sub: i32, text: &Text) -> Parts {
        let bounds = g.rect(i);
        let image = self.images().image_size();
        let state = get!(self, ListView.states).image_size();
        let width = self.extent(self.font(), text.chars()).0;
        if g.view == LVS_ICON {
            let icon_w = image.0.max(1);
            let l = bounds.l + (bounds.width() - icon_w) / 2;
            let icon = Rect { l, t: bounds.t + 2, r: l + icon_w, b: bounds.t + 2 + image.1 };
            let label = Rect { l: bounds.l + 1, t: icon.b + 4, r: bounds.r - 1, b: bounds.b };
            let lines = if width <= label.width() || self.has(LVS_NOLABELWRAP) { 1 } else { 2 };
            let w = (width + 4).min(label.width());
            let x = label.l + (label.width() - w) / 2;
            let text = Rect { l: x, t: label.t, r: x + w, b: label.t + lines * self.line_height() };
            let state = Rect { l: icon.l - state.0, t: icon.b - state.1, r: icon.l, b: icon.b };
            return Parts { bounds, state, icon, label, text };
        }
        let mut cell = bounds;
        if g.view == LVS_REPORT {
            let (l, r) = self.span(sub);
            cell = Rect { l: bounds.l + l, r: bounds.l + r, ..bounds };
        }
        let first = sub == 0;
        let mut x = cell.l + if first { 2 + field!(self.at(i), Item.indent).get().max(0) * image.0 } else { 0 };
        let mut take = |w: i32| {
            let r = Rect { l: x.min(cell.r), r: (x + w).min(cell.r), ..cell };
            x += w;
            r
        };
        let state = take(if first { state.0 } else { 0 });
        let icon = take(if first || self.ex(LVS_EX_SUBITEMIMAGES) { image.0 } else { 0 });
        let label = Rect { l: x.min(cell.r), ..cell };
        let used = Rect { r: (x + width + 8).min(cell.r).max(label.l), ..label };
        Parts { bounds: if g.view == LVS_REPORT { cell } else { bounds }, state, icon, label, text: used }
    }

    /// What is at a point. `any` finds the columns after the first too.
    fn hit(self, (x, y): (i32, i32), any: bool) -> Alive<Hit> {
        let g = self.grid()?;
        let c = self.client();
        let outside = [(y < g.area.t, 0x8), (y >= c.b, 0x10), (x >= c.r, 0x20), (x < c.l, 0x40)];
        let outside = outside.into_iter().filter(|(out, _)| *out).fold(0, |all, (_, bit)| all | bit);
        if outside != 0 {
            return Ok(Hit::none(outside));
        }
        let nowhere = Ok(Hit::none(LVHT_NOWHERE));
        let Some(i) = g.at(x, y) else { return nowhere };
        let mut sub = 0;
        if g.view == LVS_REPORT {
            let x = x + g.scroll.0;
            let Some(columns) = self.columns() else { return nowhere };
            let column = columns.shown().map(|(j, _)| j).find(|&j| {
                let (l, r) = columns.span(j);
                x >= l && x < r
            });
            let Some(j) = column else { return nowhere };
            sub = j;
        }
        let text = self.text(i, sub)?;
        if !self.valid(i) {
            return nowhere;
        }
        let p = self.parts(&g, i, sub, &text);
        let within = |r: Rect| x >= r.l && x < r.r && y >= r.t && y < r.b;
        let full = any || self.ex(LVS_EX_FULLROWSELECT) || self.has(LVS_OWNERDRAWFIXED);
        let flags = if within(p.icon) {
            LVHT_ONITEMICON
        } else if within(p.state) && !p.state.is_empty() {
            LVHT_ONITEMSTATEICON
        } else if (sub == 0 && within(p.text)) || full && g.view == LVS_REPORT {
            LVHT_ONITEMLABEL
        } else {
            return nowhere;
        };
        Ok(Hit { item: i, sub, flags })
    }

    // -------------------------------------------------------- the selection

    /// Change the bits `mask` of item `i`'s state: LVN_ITEMCHANGING, which
    /// may refuse, and LVN_ITEMCHANGED. False when the parent took the item
    /// out meanwhile.
    fn change(self, i: i32, mask: u32, to: u32) -> Alive<bool> {
        let old = self.own_state(i);
        let new = old & !mask | to & mask;
        if new == old {
            return Ok(true);
        }
        if new & !old & LVIS_SELECTED != 0 && self.has(LVS_SINGLESEL) && !self.clear(i)? {
            return Ok(false);
        }
        if new & !old & LVIS_FOCUSED != 0 {
            let had = get!(self, ListView.focus);
            if had != i && self.valid(had) && !self.change(had, LVIS_FOCUSED, 0)? {
                return Ok(false);
            }
        }
        if !self.valid(i) {
            return Ok(true);
        }
        if !self.owner_data() && self.tell(LVN_ITEMCHANGING, i, 0, (old, new), (0, 0))?.is_true() {
            return Ok(true);
        }
        if !self.valid(i) {
            return Ok(false);
        }
        field!(self.at(i), Item.state).set(new);
        match (old & LVIS_SELECTED != 0, new & LVIS_SELECTED != 0) {
            (false, true) => set!(self, ListView.selected, get!(self, ListView.selected) + 1),
            (true, false) => set!(self, ListView.selected, get!(self, ListView.selected) - 1),
            _ => {}
        }
        if new & LVIS_FOCUSED != 0 {
            set!(self, ListView.focus, i);
        } else if old & LVIS_FOCUSED != 0 && get!(self, ListView.focus) == i {
            set!(self, ListView.focus, -1);
        }
        self.redraw_item(i)?;
        self.tell(LVN_ITEMCHANGED, i, 0, (old, new), (0, 0))?;
        Ok(true)
    }

    /// Every selected item but `keep` out of the selection.
    fn clear(self, keep: i32) -> Alive<bool> {
        let mut i = 0;
        while i < self.count() && get!(self, ListView.selected) > 0 {
            if i != keep && self.own_state(i) & LVIS_SELECTED != 0 && !self.change(i, LVIS_SELECTED, 0)? {
                return Ok(false);
            }
            i += 1;
        }
        Ok(true)
    }

    /// A click or a key that reached item `i`.
    fn select(self, i: i32, how: Select) -> Alive {
        const BOTH: u32 = LVIS_SELECTED | LVIS_FOCUSED;
        let mut mark = i;
        let done = match how {
            Select::Only => self.clear(i)? && self.valid(i) && self.change(i, BOTH, BOTH)?,
            Select::Toggle => {
                let to = !self.own_state(i) & LVIS_SELECTED;
                self.change(i, BOTH, to | LVIS_FOCUSED)?
            }
            Select::Keep => self.change(i, LVIS_FOCUSED, LVIS_FOCUSED)?,
            Select::Range => {
                mark = get!(self, ListView.mark).clamp(0, self.count() - 1);
                let range = mark.min(i)..=mark.max(i);
                let mut j = 0;
                while j < self.count() {
                    let to = if range.contains(&j) { LVIS_SELECTED } else { 0 };
                    if !self.change(j, LVIS_SELECTED, to)? {
                        return Ok(());
                    }
                    j += 1;
                }
                self.valid(i) && self.change(i, LVIS_FOCUSED, LVIS_FOCUSED)?
            }
        };
        if done && how != Select::Keep {
            set!(self, ListView.mark, mark);
        }
        Ok(())
    }

    fn toggle_check(self, i: i32) -> Alive {
        let checked = self.own_state(i) & LVIS_STATEIMAGEMASK == 2 << 12;
        self.change(i, LVIS_STATEIMAGEMASK, if checked { 1 << 12 } else { 2 << 12 })?;
        Ok(())
    }

    // -------------------------------------------------------- items

    /// The place of item `i`'s part in column `sub`, made with the ones
    /// before it if it has none; `None` without memory.
    fn make_sub(self, i: i32, sub: i32) -> Option<GuestPtr<Sub>> {
        let at = self.at(i);
        let have = field!(at, Item.sub_count).get();
        if sub as u32 > have {
            let want = (sub as u32).max(self.column_count() as u32 - 1);
            let size = size_of::<Sub>() as u64;
            let new = HeapBlock::new_zeroed(u64::from(want) * size)?;
            if let Some(old) = HeapBlock::from_raw(field!(at, Item.subs).get().addr()) {
                ptr::copy(new.addr(), old.addr(), u64::from(have) * size);
            }
            field!(at, Item.subs).set(GuestPtr::new(new.into_raw()));
            field!(at, Item.sub_count).set(want);
        }
        self.sub(i, sub)
    }

    /// Set what the mask names, but the state, from a program's LVITEM; false
    /// without memory.
    fn assign(self, i: i32, sub: i32, p: GuestPtr<LvItemW>, ansi: bool) -> bool {
        let mask = field!(p, LvItemW.mask).read();
        let has = |bit: u32| mask & bit != 0;
        let at = self.at(i);
        let (text, image) = if sub == 0 {
            (field!(at, Item.text), field!(at, Item.image))
        } else {
            let Some(s) = self.make_sub(i, sub) else { return false };
            (field!(s, Sub.text), field!(s, Sub.image))
        };
        if has(LVIF_TEXT) {
            text.swap(ItemText::given_or_marked(field!(p, LvItemW.text).read(), ansi)).free();
            set!(self, ListView.measured, 0);
        }
        if has(LVIF_IMAGE) {
            image.set(field!(p, LvItemW.image).read());
        }
        if sub != 0 {
            return true;
        }
        if has(LVIF_PARAM) {
            field!(at, Item.lparam).set(LParam::new(field!(p, LvItemW.lparam).read()));
        }
        if has(LVIF_INDENT) {
            field!(at, Item.indent).set(field!(p, LvItemW.indent).read());
        }
        if has(LVIF_GROUPID) {
            field!(at, Item.group).set(field!(p, LvItemW.group_id).read());
        }
        true
    }

    /// The focused item and the mark, which follow the items as they move.
    fn anchors(self) -> [GuestPtr<i32>; 2] {
        [field!(self.block, ListView.focus), field!(self.block, ListView.mark)]
    }

    /// LVM_INSERTITEM: the new item's index, or -1.
    fn insert(self, p: GuestPtr<LvItemW>, ansi: bool) -> Alive<i32> {
        if p.is_null() || self.owner_data() || field!(p, LvItemW.sub_item).read() != 0 {
            return Ok(-1);
        }
        let asked = field!(p, LvItemW.item).read();
        let mask = field!(p, LvItemW.mask).read();
        if asked < 0 {
            return Ok(-1);
        }
        // The item is made at the end, so that sorting can ask for its text.
        let last = self.count();
        let Some(new) = self.items().insert(last as usize) else { return Ok(-1) };
        field!(new, Item.image).set(if self.images().is_null() { 0 } else { NO_IMAGE });
        self.assign(last, 0, p, ansi);
        if self.ex(LVS_EX_CHECKBOXES) {
            field!(new, Item.state).set(1 << 12);
        }
        let sorted = self.has(LVS_SORTASCENDING | LVS_SORTDESCENDING) && mask & LVIF_TEXT != 0;
        let at = if sorted { self.sorted_place(last)? } else { asked.min(last) };
        if self.count() != last + 1 {
            return Ok(-1);
        }
        self.items().shift(last as usize, at as usize);
        for anchor in self.anchors() {
            if anchor.get() >= at {
                anchor.set(anchor.get() + 1);
            }
        }
        self.redraw();
        // It was inserted, whatever becomes of the list as its parent is told.
        let _ = self.inserted(at, p);
        Ok(at)
    }

    /// LVN_INSERTITEM, and the state that the program gave the new item.
    fn inserted(self, i: i32, p: GuestPtr<LvItemW>) -> Alive {
        self.tell(LVN_INSERTITEM, i, 0, (0, 0), (0, 0))?;
        if field!(p, LvItemW.mask).read() & LVIF_STATE != 0 && self.valid(i) {
            self.change(i, field!(p, LvItemW.state_mask).read(), field!(p, LvItemW.state).read())?;
        }
        Ok(())
    }

    /// Where the sorting styles put the last item, by its text.
    fn sorted_place(self, last: i32) -> Alive<i32> {
        let ascending = self.has(LVS_SORTASCENDING);
        let text = self.text(last, 0)?;
        let (mut lo, mut hi) = (0, last);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let order = im::lstrcmpiW(self.text(mid, 0)?.chars().ptr(), text.chars().ptr());
            if if ascending { order <= 0 } else { order >= 0 } { lo = mid + 1 } else { hi = mid }
        }
        Ok(lo)
    }

    fn delete(self, i: i32) -> Alive<bool> {
        if !self.valid(i) {
            return Ok(false);
        }
        self.tell(LVN_DELETEITEM, i, 0, (0, 0), (0, 0))?;
        if !self.valid(i) {
            return Ok(false);
        }
        if self.own_state(i) & LVIS_SELECTED != 0 {
            set!(self, ListView.selected, get!(self, ListView.selected) - 1);
        }
        self.at(i).read().free();
        self.items().remove(i as usize);
        set!(self, ListView.measured, 0);
        for anchor in self.anchors() {
            anchor.set(match anchor.get() {
                v if v > i => v - 1,
                v if v == i => -1,
                v => v,
            });
        }
        // The focus goes to the item that takes the place.
        if get!(self, ListView.focus) < 0 && self.count() > 0 {
            let to = i.min(self.count() - 1);
            set!(self, ListView.focus, to);
            field!(self.at(to), Item.state).set(self.own_state(to) | LVIS_FOCUSED);
        }
        self.redraw();
        Ok(true)
    }

    /// Every item out. LVN_DELETEALLITEMS' answer 1 stops the rest being
    /// told one by one (Learn).
    fn delete_all(self) -> Alive {
        let quiet = self.owner_data() || self.tell(LVN_DELETEALLITEMS, -1, 0, (0, 0), (0, 0))?.is_true();
        while self.count() > 0 {
            let last = self.count() - 1;
            if !quiet {
                self.tell(LVN_DELETEITEM, last, 0, (0, 0), (0, 0))?;
                if !self.valid(last) {
                    return Ok(());
                }
            }
            self.at(last).read().free();
            self.items().remove(last as usize);
        }
        self.items().clear();
        set!(self, ListView.focus, -1);
        set!(self, ListView.mark, -1);
        set!(self, ListView.selected, 0);
        set!(self, ListView.measured, 0);
        self.set_scrolling((0, 0));
        self.redraw();
        Ok(())
    }

    /// LVM_SETITEMCOUNT with LVS_OWNERDATA: so many items the parent keeps.
    fn set_count(self, n: i32) {
        let all = self.items();
        while self.count() > n.max(0) {
            let last = self.count() - 1;
            if self.own_state(last) & LVIS_SELECTED != 0 {
                set!(self, ListView.selected, get!(self, ListView.selected) - 1);
            }
            all.remove(last as usize);
        }
        while self.count() < n {
            if all.insert(usize::MAX).is_none() {
                break;
            }
        }
        for anchor in self.anchors() {
            if anchor.get() >= self.count() {
                anchor.set(-1);
            }
        }
        set!(self, ListView.measured, 0);
    }

    /// LVM_GETITEM.
    fn read_item(self, p: GuestPtr<LvItemW>, ansi: bool) -> Alive<bool> {
        if p.is_null() {
            return Ok(false);
        }
        let (i, sub) = (field!(p, LvItemW.item).read(), field!(p, LvItemW.sub_item).read());
        if !self.valid(i) || sub < 0 {
            return Ok(false);
        }
        let mask = field!(p, LvItemW.mask).read();
        let asks = |bit: u32| mask & bit != 0;
        if asks(LVIF_TEXT) {
            let text = self.text(i, sub)?;
            text_buffer(p, ansi).put(text.chars());
        }
        if asks(LVIF_IMAGE) {
            field!(p, LvItemW.image).write(self.image(i, sub)?);
        }
        if !self.valid(i) {
            return Ok(false);
        }
        let item = self.at(i).read();
        if asks(LVIF_PARAM) {
            field!(p, LvItemW.lparam).write(item.lparam.get().raw());
        }
        if asks(LVIF_INDENT) {
            field!(p, LvItemW.indent).write(item.indent);
        }
        if asks(LVIF_GROUPID) {
            field!(p, LvItemW.group_id).write(item.group);
        }
        if asks(LVIF_STATE) {
            let bits = field!(p, LvItemW.state_mask).read();
            field!(p, LvItemW.state).write(if sub == 0 { self.state(i)? & bits } else { 0 });
        }
        Ok(true)
    }

    /// LVM_SETITEM.
    fn write_item(self, p: GuestPtr<LvItemW>, ansi: bool) -> Alive<bool> {
        if p.is_null() || self.owner_data() {
            return Ok(false);
        }
        let (i, sub) = (field!(p, LvItemW.item).read(), field!(p, LvItemW.sub_item).read());
        if !self.valid(i) || !self.has_column(sub) || !self.assign(i, sub, p, ansi) {
            return Ok(false);
        }
        if field!(p, LvItemW.mask).read() & LVIF_STATE != 0 && sub == 0 {
            self.change(i, field!(p, LvItemW.state_mask).read(), field!(p, LvItemW.state).read())?;
        }
        if self.valid(i) {
            self.redraw_item(i)?;
        }
        Ok(true)
    }

    /// Can an item have a part in column `sub`? Always in the first one.
    fn has_column(self, sub: i32) -> bool {
        sub == 0 || sub > 0 && sub < self.column_count()
    }

    /// LVM_SETITEMSTATE: `i` -1 is every item (Learn).
    fn set_states(self, i: i32, p: GuestPtr<LvItemW>) -> Alive<bool> {
        let (mask, to) = (field!(p, LvItemW.state_mask).read(), field!(p, LvItemW.state).read());
        if i != -1 {
            return Ok(self.valid(i) && self.change(i, mask, to)?);
        }
        let mut j = 0;
        while j < self.count() {
            if !self.change(j, mask, to)? {
                return Ok(false);
            }
            j += 1;
        }
        Ok(true)
    }

    /// LVM_SORTITEMS, whose `compare` gets the items' lParams, and
    /// LVM_SORTITEMSEX, whose gets their indexes.
    fn sort(self, extra: LParam, compare: Option<GuestFn<CompareFn>>, by_index: bool) -> Alive<bool> {
        let Some(compare) = compare.filter(|_| !self.owner_data()) else { return Ok(false) };
        let n = self.count();
        let key = |i: u32| if by_index { LParam::number(i.into()) } else { self.data(i as i32) };
        let after = |a, b| self.alive().is_ok() && compare.call((key(a), key(b), extra)) > 0;
        let Some((_own, order)) = sorted(n as usize, after) else { return Ok(false) };
        self.alive()?;
        if self.count() != n {
            return Ok(false);
        }
        let size = size_of::<Item>() as u64 * n.max(1) as u64;
        let Some(copy) = HeapBlock::new(size) else { return Ok(false) };
        let were = GuestSlice::<Item>::new(GuestPtr::new(copy.addr()), n as usize);
        (0..n).for_each(|i| were.set(i as usize, self.at(i).read()));
        let (focus, mark) = (get!(self, ListView.focus), get!(self, ListView.mark));
        for (to, from) in order.iter().enumerate() {
            let to = to as i32;
            self.at(to).write(were.get(from as usize));
            if from as i32 == focus {
                set!(self, ListView.focus, to);
            }
            if from as i32 == mark {
                set!(self, ListView.mark, to);
            }
        }
        self.redraw();
        Ok(true)
    }

    // -------------------------------------------------------- queries

    /// LVM_GETNEXTITEM.
    fn next_item(self, from: i32, flags: u32) -> Alive<i32> {
        let bits = flags & 0xF;
        let wanted = |i: i32| bits == 0 || self.own_state(i) & bits == bits;
        let towards = flags & (LVNI_ABOVE | LVNI_BELOW | LVNI_TOLEFT | LVNI_TORIGHT);
        if bits & LVIS_FOCUSED != 0 && towards == 0 && flags & LVNI_PREVIOUS == 0 {
            let f = get!(self, ListView.focus);
            return Ok(if f > from && self.valid(f) && wanted(f) { f } else { -1 });
        }
        let none = get!(self, ListView.selected) == 0 && get!(self, ListView.callbacks) == 0;
        if bits & LVIS_SELECTED != 0 && none {
            return Ok(-1);
        }
        let key = match towards {
            LVNI_ABOVE => Some(Move::Up),
            LVNI_BELOW => Some(Move::Down),
            LVNI_TOLEFT => Some(Move::Left),
            LVNI_TORIGHT => Some(Move::Right),
            _ => None,
        };
        let g = self.grid()?;
        let mut i = from;
        loop {
            i = match key {
                Some(k) => {
                    let to = g.step(i, k);
                    if to == i {
                        return Ok(-1);
                    }
                    to
                }
                None if flags & LVNI_PREVIOUS != 0 => (if i < 0 { self.count() } else { i }) - 1,
                None => i.saturating_add(1),
            };
            if !self.valid(i) {
                return Ok(-1);
            }
            if wanted(i) {
                return Ok(i);
            }
        }
    }

    /// LVM_FINDITEM.
    fn find(self, from: i32, find: LvFindInfoW, ansi: bool) -> Alive<i32> {
        let next = from.saturating_add(1);
        if self.owner_data() {
            let mut nm = NmLvFindItemW { start: next.max(0), find, ..NmLvFindItemW::default() };
            return Ok(self.notify(&mut nm, self.code(LVN_ODFINDITEM))?.int());
        }
        let has = |flags: u32| find.flags & flags != 0;
        let want = has(LVFI_STRING | LVFI_PARTIAL | LVFI_SUBSTRING)
            .then(|| Text::given(GuestPtr::new(nt_types::wide(find.text)), ansi))
            .filter(|t| !t.is_none());
        let data = LParam::new(find.lparam);
        let n = self.count();
        let first = next.clamp(0, n);
        let again = if has(LVFI_WRAP) { first } else { 0 };
        for i in (first..n).chain(0..again) {
            let found = if has(LVFI_PARAM) {
                self.data(i) == data
            } else {
                let Some(want) = &want else { return Ok(-1) };
                let text = self.text(i, 0)?;
                if !self.valid(i) {
                    return Ok(-1);
                }
                starts_with(text.chars(), want.chars(), has(LVFI_PARTIAL | LVFI_SUBSTRING))
            };
            if found {
                return Ok(i);
            }
        }
        Ok(-1)
    }

    // -------------------------------------------------------- columns

    /// LVM_INSERTCOLUMN and LVM_SETCOLUMN: the header's item from LVCOLUMN;
    /// the column's index, or -1.
    fn write_column(self, i: i32, p: GuestPtr<LvColumnW>, ansi: bool, insert: bool) -> Alive<i32> {
        if p.is_null() {
            return Ok(-1);
        }
        let mask = field!(p, LvColumnW.mask).read();
        let has = |bit: u32| mask & bit != 0;
        let had = self.column(i).filter(|_| !insert);
        let mut hd = HdItemW::default();
        if has(LVCF_FMT) || insert {
            let format = if has(LVCF_FMT) { field!(p, LvColumnW.fmt).read() } else { 0 };
            // Column 0's text is at its left (Learn).
            let format = if i == 0 { format & !LVCFMT_JUSTIFYMASK } else { format };
            let shown = has(LVCF_TEXT) || had.is_some_and(|x| x.format & head::HDF_STRING != 0);
            hd.fmt = format | if shown { head::HDF_STRING } else { 0 };
            hd.mask |= head::HDI_FORMAT;
        }
        if has(LVCF_WIDTH) || insert {
            hd.cxy = if has(LVCF_WIDTH) { field!(p, LvColumnW.cx).read() } else { 10 };
            hd.mask |= head::HDI_WIDTH;
        }
        // Kept until the header has its own copy.
        let text = has(LVCF_TEXT)
            .then(|| Text::given(GuestPtr::new(nt_types::wide(field!(p, LvColumnW.text).read())), ansi))
            .filter(|t| !t.is_none());
        if let Some(text) = &text {
            hd.text = text.chars().ptr().arg();
            hd.mask |= head::HDI_TEXT;
        }
        if has(LVCF_IMAGE) {
            hd.image = field!(p, LvColumnW.image).read();
            hd.fmt |= head::HDF_IMAGE;
            hd.mask |= head::HDI_IMAGE;
        }
        if has(LVCF_ORDER) {
            hd.order = field!(p, LvColumnW.order).read();
            hd.mask |= head::HDI_ORDER;
        }
        let at = self.send_column(if insert { head::HDM_INSERTITEMW } else { head::HDM_SETITEMW }, i, hd).int();
        self.alive()?;
        if insert && at > 0 {
            self.open_column(at);
        }
        self.settle_and_redraw()?;
        Ok(at)
    }

    /// Make the place of column `sub` in every item that has further ones.
    fn open_column(self, sub: i32) {
        for i in 0..self.count() {
            let n = field!(self.at(i), Item.sub_count).get();
            if sub as u32 > n || self.make_sub(i, n as i32 + 1).is_none() {
                continue;
            }
            let subs = self.at(i).read().subs();
            let at = sub as usize - 1;
            (at..subs.len() - 1).rev().for_each(|k| subs.set(k + 1, subs.get(k)));
            subs.set(at, NO_SUB);
        }
    }

    /// Close the place of column `sub` in every item that has it.
    fn close_column(self, sub: i32) {
        for i in 0..self.count() {
            let subs = self.at(i).read().subs();
            let at = sub as usize - 1;
            if at >= subs.len() {
                continue;
            }
            subs.get(at).text.get().free();
            let last = subs.len() - 1;
            (at..last).for_each(|k| subs.set(k, subs.get(k + 1)));
            subs.set(last, NO_SUB);
        }
    }

    fn read_column(self, i: i32, p: GuestPtr<LvColumnW>, ansi: bool) -> bool {
        let Some(columns) = self.columns() else { return false };
        let Some(column) = columns.item(i) else { return false };
        let mask = field!(p, LvColumnW.mask).read();
        let asks = |bit: u32| mask & bit != 0;
        if asks(LVCF_FMT) {
            field!(p, LvColumnW.fmt).write(column.format & !head::HDF_STRING);
        }
        if asks(LVCF_WIDTH) {
            field!(p, LvColumnW.cx).write(column.width);
        }
        if asks(LVCF_TEXT) {
            let at = GuestPtr::new(nt_types::wide(field!(p, LvColumnW.text).read()));
            let to = Buffer { at, max: field!(p, LvColumnW.cch_text_max).read(), ansi };
            to.put(columns.item_text(i).chars());
        }
        if asks(LVCF_SUBITEM) {
            field!(p, LvColumnW.sub_item).write(i);
        }
        if asks(LVCF_IMAGE) {
            field!(p, LvColumnW.image).write(column.image);
        }
        if asks(LVCF_ORDER) {
            field!(p, LvColumnW.order).write(column.order);
        }
        true
    }

    fn delete_column(self, i: i32) -> Alive<bool> {
        let gone = self.header().send(head::HDM_DELETEITEM, WParam::number(i as i64 as u64), LParam::ZERO);
        self.alive()?;
        if gone.is_zero() {
            return Ok(false);
        }
        if i > 0 {
            self.close_column(i);
        }
        self.settle_and_redraw()?;
        Ok(true)
    }

    /// LVM_SETCOLUMNWIDTH: pixels, LVSCW_AUTOSIZE (-1) for the items' widest
    /// text, or LVSCW_AUTOSIZE_USEHEADER (-2) for the header's too, which in
    /// the last column is the rest of the width (Learn).
    fn set_column_width(self, i: i32, asked: i32) -> Alive<bool> {
        if self.view() != LVS_REPORT {
            if asked <= 0 {
                return Ok(false);
            }
            set!(self, ListView.column, asked);
            self.settle_and_redraw()?;
            return Ok(true);
        }
        let Some(column) = self.column(i) else { return Ok(false) };
        let mut width = asked;
        if asked < 0 {
            let image = get!(self, ListView.small).image_size().0;
            let state = get!(self, ListView.states).image_size().0;
            width = self.widest(i, self.measured_count())? + if i == 0 { 10 + image + state } else { 12 };
        }
        if asked == -2
            && let Some(columns) = self.columns()
        {
            let title = self.extent(self.font(), columns.item_text(i).chars()).0;
            width = width.max(title + 14);
            if column.order == columns.count() - 1 {
                width = width.max(self.client().width() - (columns.total() - column.width));
            }
        }
        self.send_column(
            head::HDM_SETITEMW,
            i,
            HdItemW { mask: head::HDI_WIDTH, cxy: width.max(0), ..HdItemW::default() },
        );
        Ok(true)
    }

    /// The header's notifications: the list follows them, and its parent
    /// gets them (Learn).
    fn header_told(self, m: Message) -> Alive<LResult> {
        let nm = m.lp.ptr::<NmHdr>();
        if Hwnd::new(field!(nm, NmHdr.hwnd_from).read()) != self.header() {
            return self.forward(m);
        }
        let code = field!(nm, NmHdr.code).read() as i32;
        let is = |(wide, ansi): Code| code == wide || code == ansi;
        let item = || field!(m.lp.ptr::<NmHeaderW>(), NmHeaderW.item).read();
        let answer = self.forward(m)?;
        // The answer stands even if the list ended meanwhile.
        let _ = self.alive().and_then(|()| {
            if is(head::HDN_ITEMCHANGED) {
                self.settle_and_redraw()?;
            } else if is(head::HDN_ITEMCLICK) {
                self.tell(LVN_COLUMNCLICK, -1, item(), (0, 0), (0, 0))?;
            } else if is(head::HDN_DIVIDERDBLCLICK) {
                self.set_column_width(item(), -1)?;
            }
            Ok(())
        });
        Ok(answer)
    }

    // -------------------------------------------------------- keys and the mouse

    fn key(self, vk: u64) -> Alive {
        let i = get!(self, ListView.focus);
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        let to = match vk {
            VK_PRIOR => Move::PageUp,
            VK_NEXT => Move::PageDown,
            VK_END => Move::End,
            VK_HOME => Move::Home,
            VK_LEFT => Move::Left,
            VK_UP => Move::Up,
            VK_RIGHT => Move::Right,
            VK_DOWN => Move::Down,
            VK_SPACE if self.valid(i) => {
                return if self.ex(LVS_EX_CHECKBOXES) {
                    self.toggle_check(i)
                } else {
                    self.select(i, if ctrl { Select::Toggle } else { Select::Only })
                };
            }
            VK_RETURN => {
                self.notify_code(NM_RETURN)?;
                if get!(self, ListView.selected) > 0 {
                    self.tell_click(LVN_ITEMACTIVATE, get!(self, ListView.focus), 0, (0, 0))?;
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        let g = self.grid()?;
        if g.view == LVS_REPORT && matches!(to, Move::Left | Move::Right) {
            // SB_LINELEFT, SB_LINERIGHT.
            return self.scroll(Bar::Horz, WParam::number((to == Move::Right).into()));
        }
        let to = g.step(i, to);
        if self.valid(to) {
            self.select(to, rules::moved(ctrl, shift, self.has(LVS_SINGLESEL)))?;
            self.ensure_visible(to, true)?;
        }
        Ok(())
    }

    /// A typed character goes to the next item that begins with it.
    fn typed(self, c: u16) -> Alive {
        let from = get!(self, ListView.focus);
        let typed = [c, 0];
        let n = self.count();
        for k in 1..=n {
            let i = (from.max(-1) + k).rem_euclid(n);
            let text = self.text(i, 0)?;
            if !self.valid(i) {
                return Ok(());
            }
            if starts_with(text.chars(), GuestSlice::new(start_of(&typed), 1), true) {
                self.select(i, Select::Only)?;
                return self.ensure_visible(i, true);
            }
        }
        Ok(())
    }

    fn press(self, button: MouseButton, pt: (i32, i32)) -> Alive {
        if !self.has_focus() {
            self.focus();
        }
        self.alive()?;
        let Hit { item: i, sub, flags } = self.hit(pt, false)?;
        let left = button == MouseButton::Left;
        if left && flags == LVHT_ONITEMSTATEICON && self.ex(LVS_EX_CHECKBOXES) {
            self.toggle_check(i)?;
            return self.tell_click(NM_CLICK, i, sub, pt);
        }
        set!(self, ListView.button, button as u32);
        set!(self, ListView.press_x, pt.0);
        set!(self, ListView.press_y, pt.1);
        set!(self, ListView.pressed, i);
        set!(self, ListView.pending, 0);
        self.capture();
        self.alive()?;
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        if !self.valid(i) {
            if !ctrl && !shift {
                self.clear(-1)?;
            }
            return Ok(());
        }
        let how = rules::click(ctrl, shift, self.has(LVS_SINGLESEL));
        let selected = self.own_state(i) & LVIS_SELECTED != 0;
        if how == Select::Only && selected && get!(self, ListView.selected) > 1 {
            // Several items may be about to be dragged.
            set!(self, ListView.pending, left.into());
            self.select(i, Select::Keep)?;
        } else if left || !selected {
            self.select(i, how)?;
        }
        Ok(())
    }

    /// The button is up, or a drag begins: the mouse is free again.
    fn let_go(self) -> Alive {
        set!(self, ListView.button, 0);
        im::ReleaseCapture();
        self.alive()
    }

    fn drag(self, pt: (i32, i32)) -> Alive {
        let from = (get!(self, ListView.press_x), get!(self, ListView.press_y));
        let (button, i) = (get!(self, ListView.button), get!(self, ListView.pressed));
        if button == 0 || !self.valid(i) || !dragged(from, pt) {
            return Ok(());
        }
        self.let_go()?;
        let code = if button == MouseButton::Left as u32 { LVN_BEGINDRAG } else { LVN_BEGINRDRAG };
        self.tell(code, i, 0, (0, 0), from)?;
        Ok(())
    }

    fn release(self, button: MouseButton, pt: (i32, i32)) -> Alive {
        if get!(self, ListView.button) != button as u32 {
            return Ok(());
        }
        self.let_go()?;
        let i = get!(self, ListView.pressed);
        if get!(self, ListView.pending) != 0 && self.valid(i) {
            self.select(i, Select::Only)?;
        }
        let Hit { item: i, sub, .. } = self.hit(pt, true)?;
        let left = button == MouseButton::Left;
        self.tell_click(if left { NM_CLICK } else { NM_RCLICK }, i, sub, pt)?;
        if left && i >= 0 && self.ex(LVS_EX_ONECLICKACTIVATE) {
            self.tell_click(LVN_ITEMACTIVATE, i, sub, pt)?;
        }
        Ok(())
    }

    fn double_click(self, button: MouseButton, pt: (i32, i32)) -> Alive {
        let Hit { item: i, sub, .. } = self.hit(pt, true)?;
        let left = button == MouseButton::Left;
        self.tell_click(if left { NM_DBLCLK } else { NM_RDBLCLK }, i, sub, pt)?;
        let on = self.hit(pt, false)?.flags & LVHT_ONITEM != 0;
        if on && left && !self.ex(LVS_EX_ONECLICKACTIVATE) {
            self.tell_click(LVN_ITEMACTIVATE, i, sub, pt)?;
        }
        Ok(())
    }

    fn wheel(self, wp: WParam) -> Alive {
        let g = self.grid()?;
        let by = i32::from(wp.high() as i16) * 3 / 120;
        let (x, y) = g.scroll;
        self.scroll_to(match g.view {
            LVS_LIST => ((x - by.signum() * g.item.0).max(0), y),
            _ => (x, (y - by * g.item.1.min(24)).max(0)),
        })
    }

    // -------------------------------------------------------- drawing

    fn back(self) -> u32 {
        match get!(self, ListView.back) {
            CLR_NONE => sys_color(COLOR_WINDOW),
            c => c,
        }
    }

    /// A custom draw stage about item `i`.
    fn stage(self, nm: &mut NmLvCustomDraw, stage: u32, dc: HDc, r: Rect, i: i32, state: u32) -> Alive<u32> {
        self.custom_draw(nm, stage, dc, r, Drawn { item: i as i64 as u64, state, data: self.data(i) })
    }

    fn paint(self, dc: HDc) -> Alive {
        let g = self.grid()?;
        let c = self.client();
        dc.fill_rgb(c, self.back());
        let mut nm = NmLvCustomDraw::default();
        let whole = dc.select(self.font());
        let first = self.stage(&mut nm, CDDS_PREPAINT, dc, c, 0, 0)?;
        if first & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        let (from, to) = g.visible();
        if self.owner_data() && from < to {
            let mut hint = NmLvCacheHint { from, to: to - 1, ..NmLvCacheHint::default() };
            self.notify(&mut hint, LVN_ODCACHEHINT)?;
        }
        let clip = dc.save();
        dc.clip(g.area);
        for i in from..to {
            if !self.valid(i) {
                break;
            }
            // The program may have selected another for the item before.
            let _font = dc.select(self.font());
            self.paint_item(dc, &g, i, first & CDRF_NOTIFYITEMDRAW != 0, &mut nm)?;
        }
        drop(clip);
        drop(whole);
        if g.view == LVS_REPORT && self.ex(LVS_EX_GRIDLINES) {
            self.grid_lines(dc, &g);
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            self.stage(&mut nm, CDDS_POSTPAINT, dc, c, 0, 0)?;
        }
        Ok(())
    }

    fn grid_lines(self, dc: HDc, g: &Grid) {
        let a = g.area;
        let mut y = a.t - 1;
        while y + g.item.1.max(1) < a.b {
            y += g.item.1.max(1);
            dc.fill(Rect { l: a.l, t: y, r: a.r, b: y + 1 }, COLOR_BTNFACE);
        }
        let mut x = a.l - g.scroll.0 - 1;
        for (_, w) in self.columns().into_iter().flat_map(|h| h.shown()) {
            x += w;
            dc.fill(Rect { l: x, t: a.t, r: x + 1, b: a.b }, COLOR_BTNFACE);
        }
    }

    /// The colours of an item that is selected or marked, if they differ.
    fn chosen(self, state: u32, focus: bool) -> Option<Colours> {
        let selected = state & LVIS_SELECTED != 0;
        if state & LVIS_DROPHILITED != 0 || selected && focus {
            Some(Colours { ink: sys_color(COLOR_HIGHLIGHTTEXT), paper: sys_color(COLOR_HIGHLIGHT) })
        } else if selected && self.has(LVS_SHOWSELALWAYS) {
            Some(Colours { ink: sys_color(COLOR_BTNTEXT), paper: sys_color(COLOR_BTNFACE) })
        } else {
            None
        }
    }

    /// Draw item `i`; `ask` the parent about it (NM_CUSTOMDRAW).
    fn paint_item(self, dc: HDc, g: &Grid, i: i32, ask: bool, nm: &mut NmLvCustomDraw) -> Alive {
        let focus = self.has_focus();
        let state = self.state(i)?;
        let bounds = g.rect(i);
        let report = g.view == LVS_REPORT;
        if self.has(LVS_OWNERDRAWFIXED) && report {
            return self.owner_draw(dc, i, bounds, state, focus);
        }
        let chosen = self.chosen(state, focus);
        let mut shown = if state & LVIS_SELECTED != 0 { CDIS_SELECTED } else { 0 };
        if focus && state & LVIS_FOCUSED != 0 {
            shown |= CDIS_FOCUS;
        }
        let ink = get!(self, ListView.text);
        nm.text_color = if ink == CLR_NONE { sys_color(COLOR_WINDOWTEXT) } else { ink };
        nm.back_color = get!(self, ListView.text_back);
        nm.sub_item = 0;
        let answer = if ask { self.stage(nm, CDDS_ITEM | CDDS_PREPAINT, dc, bounds, i, shown)? } else { 0 };
        if !self.valid(i) || answer & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        let full_row = self.ex(LVS_EX_FULLROWSELECT);
        if let Some(chosen) = chosen.filter(|_| full_row && report) {
            dc.fill_rgb(bounds, chosen.paper);
        }
        let mut focused = bounds;
        for k in 0..if report { self.column_count() } else { 1 } {
            let sub = if report { self.columns().and_then(|h| h.at_order(k)).unwrap_or(k) } else { 0 };
            let mut cell = 0;
            if answer & CDRF_NOTIFYITEMDRAW != 0 {
                nm.sub_item = sub;
                cell = self.stage(nm, CDDS_ITEM | CDDS_SUBITEM | CDDS_PREPAINT, dc, bounds, i, shown)?;
            }
            let colours = Colours { ink: nm.text_color, paper: nm.back_color };
            if !self.valid(i) {
                return Ok(());
            }
            if cell & CDRF_SKIPDEFAULT == 0 {
                let text = self.text(i, sub)?;
                if !self.valid(i) {
                    return Ok(());
                }
                let parts = self.parts(g, i, sub, &text);
                if sub == 0 && !(full_row && report) {
                    focused = parts.text;
                }
                let look = Look { g, state, chosen: chosen.filter(|_| sub == 0 || full_row), full_row };
                self.draw_cell(dc, (i, sub), &look, &parts, &text, colours)?;
            }
            if cell & CDRF_NOTIFYPOSTPAINT != 0 {
                self.stage(nm, CDDS_ITEM | CDDS_SUBITEM | CDDS_POSTPAINT, dc, bounds, i, shown)?;
            }
            if !self.valid(i) {
                return Ok(());
            }
        }
        // A focus rectangle, unless the keyboard cues hide it (UISF_HIDEFOCUS).
        if shown & CDIS_FOCUS != 0 && self.ask(WM_QUERYUISTATE).uint() & 1 == 0 {
            dc.focus_rect(focused);
        }
        if answer & CDRF_NOTIFYPOSTPAINT != 0 {
            self.stage(nm, CDDS_ITEM | CDDS_POSTPAINT, dc, bounds, i, shown)?;
        }
        Ok(())
    }

    /// One column's state image, image and text, in `colours` unless the item
    /// is selected.
    fn draw_cell(self, dc: HDc, (i, sub): (i32, i32), look: &Look, p: &Parts, text: &Text, colours: Colours) -> Alive {
        let report = look.g.view == LVS_REPORT;
        let Colours { ink, paper } = look.chosen.unwrap_or(colours);
        if look.chosen.is_none() && paper != CLR_NONE && paper != self.back() {
            dc.fill_rgb(if report { p.bounds } else { p.text }, paper);
        } else if look.chosen.is_some() && !(look.full_row && report) {
            dc.fill_rgb(p.text, paper);
        }
        let middle = |r: Rect, h: i32| r.t + (r.height() - h) / 2;
        if sub == 0 && !p.state.is_empty() {
            let n = (look.state & LVIS_STATEIMAGEMASK) >> 12;
            let states = get!(self, ListView.states);
            states.draw(n as i32 - 1, dc, p.state.l, middle(p.state, states.image_size().1));
        }
        let images = self.images();
        let size = images.image_size();
        // A column narrower than the image cuts it.
        if !images.is_null() && !p.icon.is_empty() && p.icon.width() >= size.0 {
            images.draw(self.image(i, sub)?, dc, p.icon.l, middle(p.icon, size.1));
        }
        if look.state & LVIS_CUT != 0 && text.len() == 0 {
            return Ok(());
        }
        if look.g.view == LVS_ICON {
            let wrap = if p.text.height() > self.line_height() { DT_WORDBREAK } else { DT_SINGLELINE };
            dc.text(p.text, text.chars(), wrap | DT_CENTER | DT_NOPREFIX | DT_END_ELLIPSIS, ink);
            return Ok(());
        }
        let align = match self.column(sub).map_or(0, |x| x.format & LVCFMT_JUSTIFYMASK) {
            1 if report => DT_RIGHT,
            2 if report => DT_CENTER,
            _ => 0,
        };
        // Text in a further column keeps 6 pixels from its sides, in the
        // first 2.
        let by = if sub == 0 { 2 } else { 6 };
        let r = Rect { l: p.label.l + by, r: p.label.r - by.min(p.label.width() / 4), ..p.label };
        dc.text(r, text.chars(), DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align, ink);
        Ok(())
    }

    /// WM_DRAWITEM for a row of LVS_OWNERDRAWFIXED.
    fn owner_draw(self, dc: HDc, i: i32, r: Rect, state: u32, focus: bool) -> Alive {
        // ODS_SELECTED, ODS_FOCUS.
        let selected = u32::from(state & LVIS_SELECTED != 0);
        let focused = if focus && state & LVIS_FOCUSED != 0 { 0x10 } else { 0 };
        let mut dis = DrawItemStruct {
            ctl_type: ODT_LISTVIEW,
            ctl_id: self.id(),
            item_id: i as u32,
            // ODA_DRAWENTIRE.
            item_action: 1,
            item_state: selected | focused,
            hwnd_item: self.window.raw(),
            hdc: dc.raw(),
            rc_item: to_abi(r),
            item_data: self.data(i).raw(),
            ..DrawItemStruct::default()
        };
        let id = WParam::number(self.id().into());
        self.parent().send(WM_DRAWITEM, id, LParam::at(GuestPtr::of(&mut dis)));
        self.alive()
    }

    // -------------------------------------------------------- messages

    /// The header, made with the list (Learn: it is a child of the list
    /// view), and an owner-drawn list's row height.
    fn made(self) -> Alive {
        set!(self, ListView.view, self.style() & 3);
        crate::ctl::register::<Header>();
        // WS_CHILD.
        let style = 0x4000_0000 | head::HDS_FULLDRAG | if self.has(LVS_NOSORTHEADER) { 0 } else { head::HDS_BUTTONS };
        let inst = HModule::from_wide(im::GetWindowLongPtrW(self.window, -6));
        let (class, id) = (start_of(head::CLASS), HMenu::child(HEADER_ID));
        let none = GuestPtr::null();
        let header = im::CreateWindowExW(0, class, GuestPtr::null(), style, 0, 0, 0, 0, self.window, id, inst, none);
        self.alive()?;
        set!(self, ListView.header, header);
        if self.has(LVS_OWNERDRAWFIXED) {
            let mut mis = MeasureItemStruct {
                ctl_type: ODT_LISTVIEW,
                ctl_id: self.id(),
                item_height: (self.line_height() + 4) as u32,
                ..MeasureItemStruct::default()
            };
            let id = WParam::number(self.id().into());
            self.parent().send(WM_MEASUREITEM, id, LParam::at(GuestPtr::of(&mut mis)));
            self.alive()?;
            set!(self, ListView.row, mis.item_height as i32);
        }
        self.show_header()
    }

    fn show_header(self) -> Alive {
        // SW_SHOW, SW_HIDE.
        self.header().show(if self.shows_header() { 5 } else { 0 });
        self.alive()?;
        self.settle_and_redraw()
    }

    fn set_view(self, view: u32) -> Alive {
        if view != self.view() {
            set!(self, ListView.view, view);
            self.set_scrolling((0, 0));
            set!(self, ListView.measured, 0);
            self.show_header()?;
        }
        Ok(())
    }

    /// The place of the image list `LVSIL_*`.
    fn list(self, which: WParam) -> Option<GuestPtr<Slot<HImageList>>> {
        match which.wide() {
            LVSIL_NORMAL => Some(field!(self.block, ListView.normal)),
            LVSIL_SMALL => Some(field!(self.block, ListView.small)),
            LVSIL_STATE => Some(field!(self.block, ListView.states)),
            _ => None,
        }
    }

    fn set_images(self, which: WParam, images: HImageList) -> Alive<HImageList> {
        let Some(place) = self.list(which) else { return Ok(HImageList::NULL) };
        let old = place.swap(images);
        if which.wide() == LVSIL_SMALL {
            self.header().send(head::HDM_SETIMAGELIST, WParam::ZERO, LParam::number(images.wide()));
            self.alive()?;
        }
        self.settle_and_redraw()?;
        Ok(old)
    }

    fn set_extended(self, mask: u32, to: u32) -> Alive<u32> {
        let old = get!(self, ListView.ex_style);
        let mask = if mask == 0 { u32::MAX } else { mask };
        let new = old & !mask | to & mask;
        set!(self, ListView.ex_style, new);
        if new & !old & LVS_EX_CHECKBOXES != 0 {
            if get!(self, ListView.states).is_null() {
                set!(self, ListView.states, HImageList::check_boxes(0));
            }
            for i in 0..self.count() {
                if self.own_state(i) & LVIS_STATEIMAGEMASK == 0 {
                    field!(self.at(i), Item.state).set(self.own_state(i) | 1 << 12);
                }
            }
        }
        self.settle_and_redraw()?;
        Ok(old)
    }

    /// WM_DESTROY: the items go, and the image lists, which are the list
    /// view's own without LVS_SHAREIMAGELISTS (Learn).
    fn empty(self) -> Alive {
        self.delete_all()?;
        if self.has(LVS_SHAREIMAGELISTS) {
            return Ok(());
        }
        for place in [
            field!(self.block, ListView.normal),
            field!(self.block, ListView.small),
            field!(self.block, ListView.states),
        ] {
            let images = place.swap(HImageList::NULL);
            if !images.is_null() {
                images.destroy();
            }
        }
        Ok(())
    }

    /// LVM_GETITEMRECT and LVM_GETSUBITEMRECT.
    fn item_rect(self, i: i32, sub: i32, which: i32) -> Alive<Option<Rect>> {
        self.settle()?;
        if !self.valid(i) || !self.has_column(sub) {
            return Ok(None);
        }
        let g = self.grid()?;
        let text = self.text(i, sub)?;
        if !self.valid(i) {
            return Ok(None);
        }
        let p = self.parts(&g, i, sub, &text);
        Ok(Some(match which {
            LVIR_BOUNDS if sub == 0 => g.rect(i),
            LVIR_BOUNDS => p.bounds,
            LVIR_ICON => p.icon,
            LVIR_LABEL => p.label,
            // LVIR_SELECTBOUNDS: the image and the text.
            _ => Rect { l: p.icon.l.min(p.text.l), t: p.icon.t.min(p.text.t), r: p.text.r.max(p.icon.r), b: p.text.b },
        }))
    }

    /// LVM_GETSUBITEMRECT, asked with the column in `top` and the part in
    /// `left`.
    fn sub_item_rect(self, i: i32, asked: abi::Rect) -> Alive<Option<Rect>> {
        let (sub, which) = (asked.top, asked.left);
        let Some(mut r) = self.item_rect(i, sub, which)? else { return Ok(None) };
        if sub == 0
            && which == LVIR_BOUNDS
            && let Some(cell) = self.column(0)
        {
            r.r = r.l + if self.column_count() > 1 { r.width() } else { cell.width };
        }
        Ok(Some(r))
    }

    fn set_colour(self, place: GuestPtr<u32>, colour: LParam) -> LResult {
        place.set(colour.uint());
        self.redraw();
        LResult::TRUE
    }
}

/// A PFNLVCOMPARE.
type CompareFn = extern "system" fn(LParam, LParam, LParam) -> i32;

/// The column part of an item that has nothing there.
const NO_SUB: Sub = Sub { text: Slot::NONE, image: 0, _pad: 0 };

/// Where an LVITEM's text goes.
fn text_buffer(p: GuestPtr<LvItemW>, ansi: bool) -> Buffer {
    let at = GuestPtr::new(nt_types::wide(field!(p, LvItemW.text).read()));
    Buffer { at, max: field!(p, LvItemW.cch_text_max).read(), ansi }
}

/// Does `text` begin with `want`, which ends with a NUL (`part`), or is it
/// that?
fn starts_with(text: GuestSlice<u16>, want: GuestSlice<u16>, part: bool) -> bool {
    let n = want.len();
    if n > text.len() || !part && n != text.len() {
        return false;
    }
    let Some(copy) = HeapBlock::from_units(text.iter().take(n)) else { return false };
    im::lstrcmpiW(GuestPtr::new(copy.addr()), want.ptr()) == 0
}

/// The list view's class, and the header's, which it is made of.
pub(crate) fn register() -> bool {
    crate::ctl::register::<Header>() && crate::ctl::register::<ListView>()
}

impl Control for ListView {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x8;

    fn begin(c: Ctl<ListView>, _made: GuestPtr<CreateStructW>) {
        set!(c, ListView.focus, -1);
        set!(c, ListView.mark, -1);
        set!(c, ListView.pressed, -1);
        set!(c, ListView.text, CLR_NONE);
        set!(c, ListView.text_back, CLR_NONE);
        set!(c, ListView.back, CLR_NONE);
    }

    fn message(c: Ctl<ListView>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        let i = wp.int();
        Ok(match m.id {
            WM_CREATE => {
                c.made()?;
                LResult::ZERO
            }
            WM_DESTROY => {
                c.empty()?;
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => {
                if wp.is_zero() {
                    c.settle()?;
                }
                return c.painted(wp, |dc| c.paint(dc));
            }
            // Painting covers the whole client area.
            WM_ERASEBKGND => LResult::TRUE,
            WM_SETFONT => {
                set!(c, ListView.measured, 0);
                c.header().send(m.id, wp, lp);
                c.default(m);
                c.settle()?;
                LResult::ZERO
            }
            WM_SIZE => {
                c.settle_and_redraw()?;
                LResult::ZERO
            }
            WM_STYLECHANGED => {
                // The view goes with the style's type when that changed.
                if wp.int() == GWL_STYLE {
                    c.set_view(c.style() & 3)?;
                    c.show_header()?;
                }
                LResult::ZERO
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                // The first item gets the focus rectangle.
                if m.id == WM_SETFOCUS && get!(c, ListView.focus) < 0 && c.count() > 0 {
                    c.change(0, LVIS_FOCUSED, LVIS_FOCUSED)?;
                }
                c.redraw();
                c.notify_code(if m.id == WM_SETFOCUS { NM_SETFOCUS } else { NM_KILLFOCUS })?;
                LResult::ZERO
            }
            // DLGC_WANTARROWS | DLGC_WANTCHARS.
            WM_GETDLGCODE => LResult::from(0x81),
            WM_KEYDOWN => {
                let mut nm = NmLvKeyDown { vkey: wp.low(), ..NmLvKeyDown::default() };
                c.notify(&mut nm, LVN_KEYDOWN)?;
                c.key(wp.wide())?;
                LResult::ZERO
            }
            WM_CHAR => {
                if wp.low() > 0x20 && c.count() > 0 {
                    c.typed(wp.low())?;
                }
                LResult::ZERO
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                c.press(MouseButton::of(m.id), lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONUP => {
                c.release(MouseButton::Left, lp.point())?;
                LResult::ZERO
            }
            WM_RBUTTONUP => {
                // WM_CONTEXTMENU comes from DefWindowProc, whatever became of
                // the list.
                let _ = c.release(MouseButton::Right, lp.point());
                c.default_proc(m)
            }
            WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => {
                c.double_click(MouseButton::of(m.id), lp.point())?;
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                c.drag(lp.point())?;
                LResult::ZERO
            }
            WM_CAPTURECHANGED => {
                set!(c, ListView.button, 0);
                LResult::ZERO
            }
            WM_VSCROLL | WM_HSCROLL => {
                c.scroll(if m.id == WM_VSCROLL { Bar::Vert } else { Bar::Horz }, wp)?;
                LResult::ZERO
            }
            WM_MOUSEWHEEL => {
                c.wheel(wp)?;
                LResult::ZERO
            }
            WM_NOTIFY => return c.header_told(m),
            LVM_GETITEMCOUNT => LResult::signed(c.count()),
            LVM_GETITEMA | LVM_GETITEMW => c.read_item(lp.ptr(), m.id == LVM_GETITEMA)?.into(),
            LVM_SETITEMA | LVM_SETITEMW => c.write_item(lp.ptr(), m.id == LVM_SETITEMA)?.into(),
            LVM_INSERTITEMA | LVM_INSERTITEMW => LResult::signed(c.insert(lp.ptr(), m.id == LVM_INSERTITEMA)?),
            LVM_DELETEITEM => (!c.owner_data() && c.delete(i)?).into(),
            LVM_DELETEALLITEMS => {
                // A list that ended meanwhile took its items with it.
                let _ = c.delete_all();
                LResult::TRUE
            }
            LVM_SETITEMCOUNT => {
                if c.owner_data() {
                    c.set_count(i);
                    c.settle_and_redraw()?;
                }
                LResult::TRUE
            }
            LVM_GETITEMTEXTA | LVM_GETITEMTEXTW => {
                let p: GuestPtr<LvItemW> = lp.ptr();
                if p.is_null() || !c.valid(i) {
                    return Ok(LResult::ZERO);
                }
                let text = c.text(i, field!(p, LvItemW.sub_item).read())?;
                LResult::number(text_buffer(p, m.id == LVM_GETITEMTEXTA).put(text.chars()) as u64)
            }
            LVM_SETITEMTEXTA | LVM_SETITEMTEXTW => {
                let p: GuestPtr<LvItemW> = lp.ptr();
                if p.is_null() {
                    return Ok(LResult::ZERO);
                }
                let mut item = LvItemW {
                    mask: LVIF_TEXT,
                    item: i,
                    sub_item: field!(p, LvItemW.sub_item).read(),
                    text: field!(p, LvItemW.text).read(),
                    ..LvItemW::default()
                };
                c.write_item(GuestPtr::of(&mut item), m.id == LVM_SETITEMTEXTA)?.into()
            }
            LVM_SETITEMSTATE => (!lp.is_zero() && c.set_states(i, lp.ptr())?).into(),
            LVM_GETITEMSTATE if c.valid(i) => LResult::from(c.state(i)? & lp.uint()),
            LVM_GETITEMSTATE => LResult::ZERO,
            LVM_GETSELECTEDCOUNT => LResult::signed(get!(c, ListView.selected)),
            LVM_GETSELECTIONMARK => LResult::signed(get!(c, ListView.mark)),
            LVM_SETSELECTIONMARK => LResult::signed(field!(c.block, ListView.mark).swap(lp.int())),
            LVM_GETNEXTITEM => LResult::signed(c.next_item(i, lp.uint())?),
            LVM_FINDITEMA | LVM_FINDITEMW if lp.is_zero() => LResult::signed(-1),
            LVM_FINDITEMA | LVM_FINDITEMW => LResult::signed(c.find(i, lp.ptr().read(), m.id == LVM_FINDITEMA)?),
            LVM_SORTITEMS | LVM_SORTITEMSEX => {
                c.sort(LParam::number(wp.wide()), callback(lp.raw()), m.id == LVM_SORTITEMSEX)?.into()
            }
            LVM_GETCALLBACKMASK => LResult::from(get!(c, ListView.callbacks)),
            LVM_SETCALLBACKMASK => {
                set!(c, ListView.callbacks, wp.uint());
                LResult::TRUE
            }
            LVM_GETHEADER => LResult::window(c.header()),
            LVM_INSERTCOLUMNA | LVM_INSERTCOLUMNW => {
                LResult::signed(c.write_column(i, lp.ptr(), m.id == LVM_INSERTCOLUMNA, true)?)
            }
            LVM_SETCOLUMNA | LVM_SETCOLUMNW => {
                let known = c.column(i).is_some();
                (known && c.write_column(i, lp.ptr(), m.id == LVM_SETCOLUMNA, false)? > 0).into()
            }
            LVM_GETCOLUMNA | LVM_GETCOLUMNW => {
                (!lp.is_zero() && c.read_column(i, lp.ptr(), m.id == LVM_GETCOLUMNA)).into()
            }
            LVM_DELETECOLUMN => c.delete_column(i)?.into(),
            LVM_GETCOLUMNWIDTH if c.view() == LVS_REPORT => LResult::signed(c.column(i).map_or(0, |x| x.width)),
            LVM_GETCOLUMNWIDTH => LResult::signed(c.grid()?.item.0),
            LVM_SETCOLUMNWIDTH => c.set_column_width(i, (lp.low() as i16).into())?.into(),
            LVM_SETCOLUMNORDERARRAY | LVM_GETCOLUMNORDERARRAY => {
                let set = m.id == LVM_SETCOLUMNORDERARRAY;
                let to = if set { head::HDM_SETORDERARRAY } else { head::HDM_GETORDERARRAY };
                let done = c.header().send(to, wp, lp);
                c.redraw();
                done
            }
            LVM_GETIMAGELIST => LResult::number(c.list(wp).map_or(0, |place| place.get().wide())),
            LVM_SETIMAGELIST => LResult::number(c.set_images(wp, HImageList::from_wide(lp.wide()))?.wide()),
            LVM_GETBKCOLOR => LResult::from(get!(c, ListView.back)),
            LVM_SETBKCOLOR => c.set_colour(field!(c.block, ListView.back), lp),
            LVM_GETTEXTCOLOR => LResult::from(get!(c, ListView.text)),
            LVM_SETTEXTCOLOR => c.set_colour(field!(c.block, ListView.text), lp),
            LVM_GETTEXTBKCOLOR => LResult::from(get!(c, ListView.text_back)),
            LVM_SETTEXTBKCOLOR => c.set_colour(field!(c.block, ListView.text_back), lp),
            LVM_SETEXTENDEDLISTVIEWSTYLE => LResult::from(c.set_extended(wp.uint(), lp.uint())?),
            LVM_GETEXTENDEDLISTVIEWSTYLE => LResult::from(get!(c, ListView.ex_style)),
            LVM_GETVIEW => LResult::from(c.view()),
            // LV_VIEW_TILE (4) is not here: Learn's -1.
            LVM_SETVIEW if wp.uint() > LVS_LIST => LResult::signed(-1),
            LVM_SETVIEW => {
                c.set_view(wp.uint())?;
                LResult::TRUE
            }
            LVM_GETITEMRECT | LVM_GETSUBITEMRECT => {
                if lp.is_zero() {
                    return Ok(LResult::ZERO);
                }
                let asked = lp.ptr::<abi::Rect>().read();
                let r =
                    if m.id == LVM_GETITEMRECT { c.item_rect(i, 0, asked.left)? } else { c.sub_item_rect(i, asked)? };
                let Some(r) = r else { return Ok(LResult::ZERO) };
                lp.ptr().write(to_abi(r));
                LResult::TRUE
            }
            LVM_GETITEMPOSITION => {
                let which = if c.view() == LVS_ICON { LVIR_ICON } else { LVIR_BOUNDS };
                let Some(r) = c.item_rect(i, 0, which)? else { return Ok(LResult::ZERO) };
                lp.ptr().write(Point { x: r.l, y: r.t });
                LResult::TRUE
            }
            LVM_HITTEST | LVM_SUBITEMHITTEST => {
                c.settle()?;
                let p: GuestPtr<LvHitTestInfo> = lp.ptr();
                let pt = field!(p, LvHitTestInfo.pt).read();
                let hit = c.hit((pt.x, pt.y), m.id == LVM_SUBITEMHITTEST)?;
                field!(p, LvHitTestInfo.flags).write(hit.flags);
                field!(p, LvHitTestInfo.item).write(hit.item);
                if m.id == LVM_SUBITEMHITTEST {
                    field!(p, LvHitTestInfo.sub_item).write(hit.sub);
                }
                LResult::signed(hit.item)
            }
            LVM_ENSUREVISIBLE => {
                if !c.valid(i) {
                    return Ok(LResult::ZERO);
                }
                c.ensure_visible(i, !lp.is_true())?;
                LResult::TRUE
            }
            LVM_ISITEMVISIBLE => {
                let g = c.grid()?;
                let r = g.rect(i);
                (c.valid(i) && r.b > g.area.t && r.t < g.area.b && r.r > g.area.l && r.l < g.area.r).into()
            }
            LVM_SCROLL => {
                let g = c.grid()?;
                let dx = if g.view == LVS_LIST { i.saturating_mul(g.item.0) } else { i };
                let to = (g.scroll.0.saturating_add(dx), g.scroll.1.saturating_add(lp.int()));
                c.scroll_to((to.0.max(0), to.1.max(0)))?;
                LResult::TRUE
            }
            LVM_REDRAWITEMS | LVM_UPDATE | LVM_ARRANGE => {
                c.redraw();
                LResult::TRUE
            }
            LVM_GETTOPINDEX if matches!(c.view(), LVS_REPORT | LVS_LIST) => LResult::signed(c.grid()?.visible().0),
            LVM_GETTOPINDEX => LResult::ZERO,
            LVM_GETCOUNTPERPAGE => {
                let g = c.grid()?;
                LResult::signed(match g.view {
                    LVS_REPORT => g.area.height().max(0) / g.item.1.max(1),
                    LVS_LIST => g.whole().0 * g.whole().1,
                    _ => c.count(),
                })
            }
            LVM_GETORIGIN => {
                if !matches!(c.view(), LVS_ICON | LVS_SMALLICON) {
                    return Ok(LResult::ZERO);
                }
                let (x, y) = c.scrolling();
                lp.ptr().write(Point { x, y });
                LResult::TRUE
            }
            LVM_GETVIEWRECT => {
                let g = c.grid()?;
                let (w, h) = g.extent();
                let (l, t) = (g.area.l - g.scroll.0, g.area.t - g.scroll.1);
                lp.ptr().write(to_abi(Rect { l, t, r: l + w, b: t + h }));
                LResult::TRUE
            }
            LVM_GETSTRINGWIDTHA | LVM_GETSTRINGWIDTHW => {
                let text = Text::given(lp.ptr(), m.id == LVM_GETSTRINGWIDTHA);
                LResult::signed(if text.is_none() { 0 } else { c.extent(c.font(), text.chars()).0 })
            }
            LVM_GETITEMSPACING => {
                let (x, y) = c.grid()?.item;
                LResult::pair(x, y)
            }
            LVM_SETICONSPACING => {
                let old = LResult::pair(get!(c, ListView.spacing_x), get!(c, ListView.spacing_y));
                let (x, y) = lp.point();
                set!(c, ListView.spacing_x, x.max(0));
                set!(c, ListView.spacing_y, y.max(0));
                c.redraw();
                old
            }
            LVM_SETTOOLTIPS => LResult::window(field!(c.block, ListView.tip).swap(wp.to_window())),
            LVM_GETTOOLTIPS => LResult::window(get!(c, ListView.tip)),
            _ => c.default(m),
        })
    }
}
