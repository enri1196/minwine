//! `SysListView32` (D1124): the items and columns, the selection and its
//! notifications, items the parent keeps (LVS_OWNERDATA), the four views,
//! scrolling, the keys, the mouse, check boxes, sorting, custom drawing and
//! the classic look. Where the items are and how the selection moves is
//! `controls::listview`'s; the columns are the header's items (`header.rs`).
//!
//! Label editing, groups, tiles, dragging a rectangle round items and
//! positions the program gives to icons are not here yet.

use crate::ctl::{self, *};
use crate::header as head;
use crate::imports::{self as im, HeapBlock};
use controls::listview::{self as rules, Grid, LVS_ICON, LVS_LIST, LVS_REPORT, LVS_SMALLICON, Move, Select};
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{
    DrawItemStruct, HdItemW, LvColumnW, LvFindInfoW, LvHitTestInfo, LvItemW, NmHdr, NmHeaderW, NmItemActivate,
    NmListView, NmLvCacheHint, NmLvCustomDraw, NmLvDispInfoW, NmLvFindItemW, NmLvKeyDown, Point,
};
use nt_types::{Ptr, SPtr};

/// "SysListView32".
#[rustfmt::skip]
const CLASS: [u16; 14] = [83, 121, 115, 76, 105, 115, 116, 86, 105, 101, 119, 51, 50, 0];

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

/// Each text notification's Unicode code, and its ANSI one.
type Code = (i32, i32);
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
const CLR_NONE: u32 = 0xFFFF_FFFF;
const CDDS_SUBITEM: u32 = 0x2_0000;
const HEADER_ID: u64 = 0;

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// An item. With LVS_OWNERDATA only its state is the list's.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        /// A heap string, LPSTR_TEXTCALLBACK or 0.
        text: u64 = 0,
        /// A heap block of `sub_count` [`Sub`]s: columns 1 and on.
        subs: u64 = 8,
        lparam: u64 = 16,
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
        text: u64 = 0,
        image: i32 = 8,
        _pad: u32 = 12,
    }
}

nt_types::abi_struct! {
    #[layout(size = 200, no_padding)]
    /// The list view's block, reached as the trackbar's is.
    #[repr(C)]
    struct Block {
        common: ControlCommon = 0,
        items: ItemSlots = 32,
        header: u64 = 56,
        /// LVSIL_NORMAL, LVSIL_SMALL and LVSIL_STATE.
        normal: u64 = 64,
        small: u64 = 72,
        states: u64 = 80,
        tip: u64 = 88,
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
        /// The mouse button held (1 left, 2 right), where it went down and
        /// on which item.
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

/// The window and its block.
#[derive(Clone, Copy)]
struct Ctl {
    h: u64,
    b: GuestPtr<Block>,
}

macro_rules! get {
    ($c:expr, $f:ident) => {
        field!($c.b, Block.$f).read()
    };
}

macro_rules! set {
    ($c:expr, $f:ident, $v:expr) => {{
        let v = $v;
        field!($c.b, Block.$f).write(v)
    }};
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

impl Ctl {
    fn new(h: u64) -> Option<Ctl> {
        let b = GuestPtr::new(ctl::block(h));
        (!b.is_null()).then_some(Ctl { h, b })
    }

    /// Still there after the parent was told something?
    fn lives(self) -> bool {
        ctl::block(self.h) == self.b.addr()
    }

    fn items(self) -> Items<Item> {
        Items::new(field!(self.b, Block.items))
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

    fn sub(self, i: i32, sub: i32) -> Option<GuestPtr<Sub>> {
        let x = self.at(i).read();
        (sub > 0 && sub as u32 <= x.sub_count).then(|| GuestPtr::<Sub>::new(x.subs).add(sub as usize - 1))
    }

    fn style(self) -> u32 {
        ctl::style(self.h)
    }

    fn ex(self, bit: u32) -> bool {
        get!(self, ex_style) & bit != 0
    }

    fn view(self) -> u32 {
        get!(self, view)
    }

    fn owner_data(self) -> bool {
        self.style() & LVS_OWNERDATA != 0
    }

    fn header(self) -> u64 {
        get!(self, header)
    }

    fn redraw(self) {
        ctl::redraw(self.h);
    }

    fn redraw_item(self, i: i32) {
        let r = self.grid().rect(i);
        let c = ctl::client(self.h);
        // In the report view a row reaches past its columns.
        ctl::redraw_rect(self.h, if self.view() == LVS_REPORT { Rect { l: c.l, r: c.r, ..r } } else { r });
    }

    // -------------------------------------------------------- notifications

    fn notify(self, nm: u64, code: Code) -> u64 {
        let ansi = common(self.b.addr(), cc::ansi) != 0;
        ctl::notify(self.h, nm, if ansi { code.1 } else { code.0 })
    }

    fn data(self, i: i32) -> u64 {
        if self.valid(i) { field!(self.at(i), Item.lparam).read() } else { 0 }
    }

    /// NMLISTVIEW.
    fn tell(self, code: i32, item: i32, sub: i32, states: (u32, u32), at: (i32, i32)) -> u64 {
        let mut nm = NmListView {
            item,
            sub_item: sub,
            old_state: states.0,
            new_state: states.1,
            changed: if states.0 != states.1 { LVIF_STATE } else { 0 },
            action: Point { x: at.0, y: at.1 },
            lparam: nt_types::narrow(self.data(item)),
            ..NmListView::default()
        };
        ctl::notify(self.h, GuestPtr::of(&mut nm).addr(), code)
    }

    /// NMITEMACTIVATE: LVN_ITEMACTIVATE and the clicks.
    fn tell_click(self, code: i32, item: i32, sub: i32, at: (i32, i32)) -> u64 {
        let keys =
            [(0x12, 1), (0x11, 2), (0x10, 4)].iter().fold(0, |a, &(k, bit)| if ctl::held(k) { a | bit } else { a });
        let mut nm = NmItemActivate {
            item,
            sub_item: sub,
            action: Point { x: at.0, y: at.1 },
            lparam: nt_types::narrow(self.data(item)),
            key_flags: keys,
            ..NmItemActivate::default()
        };
        ctl::notify(self.h, GuestPtr::of(&mut nm).addr(), code)
    }

    /// LVN_GETDISPINFO for what the list leaves to the parent; the answer.
    fn ask(self, item: i32, sub: i32, mask: u32, buffer: u64) -> LvItemW {
        let mut nm = NmLvDispInfoW {
            item: LvItemW {
                mask,
                item,
                sub_item: sub,
                state_mask: if mask & LVIF_STATE != 0 { get!(self, callbacks) } else { 0 },
                text: nt_types::narrow(buffer),
                cch_text_max: if buffer != 0 { CALLBACK_TEXT } else { 0 },
                lparam: nt_types::narrow(self.data(item)),
                ..LvItemW::default()
            },
            ..NmLvDispInfoW::default()
        };
        self.notify(GuestPtr::of(&mut nm).addr(), LVN_GETDISPINFO);
        nm.item
    }

    fn text(self, i: i32, sub: i32) -> Text {
        if !self.valid(i) {
            return Text::stored(0);
        }
        let p = if self.owner_data() {
            TEXT_CALLBACK
        } else if sub == 0 {
            field!(self.at(i), Item.text).read()
        } else {
            self.sub(i, sub).map_or(0, |s| field!(s, Sub.text).read())
        };
        if p != TEXT_CALLBACK {
            return Text::stored(p);
        }
        ctl::ask_text(self.h, |buffer, _| nt_types::wide(self.ask(i, sub, LVIF_TEXT, buffer).text))
    }

    fn image(self, i: i32, sub: i32) -> i32 {
        let own = if self.owner_data() {
            CALLBACK
        } else if sub == 0 {
            field!(self.at(i), Item.image).read()
        } else {
            self.sub(i, sub).map_or(-2, |s| field!(s, Sub.image).read())
        };
        if own == CALLBACK { self.ask(i, sub, LVIF_IMAGE, 0).image } else { own }
    }

    /// The item's state, with the bits LVM_SETCALLBACKMASK leaves to the
    /// parent.
    fn state(self, i: i32) -> u32 {
        let own = field!(self.at(i), Item.state).read();
        let asked = get!(self, callbacks);
        if asked == 0 { own } else { own & !asked | self.ask(i, 0, LVIF_STATE, 0).state & asked }
    }

    // -------------------------------------------------------- layout

    /// The image list the view draws from.
    fn images(self) -> u64 {
        if self.view() == LVS_ICON { get!(self, normal) } else { get!(self, small) }
    }

    fn font_height(self) -> i32 {
        ctl::font_height(self.h, ctl::font(self.b.addr()))
    }

    fn shows_header(self) -> bool {
        self.view() == LVS_REPORT && self.style() & LVS_NOCOLUMNHEADER == 0
    }

    fn grid(self) -> Grid {
        let mut area = ctl::client(self.h);
        let view = self.view();
        if self.shows_header() {
            area.t += head::height(self.header());
        }
        let image = ctl::image_size(self.images());
        let state = if get!(self, states) != 0 { ctl::image_size(get!(self, states)) } else { (0, 0) };
        let text = self.font_height();
        let row = (text + 4).max(image.1 + 1).max(state.1 + 1);
        let item = match view {
            LVS_REPORT => (head::total(self.header()), if get!(self, row) > 0 { get!(self, row) } else { row }),
            LVS_ICON => {
                let (x, y) = (get!(self, spacing_x), get!(self, spacing_y));
                // SM_CXICONSPACING, SM_CYICONSPACING.
                (
                    if x > 0 { x } else { im::GetSystemMetrics(38) },
                    if y > 0 { y } else { im::GetSystemMetrics(39).max(image.1 + 2 * text + 6) },
                )
            }
            _ => (self.item_width(image.0 + state.0), row),
        };
        Grid { view, area, item, count: self.count(), scroll: (get!(self, scroll_x), get!(self, scroll_y)) }
    }

    /// The width of the list and small icon views' items: the widest text.
    /// Of a list the parent keeps, the first items count.
    fn item_width(self, images: i32) -> i32 {
        if get!(self, column) > 0 {
            return get!(self, column);
        }
        if get!(self, measured) == 0 && self.count() > 0 {
            let n = if self.owner_data() { self.count().min(100) } else { self.count() };
            let widest = self.widest(0, n);
            if !self.lives() {
                return 1;
            }
            set!(self, measured, widest + 10);
        }
        get!(self, measured).max(40) + images
    }

    /// The widest text of a column in the first `n` items.
    fn widest(self, sub: i32, n: i32) -> i32 {
        let font = ctl::font(self.b.addr());
        let hdc = im::GetDC(self.h);
        let old = im::SelectObject(hdc, font);
        let mut widest = 0;
        for i in 0..n {
            let t = self.text(i, sub);
            if !self.lives() {
                break;
            }
            let mut size = [0i32; 2];
            if t.n > 0 {
                im::GetTextExtentPoint32W(hdc, t.at, t.n as i32, GuestPtr::of(&mut size).addr());
            }
            widest = widest.max(size[0]);
        }
        im::SelectObject(hdc, old);
        im::ReleaseDC(self.h, hdc);
        widest
    }

    /// The header in its place, the scrolling where the items reach, and
    /// the scroll bars with it.
    fn settle(self) {
        let header = self.header();
        for _ in 0..2 {
            let g = self.grid();
            if !self.lives() {
                return;
            }
            let (x, y) = g.clamp(g.scroll);
            set!(self, scroll_x, x);
            set!(self, scroll_y, y);
            if self.shows_header() {
                let (w, hh) = (g.item.0.max(g.area.width()), g.area.t);
                im::SetWindowPos(header, 0, -x, 0, w + x, hh, 0x14);
            }
            let before = ctl::client(self.h);
            if self.style() & LVS_NOSCROLL == 0 {
                let (all, page) = (g.extent(), g.whole());
                let (w, hh) = (g.area.width(), g.area.height());
                match g.view {
                    LVS_REPORT => {
                        ctl::set_scroll(self.h, VERT, g.count, page.1, y / g.item.1.max(1));
                        ctl::set_scroll(self.h, HORZ, all.0, w, x);
                    }
                    LVS_LIST => {
                        let columns = (g.count + page.1 - 1) / page.1;
                        ctl::set_scroll(self.h, VERT, 0, 0, 0);
                        ctl::set_scroll(self.h, HORZ, columns, page.0, x / g.item.0.max(1));
                    }
                    _ => {
                        ctl::set_scroll(self.h, VERT, all.1, hh, y);
                        ctl::set_scroll(self.h, HORZ, 0, 0, 0);
                    }
                }
            }
            if ctl::client(self.h) == before {
                break;
            }
        }
    }

    fn scroll_to(self, to: (i32, i32)) {
        let was = (get!(self, scroll_x), get!(self, scroll_y));
        set!(self, scroll_x, to.0);
        set!(self, scroll_y, to.1);
        self.settle();
        if self.lives() && was != (get!(self, scroll_x), get!(self, scroll_y)) {
            self.redraw();
        }
    }

    fn scroll(self, bar: i32, wp: u64) {
        let g = self.grid();
        let (x, y) = g.scroll;
        let (at, unit, page) = match (g.view, bar) {
            (LVS_REPORT, VERT) => (y, g.item.1, g.whole().1),
            (LVS_LIST, HORZ) => (x, g.item.0, g.whole().0),
            (_, VERT) => (y, 1, g.area.height()),
            _ => (x, 1, g.area.width()),
        };
        // One arrow click on a bar counted in pixels.
        let line = if unit == 1 { 16 } else { 1 };
        let Some(to) = ctl::scrolled(self.h, bar, wp, at / unit.max(1), line, page) else { return };
        let to = to.saturating_mul(unit).max(0);
        self.scroll_to(if bar == VERT { (x, to) } else { (to, y) });
    }

    fn ensure_visible(self, i: i32, whole: bool) {
        self.settle();
        if self.lives() && self.valid(i) {
            self.scroll_to(self.grid().show(i, whole));
        }
    }

    /// Where the parts of item `i`, in column `sub`, are.
    fn parts(self, g: &Grid, i: i32, sub: i32, text: &Text) -> Parts {
        let bounds = g.rect(i);
        let width = |s: &Text| ctl::extent(self.h, ctl::font(self.b.addr()), s.at, s.n).0;
        let image = ctl::image_size(self.images());
        if g.view == LVS_ICON {
            let icon_w = image.0.max(1);
            let l = bounds.l + (bounds.width() - icon_w) / 2;
            let icon = Rect { l, t: bounds.t + 2, r: l + icon_w, b: bounds.t + 2 + image.1 };
            let label = Rect { l: bounds.l + 1, t: icon.b + 4, r: bounds.r - 1, b: bounds.b };
            let line = self.font_height();
            let w = width(text);
            let lines = if w <= label.width() || self.style() & LVS_NOLABELWRAP != 0 { 1 } else { 2 };
            let w = (w + 4).min(label.width());
            let x = label.l + (label.width() - w) / 2;
            let text = Rect { l: x, t: label.t, r: x + w, b: label.t + lines * line };
            let state = ctl::image_size(get!(self, states));
            let state = Rect { l: icon.l - state.0, t: icon.b - state.1, r: icon.l, b: icon.b };
            return Parts { bounds, state, icon, label, text };
        }
        let mut cell = bounds;
        if g.view == LVS_REPORT {
            let (l, r) = head::span(self.header(), sub);
            cell = Rect { l: bounds.l + l, r: bounds.l + r, ..bounds };
        }
        let mut x = cell.l + if sub == 0 { 2 + field!(self.at(i), Item.indent).read().max(0) * image.0 } else { 0 };
        let mut take = |w: i32| {
            let r = Rect { l: x.min(cell.r), r: (x + w).min(cell.r), ..cell };
            x += w;
            r
        };
        let state = take(if sub == 0 { ctl::image_size(get!(self, states)).0 } else { 0 });
        let images = sub == 0 || self.ex(LVS_EX_SUBITEMIMAGES);
        let icon = take(if images { image.0 } else { 0 });
        let label = Rect { l: x.min(cell.r), ..cell };
        let used = Rect { r: (x + width(text) + 8).min(cell.r).max(label.l), ..label };
        Parts { bounds: if g.view == LVS_REPORT { cell } else { bounds }, state, icon, label, text: used }
    }

    /// What is at a point: the item, its column and LVHT_*. `any` finds the
    /// columns after the first too.
    fn hit(self, pt: (i32, i32), any: bool) -> (i32, i32, u32) {
        let g = self.grid();
        let c = ctl::client(self.h);
        let outside = [(pt.1 < g.area.t, 0x8), (pt.1 >= c.b, 0x10), (pt.0 >= c.r, 0x20), (pt.0 < c.l, 0x40)]
            .into_iter()
            .fold(0, |a, (out, bit)| if out { a | bit } else { a });
        if outside != 0 {
            return (-1, 0, outside);
        }
        let Some(i) = g.at(pt.0, pt.1) else { return (-1, 0, LVHT_NOWHERE) };
        let mut sub = 0;
        if g.view == LVS_REPORT {
            let x = pt.0 + g.scroll.0;
            let column = head::shown(self.header()).map(|(j, _)| j).find(|&j| {
                let (l, r) = head::span(self.header(), j);
                x >= l && x < r
            });
            let Some(j) = column else { return (-1, 0, LVHT_NOWHERE) };
            sub = j;
        }
        let text = self.text(i, sub);
        if !self.lives() || !self.valid(i) {
            return (-1, 0, LVHT_NOWHERE);
        }
        let p = self.parts(&g, i, sub, &text);
        let within = |r: Rect| pt.0 >= r.l && pt.0 < r.r && pt.1 >= r.t && pt.1 < r.b;
        let full = any || self.ex(LVS_EX_FULLROWSELECT) || self.style() & LVS_OWNERDRAWFIXED != 0;
        if within(p.icon) {
            (i, sub, LVHT_ONITEMICON)
        } else if within(p.state) && !p.state.is_empty() {
            (i, sub, LVHT_ONITEMSTATEICON)
        } else if (sub == 0 && within(p.text)) || full && g.view == LVS_REPORT {
            (i, sub, LVHT_ONITEMLABEL)
        } else {
            (-1, 0, LVHT_NOWHERE)
        }
    }

    // -------------------------------------------------------- the selection

    /// Change the bits `mask` of item `i`'s state: LVN_ITEMCHANGING, which
    /// may refuse, and LVN_ITEMCHANGED. False when the list is gone.
    fn change(self, i: i32, mask: u32, to: u32) -> bool {
        let old = field!(self.at(i), Item.state).read();
        let new = old & !mask | to & mask;
        if new == old {
            return true;
        }
        if new & !old & LVIS_SELECTED != 0 && self.style() & LVS_SINGLESEL != 0 && !self.clear(i) {
            return false;
        }
        if new & !old & LVIS_FOCUSED != 0 {
            let had = get!(self, focus);
            if had != i && self.valid(had) && !self.change(had, LVIS_FOCUSED, 0) {
                return false;
            }
        }
        if !self.valid(i) {
            return self.lives();
        }
        if !self.owner_data() && self.tell(LVN_ITEMCHANGING, i, 0, (old, new), (0, 0)) as u32 != 0 {
            return self.lives();
        }
        if !self.lives() || !self.valid(i) {
            return false;
        }
        field!(self.at(i), Item.state).write(new);
        match (old & LVIS_SELECTED != 0, new & LVIS_SELECTED != 0) {
            (false, true) => set!(self, selected, get!(self, selected) + 1),
            (true, false) => set!(self, selected, get!(self, selected) - 1),
            _ => {}
        }
        if new & LVIS_FOCUSED != 0 {
            set!(self, focus, i);
        } else if old & LVIS_FOCUSED != 0 && get!(self, focus) == i {
            set!(self, focus, -1);
        }
        self.redraw_item(i);
        self.tell(LVN_ITEMCHANGED, i, 0, (old, new), (0, 0));
        self.lives()
    }

    /// Every selected item but `keep` out of the selection.
    fn clear(self, keep: i32) -> bool {
        let mut i = 0;
        while i < self.count() && get!(self, selected) > 0 {
            if i != keep
                && field!(self.at(i), Item.state).read() & LVIS_SELECTED != 0
                && !self.change(i, LVIS_SELECTED, 0)
            {
                return false;
            }
            i += 1;
        }
        true
    }

    /// A click or a key that reached item `i`.
    fn select(self, i: i32, how: Select) {
        const BOTH: u32 = LVIS_SELECTED | LVIS_FOCUSED;
        let mut mark = i;
        let lives = match how {
            Select::Only => self.clear(i) && self.valid(i) && self.change(i, BOTH, BOTH),
            Select::Toggle => {
                let to = !field!(self.at(i), Item.state).read() & LVIS_SELECTED;
                self.change(i, BOTH, to | LVIS_FOCUSED)
            }
            Select::Keep => self.change(i, LVIS_FOCUSED, LVIS_FOCUSED),
            Select::Range => {
                mark = get!(self, mark).clamp(0, self.count() - 1);
                let (from, to) = (mark.min(i), mark.max(i));
                let mut j = 0;
                while j < self.count() {
                    let inside = j >= from && j <= to;
                    if !self.change(j, LVIS_SELECTED, if inside { LVIS_SELECTED } else { 0 }) {
                        return;
                    }
                    j += 1;
                }
                self.valid(i) && self.change(i, LVIS_FOCUSED, LVIS_FOCUSED)
            }
        };
        if lives && how != Select::Keep {
            set!(self, mark, mark);
        }
    }

    fn toggle_check(self, i: i32) {
        let checked = field!(self.at(i), Item.state).read() & LVIS_STATEIMAGEMASK == 2 << 12;
        self.change(i, LVIS_STATEIMAGEMASK, if checked { 1 << 12 } else { 2 << 12 });
    }

    // -------------------------------------------------------- items

    /// The further columns' places up to `sub`.
    fn make_sub(self, i: i32, sub: i32) -> Option<GuestPtr<Sub>> {
        let at = self.at(i);
        let have = field!(at, Item.sub_count).read();
        if sub as u32 > have {
            let want = (sub as u32).max(head::count(self.header()) as u32 - 1);
            let size = size_of::<Sub>() as u64;
            let new = HeapBlock::new_zeroed(u64::from(want) * size)?;
            let old = HeapBlock::from_raw(field!(at, Item.subs).read());
            if let Some(old) = &old {
                ptr::copy(new.addr(), old.addr(), u64::from(have) * size);
            }
            field!(at, Item.subs).write(new.into_raw());
            field!(at, Item.sub_count).write(want);
        }
        self.sub(i, sub)
    }

    /// Set what `mask` names, but the state, from a program's LVITEM.
    fn assign(self, i: i32, sub: i32, p: GuestPtr<LvItemW>, ansi: bool) -> bool {
        let mask = field!(p, LvItemW.mask).read();
        let at = self.at(i);
        let (text, image) = if sub == 0 {
            (field!(at, Item.text), field!(at, Item.image))
        } else {
            let Some(s) = self.make_sub(i, sub) else { return false };
            (field!(s, Sub.text), field!(s, Sub.image))
        };
        if mask & LVIF_TEXT != 0 {
            let from = nt_types::wide(field!(p, LvItemW.text).read());
            ctl::free_text(text.read());
            text.write(if from as u32 == u32::MAX { TEXT_CALLBACK } else { ctl::dup(from, ansi) });
            set!(self, measured, 0);
        }
        if mask & LVIF_IMAGE != 0 {
            image.write(field!(p, LvItemW.image).read());
        }
        if sub == 0 && mask & LVIF_PARAM != 0 {
            field!(at, Item.lparam).write(nt_types::wide_s(field!(p, LvItemW.lparam).read()));
        }
        if sub == 0 && mask & LVIF_INDENT != 0 {
            field!(at, Item.indent).write(field!(p, LvItemW.indent).read());
        }
        if sub == 0 && mask & LVIF_GROUPID != 0 {
            field!(at, Item.group).write(field!(p, LvItemW.group_id).read());
        }
        true
    }

    /// LVM_INSERTITEM.
    fn insert(self, p: u64, ansi: bool) -> i32 {
        let p = GuestPtr::<LvItemW>::new(p);
        if p.is_null() || self.owner_data() || field!(p, LvItemW.sub_item).read() != 0 {
            return -1;
        }
        let asked = field!(p, LvItemW.item).read();
        let mask = field!(p, LvItemW.mask).read();
        if asked < 0 {
            return -1;
        }
        // The item is made at the end, so that sorting can ask for its text.
        let last = self.count();
        if self.items().insert(last as usize).is_none() {
            return -1;
        }
        field!(self.at(last), Item.image).write(if self.images() == 0 { 0 } else { -2 });
        self.assign(last, 0, p, ansi);
        if self.ex(LVS_EX_CHECKBOXES) {
            field!(self.at(last), Item.state).write(1 << 12);
        }
        let sort = self.style() & (LVS_SORTASCENDING | LVS_SORTDESCENDING);
        let at = if sort != 0 && mask & LVIF_TEXT != 0 { self.sorted_place(last, sort) } else { asked.min(last) };
        if !self.lives() || self.count() != last + 1 {
            return -1;
        }
        self.items().shift(last as usize, at as usize);
        for f in [field!(self.b, Block.focus), field!(self.b, Block.mark)] {
            if f.read() >= at {
                f.write(f.read() + 1);
            }
        }
        self.redraw();
        self.tell(LVN_INSERTITEM, at, 0, (0, 0), (0, 0));
        if mask & LVIF_STATE != 0 && self.lives() && self.valid(at) {
            self.change(at, field!(p, LvItemW.state_mask).read(), field!(p, LvItemW.state).read());
        }
        at
    }

    /// Where the sorting styles put the last item, by its text.
    fn sorted_place(self, last: i32, sort: u32) -> i32 {
        let text = self.text(last, 0);
        let (mut lo, mut hi) = (0, last);
        while lo < hi && self.lives() {
            let mid = (lo + hi) / 2;
            let order = im::lstrcmpiW(self.text(mid, 0).at, text.at);
            if if sort & LVS_SORTASCENDING != 0 { order <= 0 } else { order >= 0 } { lo = mid + 1 } else { hi = mid }
        }
        lo
    }

    fn free_item(self, i: i32) {
        let x = self.at(i).read();
        ctl::free_text(x.text);
        if let Some(subs) = HeapBlock::from_raw(x.subs) {
            for k in 0..x.sub_count as usize {
                ctl::free_text(field!(GuestPtr::<Sub>::new(subs.addr()).add(k), Sub.text).read());
            }
        }
    }

    fn delete(self, i: i32) -> bool {
        if !self.valid(i) {
            return false;
        }
        self.tell(LVN_DELETEITEM, i, 0, (0, 0), (0, 0));
        if !self.lives() || !self.valid(i) {
            return false;
        }
        if field!(self.at(i), Item.state).read() & LVIS_SELECTED != 0 {
            set!(self, selected, get!(self, selected) - 1);
        }
        self.free_item(i);
        self.items().remove(i as usize);
        set!(self, measured, 0);
        for f in [field!(self.b, Block.focus), field!(self.b, Block.mark)] {
            let v = f.read();
            f.write(if v > i {
                v - 1
            } else if v == i {
                -1
            } else {
                v
            });
        }
        // The focus goes to the item that takes the place.
        if get!(self, focus) < 0 && self.count() > 0 {
            let to = i.min(self.count() - 1);
            set!(self, focus, to);
            let s = field!(self.at(to), Item.state);
            s.write(s.read() | LVIS_FOCUSED);
        }
        self.redraw();
        true
    }

    /// Every item out. LVN_DELETEALLITEMS' answer 1 stops the rest being
    /// told one by one (Learn).
    fn delete_all(self) {
        let quiet = self.owner_data() || self.tell(LVN_DELETEALLITEMS, -1, 0, (0, 0), (0, 0)) as u32 != 0;
        while self.lives() && self.count() > 0 {
            let last = self.count() - 1;
            if !quiet {
                self.tell(LVN_DELETEITEM, last, 0, (0, 0), (0, 0));
                if !self.lives() || !self.valid(last) {
                    return;
                }
            }
            self.free_item(last);
            self.items().remove(last as usize);
        }
        if !self.lives() {
            return;
        }
        self.items().clear();
        set!(self, focus, -1);
        set!(self, mark, -1);
        set!(self, selected, 0);
        set!(self, measured, 0);
        set!(self, scroll_x, 0);
        set!(self, scroll_y, 0);
        self.redraw();
    }

    /// LVM_SETITEMCOUNT with LVS_OWNERDATA: so many items the parent keeps.
    fn set_count(self, n: i32) {
        let all = self.items();
        while self.count() > n.max(0) {
            let last = self.count() - 1;
            if field!(self.at(last), Item.state).read() & LVIS_SELECTED != 0 {
                set!(self, selected, get!(self, selected) - 1);
            }
            all.remove(last as usize);
        }
        while self.count() < n {
            if all.insert(usize::MAX).is_none() {
                break;
            }
        }
        for f in [field!(self.b, Block.focus), field!(self.b, Block.mark)] {
            if f.read() >= self.count() {
                f.write(-1);
            }
        }
        set!(self, measured, 0);
    }

    /// LVM_GETITEM.
    fn read_item(self, p: u64, ansi: bool) -> bool {
        let p = GuestPtr::<LvItemW>::new(p);
        if p.is_null() {
            return false;
        }
        let (i, sub) = (field!(p, LvItemW.item).read(), field!(p, LvItemW.sub_item).read());
        if !self.valid(i) || sub < 0 {
            return false;
        }
        let mask = field!(p, LvItemW.mask).read();
        if mask & LVIF_TEXT != 0 {
            let t = self.text(i, sub);
            ctl::put(
                nt_types::wide(field!(p, LvItemW.text).read()),
                field!(p, LvItemW.cch_text_max).read(),
                t.at,
                ansi,
            );
        }
        if mask & LVIF_IMAGE != 0 {
            field!(p, LvItemW.image).write(self.image(i, sub));
        }
        if !self.lives() || !self.valid(i) {
            return false;
        }
        let x = self.at(i).read();
        if mask & LVIF_PARAM != 0 {
            field!(p, LvItemW.lparam).write(nt_types::narrow(x.lparam));
        }
        if mask & LVIF_INDENT != 0 {
            field!(p, LvItemW.indent).write(x.indent);
        }
        if mask & LVIF_GROUPID != 0 {
            field!(p, LvItemW.group_id).write(x.group);
        }
        if mask & LVIF_STATE != 0 {
            let bits = field!(p, LvItemW.state_mask).read();
            field!(p, LvItemW.state).write(if sub == 0 { self.state(i) & bits } else { 0 });
        }
        true
    }

    /// LVM_SETITEM.
    fn write_item(self, p: u64, ansi: bool) -> bool {
        let p = GuestPtr::<LvItemW>::new(p);
        if p.is_null() || self.owner_data() {
            return false;
        }
        let (i, sub) = (field!(p, LvItemW.item).read(), field!(p, LvItemW.sub_item).read());
        if !self.valid(i) || sub < 0 || sub > 0 && sub >= head::count(self.header()) || !self.assign(i, sub, p, ansi) {
            return false;
        }
        if field!(p, LvItemW.mask).read() & LVIF_STATE != 0 && sub == 0 {
            self.change(i, field!(p, LvItemW.state_mask).read(), field!(p, LvItemW.state).read());
        }
        if self.lives() && self.valid(i) {
            self.redraw_item(i);
        }
        true
    }

    /// LVM_SETITEMSTATE: `i` -1 is every item (Learn).
    fn set_states(self, i: i32, p: u64) -> bool {
        let p = GuestPtr::<LvItemW>::new(p);
        let (mask, to) = (field!(p, LvItemW.state_mask).read(), field!(p, LvItemW.state).read());
        if i != -1 {
            return self.valid(i) && self.change(i, mask, to);
        }
        let mut j = 0;
        while j < self.count() {
            if !self.change(j, mask, to) {
                return false;
            }
            j += 1;
        }
        true
    }

    /// LVM_SORTITEMS (`by_index` false) and LVM_SORTITEMSEX.
    fn sort(self, extra: u64, compare: u64, by_index: bool) -> bool {
        if self.owner_data() || compare == 0 {
            return false;
        }
        let n = self.count();
        let key = |i: u32| if by_index { u64::from(i) } else { self.data(i as i32) };
        let after = |a, b| self.lives() && ptr::call3(compare, key(a), key(b), extra) as u32 as i32 > 0;
        let Some((_own, order)) = ctl::sorted(n as usize, after) else { return false };
        if !self.lives() || self.count() != n {
            return false;
        }
        let size = size_of::<Item>() as u64;
        let Some(copy) = HeapBlock::new(size * n.max(1) as u64) else { return false };
        ptr::copy(copy.addr(), self.items().base(), size * n as u64);
        let (focus, mark) = (get!(self, focus), get!(self, mark));
        for (to, from) in order.iter().enumerate() {
            self.at(to as i32).write(GuestPtr::<Item>::new(copy.addr()).add(from as usize).read());
            if from as i32 == focus {
                set!(self, focus, to as i32);
            }
            if from as i32 == mark {
                set!(self, mark, to as i32);
            }
        }
        self.redraw();
        true
    }

    // -------------------------------------------------------- queries

    /// LVM_GETNEXTITEM.
    fn next_item(self, from: i32, flags: u32) -> i32 {
        let bits = flags & 0xF;
        let wanted = |i: i32| bits == 0 || field!(self.at(i), Item.state).read() & bits == bits;
        if bits & LVIS_FOCUSED != 0 && flags & 0xF20 == 0 {
            let f = get!(self, focus);
            return if f > from && self.valid(f) && wanted(f) { f } else { -1 };
        }
        if bits & LVIS_SELECTED != 0 && get!(self, selected) == 0 && get!(self, callbacks) == 0 {
            return -1;
        }
        let key = match flags & 0xF00 {
            0x100 => Some(Move::Up),
            0x200 => Some(Move::Down),
            0x400 => Some(Move::Left),
            0x800 => Some(Move::Right),
            _ => None,
        };
        let g = self.grid();
        let mut i = from;
        loop {
            i = match key {
                Some(k) => {
                    let to = g.step(i, k);
                    if to == i {
                        return -1;
                    }
                    to
                }
                // LVNI_PREVIOUS.
                None if flags & 0x20 != 0 => (if i < 0 { self.count() } else { i }) - 1,
                None => i.saturating_add(1),
            };
            if !self.valid(i) {
                return -1;
            }
            if wanted(i) {
                return i;
            }
        }
    }

    /// LVM_FINDITEM.
    fn find(self, from: i32, p: u64, ansi: bool) -> i32 {
        let f = GuestPtr::<LvFindInfoW>::new(p).read();
        const PARAM: u32 = 0x1;
        const STRING: u32 = 0x2;
        const PARTIAL: u32 = 0x8;
        const WRAP: u32 = 0x20;
        if self.owner_data() {
            let mut nm = NmLvFindItemW { start: from.saturating_add(1).max(0), find: f, ..NmLvFindItemW::default() };
            return self.notify(GuestPtr::of(&mut nm).addr(), LVN_ODFINDITEM) as u32 as i32;
        }
        let want = HeapBlock::from_raw(if f.flags & (STRING | PARTIAL | 0x4) != 0 {
            ctl::dup(nt_types::wide(f.text), ansi)
        } else {
            0
        });
        let data = nt_types::wide_s(f.lparam);
        let n = self.count();
        let first = from.saturating_add(1).clamp(0, n);
        let again = if f.flags & WRAP != 0 { first } else { 0 };
        for i in (first..n).chain(0..again) {
            let found = if f.flags & PARAM != 0 {
                self.data(i) == data
            } else {
                let Some(want) = &want else { return -1 };
                let t = self.text(i, 0);
                if !self.lives() || !self.valid(i) {
                    return -1;
                }
                starts_with(&t, want.addr(), f.flags & (PARTIAL | 0x4) != 0)
            };
            if found {
                return i;
            }
        }
        -1
    }

    // -------------------------------------------------------- columns

    /// LVM_INSERTCOLUMN and LVM_SETCOLUMN: the header's item from LVCOLUMN.
    fn write_column(self, i: i32, p: u64, ansi: bool, insert: bool) -> i32 {
        let p = GuestPtr::<LvColumnW>::new(p);
        if p.is_null() {
            return -1;
        }
        let mask = field!(p, LvColumnW.mask).read();
        let had = head::item(self.header(), i).filter(|_| !insert);
        let mut hd = HdItemW::default();
        if mask & LVCF_FMT != 0 || insert {
            let format = if mask & LVCF_FMT != 0 { field!(p, LvColumnW.fmt).read() } else { 0 };
            // Column 0's text is at its left (Learn).
            let format = if i == 0 { format & !LVCFMT_JUSTIFYMASK } else { format };
            let shown = mask & LVCF_TEXT != 0 || had.is_some_and(|x| x.format & head::HDF_STRING != 0);
            hd.fmt = format | if shown { head::HDF_STRING } else { 0 };
            hd.mask |= head::HDI_FORMAT;
        }
        if mask & LVCF_WIDTH != 0 || insert {
            hd.cxy = if mask & LVCF_WIDTH != 0 { field!(p, LvColumnW.cx).read() } else { 10 };
            hd.mask |= head::HDI_WIDTH;
        }
        let text = HeapBlock::from_raw(if mask & LVCF_TEXT != 0 {
            ctl::dup(nt_types::wide(field!(p, LvColumnW.text).read()), ansi)
        } else {
            0
        });
        if let Some(t) = &text {
            hd.text = nt_types::narrow(t.addr());
            hd.mask |= head::HDI_TEXT;
        }
        if mask & LVCF_IMAGE != 0 {
            hd.image = field!(p, LvColumnW.image).read();
            hd.fmt |= head::HDF_IMAGE;
            hd.mask |= head::HDI_IMAGE;
        }
        if mask & LVCF_ORDER != 0 {
            hd.order = field!(p, LvColumnW.order).read();
            hd.mask |= head::HDI_ORDER;
        }
        let m = if insert { head::HDM_INSERTITEMW } else { head::HDM_SETITEMW };
        let at = im::SendMessageW(self.header(), m, i as i64 as u64, GuestPtr::of(&mut hd).addr()) as u32 as i32;
        if !self.lives() {
            return -1;
        }
        if insert && at > 0 {
            self.shift_subs(at, true);
        }
        self.settle();
        self.redraw();
        at
    }

    /// Make or close the place of column `sub` in every item.
    fn shift_subs(self, sub: i32, open: bool) {
        for i in 0..self.count() {
            let n = field!(self.at(i), Item.sub_count).read();
            if sub as u32 > n {
                continue;
            }
            if open && self.make_sub(i, n as i32 + 1).is_none() {
                continue;
            }
            let x = self.at(i).read();
            let place = |k: i32| GuestPtr::<Sub>::new(x.subs).add(k as usize - 1);
            let last = x.sub_count as i32;
            if !open {
                ctl::free_text(field!(place(sub), Sub.text).read());
            }
            let empty = Sub { text: 0, image: 0, _pad: 0 };
            if open {
                (sub..last).rev().for_each(|k| place(k + 1).write(place(k).read()));
                place(sub).write(empty);
            } else {
                (sub..last).for_each(|k| place(k).write(place(k + 1).read()));
                place(last).write(empty);
            }
        }
    }

    fn read_column(self, i: i32, p: u64, ansi: bool) -> bool {
        let Some(x) = head::item(self.header(), i) else { return false };
        let p = GuestPtr::<LvColumnW>::new(p);
        let mask = field!(p, LvColumnW.mask).read();
        if mask & LVCF_FMT != 0 {
            field!(p, LvColumnW.fmt).write(x.format & !head::HDF_STRING);
        }
        if mask & LVCF_WIDTH != 0 {
            field!(p, LvColumnW.cx).write(x.width);
        }
        if mask & LVCF_TEXT != 0 {
            let to = nt_types::wide(field!(p, LvColumnW.text).read());
            ctl::put(to, field!(p, LvColumnW.cch_text_max).read(), head::text(self.header(), i).at, ansi);
        }
        if mask & LVCF_SUBITEM != 0 {
            field!(p, LvColumnW.sub_item).write(i);
        }
        if mask & LVCF_IMAGE != 0 {
            field!(p, LvColumnW.image).write(x.image);
        }
        if mask & LVCF_ORDER != 0 {
            field!(p, LvColumnW.order).write(x.order);
        }
        true
    }

    fn delete_column(self, i: i32) -> bool {
        if im::SendMessageW(self.header(), head::HDM_DELETEITEM, i as i64 as u64, 0) == 0 || !self.lives() {
            return false;
        }
        if i > 0 {
            self.shift_subs(i, false);
        }
        self.settle();
        self.redraw();
        true
    }

    /// LVM_SETCOLUMNWIDTH: pixels, LVSCW_AUTOSIZE (-1) for the items' widest
    /// text, or LVSCW_AUTOSIZE_USEHEADER (-2) for the header's too, which in
    /// the last column is the rest of the width (Learn).
    fn set_column_width(self, i: i32, asked: i32) -> bool {
        if self.view() != LVS_REPORT {
            if asked <= 0 {
                return false;
            }
            set!(self, column, asked);
            self.settle();
            self.redraw();
            return true;
        }
        let Some(x) = head::item(self.header(), i) else { return false };
        let mut width = asked;
        if asked < 0 {
            let image = ctl::image_size(get!(self, small)).0;
            let state = ctl::image_size(get!(self, states)).0;
            let n = if self.owner_data() { self.count().min(100) } else { self.count() };
            width = self.widest(i, n) + if i == 0 { 10 + image + state } else { 12 };
            if !self.lives() {
                return false;
            }
        }
        if asked == -2 {
            let t = head::text(self.header(), i);
            width = width.max(ctl::extent(self.h, ctl::font(self.b.addr()), t.at, t.n).0 + 14);
            if x.order == head::count(self.header()) - 1 {
                width = width.max(ctl::client(self.h).width() - (head::total(self.header()) - x.width));
            }
        }
        let mut hd = HdItemW { mask: head::HDI_WIDTH, cxy: width.max(0), ..HdItemW::default() };
        im::SendMessageW(self.header(), head::HDM_SETITEMW, i as u32 as u64, GuestPtr::of(&mut hd).addr());
        true
    }

    /// The header's notifications: the list follows them, and its parent
    /// gets them (Learn).
    fn header_told(self, wp: u64, lp: u64) -> u64 {
        let nm = GuestPtr::<NmHeaderW>::new(lp);
        let hdr = GuestPtr::<NmHdr>::new(lp);
        if nt_types::wide_s(field!(hdr, NmHdr.hwnd_from).read()) != self.header() {
            return ctl::forward(self.h, WM_NOTIFY, wp, lp);
        }
        let code = field!(hdr, NmHdr.code).read() as i32;
        let is = |c: (i32, i32)| code == c.0 || code == c.1;
        let answer = ctl::forward(self.h, WM_NOTIFY, wp, lp);
        if !self.lives() {
            return answer;
        }
        if is(head::HDN_ITEMCHANGED) {
            self.settle();
            self.redraw();
        } else if is(head::HDN_ITEMCLICK) {
            let i = field!(nm, NmHeaderW.item).read();
            self.tell(LVN_COLUMNCLICK, -1, i, (0, 0), (0, 0));
        } else if is(head::HDN_DIVIDERDBLCLICK) {
            self.set_column_width(field!(nm, NmHeaderW.item).read(), -1);
        }
        answer
    }

    // -------------------------------------------------------- keys and the mouse

    fn key(self, vk: u64) {
        let i = get!(self, focus);
        let (ctrl, shift) = (ctl::held(0x11), ctl::held(0x10));
        let to = match vk {
            0x21 => Move::PageUp,
            0x22 => Move::PageDown,
            0x23 => Move::End,
            0x24 => Move::Home,
            0x25 => Move::Left,
            0x26 => Move::Up,
            0x27 => Move::Right,
            0x28 => Move::Down,
            0x20 if self.valid(i) => {
                if self.ex(LVS_EX_CHECKBOXES) {
                    self.toggle_check(i);
                } else {
                    self.select(i, if ctrl { Select::Toggle } else { Select::Only });
                }
                return;
            }
            0x0D => {
                ctl::notify_code(self.h, NM_RETURN);
                if self.lives() && get!(self, selected) > 0 {
                    self.tell_click(LVN_ITEMACTIVATE, get!(self, focus), 0, (0, 0));
                }
                return;
            }
            _ => return,
        };
        let g = self.grid();
        if g.view == LVS_REPORT && matches!(to, Move::Left | Move::Right) {
            self.scroll(HORZ, u64::from(to == Move::Right));
            return;
        }
        let to = g.step(i, to);
        if self.valid(to) {
            self.select(to, rules::moved(ctrl, shift, self.style() & LVS_SINGLESEL != 0));
            if self.lives() {
                self.ensure_visible(to, true);
            }
        }
    }

    /// A typed character goes to the next item that begins with it.
    fn typed(self, c: u16) {
        let from = get!(self, focus);
        let mut s = [c, 0];
        let at = GuestPtr::of(&mut s).addr();
        let n = self.count();
        for k in 1..=n {
            let i = (from.max(-1) + k).rem_euclid(n);
            let t = self.text(i, 0);
            if !self.lives() || !self.valid(i) {
                return;
            }
            if starts_with(&t, at, true) {
                self.select(i, Select::Only);
                if self.lives() {
                    self.ensure_visible(i, true);
                }
                return;
            }
        }
    }

    fn press(self, button: u32, pt: (i32, i32)) {
        if im::GetFocus() != self.h {
            im::SetFocus(self.h);
        }
        if !self.lives() {
            return;
        }
        let (i, sub, what) = self.hit(pt, false);
        if button == 1 && what == LVHT_ONITEMSTATEICON && self.ex(LVS_EX_CHECKBOXES) {
            self.toggle_check(i);
            if self.lives() {
                self.tell_click(NM_CLICK, i, sub, pt);
            }
            return;
        }
        set!(self, button, button);
        set!(self, press_x, pt.0);
        set!(self, press_y, pt.1);
        set!(self, pressed, i);
        set!(self, pending, 0);
        im::SetCapture(self.h);
        let (ctrl, shift) = (ctl::held(0x11), ctl::held(0x10));
        if i < 0 {
            if !ctrl && !shift {
                self.clear(-1);
            }
            return;
        }
        let how = rules::click(ctrl, shift, self.style() & LVS_SINGLESEL != 0);
        let selected = field!(self.at(i), Item.state).read() & LVIS_SELECTED != 0;
        if how == Select::Only && selected && get!(self, selected) > 1 {
            // Several items may be about to be dragged.
            set!(self, pending, u32::from(button == 1));
            self.select(i, Select::Keep);
        } else if button == 1 || !selected {
            self.select(i, how);
        }
    }

    fn drag(self, pt: (i32, i32)) {
        let from = (get!(self, press_x), get!(self, press_y));
        let (button, i) = (get!(self, button), get!(self, pressed));
        if button == 0 || !self.valid(i) || !ctl::dragged(from, pt) {
            return;
        }
        set!(self, button, 0);
        im::ReleaseCapture();
        self.tell(if button == 1 { LVN_BEGINDRAG } else { LVN_BEGINRDRAG }, i, 0, (0, 0), from);
    }

    fn release(self, button: u32, pt: (i32, i32)) {
        if get!(self, button) != button {
            return;
        }
        set!(self, button, 0);
        im::ReleaseCapture();
        let i = get!(self, pressed);
        if get!(self, pending) != 0 && self.valid(i) {
            self.select(i, Select::Only);
            if !self.lives() {
                return;
            }
        }
        let (i, sub, _) = self.hit(pt, true);
        self.tell_click(if button == 1 { NM_CLICK } else { NM_RCLICK }, i, sub, pt);
        if button == 1 && i >= 0 && self.lives() && self.ex(LVS_EX_ONECLICKACTIVATE) {
            self.tell_click(LVN_ITEMACTIVATE, i, sub, pt);
        }
    }

    fn double(self, m: u32, pt: (i32, i32)) {
        let (i, sub, _) = self.hit(pt, true);
        self.tell_click(if m == WM_LBUTTONDBLCLK { NM_DBLCLK } else { NM_RDBLCLK }, i, sub, pt);
        let on = self.lives() && self.hit(pt, false).2 & LVHT_ONITEM != 0;
        if on && m == WM_LBUTTONDBLCLK && !self.ex(LVS_EX_ONECLICKACTIVATE) {
            self.tell_click(LVN_ITEMACTIVATE, i, sub, pt);
        }
    }

    // -------------------------------------------------------- drawing

    fn back(self) -> u32 {
        match get!(self, back) {
            CLR_NONE => im::GetSysColor(COLOR_WINDOW),
            c => c,
        }
    }

    fn paint(self, hdc: u64) {
        let g = self.grid();
        let c = ctl::client(self.h);
        ctl::fill_rgb(hdc, c, self.back());
        let mut nm = NmLvCustomDraw::default();
        let p = GuestPtr::of(&mut nm);
        let stage = |stage: u32, r: Rect, item: i32, state: u32| {
            ctl::custom_draw(self.h, p.addr(), stage, hdc, r, item as i64 as u64, state, self.data(item))
        };
        let font = ctl::font(self.b.addr());
        let old = im::SelectObject(hdc, font);
        let first = stage(CDDS_PREPAINT, c, 0, 0);
        if first & CDRF_SKIPDEFAULT != 0 || !self.lives() {
            im::SelectObject(hdc, old);
            return;
        }
        let (from, to) = g.visible();
        if self.owner_data() && from < to {
            let mut hint = NmLvCacheHint { from, to: to - 1, ..NmLvCacheHint::default() };
            ctl::notify(self.h, GuestPtr::of(&mut hint).addr(), LVN_ODCACHEHINT);
        }
        let saved = im::SaveDC(hdc);
        im::IntersectClipRect(hdc, g.area.l, g.area.t, g.area.r, g.area.b);
        for i in from..to {
            if !self.lives() || !self.valid(i) {
                break;
            }
            im::SelectObject(hdc, font);
            self.paint_item(hdc, &g, i, first & CDRF_NOTIFYITEMDRAW != 0, p, &stage);
        }
        if saved != 0 {
            im::RestoreDC(hdc, saved);
        }
        im::SelectObject(hdc, old);
        if self.lives() && g.view == LVS_REPORT && self.ex(LVS_EX_GRIDLINES) {
            self.grid_lines(hdc, &g);
        }
        if self.lives() && first & CDRF_NOTIFYPOSTPAINT != 0 {
            stage(CDDS_POSTPAINT, c, 0, 0);
        }
    }

    fn grid_lines(self, hdc: u64, g: &Grid) {
        let a = g.area;
        let mut y = a.t - 1;
        while y + g.item.1.max(1) < a.b {
            y += g.item.1.max(1);
            ctl::fill(hdc, Rect { l: a.l, t: y, r: a.r, b: y + 1 }, COLOR_BTNFACE);
        }
        let mut x = a.l - g.scroll.0 - 1;
        for (_, w) in head::shown(self.header()) {
            x += w;
            ctl::fill(hdc, Rect { l: x, t: a.t, r: x + 1, b: a.b }, COLOR_BTNFACE);
        }
    }

    fn paint_item(
        self,
        hdc: u64,
        g: &Grid,
        i: i32,
        told: bool,
        p: GuestPtr<NmLvCustomDraw>,
        stage: &dyn Fn(u32, Rect, i32, u32) -> u64,
    ) {
        let style = self.style();
        let focus = im::GetFocus() == self.h;
        let state = self.state(i);
        let bounds = g.rect(i);
        if style & LVS_OWNERDRAWFIXED != 0 && g.view == LVS_REPORT {
            self.owner_draw(hdc, i, bounds, state, focus);
            return;
        }
        let selected = state & LVIS_SELECTED != 0;
        let marked = state & LVIS_DROPHILITED != 0;
        let own = |f: u32, system: i32| if f == CLR_NONE { im::GetSysColor(system) } else { f };
        let plain = (own(get!(self, text), COLOR_WINDOWTEXT), get!(self, text_back));
        let chosen = if marked || selected && focus {
            Some((im::GetSysColor(COLOR_HIGHLIGHTTEXT), im::GetSysColor(COLOR_HIGHLIGHT)))
        } else if selected && style & LVS_SHOWSELALWAYS != 0 {
            Some((im::GetSysColor(COLOR_BTNTEXT), im::GetSysColor(COLOR_BTNFACE)))
        } else {
            None
        };
        let mut shown = if selected { CDIS_SELECTED } else { 0 };
        if focus && state & LVIS_FOCUSED != 0 {
            shown |= CDIS_FOCUS;
        }
        field!(p, NmLvCustomDraw.text_color).write(plain.0);
        field!(p, NmLvCustomDraw.back_color).write(plain.1);
        field!(p, NmLvCustomDraw.sub_item).write(0);
        let answer = if told { stage(CDDS_ITEM | CDDS_PREPAINT, bounds, i, shown) } else { 0 };
        if !self.lives() || !self.valid(i) || answer & CDRF_SKIPDEFAULT != 0 {
            return;
        }
        let full = self.ex(LVS_EX_FULLROWSELECT);
        if let Some((_, paper)) = chosen.filter(|_| full && g.view == LVS_REPORT) {
            ctl::fill_rgb(hdc, bounds, paper);
        }
        let columns = if g.view == LVS_REPORT { head::count(self.header()) } else { 1 };
        let mut focused = bounds;
        for k in 0..columns {
            let sub = if g.view == LVS_REPORT { head::at_order(self.header(), k).unwrap_or(k) } else { 0 };
            let mut colours =
                (field!(p, NmLvCustomDraw.text_color).read(), field!(p, NmLvCustomDraw.back_color).read());
            let mut cell = 0;
            if answer & CDRF_NOTIFYITEMDRAW != 0 {
                field!(p, NmLvCustomDraw.sub_item).write(sub);
                cell = stage(CDDS_ITEM | CDDS_SUBITEM | CDDS_PREPAINT, bounds, i, shown);
                colours = (field!(p, NmLvCustomDraw.text_color).read(), field!(p, NmLvCustomDraw.back_color).read());
            }
            if !self.lives() || !self.valid(i) {
                return;
            }
            if cell & CDRF_SKIPDEFAULT == 0 {
                let text = self.text(i, sub);
                if !self.lives() || !self.valid(i) {
                    return;
                }
                let parts = self.parts(g, i, sub, &text);
                if sub == 0 && !(full && g.view == LVS_REPORT) {
                    focused = parts.text;
                }
                let chosen = chosen.filter(|_| sub == 0 || full);
                self.draw_cell(hdc, g, (i, sub), state, &parts, &text, colours, chosen, full);
            }
            if cell & CDRF_NOTIFYPOSTPAINT != 0 && self.lives() {
                stage(CDDS_ITEM | CDDS_SUBITEM | CDDS_POSTPAINT, bounds, i, shown);
            }
            if !self.lives() || !self.valid(i) {
                return;
            }
        }
        // A focus rectangle, unless the keyboard cues hide it.
        if shown & CDIS_FOCUS != 0 && im::SendMessageW(self.h, 0x129, 0, 0) & 1 == 0 {
            let mut a = ctl::arr(focused);
            im::DrawFocusRect(hdc, GuestPtr::of(&mut a).addr());
        }
        if answer & CDRF_NOTIFYPOSTPAINT != 0 {
            stage(CDDS_ITEM | CDDS_POSTPAINT, bounds, i, shown);
        }
    }

    /// One column's state image, image and text; `chosen` has a selected
    /// item's colours.
    #[allow(clippy::too_many_arguments)]
    fn draw_cell(
        self,
        hdc: u64,
        g: &Grid,
        (i, sub): (i32, i32),
        state: u32,
        p: &Parts,
        text: &Text,
        colours: (u32, u32),
        chosen: Option<(u32, u32)>,
        full: bool,
    ) {
        let (ink, paper) = chosen.unwrap_or(colours);
        if chosen.is_none() && paper != CLR_NONE && paper != self.back() {
            ctl::fill_rgb(hdc, if g.view == LVS_REPORT { p.bounds } else { p.text }, paper);
        } else if chosen.is_some() && !(full && g.view == LVS_REPORT) {
            ctl::fill_rgb(hdc, p.text, paper);
        }
        let middle = |r: Rect, h: i32| r.t + (r.height() - h) / 2;
        if sub == 0 && !p.state.is_empty() {
            let n = (state & LVIS_STATEIMAGEMASK) >> 12;
            let list = get!(self, states);
            ctl::draw_image(list, n as i32 - 1, hdc, p.state.l, middle(p.state, ctl::image_size(list).1));
        }
        let list = self.images();
        if list != 0 && !p.icon.is_empty() {
            let size = ctl::image_size(list);
            // A column narrower than the image cuts it.
            if p.icon.width() >= size.0 {
                ctl::draw_image(list, self.image(i, sub), hdc, p.icon.l, middle(p.icon, size.1));
            }
        }
        if !self.lives() || state & LVIS_CUT != 0 && text.n == 0 {
            return;
        }
        if g.view == LVS_ICON {
            let wrap = if p.text.height() > self.font_height() { DT_WORDBREAK } else { DT_SINGLELINE };
            ctl::text(hdc, p.text, text.at, text.n, wrap | DT_CENTER | DT_NOPREFIX | DT_END_ELLIPSIS, ink);
            return;
        }
        let align = match head::item(self.header(), sub).map_or(0, |x| x.format & LVCFMT_JUSTIFYMASK) {
            1 if g.view == LVS_REPORT => DT_RIGHT,
            2 if g.view == LVS_REPORT => DT_CENTER,
            _ => 0,
        };
        // Text in a further column keeps 6 pixels from its sides, in the
        // first 2.
        let by = if sub == 0 { 2 } else { 6 };
        let r = Rect { l: p.label.l + by, r: p.label.r - by.min(p.label.width() / 4), ..p.label };
        ctl::text(hdc, r, text.at, text.n, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align, ink);
    }

    /// WM_DRAWITEM for a row of LVS_OWNERDRAWFIXED.
    fn owner_draw(self, hdc: u64, i: i32, r: Rect, state: u32, focus: bool) {
        let id = im::GetDlgCtrlID(self.h) as u32;
        let mut ods = u32::from(state & LVIS_SELECTED != 0);
        if focus && state & LVIS_FOCUSED != 0 {
            ods |= 0x10;
        }
        let mut dis = DrawItemStruct {
            // ODT_LISTVIEW, ODA_DRAWENTIRE.
            ctl_type: 102,
            ctl_id: id,
            item_id: i as u32,
            item_action: 1,
            item_state: ods,
            hwnd_item: nt_types::narrow(self.h),
            hdc: nt_types::narrow(hdc),
            rc_item: nt_types::abi::Rect { left: r.l, top: r.t, right: r.r, bottom: r.b },
            item_data: nt_types::narrow(self.data(i)),
            ..DrawItemStruct::default()
        };
        let parent = common(self.b.addr(), cc::parent);
        im::SendMessageW(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
    }

    // -------------------------------------------------------- messages

    /// The header, made with the list (Learn: it is a child of the list
    /// view), and an owner-drawn list's row height.
    fn create(self) {
        let style = self.style();
        set!(self, view, style & 3);
        crate::header::register();
        // WS_CHILD.
        let hs = 0x4000_0000 | head::HDS_FULLDRAG | if style & LVS_NOSORTHEADER == 0 { head::HDS_BUTTONS } else { 0 };
        let inst = im::GetWindowLongPtrW(self.h, -6);
        let class = head::CLASS;
        let h = im::CreateWindowExW(0, class.as_ptr() as u64, 0, hs, 0, 0, 0, 0, self.h, HEADER_ID, inst, 0);
        set!(self, header, h);
        if style & LVS_OWNERDRAWFIXED != 0 {
            let id = im::GetDlgCtrlID(self.h) as u32;
            let mut mis = nt_types::abi::MeasureItemStruct {
                ctl_type: 102,
                ctl_id: id,
                item_height: (self.font_height() + 4) as u32,
                ..nt_types::abi::MeasureItemStruct::default()
            };
            let parent = common(self.b.addr(), cc::parent);
            // WM_MEASUREITEM.
            im::SendMessageW(parent, 0x2C, u64::from(id), GuestPtr::of(&mut mis).addr());
            set!(self, row, mis.item_height as i32);
        }
        self.show_header();
    }

    fn show_header(self) {
        im::ShowWindow(self.header(), if self.shows_header() { 5 } else { 0 });
        self.settle();
        self.redraw();
    }

    fn set_view(self, view: u32) {
        if view != self.view() {
            set!(self, view, view);
            set!(self, scroll_x, 0);
            set!(self, scroll_y, 0);
            set!(self, measured, 0);
            self.show_header();
        }
    }

    fn set_images(self, which: u64, list: u64) -> u64 {
        let f = match which {
            0 => field!(self.b, Block.normal),
            1 => field!(self.b, Block.small),
            2 => field!(self.b, Block.states),
            _ => return 0,
        };
        let old = f.read();
        f.write(list);
        if which == 1 {
            im::SendMessageW(self.header(), head::HDM_SETIMAGELIST, 0, list);
        }
        self.settle();
        self.redraw();
        old
    }

    fn set_extended(self, mask: u32, to: u32) -> u32 {
        let old = get!(self, ex_style);
        let mask = if mask == 0 { u32::MAX } else { mask };
        let new = old & !mask | to & mask;
        set!(self, ex_style, new);
        if new & !old & LVS_EX_CHECKBOXES != 0 {
            if get!(self, states) == 0 {
                set!(self, states, ctl::check_images(0));
            }
            for i in 0..self.count() {
                let s = field!(self.at(i), Item.state);
                if s.read() & LVIS_STATEIMAGEMASK == 0 {
                    s.write(s.read() | 1 << 12);
                }
            }
        }
        self.settle();
        self.redraw();
        old
    }

    fn destroy(self) {
        self.delete_all();
        if !self.lives() || self.style() & LVS_SHAREIMAGELISTS != 0 {
            return;
        }
        // The lists are the list view's own without that style (Learn).
        for f in [field!(self.b, Block.normal), field!(self.b, Block.small), field!(self.b, Block.states)] {
            if f.read() != 0 {
                crate::imagelist::ImageList_Destroy(nt_types::narrow(f.read()));
                f.write(0);
            }
        }
    }

    /// LVM_GETITEMRECT and LVM_GETSUBITEMRECT.
    fn item_rect(self, i: i32, sub: i32, which: i32) -> Option<Rect> {
        self.settle();
        if !self.valid(i) || sub < 0 || sub > 0 && sub >= head::count(self.header()) {
            return None;
        }
        let g = self.grid();
        let text = self.text(i, sub);
        if !self.lives() || !self.valid(i) {
            return None;
        }
        let p = self.parts(&g, i, sub, &text);
        Some(match which {
            LVIR_BOUNDS if sub == 0 => g.rect(i),
            LVIR_BOUNDS => p.bounds,
            LVIR_ICON => p.icon,
            LVIR_LABEL => p.label,
            // LVIR_SELECTBOUNDS: the image and the text.
            _ => Rect { l: p.icon.l.min(p.text.l), t: p.icon.t.min(p.text.t), r: p.text.r.max(p.icon.r), b: p.text.b },
        })
    }
}

/// Does `t` begin with the string at `want` (`part`), or is it that?
fn starts_with(t: &Text, want: u64, part: bool) -> bool {
    let n = ctl::len(want);
    if n > t.n || !part && n != t.n {
        return false;
    }
    let Some(copy) = HeapBlock::new_zeroed(2 * (n as u64 + 1)) else { return false };
    ptr::copy(copy.addr(), t.at, 2 * n as u64);
    im::lstrcmpiW(copy.addr(), want) == 0
}

pub(crate) fn register() -> bool {
    let p: extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64 = proc;
    crate::header::register() && ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn nc_create(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    if !ctl::create_block(h, lp, (size_of::<Block>() / 8) as u64) {
        return 0;
    }
    if let Some(c) = Ctl::new(h) {
        set!(c, focus, -1);
        set!(c, mark, -1);
        set!(c, pressed, -1);
        for f in [field!(c.b, Block.text), field!(c.b, Block.text_back), field!(c.b, Block.back)] {
            f.write(CLR_NONE);
        }
    }
    im::DefWindowProcW(h, m, wp, lp)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if m == WM_NCCREATE {
        return nc_create(h, m, wp, lp);
    }
    let Some(c) = Ctl::new(h) else { return im::DefWindowProcW(h, m, wp, lp) };
    let i = wp as u32 as i32;
    let int = |v: i32| v as i64 as u64;
    let colour = |f: GuestPtr<u32>| {
        f.write(lp as u32);
        c.redraw();
        1
    };
    match m {
        WM_CREATE => {
            c.create();
            0
        }
        WM_DESTROY => {
            c.destroy();
            0
        }
        WM_PAINT | WM_PRINTCLIENT => {
            if wp == 0 {
                c.settle();
            }
            ctl::paint(h, wp, |hdc| c.paint(hdc))
        }
        // Painting covers the whole client area.
        WM_ERASEBKGND => 1,
        WM_SETFONT => {
            set!(c, measured, 0);
            im::SendMessageW(c.header(), m, wp, lp);
            ctl::default(h, m, wp, lp);
            c.settle();
            0
        }
        WM_SIZE => {
            c.settle();
            c.redraw();
            0
        }
        WM_STYLECHANGED => {
            // The view goes with the style's type when that changed.
            if wp as u32 as i32 == GWL_STYLE {
                c.set_view(c.style() & 3);
                c.show_header();
            }
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            // The first item gets the focus rectangle.
            if m == WM_SETFOCUS && get!(c, focus) < 0 && c.count() > 0 {
                c.change(0, LVIS_FOCUSED, LVIS_FOCUSED);
            }
            if c.lives() {
                c.redraw();
                ctl::notify_code(h, if m == WM_SETFOCUS { NM_SETFOCUS } else { NM_KILLFOCUS });
            }
            0
        }
        // DLGC_WANTARROWS | DLGC_WANTCHARS.
        WM_GETDLGCODE => 0x81,
        WM_KEYDOWN => {
            let mut nm = NmLvKeyDown { vkey: wp as u16, ..NmLvKeyDown::default() };
            ctl::notify(h, GuestPtr::of(&mut nm).addr(), LVN_KEYDOWN);
            if c.lives() {
                c.key(wp);
            }
            0
        }
        // WM_CHAR.
        0x102 => {
            if wp as u16 > 0x20 && c.count() > 0 {
                c.typed(wp as u16);
            }
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            c.press(if m == WM_LBUTTONDOWN { 1 } else { 2 }, ctl::point(lp));
            0
        }
        WM_LBUTTONUP => {
            c.release(1, ctl::point(lp));
            0
        }
        WM_RBUTTONUP => {
            c.release(2, ctl::point(lp));
            // WM_CONTEXTMENU comes from it.
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK => {
            c.double(m, ctl::point(lp));
            0
        }
        WM_MOUSEMOVE => {
            c.drag(ctl::point(lp));
            0
        }
        WM_CAPTURECHANGED => {
            set!(c, button, 0);
            0
        }
        WM_VSCROLL | WM_HSCROLL => {
            c.scroll(if m == WM_VSCROLL { VERT } else { HORZ }, wp);
            0
        }
        WM_MOUSEWHEEL => {
            let g = c.grid();
            let by = i32::from((wp >> 16) as u16 as i16) * 3 / 120;
            let (x, y) = g.scroll;
            c.scroll_to(match g.view {
                LVS_LIST => ((x - by.signum() * g.item.0).max(0), y),
                _ => (x, (y - by * g.item.1.min(24)).max(0)),
            });
            0
        }
        WM_NOTIFY => c.header_told(wp, lp),
        LVM_GETITEMCOUNT => int(c.count()),
        LVM_GETITEMA | LVM_GETITEMW => u64::from(c.read_item(lp, m == LVM_GETITEMA)),
        LVM_SETITEMA | LVM_SETITEMW => u64::from(c.write_item(lp, m == LVM_SETITEMA)),
        LVM_INSERTITEMA | LVM_INSERTITEMW => int(c.insert(lp, m == LVM_INSERTITEMA)),
        LVM_DELETEITEM => u64::from(!c.owner_data() && c.delete(i)),
        LVM_DELETEALLITEMS => {
            c.delete_all();
            1
        }
        LVM_SETITEMCOUNT => {
            if c.owner_data() {
                c.set_count(i);
                c.settle();
                c.redraw();
            }
            1
        }
        LVM_GETITEMTEXTA | LVM_GETITEMTEXTW => {
            let p = GuestPtr::<LvItemW>::new(lp);
            if p.is_null() || !c.valid(i) {
                return 0;
            }
            let t = c.text(i, field!(p, LvItemW.sub_item).read());
            let to = nt_types::wide(field!(p, LvItemW.text).read());
            ctl::put(to, field!(p, LvItemW.cch_text_max).read(), t.at, m == LVM_GETITEMTEXTA) as u64
        }
        LVM_SETITEMTEXTA | LVM_SETITEMTEXTW => {
            let p = GuestPtr::<LvItemW>::new(lp);
            if p.is_null() {
                return 0;
            }
            let mut x = LvItemW {
                mask: LVIF_TEXT,
                item: i,
                sub_item: field!(p, LvItemW.sub_item).read(),
                text: field!(p, LvItemW.text).read(),
                ..LvItemW::default()
            };
            u64::from(c.write_item(GuestPtr::of(&mut x).addr(), m == LVM_SETITEMTEXTA))
        }
        LVM_SETITEMSTATE => u64::from(lp != 0 && c.set_states(i, lp)),
        LVM_GETITEMSTATE => {
            if c.valid(i) {
                u64::from(c.state(i) & lp as u32)
            } else {
                0
            }
        }
        LVM_GETSELECTEDCOUNT => int(get!(c, selected)),
        LVM_GETSELECTIONMARK => int(get!(c, mark)),
        LVM_SETSELECTIONMARK => {
            let old = get!(c, mark);
            set!(c, mark, lp as u32 as i32);
            int(old)
        }
        LVM_GETNEXTITEM => int(c.next_item(i, lp as u32)),
        LVM_FINDITEMA | LVM_FINDITEMW => int(if lp == 0 { -1 } else { c.find(i, lp, m == LVM_FINDITEMA) }),
        LVM_SORTITEMS | LVM_SORTITEMSEX => u64::from(c.sort(wp, lp, m == LVM_SORTITEMSEX)),
        LVM_GETCALLBACKMASK => u64::from(get!(c, callbacks)),
        LVM_SETCALLBACKMASK => {
            set!(c, callbacks, wp as u32);
            1
        }
        LVM_GETHEADER => c.header(),
        LVM_INSERTCOLUMNA | LVM_INSERTCOLUMNW => int(c.write_column(i, lp, m == LVM_INSERTCOLUMNA, true)),
        LVM_SETCOLUMNA | LVM_SETCOLUMNW => {
            u64::from(head::item(c.header(), i).is_some() && c.write_column(i, lp, m == LVM_SETCOLUMNA, false) > 0)
        }
        LVM_GETCOLUMNA | LVM_GETCOLUMNW => u64::from(lp != 0 && c.read_column(i, lp, m == LVM_GETCOLUMNA)),
        LVM_DELETECOLUMN => u64::from(c.delete_column(i)),
        LVM_GETCOLUMNWIDTH => {
            if c.view() == LVS_REPORT {
                int(head::item(c.header(), i).map_or(0, |x| x.width))
            } else {
                int(c.grid().item.0)
            }
        }
        LVM_SETCOLUMNWIDTH => u64::from(c.set_column_width(i, i32::from(lp as u16 as i16))),
        LVM_SETCOLUMNORDERARRAY | LVM_GETCOLUMNORDERARRAY => {
            let to = if m == LVM_SETCOLUMNORDERARRAY { head::HDM_SETORDERARRAY } else { head::HDM_GETORDERARRAY };
            let r = im::SendMessageW(c.header(), to, wp, lp);
            c.redraw();
            r
        }
        LVM_GETIMAGELIST => match wp {
            0 => get!(c, normal),
            1 => get!(c, small),
            2 => get!(c, states),
            _ => 0,
        },
        LVM_SETIMAGELIST => c.set_images(wp, lp),
        LVM_GETBKCOLOR => u64::from(get!(c, back)),
        LVM_SETBKCOLOR => colour(field!(c.b, Block.back)),
        LVM_GETTEXTCOLOR => u64::from(get!(c, text)),
        LVM_SETTEXTCOLOR => colour(field!(c.b, Block.text)),
        LVM_GETTEXTBKCOLOR => u64::from(get!(c, text_back)),
        LVM_SETTEXTBKCOLOR => colour(field!(c.b, Block.text_back)),
        LVM_SETEXTENDEDLISTVIEWSTYLE => u64::from(c.set_extended(wp as u32, lp as u32)),
        LVM_GETEXTENDEDLISTVIEWSTYLE => u64::from(get!(c, ex_style)),
        LVM_GETVIEW => u64::from(c.view()),
        LVM_SETVIEW => {
            // LV_VIEW_TILE (4) is not here: Learn's -1.
            if wp as u32 > LVS_LIST {
                return int(-1);
            }
            c.set_view(wp as u32);
            1
        }
        LVM_GETITEMRECT => {
            if lp == 0 {
                return 0;
            }
            let Some(r) = c.item_rect(i, 0, ctl::read_rect(lp).l) else { return 0 };
            ctl::write_rect(lp, r);
            1
        }
        LVM_GETSUBITEMRECT => {
            if lp == 0 {
                return 0;
            }
            let asked = ctl::read_rect(lp);
            let Some(mut r) = c.item_rect(i, asked.t, asked.l) else { return 0 };
            if asked.t == 0
                && asked.l == LVIR_BOUNDS
                && let Some(cell) = head::item(c.header(), 0)
            {
                r.r = r.l + if head::count(c.header()) > 1 { r.width() } else { cell.width };
            }
            ctl::write_rect(lp, r);
            1
        }
        LVM_GETITEMPOSITION => {
            let Some(r) = c.item_rect(i, 0, if c.view() == LVS_ICON { LVIR_ICON } else { LVIR_BOUNDS }) else {
                return 0;
            };
            GuestPtr::<Point>::new(lp).write(Point { x: r.l, y: r.t });
            1
        }
        LVM_HITTEST | LVM_SUBITEMHITTEST => {
            c.settle();
            let p = GuestPtr::<LvHitTestInfo>::new(lp);
            let pt = field!(p, LvHitTestInfo.pt).read();
            let (at, sub, flags) = c.hit((pt.x, pt.y), m == LVM_SUBITEMHITTEST);
            field!(p, LvHitTestInfo.flags).write(flags);
            field!(p, LvHitTestInfo.item).write(at);
            if m == LVM_SUBITEMHITTEST {
                field!(p, LvHitTestInfo.sub_item).write(sub);
            }
            int(at)
        }
        LVM_ENSUREVISIBLE => {
            if !c.valid(i) {
                return 0;
            }
            c.ensure_visible(i, lp as u32 == 0);
            1
        }
        LVM_ISITEMVISIBLE => {
            let g = c.grid();
            let r = g.rect(i);
            u64::from(c.valid(i) && r.b > g.area.t && r.t < g.area.b && r.r > g.area.l && r.l < g.area.r)
        }
        LVM_SCROLL => {
            let g = c.grid();
            let dx = if g.view == LVS_LIST { i.saturating_mul(g.item.0) } else { i };
            let to = (g.scroll.0.saturating_add(dx), g.scroll.1.saturating_add(lp as u32 as i32));
            c.scroll_to((to.0.max(0), to.1.max(0)));
            1
        }
        LVM_REDRAWITEMS | LVM_UPDATE | LVM_ARRANGE => {
            c.redraw();
            1
        }
        LVM_GETTOPINDEX => {
            if matches!(c.view(), LVS_REPORT | LVS_LIST) {
                int(c.grid().visible().0)
            } else {
                0
            }
        }
        LVM_GETCOUNTPERPAGE => {
            let g = c.grid();
            match g.view {
                LVS_REPORT => int(g.area.height().max(0) / g.item.1.max(1)),
                LVS_LIST => int(g.whole().0 * g.whole().1),
                _ => int(c.count()),
            }
        }
        LVM_GETORIGIN => {
            if !matches!(c.view(), LVS_ICON | LVS_SMALLICON) {
                return 0;
            }
            GuestPtr::<Point>::new(lp).write(Point { x: get!(c, scroll_x), y: get!(c, scroll_y) });
            1
        }
        LVM_GETVIEWRECT => {
            let g = c.grid();
            let (w, hh) = g.extent();
            let (l, t) = (g.area.l - g.scroll.0, g.area.t - g.scroll.1);
            ctl::write_rect(lp, Rect { l, t, r: l + w, b: t + hh });
            1
        }
        LVM_GETSTRINGWIDTHA | LVM_GETSTRINGWIDTHW => {
            let Some(s) = HeapBlock::from_raw(ctl::dup(lp, m == LVM_GETSTRINGWIDTHA)) else { return 0 };
            int(ctl::extent(h, ctl::font(c.b.addr()), s.addr(), ctl::len(s.addr())).0)
        }
        LVM_GETITEMSPACING => {
            let g = c.grid();
            ctl::pack(g.item.0, g.item.1)
        }
        LVM_SETICONSPACING => {
            let old = ctl::pack(get!(c, spacing_x), get!(c, spacing_y));
            let (x, y) = ctl::point(lp);
            set!(c, spacing_x, x.max(0));
            set!(c, spacing_y, y.max(0));
            c.redraw();
            old
        }
        LVM_SETTOOLTIPS => {
            let old = get!(c, tip);
            set!(c, tip, wp);
            old
        }
        LVM_GETTOOLTIPS => get!(c, tip),
        _ => ctl::default(h, m, wp, lp),
    }
}
