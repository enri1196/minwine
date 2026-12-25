//! `ComboBoxEx32` (D1224): a combo box whose items have images and indents.
//!
//! The control is the parent of a user32 ComboBox that fills it and that this
//! file draws (CBS_OWNERDRAWFIXED). The items are the control's; the combo box
//! has their texts, so that its keys and its edit control work as they do
//! alone. Where an item, its image and its text go is `controls::comboex`'s.

use crate::ctl::{self, *};
use crate::imports::{self as im, HeapBlock};
use crate::subclass;
use controls::comboex as cx;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{
    CBE_MAX_STR_LEN, ComboBoxExItemW, ComboBoxInfo, CreateStructW, DrawItemStruct, MeasureItemStruct, NmCbeDragBeginA,
    NmCbeDragBeginW, NmCbeEndEditA, NmCbeEndEditW, NmComboBoxExW, WindowPos,
};
use nt_types::{Ptr, SPtr};

/// "ComboBoxEx32", and the "ComboBox" in it.
const CLASS: [u16; 13] = [67, 111, 109, 98, 111, 66, 111, 120, 69, 120, 51, 50, 0];
const COMBOBOX: [u16; 9] = [67, 111, 109, 98, 111, 66, 111, 120, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_SETREDRAW: u32 = 0x0B;
const WM_MEASUREITEM: u32 = 0x2C;
const WM_WINDOWPOSCHANGING: u32 = 0x46;
const WM_CTLCOLORMSGBOX: u32 = 0x132;
const WM_CTLCOLORSTATIC: u32 = 0x138;

const CBEM_INSERTITEMA: u32 = 0x401;
const CBEM_SETIMAGELIST: u32 = 0x402;
const CBEM_GETIMAGELIST: u32 = 0x403;
const CBEM_GETITEMA: u32 = 0x404;
const CBEM_SETITEMA: u32 = 0x405;
const CBEM_GETCOMBOCONTROL: u32 = 0x406;
const CBEM_GETEDITCONTROL: u32 = 0x407;
const CBEM_SETEXSTYLE: u32 = 0x408;
const CBEM_GETEXTENDEDSTYLE: u32 = 0x409;
const CBEM_HASEDITCHANGED: u32 = 0x40A;
const CBEM_INSERTITEMW: u32 = 0x40B;
const CBEM_SETITEMW: u32 = 0x40C;
const CBEM_GETITEMW: u32 = 0x40D;
const CBEM_SETEXTENDEDSTYLE: u32 = 0x40E;

const CBEN_GETDISPINFOA: i32 = -800;
const CBEN_INSERTITEM: i32 = -801;
const CBEN_DELETEITEM: i32 = -802;
const CBEN_BEGINEDIT: i32 = -804;
const CBEN_ENDEDITA: i32 = -805;
const CBEN_ENDEDITW: i32 = -806;
const CBEN_GETDISPINFOW: i32 = -807;
const CBEN_DRAGBEGINA: i32 = -808;
const CBEN_DRAGBEGINW: i32 = -809;

const CBENF_KILLFOCUS: u32 = 1;
const CBENF_RETURN: u32 = 2;
const CBENF_ESCAPE: u32 = 3;
const CBENF_DROPDOWN: u32 = 4;

const CBEIF_TEXT: u32 = 0x1;
const CBEIF_IMAGE: u32 = 0x2;
const CBEIF_SELECTEDIMAGE: u32 = 0x4;
const CBEIF_OVERLAY: u32 = 0x8;
const CBEIF_INDENT: u32 = 0x10;
const CBEIF_LPARAM: u32 = 0x20;
const CBEIF_DI_SETITEM: u32 = 0x1000_0000;

/// I_IMAGECALLBACK and I_INDENTCALLBACK.
const CALLBACK: i32 = -1;
/// I_IMAGENONE: also an item's image when its caller gave none (inferred).
const NO_IMAGE: i32 = -2;

const CBN_SELCHANGE: u32 = 1;
const CBN_SETFOCUS: u32 = 3;
const CBN_KILLFOCUS: u32 = 4;
const CBN_EDITCHANGE: u32 = 5;
const CBN_DROPDOWN: u32 = 7;
const CBN_SELENDOK: u32 = 9;
const CBN_SELENDCANCEL: u32 = 10;

const CB_FIRST: u32 = 0x140;
const CB_ADDSTRING: u32 = 0x143;
const CB_DELETESTRING: u32 = 0x144;
const CB_DIR: u32 = 0x145;
const CB_GETCURSEL: u32 = 0x147;
const CB_GETLBTEXT: u32 = 0x148;
const CB_GETLBTEXTLEN: u32 = 0x149;
const CB_INSERTSTRING: u32 = 0x14A;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_SETCURSEL: u32 = 0x14E;
const CB_GETITEMDATA: u32 = 0x150;
const CB_SETITEMDATA: u32 = 0x151;
const CB_SETITEMHEIGHT: u32 = 0x153;
const CB_FINDSTRINGEXACT: u32 = 0x158;
const CB_GETCOMBOBOXINFO: u32 = 0x164;
const CB_ERR: u64 = u64::MAX;

const LB_SETCURSEL: u32 = 0x186;
const EM_SETSEL: u32 = 0xB1;
const EM_SETWORDBREAKPROC: u32 = 0xD0;

const CBS_SIMPLE: u32 = 1;
const CBS_KIND: u32 = 3;
/// WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_VSCROLL | CBS_AUTOHSCROLL |
/// CBS_HASSTRINGS.
const COMBO_STYLE: u32 = 0x4000_0000 | 0x1000_0000 | 0x0400_0000 | 0x0020_0000 | 0x40 | 0x200;
const CBS_OWNERDRAWFIXED: u32 = 0x10;
/// WS_BORDER | WS_VSCROLL | WS_HSCROLL: the combo box's, not the control's.
const NOT_OWN: u32 = 0x0080_0000 | 0x0020_0000 | 0x0010_0000;

const ODS_SELECTED: u32 = 0x1;
const ODS_DISABLED: u32 = 0x4;
const ODS_FOCUS: u32 = 0x10;
const ODS_COMBOBOXEDIT: u32 = 0x1000;

nt_types::abi_struct! {
    #[layout(size = 160, no_padding)]
    /// The control's block (`ctl.rs`), reached as the trackbar's is.
    #[repr(C)]
    struct Control {
        common: ControlCommon = 0,
        /// The combo box, and its edit control (0: CBS_DROPDOWNLIST).
        combo: u64 = 32,
        edit: u64 = 40,
        /// CBEM_SETIMAGELIST's list: the program's.
        images: u64 = 48,
        /// `CBES_EX_*`.
        ex: u64 = 56,
        /// [`Item`]s, one for each of the combo box's strings.
        items: ItemSlots = 64,
        /// CBEM_SETITEM's item -1: at most one, shown while none is selected.
        own: ItemSlots = 88,
        /// 1 from CBEN_BEGINEDIT to CBEN_ENDEDIT.
        editing: u64 = 112,
        /// 1 once the user changed the edit control's text.
        changed: u64 = 120,
        /// 1 while the list is dropped, and the selection it had then.
        dropped: u64 = 128,
        before: u64 = 136,
        /// The point of a press on the edit control's image, with bit 32.
        press: u64 = 144,
        /// Never written: zero.
        _rest: u64 = 152,
    }
}

nt_types::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// An item.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(crate) struct Item {
        /// Its own copy, or LPSTR_TEXTCALLBACK.
        text: u64 = 0,
        lparam: u64 = 8,
        image: i32 = 16,
        selected: i32 = 20,
        /// Kept for CBEM_GETITEM: image lists draw no overlays (D398).
        overlay: i32 = 24,
        indent: i32 = 28,
        /// 1 when `selected` was given.
        has_selected: u32 = 32,
        _pad: u32 = 36,
    }
}

type Block = GuestPtr<Control>;

macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Control.$f).read() }
    }};
}

macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Control.$f).write(v);
        }
    }};
}

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

fn items(b: Block) -> Items<Item> {
    Items::new(field!(b, Control.items))
}

fn own(b: Block) -> Items<Item> {
    Items::new(field!(b, Control.own))
}

/// Item `i` of the list, or -1's.
fn item(b: Block, i: i64) -> Option<GuestPtr<Item>> {
    if b.is_null() {
        return None;
    }
    let (store, i) = if i == -1 { (own(b), 0) } else { (items(b), usize::try_from(i).ok()?) };
    (i < store.len()).then(|| store.at(i))
}

/// A message to the combo box.
fn combo(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    match get!(block(h), combo) {
        0 => 0,
        c => im::SendMessageW(c, m, wp, lp),
    }
}

/// The item selected, -1 for none.
fn selected(h: u64) -> i64 {
    i64::from(combo(h, CB_GETCURSEL, 0, 0) as i32)
}

fn info(h: u64) -> ComboBoxInfo {
    let mut i = ComboBoxInfo { cb_size: size_of::<ComboBoxInfo>() as u32, ..ComboBoxInfo::default() };
    let p = GuestPtr::of(&mut i);
    combo(h, CB_GETCOMBOBOXINFO, 0, p.addr());
    p.read()
}

fn simple(h: u64) -> bool {
    ctl::style(h) & CBS_KIND == CBS_SIMPLE
}

fn ex(h: u64) -> u32 {
    get!(block(h), ex) as u32
}

// ------------------------------------------------------------ what an item says

/// CBEN_GETDISPINFO for `want` of item `i` with the text buffer `text`: the
/// parent's answer.
fn ask(h: u64, i: i64, want: u32, text: u64, ansi: bool) -> ComboBoxExItemW {
    let it = item(block(h), i).map(GuestPtr::read).unwrap_or_default();
    let mut nm = NmComboBoxExW {
        item: ComboBoxExItemW {
            mask: want,
            item: nt_types::narrow(i as u64),
            text: nt_types::narrow(text),
            cch_text_max: if text != 0 { CALLBACK_TEXT } else { 0 },
            lparam: nt_types::narrow(it.lparam),
            ..ComboBoxExItemW::default()
        },
        ..NmComboBoxExW::default()
    };
    let p = GuestPtr::of(&mut nm);
    ctl::notify(h, p.addr(), if ansi { CBEN_GETDISPINFOA } else { CBEN_GETDISPINFOW });
    let given = field!(p, NmComboBoxExW.item).read();
    // The parent keeps nothing: the item keeps the answer (Learn).
    if given.mask & CBEIF_DI_SETITEM != 0
        && let Some(at) = item(block(h), i)
    {
        let mut it = at.read();
        merge(&mut it, &given, want & !CBEIF_TEXT, ansi);
        at.write(it);
        if want & CBEIF_TEXT != 0 {
            set_text(h, i, ctl::dup(nt_types::wide(given.text), ansi));
        }
    }
    given
}

/// Item `i`'s text.
fn text_of(h: u64, i: i64) -> Text {
    match item(block(h), i).map(|at| field!(at, Item.text).read()) {
        Some(TEXT_CALLBACK) => {
            ctl::ask_text(h, |buffer, ansi| nt_types::wide(ask(h, i, CBEIF_TEXT, buffer, ansi).text))
        }
        Some(p) => Text::stored(p),
        None => Text::stored(0),
    }
}

/// Item `i`'s number `want` (an image or the indent), which is `stored`, or the
/// parent's answer for a callback.
fn number(h: u64, i: i64, want: u32, stored: i32) -> i32 {
    if stored != CALLBACK {
        return stored;
    }
    let given = ask(h, i, want, 0, common(ctl::block(h), cc::ansi) != 0);
    match want {
        CBEIF_IMAGE => given.image,
        CBEIF_SELECTEDIMAGE => given.selected_image,
        CBEIF_OVERLAY => given.overlay,
        _ => given.indent,
    }
}

/// The image of item `i`, of a selected one when `chosen`; -2 for none.
fn image_of(h: u64, i: i64, chosen: bool) -> i32 {
    match item(block(h), i).map(GuestPtr::read) {
        None => NO_IMAGE,
        Some(it) if chosen && it.has_selected != 0 => number(h, i, CBEIF_SELECTEDIMAGE, it.selected),
        Some(it) => number(h, i, CBEIF_IMAGE, it.image),
    }
}

fn indent_of(h: u64, i: i64) -> i32 {
    number(h, i, CBEIF_INDENT, item(block(h), i).map_or(0, |at| field!(at, Item.indent).read()))
}

// ------------------------------------------------------------ the items

/// The members of `from` that `mask` names, into `it`. The text is copied; the
/// caller frees the one before.
fn merge(it: &mut Item, from: &ComboBoxExItemW, mask: u32, ansi: bool) {
    if mask & CBEIF_TEXT != 0 {
        let p = nt_types::wide(from.text);
        it.text = if from.text == nt_types::narrow(TEXT_CALLBACK) { TEXT_CALLBACK } else { ctl::dup(p, ansi) };
    }
    if mask & CBEIF_IMAGE != 0 {
        it.image = from.image;
    }
    if mask & CBEIF_SELECTEDIMAGE != 0 {
        it.selected = from.selected_image;
        it.has_selected = 1;
    }
    if mask & CBEIF_OVERLAY != 0 {
        it.overlay = from.overlay;
    }
    if mask & CBEIF_INDENT != 0 {
        it.indent = from.indent;
    }
    if mask & CBEIF_LPARAM != 0 {
        it.lparam = nt_types::wide_s(from.lparam);
    }
}

/// The string the combo box gets for a text: a callback's is empty there.
fn string(p: u64) -> u64 {
    static EMPTY: [u16; 1] = [0];
    if p == 0 || p == TEXT_CALLBACK { EMPTY.as_ptr() as u64 } else { p }
}

/// The selection moved without a word to the edit control.
fn select_quietly(h: u64, i: i64) {
    im::SendMessageW(nt_types::wide_s(info(h).hwnd_list), LB_SETCURSEL, i as u64, 0);
}

/// `text` as item `i`'s, in place of the one there, which goes: here, in the
/// combo box and, for the item it shows, in the edit control.
fn set_text(h: u64, i: i64, text: u64) {
    let Some(at) = item(block(h), i) else {
        ctl::free_text(text);
        return;
    };
    let text_at = field!(at, Item.text);
    ctl::free_text(text_at.read());
    text_at.write(text);
    let now = selected(h);
    if i >= 0 {
        combo(h, CB_DELETESTRING, i as u64, 0);
        combo(h, CB_INSERTSTRING, i as u64, string(text));
        if now >= 0 {
            select_quietly(h, now);
        }
    }
    if i == now {
        show_text(h);
    }
}

/// CBEN_INSERTITEM and CBEN_DELETEITEM of item `i` as it is.
fn tell(h: u64, code: i32, i: i64) {
    let Some(it) = item(block(h), i).map(GuestPtr::read) else { return };
    let mut nm = NmComboBoxExW {
        item: ComboBoxExItemW {
            mask: CBEIF_TEXT | CBEIF_IMAGE | CBEIF_SELECTEDIMAGE | CBEIF_OVERLAY | CBEIF_INDENT | CBEIF_LPARAM,
            item: nt_types::narrow(i as u64),
            // Unicode whatever the parent's format is (inferred).
            text: nt_types::narrow(it.text),
            cch_text_max: ctl::len(it.text) as i32,
            image: it.image,
            selected_image: it.selected,
            overlay: it.overlay,
            indent: it.indent,
            lparam: nt_types::narrow(it.lparam),
            ..ComboBoxExItemW::default()
        },
        ..NmComboBoxExW::default()
    };
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), code);
}

/// CBEM_INSERTITEM: the item's index, or -1.
fn insert(h: u64, p: u64, ansi: bool) -> u64 {
    let b = block(h);
    if p == 0 {
        return CB_ERR;
    }
    let given = GuestPtr::<ComboBoxExItemW>::new(p).read();
    let a = items(b);
    let Some(i) = cx::insert_at(nt_types::wide_s(given.item) as i64, a.len()) else { return CB_ERR };
    let mut it = Item { image: NO_IMAGE, selected: NO_IMAGE, ..Item::default() };
    merge(&mut it, &given, given.mask, ansi);
    let Some(at) = a.insert(i) else {
        ctl::free_text(it.text);
        return CB_ERR;
    };
    at.write(it);
    if combo(h, CB_INSERTSTRING, i as u64, string(it.text)) as i32 != i as i32 {
        a.remove(i);
        ctl::free_text(it.text);
        return CB_ERR;
    }
    tell(h, CBEN_INSERTITEM, i as i64);
    i as u64
}

/// CBEM_SETITEM. Item -1 is what the edit control shows (Learn): no item of
/// the list is selected then.
fn change(h: u64, p: u64, ansi: bool) -> bool {
    if p == 0 {
        return false;
    }
    let given = GuestPtr::<ComboBoxExItemW>::new(p).read();
    let i = nt_types::wide_s(given.item) as i64;
    let b = block(h);
    if i == -1 {
        if own(b).len() == 0 {
            let Some(at) = own(b).insert(0) else { return false };
            at.write(Item { image: NO_IMAGE, selected: NO_IMAGE, ..Item::default() });
        }
        select_quietly(h, -1);
    }
    let Some(at) = item(b, i) else { return false };
    let mut it = at.read();
    merge(&mut it, &given, given.mask & !CBEIF_TEXT, ansi);
    at.write(it);
    if given.mask & CBEIF_TEXT != 0 {
        let mut text = Item::default();
        merge(&mut text, &given, CBEIF_TEXT, ansi);
        set_text(h, i, text.text);
    }
    redraw_face(h);
    im::InvalidateRect(nt_types::wide_s(info(h).hwnd_list), 0, 1);
    true
}

/// The edit control's text.
fn edit_text(h: u64) -> Option<HeapBlock> {
    let edit = get!(block(h), edit);
    let n = im::SendMessageW(edit, WM_GETTEXTLENGTH, 0, 0);
    let text = HeapBlock::new_zeroed(2 * n + 2)?;
    im::SendMessageW(edit, WM_GETTEXT, n + 1, text.addr());
    Some(text)
}

/// CBEM_GETITEM. Item -1 is what the edit control shows: its text, and the
/// rest of the item selected. A callback is answered by the parent (run
/// 51756426351, `an image the parent gives 1`; the other members like the image
/// are inferred, D1234).
fn read(h: u64, p: u64, ansi: bool) -> bool {
    if p == 0 {
        return false;
    }
    let p = GuestPtr::<ComboBoxExItemW>::new(p);
    let mask = field!(p, ComboBoxExItemW.mask).read();
    let asked = nt_types::wide_s(field!(p, ComboBoxExItemW.item).read()) as i64;
    let i = if asked == -1 { selected(h) } else { asked };
    let found = item(block(h), i).map(GuestPtr::read);
    if found.is_none() && asked != -1 {
        return false;
    }
    if mask & CBEIF_TEXT != 0 {
        let (dst, max) = (field!(p, ComboBoxExItemW.text).read(), field!(p, ComboBoxExItemW.cch_text_max).read());
        let dst = nt_types::wide(dst);
        if asked == -1 && get!(block(h), edit) != 0 {
            let text = edit_text(h);
            ctl::put(dst, max, text.as_ref().map_or(0, HeapBlock::addr), ansi);
        } else {
            ctl::put(dst, max, text_of(h, i).at, ansi);
        }
    }
    let it = found.unwrap_or(Item { image: NO_IMAGE, selected: NO_IMAGE, ..Item::default() });
    if mask & CBEIF_IMAGE != 0 {
        field!(p, ComboBoxExItemW.image).write(number(h, i, CBEIF_IMAGE, it.image));
    }
    if mask & CBEIF_SELECTEDIMAGE != 0 {
        field!(p, ComboBoxExItemW.selected_image).write(number(h, i, CBEIF_SELECTEDIMAGE, it.selected));
    }
    if mask & CBEIF_OVERLAY != 0 {
        field!(p, ComboBoxExItemW.overlay).write(number(h, i, CBEIF_OVERLAY, it.overlay));
    }
    if mask & CBEIF_INDENT != 0 {
        field!(p, ComboBoxExItemW.indent).write(number(h, i, CBEIF_INDENT, it.indent));
    }
    if mask & CBEIF_LPARAM != 0 {
        field!(p, ComboBoxExItemW.lparam).write(nt_types::narrow(it.lparam));
    }
    true
}

/// Item `i` gone after CBEN_DELETEITEM.
fn forget(h: u64, i: usize) {
    tell(h, CBEN_DELETEITEM, i as i64);
    let b = block(h);
    if !b.is_null()
        && let Some(it) = items(b).get(i)
    {
        ctl::free_text(it.text);
        items(b).remove(i);
    }
}

fn forget_all(h: u64) {
    while !block(h).is_null() && items(block(h)).len() > 0 {
        forget(h, items(block(h)).len() - 1);
    }
}

/// CB_FINDSTRINGEXACT, by CBES_EX_CASESENSITIVE.
fn find(h: u64, start: i64, text: u64) -> Option<usize> {
    if text == 0 {
        return None;
    }
    let exact = ex(h) & cx::CBES_EX_CASESENSITIVE != 0;
    cx::search(start, items(block(h)).len()).find(|&i| {
        let t = text_of(h, i as i64);
        let at = string(t.at);
        if exact {
            ptr::wide_str(GuestPtr::new(at)).iter().eq(ptr::wide_str(GuestPtr::new(text)).iter())
        } else {
            im::lstrcmpiW(at, text) == 0
        }
    })
}

/// The edit control says what the item selected does: the combo box says it
/// itself except for a text the parent gives and for item -1.
fn show_text(h: u64) {
    let i = selected(h);
    if get!(block(h), edit) == 0 {
        return;
    }
    let stored = item(block(h), i).map_or(0, |at| field!(at, Item.text).read());
    if stored == TEXT_CALLBACK || i == -1 || edit_differs(h, stored) {
        let t = text_of(h, i);
        combo(h, WM_SETTEXT, 0, string(t.at));
        im::SendMessageW(get!(block(h), edit), EM_SETSEL, 0, u64::MAX);
    }
}

fn edit_differs(h: u64, text: u64) -> bool {
    edit_text(h).is_none_or(|e| {
        ptr::wide_str(GuestPtr::new(e.addr())).iter().ne(ptr::wide_str(GuestPtr::new(string(text))).iter())
    })
}

// ------------------------------------------------------------ editing

/// CBEN_BEGINEDIT: the list drops, or the edit control is used (Learn).
fn begin(h: u64) {
    if get!(block(h), editing) == 0 {
        set!(block(h), editing, 1);
        ctl::notify_code(h, CBEN_BEGINEDIT);
    }
}

/// CBEN_ENDEDIT for `why`: true when the parent refuses it. The text and the
/// item it is; -1 for a text no item has.
fn end(h: u64, why: u32) -> bool {
    let b = block(h);
    if b.is_null() {
        return false;
    }
    let chosen = selected(h);
    let (i, changed) = if why == CBENF_DROPDOWN {
        (chosen, chosen != get!(b, before) as i64)
    } else {
        let text = edit_text(h);
        let at = text.as_ref().map_or(0, HeapBlock::addr);
        (find(h, -1, at).map_or(-1, |i| i as i64), get!(b, changed) != 0)
    };
    set!(b, editing, 0);
    set!(b, changed, 0);
    let mut nm = NmCbeEndEditW { changed: changed.into(), selection: i as i32, why, ..NmCbeEndEditW::default() };
    let p = GuestPtr::of(&mut nm);
    let text = field!(p, NmCbeEndEditW.text).addr();
    if why == CBENF_DROPDOWN {
        ctl::put(text, CBE_MAX_STR_LEN as i32, text_of(h, i).at, false);
    } else {
        let t = edit_text(h);
        ctl::put(text, CBE_MAX_STR_LEN as i32, t.as_ref().map_or(0, HeapBlock::addr), false);
    }
    let refused = if common(b.addr(), cc::ansi) != 0 {
        let mut a = NmCbeEndEditA { changed: changed.into(), selection: i as i32, why, ..NmCbeEndEditA::default() };
        let a = GuestPtr::of(&mut a);
        ctl::put(field!(a, NmCbeEndEditA.text).addr(), CBE_MAX_STR_LEN as i32, text, true);
        ctl::notify(h, a.addr(), CBEN_ENDEDITA)
    } else {
        ctl::notify(h, p.addr(), CBEN_ENDEDITW)
    } != 0;
    if block(h).is_null() {
        return refused;
    }
    match why {
        // The selection before comes back (inferred for a refusal of the
        // others).
        CBENF_DROPDOWN if refused => {
            combo(h, CB_SETCURSEL, get!(block(h), before), 0);
            show_text(h);
        }
        // ESC leaves the text (run 51756426351, D1234).
        CBENF_DROPDOWN | CBENF_ESCAPE => {}
        _ if refused => {
            if chosen >= 0 {
                show_text(h);
            }
        }
        // What was typed is an item, or none.
        _ if i != chosen => select_quietly(h, i),
        _ => {}
    }
    redraw_face(h);
    refused
}

/// A notification of the combo box: the control's own work, then the parent's
/// message with the control's window (Learn).
fn told(h: u64, code: u32) -> u64 {
    let b = block(h);
    let edits = get!(b, edit) != 0;
    match code {
        CBN_SETFOCUS if edits => begin(h),
        CBN_DROPDOWN => {
            set!(b, dropped, 1);
            set!(b, before, selected(h) as u64);
            begin(h);
        }
        CBN_EDITCHANGE => {
            begin(h);
            set!(block(h), changed, 1);
        }
        CBN_SELENDOK if get!(b, dropped) != 0 => {
            set!(b, dropped, 0);
            // CBS_DROPDOWNLIST tells no CBEN_ENDEDIT (run 51756426351, D1234).
            if edits {
                end(h, CBENF_DROPDOWN);
            } else {
                set!(b, editing, 0);
            }
        }
        CBN_SELENDCANCEL => {
            set!(b, dropped, 0);
            if !edits {
                set!(b, editing, 0);
            }
        }
        CBN_KILLFOCUS if edits && get!(b, editing) != 0 => {
            end(h, CBENF_KILLFOCUS);
        }
        CBN_SELCHANGE => {
            show_text(h);
            redraw_face(h);
        }
        _ => {}
    }
    let id = u64::from(im::GetDlgCtrlID(h) as u16);
    ctl::forward(h, WM_COMMAND, id | u64::from(code) << 16, h)
}

// ------------------------------------------------------------ the layout

/// The rows as high as the font and the images need (inferred), and the
/// windows as high as the combo box's face.
fn measure(h: u64) {
    let b = block(h);
    if simple(h) || get!(b, combo) == 0 {
        return;
    }
    let row = ctl::font_height(h, ctl::font(b.addr())).max(ctl::image_size(get!(b, images)).1);
    combo(h, CB_SETITEMHEIGHT, 0, u64::from(row as u16));
    combo(h, CB_SETITEMHEIGHT, u64::MAX, u64::from(row as u16));
    fit(h);
}

/// The combo box's height: its face's, two rows of edge around rcItem.
fn face(h: u64) -> i32 {
    info(h).rc_item.bottom + 2
}

fn window_height(h: u64) -> i32 {
    let mut r = [0i32; 4];
    im::GetWindowRect(h, ptr::addr_of(&mut r));
    r[3] - r[1]
}

fn fit(h: u64) {
    let b = block(h);
    let c = ctl::client(h);
    // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
    let resize = |w, cx, cy| im::SetWindowPos(w, 0, 0, 0, cx, cy, 0x2 | 0x4 | 0x10);
    if simple(h) {
        resize(get!(b, combo), c.width(), c.height());
        return;
    }
    resize(get!(b, combo), c.width(), face(h));
    if ex(h) & cx::CBES_EX_NOSIZELIMIT == 0 {
        let mut r = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut r));
        let high = face(h) + window_height(h) - c.height();
        if r[3] - r[1] != high {
            resize(h, r[2] - r[0], high);
        }
    }
}

/// Where the edit control's item goes in the combo box's face.
fn face_parts(h: u64) -> (controls::theme::Rect, cx::Parts) {
    let row = ctl::from_abi(info(h).rc_item);
    let images = ctl::image_size(get!(block(h), images));
    (row, cx::parts(row, 0, images, ex(h)))
}

/// The edit control right of its item's image.
fn place_edit(h: u64) {
    let edit = get!(block(h), edit);
    if edit != 0 && !simple(h) {
        let t = face_parts(h).1.text;
        im::SetWindowPos(edit, 0, t.l, t.t, t.width(), t.height(), 0x4 | 0x10);
    }
}

fn redraw_face(h: u64) {
    let c = get!(block(h), combo);
    if c != 0 && !simple(h) {
        ctl::redraw_rect(c, ctl::from_abi(info(h).rc_item));
    }
}

/// The image left of the edit control, which the combo box leaves out.
fn paint_image(h: u64) {
    let b = block(h);
    if get!(b, edit) == 0 || simple(h) {
        return;
    }
    let (row, parts) = face_parts(h);
    let c = get!(b, combo);
    let hdc = im::GetDC(c);
    ctl::fill(hdc, controls::theme::Rect { r: parts.text.l, ..row }, COLOR_WINDOW);
    if let Some((x, y)) = parts.image {
        ctl::draw_image(get!(b, images), image_of(h, selected(h), true), hdc, x, y);
    }
    im::ReleaseDC(c, hdc);
}

/// WM_DRAWITEM: an item of the list, or CBS_DROPDOWNLIST's face.
fn draw(h: u64, p: u64) {
    let d = GuestPtr::<DrawItemStruct>::new(p).read();
    let (i, hdc, row) = (i64::from(d.item_id as i32), nt_types::wide_s(d.hdc), ctl::from_abi(d.rc_item));
    let in_face = d.item_state & ODS_COMBOBOXEDIT != 0;
    let lit = d.item_state & ODS_SELECTED != 0;
    ctl::fill(hdc, row, if lit { COLOR_HIGHLIGHT } else { COLOR_WINDOW });
    if i == -1 && !in_face {
        return;
    }
    // The face has no indent, and the image of a selected item (inferred).
    let indent = if in_face { 0 } else { indent_of(h, i) };
    let images = get!(block(h), images);
    let parts = cx::parts(row, indent, ctl::image_size(images), ex(h));
    if let Some((x, y)) = parts.image {
        ctl::draw_image(images, image_of(h, i, lit || in_face), hdc, x, y);
    }
    let t = text_of(h, i);
    let color = if d.item_state & ODS_DISABLED != 0 || ctl::style(h) & WS_DISABLED != 0 {
        COLOR_GRAYTEXT
    } else if lit {
        COLOR_HIGHLIGHTTEXT
    } else {
        COLOR_WINDOWTEXT
    };
    let dots = if ex(h) & cx::CBES_EX_TEXTENDELLIPSIS != 0 { DT_END_ELLIPSIS } else { 0 };
    ctl::text(hdc, parts.text, t.at, t.n, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | dots, im::GetSysColor(color));
    if d.item_state & ODS_FOCUS != 0 {
        let mut r = ctl::arr(row);
        im::DrawFocusRect(hdc, ptr::addr_of(&mut r));
    }
}

// ------------------------------------------------------------ the windows inside

type Subclass = extern "system" fn(SPtr, u32, Ptr, SPtr, Ptr, Ptr) -> u64;

fn hook(w: u64, f: Subclass, h: u64) {
    let (id, f) = (nt_types::narrow(h), nt_types::narrow(f as usize as u64));
    subclass::SetWindowSubclass(nt_types::narrow(w), f, id, id);
}

/// The combo box: its image, and the edit control beside it.
extern "system" fn combo_proc(w: SPtr, m: u32, wp: Ptr, lp: SPtr, _id: Ptr, h: Ptr) -> u64 {
    let (c, h) = (nt_types::wide_s(w), nt_types::wide(h));
    let b = block(h);
    let at = ctl::point(nt_types::wide_s(lp));
    match m {
        _ if b.is_null() => {}
        WM_LBUTTONDOWN if get!(b, edit) != 0 => {
            // On the image, a drag may begin.
            let (row, parts) = face_parts(h);
            if parts.image.is_some() && (row.l..parts.text.l).contains(&at.0) && (row.t..row.b).contains(&at.1) {
                set!(b, press, 1 << 32 | ctl::pack(at.0, at.1));
                im::SetCapture(c);
            }
        }
        WM_MOUSEMOVE if get!(b, press) != 0 => {
            if ctl::dragged(ctl::point(get!(b, press)), at) {
                im::ReleaseCapture();
                drag(h);
            }
            return 0;
        }
        WM_LBUTTONUP if get!(b, press) != 0 => {
            im::ReleaseCapture();
        }
        WM_CAPTURECHANGED => set!(b, press, 0),
        _ => {}
    }
    let r = subclass::DefSubclassProc(w, m, wp, lp);
    match m {
        WM_SIZE | WM_SETFONT | CB_SETITEMHEIGHT => place_edit(h),
        WM_PAINT if !block(h).is_null() => paint_image(h),
        _ => {}
    }
    r
}

/// CBEN_DRAGBEGIN: the edit control's image is dragged (Learn).
fn drag(h: u64) {
    let text = edit_text(h);
    let at = text.as_ref().map_or(0, HeapBlock::addr);
    // Item -1 is the edit control's (inferred).
    if common(ctl::block(h), cc::ansi) != 0 {
        let mut nm = NmCbeDragBeginA { item: -1, ..NmCbeDragBeginA::default() };
        let p = GuestPtr::of(&mut nm);
        ctl::put(field!(p, NmCbeDragBeginA.text).addr(), CBE_MAX_STR_LEN as i32, at, true);
        ctl::notify(h, p.addr(), CBEN_DRAGBEGINA);
    } else {
        let mut nm = NmCbeDragBeginW { item: -1, ..NmCbeDragBeginW::default() };
        let p = GuestPtr::of(&mut nm);
        ctl::put(field!(p, NmCbeDragBeginW.text).addr(), CBE_MAX_STR_LEN as i32, at, false);
        ctl::notify(h, p.addr(), CBEN_DRAGBEGINW);
    }
}

/// The edit control: RETURN and ESC end the editing (Learn, CBENF_*).
extern "system" fn edit_proc(w: SPtr, m: u32, wp: Ptr, lp: SPtr, _id: Ptr, h: Ptr) -> u64 {
    let owner = nt_types::wide(h);
    if m == WM_KEYDOWN && !block(owner).is_null() && get!(block(owner), dropped) == 0 {
        match nt_types::wide(wp) as u16 {
            0x0D => {
                end(owner, CBENF_RETURN);
                return 0;
            }
            0x1B => {
                end(owner, CBENF_ESCAPE);
                return 0;
            }
            _ => {}
        }
    }
    // WM_CHAR of the two: a single-line edit control beeps at them.
    if m == 0x102 && matches!(nt_types::wide(wp) as u16, 0x0D | 0x1B) {
        return 0;
    }
    subclass::DefSubclassProc(w, m, wp, lp)
}

/// CBES_EX_PATHWORDBREAKPROC's EditWordBreakProc.
extern "system" fn word_break(text: Ptr, at: i32, len: i32, code: i32) -> i32 {
    let units = GuestSlice::<u16>::new(GuestPtr::new(nt_types::wide(text)), len.max(0) as usize);
    cx::path_break(|i| units.get(i), units.len(), at.max(0) as usize, code) as i32
}

fn set_ex(h: u64, mask: u32, style: u32) -> u64 {
    let old = ex(h);
    let new = cx::restyled(old, mask, style);
    let b = block(h);
    set!(b, ex, new.into());
    let edit = get!(b, edit);
    if edit != 0 && (old ^ new) & cx::CBES_EX_PATHWORDBREAKPROC != 0 {
        let f = word_break as extern "system" fn(Ptr, i32, i32, i32) -> i32;
        let on = new & cx::CBES_EX_PATHWORDBREAKPROC != 0;
        im::SendMessageW(edit, EM_SETWORDBREAKPROC, 0, if on { f as usize as u64 } else { 0 });
    }
    place_edit(h);
    fit(h);
    im::InvalidateRect(get!(b, combo), 0, 1);
    old.into()
}

/// WM_CREATE: the combo box, as wide and, dropped, as high as the control was
/// asked to be.
fn create(h: u64, cs: u64) -> bool {
    let style = ctl::style(h);
    let c = ctl::client(h);
    let drawn = if simple(h) { 0 } else { CBS_OWNERDRAWFIXED };
    let combo_style = COMBO_STYLE | drawn | style & (CBS_KIND | WS_DISABLED);
    let id = i64::from(im::GetDlgCtrlID(h)) as u64;
    let inst = field!(GuestPtr::<CreateStructW>::new(cs), CreateStructW.instance).read();
    let class = COMBOBOX.as_ptr() as u64;
    let w = im::CreateWindowExW(0, class, 0, combo_style, 0, 0, c.width(), c.height(), h, id, nt_types::wide(inst), 0);
    let b = block(h);
    if w == 0 || b.is_null() {
        return false;
    }
    set!(b, combo, w);
    let edit = nt_types::wide_s(info(h).hwnd_item);
    set!(b, edit, edit);
    hook(w, combo_proc, h);
    if edit != 0 {
        hook(edit, edit_proc, h);
    }
    im::SendMessageW(w, WM_SETFONT, ctl::font(b.addr()), 0);
    measure(h);
    fit(h);
    true
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    ctl::register_class(&CLASS, 0, p as usize as u64, 32512, 0)
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    if b.is_null() {
        if m == WM_NCCREATE {
            let own = ctl::style(h) & !NOT_OWN;
            im::SetWindowLongPtrW(h, GWL_STYLE, own.into());
            if !ctl::create_block(h, lp, (size_of::<Control>() / 8) as u64) {
                return 0;
            }
        }
        return im::DefWindowProcW(h, m, wp, lp);
    }
    match m {
        WM_CREATE => {
            if create(h, lp) {
                0
            } else {
                u64::MAX
            }
        }
        WM_DESTROY => {
            forget_all(h);
            0
        }
        WM_NCDESTROY => {
            if let Some(it) = own(b).get(0) {
                ctl::free_text(it.text);
            }
            own(b).clear();
            items(b).clear();
            ctl::default(h, m, wp, lp)
        }
        WM_WINDOWPOSCHANGING => {
            // The height is the combo box's face, or less under
            // CBES_EX_NOSIZELIMIT (Learn). SWP_NOSIZE.
            let p = GuestPtr::<WindowPos>::new(lp);
            if get!(b, combo) != 0 && !simple(h) && field!(p, WindowPos.flags).read() & 1 == 0 {
                let high = face(h) + window_height(h) - ctl::client(h).height();
                let cy = field!(p, WindowPos.cy);
                if ex(h) & cx::CBES_EX_NOSIZELIMIT == 0 || cy.read() > high {
                    cy.write(high);
                }
            }
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_SIZE => {
            if get!(b, combo) != 0 {
                fit(h);
            }
            0
        }
        WM_ERASEBKGND => {
            ctl::fill(wp, ctl::client(h), COLOR_WINDOW);
            1
        }
        WM_SETFOCUS => {
            im::SetFocus(get!(b, combo));
            0
        }
        WM_ENABLE => {
            im::EnableWindow(get!(b, combo), wp as u32);
            0
        }
        WM_SETFONT => {
            set_common(b.addr(), cc::font, wp);
            combo(h, m, ctl::font(b.addr()), lp);
            measure(h);
            0
        }
        WM_GETTEXT if get!(b, edit) == 0 => {
            // A text the parent gives is not in the combo box.
            ctl::put(lp, wp.min(i32::MAX as u64) as i32, text_of(h, selected(h)).at, false) as u64
        }
        WM_GETTEXTLENGTH if get!(b, edit) == 0 => text_of(h, selected(h)).n as u64,
        WM_SETTEXT | WM_GETTEXT | WM_GETTEXTLENGTH | WM_GETDLGCODE | WM_SETREDRAW => combo(h, m, wp, lp),
        WM_COMMAND if lp != 0 && lp == get!(b, combo) => told(h, (wp >> 16) as u32 & 0xFFFF),
        WM_MEASUREITEM => {
            let row = ctl::font_height(h, ctl::font(b.addr())) as u32;
            field!(GuestPtr::<MeasureItemStruct>::new(lp), MeasureItemStruct.item_height).write(row);
            1
        }
        WM_DRAWITEM => {
            draw(h, lp);
            1
        }
        WM_CTLCOLORMSGBOX..=WM_CTLCOLORSTATIC => ctl::forward(h, m, wp, lp),
        CBEM_INSERTITEMA | CBEM_INSERTITEMW => insert(h, lp, m == CBEM_INSERTITEMA),
        CBEM_SETITEMA | CBEM_SETITEMW => change(h, lp, m == CBEM_SETITEMA).into(),
        CBEM_GETITEMA | CBEM_GETITEMW => read(h, lp, m == CBEM_GETITEMA).into(),
        CBEM_SETIMAGELIST => {
            let old = get!(b, images);
            set!(b, images, lp);
            measure(h);
            im::InvalidateRect(get!(b, combo), 0, 1);
            old
        }
        CBEM_GETIMAGELIST => get!(b, images),
        CBEM_GETCOMBOCONTROL => get!(b, combo),
        CBEM_GETEDITCONTROL => get!(b, edit),
        // CBEM_SETEXSTYLE is the older name of the same (commctrl.h).
        CBEM_SETEXSTYLE | CBEM_SETEXTENDEDSTYLE => set_ex(h, wp as u32, lp as u32),
        CBEM_GETEXTENDEDSTYLE => ex(h).into(),
        CBEM_HASEDITCHANGED => get!(b, changed),
        // CBEM_DELETEITEM is CB_DELETESTRING.
        CB_DELETESTRING => {
            let i = wp as u32 as usize;
            if i >= items(b).len() {
                return CB_ERR;
            }
            forget(h, i);
            combo(h, m, i as u64, 0)
        }
        CB_RESETCONTENT => {
            forget_all(h);
            combo(h, m, 0, 0)
        }
        CB_SETCURSEL => {
            if let Some(it) = own(b).get(0) {
                own(b).clear();
                ctl::free_text(it.text);
            }
            let r = combo(h, m, nt_types::wide_s(nt_types::narrow(wp)), 0);
            show_text(h);
            redraw_face(h);
            r
        }
        CB_GETITEMDATA | CB_SETITEMDATA => {
            let Some(at) = usize::try_from(wp as i32).ok().and_then(|i| item(b, i as i64)) else { return CB_ERR };
            let data = field!(at, Item.lparam);
            if m == CB_GETITEMDATA {
                return data.read();
            }
            data.write(lp);
            0
        }
        CB_GETLBTEXT | CB_GETLBTEXTLEN => {
            let i = i64::from(wp as i32);
            if i < 0 || item(b, i).is_none() {
                return CB_ERR;
            }
            let t = text_of(h, i);
            if m == CB_GETLBTEXT { ctl::put(lp, i32::MAX, t.at, false) as u64 } else { t.n as u64 }
        }
        CB_FINDSTRINGEXACT => find(h, i64::from(wp as i32), lp).map_or(CB_ERR, |i| i as u64),
        // Not among the messages the control forwards (Learn): CB_ADDSTRING
        // adds nothing and is 0 (run 51756426351; the others inferred, D1234).
        CB_ADDSTRING | CB_INSERTSTRING | CB_DIR => 0,
        CB_SETITEMHEIGHT => {
            let r = combo(h, m, nt_types::wide_s(nt_types::narrow(wp)), lp);
            fit(h);
            r
        }
        CB_FIRST..=CB_GETCOMBOBOXINFO => combo(h, m, wp, lp),
        _ => ctl::default(h, m, wp, lp),
    }
}
