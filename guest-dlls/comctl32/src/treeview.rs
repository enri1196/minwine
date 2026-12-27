//! `SysTreeView32` (D1142): the items and their notifications, the
//! selection, expanding, scrolling, the keys, the mouse, check boxes, custom
//! drawing and the classic look. The order of the items and where their
//! parts are is `controls::treeview`'s.
//!
//! An item's handle is its slot's number plus one. Label editing, the
//! insertion mark, drag images and items higher than a row (`iIntegral` is
//! only kept) are not here yet.

use controls::theme::Rect;
use controls::treeview::{self as tl, Links, Parts, ROOT, Tree, Widths};
use guest_common::field;
use guest_common::ptr::{GuestFn, GuestPtr, GuestSlice};
use nt_types::Ptr;
use nt_types::abi::{
    CreateStructW, NmLvKeyDown, NmTreeViewW, NmTvCustomDraw, NmTvDispInfoW, Point, TvHitTestInfo, TvInsertStructW,
    TvItemExW, TvItemW, TvSortCb,
};

use crate::ctl::*;
use crate::imports::{self as im, HeapBlock};

/// "SysTreeView32".
#[rustfmt::skip]
const CLASS: &[u16] = &[83, 121, 115, 84, 114, 101, 101, 86, 105, 101, 119, 51, 50, 0];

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

const TVGN_ROOT: u32 = 0;
const TVGN_NEXT: u32 = 1;
const TVGN_PREVIOUS: u32 = 2;
const TVGN_PARENT: u32 = 3;
const TVGN_CHILD: u32 = 4;
const TVGN_FIRSTVISIBLE: u32 = 5;
const TVGN_NEXTVISIBLE: u32 = 6;
const TVGN_PREVIOUSVISIBLE: u32 = 7;
const TVGN_DROPHILITE: u32 = 8;
const TVGN_CARET: u32 = 9;
const TVGN_LASTVISIBLE: u32 = 0xA;
const TVGN_NEXTSELECTED: u32 = 0xB;

/// TVM_SETIMAGELIST's state image list.
const TVSIL_STATE: u64 = 2;

const TVI_ROOT: u32 = 0xFFFF_0000;
const TVI_FIRST: u32 = 0xFFFF_0001;
const TVI_LAST: u32 = 0xFFFF_0002;
const TVI_SORT: u32 = 0xFFFF_0003;

const VK_BACK: u64 = 0x08;
const VK_MULTIPLY: u64 = 0x6A;
const VK_ADD: u64 = 0x6B;
const VK_SUBTRACT: u64 = 0x6D;

const WM_CONTEXTMENU: u32 = 0x7B;

/// I_IMAGECALLBACK and I_CHILDRENCALLBACK.
const CALLBACK: i32 = -1;
const CLR_NONE: u32 = 0xFFFF_FFFF;
const CLR_DEFAULT: u32 = 0xFF00_0000;

const CDDS_ITEMPREPAINT: u32 = CDDS_ITEM | CDDS_PREPAINT;
const CDDS_ITEMPOSTPAINT: u32 = CDDS_ITEM | CDDS_POSTPAINT;

/// What moved the selection: TVN_SELCHANGED's action (TVC_*).
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Program = 0,
    Mouse = 1,
    Keyboard = 2,
}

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
        text: Slot<ItemText> = 24,
        lparam: Slot<LParam> = 32,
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
    pub(crate) struct TreeView {
        common: ControlCommon = 0,
        items: ItemSlots = 32,
        images: Slot<HImageList> = 56,
        states: Slot<HImageList> = 64,
        /// `states` was made for TVS_CHECKBOXES.
        own_states: Slot<bool> = 72,
        tip: Slot<Hwnd> = 80,
        /// The font with FW_BOLD, once an item needed it.
        bold: Slot<HFont> = 88,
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
        /// The mouse [`Button`] held, where it went down and on which item.
        button: u32 = 152,
        press_x: i32 = 156,
        press_y: i32 = 160,
        pressed: u32 = 164,
        /// The widest row seen, for the horizontal scroll bar.
        widest: i32 = 168,
        _pad: [u32; 3] = 172,
    }
}

impl Tree for Ctl<TreeView> {
    fn links(&self, item: u32) -> Links {
        if item == ROOT {
            return Links {
                first: get!(self, TreeView.root_first),
                last: get!(self, TreeView.root_last),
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
            set!(self, TreeView.root_first, l.first);
            set!(self, TreeView.root_last, l.last);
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

/// The number in a program's HTREEITEM: a slot's plus one, or `TVI_*`.
fn number(h: HTreeItem) -> u32 {
    h.wide() as u32
}

/// An item's number as the program's HTREEITEM.
fn handle(item: u32) -> HTreeItem {
    HTreeItem::from_wide(item.into())
}

/// In every method an `item` is the number in its handle. A send may have
/// removed the item as well as ended the control: [`valid`](Self::valid) says
/// whether it is there still.
impl Ctl<TreeView> {
    fn items(self) -> Items<Item> {
        Items::new(field!(self.block, TreeView.items))
    }

    /// The slot of an item that [`valid`](Self::valid) knows.
    fn at(self, item: u32) -> GuestPtr<Item> {
        self.items().at(item as usize - 1)
    }

    fn valid(self, item: u32) -> bool {
        item != 0 && item as usize <= self.items().len() && field!(self.at(item), Item.used).get() != 0
    }

    /// The item a program's HTREEITEM names; TVI_ROOT and NULL are [`ROOT`].
    fn named(self, h: HTreeItem) -> Option<u32> {
        match number(h) {
            0 | TVI_ROOT => Some(ROOT),
            i if self.valid(i) => Some(i),
            _ => None,
        }
    }

    fn state(self, item: u32) -> u32 {
        field!(self.at(item), Item.state).get()
    }

    fn is(self, item: u32, state: u32) -> bool {
        self.state(item) & state != 0
    }

    fn change_state(self, item: u32, clear: u32, to: u32) {
        let state = field!(self.at(item), Item.state);
        state.set(state.get() & !clear | to);
    }

    // -------------------------------------------------------- notifications

    /// What NMTREEVIEW tells about an item: TVIF_HANDLE, TVIF_STATE,
    /// TVIF_PARAM and the images.
    fn told(self, item: u32) -> TvItemW {
        if !self.valid(item) {
            return TvItemW::default();
        }
        let i = self.at(item).read();
        TvItemW {
            mask: TVIF_HANDLE | TVIF_STATE | TVIF_PARAM | TVIF_IMAGE | TVIF_SELECTEDIMAGE,
            item: handle(item).raw(),
            state: i.state,
            state_mask: u32::MAX,
            image: i.image,
            selected_image: i.selected_image,
            lparam: i.lparam.get().raw(),
            ..TvItemW::default()
        }
    }

    fn tell(self, code: Code, action: u32, old: u32, new: u32, (x, y): (i32, i32)) -> Alive<LResult> {
        let mut nm = NmTreeViewW {
            action,
            old: self.told(old),
            new: self.told(new),
            point: Point { x, y },
            ..NmTreeViewW::default()
        };
        self.notify(&mut nm, self.code(code))
    }

    /// TVN_GETDISPINFO for what the item leaves to the parent; the answer.
    fn ask_item(self, item: u32, mask: u32, buffer: GuestPtr<u16>) -> Alive<TvItemW> {
        let mut nm = NmTvDispInfoW {
            item: TvItemW {
                mask: mask | TVIF_HANDLE | TVIF_PARAM | TVIF_STATE,
                text: buffer.arg(),
                cch_text_max: if buffer.is_null() { 0 } else { CALLBACK_TEXT },
                ..self.told(item)
            },
            ..NmTvDispInfoW::default()
        };
        self.notify(&mut nm, self.code(TVN_GETDISPINFO))?;
        Ok(nm.item)
    }

    fn text(self, item: u32) -> Alive<Text> {
        let own = field!(self.at(item), Item.text).get();
        if !own.is_callback() {
            return Ok(Text::stored(own));
        }
        self.ask_text(|buffer, _| {
            let answer = self.ask_item(item, TVIF_TEXT, buffer)?;
            Ok(GuestPtr::new(nt_types::wide(answer.text)))
        })
    }

    /// The image to draw for the item, selected or not.
    fn image(self, item: u32, selected: bool) -> Alive<i32> {
        let i = self.at(item).read();
        let (own, mask) = if selected { (i.selected_image, TVIF_SELECTEDIMAGE) } else { (i.image, TVIF_IMAGE) };
        if own != CALLBACK {
            return Ok(own);
        }
        let answer = self.ask_item(item, mask, GuestPtr::null())?;
        Ok(if selected { answer.selected_image } else { answer.image })
    }

    fn has_children(self, item: u32) -> Alive<bool> {
        let i = self.at(item).read();
        Ok(if i.children == CALLBACK {
            self.ask_item(item, TVIF_CHILDREN, GuestPtr::null())?.children != 0
        } else {
            i.first != 0 || i.children > 0
        })
    }

    // -------------------------------------------------------- layout

    fn metrics(self) -> Metrics {
        let style = self.style();
        let image = get!(self, TreeView.images).image_size();
        let state = get!(self, TreeView.states).image_size();
        let mut height = get!(self, TreeView.height);
        if height <= 0 {
            height = (self.font_height(self.font()) + 3).max(image.1).max(state.1).max(1);
            if style & TVS_NONEVENHEIGHT == 0 {
                height += height & 1;
            }
        }
        let indent = match get!(self, TreeView.indent) {
            0 => image.0.max(16) + 3,
            i => i,
        };
        Metrics { style, client: self.client(), height, indent, image, state }
    }

    fn font_of(self, item: u32) -> HFont {
        let font = self.font();
        if !self.is(item, TVIS_BOLD) {
            return font;
        }
        if get!(self, TreeView.bold).is_null() {
            let mut lf = font.logfont().unwrap_or_default();
            lf.weight = 700;
            set!(self, TreeView.bold, HFont::like(lf));
        }
        get!(self, TreeView.bold)
    }

    fn drop_bold(self) {
        field!(self.block, TreeView.bold).swap(HFont::NULL).delete();
    }

    /// The parts of the item in the row from `t`, its text measured.
    fn parts(self, m: &Metrics, item: u32, text: &Text, t: i32) -> Parts {
        let width = self.extent(self.font_of(item), text.chars()).0;
        field!(self.at(item), Item.width).set(width);
        let state = if self.is(item, TVIS_STATEIMAGEMASK) { m.state.0 } else { 0 };
        let w = Widths { indent: m.indent, state, image: m.image.0, text: width };
        tl::parts(m.style, self.level(item), w, -get!(self, TreeView.left), t, t + m.height)
    }

    /// The item's row and top, scrolled; `None` when a parent is collapsed.
    fn top_of(self, m: &Metrics, item: u32) -> Option<i32> {
        let row = self.is_shown(item).then(|| self.row(item)).flatten()?;
        Some((row as i32 - get!(self, TreeView.top)) * m.height)
    }

    /// The item in the row `y` is in.
    fn item_at(self, m: &Metrics, y: i32) -> u32 {
        if y < 0 {
            return 0;
        }
        let row = get!(self, TreeView.top) + y / m.height;
        self.shown().nth(row as usize).unwrap_or(0)
    }

    /// Scroll to where the rows reach, and the scroll bars with it.
    fn settle(self) -> Alive {
        let mut m = self.metrics();
        // Showing one bar can make the other necessary.
        for _ in 0..2 {
            let rows = self.shown().count() as i32;
            let page = m.page();
            set!(self, TreeView.top, get!(self, TreeView.top).min(rows - page).max(0));
            let wide = if m.style & (TVS_NOSCROLL | TVS_NOHSCROLL) != 0 { 0 } else { get!(self, TreeView.widest) };
            set!(self, TreeView.left, get!(self, TreeView.left).min(wide - m.client.width()).max(0));
            // A bar that comes or goes sends the window its new size.
            if m.style & TVS_NOSCROLL == 0 {
                self.set_scroll(Bar::Vert, rows, page, get!(self, TreeView.top));
                self.alive()?;
            }
            self.set_scroll(Bar::Horz, wide, m.client.width(), get!(self, TreeView.left));
            self.alive()?;
            let now = self.client();
            if now == m.client {
                break;
            }
            m.client = now;
        }
        Ok(())
    }

    fn settle_and_redraw(self) -> Alive {
        self.settle()?;
        self.redraw();
        Ok(())
    }

    /// Show the item: its parents expanded, and scrolled into view. Did it
    /// scroll?
    fn ensure_visible(self, item: u32) -> Alive<bool> {
        let mut at = self.links(item).parent;
        while at != ROOT {
            if !self.is(at, TVIS_EXPANDED) {
                self.expand(at, TVE_EXPAND, false)?;
                if !self.valid(item) || !self.valid(at) {
                    return Ok(false);
                }
            }
            at = self.links(at).parent;
        }
        let m = self.metrics();
        let Some(row) = self.row(item) else { return Ok(false) };
        let (row, was) = (row as i32, get!(self, TreeView.top));
        set!(self, TreeView.top, was.min(row).max(row - m.page() + 1));
        self.settle()?;
        let moved = get!(self, TreeView.top) != was;
        if moved {
            self.redraw();
        }
        Ok(moved)
    }

    // -------------------------------------------------------- changes

    /// Set what the mask names from a program's TVITEM(EX).
    fn assign(self, item: u32, p: GuestPtr<TvItemExW>, ansi: bool) {
        let mask = field!(p, TvItemExW.mask).read();
        let has = |bit: u32| mask & bit != 0;
        let at = self.at(item);
        if has(TVIF_TEXT) {
            let text = ItemText::given_or_marked(field!(p, TvItemExW.text).read(), ansi);
            field!(at, Item.text).swap(text).free();
        }
        if has(TVIF_IMAGE) {
            field!(at, Item.image).set(field!(p, TvItemExW.image).read());
        }
        if has(TVIF_SELECTEDIMAGE) {
            field!(at, Item.selected_image).set(field!(p, TvItemExW.selected_image).read());
        }
        if has(TVIF_PARAM) {
            field!(at, Item.lparam).set(LParam::new(field!(p, TvItemExW.lparam).read()));
        }
        if has(TVIF_CHILDREN) {
            field!(at, Item.children).set(field!(p, TvItemExW.children).read());
        }
        if has(TVIF_INTEGRAL) {
            field!(at, Item.integral).set(field!(p, TvItemExW.integral).read());
        }
        if has(TVIF_STATE) {
            let changes = field!(p, TvItemExW.state_mask).read();
            self.change_state(item, changes, field!(p, TvItemExW.state).read() & changes);
        }
    }

    /// A slot for a new item: a free one, or one more; `None` without memory.
    fn slot(self) -> Option<u32> {
        let free = get!(self, TreeView.free);
        if free != 0 {
            set!(self, TreeView.free, field!(self.at(free), Item.next).get());
            return Some(free);
        }
        self.items().insert(usize::MAX)?;
        Some(self.items().len() as u32)
    }

    /// TVM_INSERTITEM: the new item, 0 without one.
    fn insert(mut self, p: GuestPtr<TvInsertStructW>, ansi: bool) -> Alive<u32> {
        let parent = field!(p, TvInsertStructW.parent).read();
        let Some(parent) = self.named(HTreeItem::from_wide(nt_types::wide(parent))) else { return Ok(0) };
        let after = number(HTreeItem::from_wide(nt_types::wide(field!(p, TvInsertStructW.after).read())));
        let Some(item) = self.slot() else { return Ok(0) };
        self.at(item).write(Item {
            parent: 0,
            first: 0,
            last: 0,
            next: 0,
            prev: 0,
            used: 1,
            text: Slot::new(ItemText::NONE),
            lparam: Slot::new(LParam::ZERO),
            state: if self.has(TVS_CHECKBOXES) { 1 << 12 } else { 0 },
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
            TVI_SORT => self.sorted_after(item, parent)?,
            a if a != TVI_LAST && self.valid(a) && self.links(a).parent == parent => a,
            _ => self.links(parent).last,
        };
        self.link(item, parent, after);
        set!(self, TreeView.count, get!(self, TreeView.count) + 1);
        // A selected item given at once is the selection.
        if self.is(item, TVIS_SELECTED) {
            self.change_state(item, TVIS_SELECTED, 0);
            self.select(item, By::Program)?;
        }
        self.redraw();
        Ok(item)
    }

    /// The child of `parent` that TVI_SORT puts `item` after.
    fn sorted_after(self, item: u32, parent: u32) -> Alive<u32> {
        let text = self.text(item)?;
        let mut after = ROOT;
        let mut at = self.links(parent).first;
        while at != 0 && im::lstrcmpiW(self.text(at)?.chars().ptr(), text.chars().ptr()) <= 0 {
            (after, at) = (at, self.links(at).next);
        }
        Ok(after)
    }

    /// The item and everything under it out, each told with TVN_DELETEITEM.
    /// Under [`ROOT`], every item.
    fn delete(self, item: u32) -> Alive {
        // The selection leaves first, to a neighbour.
        let selected = get!(self, TreeView.selected);
        if selected != 0 && self.is_under(selected, item) {
            if item == ROOT {
                self.change_state(selected, TVIS_SELECTED, 0);
                set!(self, TreeView.selected, 0);
            } else {
                let l = self.links(item);
                let to = [l.next, l.prev, l.parent].into_iter().find(|&i| i != 0).unwrap_or(0);
                self.select(to, By::Program)?;
                if !self.valid(item) {
                    return Ok(());
                }
            }
        }
        loop {
            let at = self.deepest(item);
            if at == ROOT {
                break;
            }
            self.tell(TVN_DELETEITEM, 0, at, 0, (0, 0))?;
            if !self.valid(at) || self.links(at).first != 0 {
                return Ok(());
            }
            self.free_item(at);
            if at == item {
                break;
            }
        }
        if get!(self, TreeView.count) == 0 {
            set!(self, TreeView.widest, 0);
        }
        self.redraw();
        Ok(())
    }

    /// The item, which has no children, out of the tree, its slot free.
    fn free_item(mut self, item: u32) {
        self.unlink(item);
        if get!(self, TreeView.drop) == item {
            set!(self, TreeView.drop, 0);
        }
        if get!(self, TreeView.selected) == item {
            set!(self, TreeView.selected, 0);
        }
        let at = self.at(item);
        field!(at, Item.text).swap(ItemText::NONE).free();
        field!(at, Item.used).set(0);
        field!(at, Item.next).set(get!(self, TreeView.free));
        set!(self, TreeView.free, item);
        set!(self, TreeView.count, get!(self, TreeView.count) - 1);
    }

    /// Expand or collapse; `user`: the parent is told each time, not only
    /// the first (Learn, TVM_EXPAND). Did it change?
    fn expand(self, item: u32, code: u32, user: bool) -> Alive<bool> {
        let open = self.is(item, TVIS_EXPANDED);
        let to = match code & 3 {
            TVE_TOGGLE => !open,
            c => c == TVE_EXPAND,
        };
        let reset = code & TVE_COLLAPSERESET != 0 && !to;
        if to == open && !reset || to && !self.has_children(item)? {
            return Ok(false);
        }
        let action = if to { TVE_EXPAND } else { TVE_COLLAPSE };
        let tell = user || !self.is(item, TVIS_EXPANDEDONCE);
        if tell && self.tell(TVN_ITEMEXPANDING, action, 0, item, (0, 0))?.is_true() {
            return Ok(false);
        }
        if !self.valid(item) || to && self.links(item).first == 0 {
            return Ok(false);
        }
        if to {
            self.change_state(item, 0, TVIS_EXPANDED | TVIS_EXPANDEDONCE);
        } else {
            self.change_state(item, TVIS_EXPANDED, 0);
            let selected = get!(self, TreeView.selected);
            if selected != item && selected != 0 && self.is_under(selected, item) {
                self.select(item, By::Program)?;
            }
        }
        if !self.valid(item) {
            return Ok(true);
        }
        if tell {
            self.tell(TVN_ITEMEXPANDED, action, 0, item, (0, 0))?;
        }
        if reset && self.valid(item) {
            while self.valid(item) && self.links(item).first != 0 {
                self.delete(self.links(item).first)?;
            }
            if self.valid(item) {
                self.change_state(item, TVIS_EXPANDEDONCE, 0);
            }
        }
        self.settle_and_redraw()?;
        Ok(true)
    }

    /// Move the selection (0: to none): TVN_SELCHANGING, which may refuse,
    /// and TVN_SELCHANGED.
    fn select(self, item: u32, by: By) -> Alive<bool> {
        let old = get!(self, TreeView.selected);
        if old == item {
            if item != 0 {
                self.ensure_visible(item)?;
            }
            return Ok(true);
        }
        if self.tell(TVN_SELCHANGING, by as u32, old, item, (0, 0))?.is_true() {
            return Ok(false);
        }
        if item != 0 && !self.valid(item) {
            return Ok(false);
        }
        let old = get!(self, TreeView.selected);
        if old != 0 {
            self.change_state(old, TVIS_SELECTED, 0);
        }
        set!(self, TreeView.selected, item);
        if item != 0 {
            self.change_state(item, 0, TVIS_SELECTED);
            self.ensure_visible(item)?;
        }
        self.redraw();
        self.tell(TVN_SELCHANGED, by as u32, old, item, (0, 0))?;
        if by != By::Program && self.has(TVS_SINGLEEXPAND) && self.valid(item) {
            self.expand(item, TVE_EXPAND, true)?;
        }
        Ok(true)
    }

    /// TVGN_DROPHILITE: the item (0: none) that a drop would go to.
    fn set_drop(self, item: u32) {
        let old = field!(self.block, TreeView.drop).swap(item);
        if self.valid(old) {
            self.change_state(old, TVIS_DROPHILITED, 0);
        }
        if item != 0 {
            self.change_state(item, 0, TVIS_DROPHILITED);
        }
        self.redraw();
    }

    /// The item in the first row, as far as the rows reach.
    fn show_first(self, item: u32) -> Alive {
        self.ensure_visible(item)?;
        if self.valid(item)
            && let Some(row) = self.row(item)
        {
            set!(self, TreeView.top, row as i32);
            self.settle_and_redraw()?;
        }
        Ok(())
    }

    /// The children of `parent` in the order `after(a, b)` ("a belongs
    /// after b") gives.
    fn sort(mut self, parent: u32, after: impl Fn(u32, u32) -> Alive<bool>) -> Alive<bool> {
        let children = |c: Self| {
            let mut at = c.links(parent).first;
            core::iter::from_fn(move || {
                let now = at;
                (now != 0).then(|| {
                    at = c.links(now).next;
                    now
                })
            })
        };
        let n = children(self).count();
        let Some(own) = HeapBlock::new(4 * n.max(1) as u64) else { return Ok(false) };
        let list = GuestSlice::<u32>::new(GuestPtr::new(own.addr()), n);
        children(self).take(n).enumerate().for_each(|(i, item)| list.set(i, item));
        let belongs = |a, b| after(list.get(a as usize), list.get(b as usize)).unwrap_or(false);
        let Some((_own, order)) = sorted(n, belongs) else { return Ok(false) };
        self.alive()?;
        // The callback may have changed the tree: only children still here
        // are moved.
        for i in order.iter() {
            let item = list.get(i as usize);
            if self.valid(item) && self.links(item).parent == parent {
                self.unlink(item);
                self.link(item, parent, self.links(parent).last);
            }
        }
        self.redraw();
        Ok(true)
    }

    fn sort_by_text(self, parent: u32) -> Alive<bool> {
        self.sort(parent, |a, b| {
            self.alive()?;
            if !self.valid(a) || !self.valid(b) {
                return Ok(false);
            }
            let (a, b) = (self.text(a)?, self.text(b)?);
            Ok(im::lstrcmpiW(a.chars().ptr(), b.chars().ptr()) > 0)
        })
    }

    fn sort_with(self, s: TvSortCb) -> Alive<bool> {
        let Some(parent) = self.named(HTreeItem::from_wide(nt_types::wide(s.parent))) else { return Ok(false) };
        let compare = GuestFn::<extern "system" fn(LParam, LParam, LParam) -> i32>::new(nt_types::wide(s.compare));
        let data = |i: u32| if self.valid(i) { field!(self.at(i), Item.lparam).get() } else { LParam::ZERO };
        self.sort(parent, |a, b| {
            self.alive()?;
            Ok(compare.call((data(a), data(b), LParam::new(s.lparam))) > 0)
        })
    }

    /// The next state image of a check box, as a click or the space bar
    /// changes it (TVS_CHECKBOXES).
    fn toggle_check(self, item: u32) {
        let checked = self.state(item) & TVIS_STATEIMAGEMASK == 2 << 12;
        self.change_state(item, TVIS_STATEIMAGEMASK, if checked { 1 << 12 } else { 2 << 12 });
        self.redraw();
    }

    // -------------------------------------------------------- queries

    /// TVM_GETNEXTITEM: the item in the relation `TVGN_*`, 0 for none.
    fn next_item(self, relation: u32, from: HTreeItem) -> u32 {
        let Some(item) = self.named(from) else { return 0 };
        match (relation, item) {
            (TVGN_ROOT, _) => self.links(ROOT).first,
            (TVGN_CHILD, _) => self.links(item).first,
            (TVGN_FIRSTVISIBLE, _) => self.shown().nth(get!(self, TreeView.top) as usize).unwrap_or(0),
            (TVGN_DROPHILITE, _) => get!(self, TreeView.drop),
            (TVGN_CARET, _) => get!(self, TreeView.selected),
            (TVGN_LASTVISIBLE, _) => self.shown().last().unwrap_or(0),
            // One item at most is selected.
            (TVGN_NEXTSELECTED, ROOT) => get!(self, TreeView.selected),
            (_, ROOT) => 0,
            (TVGN_NEXT, _) => self.links(item).next,
            (TVGN_PREVIOUS, _) => self.links(item).prev,
            (TVGN_PARENT, _) => self.links(item).parent,
            (TVGN_NEXTVISIBLE, _) => self.next_shown(item),
            (TVGN_PREVIOUSVISIBLE, _) => self.prev_shown(item),
            _ => 0,
        }
    }

    /// TVM_GETITEM.
    fn read_item(self, p: GuestPtr<TvItemExW>, ansi: bool) -> Alive<bool> {
        let item = number(HTreeItem::from_wide(nt_types::wide(field!(p, TvItemExW.item).read())));
        if !self.valid(item) {
            return Ok(false);
        }
        let mask = field!(p, TvItemExW.mask).read();
        let asks = |bit: u32| mask & bit != 0;
        if asks(TVIF_TEXT) {
            let text = self.text(item)?;
            let at = GuestPtr::new(nt_types::wide(field!(p, TvItemExW.text).read()));
            Buffer { at, max: field!(p, TvItemExW.cch_text_max).read(), ansi }.put(text.chars());
        }
        if asks(TVIF_IMAGE) {
            field!(p, TvItemExW.image).write(self.image(item, false)?);
        }
        if asks(TVIF_SELECTEDIMAGE) {
            field!(p, TvItemExW.selected_image).write(self.image(item, true)?);
        }
        let i = self.at(item).read();
        if asks(TVIF_CHILDREN) {
            let n = if i.children == CALLBACK {
                i32::from(self.has_children(item)?)
            } else {
                i.children.max(i32::from(i.first != 0))
            };
            field!(p, TvItemExW.children).write(n);
        }
        if asks(TVIF_PARAM) {
            field!(p, TvItemExW.lparam).write(i.lparam.get().raw());
        }
        if asks(TVIF_INTEGRAL) {
            field!(p, TvItemExW.integral).write(i.integral);
        }
        if asks(TVIF_STATE) {
            field!(p, TvItemExW.state).write(i.state);
        }
        Ok(true)
    }

    /// TVM_GETITEMRECT: the item's label, or its whole row; `None` when it
    /// does not show in the tree.
    fn item_rect(self, item: u32, label: bool) -> Alive<Option<Rect>> {
        self.settle()?;
        let m = self.metrics();
        let Some(t) = self.top_of(&m, item) else { return Ok(None) };
        let text = self.text(item)?;
        if !self.valid(item) {
            return Ok(None);
        }
        let p = self.parts(&m, item, &text, t);
        Ok(Some(if label { p.label } else { Rect { l: m.client.l, r: m.client.r, ..p.label } }))
    }

    /// What is at a point: the item and TVHT_*.
    fn hit(self, (x, y): (i32, i32)) -> Alive<(u32, u32)> {
        let m = self.metrics();
        let c = m.client;
        let outside = [(y < c.t, 0x100), (y >= c.b, 0x200), (x >= c.r, 0x400), (x < c.l, 0x800)];
        let outside = outside.into_iter().filter(|(out, _)| *out).fold(0, |all, (_, bit)| all | bit);
        if outside != 0 {
            return Ok((0, outside));
        }
        let item = self.item_at(&m, y);
        if item == 0 {
            return Ok((0, tl::TVHT_NOWHERE));
        }
        let text = self.text(item)?;
        if !self.valid(item) {
            return Ok((0, tl::TVHT_NOWHERE));
        }
        let p = self.parts(&m, item, &text, y / m.height * m.height);
        let button = m.style & tl::TVS_HASBUTTONS != 0 && self.has_children(item)?;
        Ok((item, tl::hit(&p, button, x)))
    }

    // -------------------------------------------------------- keys and the mouse

    fn key(self, vk: u64) -> Alive {
        let item = get!(self, TreeView.selected);
        if item == 0 {
            if let Some(first) = self.shown().next()
                && (VK_PRIOR..=VK_DOWN).contains(&vk)
            {
                self.select(first, By::Keyboard)?;
            }
            return Ok(());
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
            VK_PRIOR => far(&|i| self.prev_shown(i), page),
            VK_NEXT => far(&|i| self.next_shown(i), page),
            VK_END => self.shown().last().unwrap_or(item),
            VK_HOME => self.shown().next().unwrap_or(item),
            VK_UP => self.prev_shown(item),
            VK_DOWN => self.next_shown(item),
            VK_BACK => l.parent,
            // Left closes the item or goes to its parent, right opens it or
            // goes to its first child.
            VK_LEFT if l.expanded && l.first != 0 => {
                self.expand(item, TVE_COLLAPSE, true)?;
                0
            }
            VK_LEFT => l.parent,
            VK_RIGHT if l.expanded => l.first,
            VK_RIGHT | VK_ADD => {
                self.expand(item, TVE_EXPAND, true)?;
                0
            }
            VK_SUBTRACT => {
                self.expand(item, TVE_COLLAPSE, true)?;
                0
            }
            VK_MULTIPLY => {
                // Everything under the item.
                let mut at = item;
                while at != 0 {
                    self.expand(at, TVE_EXPAND, true)?;
                    if !self.valid(at) || !self.valid(item) {
                        return Ok(());
                    }
                    at = self.after(at, item);
                }
                0
            }
            VK_SPACE if self.has(TVS_CHECKBOXES) => {
                self.toggle_check(item);
                0
            }
            _ => 0,
        };
        if to != 0 {
            self.select(to, By::Keyboard)?;
        }
        Ok(())
    }

    fn press(self, button: MouseButton, pt: (i32, i32)) -> Alive {
        if !self.has_focus() {
            self.focus();
        }
        self.alive()?;
        let (item, what) = self.hit(pt)?;
        if button == MouseButton::Left && what == tl::TVHT_ONITEMBUTTON {
            self.expand(item, TVE_TOGGLE, true)?;
            return Ok(());
        }
        set!(self, TreeView.button, button as u32);
        set!(self, TreeView.press_x, pt.0);
        set!(self, TreeView.press_y, pt.1);
        set!(self, TreeView.pressed, if what & tl::TVHT_ONITEM != 0 || self.full_row(what) { item } else { 0 });
        self.capture();
        Ok(())
    }

    fn full_row(self, what: u32) -> bool {
        what & (tl::TVHT_ONITEMRIGHT | tl::TVHT_ONITEMINDENT) != 0 && self.has(TVS_FULLROWSELECT)
    }

    /// The button is up, or a drag begins: the mouse is free again.
    fn let_go(self) -> Alive {
        set!(self, TreeView.button, 0);
        im::ReleaseCapture();
        self.alive()
    }

    /// The mouse moved with a button held: a drag begins once it is far
    /// enough.
    fn drag(self, pt: (i32, i32)) -> Alive {
        let from = (get!(self, TreeView.press_x), get!(self, TreeView.press_y));
        let (button, item) = (get!(self, TreeView.button), get!(self, TreeView.pressed));
        if button == 0 || !self.valid(item) || !dragged(from, pt) || self.has(TVS_DISABLEDRAGDROP) {
            return Ok(());
        }
        self.let_go()?;
        let code = if button == MouseButton::Left as u32 { TVN_BEGINDRAG } else { TVN_BEGINRDRAG };
        self.tell(code, 0, 0, item, from)?;
        Ok(())
    }

    fn release(self, button: MouseButton, pt: (i32, i32)) -> Alive {
        if get!(self, TreeView.button) != button as u32 {
            return Ok(());
        }
        self.let_go()?;
        let item = get!(self, TreeView.pressed);
        let code = if button == MouseButton::Left { NM_CLICK } else { NM_RCLICK };
        if self.notify_code(code)?.is_true() {
            return Ok(());
        }
        if button == MouseButton::Right {
            let (x, y) = self.to_screen(pt);
            self.send(WM_CONTEXTMENU, WParam::window(self.window), LParam::pair(x, y));
            return Ok(());
        }
        if !self.valid(item) {
            return Ok(());
        }
        let what = self.hit(pt)?.1;
        if !self.valid(item) {
            return Ok(());
        }
        if what == tl::TVHT_ONITEMSTATEICON && self.has(TVS_CHECKBOXES) {
            self.toggle_check(item);
        } else {
            self.select(item, By::Mouse)?;
        }
        Ok(())
    }

    fn double_click(self, pt: (i32, i32)) -> Alive {
        let (item, what) = self.hit(pt)?;
        if self.notify_code(NM_DBLCLK)?.is_true() || !self.valid(item) {
            return Ok(());
        }
        if what == tl::TVHT_ONITEMSTATEICON && self.has(TVS_CHECKBOXES) {
            self.toggle_check(item);
        } else if what & (tl::TVHT_ONITEM | tl::TVHT_ONITEMBUTTON) != 0 {
            self.expand(item, TVE_TOGGLE, true)?;
        }
        Ok(())
    }

    fn scroll(self, bar: Bar, wp: WParam) -> Alive {
        let m = self.metrics();
        let (place, line, page) = match bar {
            Bar::Vert => (field!(self.block, TreeView.top), 1, m.page()),
            Bar::Horz => (field!(self.block, TreeView.left), m.indent, m.client.width()),
        };
        let at = place.get();
        let Some(to) = self.scrolled(bar, wp, at, line, page) else { return Ok(()) };
        place.set(to.max(0));
        self.settle()?;
        if at != place.get() {
            self.redraw();
        }
        Ok(())
    }

    // -------------------------------------------------------- drawing

    fn back(self) -> u32 {
        match get!(self, TreeView.back) {
            CLR_NONE => sys_color(COLOR_WINDOW),
            c => c,
        }
    }

    /// The colours of a row's text and of what is behind it.
    fn colours(self, m: &Metrics, item: u32, selected: bool, focus: bool) -> Colours {
        if self.is(item, TVIS_DROPHILITED) || selected && focus {
            Colours { ink: sys_color(COLOR_HIGHLIGHTTEXT), paper: sys_color(COLOR_HIGHLIGHT) }
        } else if selected && m.style & TVS_SHOWSELALWAYS != 0 {
            Colours { ink: sys_color(COLOR_BTNTEXT), paper: sys_color(COLOR_BTNFACE) }
        } else {
            let own = get!(self, TreeView.text);
            Colours { ink: if own == CLR_NONE { sys_color(COLOR_WINDOWTEXT) } else { own }, paper: self.back() }
        }
    }

    fn paint(self, dc: HDc) -> Alive {
        let m = self.metrics();
        let mut nm = NmTvCustomDraw::default();
        dc.fill_rgb(m.client, self.back());
        let first = self.custom_draw(&mut nm, CDDS_PREPAINT, dc, m.client, Drawn::ALL)?;
        if first & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        let focus = self.has_focus();
        let mut item = self.shown().nth(get!(self, TreeView.top) as usize).unwrap_or(0);
        let (mut t, mut widest) = (0, 0);
        while item != 0 && t < m.client.b {
            let text = self.text(item)?;
            if !self.valid(item) {
                return Ok(());
            }
            let parts = self.parts(&m, item, &text, t);
            widest = widest.max(parts.label.r + get!(self, TreeView.left));
            let selected = self.is(item, TVIS_SELECTED) && get!(self, TreeView.drop) == 0;
            let colours = self.colours(&m, item, selected, focus);
            let row = Rect { l: m.client.l, t, r: m.client.r, b: parts.label.b };
            nm.text_color = colours.ink;
            nm.back_color = colours.paper;
            nm.level = self.level(item);
            let state = match (selected, focus) {
                (true, true) => CDIS_SELECTED | CDIS_FOCUS,
                (true, false) => CDIS_SELECTED,
                _ => 0,
            };
            let about = Drawn { item: item.into(), state, data: field!(self.at(item), Item.lparam).get() };
            let answer = if first & CDRF_NOTIFYITEMDRAW != 0 {
                self.custom_draw(&mut nm, CDDS_ITEMPREPAINT, dc, row, about)?
            } else {
                0
            };
            if !self.valid(item) {
                return Ok(());
            }
            if answer & CDRF_SKIPDEFAULT == 0 {
                let colours = Colours { ink: nm.text_color, paper: nm.back_color };
                self.draw_row(dc, &m, item, &parts, &text, colours, selected)?;
                if !self.valid(item) {
                    return Ok(());
                }
                // UISF_HIDEFOCUS.
                if selected && focus && self.ask(WM_QUERYUISTATE).uint() & 1 == 0 {
                    dc.focus_rect(parts.label);
                }
                self.alive()?;
            }
            if answer & CDRF_NOTIFYPOSTPAINT != 0 {
                self.custom_draw(&mut nm, CDDS_ITEMPOSTPAINT, dc, row, about)?;
                if !self.valid(item) {
                    return Ok(());
                }
            }
            t = parts.label.b;
            item = self.next_shown(item);
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            self.custom_draw(&mut nm, CDDS_POSTPAINT, dc, m.client, Drawn::ALL)?;
        }
        if widest > get!(self, TreeView.widest) {
            set!(self, TreeView.widest, widest);
            self.settle()?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        self,
        dc: HDc,
        m: &Metrics,
        item: u32,
        p: &Parts,
        text: &Text,
        colours: Colours,
        selected: bool,
    ) -> Alive {
        if m.style & tl::TVS_HASLINES != 0 {
            self.draw_lines(dc, m, item, p);
        }
        if m.style & tl::TVS_HASBUTTONS != 0 && !p.button.is_empty() && self.has_children(item)? {
            draw_button(dc, p.button, self.is(item, TVIS_EXPANDED), self.back());
        }
        let middle = |r: Rect, h: i32| r.t + (r.height() - h) / 2;
        let state = (self.state(item) & TVIS_STATEIMAGEMASK) >> 12;
        if state != 0 {
            get!(self, TreeView.states).draw(state as i32, dc, p.state.l, middle(p.state, m.state.1));
        }
        let image = self.image(item, selected)?;
        get!(self, TreeView.images).draw(image, dc, p.image.l, middle(p.image, m.image.1));
        let label = if m.style & TVS_FULLROWSELECT != 0 && m.style & tl::TVS_HASLINES == 0 {
            Rect { r: m.client.r.max(p.label.r), ..p.label }
        } else {
            p.label
        };
        if colours.paper != self.back() {
            dc.fill_rgb(label, colours.paper);
        }
        let _font = dc.select(self.font_of(item));
        let r = Rect { l: label.l + 2, ..label };
        dc.text(r, text.chars(), DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_NOCLIP, colours.ink);
        Ok(())
    }

    /// The dotted lines through the item's cell and its parents'.
    fn draw_lines(self, dc: HDc, m: &Metrics, item: u32, p: &Parts) {
        if p.button.is_empty() {
            return;
        }
        let (r, l) = (p.button, self.links(item));
        let (cx, cy) = ((r.l + r.r) / 2, (r.t + r.b) / 2);
        let above = l.prev != 0 || l.parent != ROOT;
        let from = if above { r.t } else { cy };
        let to = if l.next != 0 { r.b } else { cy + 1 };
        let colour = match get!(self, TreeView.line) {
            CLR_NONE | CLR_DEFAULT => sys_color(COLOR_BTNSHADOW),
            c => c,
        };
        dots(dc, Rect { l: cx, t: from, r: cx + 1, b: to }, colour);
        dots(dc, Rect { l: cx, t: cy, r: r.r, b: cy + 1 }, colour);
        let (mut x, mut at) = (cx, l.parent);
        while at != ROOT {
            x -= m.indent;
            let up = self.links(at);
            if up.next != 0 && (up.parent != ROOT || m.style & tl::TVS_LINESATROOT != 0) {
                dots(dc, Rect { l: x, t: r.t, r: x + 1, b: r.b }, colour);
            }
            at = up.parent;
        }
    }

    // -------------------------------------------------------- messages

    /// The place of TVSIL_STATE's image list, or TVSIL_NORMAL's.
    fn images(self, which: WParam) -> GuestPtr<Slot<HImageList>> {
        if which.wide() == TVSIL_STATE {
            field!(self.block, TreeView.states)
        } else {
            field!(self.block, TreeView.images)
        }
    }

    fn check_boxes(self) {
        if self.has(TVS_CHECKBOXES) && get!(self, TreeView.states).is_null() {
            set!(self, TreeView.states, HImageList::check_boxes(1));
            set!(self, TreeView.own_states, true);
        }
    }

    /// WM_DESTROY: everything the tree view owns goes.
    fn empty(self) -> Alive {
        self.delete(ROOT)?;
        self.items().clear();
        set!(self, TreeView.free, 0);
        if get!(self, TreeView.own_states) {
            field!(self.block, TreeView.states).swap(HImageList::NULL).destroy();
        }
        self.drop_bold();
        Ok(())
    }

    /// One of the colours changes; the old one.
    fn set_colour(self, place: GuestPtr<u32>, colour: LParam) -> LResult {
        let old = place.swap(colour.uint());
        self.redraw();
        LResult::from(old)
    }

    /// TVM_SETITEMHEIGHT: -1 for the default; the old one.
    fn set_height(self, height: i32) -> i32 {
        let old = self.metrics().height;
        let new = match height {
            -1 => 0,
            h if self.has(TVS_NONEVENHEIGHT) => h.max(1),
            h => (h & !1).max(1),
        };
        set!(self, TreeView.height, new);
        self.redraw();
        old
    }
}

/// Every other pixel of a line one pixel thick.
fn dots(dc: HDc, r: Rect, colour: u32) {
    let brush = Own::solid(colour);
    let across = r.width() > r.height();
    let start = (r.l + r.t) & 1;
    for i in (start..if across { r.width() } else { r.height() }).step_by(2) {
        let (x, y) = if across { (r.l + i, r.t) } else { (r.l, r.t + i) };
        dc.fill_with(Rect { l: x, t: y, r: x + 1, b: y + 1 }, brush.get());
    }
}

/// The 9 by 9 plus or minus box.
fn draw_button(dc: HDc, cell: Rect, open: bool, back: u32) {
    let (cx, cy) = ((cell.l + cell.r) / 2, (cell.t + cell.b) / 2);
    let around = Rect { l: cx - 4, t: cy - 4, r: cx + 5, b: cy + 5 };
    dc.fill_rgb(around, back);
    dc.frame(around, COLOR_BTNSHADOW);
    dc.fill(Rect { l: cx - 2, t: cy, r: cx + 3, b: cy + 1 }, COLOR_WINDOWTEXT);
    if !open {
        dc.fill(Rect { l: cx, t: cy - 2, r: cx + 1, b: cy + 3 }, COLOR_WINDOWTEXT);
    }
}

impl Control for TreeView {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x8;

    fn begin(c: Ctl<TreeView>, _made: GuestPtr<CreateStructW>) {
        set!(c, TreeView.text, CLR_NONE);
        set!(c, TreeView.back, CLR_NONE);
        set!(c, TreeView.line, CLR_DEFAULT);
        c.check_boxes();
    }

    fn message(c: Ctl<TreeView>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        Ok(match m.id {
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
                c.drop_bold();
                set!(c, TreeView.widest, 0);
                c.default(m)
            }
            WM_SIZE => {
                c.settle_and_redraw()?;
                LResult::ZERO
            }
            WM_STYLECHANGED => {
                c.check_boxes();
                c.redraw();
                LResult::ZERO
            }
            WM_SETFOCUS | WM_KILLFOCUS => {
                c.redraw();
                c.notify_code(if m.id == WM_SETFOCUS { NM_SETFOCUS } else { NM_KILLFOCUS })?;
                LResult::ZERO
            }
            // DLGC_WANTARROWS | DLGC_WANTCHARS.
            WM_GETDLGCODE => LResult::from(0x81),
            WM_KEYDOWN => {
                let mut nm = NmLvKeyDown { vkey: wp.low(), ..NmLvKeyDown::default() };
                c.notify(&mut nm, TVN_KEYDOWN)?;
                if wp.wide() == VK_RETURN {
                    c.notify_code(NM_RETURN)?;
                } else {
                    c.key(wp.wide())?;
                }
                LResult::ZERO
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                c.press(MouseButton::of(m.id), lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                c.release(MouseButton::of(m.id), lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONDBLCLK => {
                c.double_click(lp.point())?;
                LResult::ZERO
            }
            WM_RBUTTONDBLCLK => {
                c.notify_code(NM_RDBLCLK)?;
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                c.drag(lp.point())?;
                LResult::ZERO
            }
            WM_CAPTURECHANGED => {
                set!(c, TreeView.button, 0);
                LResult::ZERO
            }
            WM_VSCROLL | WM_HSCROLL => {
                c.scroll(if m.id == WM_VSCROLL { Bar::Vert } else { Bar::Horz }, wp)?;
                LResult::ZERO
            }
            WM_MOUSEWHEEL => {
                let to = get!(c, TreeView.top) - i32::from(wp.high() as i16) * 3 / 120;
                set!(c, TreeView.top, to.max(0));
                c.settle_and_redraw()?;
                LResult::ZERO
            }
            TVM_INSERTITEMA | TVM_INSERTITEMW => LResult::from(c.insert(lp.ptr(), m.id == TVM_INSERTITEMA)?),
            TVM_DELETEITEM => {
                let Some(item) = c.named(HTreeItem::from_wide(lp.wide())) else { return Ok(LResult::ZERO) };
                // A tree view that ended meanwhile took the item with it.
                let _ = c.delete(item);
                LResult::TRUE
            }
            TVM_EXPAND => (c.valid(lp.uint()) && c.expand(lp.uint(), wp.uint(), false)?).into(),
            TVM_GETITEMRECT => {
                if lp.is_zero() {
                    return Ok(LResult::ZERO);
                }
                // The rectangle's first bytes hold the item.
                let item = number(HTreeItem::from_wide(nt_types::wide(lp.ptr::<Ptr>().read())));
                if !c.valid(item) {
                    return Ok(LResult::ZERO);
                }
                let Some(r) = c.item_rect(item, wp.is_true())? else { return Ok(LResult::ZERO) };
                lp.ptr().write(to_abi(r));
                let client = c.client();
                (r.b > client.t && r.t < client.b).into()
            }
            TVM_GETCOUNT => LResult::from(get!(c, TreeView.count)),
            TVM_GETSELECTEDCOUNT => (get!(c, TreeView.selected) != 0).into(),
            TVM_GETINDENT => LResult::from(c.metrics().indent as u32),
            TVM_SETINDENT => {
                // The default is the least (Learn).
                set!(c, TreeView.indent, wp.int().max(get!(c, TreeView.images).image_size().0));
                c.redraw();
                LResult::ZERO
            }
            TVM_GETIMAGELIST => LResult::number(c.images(wp).get().wide()),
            TVM_SETIMAGELIST => {
                let old = c.images(wp).swap(HImageList::from_wide(lp.wide()));
                if wp.wide() == TVSIL_STATE {
                    set!(c, TreeView.own_states, false);
                }
                c.redraw();
                LResult::number(old.wide())
            }
            TVM_GETNEXTITEM => {
                c.settle()?;
                LResult::from(c.next_item(wp.uint(), HTreeItem::from_wide(lp.wide())))
            }
            TVM_SELECTITEM => {
                let item = lp.uint();
                if item != 0 && !c.valid(item) {
                    return Ok(LResult::ZERO);
                }
                match wp.uint() & 0xF {
                    TVGN_CARET => c.select(item, By::Program)?.into(),
                    TVGN_DROPHILITE => {
                        c.set_drop(item);
                        LResult::TRUE
                    }
                    TVGN_FIRSTVISIBLE if item != 0 => {
                        c.show_first(item)?;
                        LResult::TRUE
                    }
                    _ => LResult::ZERO,
                }
            }
            TVM_GETITEMA | TVM_GETITEMW => c.read_item(lp.ptr(), m.id == TVM_GETITEMA)?.into(),
            TVM_SETITEMA | TVM_SETITEMW => {
                let p: GuestPtr<TvItemExW> = lp.ptr();
                let item = number(HTreeItem::from_wide(nt_types::wide(field!(p, TvItemExW.item).read())));
                if !c.valid(item) {
                    return Ok(LResult::ZERO);
                }
                c.assign(item, p, m.id == TVM_SETITEMA);
                c.redraw();
                LResult::TRUE
            }
            TVM_GETITEMSTATE if c.valid(wp.uint()) => LResult::from(c.state(wp.uint()) & lp.uint()),
            TVM_GETITEMSTATE => LResult::ZERO,
            TVM_GETVISIBLECOUNT => {
                let m = c.metrics();
                LResult::signed(m.client.height() / m.height)
            }
            TVM_HITTEST => {
                c.settle()?;
                let p: GuestPtr<TvHitTestInfo> = lp.ptr();
                let pt = field!(p, TvHitTestInfo.pt).read();
                let (item, flags) = c.hit((pt.x, pt.y))?;
                field!(p, TvHitTestInfo.flags).write(flags);
                field!(p, TvHitTestInfo.item).write(handle(item).raw());
                LResult::from(item)
            }
            TVM_SORTCHILDREN => match c.named(HTreeItem::from_wide(lp.wide())) {
                Some(parent) => c.sort_by_text(parent)?.into(),
                None => LResult::ZERO,
            },
            TVM_SORTCHILDRENCB => c.sort_with(lp.ptr().read())?.into(),
            TVM_ENSUREVISIBLE => (c.valid(lp.uint()) && c.ensure_visible(lp.uint())?).into(),
            TVM_SETTOOLTIPS => LResult::window(field!(c.block, TreeView.tip).swap(wp.to_window())),
            TVM_GETTOOLTIPS => LResult::window(get!(c, TreeView.tip)),
            TVM_SETITEMHEIGHT => LResult::from(c.set_height((wp.low() as i16).into()) as u32),
            TVM_GETITEMHEIGHT => LResult::from(c.metrics().height as u32),
            TVM_SETBKCOLOR => c.set_colour(field!(c.block, TreeView.back), lp),
            TVM_SETTEXTCOLOR => c.set_colour(field!(c.block, TreeView.text), lp),
            TVM_SETLINECOLOR => c.set_colour(field!(c.block, TreeView.line), lp),
            TVM_GETBKCOLOR => LResult::from(get!(c, TreeView.back)),
            TVM_GETTEXTCOLOR => LResult::from(get!(c, TreeView.text)),
            TVM_GETLINECOLOR => LResult::from(get!(c, TreeView.line)),
            TVM_SETEXTENDEDSTYLE => {
                let old = get!(c, TreeView.ex_style);
                let mask = if wp.is_true() { wp.uint() } else { u32::MAX };
                set!(c, TreeView.ex_style, old & !mask | lp.uint() & mask);
                LResult::ZERO
            }
            TVM_GETEXTENDEDSTYLE => LResult::from(get!(c, TreeView.ex_style)),
            _ => c.default(m),
        })
    }
}
