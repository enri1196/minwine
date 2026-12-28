//! The ListBox class (M9 Task 26, D371, D396): user32's window procedure
//! over `controls::listbox`, registered as a system class with run r3's
//! class data (`ctl-classinfo-listbox`). The items are a heap array of
//! records (text, data, selection, height); the state is a heap block
//! whose address is the window's extra bytes, saved before anything that
//! sends a message and loaded again after it. ComboLBox, a combo box's
//! list, is this procedure with LBS_COMBOBOX: it tells and asks its combo
//! box instead of its parent.

use crate::old::controls::{fill_brush, invalidate, rect_of, select, send, set_bk_mode, set_text_color, style_of};
use crate::old::imports::{self as k, HeapBlock};
use crate::old::ptr::{GuestPtr, GuestSlice};
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use controls::boxtext::{LB_ADDFILE, LB_DIR, list_has_strings as has_strings};
pub(crate) use controls::boxtext::{
    LB_ADDSTRING, LB_FINDSTRING, LB_FINDSTRINGEXACT, LB_GETTEXT, LB_GETTEXTLEN, LB_INSERTSTRING, LB_SELECTSTRING,
};
use controls::listbox::{self as lb, Sel};
use core::cmp::Ordering;
use core::mem::size_of;
use guest_common::field;
use nt_types::abi::{CompareItemStruct, DeleteItemStruct, DrawItemStruct, MeasureItemStruct, TextMetricW};
use nt_types::window::{self as op, gdi_text as t};
use nt_types::{Ptr, SPtr};

const WM_CREATE: u32 = 0x01;
const WM_NCDESTROY: u32 = 0x82;
const WM_SIZE: u32 = 0x05;
const WM_SETFOCUS: u32 = 0x07;
const WM_KILLFOCUS: u32 = 0x08;
const WM_ENABLE: u32 = 0x0A;
const WM_SETREDRAW: u32 = 0x0B;
const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const WM_DRAWITEM: u32 = 0x2B;
const WM_MEASUREITEM: u32 = 0x2C;
const WM_DELETEITEM: u32 = 0x2D;
const WM_VKEYTOITEM: u32 = 0x2E;
const WM_CHARTOITEM: u32 = 0x2F;
const WM_COMPAREITEM: u32 = 0x39;
const WM_GETDLGCODE: u32 = 0x87;
const WM_KEYDOWN: u32 = 0x100;
const WM_CHAR: u32 = 0x102;
const WM_COMMAND: u32 = 0x111;
const WM_HSCROLL: u32 = 0x114;
const WM_VSCROLL: u32 = 0x115;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONUP: u32 = 0x202;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_MOUSEWHEEL: u32 = 0x20A;
const WM_CAPTURECHANGED: u32 = 0x215;
const WM_TIMER: u32 = 0x113;
/// WM_LBTRACKPOINT: a press tells the owner the item and the point (run r5
/// `P.lbtrack:2,2621500`; undocumented).
const WM_LBTRACKPOINT: u32 = 0x131;
const MK_SHIFT: u64 = 0x4;
const MK_CONTROL: u64 = 0x8;
/// The auto-scroll timer while a drag is held above or below the list.
const DRAG_TIMER: u64 = 0xFFFF_5C02;
/// One item a step (minwine's; r5 `t-ls-drag-below-hold` reached the end,
/// six steps, within about 0.7 s, D449).
const DRAG_SCROLL_MS: u32 = 100;
const WM_CTLCOLORLISTBOX: u32 = 0x134;

pub(crate) const LB_DELETESTRING: u32 = 0x182;
const LB_SELITEMRANGEEX: u32 = 0x183;
pub(crate) const LB_RESETCONTENT: u32 = 0x184;
const LB_SETSEL: u32 = 0x185;
pub(crate) const LB_SETCURSEL: u32 = 0x186;
const LB_GETSEL: u32 = 0x187;
pub(crate) const LB_GETCURSEL: u32 = 0x188;
pub(crate) const LB_GETCOUNT: u32 = 0x18B;
pub(crate) const LB_GETTOPINDEX: u32 = 0x18E;
const LB_GETSELCOUNT: u32 = 0x190;
const LB_GETSELITEMS: u32 = 0x191;
const LB_SETTABSTOPS: u32 = 0x192;
pub(crate) const LB_GETHORIZONTALEXTENT: u32 = 0x193;
pub(crate) const LB_SETHORIZONTALEXTENT: u32 = 0x194;
const LB_SETCOLUMNWIDTH: u32 = 0x195;
pub(crate) const LB_SETTOPINDEX: u32 = 0x197;
const LB_GETITEMRECT: u32 = 0x198;
pub(crate) const LB_GETITEMDATA: u32 = 0x199;
pub(crate) const LB_SETITEMDATA: u32 = 0x19A;
const LB_SELITEMRANGE: u32 = 0x19B;
const LB_SETANCHORINDEX: u32 = 0x19C;
const LB_GETANCHORINDEX: u32 = 0x19D;
pub(crate) const LB_SETCARETINDEX: u32 = 0x19E;
const LB_GETCARETINDEX: u32 = 0x19F;
pub(crate) const LB_SETITEMHEIGHT: u32 = 0x1A0;
pub(crate) const LB_GETITEMHEIGHT: u32 = 0x1A1;
pub(crate) const LB_SETLOCALE: u32 = 0x1A5;
pub(crate) const LB_GETLOCALE: u32 = 0x1A6;
const LB_SETCOUNT: u32 = 0x1A7;
pub(crate) const LB_INITSTORAGE: u32 = 0x1A8;
const LB_ITEMFROMPOINT: u32 = 0x1A9;
const LB_GETLISTBOXINFO: u32 = 0x1B2;

const LBN_SELCHANGE: u32 = 1;
const LBN_DBLCLK: u32 = 2;
const LBN_SETFOCUS: u32 = 4;
const LBN_KILLFOCUS: u32 = 5;
const LBN_ERRSPACE: u32 = 0xFFFE;

const LBS_NOTIFY: u32 = 0x1;
const LBS_SORT: u32 = 0x2;
const LBS_NOREDRAW: u32 = 0x4;
const LBS_MULTIPLESEL: u32 = 0x8;
const LBS_OWNERDRAWFIXED: u32 = 0x10;
const LBS_OWNERDRAWVARIABLE: u32 = 0x20;
const LBS_USETABSTOPS: u32 = 0x80;
const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
const LBS_MULTICOLUMN: u32 = 0x200;
const LBS_WANTKEYBOARDINPUT: u32 = 0x400;
const LBS_EXTENDEDSEL: u32 = 0x800;
const LBS_DISABLENOSCROLL: u32 = 0x1000;
const LBS_NODATA: u32 = 0x2000;
const LBS_NOSEL: u32 = 0x4000;
pub(crate) const LBS_COMBOBOX: u32 = 0x8000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_DISABLED: u32 = 0x0800_0000;

const LB_ERR: u64 = u64::MAX;
const LB_ERRSPACE: u64 = u64::MAX - 1;
const INVALID_INDEX: u32 = 1413;
const COLOR_HIGHLIGHT: i32 = 13;
const COLOR_HIGHLIGHTTEXT: i32 = 14;
const COLOR_GRAYTEXT: i32 = 17;
/// ODT_LISTBOX; ODA_DRAWENTIRE, ODA_SELECT, ODA_FOCUS; ODS_SELECTED,
/// ODS_DISABLED, ODS_FOCUS.
const ODT_LISTBOX: u32 = 2;
const ODA_DRAWENTIRE: u32 = 1;
const ODS_SELECTED: u32 = 1;
const ODS_DISABLED: u32 = 4;
const ODS_FOCUS: u32 = 0x10;
nt_types::abi_struct! {
    // Before: `ITEM` 24, the text at 0, the data at 8, selected at 16, the
    // height at 20.
    #[layout(size = 24, no_padding)]
    /// An item record of the items block, a heap array of `cap` of them that
    /// grows by doubling and moves its tail on an insertion or a deletion as
    /// before (its size and reallocations stay: D688 rule 3). Items are
    /// reached by index through the block's address in the state, loaded again
    /// after a message to the owner, never kept by address.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        /// The item's string, a heap copy (0: none).
        text: u64 = 0,
        data: u64 = 8,
        /// LBS_MULTIPLESEL and LBS_EXTENDEDSEL's selection, 0 or 1.
        selected: u32 = 16,
        /// LBS_OWNERDRAWVARIABLE's height.
        height: i32 = 20,
    }
}

/// An item record's size.
const ITEM: u64 = size_of::<Item>() as u64;

const LISTBOX: &[u16] = &[76, 105, 115, 116, 66, 111, 120, 0];

/// Register ListBox: style 0x88, 8 extra bytes, the arrow (run r3
/// ctl-classinfo-listbox).
pub(crate) fn register(instance: u64) {
    let p = listbox_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    crate::old::controls::class(LISTBOX, 0x88, p as usize as u64, instance, crate::old::controls::ARROW, 8);
}

// ------------------------------------------------------------ state

const FOCUSED: u32 = 1;
const CAPTURED: u32 = 2;
const NO_REDRAW: u32 = 4;
const SIZING: u32 = 8;
/// Created with WS_VSCROLL or WS_HSCROLL: its bars come and go with its
/// items, the style bits with them.
const HAS_V: u32 = 16;
const HAS_H: u32 = 32;
/// The list is letting its capture go itself (its combo box's list keeps
/// its drop then, D449).
const RELEASING: u32 = 64;
/// A captured drag is held above or below the list (auto-scroll).
const ABOVE: u32 = 128;
const BELOW: u32 = 256;
/// The press was on an item: LBN_SELCHANGE when the button comes up (run
/// r5 `t-ls-click`, D449).
const TRACKED: u32 = 512;

/// The list box's state between messages.
#[derive(Clone, Copy, Default)]
struct State {
    items: u64,
    cap: u32,
    sel: Sel,
    item_h: i32,
    font: u32,
    flags: u32,
    extent: i32,
    x_off: i32,
    col_w: i32,
    tabs: u64,
    tab_n: u32,
    locale: u32,
    /// The combo box a ComboLBox belongs to.
    combo: u64,
    /// The wheel's turn not yet scrolled (D449).
    wheel: i32,
}

nt_types::abi_struct! {
    // Before: `WORDS` 21, `to_words`/`from_words`: the items at words 0-1, the
    // capacity 2, the selection's count, caret, anchor, single and top 3 to 7,
    // the item height 8, font 9, flags 10, extent 11, offset 12, column width
    // 13, the tab stops 14-15 and their count 16, the locale 17, the combo box
    // 18-19, the wheel 20.
    #[layout(size = 84, no_padding)]
    /// The list box's state block, whose address is the window's extra slot 0
    /// (a program can read it, or replace it with SetWindowLongPtr): 84 bytes,
    /// the 21 words of before, so its size stays (D688 rule 3). Packed to 4:
    /// the `u64`s at 0, 56 and 72 are 8-aligned already, but `#[repr(C)]`
    /// alone would round the size up to 88. [`load`] copies it out into a
    /// [`State`] and [`save`] copies it back whole.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy)]
    pub(crate) struct Block {
        items: u64 = 0,
        cap: u32 = 8,
        count: u32 = 12,
        caret: i32 = 16,
        anchor: i32 = 20,
        single: i32 = 24,
        top: u32 = 28,
        item_h: i32 = 32,
        font: u32 = 36,
        flags: u32 = 40,
        extent: i32 = 44,
        x_off: i32 = 48,
        col_w: i32 = 52,
        tabs: u64 = 56,
        tab_n: u32 = 64,
        locale: u32 = 68,
        combo: u64 = 72,
        wheel: i32 = 80,
    }
}

impl From<State> for Block {
    fn from(s: State) -> Block {
        Block {
            items: s.items,
            cap: s.cap,
            count: s.sel.count,
            caret: s.sel.caret,
            anchor: s.sel.anchor,
            single: s.sel.single,
            top: s.sel.top,
            item_h: s.item_h,
            font: s.font,
            flags: s.flags,
            extent: s.extent,
            x_off: s.x_off,
            col_w: s.col_w,
            tabs: s.tabs,
            tab_n: s.tab_n,
            locale: s.locale,
            combo: s.combo,
            wheel: s.wheel,
        }
    }
}

impl From<Block> for State {
    fn from(b: Block) -> State {
        State {
            items: b.items,
            cap: b.cap,
            sel: Sel { count: b.count, caret: b.caret, anchor: b.anchor, single: b.single, top: b.top },
            item_h: b.item_h,
            font: b.font,
            flags: b.flags,
            extent: b.extent,
            x_off: b.x_off,
            col_w: b.col_w,
            tabs: b.tabs,
            tab_n: b.tab_n,
            locale: b.locale,
            combo: b.combo,
            wheel: b.wheel,
        }
    }
}

/// Take back and free a block the window holds: its state block, the
/// item array, the tab stops or an item's string (0 is none).
fn heap_free(p: u64) {
    drop(HeapBlock::from_raw(p));
}

fn block(h: u64) -> GuestPtr<Block> {
    GuestPtr::new(crate::old::GetWindowLongPtrW(h, 0))
}

fn load(h: u64) -> Option<State> {
    let b = block(h);
    if b.is_null() {
        return None;
    }
    Some(b.read().into())
}

fn save(h: u64, st: &State) {
    let b = block(h);
    if b.is_null() {
        return;
    }
    b.write((*st).into());
}

/// The ComboLBox's combo box, for a list box that belongs to one.
pub(crate) fn set_combo(h: u64, combo: u64) {
    if let Some(mut st) = load(h) {
        st.combo = combo;
        save(h, &st);
    }
}

/// The combo box a ComboLBox belongs to (0: none).
pub(crate) fn combo_of(h: u64) -> u64 {
    load(h).map_or(0, |s| s.combo)
}

/// Item `i` of the items block `st` names.
fn item(st: &State, i: u32) -> GuestPtr<Item> {
    GuestPtr::<Item>::new(st.items).add(i as usize)
}

fn text_of(st: &State, i: u32) -> u64 {
    field!(item(st, i), Item.text).read()
}

fn data_of(st: &State, i: u32) -> u64 {
    field!(item(st, i), Item.data).read()
}

fn selected(st: &State, i: u32) -> bool {
    field!(item(st, i), Item.selected).read() != 0
}

fn set_selected(st: &State, i: u32, on: bool) {
    field!(item(st, i), Item.selected).write(u32::from(on));
}

fn set_height(st: &State, i: u32, height: i32) {
    field!(item(st, i), Item.height).write(height);
}

fn height_of(st: &State, style: u32, i: u32) -> i32 {
    if style & LBS_OWNERDRAWVARIABLE != 0 { field!(item(st, i), Item.height).read().max(1) } else { st.item_h.max(1) }
}

fn multi(style: u32) -> bool {
    style & (LBS_MULTIPLESEL | LBS_EXTENDEDSEL) != 0
}

/// Room for `n` items (the array doubles).
fn reserve(st: &mut State, n: u32) -> bool {
    if n <= st.cap && st.items != 0 {
        return true;
    }
    let cap = n.max(4).max(st.cap.saturating_mul(2));
    let Some(items) = HeapBlock::new_zeroed(ITEM * u64::from(cap)) else { return false };
    if let Some(old) = HeapBlock::from_raw(st.items) {
        ptr::copy(items.addr(), old.addr(), ITEM * u64::from(st.sel.count));
    }
    // The window's until `destroy`.
    st.items = items.into_raw();
    st.cap = cap;
    true
}

/// Who hears the list box: its combo box, or its parent.
fn owner(h: u64, st: &State) -> u64 {
    if st.combo != 0 { st.combo } else { crate::old::state::GetParent(nt_types::narrow(h)) }
}

fn notify(h: u64, st: &State, code: u32) {
    let o = owner(h, st);
    if o != 0 {
        let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
        send(o, WM_COMMAND, u64::from(id & 0xFFFF) | (u64::from(code) << 16), h);
    }
}

/// LBN_* under LBS_NOTIFY (a combo box's list always tells its combo).
fn notify_if(h: u64, st: &State, code: u32) {
    if style_of(h) & LBS_NOTIFY != 0 || st.combo != 0 {
        notify(h, st, code);
    }
}

// ------------------------------------------------------------ strings

fn units(p: u64) -> usize {
    if p == 0 { 0 } else { ptr::wcslen(p) }
}

/// Compare as LBS_SORT and the searches do: the locale's case-insensitive
/// order (CompareString with NORM_IGNORECASE); `n` units of `b` only
/// (`None`: all).
fn compare(st: &State, a: u64, an: i32, b: u64, bn: i32) -> Ordering {
    let locale = if st.locale != 0 { st.locale } else { 0x400 };
    match k::CompareStringW(locale, 1, a, an, b, bn) {
        1 => Ordering::Less,
        3 => Ordering::Greater,
        _ => Ordering::Equal,
    }
}

/// A copy of the string at `s`, the item's until it is deleted.
fn copy_string(s: u64) -> Option<u64> {
    let n = units(s) as u64;
    HeapBlock::from_units(GuestSlice::new(GuestPtr::<u16>::new(s), n as usize).iter()).map(HeapBlock::into_raw)
}

// ------------------------------------------------------------ owner messages

/// WM_MEASUREITEM: the height the owner leaves in the local, read back
/// through its pointer after the send.
fn measure(h: u64, st: &State, i: u32, data: u64) -> i32 {
    let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
    let mut mis = MeasureItemStruct {
        ctl_type: ODT_LISTBOX,
        ctl_id: id,
        item_id: i,
        item_height: st.item_h.max(1) as u32,
        item_data: nt_types::narrow(data),
        ..MeasureItemStruct::default()
    };
    let p = GuestPtr::of(&mut mis);
    let o = owner(h, st);
    if o != 0 {
        send(o, WM_MEASUREITEM, u64::from(id), p.addr());
    }
    (field!(p, MeasureItemStruct.item_height).read() as i32).max(1)
}

fn delete_item_message(h: u64, st: &State, i: u32) {
    let style = style_of(h);
    let data = data_of(st, i);
    if style & (LBS_OWNERDRAWFIXED | LBS_OWNERDRAWVARIABLE) == 0 && data == 0 {
        return;
    }
    let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
    let mut dis = DeleteItemStruct {
        ctl_type: ODT_LISTBOX,
        ctl_id: id,
        item_id: i,
        hwnd_item: nt_types::narrow(h),
        item_data: nt_types::narrow(data),
        ..DeleteItemStruct::default()
    };
    let o = owner(h, st);
    if o != 0 {
        send(o, WM_DELETEITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
    }
}

/// WM_COMPAREITEM for a sorted owner-draw list with no strings: item `i`
/// found again in the state as it is now, since the previous comparison
/// went to the owner (D688 rule 1).
fn compare_item(h: u64, new: u64, i: u32) -> Ordering {
    let Some(st) = load(h) else { return Ordering::Equal };
    let st = &st;
    let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
    // The new item is -1 with its data; the locale LOCALE_USER_DEFAULT.
    let mut cis = CompareItemStruct {
        ctl_type: ODT_LISTBOX,
        ctl_id: id,
        hwnd_item: nt_types::narrow(h),
        item_id1: u32::MAX,
        item_data1: nt_types::narrow(new),
        item_id2: i,
        item_data2: nt_types::narrow(data_of(st, i)),
        locale_id: 0x400,
        ..CompareItemStruct::default()
    };
    let o = owner(h, st);
    let r = if o != 0 { send(o, WM_COMPAREITEM, u64::from(id), GuestPtr::of(&mut cis).addr()) as i32 } else { 0 };
    r.cmp(&0)
}

// ------------------------------------------------------------ layout

/// Whole items in view (rows of a column).
fn visible(h: u64, st: &State) -> u32 {
    let r = rect_of(h);
    ((r.b - r.t) / st.item_h.max(1)).max(1) as u32
}

/// Item `i`'s rectangle in the client (None: not in view).
fn item_rect(h: u64, st: &State, style: u32, i: u32) -> Option<Rc> {
    let r = rect_of(h);
    if i < st.sel.top {
        return None;
    }
    if style & LBS_MULTICOLUMN != 0 {
        let rows = visible(h, st);
        let k = i - st.sel.top;
        let w = column_width(h, st);
        let (col, row) = ((k / rows) as i32, (k % rows) as i32);
        return Some(Rc { l: col * w, t: row * st.item_h, r: (col + 1) * w, b: (row + 1) * st.item_h });
    }
    let mut y = 0;
    for j in st.sel.top..i {
        y += height_of(st, style, j);
        if y >= r.b {
            return None;
        }
    }
    Some(Rc { l: -st.x_off, t: y, r: r.r.max(st.extent) - st.x_off, b: y + height_of(st, style, i) })
}

fn column_width(h: u64, st: &State) -> i32 {
    if st.col_w > 0 { st.col_w } else { (rect_of(h).r * 2 / 3).max(1) }
}

/// The item at client point (`x`, `y`), and whether the point is outside
/// the items.
fn item_at(h: u64, st: &State, style: u32, x: i32, y: i32) -> (u32, bool) {
    if st.sel.count == 0 {
        return (0, true);
    }
    let r = rect_of(h);
    let last = st.sel.count - 1;
    if style & LBS_MULTICOLUMN != 0 {
        let rows = visible(h, st) as i32;
        let w = column_width(h, st);
        let k = (x.max(0) / w) * rows + (y.max(0) / st.item_h.max(1)).min(rows - 1);
        let i = (st.sel.top as i64 + i64::from(k)).min(i64::from(last)) as u32;
        return (i, x < 0 || y < 0 || y >= r.b);
    }
    if y < 0 {
        return (st.sel.top.min(last), true);
    }
    let mut top = 0;
    for i in st.sel.top..st.sel.count {
        let hgt = height_of(st, style, i);
        if y < top + hgt {
            return (i, x < 0 || x >= r.r);
        }
        top += hgt;
    }
    (last, true)
}

// ------------------------------------------------------------ drawing

fn ctlcolor(h: u64, st: &State, hdc: u64) -> u64 {
    let o = owner(h, st);
    if o != 0 {
        send(o, WM_CTLCOLORLISTBOX, hdc, h)
    } else {
        crate::old::draw::default_ctlcolor(WM_CTLCOLORLISTBOX, hdc)
    }
}

fn draw_item(h: u64, st: &State, style: u32, hdc: u64, i: u32, r: Rc, brush: u64) {
    let sel = selected(st, i) || st.sel.single == i as i32;
    let focus = st.flags & FOCUSED != 0 && st.sel.caret == i as i32;
    let disabled = style & WS_DISABLED != 0;
    if style & (LBS_OWNERDRAWFIXED | LBS_OWNERDRAWVARIABLE) != 0 {
        let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
        let mut ods = 0;
        if sel {
            ods |= ODS_SELECTED;
        }
        if disabled {
            ods |= ODS_DISABLED;
        }
        if focus {
            ods |= ODS_FOCUS;
        }
        let mut dis = DrawItemStruct {
            ctl_type: ODT_LISTBOX,
            ctl_id: id,
            item_id: i,
            item_action: ODA_DRAWENTIRE,
            item_state: ods,
            hwnd_item: nt_types::narrow(h),
            hdc: nt_types::narrow(hdc),
            rc_item: r.abi(),
            item_data: nt_types::narrow(data_of(st, i)),
            ..DrawItemStruct::default()
        };
        let o = owner(h, st);
        if o != 0 {
            send(o, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
        }
        return;
    }
    let old_text = call_e(op::GDI_TEXT, &[t::STATE, hdc, 0, 0, 0]).0 as u32;
    if sel && style & LBS_NOSEL == 0 {
        fill_brush(hdc, r, crate::old::draw::GetSysColorBrush(COLOR_HIGHLIGHT));
        set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_HIGHLIGHTTEXT));
    } else {
        fill_brush(hdc, r, brush);
        if disabled {
            set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_GRAYTEXT));
        }
    }
    let p = text_of(st, i);
    if p != 0 {
        let mut b = Rc { l: r.l + 2, ..r }.abi();
        // DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX, tabs expanded under
        // LBS_USETABSTOPS.
        let mut fmt = 0x20 | 0x4 | 0x800;
        if style & LBS_USETABSTOPS != 0 {
            fmt |= 0x40;
        }
        crate::old::draw::DrawTextW(
            nt_types::narrow(hdc),
            nt_types::narrow(p),
            -1,
            nt_types::narrow(ptr::addr_of(&mut b)),
            fmt,
        );
    }
    set_text_color(hdc, old_text);
    if focus {
        let mut f = r.abi();
        crate::old::draw::DrawFocusRect(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut f)));
    }
}

/// The items in view on `hdc`, the rest of the client in `brush`.
fn draw_items(h: u64, hdc: u64, brush: u64) {
    let Some(st) = load(h) else { return };
    let style = style_of(h);
    let old_font = if st.font != 0 { select(hdc, u64::from(st.font)) } else { 0 };
    let old_mode = set_bk_mode(hdc, 1);
    let client = rect_of(h);
    let mut bottom = 0;
    let mut i = st.sel.top;
    // The state again for each item: an owner-drawn one's WM_DRAWITEM went
    // to the owner (D688 rule 1).
    while let Some(st) = load(h)
        && i < st.sel.count
    {
        let Some(r) = item_rect(h, &st, style, i) else { break };
        if r.t >= client.b || r.l >= client.r {
            break;
        }
        draw_item(h, &st, style, hdc, i, r, brush);
        bottom = bottom.max(r.b);
        i += 1;
    }
    if style & LBS_MULTICOLUMN == 0 {
        fill_brush(hdc, Rc { t: bottom, ..client }, brush);
    }
    set_bk_mode(hdc, old_mode);
    if old_font != 0 {
        select(hdc, old_font);
    }
}

/// Draw now through the list box's DC, asking once (run r3
/// ctl-lb-setcursel-trace: one WM_CTLCOLORLISTBOX).
fn redraw(h: u64) {
    let Some(st) = load(h) else { return };
    if st.flags & NO_REDRAW != 0 || crate::old::state::IsWindowVisible(nt_types::narrow(h)) == 0 {
        return;
    }
    let hdc = crate::old::GetDC(nt_types::narrow(h));
    if hdc == 0 {
        return;
    }
    let brush = ctlcolor(h, &st, hdc);
    draw_items(h, hdc, brush);
    crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
}

/// WM_PAINT: the parent asked twice, for the background and the items (run
/// r3 ctl-create-listbox-trace, ctl-lb-reset-trace).
fn paint(h: u64) {
    let mut ps = [0u8; 72];
    let hdc = crate::old::BeginPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
    if hdc == 0 {
        return;
    }
    if let Some(st) = load(h)
        && st.flags & NO_REDRAW == 0
    {
        let brush = ctlcolor(h, &st, hdc);
        fill_brush(hdc, rect_of(h), brush);
        let brush = ctlcolor(h, &st, hdc);
        draw_items(h, hdc, brush);
    }
    crate::old::EndPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
}

fn changed_list(h: u64) {
    sync_bars(h);
    if load(h).is_some_and(|st| st.flags & NO_REDRAW == 0) {
        invalidate(h, true);
    }
}

/// The vertical bar over the items, a page of those in view (hidden when
/// all show, unless LBS_DISABLENOSCROLL); the horizontal bar over
/// LB_SETHORIZONTALEXTENT, hidden the same way (0, no extent, at first).
fn sync_bars(h: u64) {
    let Some(st) = load(h) else { return };
    let style = style_of(h);
    let keep = style & LBS_DISABLENOSCROLL != 0;
    if st.flags & HAS_V != 0 && style & LBS_MULTICOLUMN == 0 {
        let v = visible(h, &st);
        crate::old::scroll::set_bar(h, crate::old::scroll::VERT, st.sel.count as i32 - 1, v, st.sel.top as i32, keep);
    }
    if st.flags & HAS_H != 0 && style & LBS_MULTICOLUMN == 0 {
        let w = rect_of(h).r;
        crate::old::scroll::set_bar(h, crate::old::scroll::HORZ, st.extent - 1, w.max(0) as u32, st.x_off, keep);
    }
}

/// Bring item `i` into view.
fn show_item(h: u64, st: &mut State, i: u32) {
    let style = style_of(h);
    if style & LBS_MULTICOLUMN != 0 {
        let rows = visible(h, st);
        let cols = (rect_of(h).r / column_width(h, st)).max(1) as u32;
        let per = rows * cols;
        if i < st.sel.top {
            st.sel.top = i / rows * rows;
        } else if i >= st.sel.top + per {
            st.sel.top = (i / rows + 1).saturating_sub(cols) * rows;
        }
        return;
    }
    st.sel.top = lb::top_for(st.sel.top, i, visible(h, st)).min(lb::max_top(st.sel.count, visible(h, st)));
}

// ------------------------------------------------------------ changes

/// Insert an item at `at` (None: its sorted place, or the end): its index,
/// or LB_ERR, LB_ERRSPACE.
fn insert(h: u64, at: Option<u32>, value: u64) -> u64 {
    let Some(st) = load(h) else { return LB_ERR };
    let style = style_of(h);
    if style & LBS_NODATA != 0 {
        return LB_ERR;
    }
    let strings = has_strings(style);
    let count = st.sel.count;
    let at = match at {
        Some(i) if i > count => {
            ptr::set_last_error(INVALID_INDEX);
            return LB_ERR;
        }
        Some(i) => i,
        None if style & LBS_SORT != 0 => {
            if strings {
                let v = value;
                lb::sorted_pos(count, |i| compare(&st, v, -1, text_of(&st, i), -1))
            } else {
                lb::sorted_pos(count, |i| compare_item(h, value, i))
            }
        }
        None => count,
    };
    // Again after the comparisons the owner was sent (D688 rule 1); the
    // place within the items there are now.
    let Some(mut st) = load(h) else { return LB_ERR };
    let count = st.sel.count;
    let at = at.min(count);
    if !reserve(&mut st, count + 1) {
        notify(h, &st, LBN_ERRSPACE);
        return LB_ERRSPACE;
    }
    let (text, data) = if strings {
        let Some(p) = copy_string(value) else {
            notify(h, &st, LBN_ERRSPACE);
            return LB_ERRSPACE;
        };
        (p, 0)
    } else {
        (0, value)
    };
    let a = item(&st, at);
    ptr::copy(a.add(1).addr(), a.addr(), ITEM * u64::from(count - at));
    a.write(Item { text, data, selected: 0, height: st.item_h });
    lb::inserted(&mut st.sel, at);
    save(h, &st);
    // Windows reallocates its item storage for each item past the second:
    // such an insertion ends with last error 0 (run r3 ctl-lb-add-fig 1 0,
    // ctl-lb-insert 1 0, ctl-cb-add-c 2 0; the first two keep the
    // caller's).
    if st.sel.count > 2 {
        ptr::set_last_error(0);
    }
    if style & LBS_OWNERDRAWVARIABLE != 0 {
        let hgt = measure(h, &st, at, data);
        if let Some(st) = load(h) {
            set_height(&st, at, hgt);
        }
    }
    changed_list(h);
    u64::from(at)
}

/// Delete item `i`: WM_DELETEITEM for an owner-draw item or one with data
/// (Windows documentation); the items left.
fn delete(h: u64, i: u32) -> u64 {
    let Some(st) = load(h) else { return LB_ERR };
    if i >= st.sel.count {
        ptr::set_last_error(INVALID_INDEX);
        return LB_ERR;
    }
    delete_item_message(h, &st, i);
    let Some(mut st) = load(h) else { return LB_ERR };
    if i >= st.sel.count {
        return LB_ERR;
    }
    heap_free(text_of(&st, i));
    let a = item(&st, i);
    ptr::copy(a.addr(), a.add(1).addr(), ITEM * u64::from(st.sel.count - i - 1));
    lb::deleted(&mut st.sel, i);
    save(h, &st);
    changed_list(h);
    // The storage shrinks: last error 0 (run r3 ctl-lb-delete 3 0).
    ptr::set_last_error(0);
    u64::from(st.sel.count)
}

fn reset(h: u64) {
    loop {
        let Some(st) = load(h) else { return };
        if st.sel.count == 0 {
            break;
        }
        let i = st.sel.count - 1;
        delete_item_message(h, &st, i);
        let Some(mut st) = load(h) else { return };
        if st.sel.count > i {
            heap_free(text_of(&st, i));
            st.sel.count = i;
            save(h, &st);
        }
    }
    if let Some(mut st) = load(h) {
        st.sel = Sel::default();
        st.x_off = 0;
        save(h, &st);
    }
    changed_list(h);
    // The storage goes: last error 0 (run r3 ctl-lb-reset 0 0,
    // ctl-cb-reset 1 0).
    ptr::set_last_error(0);
}

/// The single selection moves to `i` (-1: none); the caret with it; the
/// item shown. True when it changed.
fn set_cur(h: u64, i: i32) -> bool {
    let Some(mut st) = load(h) else { return false };
    let before = st.sel.single;
    st.sel.single = i;
    if i >= 0 {
        st.sel.caret = i;
        st.sel.anchor = i;
        show_item(h, &mut st, i as u32);
    }
    save(h, &st);
    let changed = before != i;
    sync_bars(h);
    redraw(h);
    changed
}

/// Select (or not) items `from..=to` of a multiple-selection list box.
fn select_range(h: u64, from: u32, to: u32, on: bool) {
    let Some(st) = load(h) else { return };
    if st.sel.count == 0 {
        return;
    }
    let (a, b) = (from.min(to), from.max(to).min(st.sel.count - 1));
    for i in a..=b {
        set_selected(&st, i, on);
    }
}

/// LB_FINDSTRING (prefix) and LB_FINDSTRINGEXACT (whole), case-insensitive;
/// a list with no strings compares item data.
fn find(h: u64, start: i32, s: u64, exact: bool) -> Option<u32> {
    let st = load(h)?;
    if !has_strings(style_of(h)) {
        return lb::search(start, st.sel.count, |i| data_of(&st, i) == s);
    }
    let n = units(s) as i32;
    lb::search(start, st.sel.count, |i| {
        let p = text_of(&st, i);
        let pn = units(p) as i32;
        if exact {
            compare(&st, s, n, p, pn) == Ordering::Equal
        } else {
            pn >= n && compare(&st, s, n, p, n) == Ordering::Equal
        }
    })
}

/// A user's choice of item `i` (mouse or keys): selection by the list's
/// kind, the caret, LBN_SELCHANGE when it changed.
fn choose(h: u64, i: u32, toggle: bool) {
    let style = style_of(h);
    if style & LBS_NOSEL != 0 {
        return;
    }
    let Some(mut st) = load(h) else { return };
    let changed = if style & LBS_MULTIPLESEL != 0 {
        if toggle {
            let on = !selected(&st, i);
            set_selected(&st, i, on);
            // The toggled item is the anchor (Task 27 r3 cc-mlist-*).
            st.sel.anchor = i as i32;
        }
        st.sel.caret = i as i32;
        toggle
    } else if style & LBS_EXTENDEDSEL != 0 {
        // No Shift or Ctrl until Task 27: the item alone.
        let was = (0..st.sel.count).filter(|&j| selected(&st, j)).count() != 1 || !selected(&st, i);
        for j in 0..st.sel.count {
            set_selected(&st, j, j == i);
        }
        st.sel.caret = i as i32;
        st.sel.anchor = i as i32;
        was
    } else {
        let was = st.sel.single != i as i32;
        st.sel.single = i as i32;
        st.sel.caret = i as i32;
        was
    };
    show_item(h, &mut st, i);
    save(h, &st);
    sync_bars(h);
    redraw(h);
    if changed && let Some(st) = load(h) {
        notify_if(h, &st, LBN_SELCHANGE);
    }
}

/// The mouse's choice of item `i` (D449): a single-selection list selects
/// it; LBS_MULTIPLESEL toggles it on a press; LBS_EXTENDEDSEL on a press
/// selects it alone, with Ctrl (MK_CONTROL in `wp`) toggles it, with Shift
/// selects from the anchor, and a drag (`drag`) selects from the anchor to
/// it (run r5 `ls-ext-ctrl-click 1+3,3,3`, `ls-ext-shift-click 1+2+3+4,4,1`,
/// `ls-ext-drag 0+1+2+3,3,0`). The caret follows; nothing is told: the
/// release tells LBN_SELCHANGE.
fn mouse_pick(h: u64, i: u32, wp: u64, drag: bool) {
    let style = style_of(h);
    if style & LBS_NOSEL != 0 {
        return;
    }
    let Some(mut st) = load(h) else { return };
    if style & LBS_EXTENDEDSEL != 0 {
        let shift = wp & MK_SHIFT != 0 || drag;
        let ctrl = wp & MK_CONTROL != 0;
        if shift {
            let anchor =
                if st.sel.anchor >= 0 { (st.sel.anchor as u32).min(st.sel.count.saturating_sub(1)) } else { i };
            let (lo, hi) = (anchor.min(i), anchor.max(i));
            for j in 0..st.sel.count {
                if j >= lo && j <= hi {
                    set_selected(&st, j, true);
                } else if !ctrl {
                    set_selected(&st, j, false);
                }
            }
            st.sel.anchor = anchor as i32;
        } else if ctrl {
            let on = !selected(&st, i);
            set_selected(&st, i, on);
            st.sel.anchor = i as i32;
        } else {
            for j in 0..st.sel.count {
                set_selected(&st, j, j == i);
            }
            st.sel.anchor = i as i32;
        }
    } else if style & LBS_MULTIPLESEL != 0 {
        if !drag {
            let on = !selected(&st, i);
            set_selected(&st, i, on);
            st.sel.anchor = i as i32;
        }
    } else {
        st.sel.single = i as i32;
    }
    st.sel.caret = i as i32;
    show_item(h, &mut st, i);
    save(h, &st);
    sync_bars(h);
    redraw(h);
}

/// The drag's end (the button up, or the capture lost): the auto-scroll
/// stopped, the capture let go when `release`, then LBN_SELCHANGE when the
/// press was on an item, changed or not (run r5 `t-ls-click`:
/// `L1.lup L1.capchg:0 P.cmd:L1,1`; one at the end of `t-ls-drag`, D449).
/// True when the list was tracking.
fn end_track(h: u64, release: bool) -> bool {
    let Some(mut st) = load(h) else { return false };
    if st.flags & CAPTURED == 0 {
        return false;
    }
    let tracked = st.flags & TRACKED != 0;
    if st.flags & (ABOVE | BELOW) != 0 {
        crate::old::KillTimer(nt_types::narrow(h), nt_types::narrow(DRAG_TIMER));
    }
    st.flags &= !(CAPTURED | TRACKED | ABOVE | BELOW);
    save(h, &st);
    if release && crate::old::focus::GetCapture() == h {
        release_quietly(h);
    }
    if tracked && let Some(st) = load(h) {
        notify_if(h, &st, LBN_SELCHANGE);
    }
    true
}

/// ReleaseCapture with [`RELEASING`] set while it runs.
pub(crate) fn release_quietly(h: u64) {
    if let Some(mut st) = load(h) {
        st.flags |= RELEASING;
        save(h, &st);
    }
    crate::old::focus::ReleaseCapture();
    if let Some(mut st) = load(h) {
        st.flags &= !RELEASING;
        save(h, &st);
    }
}

/// Is the list letting its capture go itself?
pub(crate) fn releasing(h: u64) -> bool {
    load(h).is_some_and(|s| s.flags & RELEASING != 0)
}

/// Is the list tracking a press (its button down on it)?
pub(crate) fn tracking(h: u64) -> bool {
    load(h).is_some_and(|s| s.flags & CAPTURED != 0)
}

/// One auto-scroll step of a drag held outside: the item past the view
/// chosen and shown (D449).
fn drag_step(h: u64) {
    let Some(st) = load(h) else { return };
    if st.flags & CAPTURED == 0 || st.flags & (ABOVE | BELOW) == 0 {
        crate::old::KillTimer(nt_types::narrow(h), nt_types::narrow(DRAG_TIMER));
        return;
    }
    let below = st.flags & BELOW != 0;
    if let Some(i) = lb::drag_step(st.sel.top, visible(h, &st), st.sel.count, below) {
        mouse_pick(h, i, 0, true);
    }
}

fn scroll_to(h: u64, top: i64) {
    let Some(mut st) = load(h) else { return };
    let v = visible(h, &st);
    let t = top.clamp(0, i64::from(lb::max_top(st.sel.count, v))) as u32;
    if t != st.sel.top {
        st.sel.top = t;
        save(h, &st);
        sync_bars(h);
        invalidate(h, true);
    }
}

fn metrics(h: u64) {
    let Some(mut st) = load(h) else { return };
    let hdc = crate::old::GetDC(nt_types::narrow(h));
    if hdc == 0 {
        return;
    }
    let old = if st.font != 0 { select(hdc, u64::from(st.font)) } else { 0 };
    let mut tm = TextMetricW::default();
    let tp = GuestPtr::of(&mut tm);
    let (ok, _) = call_e(op::GDI_TEXT, &[t::METRICS, hdc, tp.addr(), 0]);
    if old != 0 {
        select(hdc, old);
    }
    crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
    st.item_h = if ok != 0 { field!(tp, TextMetricW.height).read().max(1) } else { 16 };
    save(h, &st);
}

/// Whole items only: the window shrinks to them unless
/// LBS_NOINTEGRALHEIGHT (Windows documentation).
fn integral_height(h: u64) {
    let style = style_of(h);
    let Some(mut st) = load(h) else { return };
    if style & (LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWVARIABLE | LBS_COMBOBOX) != 0 || st.flags & SIZING != 0 {
        return;
    }
    let c = rect_of(h);
    let want = lb::integral(c.b - c.t, st.item_h);
    if want == c.b - c.t {
        return;
    }
    let mut wr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
    st.flags |= SIZING;
    save(h, &st);
    // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
    crate::old::geometry::set_window_pos(h, 0, 0, 0, wr[2] - wr[0], wr[3] - wr[1] - (c.b - c.t - want), 0x16, 0);
    if let Some(mut st) = load(h) {
        st.flags &= !SIZING;
        save(h, &st);
    }
}

// ------------------------------------------------------------ the procedure

fn create(h: u64) -> bool {
    let Some(b) = HeapBlock::new_zeroed(size_of::<Block>() as u64) else { return false };
    // The window's until `destroy`.
    crate::old::SetWindowLongPtrW(h, 0, b.into_raw());
    let mut st = State::default();
    let style = style_of(h);
    if style & LBS_NOREDRAW != 0 {
        st.flags |= NO_REDRAW;
    }
    if style & WS_VSCROLL != 0 {
        st.flags |= HAS_V;
    }
    if style & WS_HSCROLL != 0 {
        st.flags |= HAS_H;
    }
    save(h, &st);
    metrics(h);
    if style_of(h) & LBS_OWNERDRAWFIXED != 0 {
        let hgt = load(h).map_or(16, |s| measure(h, &s, 0, 0));
        if let Some(mut st) = load(h) {
            st.item_h = hgt;
            save(h, &st);
        }
    }
    true
}

fn destroy(h: u64) {
    reset_quiet(h);
    if let Some(st) = load(h) {
        heap_free(st.items);
        heap_free(st.tabs);
        heap_free(block(h).addr());
        crate::old::SetWindowLongPtrW(h, 0, 0);
    }
}

/// The items go with WM_DELETEITEM and no drawing (destruction).
fn reset_quiet(h: u64) {
    loop {
        let Some(st) = load(h) else { return };
        if st.sel.count == 0 {
            return;
        }
        let i = st.sel.count - 1;
        delete_item_message(h, &st, i);
        let Some(mut st) = load(h) else { return };
        heap_free(text_of(&st, i.min(st.sel.count.saturating_sub(1))));
        st.sel.count = i;
        save(h, &st);
    }
}

fn mouse_xy(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

fn on_key(h: u64, wp: u64, lp: u64) -> u64 {
    let style = style_of(h);
    let Some(mut st) = load(h) else { return 0 };
    if style & LBS_WANTKEYBOARDINPUT != 0 {
        let o = owner(h, &st);
        if o != 0 {
            let r = send(o, WM_VKEYTOITEM, (wp & 0xFFFF) | ((st.sel.caret.max(0) as u64) << 16), h) as i64;
            if r == -2 {
                return 0;
            }
            // Again after the owner's WM_VKEYTOITEM (D688 rule 1).
            let Some(now) = load(h) else { return 0 };
            st = now;
            if r >= 0 {
                choose(h, (r as u32).min(st.sel.count.saturating_sub(1)), false);
                return 0;
            }
        }
    }
    if wp == 0x20 && style & LBS_MULTIPLESEL != 0 && st.sel.caret >= 0 {
        choose(h, st.sel.caret as u32, true);
        return 0;
    }
    let shift = crate::old::keyboard::GetKeyState(0x10) < 0;
    let ctrl = crate::old::keyboard::GetKeyState(0x11) < 0;
    if wp == 0x20 && style & LBS_EXTENDEDSEL != 0 && st.sel.caret >= 0 {
        // Ctrl+Space kept the item (r3 cc-list-ctrl-space); Shift+Space
        // selects from the anchor; Space the caret item alone.
        if ctrl {
            notify_if(h, &st, LBN_SELCHANGE);
        } else {
            key_choose(h, st.sel.caret as u32, shift);
        }
        return 0;
    }
    match lb::key_target(st.sel.caret, wp as u32, st.sel.count, visible(h, &st)) {
        Some(i) => {
            key_choose(h, i, shift);
            0
        }
        None => crate::old::DefWindowProcW(nt_types::narrow(h), WM_KEYDOWN, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

/// A key's choice (M9 Task 27, D412; r3 cc-list-*, cc-mlist-*):
/// LBS_MULTIPLESEL moves the caret alone; LBS_EXTENDEDSEL selects the item
/// alone, or with Shift the range from the anchor (Ctrl changes nothing:
/// r3 cc-list-ctrl-down); either way LBN_SELCHANGE follows, changed or
/// not. A single-selection list chooses as a click does.
fn key_choose(h: u64, i: u32, extend: bool) {
    let style = style_of(h);
    if style & (LBS_MULTIPLESEL | LBS_EXTENDEDSEL) == 0 || style & LBS_NOSEL != 0 {
        choose(h, i, false);
        return;
    }
    let Some(mut st) = load(h) else { return };
    if style & LBS_EXTENDEDSEL != 0 {
        let anchor = if extend && st.sel.anchor >= 0 { st.sel.anchor as u32 } else { i };
        let (lo, hi) = (anchor.min(i), anchor.max(i));
        for j in 0..st.sel.count {
            set_selected(&st, j, j >= lo && j <= hi);
        }
        st.sel.anchor = anchor as i32;
    }
    st.sel.caret = i as i32;
    show_item(h, &mut st, i);
    save(h, &st);
    sync_bars(h);
    redraw(h);
    if let Some(st) = load(h) {
        notify_if(h, &st, LBN_SELCHANGE);
    }
}

/// Typing a character: the next item starting with it (Windows' list box
/// search), or WM_CHARTOITEM's answer under LBS_WANTKEYBOARDINPUT for a
/// list with no strings.
fn on_char(h: u64, wp: u64) -> u64 {
    let style = style_of(h);
    let Some(st) = load(h) else { return 0 };
    if !has_strings(style) {
        if style & LBS_WANTKEYBOARDINPUT != 0 {
            let o = owner(h, &st);
            if o != 0 {
                let r = send(o, WM_CHARTOITEM, (wp & 0xFFFF) | ((st.sel.caret.max(0) as u64) << 16), h) as i64;
                // Again after the owner's WM_CHARTOITEM (D688 rule 1).
                if r >= 0
                    && let Some(st) = load(h)
                {
                    choose(h, (r as u32).min(st.sel.count.saturating_sub(1)), false);
                }
            }
        }
        return 0;
    }
    let mut c = [wp as u16, 0];
    if let Some(i) = find(h, st.sel.caret, ptr::addr_of(&mut c), false) {
        key_choose(h, i, false);
    }
    0
}

/// The ListBox window procedure (and ComboLBox's).
pub extern "system" fn listbox_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::ListBox);
    match m {
        WM_CREATE => {
            if !create(h) {
                return u64::MAX;
            }
            0
        }
        WM_NCDESTROY => {
            destroy(h);
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        _ if load(h).is_none() => {
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        // DLGC_WANTCHARS | DLGC_WANTARROWS (run r3 ctl-dlgcode-listbox 0x81).
        WM_GETDLGCODE => 0x81,
        WM_PAINT => {
            paint(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            integral_height(h);
            if let Some(mut st) = load(h) {
                let top = st.sel.top;
                show_item(h, &mut st, top);
                save(h, &st);
            }
            sync_bars(h);
            0
        }
        WM_SETFONT => {
            if let Some(mut st) = load(h) {
                st.font = wp as u32;
                save(h, &st);
            }
            metrics(h);
            integral_height(h);
            sync_bars(h);
            if lp != 0 {
                invalidate(h, true);
            }
            0
        }
        WM_GETFONT => load(h).map_or(0, |s| u64::from(s.font)),
        WM_SETREDRAW => {
            if let Some(mut st) = load(h) {
                if wp != 0 {
                    st.flags &= !NO_REDRAW;
                } else {
                    st.flags |= NO_REDRAW;
                }
                save(h, &st);
                if wp != 0 {
                    sync_bars(h);
                    invalidate(h, true);
                }
            }
            0
        }
        WM_ENABLE => {
            invalidate(h, true);
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            if let Some(mut st) = load(h) {
                if m == WM_SETFOCUS {
                    st.flags |= FOCUSED;
                } else {
                    st.flags &= !(FOCUSED | CAPTURED);
                }
                save(h, &st);
                // Only a caret item's focus rectangle changes (run r3
                // dlg-isdialogmessage-tab-trace-3: an empty list draws
                // nothing).
                if st.sel.caret >= 0 {
                    redraw(h);
                }
                notify_if(h, &st, if m == WM_SETFOCUS { LBN_SETFOCUS } else { LBN_KILLFOCUS });
            }
            0
        }
        WM_KEYDOWN => on_key(h, wp, lp),
        WM_CHAR => on_char(h, wp),
        // A press: the focus (LBN_SETFOCUS), WM_LBTRACKPOINT to the owner
        // with the item and the point, the capture, the item chosen by the
        // list's kind and the keys; LBN_SELCHANGE waits for the release
        // (run r5 `t-ls-click`, `t-ls-ext-*`, D449).
        WM_LBUTTONDOWN => {
            if crate::old::focus::GetFocus() != h && style_of(h) & LBS_COMBOBOX == 0 {
                crate::old::focus::SetFocus(nt_types::narrow(h));
            }
            let Some(st) = load(h) else { return 0 };
            let (x, y) = mouse_xy(lp);
            let (i, outside) = item_at(h, &st, style_of(h), x, y);
            let o = owner(h, &st);
            if o != 0 {
                send(o, WM_LBTRACKPOINT, u64::from(i), lp);
            }
            let Some(mut st) = load(h) else { return 0 };
            st.flags |= CAPTURED;
            if !outside {
                st.flags |= TRACKED;
            }
            save(h, &st);
            crate::old::focus::SetCapture(nt_types::narrow(h));
            if !outside {
                mouse_pick(h, i, wp, false);
            }
            0
        }
        // A double click takes the capture and lets it go, then tells
        // LBN_DBLCLK; the selection stays and the release tells nothing
        // (run r5 `t-ls-dbl`: `L1.ldbl L1.capchg:0 P.cmd:L1,2`, D449).
        WM_LBUTTONDBLCLK => {
            if crate::old::focus::GetFocus() != h && style_of(h) & LBS_COMBOBOX == 0 {
                crate::old::focus::SetFocus(nt_types::narrow(h));
            }
            let Some(st) = load(h) else { return 0 };
            let (x, y) = mouse_xy(lp);
            let (_, outside) = item_at(h, &st, style_of(h), x, y);
            if style_of(h) & LBS_COMBOBOX == 0 {
                crate::old::focus::SetCapture(nt_types::narrow(h));
                crate::old::focus::ReleaseCapture();
            }
            if !outside && let Some(st) = load(h) {
                notify_if(h, &st, LBN_DBLCLK);
            }
            0
        }
        // A drag follows the pointer: a single-selection list selects the
        // item under it, an extended one from the anchor to it; held above
        // or below the list it scrolls an item at a time (run r5
        // `t-ls-drag`, `t-ls-ext-drag`, `t-ls-drag-below-hold`, D449).
        WM_MOUSEMOVE => {
            let Some(mut st) = load(h) else { return 0 };
            if st.flags & CAPTURED == 0 {
                return 0;
            }
            let style = style_of(h);
            let (x, y) = mouse_xy(lp);
            let r = rect_of(h);
            let side = if y < r.t {
                ABOVE
            } else if y >= r.b {
                BELOW
            } else {
                0
            };
            if side != 0 && style & LBS_MULTICOLUMN == 0 {
                let was = st.flags & (ABOVE | BELOW);
                st.flags = (st.flags & !(ABOVE | BELOW)) | side | TRACKED;
                save(h, &st);
                if was == 0 {
                    crate::old::SetTimer(nt_types::narrow(h), nt_types::narrow(DRAG_TIMER), DRAG_SCROLL_MS, 0);
                    drag_step(h);
                }
                return 0;
            }
            if st.flags & (ABOVE | BELOW) != 0 {
                st.flags &= !(ABOVE | BELOW);
                save(h, &st);
                crate::old::KillTimer(nt_types::narrow(h), nt_types::narrow(DRAG_TIMER));
            }
            if style & LBS_MULTIPLESEL != 0 || st.sel.count == 0 {
                return 0;
            }
            let (i, _) = item_at(h, &st, style, x, y);
            let now = if style & LBS_EXTENDEDSEL != 0 { st.sel.caret } else { st.sel.single };
            if now != i as i32 {
                if let Some(mut st) = load(h) {
                    st.flags |= TRACKED;
                    save(h, &st);
                }
                mouse_pick(h, i, 0, true);
            }
            0
        }
        WM_TIMER if wp == DRAG_TIMER => {
            drag_step(h);
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let combo = load(h).map_or(0, |s| s.combo);
            if end_track(h, m == WM_LBUTTONUP) && m == WM_LBUTTONUP && combo != 0 {
                crate::old::combo::list_chosen(combo);
            }
            0
        }
        WM_VSCROLL => {
            let Some(st) = load(h) else { return 0 };
            let v = i64::from(visible(h, &st));
            let top = i64::from(st.sel.top);
            let to = match wp & 0xFFFF {
                0 => top - 1,
                1 => top + 1,
                2 => top - v,
                3 => top + v,
                4 | 5 => ((wp >> 16) & 0xFFFF) as i64,
                6 => 0,
                7 => i64::from(st.sel.count),
                _ => top,
            };
            scroll_to(h, to);
            0
        }
        WM_HSCROLL => {
            let Some(mut st) = load(h) else { return 0 };
            let w = rect_of(h).r.max(1);
            let to = match wp & 0xFFFF {
                0 => st.x_off - st.item_h,
                1 => st.x_off + st.item_h,
                2 => st.x_off - w,
                3 => st.x_off + w,
                4 | 5 => ((wp >> 16) & 0xFFFF) as i32,
                6 => 0,
                7 => st.extent,
                _ => st.x_off,
            };
            st.x_off = to.clamp(0, (st.extent - w).max(0));
            save(h, &st);
            sync_bars(h);
            invalidate(h, true);
            0
        }
        // The wheel scrolls SPI_GETWHEELSCROLLLINES items a notch, a
        // fraction of a notch its share, telling nothing (run r5
        // `ls-wheel-40x3`: three turns of -40, top 3, D449).
        WM_MOUSEWHEEL => {
            let Some(mut st) = load(h) else { return 0 };
            let per = match crate::old::edit::wheel_scroll_lines() {
                u32::MAX => visible(h, &st),
                v => v,
            };
            let n = controls::scroll::wheel_lines(&mut st.wheel, i32::from((wp >> 16) as u16 as i16), per);
            save(h, &st);
            if n != 0 {
                scroll_to(h, i64::from(st.sel.top) + i64::from(n));
            }
            0
        }
        LB_ADDSTRING => insert(h, None, lp),
        LB_INSERTSTRING => {
            let at = if wp as i32 == -1 { load(h).map_or(0, |s| s.sel.count) } else { wp as u32 };
            insert(h, Some(at), lp)
        }
        LB_DELETESTRING => delete(h, wp as u32),
        LB_RESETCONTENT => {
            reset(h);
            0
        }
        LB_GETCOUNT => load(h).map_or(0, |s| u64::from(s.sel.count)),
        LB_GETTEXT | LB_GETTEXTLEN => {
            let Some(st) = load(h) else { return LB_ERR };
            let i = wp as u32;
            if i >= st.sel.count {
                ptr::set_last_error(INVALID_INDEX);
                return LB_ERR;
            }
            if !has_strings(style_of(h)) {
                if m == LB_GETTEXT && lp != 0 {
                    ptr::write_ptr(lp, data_of(&st, i));
                }
                return ptr::PTR_BYTES;
            }
            let p = text_of(&st, i);
            let n = units(p) as u64;
            if m == LB_GETTEXT && lp != 0 {
                ptr::copy(lp, p, 2 * n);
                GuestPtr::<u16>::new(lp).add(n as usize).write(0);
            }
            n
        }
        LB_GETITEMDATA => {
            let Some(st) = load(h) else { return LB_ERR };
            if wp as u32 >= st.sel.count {
                ptr::set_last_error(INVALID_INDEX);
                return LB_ERR;
            }
            data_of(&st, wp as u32)
        }
        LB_SETITEMDATA => {
            let Some(st) = load(h) else { return LB_ERR };
            if wp as u32 >= st.sel.count {
                ptr::set_last_error(INVALID_INDEX);
                return LB_ERR;
            }
            field!(item(&st, wp as u32), Item.data).write(lp);
            // TRUE (run r3 ctl-lb-setitemdata 1).
            1
        }
        LB_SETCURSEL => {
            if multi(style_of(h)) {
                return LB_ERR;
            }
            let Some(st) = load(h) else { return LB_ERR };
            let i = wp as i32;
            if i == -1 {
                set_cur(h, -1);
                return LB_ERR;
            }
            // Out of range: LB_ERR, the selection kept (run r3
            // ctl-lb-getcursel-after-bad 2).
            if i < 0 || i as u32 >= st.sel.count {
                return LB_ERR;
            }
            set_cur(h, i);
            i as u32 as u64
        }
        LB_GETCURSEL => {
            let Some(st) = load(h) else { return LB_ERR };
            // A multiple-selection list answers its caret (run r3
            // ctl-lb-multi-getcursel 2).
            let v = if multi(style_of(h)) { st.sel.caret } else { st.sel.single };
            v as i64 as u64
        }
        LB_SETSEL => {
            if !multi(style_of(h)) {
                return LB_ERR;
            }
            let Some(mut st) = load(h) else { return LB_ERR };
            let i = lp as i32;
            if i == -1 {
                select_range(h, 0, u32::MAX, wp != 0);
            } else {
                if i < 0 || i as u32 >= st.sel.count {
                    return LB_ERR;
                }
                set_selected(&st, i as u32, wp != 0);
                st.sel.caret = i;
                st.sel.anchor = i;
                save(h, &st);
            }
            // Repainted later: no drawing now (run r3 ctl-lb-multi-setsel
            // 0 12345 keeps the caller's error).
            invalidate(h, true);
            0
        }
        LB_GETSEL => {
            let Some(st) = load(h) else { return LB_ERR };
            if wp as u32 >= st.sel.count {
                return LB_ERR;
            }
            u64::from(selected(&st, wp as u32) || st.sel.single == wp as i32)
        }
        LB_GETSELCOUNT => {
            if !multi(style_of(h)) {
                return LB_ERR;
            }
            let Some(st) = load(h) else { return LB_ERR };
            (0..st.sel.count).filter(|&i| selected(&st, i)).count() as u64
        }
        LB_GETSELITEMS => {
            if !multi(style_of(h)) {
                return LB_ERR;
            }
            let Some(st) = load(h) else { return LB_ERR };
            // The caller's INT array of `wp` elements, written one index
            // at a time.
            let out = GuestSlice::new(GuestPtr::<i32>::new(lp), wp as usize);
            let mut n = 0u64;
            for i in 0..st.sel.count {
                if n >= wp {
                    break;
                }
                if selected(&st, i) {
                    out.set(n as usize, i as i32);
                    n += 1;
                }
            }
            n
        }
        LB_SELITEMRANGE | LB_SELITEMRANGEEX => {
            if !multi(style_of(h)) {
                return LB_ERR;
            }
            if m == LB_SELITEMRANGE {
                select_range(h, lp as u16 as u32, (lp >> 16) as u16 as u32, wp != 0);
            } else if (wp as i32) <= (lp as i32) {
                select_range(h, wp as u32, lp as u32, true);
            } else {
                select_range(h, lp as u32, wp as u32, false);
            }
            redraw(h);
            0
        }
        LB_SELECTSTRING => {
            if multi(style_of(h)) {
                return LB_ERR;
            }
            match find(h, wp as i32, lp, false) {
                Some(i) => {
                    set_cur(h, i as i32);
                    u64::from(i)
                }
                None => LB_ERR,
            }
        }
        LB_FINDSTRING | LB_FINDSTRINGEXACT => find(h, wp as i32, lp, m == LB_FINDSTRINGEXACT).map_or(LB_ERR, u64::from),
        LB_GETTOPINDEX => load(h).map_or(0, |s| u64::from(s.sel.top)),
        LB_SETTOPINDEX => {
            let Some(st) = load(h) else { return LB_ERR };
            if wp as u32 >= st.sel.count.max(1) {
                return LB_ERR;
            }
            scroll_to(h, wp as i64);
            0
        }
        LB_GETITEMHEIGHT => {
            let Some(st) = load(h) else { return LB_ERR };
            let style = style_of(h);
            if style & LBS_OWNERDRAWVARIABLE != 0 && (wp as u32) < st.sel.count {
                return height_of(&st, style, wp as u32) as u64;
            }
            st.item_h as u64
        }
        LB_SETITEMHEIGHT => {
            let Some(mut st) = load(h) else { return LB_ERR };
            let hgt = (lp as u16).max(1) as i32;
            if style_of(h) & LBS_OWNERDRAWVARIABLE != 0 {
                if wp as u32 >= st.sel.count {
                    return LB_ERR;
                }
                set_height(&st, wp as u32, hgt);
            } else {
                st.item_h = hgt;
                save(h, &st);
                integral_height(h);
            }
            changed_list(h);
            0
        }
        LB_GETITEMRECT => {
            let Some(st) = load(h) else { return LB_ERR };
            if lp == 0 || (wp as u32 >= st.sel.count && st.sel.count > 0) {
                return LB_ERR;
            }
            let r =
                item_rect(h, &st, style_of(h), wp as u32).unwrap_or(Rc { l: 0, t: -st.item_h, r: rect_of(h).r, b: 0 });
            r.write(lp);
            1
        }
        LB_ITEMFROMPOINT => {
            let Some(st) = load(h) else { return LB_ERR };
            let (x, y) = mouse_xy(lp);
            let (i, outside) = item_at(h, &st, style_of(h), x, y);
            u64::from(i & 0xFFFF) | (u64::from(outside) << 16)
        }
        LB_SETCARETINDEX => {
            let Some(mut st) = load(h) else { return LB_ERR };
            if wp as u32 >= st.sel.count {
                return LB_ERR;
            }
            st.sel.caret = wp as i32;
            if lp == 0 {
                show_item(h, &mut st, wp as u32);
            }
            save(h, &st);
            sync_bars(h);
            redraw(h);
            0
        }
        LB_GETCARETINDEX => load(h).map_or(LB_ERR, |s| s.sel.caret.max(0) as u64),
        LB_SETANCHORINDEX => {
            let Some(mut st) = load(h) else { return LB_ERR };
            if wp as u32 >= st.sel.count {
                return LB_ERR;
            }
            st.sel.anchor = wp as i32;
            save(h, &st);
            0
        }
        LB_GETANCHORINDEX => load(h).map_or(LB_ERR, |s| s.sel.anchor as i64 as u64),
        LB_SETHORIZONTALEXTENT => {
            if let Some(mut st) = load(h) {
                st.extent = wp as i32;
                save(h, &st);
                sync_bars(h);
            }
            0
        }
        LB_GETHORIZONTALEXTENT => load(h).map_or(0, |s| s.extent as u64),
        LB_SETCOLUMNWIDTH => {
            if let Some(mut st) = load(h) {
                st.col_w = wp as i32;
                save(h, &st);
                invalidate(h, true);
            }
            0
        }
        LB_SETTABSTOPS => {
            let Some(mut st) = load(h) else { return 0 };
            if style_of(h) & LBS_USETABSTOPS == 0 {
                return 0;
            }
            heap_free(st.tabs);
            st.tabs = 0;
            st.tab_n = 0;
            let n = (wp as u32).min(64);
            if n > 0
                && lp != 0
                && let Some(tabs) = HeapBlock::new_zeroed(4 * u64::from(n))
            {
                ptr::copy(tabs.addr(), lp, 4 * u64::from(n));
                // The window's until replaced or `destroy`.
                st.tabs = tabs.into_raw();
                st.tab_n = n;
            }
            save(h, &st);
            1
        }
        LB_SETLOCALE => {
            let Some(mut st) = load(h) else { return LB_ERR };
            let old = if st.locale != 0 { st.locale } else { k::GetUserDefaultLCID() };
            st.locale = wp as u32;
            save(h, &st);
            u64::from(old)
        }
        LB_GETLOCALE => {
            load(h).map_or(0, |s| u64::from(if s.locale != 0 { s.locale } else { k::GetUserDefaultLCID() }))
        }
        LB_INITSTORAGE => {
            let Some(mut st) = load(h) else { return LB_ERRSPACE };
            let want = st.sel.count.saturating_add(wp as u32);
            if !reserve(&mut st, want) {
                return LB_ERRSPACE;
            }
            save(h, &st);
            u64::from(st.cap)
        }
        LB_SETCOUNT => {
            // LBS_NODATA only: that many items with no text or data.
            let style = style_of(h);
            if style & LBS_NODATA == 0 {
                return LB_ERR;
            }
            let Some(mut st) = load(h) else { return LB_ERR };
            let n = wp as u32;
            if !reserve(&mut st, n) {
                return LB_ERRSPACE;
            }
            ptr::fill(st.items, ITEM * u64::from(n), 0);
            st.sel = Sel { count: n, ..Sel::default() };
            save(h, &st);
            changed_list(h);
            0
        }
        LB_GETLISTBOXINFO => load(h).map_or(0, |s| u64::from(visible(h, &s))),
        // A directory list (D1314). A box without strings has no place for
        // the names (inferred).
        LB_DIR | LB_ADDFILE if !has_strings(style_of(h)) => {
            drop(crate::old::dirlist::posted(lp));
            LB_ERR
        }
        LB_DIR => crate::old::dirlist::lb_dir(
            wp,
            lp,
            |name| insert(h, None, name),
            || load(h).map_or(0, |s| s.sel.count.into()),
        ),
        LB_ADDFILE => crate::old::dirlist::lb_addfile(lp, |name| insert(h, None, name)),
        _ => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

/// GetListBoxInfo: the items per column.
#[unsafe(no_mangle)]
pub extern "system" fn GetListBoxInfo(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    crate::old::SendMessageW(nt_types::narrow(h), LB_GETLISTBOXINFO, 0, 0) as u32
}
