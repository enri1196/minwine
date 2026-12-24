//! `SysTreeView32` (D1124): the items and their notifications, the
//! selection, expanding, scrolling, the keys, the mouse, check boxes, custom
//! drawing and the classic look. The order of the items and where their
//! parts are is `controls::treeview`'s.
//!
//! An item's handle is its slot's number plus one. Label editing, the
//! insertion mark, drag images and items higher than a row (`iIntegral` is
//! only kept) are not here yet.

use crate::ctl::{self, *};
use crate::imports::{self as im, HeapBlock};
use controls::theme::Rect;
use controls::treeview::{self as tl, Links, Parts, ROOT, Tree, Widths};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{
    NmLvKeyDown, NmTreeViewW, NmTvCustomDraw, NmTvDispInfoW, Point, TvHitTestInfo, TvInsertStructW, TvItemExW, TvItemW,
    TvSortCb,
};
use nt_types::{Ptr, SPtr};

/// "SysTreeView32".
#[rustfmt::skip]
const CLASS: [u16; 14] = [83, 121, 115, 84, 114, 101, 101, 86, 105, 101, 119, 51, 50, 0];

const TVM_INSERTITEMA: u32 = 0x1100;
const TVM_DELETEITEM: u32 = 0x1101;
const TVM_EXPAND: u32 = 0x1102;
const TVM_GETITEMRECT: u32 = 0x1104;
const TVM_GETCOUNT: u32 = 0x1105;
const TVM_GETINDENT: u32 = 0x1106;
const TVM_SETINDENT: u32 = 0x1107;
const TVM_GETIMAGELIST: u32 = 0x1108;
const TVM_SETIMAGELIST: u32 = 0x1109;
const TVM_GETNEXTITEM: u32 = 0x110A;
const TVM_SELECTITEM: u32 = 0x110B;
const TVM_GETITEMA: u32 = 0x110C;
const TVM_SETITEMA: u32 = 0x110D;
const TVM_GETVISIBLECOUNT: u32 = 0x1110;
const TVM_HITTEST: u32 = 0x1111;
const TVM_SORTCHILDREN: u32 = 0x1113;
const TVM_ENSUREVISIBLE: u32 = 0x1114;
const TVM_SORTCHILDRENCB: u32 = 0x1115;
const TVM_SETTOOLTIPS: u32 = 0x1118;
const TVM_GETTOOLTIPS: u32 = 0x1119;
const TVM_SETITEMHEIGHT: u32 = 0x111B;
const TVM_GETITEMHEIGHT: u32 = 0x111C;
const TVM_SETBKCOLOR: u32 = 0x111D;
const TVM_SETTEXTCOLOR: u32 = 0x111E;
const TVM_GETBKCOLOR: u32 = 0x111F;
const TVM_GETTEXTCOLOR: u32 = 0x1120;
const TVM_GETITEMSTATE: u32 = 0x1127;
const TVM_SETLINECOLOR: u32 = 0x1128;
const TVM_GETLINECOLOR: u32 = 0x1129;
const TVM_SETEXTENDEDSTYLE: u32 = 0x112C;
const TVM_GETEXTENDEDSTYLE: u32 = 0x112D;
const TVM_INSERTITEMW: u32 = 0x1132;
const TVM_GETITEMW: u32 = 0x113E;
const TVM_SETITEMW: u32 = 0x113F;
const TVM_GETSELECTEDCOUNT: u32 = 0x1146;

/// Each text notification's Unicode code, and its ANSI one.
type Code = (i32, i32);
const TVN_SELCHANGING: Code = (-450, -401);
const TVN_SELCHANGED: Code = (-451, -402);
const TVN_GETDISPINFO: Code = (-452, -403);
const TVN_ITEMEXPANDING: Code = (-454, -405);
const TVN_ITEMEXPANDED: Code = (-455, -406);
const TVN_BEGINDRAG: Code = (-456, -407);
const TVN_BEGINRDRAG: Code = (-457, -408);
const TVN_DELETEITEM: Code = (-458, -409);
const TVN_KEYDOWN: i32 = -412;

const TVIF_TEXT: u32 = 0x1;
const TVIF_IMAGE: u32 = 0x2;
const TVIF_PARAM: u32 = 0x4;
const TVIF_STATE: u32 = 0x8;
const TVIF_HANDLE: u32 = 0x10;
const TVIF_SELECTEDIMAGE: u32 = 0x20;
const TVIF_CHILDREN: u32 = 0x40;
const TVIF_INTEGRAL: u32 = 0x80;

const TVIS_SELECTED: u32 = 0x2;
const TVIS_DROPHILITED: u32 = 0x8;
const TVIS_BOLD: u32 = 0x10;
const TVIS_EXPANDED: u32 = 0x20;
const TVIS_EXPANDEDONCE: u32 = 0x40;
const TVIS_STATEIMAGEMASK: u32 = 0xF000;

const TVS_DISABLEDRAGDROP: u32 = 0x10;
const TVS_SHOWSELALWAYS: u32 = 0x20;
const TVS_CHECKBOXES: u32 = 0x100;
const TVS_SINGLEEXPAND: u32 = 0x400;
const TVS_FULLROWSELECT: u32 = 0x1000;
const TVS_NOSCROLL: u32 = 0x2000;
const TVS_NONEVENHEIGHT: u32 = 0x4000;
const TVS_NOHSCROLL: u32 = 0x8000;

const TVE_COLLAPSE: u32 = 1;
const TVE_EXPAND: u32 = 2;
const TVE_TOGGLE: u32 = 3;
const TVE_COLLAPSERESET: u32 = 0x8000;

const TVGN_FIRSTVISIBLE: u32 = 5;
const TVGN_DROPHILITE: u32 = 8;
const TVGN_CARET: u32 = 9;

/// TVN_SELCHANGED's action: TVC_*.
const BY_PROGRAM: u32 = 0;
const BY_MOUSE: u32 = 1;
const BY_KEYBOARD: u32 = 2;

/// I_IMAGECALLBACK and I_CHILDRENCALLBACK.
const CALLBACK: i32 = -1;
const CLR_NONE: u32 = 0xFFFF_FFFF;
const CLR_DEFAULT: u32 = 0xFF00_0000;

const CDDS_ITEMPREPAINT: u32 = CDDS_ITEM | CDDS_PREPAINT;
const CDDS_ITEMPOSTPAINT: u32 = CDDS_ITEM | CDDS_POSTPAINT;

nt_types::abi_struct! {
    #[layout(size = 72, no_padding)]
    /// An item's slot. A free one has `used` 0 and the next free one in
    /// `next`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        parent: u32 = 0,
        first: u32 = 4,
        last: u32 = 8,
        next: u32 = 12,
        prev: u32 = 16,
        used: u32 = 20,
        /// A heap string, LPSTR_TEXTCALLBACK or 0.
        text: u64 = 24,
        lparam: u64 = 32,
        /// `TVIS_*`.
        state: u32 = 40,
        image: i32 = 44,
        selected_image: i32 = 48,
        /// `cChildren`.
        children: i32 = 52,
        integral: i32 = 56,
        /// The text's width when it was last drawn or asked for.
        width: i32 = 60,
        /// `uStateEx`.
        state_ex: u32 = 64,
        _pad: u32 = 68,
    }
}

nt_types::abi_struct! {
    #[layout(size = 184, no_padding)]
    /// The tree view's block, reached as the trackbar's is.
    #[repr(C)]
    struct Block {
        common: ControlCommon = 0,
        items: ItemSlots = 32,
        images: u64 = 56,
        states: u64 = 64,
        /// 1 when `states` was made for TVS_CHECKBOXES.
        own_states: u64 = 72,
        tip: u64 = 80,
        bold: u64 = 88,
        /// The first free slot's handle.
        free: u32 = 96,
        count: u32 = 100,
        root_first: u32 = 104,
        root_last: u32 = 108,
        selected: u32 = 112,
        drop: u32 = 116,
        /// The first row that shows and how far the rows are moved left.
        top: i32 = 120,
        left: i32 = 124,
        /// TVM_SETINDENT's and TVM_SETITEMHEIGHT's (0: the default).
        indent: i32 = 128,
        height: i32 = 132,
        text: u32 = 136,
        back: u32 = 140,
        line: u32 = 144,
        ex_style: u32 = 148,
        /// The mouse button held (1 left, 2 right), where it went down and
        /// on which item.
        button: u32 = 152,
        press_x: i32 = 156,
        press_y: i32 = 160,
        pressed: u32 = 164,
        /// The widest row seen, for the horizontal scroll bar.
        widest: i32 = 168,
        _pad: [u32; 3] = 172,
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

impl Tree for Ctl {
    fn links(&self, item: u32) -> Links {
        if item == ROOT {
            return Links {
                first: get!(self, root_first),
                last: get!(self, root_last),
                expanded: true,
                ..Links::default()
            };
        }
        let i = self.at(item).read();
        Links {
            parent: i.parent,
            first: i.first,
            last: i.last,
            next: i.next,
            prev: i.prev,
            expanded: i.state & TVIS_EXPANDED != 0,
        }
    }

    fn set_links(&mut self, item: u32, l: Links) {
        if item == ROOT {
            set!(self, root_first, l.first);
            set!(self, root_last, l.last);
            return;
        }
        let at = self.at(item);
        field!(at, Item.parent).write(l.parent);
        field!(at, Item.first).write(l.first);
        field!(at, Item.last).write(l.last);
        field!(at, Item.next).write(l.next);
        field!(at, Item.prev).write(l.prev);
    }
}

/// How a row's pieces are measured.
#[derive(Clone, Copy)]
struct Metrics {
    style: u32,
    client: Rect,
    height: i32,
    indent: i32,
    image: (i32, i32),
    state: (i32, i32),
}

impl Metrics {
    /// Whole rows that fit.
    fn page(&self) -> i32 {
        (self.client.height() / self.height).max(1)
    }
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

    /// The slot of a handle [`valid`](Self::valid) knows.
    fn at(self, item: u32) -> GuestPtr<Item> {
        self.items().at(item as usize - 1)
    }

    fn valid(self, item: u32) -> bool {
        item != 0 && item as usize <= self.items().len() && field!(self.at(item), Item.used).read() != 0
    }

    /// The item a program's HTREEITEM names; TVI_ROOT and NULL are [`ROOT`].
    fn handle(self, v: u64) -> Option<u32> {
        match v as u32 {
            0 | TVI_ROOT => Some(ROOT),
            i if self.valid(i) => Some(i),
            _ => None,
        }
    }

    fn state(self, item: u32) -> u32 {
        field!(self.at(item), Item.state).read()
    }

    fn change_state(self, item: u32, clear: u32, to: u32) {
        let s = field!(self.at(item), Item.state);
        s.write(s.read() & !clear | to);
    }

    fn redraw(self) {
        ctl::redraw(self.h);
    }

    // -------------------------------------------------------- notifications

    fn notify(self, nm: u64, code: Code) -> u64 {
        let ansi = common(self.b.addr(), cc::ansi) != 0;
        ctl::notify(self.h, nm, if ansi { code.1 } else { code.0 })
    }

    /// What NMTREEVIEW tells about an item: TVIF_HANDLE, TVIF_STATE,
    /// TVIF_PARAM and the images.
    fn told(self, item: u32) -> TvItemW {
        if !self.valid(item) {
            return TvItemW::default();
        }
        let i = self.at(item).read();
        TvItemW {
            mask: TVIF_HANDLE | TVIF_STATE | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
            item: nt_types::narrow(u64::from(item)),
            state: i.state,
            state_mask: u32::MAX,
            image: i.image,
            selected_image: i.selected_image,
            lparam: nt_types::narrow(i.lparam),
            ..TvItemW::default()
        }
    }

    fn tell(self, code: Code, action: u32, old: u32, new: u32, pt: (i32, i32)) -> u64 {
        let mut nm = NmTreeViewW {
            action,
            old: self.told(old),
            new: self.told(new),
            point: Point { x: pt.0, y: pt.1 },
            ..NmTreeViewW::default()
        };
        self.notify(GuestPtr::of(&mut nm).addr(), code)
    }

    /// TVN_GETDISPINFO for what the item leaves to the parent; the answer.
    fn ask(self, item: u32, mask: u32, buffer: u64) -> TvItemW {
        let mut nm = NmTvDispInfoW {
            item: TvItemW {
                mask: mask | TVIF_HANDLE | TVIF_PARAM | TVIF_STATE,
                text: nt_types::narrow(buffer),
                cch_text_max: if buffer != 0 { CALLBACK_TEXT } else { 0 },
                ..self.told(item)
            },
            ..NmTvDispInfoW::default()
        };
        self.notify(GuestPtr::of(&mut nm).addr(), TVN_GETDISPINFO);
        nm.item
    }

    fn text(self, item: u32) -> Text {
        let p = field!(self.at(item), Item.text).read();
        if p != TEXT_CALLBACK {
            return Text::stored(p);
        }
        ctl::ask_text(self.h, |buffer, _| nt_types::wide(self.ask(item, TVIF_TEXT, buffer).text))
    }

    /// The image to draw for the item, selected or not.
    fn image(self, item: u32, selected: bool) -> i32 {
        let i = self.at(item).read();
        let (own, mask) = if selected { (i.selected_image, TVIF_SELECTEDIMAGE) } else { (i.image, TVIF_IMAGE) };
        if own != CALLBACK {
            return own;
        }
        let a = self.ask(item, mask, 0);
        if selected { a.selected_image } else { a.image }
    }

    fn has_children(self, item: u32) -> bool {
        let i = self.at(item).read();
        if i.children == CALLBACK {
            self.ask(item, TVIF_CHILDREN, 0).children != 0
        } else {
            i.first != 0 || i.children > 0
        }
    }

    // -------------------------------------------------------- layout

    fn metrics(self) -> Metrics {
        let style = ctl::style(self.h);
        let image = ctl::image_size(get!(self, images));
        let state = ctl::image_size(get!(self, states));
        let mut height = get!(self, height);
        if height <= 0 {
            height = (ctl::font_height(self.h, ctl::font(self.b.addr())) + 3).max(image.1).max(state.1).max(1);
            if style & TVS_NONEVENHEIGHT == 0 {
                height += height & 1;
            }
        }
        let indent = match get!(self, indent) {
            0 => image.0.max(16) + 3,
            i => i,
        };
        Metrics { style, client: ctl::client(self.h), height, indent, image, state }
    }

    fn font_of(self, item: u32) -> u64 {
        let font = ctl::font(self.b.addr());
        if self.state(item) & TVIS_BOLD == 0 {
            return font;
        }
        if get!(self, bold) == 0 {
            set!(self, bold, bold_of(font));
        }
        get!(self, bold)
    }

    /// The parts of the item in the row from `t`, its text measured.
    fn parts(self, m: &Metrics, item: u32, text: &Text, t: i32) -> Parts {
        let width = ctl::extent(self.h, self.font_of(item), text.at, text.n).0;
        field!(self.at(item), Item.width).write(width);
        let state_image = self.state(item) & TVIS_STATEIMAGEMASK != 0;
        let w =
            Widths { indent: m.indent, state: if state_image { m.state.0 } else { 0 }, image: m.image.0, text: width };
        tl::parts(m.style, self.level(item), w, -get!(self, left), t, t + m.height)
    }

    /// The item's row and top, scrolled; `None` when a parent is collapsed.
    fn top_of(self, m: &Metrics, item: u32) -> Option<i32> {
        self.is_shown(item).then(|| self.row(item)).flatten().map(|r| (r as i32 - get!(self, top)) * m.height)
    }

    /// The item in the row `y` is in.
    fn item_at(self, m: &Metrics, y: i32) -> u32 {
        if y < 0 {
            return 0;
        }
        let row = get!(self, top) + y / m.height;
        self.shown().nth(row as usize).unwrap_or(0)
    }

    /// Scroll to where the rows reach, and the scroll bars with it.
    fn settle(self) {
        let mut m = self.metrics();
        // Showing one bar can make the other necessary.
        for _ in 0..2 {
            let rows = self.shown().count() as i32;
            let page = m.page();
            set!(self, top, get!(self, top).min(rows - page).max(0));
            let wide = if m.style & (TVS_NOSCROLL | TVS_NOHSCROLL) != 0 { 0 } else { get!(self, widest) };
            set!(self, left, get!(self, left).min(wide - m.client.width()).max(0));
            if m.style & TVS_NOSCROLL == 0 {
                ctl::set_scroll(self.h, VERT, rows, page, get!(self, top));
            }
            ctl::set_scroll(self.h, HORZ, wide, m.client.width(), get!(self, left));
            let now = ctl::client(self.h);
            if now == m.client {
                break;
            }
            m.client = now;
        }
    }

    /// Show the item: its parents expanded, and scrolled into view. Did it
    /// scroll?
    fn ensure_visible(self, item: u32) -> bool {
        let mut at = self.links(item).parent;
        while at != ROOT {
            if self.state(at) & TVIS_EXPANDED == 0 {
                self.expand(at, TVE_EXPAND, false);
                if !self.lives() || !self.valid(item) || !self.valid(at) {
                    return false;
                }
            }
            at = self.links(at).parent;
        }
        let m = self.metrics();
        let Some(row) = self.row(item) else { return false };
        let (row, was) = (row as i32, get!(self, top));
        let top = was.min(row).max(row - m.page() + 1);
        set!(self, top, top);
        self.settle();
        let moved = get!(self, top) != was;
        if moved {
            self.redraw();
        }
        moved
    }

    // -------------------------------------------------------- changes

    /// Set what `mask` names from a program's TVITEM(EX) at `p`.
    fn assign(self, item: u32, p: GuestPtr<TvItemExW>, ansi: bool) {
        let mask = field!(p, TvItemExW.mask).read();
        let at = self.at(item);
        if mask & TVIF_TEXT != 0 {
            let from = nt_types::wide(field!(p, TvItemExW.text).read());
            let text = if from == TEXT_CALLBACK || from as i32 == -1 { TEXT_CALLBACK } else { ctl::dup(from, ansi) };
            let old = field!(at, Item.text);
            ctl::free_text(old.read());
            old.write(text);
        }
        if mask & TVIF_IMAGE != 0 {
            field!(at, Item.image).write(field!(p, TvItemExW.image).read());
        }
        if mask & TVIF_SELECTEDIMAGE != 0 {
            field!(at, Item.selected_image).write(field!(p, TvItemExW.selected_image).read());
        }
        if mask & TVIF_PARAM != 0 {
            field!(at, Item.lparam).write(nt_types::wide_s(field!(p, TvItemExW.lparam).read()));
        }
        if mask & TVIF_CHILDREN != 0 {
            field!(at, Item.children).write(field!(p, TvItemExW.children).read());
        }
        if mask & TVIF_INTEGRAL != 0 {
            field!(at, Item.integral).write(field!(p, TvItemExW.integral).read());
        }
        if mask & TVIF_STATE != 0 {
            let changes = field!(p, TvItemExW.state_mask).read();
            self.change_state(item, changes, field!(p, TvItemExW.state).read() & changes);
        }
    }

    /// TVM_INSERTITEM.
    fn insert(mut self, p: u64, ansi: bool) -> u32 {
        let p = GuestPtr::<TvInsertStructW>::new(p);
        let Some(parent) = self.handle(nt_types::wide(field!(p, TvInsertStructW.parent).read())) else { return 0 };
        let after = nt_types::wide(field!(p, TvInsertStructW.after).read()) as u32;
        let item = match get!(self, free) {
            0 => {
                if self.items().insert(usize::MAX).is_none() {
                    return 0;
                }
                self.items().len() as u32
            }
            free => {
                set!(self, free, field!(self.at(free), Item.next).read());
                free
            }
        };
        let state = if ctl::style(self.h) & TVS_CHECKBOXES != 0 { 1 << 12 } else { 0 };
        self.at(item).write(Item {
            parent: 0,
            first: 0,
            last: 0,
            next: 0,
            prev: 0,
            used: 1,
            text: 0,
            lparam: 0,
            state,
            image: 0,
            selected_image: 0,
            children: 0,
            integral: 1,
            width: 0,
            state_ex: 0,
            _pad: 0,
        });
        self.assign(item, field!(p, TvInsertStructW.item), ansi);
        let after = match after {
            TVI_FIRST | TVI_ROOT => ROOT,
            TVI_SORT => self.sorted_after(item, parent),
            a if a != TVI_LAST && self.valid(a) && self.links(a).parent == parent => a,
            _ => self.links(parent).last,
        };
        self.link(item, parent, after);
        set!(self, count, get!(self, count) + 1);
        // A selected item given at once is the selection.
        if self.state(item) & TVIS_SELECTED != 0 {
            self.change_state(item, TVIS_SELECTED, 0);
            self.select(item, BY_PROGRAM);
        }
        self.redraw();
        item
    }

    /// The child of `parent` that TVI_SORT puts `item` after.
    fn sorted_after(self, item: u32, parent: u32) -> u32 {
        let text = self.text(item);
        let mut after = ROOT;
        let mut at = self.links(parent).first;
        while at != 0 && im::lstrcmpiW(self.text(at).at, text.at) <= 0 {
            (after, at) = (at, self.links(at).next);
        }
        after
    }

    /// The item and everything under it out, each told with TVN_DELETEITEM.
    /// Under [`ROOT`], every item.
    fn delete(mut self, item: u32) {
        // The selection leaves first, to a neighbour.
        let selected = get!(self, selected);
        if selected != 0 && self.is_under(selected, item) {
            let l = self.links(item);
            let to =
                if item == ROOT { 0 } else { [l.next, l.prev, l.parent].into_iter().find(|&i| i != 0).unwrap_or(0) };
            if item == ROOT {
                self.change_state(selected, TVIS_SELECTED, 0);
                set!(self, selected, 0);
            } else {
                self.select(to, BY_PROGRAM);
            }
            if !self.lives() || item != ROOT && !self.valid(item) {
                return;
            }
        }
        loop {
            let at = self.deepest(item);
            if at == ROOT {
                break;
            }
            self.tell(TVN_DELETEITEM, 0, at, 0, (0, 0));
            if !self.lives() || !self.valid(at) || self.links(at).first != 0 {
                return;
            }
            self.unlink(at);
            if get!(self, drop) == at {
                set!(self, drop, 0);
            }
            if get!(self, selected) == at {
                set!(self, selected, 0);
            }
            ctl::free_text(field!(self.at(at), Item.text).read());
            field!(self.at(at), Item.text).write(0);
            field!(self.at(at), Item.used).write(0);
            field!(self.at(at), Item.next).write(get!(self, free));
            set!(self, free, at);
            set!(self, count, get!(self, count) - 1);
            if at == item {
                break;
            }
        }
        if get!(self, count) == 0 {
            set!(self, widest, 0);
        }
        self.redraw();
    }

    /// Expand or collapse; `user`: the parent is told each time, not only
    /// the first (Learn, TVM_EXPAND). Did it change?
    fn expand(self, item: u32, code: u32, user: bool) -> bool {
        let open = self.state(item) & TVIS_EXPANDED != 0;
        let to = match code & 3 {
            TVE_TOGGLE => !open,
            c => c == TVE_EXPAND,
        };
        let reset = code & TVE_COLLAPSERESET != 0 && !to;
        if to == open && !reset || to && !self.has_children(item) {
            return false;
        }
        let action = if to { TVE_EXPAND } else { TVE_COLLAPSE };
        let tell = user || self.state(item) & TVIS_EXPANDEDONCE == 0;
        if tell && self.tell(TVN_ITEMEXPANDING, action, 0, item, (0, 0)) as u32 != 0 {
            return false;
        }
        if !self.lives() || !self.valid(item) || to && self.links(item).first == 0 {
            return false;
        }
        if to {
            self.change_state(item, 0, TVIS_EXPANDED | TVIS_EXPANDEDONCE);
        } else {
            self.change_state(item, TVIS_EXPANDED, 0);
            let selected = get!(self, selected);
            if selected != item && selected != 0 && self.is_under(selected, item) {
                self.select(item, BY_PROGRAM);
            }
        }
        if !self.lives() || !self.valid(item) {
            return true;
        }
        if tell {
            self.tell(TVN_ITEMEXPANDED, action, 0, item, (0, 0));
        }
        if reset && self.lives() && self.valid(item) {
            while self.lives() && self.valid(item) && self.links(item).first != 0 {
                self.delete(self.links(item).first);
            }
            if self.lives() && self.valid(item) {
                self.change_state(item, TVIS_EXPANDEDONCE, 0);
            }
        }
        if self.lives() {
            self.settle();
            self.redraw();
        }
        true
    }

    /// Move the selection (0: to none): TVN_SELCHANGING, which may refuse,
    /// and TVN_SELCHANGED.
    fn select(self, item: u32, by: u32) -> bool {
        let old = get!(self, selected);
        if old == item {
            if item != 0 {
                self.ensure_visible(item);
            }
            return true;
        }
        if self.tell(TVN_SELCHANGING, by, old, item, (0, 0)) as u32 != 0 {
            return false;
        }
        if !self.lives() || item != 0 && !self.valid(item) {
            return false;
        }
        let old = get!(self, selected);
        if old != 0 {
            self.change_state(old, TVIS_SELECTED, 0);
        }
        set!(self, selected, item);
        if item != 0 {
            self.change_state(item, 0, TVIS_SELECTED);
            self.ensure_visible(item);
            if !self.lives() {
                return true;
            }
        }
        self.redraw();
        self.tell(TVN_SELCHANGED, by, old, item, (0, 0));
        if by != BY_PROGRAM && ctl::style(self.h) & TVS_SINGLEEXPAND != 0 && self.lives() && self.valid(item) {
            self.expand(item, TVE_EXPAND, true);
        }
        true
    }

    /// The children of `parent` in the order `after(a, b)` ("a belongs
    /// after b") gives.
    fn sort(mut self, parent: u32, after: impl Fn(u32, u32) -> bool) -> bool {
        let mut n = 0;
        let mut at = self.links(parent).first;
        while at != 0 {
            (n, at) = (n + 1, self.links(at).next);
        }
        let Some(list) = HeapBlock::new(4 * n.max(1) as u64) else { return false };
        let place = |i: u32| GuestPtr::<u32>::new(list.addr()).add(i as usize);
        at = self.links(parent).first;
        for i in 0..n {
            place(i as u32).write(at);
            at = self.links(at).next;
        }
        let Some((_own, order)) = ctl::sorted(n, |a, b| after(place(a).read(), place(b).read())) else { return false };
        // The callback may have changed the tree: only children still here
        // are moved.
        if !self.lives() {
            return false;
        }
        for i in order.iter() {
            let item = place(i).read();
            if self.valid(item) && self.links(item).parent == parent {
                self.unlink(item);
                self.link(item, parent, self.links(parent).last);
            }
        }
        self.redraw();
        true
    }

    fn sort_with(self, p: u64) -> u32 {
        let s = GuestPtr::<TvSortCb>::new(p).read();
        let Some(parent) = self.handle(nt_types::wide(s.parent)) else { return 0 };
        let data = |i: u32| if self.valid(i) { field!(self.at(i), Item.lparam).read() } else { 0 };
        let compare = nt_types::wide(s.compare);
        let extra = nt_types::wide_s(s.lparam);
        u32::from(
            self.sort(parent, |a, b| self.lives() && ptr::call3(compare, data(a), data(b), extra) as u32 as i32 > 0),
        )
    }

    /// The next state image of a check box, as a click or the space bar
    /// changes it (TVS_CHECKBOXES).
    fn toggle_check(self, item: u32) {
        let checked = self.state(item) & TVIS_STATEIMAGEMASK == 2 << 12;
        self.change_state(item, TVIS_STATEIMAGEMASK, if checked { 1 << 12 } else { 2 << 12 });
        self.redraw();
    }

    // -------------------------------------------------------- queries

    fn next_item(self, relation: u32, v: u64) -> u32 {
        let Some(item) = self.handle(v) else { return 0 };
        match (relation, item) {
            (0, _) => self.links(ROOT).first,
            (4, _) => self.links(item).first,
            (TVGN_FIRSTVISIBLE, _) => self.shown().nth(get!(self, top) as usize).unwrap_or(0),
            (TVGN_DROPHILITE, _) => get!(self, drop),
            (TVGN_CARET, _) => get!(self, selected),
            (0xA, _) => self.shown().last().unwrap_or(0),
            // TVGN_NEXTSELECTED: one item at most is selected.
            (0xB, ROOT) => get!(self, selected),
            (_, ROOT) => 0,
            (1, _) => self.links(item).next,
            (2, _) => self.links(item).prev,
            (3, _) => self.links(item).parent,
            (6, _) => self.next_shown(item),
            (7, _) => self.prev_shown(item),
            _ => 0,
        }
    }

    /// TVM_GETITEM.
    fn read_item(self, p: u64, ansi: bool) -> u32 {
        let p = GuestPtr::<TvItemExW>::new(p);
        let item = nt_types::wide(field!(p, TvItemExW.item).read()) as u32;
        if !self.valid(item) {
            return 0;
        }
        let mask = field!(p, TvItemExW.mask).read();
        if mask & TVIF_TEXT != 0 {
            let text = self.text(item);
            let to = nt_types::wide(field!(p, TvItemExW.text).read());
            ctl::put(to, field!(p, TvItemExW.cch_text_max).read(), text.at, ansi);
        }
        if mask & TVIF_IMAGE != 0 {
            field!(p, TvItemExW.image).write(self.image(item, false));
        }
        if mask & TVIF_SELECTEDIMAGE != 0 {
            field!(p, TvItemExW.selected_image).write(self.image(item, true));
        }
        let i = self.at(item).read();
        if mask & TVIF_CHILDREN != 0 {
            let n = if i.children == CALLBACK {
                i32::from(self.has_children(item))
            } else {
                i.children.max(i32::from(i.first != 0))
            };
            field!(p, TvItemExW.children).write(n);
        }
        if mask & TVIF_PARAM != 0 {
            field!(p, TvItemExW.lparam).write(nt_types::narrow(i.lparam));
        }
        if mask & TVIF_INTEGRAL != 0 {
            field!(p, TvItemExW.integral).write(i.integral);
        }
        if mask & TVIF_STATE != 0 {
            field!(p, TvItemExW.state).write(i.state);
        }
        1
    }

    /// What is at a point: the item and TVHT_*.
    fn hit(self, pt: (i32, i32)) -> (u32, u32) {
        let m = self.metrics();
        let c = m.client;
        let mut outside = 0;
        for (out, bit) in [(pt.1 < c.t, 0x100), (pt.1 >= c.b, 0x200), (pt.0 >= c.r, 0x400), (pt.0 < c.l, 0x800)] {
            if out {
                outside |= bit;
            }
        }
        if outside != 0 {
            return (0, outside);
        }
        let item = self.item_at(&m, pt.1);
        if item == 0 {
            return (0, tl::TVHT_NOWHERE);
        }
        let t = pt.1 / m.height * m.height;
        let text = self.text(item);
        let p = self.parts(&m, item, &text, t);
        let button = m.style & tl::TVS_HASBUTTONS != 0 && self.has_children(item);
        (item, tl::hit(&p, button, pt.0))
    }

    // -------------------------------------------------------- keys and the mouse

    fn key(self, vk: u64) {
        let item = get!(self, selected);
        if item == 0 {
            if let Some(first) = self.shown().next()
                && (0x21..=0x28).contains(&vk)
            {
                self.select(first, BY_KEYBOARD);
            }
            return;
        }
        let page = self.metrics().page() - 1;
        let l = self.links(item);
        let far = |step: &dyn Fn(u32) -> u32, n: i32| {
            (0..n.max(1)).fold(item, |at, _| match step(at) {
                0 => at,
                to => to,
            })
        };
        let to = match vk {
            0x21 => far(&|i| self.prev_shown(i), page),
            0x22 => far(&|i| self.next_shown(i), page),
            0x23 => self.shown().last().unwrap_or(item),
            0x24 => self.shown().next().unwrap_or(item),
            0x26 => self.prev_shown(item),
            0x28 => self.next_shown(item),
            0x08 => l.parent,
            // Left closes the item or goes to its parent, right opens it or
            // goes to its first child.
            0x25 if l.expanded && l.first != 0 => {
                self.expand(item, TVE_COLLAPSE, true);
                0
            }
            0x25 => l.parent,
            0x27 if l.expanded => l.first,
            0x27 | 0x6B => {
                self.expand(item, TVE_EXPAND, true);
                0
            }
            0x6D => {
                self.expand(item, TVE_COLLAPSE, true);
                0
            }
            0x6A => {
                // VK_MULTIPLY: everything under the item.
                let mut at = item;
                while at != 0 {
                    self.expand(at, TVE_EXPAND, true);
                    if !self.lives() || !self.valid(at) || !self.valid(item) {
                        return;
                    }
                    at = self.after(at, item);
                }
                0
            }
            0x20 if ctl::style(self.h) & TVS_CHECKBOXES != 0 => {
                self.toggle_check(item);
                0
            }
            _ => 0,
        };
        if to != 0 {
            self.select(to, BY_KEYBOARD);
        }
    }

    fn press(self, button: u32, pt: (i32, i32)) {
        if im::GetFocus() != self.h {
            im::SetFocus(self.h);
        }
        if !self.lives() {
            return;
        }
        let (item, what) = self.hit(pt);
        if button == 1 && what == tl::TVHT_ONITEMBUTTON {
            self.expand(item, TVE_TOGGLE, true);
            return;
        }
        set!(self, button, button);
        set!(self, press_x, pt.0);
        set!(self, press_y, pt.1);
        set!(self, pressed, if what & tl::TVHT_ONITEM != 0 || self.full_row(what) { item } else { 0 });
        im::SetCapture(self.h);
    }

    fn full_row(self, what: u32) -> bool {
        what & (tl::TVHT_ONITEMRIGHT | tl::TVHT_ONITEMINDENT) != 0 && ctl::style(self.h) & TVS_FULLROWSELECT != 0
    }

    /// The mouse moved with a button held: a drag begins once it is far
    /// enough.
    fn drag(self, pt: (i32, i32)) {
        let from = (get!(self, press_x), get!(self, press_y));
        let (button, item) = (get!(self, button), get!(self, pressed));
        if button == 0 || !self.valid(item) || !ctl::dragged(from, pt) || ctl::style(self.h) & TVS_DISABLEDRAGDROP != 0
        {
            return;
        }
        set!(self, button, 0);
        im::ReleaseCapture();
        self.tell(if button == 1 { TVN_BEGINDRAG } else { TVN_BEGINRDRAG }, 0, 0, item, from);
    }

    fn release(self, button: u32, pt: (i32, i32)) {
        if get!(self, button) != button {
            return;
        }
        set!(self, button, 0);
        im::ReleaseCapture();
        let item = get!(self, pressed);
        let refused = ctl::notify_code(self.h, if button == 1 { NM_CLICK } else { NM_RCLICK }) as u32 != 0;
        if refused || !self.lives() {
            return;
        }
        if button == 2 {
            // WM_CONTEXTMENU, at the point on the screen.
            let mut at = [pt.0, pt.1];
            im::ClientToScreen(self.h, GuestPtr::of(&mut at).addr());
            im::SendMessageW(self.h, 0x7B, self.h, ctl::pack(at[0], at[1]));
            return;
        }
        if !self.valid(item) {
            return;
        }
        let what = self.hit(pt).1;
        if what == tl::TVHT_ONITEMSTATEICON && ctl::style(self.h) & TVS_CHECKBOXES != 0 {
            self.toggle_check(item);
            return;
        }
        self.select(item, BY_MOUSE);
    }

    fn scroll(self, bar: i32, wp: u64) {
        let m = self.metrics();
        let (at, page) = if bar == VERT { (get!(self, top), m.page()) } else { (get!(self, left), m.client.width()) };
        let line = if bar == VERT { 1 } else { m.indent };
        let Some(to) = ctl::scrolled(self.h, bar, wp, at, line, page) else { return };
        if bar == VERT {
            set!(self, top, to.max(0));
        } else {
            set!(self, left, to.max(0));
        }
        self.settle();
        if at != if bar == VERT { get!(self, top) } else { get!(self, left) } {
            self.redraw();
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
        let m = self.metrics();
        let mut nm = NmTvCustomDraw::default();
        let p = GuestPtr::of(&mut nm);
        let stage = |stage: u32, r: Rect, item: u32, state: u32, data: u64| {
            ctl::custom_draw(self.h, p.addr(), stage, hdc, r, u64::from(item), state, data)
        };
        ctl::fill_rgb(hdc, m.client, self.back());
        let first = stage(CDDS_PREPAINT, m.client, 0, 0, 0);
        if first & CDRF_SKIPDEFAULT != 0 || !self.lives() {
            return;
        }
        let focus = im::GetFocus() == self.h;
        let mut item = self.shown().nth(get!(self, top) as usize).unwrap_or(0);
        let (mut t, mut widest) = (0, 0);
        while item != 0 && t < m.client.b {
            let text = self.text(item);
            if !self.lives() || !self.valid(item) {
                return;
            }
            let parts = self.parts(&m, item, &text, t);
            widest = widest.max(parts.label.r + get!(self, left));
            let state = self.state(item);
            let marked = state & TVIS_DROPHILITED != 0;
            let selected = state & TVIS_SELECTED != 0 && get!(self, drop) == 0;
            let (ink, paper) = if marked || selected && focus {
                (im::GetSysColor(COLOR_HIGHLIGHTTEXT), im::GetSysColor(COLOR_HIGHLIGHT))
            } else if selected && m.style & TVS_SHOWSELALWAYS != 0 {
                (im::GetSysColor(COLOR_BTNTEXT), im::GetSysColor(COLOR_BTNFACE))
            } else {
                let c = get!(self, text);
                (if c == CLR_NONE { im::GetSysColor(COLOR_WINDOWTEXT) } else { c }, self.back())
            };
            let row = Rect { l: m.client.l, t, r: m.client.r, b: parts.label.b };
            let data = field!(self.at(item), Item.lparam).read();
            field!(p, NmTvCustomDraw.text_color).write(ink);
            field!(p, NmTvCustomDraw.back_color).write(paper);
            field!(p, NmTvCustomDraw.level).write(self.level(item));
            let mut shown = 0;
            if selected {
                shown |= CDIS_SELECTED;
                if focus {
                    shown |= CDIS_FOCUS;
                }
            }
            let answer =
                if first & CDRF_NOTIFYITEMDRAW != 0 { stage(CDDS_ITEMPREPAINT, row, item, shown, data) } else { 0 };
            if !self.lives() || !self.valid(item) {
                return;
            }
            if answer & CDRF_SKIPDEFAULT == 0 {
                let ink = field!(p, NmTvCustomDraw.text_color).read();
                let paper = field!(p, NmTvCustomDraw.back_color).read();
                self.draw_row(hdc, &m, item, &parts, &text, (ink, paper), selected);
                if !self.lives() || !self.valid(item) {
                    return;
                }
                if selected && focus && im::SendMessageW(self.h, 0x129, 0, 0) & 1 == 0 {
                    let mut a = ctl::arr(parts.label);
                    im::DrawFocusRect(hdc, GuestPtr::of(&mut a).addr());
                }
            }
            if answer & CDRF_NOTIFYPOSTPAINT != 0 {
                stage(CDDS_ITEMPOSTPAINT, row, item, shown, data);
                if !self.lives() || !self.valid(item) {
                    return;
                }
            }
            t = parts.label.b;
            item = self.next_shown(item);
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            stage(CDDS_POSTPAINT, m.client, 0, 0, 0);
            if !self.lives() {
                return;
            }
        }
        if widest > get!(self, widest) {
            set!(self, widest, widest);
            self.settle();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(self, hdc: u64, m: &Metrics, item: u32, p: &Parts, text: &Text, colours: (u32, u32), selected: bool) {
        if m.style & tl::TVS_HASLINES != 0 {
            self.draw_lines(hdc, m, item, p);
        }
        if m.style & tl::TVS_HASBUTTONS != 0 && !p.button.is_empty() && self.has_children(item) {
            draw_button(hdc, p.button, self.state(item) & TVIS_EXPANDED != 0, self.back());
        }
        let middle = |r: Rect, h: i32| r.t + (r.height() - h) / 2;
        let state = (self.state(item) & TVIS_STATEIMAGEMASK) >> 12;
        if state != 0 {
            ctl::draw_image(get!(self, states), state as i32, hdc, p.state.l, middle(p.state, m.state.1));
        }
        ctl::draw_image(get!(self, images), self.image(item, selected), hdc, p.image.l, middle(p.image, m.image.1));
        let label = if m.style & TVS_FULLROWSELECT != 0 && m.style & tl::TVS_HASLINES == 0 {
            Rect { r: m.client.r.max(p.label.r), ..p.label }
        } else {
            p.label
        };
        if colours.1 != self.back() {
            ctl::fill_rgb(hdc, label, colours.1);
        }
        let old = im::SelectObject(hdc, self.font_of(item));
        let r = Rect { l: label.l + 2, ..label };
        ctl::text(hdc, r, text.at, text.n, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_NOCLIP, colours.0);
        im::SelectObject(hdc, old);
    }

    /// The dotted lines through the item's cell and its parents'.
    fn draw_lines(self, hdc: u64, m: &Metrics, item: u32, p: &Parts) {
        if p.button.is_empty() {
            return;
        }
        let (r, l) = (p.button, self.links(item));
        let (cx, cy) = ((r.l + r.r) / 2, (r.t + r.b) / 2);
        let above = l.prev != 0 || l.parent != ROOT;
        let from = if above { r.t } else { cy };
        let to = if l.next != 0 { r.b } else { cy + 1 };
        let colour = match get!(self, line) {
            CLR_NONE | CLR_DEFAULT => im::GetSysColor(COLOR_BTNSHADOW),
            c => c,
        };
        dots(hdc, Rect { l: cx, t: from, r: cx + 1, b: to }, colour);
        dots(hdc, Rect { l: cx, t: cy, r: r.r, b: cy + 1 }, colour);
        let (mut x, mut at) = (cx, l.parent);
        while at != ROOT {
            x -= m.indent;
            let up = self.links(at);
            if up.next != 0 && (up.parent != ROOT || m.style & tl::TVS_LINESATROOT != 0) {
                dots(hdc, Rect { l: x, t: r.t, r: x + 1, b: r.b }, colour);
            }
            at = up.parent;
        }
    }

    // -------------------------------------------------------- messages

    fn set_images(self, which: u64, list: u64) -> u64 {
        let old = if which == 2 { get!(self, states) } else { get!(self, images) };
        if which == 2 {
            set!(self, states, list);
            set!(self, own_states, 0);
        } else {
            set!(self, images, list);
        }
        self.redraw();
        old
    }

    fn check_boxes(self) {
        if ctl::style(self.h) & TVS_CHECKBOXES != 0 && get!(self, states) == 0 {
            set!(self, states, ctl::check_images(1));
            set!(self, own_states, 1);
        }
    }

    fn destroy(self) {
        self.delete(ROOT);
        if !self.lives() {
            return;
        }
        self.items().clear();
        set!(self, free, 0);
        if get!(self, own_states) != 0 {
            crate::imagelist::ImageList_Destroy(nt_types::narrow(get!(self, states)));
            set!(self, states, 0);
        }
        self.drop_bold();
    }

    fn drop_bold(self) {
        if get!(self, bold) != 0 {
            im::DeleteObject(get!(self, bold));
            set!(self, bold, 0);
        }
    }
}

const TVI_ROOT: u32 = 0xFFFF_0000;
const TVI_FIRST: u32 = 0xFFFF_0001;
const TVI_LAST: u32 = 0xFFFF_0002;
const TVI_SORT: u32 = 0xFFFF_0003;

/// The font with FW_BOLD.
fn bold_of(font: u64) -> u64 {
    let mut lf = nt_types::abi::LogFontW::default();
    let p = GuestPtr::of(&mut lf);
    im::GetObjectW(font, size_of::<nt_types::abi::LogFontW>() as i32, p.addr());
    lf.weight = 700;
    im::CreateFontIndirectW(GuestPtr::of(&mut lf).addr())
}

/// Every other pixel of a line one pixel thick.
fn dots(hdc: u64, r: Rect, colour: u32) {
    let brush = im::CreateSolidBrush(colour);
    let across = r.width() > r.height();
    let start = (r.l + r.t) & 1;
    for i in (start..if across { r.width() } else { r.height() }).step_by(2) {
        let (x, y) = if across { (r.l + i, r.t) } else { (r.l, r.t + i) };
        let mut a = [x, y, x + 1, y + 1];
        im::FillRect(hdc, GuestPtr::of(&mut a).addr(), brush);
    }
    im::DeleteObject(brush);
}

/// The 9 by 9 plus or minus box.
fn draw_button(hdc: u64, cell: Rect, open: bool, back: u32) {
    let (cx, cy) = ((cell.l + cell.r) / 2, (cell.t + cell.b) / 2);
    let box_ = Rect { l: cx - 4, t: cy - 4, r: cx + 5, b: cy + 5 };
    ctl::fill_rgb(hdc, box_, back);
    ctl::frame(hdc, box_, COLOR_BTNSHADOW);
    ctl::fill(hdc, Rect { l: cx - 2, t: cy, r: cx + 3, b: cy + 1 }, COLOR_WINDOWTEXT);
    if !open {
        ctl::fill(hdc, Rect { l: cx, t: cy - 2, r: cx + 1, b: cy + 3 }, COLOR_WINDOWTEXT);
    }
}

pub(crate) fn register() -> bool {
    let p: extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64 = proc;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn create(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    if !ctl::create_block(h, lp, (size_of::<Block>() / 8) as u64) {
        return 0;
    }
    if let Some(c) = Ctl::new(h) {
        set!(c, text, CLR_NONE);
        set!(c, back, CLR_NONE);
        set!(c, line, CLR_DEFAULT);
        c.check_boxes();
    }
    im::DefWindowProcW(h, m, wp, lp)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if m == WM_NCCREATE {
        return create(h, m, wp, lp);
    }
    let Some(c) = Ctl::new(h) else { return im::DefWindowProcW(h, m, wp, lp) };
    let swap = |f: GuestPtr<u32>, v: u32| {
        let old = f.read();
        f.write(v);
        c.redraw();
        u64::from(old)
    };
    match m {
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
            c.drop_bold();
            set!(c, widest, 0);
            ctl::default(h, m, wp, lp)
        }
        WM_SIZE => {
            c.settle();
            c.redraw();
            0
        }
        WM_STYLECHANGED => {
            c.check_boxes();
            c.redraw();
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            c.redraw();
            ctl::notify_code(h, if m == WM_SETFOCUS { NM_SETFOCUS } else { NM_KILLFOCUS });
            0
        }
        // DLGC_WANTARROWS | DLGC_WANTCHARS.
        WM_GETDLGCODE => 0x81,
        WM_KEYDOWN => {
            let mut nm = NmLvKeyDown { vkey: wp as u16, ..NmLvKeyDown::default() };
            ctl::notify(h, GuestPtr::of(&mut nm).addr(), TVN_KEYDOWN);
            if c.lives() {
                if wp == 0x0D {
                    ctl::notify_code(h, NM_RETURN);
                } else {
                    c.key(wp);
                }
            }
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            c.press(if m == WM_LBUTTONDOWN { 1 } else { 2 }, ctl::point(lp));
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            c.release(if m == WM_LBUTTONUP { 1 } else { 2 }, ctl::point(lp));
            0
        }
        WM_LBUTTONDBLCLK => {
            let (item, what) = c.hit(ctl::point(lp));
            if ctl::notify_code(h, NM_DBLCLK) as u32 == 0 && c.lives() && c.valid(item) {
                if what == tl::TVHT_ONITEMSTATEICON && ctl::style(h) & TVS_CHECKBOXES != 0 {
                    c.toggle_check(item);
                } else if what & (tl::TVHT_ONITEM | tl::TVHT_ONITEMBUTTON) != 0 {
                    c.expand(item, TVE_TOGGLE, true);
                }
            }
            0
        }
        WM_RBUTTONDBLCLK => {
            ctl::notify_code(h, NM_RDBLCLK);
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
            let to = get!(c, top) - i32::from((wp >> 16) as u16 as i16) * 3 / 120;
            set!(c, top, to.max(0));
            c.settle();
            c.redraw();
            0
        }
        TVM_INSERTITEMA | TVM_INSERTITEMW => u64::from(c.insert(lp, m == TVM_INSERTITEMA)),
        TVM_DELETEITEM => {
            let Some(item) = c.handle(lp) else { return 0 };
            c.delete(item);
            1
        }
        TVM_EXPAND => {
            let item = lp as u32;
            u64::from(c.valid(item) && c.expand(item, wp as u32, false))
        }
        TVM_GETITEMRECT => {
            if lp == 0 {
                return 0;
            }
            // The rectangle's first bytes hold the item.
            let item = nt_types::wide(GuestPtr::<Ptr>::new(lp).read()) as u32;
            if !c.valid(item) {
                return 0;
            }
            c.settle();
            let mt = c.metrics();
            let Some(t) = c.top_of(&mt, item) else { return 0 };
            let text = c.text(item);
            let p = c.parts(&mt, item, &text, t);
            let r = if wp as u32 != 0 { p.label } else { Rect { l: mt.client.l, r: mt.client.r, ..p.label } };
            ctl::write_rect(lp, r);
            u64::from(r.b > mt.client.t && r.t < mt.client.b)
        }
        TVM_GETCOUNT => u64::from(get!(c, count)),
        TVM_GETSELECTEDCOUNT => u64::from(get!(c, selected) != 0),
        TVM_GETINDENT => c.metrics().indent as u32 as u64,
        TVM_SETINDENT => {
            // The default is the least (Learn).
            set!(c, indent, (wp as u32 as i32).max(ctl::image_size(get!(c, images)).0));
            c.redraw();
            0
        }
        TVM_GETIMAGELIST => {
            if wp == 2 {
                get!(c, states)
            } else {
                get!(c, images)
            }
        }
        TVM_SETIMAGELIST => c.set_images(wp, lp),
        TVM_GETNEXTITEM => {
            c.settle();
            u64::from(c.next_item(wp as u32, lp))
        }
        TVM_SELECTITEM => {
            let item = match lp as u32 {
                0 => 0,
                i if c.valid(i) => i,
                _ => return 0,
            };
            match wp as u32 & 0xF {
                TVGN_CARET => u64::from(c.select(item, BY_PROGRAM)),
                TVGN_DROPHILITE => {
                    let old = get!(c, drop);
                    if c.valid(old) {
                        c.change_state(old, TVIS_DROPHILITED, 0);
                    }
                    set!(c, drop, item);
                    if item != 0 {
                        c.change_state(item, 0, TVIS_DROPHILITED);
                    }
                    c.redraw();
                    1
                }
                TVGN_FIRSTVISIBLE if item != 0 => {
                    c.ensure_visible(item);
                    if c.lives()
                        && c.valid(item)
                        && let Some(row) = c.row(item)
                    {
                        set!(c, top, row as i32);
                        c.settle();
                        c.redraw();
                    }
                    1
                }
                _ => 0,
            }
        }
        TVM_GETITEMA | TVM_GETITEMW => u64::from(c.read_item(lp, m == TVM_GETITEMA)),
        TVM_SETITEMA | TVM_SETITEMW => {
            let p = GuestPtr::<TvItemExW>::new(lp);
            let item = nt_types::wide(field!(p, TvItemExW.item).read()) as u32;
            if !c.valid(item) {
                return 0;
            }
            c.assign(item, p, m == TVM_SETITEMA);
            c.redraw();
            1
        }
        TVM_GETITEMSTATE => {
            if c.valid(wp as u32) {
                u64::from(c.state(wp as u32) & lp as u32)
            } else {
                0
            }
        }
        TVM_GETVISIBLECOUNT => {
            let mt = c.metrics();
            (mt.client.height() / mt.height) as u64
        }
        TVM_HITTEST => {
            c.settle();
            let p = GuestPtr::<TvHitTestInfo>::new(lp);
            let pt = field!(p, TvHitTestInfo.pt).read();
            let (item, flags) = c.hit((pt.x, pt.y));
            field!(p, TvHitTestInfo.flags).write(flags);
            field!(p, TvHitTestInfo.item).write(nt_types::narrow(u64::from(item)));
            u64::from(item)
        }
        TVM_SORTCHILDREN => {
            let Some(parent) = c.handle(lp) else { return 0 };
            u64::from(c.sort(parent, |a, b| {
                c.lives() && c.valid(a) && c.valid(b) && im::lstrcmpiW(c.text(a).at, c.text(b).at) > 0
            }))
        }
        TVM_SORTCHILDRENCB => u64::from(c.sort_with(lp)),
        TVM_ENSUREVISIBLE => u64::from(c.valid(lp as u32) && c.ensure_visible(lp as u32)),
        TVM_SETTOOLTIPS => {
            let old = get!(c, tip);
            set!(c, tip, wp);
            old
        }
        TVM_GETTOOLTIPS => get!(c, tip),
        TVM_SETITEMHEIGHT => {
            let old = c.metrics().height;
            let v = i32::from(wp as u16 as i16);
            let even = ctl::style(h) & TVS_NONEVENHEIGHT == 0;
            set!(
                c,
                height,
                if v == -1 {
                    0
                } else if even {
                    (v & !1).max(1)
                } else {
                    v.max(1)
                }
            );
            c.redraw();
            old as u32 as u64
        }
        TVM_GETITEMHEIGHT => c.metrics().height as u32 as u64,
        TVM_SETBKCOLOR => swap(field!(c.b, Block.back), lp as u32),
        TVM_SETTEXTCOLOR => swap(field!(c.b, Block.text), lp as u32),
        TVM_SETLINECOLOR => swap(field!(c.b, Block.line), lp as u32),
        TVM_GETBKCOLOR => u64::from(get!(c, back)),
        TVM_GETTEXTCOLOR => u64::from(get!(c, text)),
        TVM_GETLINECOLOR => u64::from(get!(c, line)),
        TVM_SETEXTENDEDSTYLE => {
            let old = get!(c, ex_style);
            let mask = if wp as u32 == 0 { u32::MAX } else { wp as u32 };
            set!(c, ex_style, old & !mask | lp as u32 & mask);
            0
        }
        TVM_GETEXTENDEDSTYLE => u64::from(get!(c, ex_style)),
        _ => ctl::default(h, m, wp, lp),
    }
}
