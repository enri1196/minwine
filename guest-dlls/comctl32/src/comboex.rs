//! `ComboBoxEx32` (D1224): a combo box whose items have images and indents.
//!
//! The control is the parent of a user32 ComboBox that fills it and that this
//! file draws (CBS_OWNERDRAWFIXED). The items are the control's; the combo box
//! has their texts, so that its keys and its edit control work as they do
//! alone. Where an item, its image and its text go is `controls::comboex`'s.

use controls::comboex as cx;
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{GuestPtr, GuestSlice, start_of, wide_str};
use nt_types::Ptr;
use nt_types::abi::{
    CBE_MAX_STR_LEN, ComboBoxExItemW, ComboBoxInfo, CreateStructW, DrawItemStruct, MeasureItemStruct, NmCbeDragBeginA,
    NmCbeDragBeginW, NmCbeEndEditA, NmCbeEndEditW, NmComboBoxExW, WindowPos,
};

use crate::ctl::*;
use crate::imports::{self as im, HeapBlock};
use crate::subclass::{DefSubclassProc, SetWindowSubclass, SubclassFn, SubclassProc};

/// "ComboBoxEx32", and the "ComboBox" in it.
const CLASS: &[u16] = &[67, 111, 109, 98, 111, 66, 111, 120, 69, 120, 51, 50, 0];
const COMBOBOX: [u16; 9] = [67, 111, 109, 98, 111, 66, 111, 120, 0];

const WM_ENABLE: u32 = 0x0A;
const WM_SETREDRAW: u32 = 0x0B;
const WM_MEASUREITEM: u32 = 0x2C;
const WM_WINDOWPOSCHANGING: u32 = 0x46;
const WM_CHAR: u32 = 0x102;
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

/// Why CBEN_ENDEDIT is told: `CBENF_*`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    KillFocus = 1,
    Return = 2,
    Escape = 3,
    DropDown = 4,
}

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

const CBN_SELCHANGE: u16 = 1;
const CBN_SETFOCUS: u16 = 3;
const CBN_KILLFOCUS: u16 = 4;
const CBN_EDITCHANGE: u16 = 5;
const CBN_DROPDOWN: u16 = 7;
const CBN_SELENDOK: u16 = 9;
const CBN_SELENDCANCEL: u16 = 10;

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

const LB_SETCURSEL: u32 = 0x186;
const EM_SETSEL: u32 = 0xB1;
const EM_SETWORDBREAKPROC: u32 = 0xD0;

const VK_ESCAPE: u16 = 0x1B;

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
    pub(crate) struct ComboEx {
        common: ControlCommon = 0,
        /// The combo box, and its edit control (NULL: CBS_DROPDOWNLIST).
        combo: Slot<Hwnd> = 32,
        edit: Slot<Hwnd> = 40,
        /// CBEM_SETIMAGELIST's list: the program's.
        images: Slot<HImageList> = 48,
        /// `CBES_EX_*`.
        ex: Slot<u32> = 56,
        /// [`Item`]s, one for each of the combo box's strings.
        items: ItemSlots = 64,
        /// CBEM_SETITEM's item -1: at most one, shown while none is selected.
        own: ItemSlots = 88,
        /// From CBEN_BEGINEDIT to CBEN_ENDEDIT.
        editing: Slot<bool> = 112,
        /// The user changed the edit control's text.
        changed: Slot<bool> = 120,
        /// The list is dropped, and the selection it had then.
        dropped: Slot<bool> = 128,
        before: Slot<Which> = 136,
        /// The edit control's image is pressed, and where.
        pressing: Slot<bool> = 144,
        press: Slot<(i32, i32)> = 152,
    }
}

/// An item: one of the list, or `None`, which a program calls item -1: what
/// the edit control shows while no item of the list is selected.
type Which = Option<usize>;

/// The item that a program's number names, if it can name one.
fn which(number: i64) -> Option<Which> {
    match number {
        -1 => Some(None),
        n => usize::try_from(n).ok().map(Some),
    }
}

/// The number of an item, -1 for `None`.
fn number(i: Which) -> i64 {
    i.map_or(-1, |i| i as i64)
}

nt_types::abi_struct! {
    #[layout(size = 40, no_padding)]
    /// An item.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Item {
        text: Slot<ItemText> = 0,
        lparam: Slot<LParam> = 8,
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

impl Item {
    /// One that nothing is known of.
    const NEW: Item = Item {
        text: Slot::NONE,
        lparam: Slot::NOTHING,
        image: NO_IMAGE,
        selected: NO_IMAGE,
        overlay: 0,
        indent: 0,
        has_selected: 0,
        _pad: 0,
    };

    /// The members of `from` that `mask` names, but the text.
    fn merge(&mut self, from: &ComboBoxExItemW, mask: u32) {
        let has = |bit: u32| mask & bit != 0;
        if has(CBEIF_IMAGE) {
            self.image = from.image;
        }
        if has(CBEIF_SELECTEDIMAGE) {
            self.selected = from.selected_image;
            self.has_selected = 1;
        }
        if has(CBEIF_OVERLAY) {
            self.overlay = from.overlay;
        }
        if has(CBEIF_INDENT) {
            self.indent = from.indent;
        }
        if has(CBEIF_LPARAM) {
            self.lparam = Slot::new(LParam::new(from.lparam));
        }
    }
}

/// The text of a program's COMBOBOXEXITEM, or its callback marker, copied.
fn text_in(from: &ComboBoxExItemW, ansi: bool) -> ItemText {
    ItemText::given(GuestPtr::new(nt_types::wide(from.text)), ansi)
}

/// The string the combo box gets for a text; an empty one for none.
fn string(s: GuestSlice<u16>) -> GuestPtr<u16> {
    static EMPTY: [u16; 1] = [0];
    if s.is_empty() { start_of(&EMPTY) } else { s.ptr() }
}

impl Ctl<ComboEx> {
    fn items(self) -> Items<Item> {
        Items::new(field!(self.block, ComboEx.items))
    }

    fn own(self) -> Items<Item> {
        Items::new(field!(self.block, ComboEx.own))
    }

    /// The place of item `i`, if it is there.
    fn item(self, i: Which) -> Option<GuestPtr<Item>> {
        match i {
            None => self.own().find(0),
            Some(i) => self.items().find(i),
        }
    }

    /// The combo box in the control, NULL before WM_CREATE.
    fn combo(self) -> Hwnd {
        get!(self, ComboEx.combo)
    }

    /// Its edit control, NULL for CBS_DROPDOWNLIST.
    fn edit(self) -> Hwnd {
        get!(self, ComboEx.edit)
    }

    /// A message to the combo box.
    fn tell_combo(self, id: u32, wp: WParam, lp: LParam) -> LResult {
        let combo = self.combo();
        if combo.is_null() { LResult::ZERO } else { combo.send(id, wp, lp) }
    }

    fn selected(self) -> Which {
        usize::try_from(self.tell_combo(CB_GETCURSEL, WParam::ZERO, LParam::ZERO).int()).ok()
    }

    fn info(self) -> ComboBoxInfo {
        let mut info = ComboBoxInfo { cb_size: size_of::<ComboBoxInfo>() as u32, ..ComboBoxInfo::default() };
        self.tell_combo(CB_GETCOMBOBOXINFO, WParam::ZERO, LParam::at(GuestPtr::of(&mut info)));
        info
    }

    /// The combo box's list.
    fn list(self) -> Hwnd {
        Hwnd::new(self.info().hwnd_list)
    }

    fn simple(self) -> bool {
        self.style() & CBS_KIND == CBS_SIMPLE
    }

    fn ex(self, bit: u32) -> bool {
        get!(self, ComboEx.ex) & bit != 0
    }

    // ------------------------------------------------------------ what an item says

    /// CBEN_GETDISPINFO for `want` of item `i` with the text buffer `buffer`:
    /// the parent's answer.
    fn ask_item(self, i: Which, want: u32, buffer: GuestPtr<u16>, ansi: bool) -> Alive<ComboBoxExItemW> {
        let data = self.item(i).map_or(LParam::ZERO, |at| field!(at, Item.lparam).get());
        let mut nm = NmComboBoxExW {
            item: ComboBoxExItemW {
                mask: want,
                item: nt_types::narrow(number(i) as u64),
                text: buffer.arg(),
                cch_text_max: if buffer.is_null() { 0 } else { CALLBACK_TEXT },
                lparam: data.raw(),
                ..ComboBoxExItemW::default()
            },
            ..NmComboBoxExW::default()
        };
        self.notify(&mut nm, if ansi { CBEN_GETDISPINFOA } else { CBEN_GETDISPINFOW })?;
        // The parent keeps nothing: the item keeps the answer (Learn).
        if nm.item.mask & CBEIF_DI_SETITEM != 0
            && let Some(at) = self.item(i)
        {
            let mut item = at.read();
            item.merge(&nm.item, want);
            at.write(item);
            if want & CBEIF_TEXT != 0 {
                self.set_text(i, ItemText::copy(GuestPtr::new(nt_types::wide(nm.item.text)), ansi))?;
            }
        }
        Ok(nm.item)
    }

    /// Item `i`'s text.
    fn text(self, i: Which) -> Alive<Text> {
        let own = self.item(i).map_or(ItemText::NONE, |at| field!(at, Item.text).get());
        if !own.is_callback() {
            return Ok(Text::stored(own));
        }
        self.ask_text(|buffer, ansi| {
            let answer = self.ask_item(i, CBEIF_TEXT, buffer, ansi)?;
            Ok(GuestPtr::new(nt_types::wide(answer.text)))
        })
    }

    /// Item `i`'s number `want` (an image or the indent), which is `stored`,
    /// or the parent's answer for a callback.
    fn resolved(self, i: Which, want: u32, stored: i32) -> Alive<i32> {
        if stored != CALLBACK {
            return Ok(stored);
        }
        let given = self.ask_item(i, want, GuestPtr::null(), self.ansi())?;
        Ok(match want {
            CBEIF_IMAGE => given.image,
            CBEIF_SELECTEDIMAGE => given.selected_image,
            CBEIF_OVERLAY => given.overlay,
            _ => given.indent,
        })
    }

    /// The image of item `i`, of a selected one when `chosen`.
    fn image(self, i: Which, chosen: bool) -> Alive<i32> {
        match self.item(i).map(GuestPtr::read) {
            None => Ok(NO_IMAGE),
            Some(it) if chosen && it.has_selected != 0 => self.resolved(i, CBEIF_SELECTEDIMAGE, it.selected),
            Some(it) => self.resolved(i, CBEIF_IMAGE, it.image),
        }
    }

    fn indent(self, i: Which) -> Alive<i32> {
        self.resolved(i, CBEIF_INDENT, self.item(i).map_or(0, |at| field!(at, Item.indent).get()))
    }

    // ------------------------------------------------------------ the items

    /// The selection moved without a word to the edit control.
    fn select_quietly(self, i: Which) {
        self.list().send(LB_SETCURSEL, WParam::number(number(i) as u64), LParam::ZERO);
    }

    /// `text` as item `i`'s, in place of the one there, which goes: here, in
    /// the combo box and, for the item it shows, in the edit control.
    fn set_text(self, i: Which, text: ItemText) -> Alive {
        let Some(at) = self.item(i) else {
            text.free();
            return Ok(());
        };
        field!(at, Item.text).swap(text).free();
        let now = self.selected();
        if let Some(i) = i {
            let place = WParam::number(i as u64);
            self.tell_combo(CB_DELETESTRING, place, LParam::ZERO);
            self.tell_combo(CB_INSERTSTRING, place, LParam::at(string(text.chars())));
            if now.is_some() {
                self.select_quietly(now);
            }
        }
        if i == now { self.show_text() } else { Ok(()) }
    }

    /// CBEN_INSERTITEM and CBEN_DELETEITEM of item `i` as it is.
    fn tell(self, code: i32, i: usize) -> Alive {
        let Some(it) = self.items().get(i) else { return Ok(()) };
        let text = it.text.get();
        let mut nm = NmComboBoxExW {
            item: ComboBoxExItemW {
                mask: CBEIF_TEXT | CBEIF_IMAGE | CBEIF_SELECTEDIMAGE | CBEIF_OVERLAY | CBEIF_INDENT | CBEIF_LPARAM,
                item: nt_types::narrow(i as u64),
                // Unicode whatever the parent's format is (inferred).
                text: text.ptr().arg(),
                cch_text_max: text.chars().len() as i32,
                image: it.image,
                selected_image: it.selected,
                overlay: it.overlay,
                indent: it.indent,
                lparam: it.lparam.get().raw(),
                ..ComboBoxExItemW::default()
            },
            ..NmComboBoxExW::default()
        };
        self.notify(&mut nm, code)?;
        Ok(())
    }

    /// CBEM_INSERTITEM: the item's index.
    fn insert(self, given: GuestPtr<ComboBoxExItemW>, ansi: bool) -> Option<usize> {
        if given.is_null() {
            return None;
        }
        let given = given.read();
        let items = self.items();
        let i = cx::insert_at(nt_types::wide_s(given.item) as i64, items.len())?;
        let text = if given.mask & CBEIF_TEXT != 0 { text_in(&given, ansi) } else { ItemText::NONE };
        let mut item = Item { text: Slot::new(text), ..Item::NEW };
        item.merge(&given, given.mask);
        let Some(at) = items.insert(i) else {
            text.free();
            return None;
        };
        at.write(item);
        let made = self.tell_combo(CB_INSERTSTRING, WParam::number(i as u64), LParam::at(string(text.chars())));
        if made.int() != i as i32 {
            items.remove(i);
            text.free();
            return None;
        }
        // It was inserted, whatever becomes of the control as its parent is
        // told.
        let _ = self.tell(CBEN_INSERTITEM, i);
        Some(i)
    }

    /// CBEM_SETITEM. Item -1 is what the edit control shows (Learn): no item
    /// of the list is selected then.
    fn change(self, given: GuestPtr<ComboBoxExItemW>, ansi: bool) -> Alive<bool> {
        if given.is_null() {
            return Ok(false);
        }
        let given = given.read();
        let Some(i) = which(nt_types::wide_s(given.item) as i64) else { return Ok(false) };
        if i.is_none() {
            if self.own().is_empty() {
                let Some(at) = self.own().insert(0) else { return Ok(false) };
                at.write(Item::NEW);
            }
            self.select_quietly(None);
        }
        let Some(at) = self.item(i) else { return Ok(false) };
        let mut item = at.read();
        item.merge(&given, given.mask);
        at.write(item);
        if given.mask & CBEIF_TEXT != 0 {
            self.set_text(i, text_in(&given, ansi))?;
        }
        self.redraw_face();
        self.list().redraw();
        Ok(true)
    }

    /// The edit control's text; none without memory.
    fn edit_text(self) -> Text {
        let n = self.edit().ask(WM_GETTEXTLENGTH).wide();
        let Some(text) = HeapBlock::new_zeroed(2 * n + 2) else { return Text::stored(ItemText::NONE) };
        self.edit().send(WM_GETTEXT, WParam::number(n + 1), LParam::at(GuestPtr::<u16>::new(text.addr())));
        Text::kept(text)
    }

    /// CBEM_GETITEM. Item -1 is what the edit control shows: its text, and
    /// the rest of the item selected. A callback is answered by the parent
    /// (run 51756426351, `an image the parent gives 1`; the other members like
    /// the image are inferred, D1234).
    fn read(self, p: GuestPtr<ComboBoxExItemW>, ansi: bool) -> Alive<bool> {
        if p.is_null() {
            return Ok(false);
        }
        let mask = field!(p, ComboBoxExItemW.mask).read();
        let asks = |bit: u32| mask & bit != 0;
        let Some(asked) = which(nt_types::wide_s(field!(p, ComboBoxExItemW.item).read()) as i64) else {
            return Ok(false);
        };
        let i = asked.or_else(|| self.selected());
        let found = self.item(i).map(GuestPtr::read);
        if found.is_none() && asked.is_some() {
            return Ok(false);
        }
        if asks(CBEIF_TEXT) {
            let at = GuestPtr::new(nt_types::wide(field!(p, ComboBoxExItemW.text).read()));
            let to = Buffer { at, max: field!(p, ComboBoxExItemW.cch_text_max).read(), ansi };
            let edited = asked.is_none() && !self.edit().is_null();
            to.put(if edited { self.edit_text() } else { self.text(i)? }.chars());
        }
        let it = found.unwrap_or(Item::NEW);
        if asks(CBEIF_IMAGE) {
            field!(p, ComboBoxExItemW.image).write(self.resolved(i, CBEIF_IMAGE, it.image)?);
        }
        if asks(CBEIF_SELECTEDIMAGE) {
            field!(p, ComboBoxExItemW.selected_image).write(self.resolved(i, CBEIF_SELECTEDIMAGE, it.selected)?);
        }
        if asks(CBEIF_OVERLAY) {
            field!(p, ComboBoxExItemW.overlay).write(self.resolved(i, CBEIF_OVERLAY, it.overlay)?);
        }
        if asks(CBEIF_INDENT) {
            field!(p, ComboBoxExItemW.indent).write(self.resolved(i, CBEIF_INDENT, it.indent)?);
        }
        if asks(CBEIF_LPARAM) {
            field!(p, ComboBoxExItemW.lparam).write(it.lparam.get().raw());
        }
        Ok(true)
    }

    /// Item `i` gone after CBEN_DELETEITEM.
    fn forget(self, i: usize) -> Alive {
        self.tell(CBEN_DELETEITEM, i)?;
        if let Some(it) = self.items().get(i) {
            it.text.get().free();
            self.items().remove(i);
        }
        Ok(())
    }

    fn forget_all(self) -> Alive {
        while let Some(last) = self.items().len().checked_sub(1) {
            self.forget(last)?;
        }
        Ok(())
    }

    /// CBEM_SETITEM's item -1 gone.
    fn forget_own(self) {
        if let Some(it) = self.own().get(0) {
            self.own().clear();
            it.text.get().free();
        }
    }

    /// CB_FINDSTRINGEXACT, by CBES_EX_CASESENSITIVE.
    fn find(self, start: i64, text: GuestSlice<u16>) -> Alive<Option<usize>> {
        if text.is_null() {
            return Ok(None);
        }
        for i in cx::search(start, self.items().len()) {
            let own = self.text(Some(i))?;
            let same = if self.ex(cx::CBES_EX_CASESENSITIVE) {
                own.chars().iter().eq(text.iter())
            } else {
                im::lstrcmpiW(string(own.chars()), text.ptr()) == 0
            };
            if same {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// The edit control says what the item selected does: the combo box says
    /// it itself except for a text the parent gives and for item -1.
    fn show_text(self) -> Alive {
        let i = self.selected();
        if self.edit().is_null() {
            return Ok(());
        }
        let own = self.item(i).map_or(ItemText::NONE, |at| field!(at, Item.text).get());
        if own.is_callback() || i.is_none() || self.edit_differs(own) {
            let text = self.text(i)?;
            self.tell_combo(WM_SETTEXT, WParam::ZERO, LParam::at(string(text.chars())));
            // Nothing selected, the caret at the end.
            self.edit().send(EM_SETSEL, WParam::ZERO, LParam::number(u64::MAX));
            self.alive()?;
        }
        Ok(())
    }

    fn edit_differs(self, own: ItemText) -> bool {
        let text = self.edit_text();
        text.is_none() || text.chars().iter().ne(own.chars().iter())
    }

    // ------------------------------------------------------------ editing

    /// CBEN_BEGINEDIT: the list drops, or the edit control is used (Learn).
    fn begin_edit(self) -> Alive {
        if !field!(self.block, ComboEx.editing).swap(true) {
            self.notify_code(CBEN_BEGINEDIT)?;
        }
        Ok(())
    }

    /// CBEN_ENDEDIT for `why`, which the parent may refuse. It says the text
    /// and the item it is; -1 for a text no item has.
    fn end_edit(self, why: Why) -> Alive {
        let chosen = self.selected();
        let (i, changed) = if why == Why::DropDown {
            (chosen, chosen != get!(self, ComboEx.before))
        } else {
            let typed = self.edit_text();
            (self.find(-1, typed.chars())?, get!(self, ComboEx.changed))
        };
        set!(self, ComboEx.editing, false);
        set!(self, ComboEx.changed, false);
        let text = if why == Why::DropDown { self.text(i)? } else { self.edit_text() };
        let refused = self.tell_end(why, i, changed, text.chars())?;
        match why {
            // The selection before comes back (inferred for a refusal of the
            // others).
            Why::DropDown if refused => {
                let before = number(get!(self, ComboEx.before));
                self.tell_combo(CB_SETCURSEL, WParam::number(before as u64), LParam::ZERO);
                self.show_text()?;
            }
            // ESC leaves the text (run 51756426351, D1234).
            Why::DropDown | Why::Escape => {}
            _ if refused => {
                if chosen.is_some() {
                    self.show_text()?;
                }
            }
            // What was typed is an item, or none.
            _ if i != chosen => self.select_quietly(i),
            _ => {}
        }
        self.redraw_face();
        Ok(())
    }

    /// CBEN_ENDEDIT; true when the parent refuses it.
    fn tell_end(self, why: Why, i: Which, changed: bool, text: GuestSlice<u16>) -> Alive<bool> {
        let (changed, selection, why) = (u32::from(changed), number(i) as i32, why as u32);
        let answer = if self.ansi() {
            let mut nm = NmCbeEndEditA { changed, selection, why, ..NmCbeEndEditA::default() };
            edit_buffer(field!(GuestPtr::of(&mut nm), NmCbeEndEditA.text), true).put(text);
            self.notify(&mut nm, CBEN_ENDEDITA)?
        } else {
            let mut nm = NmCbeEndEditW { changed, selection, why, ..NmCbeEndEditW::default() };
            edit_buffer(field!(GuestPtr::of(&mut nm), NmCbeEndEditW.text), false).put(text);
            self.notify(&mut nm, CBEN_ENDEDITW)?
        };
        Ok(!answer.is_zero())
    }

    /// CBEN_DRAGBEGIN: the edit control's image is dragged (Learn).
    fn drag(self) -> Alive {
        let text = self.edit_text();
        // Item -1 is the edit control's (inferred).
        if self.ansi() {
            let mut nm = NmCbeDragBeginA { item: -1, ..NmCbeDragBeginA::default() };
            edit_buffer(field!(GuestPtr::of(&mut nm), NmCbeDragBeginA.text), true).put(text.chars());
            self.notify(&mut nm, CBEN_DRAGBEGINA)?;
        } else {
            let mut nm = NmCbeDragBeginW { item: -1, ..NmCbeDragBeginW::default() };
            edit_buffer(field!(GuestPtr::of(&mut nm), NmCbeDragBeginW.text), false).put(text.chars());
            self.notify(&mut nm, CBEN_DRAGBEGINW)?;
        }
        Ok(())
    }

    /// A notification of the combo box: the control's own work, then the
    /// parent's message with the control's window (Learn).
    fn told(self, code: u16) -> Alive<LResult> {
        let edits = !self.edit().is_null();
        match code {
            CBN_SETFOCUS if edits => self.begin_edit()?,
            CBN_DROPDOWN => {
                set!(self, ComboEx.dropped, true);
                set!(self, ComboEx.before, self.selected());
                self.begin_edit()?;
            }
            CBN_EDITCHANGE => {
                self.begin_edit()?;
                set!(self, ComboEx.changed, true);
            }
            CBN_SELENDOK if get!(self, ComboEx.dropped) => {
                set!(self, ComboEx.dropped, false);
                // CBS_DROPDOWNLIST tells no CBEN_ENDEDIT (run 51756426351,
                // D1234).
                if edits {
                    self.end_edit(Why::DropDown)?;
                } else {
                    set!(self, ComboEx.editing, false);
                }
            }
            CBN_SELENDCANCEL => {
                set!(self, ComboEx.dropped, false);
                if !edits {
                    set!(self, ComboEx.editing, false);
                }
            }
            CBN_KILLFOCUS if edits && get!(self, ComboEx.editing) => self.end_edit(Why::KillFocus)?,
            CBN_SELCHANGE => {
                self.show_text()?;
                self.redraw_face();
            }
            _ => {}
        }
        self.command(code)
    }

    // ------------------------------------------------------------ the layout

    /// The rows as high as the font and the images need (inferred), and the
    /// windows as high as the combo box's face.
    fn measure(self) -> Alive {
        if self.simple() || self.combo().is_null() {
            return Ok(());
        }
        let row = self.font_height(self.font()).max(get!(self, ComboEx.images).image_size().1);
        let row = LParam::number((row as u16).into());
        self.tell_combo(CB_SETITEMHEIGHT, WParam::ZERO, row);
        self.tell_combo(CB_SETITEMHEIGHT, WParam::number(u64::MAX), row);
        self.alive()?;
        self.fit()
    }

    /// The combo box's height: its face's, two rows of edge around rcItem.
    fn face(self) -> i32 {
        self.info().rc_item.bottom + 2
    }

    /// The height of the control around a face, and of its own frame.
    fn face_window(self) -> i32 {
        self.face() + self.bounds().height() - self.client().height()
    }

    fn fit(self) -> Alive {
        // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
        let resize = |w: Hwnd, cx, cy| w.place(Hwnd::NULL, Rect { l: 0, t: 0, r: cx, b: cy }, 0x2 | 0x4 | 0x10);
        let c = self.client();
        if self.simple() {
            resize(self.combo(), c.width(), c.height());
            return self.alive();
        }
        resize(self.combo(), c.width(), self.face());
        self.alive()?;
        if !self.ex(cx::CBES_EX_NOSIZELIMIT) {
            let r = self.bounds();
            let high = self.face() + r.height() - c.height();
            if r.height() != high {
                resize(self.window, r.width(), high);
            }
        }
        self.alive()
    }

    /// Where the edit control's item goes in the combo box's face.
    fn face_parts(self) -> (Rect, cx::Parts) {
        let row = from_abi(self.info().rc_item);
        (row, cx::parts(row, 0, get!(self, ComboEx.images).image_size(), get!(self, ComboEx.ex)))
    }

    /// The edit control right of its item's image.
    fn place_edit(self) {
        if !self.edit().is_null() && !self.simple() {
            // SWP_NOZORDER | SWP_NOACTIVATE.
            self.edit().place(Hwnd::NULL, self.face_parts().1.text, 0x4 | 0x10);
        }
    }

    fn redraw_face(self) {
        if !self.combo().is_null() && !self.simple() {
            self.combo().redraw_rect(from_abi(self.info().rc_item));
        }
    }

    /// The image left of the edit control, which the combo box leaves out.
    fn paint_image(self) -> Alive {
        if self.edit().is_null() || self.simple() {
            return Ok(());
        }
        let (row, parts) = self.face_parts();
        let dc = self.combo().dc();
        dc.fill(Rect { r: parts.text.l, ..row }, COLOR_WINDOW);
        if let Some((x, y)) = parts.image {
            let image = self.image(self.selected(), true)?;
            get!(self, ComboEx.images).draw(image, *dc, x, y);
        }
        Ok(())
    }

    /// WM_DRAWITEM: an item of the list, or CBS_DROPDOWNLIST's face.
    fn draw(self, d: DrawItemStruct) -> Alive {
        let (dc, row) = (HDc::from_wide(nt_types::wide(d.hdc)), from_abi(d.rc_item));
        let is = |state: u32| d.item_state & state != 0;
        let in_face = is(ODS_COMBOBOXEDIT);
        let lit = is(ODS_SELECTED);
        dc.fill(row, if lit { COLOR_HIGHLIGHT } else { COLOR_WINDOW });
        let i = usize::try_from(d.item_id as i32).ok();
        if i.is_none() && !in_face {
            return Ok(());
        }
        // The face has no indent, and the image of a selected item (inferred).
        let indent = if in_face { 0 } else { self.indent(i)? };
        let images = get!(self, ComboEx.images);
        let parts = cx::parts(row, indent, images.image_size(), get!(self, ComboEx.ex));
        if let Some((x, y)) = parts.image {
            images.draw(self.image(i, lit || in_face)?, dc, x, y);
        }
        let text = self.text(i)?;
        let color = if is(ODS_DISABLED) || self.has(WS_DISABLED) {
            COLOR_GRAYTEXT
        } else if lit {
            COLOR_HIGHLIGHTTEXT
        } else {
            COLOR_WINDOWTEXT
        };
        let dots = if self.ex(cx::CBES_EX_TEXTENDELLIPSIS) { DT_END_ELLIPSIS } else { 0 };
        let format = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | dots;
        dc.text(parts.text, text.chars(), format, sys_color(color));
        if is(ODS_FOCUS) {
            dc.focus_rect(row);
        }
        Ok(())
    }

    // ------------------------------------------------------------ the windows inside

    /// Messages of `inside`, the combo box or its edit control, go to `f`
    /// first, with the control's window.
    fn hook(self, inside: Hwnd, f: SubclassFn) {
        SetWindowSubclass(inside, SubclassProc::ours(f), self.window.raw(), self.window.raw());
    }

    /// What the combo box does not do itself with one of its messages: true
    /// when it is not to have it.
    fn combo_told(self, m: Message) -> Alive<bool> {
        let at = m.lp.point();
        match m.id {
            WM_LBUTTONDOWN if !self.edit().is_null() => {
                // On the image, a drag may begin.
                let (row, parts) = self.face_parts();
                if parts.image.is_some() && controls::tabs::contains(Rect { r: parts.text.l, ..row }, at.0, at.1) {
                    set!(self, ComboEx.press, at);
                    set!(self, ComboEx.pressing, true);
                    self.combo().capture();
                }
            }
            WM_MOUSEMOVE if get!(self, ComboEx.pressing) => {
                if dragged(get!(self, ComboEx.press), at) {
                    im::ReleaseCapture();
                    self.alive()?;
                    self.drag()?;
                }
                return Ok(true);
            }
            WM_LBUTTONUP if get!(self, ComboEx.pressing) => {
                im::ReleaseCapture();
            }
            WM_CAPTURECHANGED => set!(self, ComboEx.pressing, false),
            _ => {}
        }
        Ok(false)
    }

    /// CBEM_SETEXTENDEDSTYLE: the styles before.
    fn set_ex(self, mask: u32, style: u32) -> Alive<u32> {
        let old = get!(self, ComboEx.ex);
        let new = cx::restyled(old, mask, style);
        set!(self, ComboEx.ex, new);
        if !self.edit().is_null() && (old ^ new) & cx::CBES_EX_PATHWORDBREAKPROC != 0 {
            let f = word_break as extern "system" fn(GuestPtr<u16>, i32, i32, i32) -> i32;
            let f = if self.ex(cx::CBES_EX_PATHWORDBREAKPROC) { f as usize as u64 } else { 0 };
            self.edit().send(EM_SETWORDBREAKPROC, WParam::ZERO, LParam::number(f));
        }
        self.place_edit();
        self.fit()?;
        self.combo().redraw();
        Ok(old)
    }

    /// WM_CREATE: the combo box, as wide and, dropped, as high as the control
    /// was asked to be; false without one.
    fn made(self, cs: GuestPtr<CreateStructW>) -> Alive<bool> {
        let c = self.client();
        let drawn = if self.simple() { 0 } else { CBS_OWNERDRAWFIXED };
        let style = COMBO_STYLE | drawn | self.style() & (CBS_KIND | WS_DISABLED);
        let id = HMenu::child(self.id() as i32);
        let inst = HModule::from_wide(nt_types::wide(field!(cs, CreateStructW.instance).read()));
        let (class, none) = (start_of(&COMBOBOX), GuestPtr::null());
        let (cx, cy) = (c.width(), c.height());
        let combo = im::CreateWindowExW(0, class, GuestPtr::null(), style, 0, 0, cx, cy, self.window, id, inst, none);
        self.alive()?;
        if combo.is_null() {
            return Ok(false);
        }
        set!(self, ComboEx.combo, combo);
        let edit = Hwnd::new(self.info().hwnd_item);
        set!(self, ComboEx.edit, edit);
        self.hook(combo, combo_proc);
        if !edit.is_null() {
            self.hook(edit, edit_proc);
        }
        combo.send(WM_SETFONT, WParam::number(self.font().wide()), LParam::ZERO);
        self.measure()?;
        self.fit()?;
        Ok(true)
    }

    /// WM_WINDOWPOSCHANGING: the height is the combo box's face, or less under
    /// CBES_EX_NOSIZELIMIT (Learn).
    fn limit(self, p: GuestPtr<WindowPos>) {
        // SWP_NOSIZE.
        if self.combo().is_null() || self.simple() || field!(p, WindowPos.flags).read() & 1 != 0 {
            return;
        }
        let high = self.face_window();
        let cy = field!(p, WindowPos.cy);
        if !self.ex(cx::CBES_EX_NOSIZELIMIT) || cy.read() > high {
            cy.write(high);
        }
    }
}

/// The text of a CBEN_ENDEDIT or CBEN_DRAGBEGIN, in the notification.
fn edit_buffer<T>(text: GuestPtr<T>, ansi: bool) -> Buffer {
    Buffer { at: text.cast(), max: CBE_MAX_STR_LEN as i32, ansi }
}

/// The combo box: its image, and the edit control beside it.
extern "system" fn combo_proc(window: Hwnd, id: u32, wp: WParam, lp: LParam, _: Ptr, owner: Ptr) -> LResult {
    let owner = || Ctl::<ComboEx>::of(Hwnd::new(owner));
    if let Some(c) = owner()
        && let Ok(true) = c.combo_told(Message { id, wp, lp })
    {
        return LResult::ZERO;
    }
    let answer = DefSubclassProc(window, id, wp, lp);
    match (id, owner()) {
        (WM_SIZE | WM_SETFONT | CB_SETITEMHEIGHT, Some(c)) => c.place_edit(),
        (WM_PAINT, Some(c)) => {
            // A control that ends while its parent says the image has none.
            let _ = c.paint_image();
        }
        _ => {}
    }
    answer
}

/// The edit control: RETURN and ESC end the editing (Learn, CBENF_*).
extern "system" fn edit_proc(window: Hwnd, id: u32, wp: WParam, lp: LParam, _: Ptr, owner: Ptr) -> LResult {
    const RETURN: u16 = VK_RETURN as u16;
    if id == WM_KEYDOWN
        && let Some(c) = Ctl::<ComboEx>::of(Hwnd::new(owner))
        && !get!(c, ComboEx.dropped)
        && let Some(why) = match wp.low() {
            RETURN => Some(Why::Return),
            VK_ESCAPE => Some(Why::Escape),
            _ => None,
        }
    {
        // The key is the control's even if it ended meanwhile.
        let _ = c.end_edit(why);
        return LResult::ZERO;
    }
    // A single-line edit control beeps at the two.
    if id == WM_CHAR && matches!(wp.low(), RETURN | VK_ESCAPE) {
        return LResult::ZERO;
    }
    DefSubclassProc(window, id, wp, lp)
}

/// CBES_EX_PATHWORDBREAKPROC's EditWordBreakProc.
extern "system" fn word_break(text: GuestPtr<u16>, at: i32, len: i32, code: i32) -> i32 {
    let units = GuestSlice::new(text, len.max(0) as usize);
    cx::path_break(|i| units.get(i), units.len(), at.max(0) as usize, code) as i32
}

/// CB_ERR.
fn error() -> LResult {
    LResult::signed(-1)
}

/// An index answered, CB_ERR for none.
fn index(i: Option<usize>) -> LResult {
    i.map_or(error(), |i| LResult::number(i as u64))
}

impl Control for ComboEx {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0;

    fn prepare(window: Hwnd) {
        window.set_style(window.style() & !NOT_OWN);
    }

    fn message(c: Ctl<ComboEx>, m: Message) -> Alive<LResult> {
        let Message { wp, lp, .. } = m;
        // The item of the list that wParam names.
        let i = usize::try_from(wp.int()).ok();
        let item = i.and_then(|i| c.items().find(i));
        Ok(match m.id {
            WM_CREATE => {
                if c.made(lp.ptr()).unwrap_or(false) {
                    LResult::ZERO
                } else {
                    LResult::signed(-1)
                }
            }
            WM_DESTROY => {
                c.forget_all()?;
                LResult::ZERO
            }
            WM_NCDESTROY => {
                c.forget_own();
                c.items().clear();
                c.default(m)
            }
            WM_WINDOWPOSCHANGING => {
                c.limit(lp.ptr());
                c.default_proc(m)
            }
            WM_SIZE => {
                if !c.combo().is_null() {
                    c.fit()?;
                }
                LResult::ZERO
            }
            WM_ERASEBKGND => {
                HDc::from_wide(wp.wide()).fill(c.client(), COLOR_WINDOW);
                LResult::TRUE
            }
            WM_SETFOCUS => {
                c.combo().focus();
                LResult::ZERO
            }
            WM_ENABLE => {
                c.combo().enable(wp.is_true());
                LResult::ZERO
            }
            WM_SETFONT => {
                c.set_font(HFont::from_wide(wp.wide()));
                c.tell_combo(m.id, WParam::number(c.font().wide()), lp);
                c.measure()?;
                LResult::ZERO
            }
            // A text the parent gives is not in the combo box.
            WM_GETTEXT if c.edit().is_null() => {
                let to = Buffer { at: lp.ptr(), max: wp.wide().min(i32::MAX as u64) as i32, ansi: false };
                LResult::number(to.put(c.text(c.selected())?.chars()) as u64)
            }
            WM_GETTEXTLENGTH if c.edit().is_null() => LResult::number(c.text(c.selected())?.len() as u64),
            WM_SETTEXT | WM_GETTEXT | WM_GETTEXTLENGTH | WM_GETDLGCODE | WM_SETREDRAW => c.tell_combo(m.id, wp, lp),
            WM_COMMAND if !lp.is_zero() && lp == LParam::window(c.combo()) => return c.told(wp.high()),
            WM_MEASUREITEM => {
                let row = c.font_height(c.font()) as u32;
                field!(lp.ptr::<MeasureItemStruct>(), MeasureItemStruct.item_height).write(row);
                LResult::TRUE
            }
            WM_DRAWITEM => {
                // It is answered even if the control ended meanwhile.
                let _ = c.draw(lp.ptr().read());
                LResult::TRUE
            }
            WM_CTLCOLORMSGBOX..=WM_CTLCOLORSTATIC => return c.forward(m),
            CBEM_INSERTITEMA | CBEM_INSERTITEMW => index(c.insert(lp.ptr(), m.id == CBEM_INSERTITEMA)),
            CBEM_SETITEMA | CBEM_SETITEMW => c.change(lp.ptr(), m.id == CBEM_SETITEMA)?.into(),
            CBEM_GETITEMA | CBEM_GETITEMW => c.read(lp.ptr(), m.id == CBEM_GETITEMA)?.into(),
            CBEM_SETIMAGELIST => {
                let old = field!(c.block, ComboEx.images).swap(HImageList::from_wide(lp.wide()));
                c.measure()?;
                c.combo().redraw();
                LResult::number(old.wide())
            }
            CBEM_GETIMAGELIST => LResult::number(get!(c, ComboEx.images).wide()),
            CBEM_GETCOMBOCONTROL => LResult::window(c.combo()),
            CBEM_GETEDITCONTROL => LResult::window(c.edit()),
            // CBEM_SETEXSTYLE is the older name of the same (commctrl.h).
            CBEM_SETEXSTYLE | CBEM_SETEXTENDEDSTYLE => LResult::from(c.set_ex(wp.uint(), lp.uint())?),
            CBEM_GETEXTENDEDSTYLE => LResult::from(get!(c, ComboEx.ex)),
            CBEM_HASEDITCHANGED => get!(c, ComboEx.changed).into(),
            // CBEM_DELETEITEM is CB_DELETESTRING.
            CB_DELETESTRING => {
                let Some(i) = i.filter(|_| item.is_some()) else { return Ok(error()) };
                c.forget(i)?;
                c.tell_combo(m.id, WParam::number(i as u64), LParam::ZERO)
            }
            CB_RESETCONTENT => {
                c.forget_all()?;
                c.tell_combo(m.id, WParam::ZERO, LParam::ZERO)
            }
            CB_SETCURSEL => {
                c.forget_own();
                let answer = c.tell_combo(m.id, wp, LParam::ZERO);
                c.show_text()?;
                c.redraw_face();
                answer
            }
            CB_GETITEMDATA | CB_SETITEMDATA => {
                let Some(at) = item else { return Ok(error()) };
                let data = field!(at, Item.lparam);
                if m.id == CB_GETITEMDATA {
                    return Ok(LResult::number(data.get().wide()));
                }
                data.set(lp);
                LResult::ZERO
            }
            CB_GETLBTEXT | CB_GETLBTEXTLEN => {
                if item.is_none() {
                    return Ok(error());
                }
                let text = c.text(i)?;
                let to = Buffer { at: lp.ptr(), max: i32::MAX, ansi: false };
                LResult::number(if m.id == CB_GETLBTEXT { to.put(text.chars()) } else { text.len() } as u64)
            }
            CB_FINDSTRINGEXACT if lp.is_zero() => error(),
            CB_FINDSTRINGEXACT => index(c.find(wp.int().into(), wide_str(lp.ptr()))?),
            // Not among the messages the control forwards (Learn): CB_ADDSTRING
            // adds nothing and is 0 (run 51756426351; the others inferred, D1234).
            CB_ADDSTRING | CB_INSERTSTRING | CB_DIR => LResult::ZERO,
            CB_SETITEMHEIGHT => {
                let answer = c.tell_combo(m.id, wp, lp);
                c.alive()?;
                c.fit()?;
                answer
            }
            CB_FIRST..=CB_GETCOMBOBOXINFO => c.tell_combo(m.id, wp, lp),
            _ => c.default(m),
        })
    }
}
