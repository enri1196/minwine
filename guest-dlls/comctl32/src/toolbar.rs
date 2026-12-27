//! `ToolbarWindow32` (D440): buttons with images, labels, states and
//! styles, separators, drop-down buttons, check groups, image lists,
//! TB_ADDBITMAP and TB_ADDSTRING, the size messages, hot tracking, custom
//! draw, tooltips and the classic (flat or raised) look.

use controls::tabs::contains;
use controls::theme::Rect;
use controls::toolbar::{self as tb, Metrics};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{GuestPtr, start_of, start_of_mut, wide_str};
use nt_types::Ptr;
use nt_types::abi::{
    self, CreateStructW, NmHdr, NmTbCustomDraw, NmTbDispInfoW, NmTbGetInfoTipW, NmTbHotItem, NmToolTipsCreated,
    NmToolbarW, NmTtDispInfoW, Point, Size, TbAddBitmap, TbButton, TbButtonInfoW, TbInsertMark, TbMetrics,
};

use crate::ctl::*;
use crate::imagelist as il;
use crate::imports as im;

/// "ToolbarWindow32".
pub(crate) const CLASS: &[u16] = &[84, 111, 111, 108, 98, 97, 114, 87, 105, 110, 100, 111, 119, 51, 50, 0];

const TB_ENABLEBUTTON: u32 = 0x401;
const TB_CHECKBUTTON: u32 = 0x402;
const TB_PRESSBUTTON: u32 = 0x403;
const TB_HIDEBUTTON: u32 = 0x404;
const TB_INDETERMINATE: u32 = 0x405;
const TB_MARKBUTTON: u32 = 0x406;
const TB_ISBUTTONENABLED: u32 = 0x409;
const TB_ISBUTTONCHECKED: u32 = 0x40A;
const TB_ISBUTTONPRESSED: u32 = 0x40B;
const TB_ISBUTTONHIDDEN: u32 = 0x40C;
const TB_ISBUTTONINDETERMINATE: u32 = 0x40D;
const TB_ISBUTTONHIGHLIGHTED: u32 = 0x40E;
const TB_SETSTATE: u32 = 0x411;
const TB_GETSTATE: u32 = 0x412;
const TB_ADDBITMAP: u32 = 0x413;
const TB_ADDBUTTONSA: u32 = 0x414;
const TB_INSERTBUTTONA: u32 = 0x415;
const TB_DELETEBUTTON: u32 = 0x416;
const TB_GETBUTTON: u32 = 0x417;
const TB_BUTTONCOUNT: u32 = 0x418;
const TB_COMMANDTOINDEX: u32 = 0x419;
const TB_SAVERESTOREA: u32 = 0x41A;
const TB_CUSTOMIZE: u32 = 0x41B;
const TB_ADDSTRINGA: u32 = 0x41C;
const TB_GETITEMRECT: u32 = 0x41D;
const TB_BUTTONSTRUCTSIZE: u32 = 0x41E;
const TB_SETBUTTONSIZE: u32 = 0x41F;
const TB_SETBITMAPSIZE: u32 = 0x420;
const TB_AUTOSIZE: u32 = 0x421;
const TB_GETTOOLTIPS: u32 = 0x423;
const TB_SETTOOLTIPS: u32 = 0x424;
const TB_SETPARENT: u32 = 0x425;
const TB_SETROWS: u32 = 0x427;
const TB_GETROWS: u32 = 0x428;
const TB_SETCMDID: u32 = 0x42A;
const TB_CHANGEBITMAP: u32 = 0x42B;
const TB_GETBITMAP: u32 = 0x42C;
const TB_GETBUTTONTEXTA: u32 = 0x42D;
const TB_REPLACEBITMAP: u32 = 0x42E;
const TB_SETINDENT: u32 = 0x42F;
const TB_SETIMAGELIST: u32 = 0x430;
const TB_GETIMAGELIST: u32 = 0x431;
const TB_LOADIMAGES: u32 = 0x432;
const TB_GETRECT: u32 = 0x433;
const TB_SETHOTIMAGELIST: u32 = 0x434;
const TB_GETHOTIMAGELIST: u32 = 0x435;
const TB_SETDISABLEDIMAGELIST: u32 = 0x436;
const TB_GETDISABLEDIMAGELIST: u32 = 0x437;
const TB_SETSTYLE: u32 = 0x438;
const TB_GETSTYLE: u32 = 0x439;
const TB_GETBUTTONSIZE: u32 = 0x43A;
const TB_SETBUTTONWIDTH: u32 = 0x43B;
const TB_SETMAXTEXTROWS: u32 = 0x43C;
const TB_GETTEXTROWS: u32 = 0x43D;
const TB_GETOBJECT: u32 = 0x43E;
const TB_GETBUTTONINFOW: u32 = 0x43F;
const TB_SETBUTTONINFOW: u32 = 0x440;
const TB_GETBUTTONINFOA: u32 = 0x441;
const TB_SETBUTTONINFOA: u32 = 0x442;
const TB_INSERTBUTTONW: u32 = 0x443;
const TB_ADDBUTTONSW: u32 = 0x444;
const TB_HITTEST: u32 = 0x445;
const TB_SETDRAWTEXTFLAGS: u32 = 0x446;
const TB_GETHOTITEM: u32 = 0x447;
const TB_SETHOTITEM: u32 = 0x448;
const TB_SETANCHORHIGHLIGHT: u32 = 0x449;
const TB_GETANCHORHIGHLIGHT: u32 = 0x44A;
const TB_GETBUTTONTEXTW: u32 = 0x44B;
const TB_SAVERESTOREW: u32 = 0x44C;
const TB_ADDSTRINGW: u32 = 0x44D;
const TB_MAPACCELERATORA: u32 = 0x44E;
const TB_GETINSERTMARK: u32 = 0x44F;
const TB_SETINSERTMARK: u32 = 0x450;
const TB_INSERTMARKHITTEST: u32 = 0x451;
const TB_MOVEBUTTON: u32 = 0x452;
const TB_GETMAXSIZE: u32 = 0x453;
const TB_SETEXTENDEDSTYLE: u32 = 0x454;
const TB_GETEXTENDEDSTYLE: u32 = 0x455;
const TB_GETPADDING: u32 = 0x456;
const TB_SETPADDING: u32 = 0x457;
const TB_SETINSERTMARKCOLOR: u32 = 0x458;
const TB_GETINSERTMARKCOLOR: u32 = 0x459;
const TB_MAPACCELERATORW: u32 = 0x45A;
const TB_GETSTRINGW: u32 = 0x45B;
const TB_GETSTRINGA: u32 = 0x45C;
const TB_SETBOUNDINGSIZE: u32 = 0x45D;
const TB_SETHOTITEM2: u32 = 0x45E;
const TB_SETLISTGAP: u32 = 0x460;
const TB_GETIMAGELISTCOUNT: u32 = 0x462;
const TB_GETIDEALSIZE: u32 = 0x463;
const TB_GETMETRICS: u32 = 0x465;
const TB_SETMETRICS: u32 = 0x466;
const TB_GETITEMDROPDOWNRECT: u32 = 0x467;
const TB_SETPRESSEDIMAGELIST: u32 = 0x468;
const TB_GETPRESSEDIMAGELIST: u32 = 0x469;

const TBN_DROPDOWN: i32 = -710;
const TBN_HOTITEMCHANGE: i32 = -713;
const TBN_GETDISPINFOW: i32 = -717;
const TBN_GETINFOTIPW: i32 = -719;
const TTN_GETDISPINFOA: i32 = -520;
const TTN_GETDISPINFOW: i32 = -530;

const TBIF_IMAGE: u32 = 0x1;
const TBIF_TEXT: u32 = 0x2;
const TBIF_STATE: u32 = 0x4;
const TBIF_STYLE: u32 = 0x8;
const TBIF_LPARAM: u32 = 0x10;
const TBIF_COMMAND: u32 = 0x20;
const TBIF_SIZE: u32 = 0x40;
const TBIF_BYINDEX: u32 = 0x8000_0000;

const TBCDRF_NOEDGES: u32 = 0x1_0000;
const TBCDRF_HILITEHOTTRACK: u32 = 0x2_0000;
const TBCDRF_NOOFFSET: u32 = 0x4_0000;
const TBCDRF_NOETCHEDEFFECT: u32 = 0x10_0000;
const TBCDRF_NOBACKGROUND: u32 = 0x40_0000;
const TBCDRF_USECDCOLORS: u32 = 0x80_0000;

const I_IMAGECALLBACK: i32 = -1;
const HINST_COMMCTRL: Ptr = Ptr::MAX;

/// NMTBDISPINFO's TBNF_IMAGE and TBNF_DI_SETITEM.
const TBNF_IMAGE: u32 = 0x1;
const TBNF_DI_SETITEM: u32 = 0x1000_0000;

/// COLOR_3DLIGHT, a checked button's face.
const COLOR_3DLIGHT: i32 = 22;

/// The hot item changes for the mouse, or to none (HICF_*).
const HICF_MOUSE: u32 = 0x1;
const HICF_LEAVING: u32 = 0x20;

nt_types::abi_struct! {
    #[layout(size = 320, no_padding)]
    /// The toolbar's block: [`ControlCommon`], then the toolbar's own fields in
    /// 8-byte slots. A program can reach it through the window's extra bytes,
    /// so its size stays (D688 rule 3).
    #[repr(C)]
    pub(crate) struct Toolbar {
        common: ControlCommon = 0,
        buttons: ItemSlots = 32,
        /// TB_ADDSTRING's strings.
        strings: ItemSlots = 56,
        /// The tooltip's tools: their command ids.
        tools: ItemSlots = 80,
        btn_size: Slot<Pair> = 104,
        bmp_size: Slot<Pair> = 112,
        padding: Slot<Pair> = 120,
        ex_style: Slot<u32> = 128,
        images: Slot<HImageList> = 136,
        hot_images: Slot<HImageList> = 144,
        disabled_images: Slot<HImageList> = 152,
        pressed_images: Slot<HImageList> = 160,
        /// The image list TB_ADDBITMAP made (destroyed with the toolbar).
        own_images: Slot<HImageList> = 168,
        tip: Slot<Tip> = 176,
        own_tip: Slot<bool> = 184,
        /// The hot button.
        hot: Slot<Option<usize>> = 192,
        /// The button the left button went down on, and whether its arrow
        /// part.
        pressed: Slot<Option<usize>> = 200,
        arrow: Slot<bool> = 208,
        indent: Slot<i32> = 216,
        spacing: Slot<Pair> = 224,
        rows: Slot<u32> = 232,
        /// TB_BUTTONSTRUCTSIZE (0: TBBUTTON's).
        button_struct: Slot<usize> = 240,
        /// TB_SETMAXTEXTROWS (none: the default, one row).
        text_rows: Slot<Option<u32>> = 248,
        dt_flags: Slot<TextFlags> = 256,
        anchor: Slot<bool> = 264,
        insert_mark: Slot<InsertMark> = 272,
        insert_clr: Slot<u32> = 280,
        button_width: Slot<u32> = 288,
        bar_pad: Slot<Pair> = 296,
        /// What the log has said is missing.
        noted: Slot<u32> = 304,
        /// TB_AUTOSIZE is under way (its own WM_SIZE does not size again).
        sizing: Slot<bool> = 312,
    }
}

/// Two signed 16-bit numbers that a message set, or none: 0 is none too, but
/// for TB_SETMETRICS, whose zeros count.
#[derive(Clone, Copy)]
pub(crate) struct Pair(u64);

impl Word for Pair {
    fn from_word(w: u64) -> Pair {
        Pair(w)
    }
    fn word(self) -> u64 {
        self.0
    }
}

impl Pair {
    fn given(lp: LParam) -> Pair {
        Pair(lp.uint().into())
    }

    fn metric((x, y): (i32, i32)) -> Pair {
        Pair(LResult::pair(x, y).wide() & 0xFFFF_FFFF | 1 << 40)
    }

    fn or(self, default: (i32, i32)) -> (i32, i32) {
        if self.0 == 0 { default } else { LParam::number(self.0 as u32 as u64).point() }
    }
}

/// TB_SETDRAWTEXTFLAGS: the `DT_*` flags `flags` replace the toolbar's own of
/// `mask`.
#[derive(Clone, Copy)]
pub(crate) struct TextFlags {
    mask: u32,
    flags: u32,
}

impl Word for TextFlags {
    fn from_word(w: u64) -> TextFlags {
        TextFlags { mask: (w >> 32) as u32, flags: w as u32 }
    }
    fn word(self) -> u64 {
        u64::from(self.mask) << 32 | u64::from(self.flags)
    }
}

/// TB_SETINSERTMARK's TBINSERTMARK; all zero is no button.
#[derive(Clone, Copy)]
pub(crate) struct InsertMark(TbInsertMark);

impl Word for InsertMark {
    fn from_word(w: u64) -> InsertMark {
        InsertMark(TbInsertMark { button: (w as i32).wrapping_sub(1), flags: (w >> 32) as u32 })
    }
    fn word(self) -> u64 {
        u64::from(self.0.button.wrapping_add(1) as u32) | u64::from(self.0.flags) << 32
    }
}

nt_types::abi_struct! {
    #[layout(size = 64, no_padding)]
    /// A button: an item of the buttons' items block, which is comctl32's own.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct Button {
        /// iBitmap.
        bitmap: i32 = 0,
        /// idCommand.
        id: u32 = 4,
        /// TBSTATE_*.
        state: u8 = 8,
        /// BTNS_*.
        style: u8 = 9,
        /// Never written: zero.
        _reserved: [u8; 6] = 10,
        /// dwData.
        data: Slot<LParam> = 16,
        /// iString as given: a string pool index, or a string ([`Button::text`]
        /// keeps a copy).
        string: Slot<Ptr> = 24,
        /// The button's own text, else none and the string pool's.
        text: Slot<ItemText> = 32,
        /// TBBUTTONINFO's cx (0: none).
        cx: u32 = 40,
        rect: abi::Rect = 44,
        /// Never written: zero.
        _pad: u32 = 60,
    }
}

impl Button {
    fn is(&self, state: u8) -> bool {
        self.state & state != 0
    }

    fn has(&self, style: u8) -> bool {
        self.style & style != 0
    }

    fn rect(&self) -> Rect {
        from_abi(self.rect)
    }

    fn hidden(&self) -> bool {
        self.is(tb::TBSTATE_HIDDEN)
    }

    /// Can it be pressed?
    fn usable(&self) -> bool {
        !self.has(tb::BTNS_SEP) && self.is(tb::TBSTATE_ENABLED)
    }

    /// The program's TBBUTTON, whose string is copied when it is a pointer
    /// rather than an index.
    fn given(t: TbButton, ansi: bool) -> Button {
        let s = t.string;
        let is_pointer = s > 0xFFFF && s as i64 > 0;
        let text = if is_pointer { ItemText::copy(GuestPtr::new(nt_types::wide(s)), ansi) } else { ItemText::NONE };
        Button {
            bitmap: t.bitmap,
            id: t.id_command as u32,
            state: t.state,
            style: t.style,
            _reserved: [0; 6],
            data: Slot::new(LParam::new(t.data)),
            string: Slot::new(s),
            text: Slot::new(text),
            cx: 0,
            rect: abi::Rect::default(),
            _pad: 0,
        }
    }

    /// Its TBBUTTON, as TB_GETBUTTON and NMTOOLBAR give it: the reserved bytes
    /// zero.
    fn tbbutton(&self) -> TbButton {
        TbButton {
            bitmap: self.bitmap,
            id_command: self.id as i32,
            state: self.state,
            style: self.style,
            reserved: Default::default(),
            data: self.data.get().raw(),
            string: self.string.get(),
        }
    }
}

/// `CDDS_ITEM` stages of a toolbar's NM_CUSTOMDRAW: the button as it is asked
/// about, and the answer.
struct Stage {
    item: Drawn,
    answer: u32,
}

impl Stage {
    fn says(&self, flag: u32) -> bool {
        self.answer & flag != 0
    }
}

impl Ctl<Toolbar> {
    fn buttons(self) -> Items<Button> {
        Items::new(field!(self.block, Toolbar.buttons))
    }

    fn strings(self) -> Items<Slot<ItemText>> {
        Items::new(field!(self.block, Toolbar.strings))
    }

    fn tools(self) -> Items<u32> {
        Items::new(field!(self.block, Toolbar.tools))
    }

    /// A button's text: its own, or the string pool's entry iString.
    fn text(self, button: &Button) -> ItemText {
        let own = button.text.get();
        if !own.is_none() {
            return own;
        }
        let s = nt_types::wide(button.string.get()) as usize;
        self.strings().get(s).map_or(ItemText::NONE, |s| s.get())
    }

    fn bitmap_size(self) -> (i32, i32) {
        match get!(self, Toolbar.images).image_size() {
            (0, 0) => get!(self, Toolbar.bmp_size).or(tb::BITMAP_SIZE),
            size => size,
        }
    }

    fn padding(self) -> (i32, i32) {
        get!(self, Toolbar.padding).or(tb::PADDING)
    }

    fn labels_on(self) -> bool {
        get!(self, Toolbar.text_rows) != Some(0)
    }

    /// The widest label shown and the text height.
    fn label_size(self, m: &Metrics) -> (i32, i32) {
        if !self.labels_on() {
            return (0, 0);
        }
        let font = self.font();
        let widths = self.buttons().places().map(GuestPtr::read).map(|button| {
            let shown = tb::shows_text(m, &tb::Button { text: 1, ..self.measured(&button, false) });
            if shown { self.extent(font, self.text(&button).chars()).0 } else { 0 }
        });
        match widths.fold(0, i32::max) {
            0 => (0, 0),
            w => (w, self.font_height(font)),
        }
    }

    /// A button as the layout sees it (`label`: with its label's width).
    fn measured(self, button: &Button, label: bool) -> tb::Button {
        let s = self.text(button).chars();
        let measure = label && self.labels_on() && !s.is_empty();
        tb::Button {
            style: button.style,
            state: button.state,
            bitmap: button.bitmap,
            cx: button.cx as i32,
            text: if measure { self.extent(self.font(), s).0.max(1) } else { 0 },
        }
    }

    fn metrics(self) -> Metrics {
        let mut m = Metrics {
            width: self.client().width(),
            style: self.style(),
            ex_style: get!(self, Toolbar.ex_style),
            button: (0, 0),
            bitmap: self.bitmap_size(),
            padding: self.padding(),
            indent: get!(self, Toolbar.indent),
            spacing: get!(self, Toolbar.spacing).or((0, 0)),
            labels: self.labels_on(),
        };
        let label = self.label_size(&m);
        let size = get!(self, Toolbar.btn_size).or(tb::BUTTON_SIZE);
        m.button = tb::button_size(size, m.bitmap, m.padding, m.style & tb::TBSTYLE_LIST != 0, label);
        m
    }

    /// The rows, width and height of the buttons laid out as `m` says; `put`
    /// gets each button's place.
    fn laid_out(self, m: &Metrics, put: &mut dyn FnMut(usize, Rect)) -> (u32, i32, i32) {
        let buttons = self.buttons();
        tb::layout(m, buttons.len(), &|i| self.measured(&buttons.at(i).read(), true), put)
    }

    /// Lay the buttons out again, and the tooltip's tools (one a shown
    /// button, its id the command id).
    fn relayout(self) -> Alive {
        let buttons = self.buttons();
        let (rows, _, _) =
            self.laid_out(&self.metrics(), &mut |i, r| field!(buttons.at(i), Button.rect).set(to_abi(r)));
        set!(self, Toolbar.rows, rows);
        let tip = get!(self, Toolbar.tip);
        if tip.is_none() {
            return Ok(());
        }
        for k in 0.. {
            let Some(id) = self.tools().get(k) else { break };
            tip.remove_tool(self.window, id.into());
            self.alive()?;
        }
        self.tools().clear();
        for i in 0.. {
            let Some(button) = self.buttons().get(i) else { break };
            if button.has(tb::BTNS_SEP) || button.hidden() {
                continue;
            }
            tip.add_tool(self.window, button.id.into(), button.rect());
            self.alive()?;
            if let Some(at) = self.tools().insert(self.tools().len()) {
                at.write(button.id);
            }
        }
        Ok(())
    }

    fn changed(self) -> Alive {
        self.relayout()?;
        self.redraw();
        Ok(())
    }

    /// The button with the command id `id`.
    fn index_of(self, id: u32) -> Option<usize> {
        self.buttons().places().position(|at| field!(at, Button.id).get() == id)
    }

    /// The place of the button with the command id in wParam.
    fn named(self, wp: WParam) -> Option<GuestPtr<Button>> {
        self.index_of(wp.uint()).map(|i| self.buttons().at(i))
    }

    /// TB_AUTOSIZE: unless CCS_NORESIZE, the height of the rows and, unless
    /// CCS_NOPARENTALIGN, the parent's width at its top or bottom (Learn,
    /// "Common Control Styles").
    fn autosize(self) -> Alive {
        if field!(self.block, Toolbar.sizing).swap(true) {
            return Ok(());
        }
        self.fit()?;
        set!(self, Toolbar.sizing, false);
        Ok(())
    }

    fn fit(self) -> Alive {
        self.relayout()?;
        if self.has(tb::CCS_NORESIZE) {
            return Ok(());
        }
        let rows = tb::height(&self.metrics(), get!(self, Toolbar.rows));
        let height = self.window_size(Rect { l: 0, t: 0, r: 0, b: rows }).height();
        let parent = self.parent_window();
        if self.has(tb::CCS_NOPARENTALIGN) || parent.is_null() {
            // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
            self.place(Hwnd::NULL, Rect { l: 0, t: 0, r: self.bounds().width(), b: height }, 0x2 | 0x4 | 0x10);
        } else {
            let c = parent.client();
            // CCS_BOTTOM.
            let t = if self.style() & 3 == 3 { c.b - height } else { 0 };
            self.place(Hwnd::NULL, Rect { l: 0, t, r: c.width(), b: t + height }, 0x4 | 0x10);
        }
        self.alive()?;
        self.relayout()
    }

    // -------------------------------------------------------- buttons in and out

    /// `n` TBBUTTONs of the program's `array` in before button `i`, each
    /// TB_BUTTONSTRUCTSIZE bytes after the one before.
    fn insert(self, i: usize, n: usize, array: GuestPtr<TbButton>, ansi: bool) -> Alive<bool> {
        if array.is_null() {
            return Ok(false);
        }
        let stride = match get!(self, Toolbar.button_struct) {
            0 => size_of::<TbButton>(),
            n => n,
        };
        for k in 0..n {
            let Some(at) = self.buttons().insert(i + k) else { return Ok(false) };
            at.write(Button::given(array.cast::<u8>().add(stride * k).cast().read(), ansi));
        }
        // The hot and pressed indexes move.
        let hot = get!(self, Toolbar.hot);
        set!(self, Toolbar.hot, hot.map(|h| if h >= i { h + n } else { h }));
        set!(self, Toolbar.pressed, None);
        self.changed()?;
        Ok(true)
    }

    fn delete(self, i: usize) -> Alive<bool> {
        let Some(button) = self.buttons().get(i) else { return Ok(false) };
        // TBN_DELETINGBUTTON is not sent (D440); the button's copy goes.
        self.buttons().remove(i);
        button.text.get().free();
        set!(self, Toolbar.hot, None);
        set!(self, Toolbar.pressed, None);
        self.changed()?;
        Ok(true)
    }

    /// `s` for the end of the string pool.
    fn add_string(self, s: ItemText) {
        match self.strings().insert(self.strings().len()) {
            Some(at) => at.set(s),
            None => s.free(),
        }
    }

    /// TB_ADDSTRING: a resource string (its first character separates the
    /// strings), or a list of strings ending with an empty one; the index of
    /// the first (Learn).
    fn add_strings(self, module: HModule, lp: LParam, ansi: bool) -> Option<usize> {
        let first = self.strings().len();
        if !module.is_null() {
            let mut buf = [0u16; 1024];
            let n = im::LoadStringW(module, lp.uint(), start_of_mut(&mut buf), 1024);
            let (sep, rest) = buf.get(..usize::try_from(n).ok()?)?.split_first()?;
            if rest.is_empty() {
                return None;
            }
            for piece in rest.split(|c| c == sep) {
                self.add_string(ItemText::of(piece));
            }
            return Some(first);
        }
        let mut s: GuestPtr<u16> = lp.ptr();
        if s.is_null() {
            return None;
        }
        loop {
            // The string's length, its NUL included.
            let len = 1 + if ansi { guest_common::ptr::strlen(s.addr()) } else { wide_str(s).len() };
            if len == 1 {
                return Some(first);
            }
            self.add_string(ItemText::copy(s, ansi));
            s = if ansi { s.cast::<u8>().add(len).cast() } else { s.add(len) };
        }
    }

    /// The log says once that the toolbar lacks `what`.
    fn note(self, bit: u32, words: &[&[u8]]) {
        let noted = field!(self.block, Toolbar.noted);
        if noted.get() & bit == 0 {
            noted.set(noted.get() | bit);
            crate::log(words);
        }
    }

    fn limited(self, bit: u32, what: &[u8]) {
        self.note(bit, &[b"comctl32: toolbar ", what, b" is not implemented (D440)"]);
    }

    /// TB_ADDBITMAP: `count` images from a bitmap handle (hInst NULL, nID the
    /// HBITMAP) into the toolbar's own image list; the index of the first.
    fn add_bitmap(self, count: i32, from: TbAddBitmap) -> Alive<i32> {
        let is_bitmap = from.hinst == 0;
        if !is_bitmap {
            // HINST_COMMCTRL's standard bitmaps and a module's bitmap resource
            // are not drawn (D440).
            let what: &[u8] = if from.hinst == HINST_COMMCTRL {
                b"the standard bitmaps (HINST_COMMCTRL)"
            } else {
                b"a bitmap resource"
            };
            self.note(1, &[b"comctl32: toolbar TB_ADDBITMAP of ", what, b" adds blank images (D440)"]);
        }
        let (cx, cy) = self.bitmap_size();
        let mut images = get!(self, Toolbar.own_images);
        if images.is_null() {
            // ILC_COLOR32 | ILC_MASK.
            images = il::ImageList_Create(cx, cy, 0x20 | 0x1, 8, 8);
            set!(self, Toolbar.own_images, images);
            if get!(self, Toolbar.images).is_null() {
                set!(self, Toolbar.images, images);
            }
        }
        let first = images.count();
        let bitmap = HBitmap::from_wide(nt_types::wide(from.id));
        if is_bitmap && !bitmap.is_null() {
            il::ImageList_AddMasked(images, bitmap, 0xC0C0C0);
        } else {
            // Blank images keep the indexes the program counts on.
            let blank = Own::new(im::CreateBitmap(cx * count, cy, 1, 32, GuestPtr::null()));
            il::ImageList_Add(images, blank.get(), HBitmap::NULL);
        }
        self.changed()?;
        Ok(first)
    }

    /// The button at `at` is in the `TBSTATE_*` `state` from now on.
    fn set_state(self, at: GuestPtr<Button>, state: u8) -> Alive {
        let old = field!(at, Button.state).swap(state);
        if (old ^ state) & tb::TBSTATE_HIDDEN != 0 {
            return self.changed();
        }
        self.redraw_rect(at.read().rect());
        Ok(())
    }

    /// TB_CHECKBUTTON and the others: one state of the button that wParam
    /// names, as lParam says.
    fn set_state_bit(self, wp: WParam, bit: u8, lp: LParam) -> Alive<LResult> {
        let Some(i) = self.index_of(wp.uint()) else { return Ok(LResult::ZERO) };
        let at = self.buttons().at(i);
        let button = at.read();
        let on = lp.low() != 0;
        // Checking a button of a check group unchecks its group's others.
        if on && bit == tb::TBSTATE_CHECKED && button.has(tb::BTNS_GROUP) {
            self.uncheck_group(i);
        }
        self.set_state(at, if on { button.state | bit } else { button.state & !bit })?;
        Ok(LResult::TRUE)
    }

    /// The group of check button `i` (adjacent BTNS_GROUP buttons): every
    /// other button unchecked.
    fn uncheck_group(self, i: usize) {
        let buttons = self.buttons();
        let in_group = |k: &usize| {
            let button = buttons.at(*k).read();
            button.has(tb::BTNS_GROUP) && !button.has(tb::BTNS_SEP)
        };
        let before = (0..i).rev().take_while(in_group);
        let after = (i + 1..buttons.len()).take_while(in_group);
        for k in before.chain(after) {
            let state = field!(buttons.at(k), Button.state);
            state.set(state.get() & !tb::TBSTATE_CHECKED);
        }
    }

    /// Is the button that wParam names in `state`?
    fn is_state(self, wp: WParam, state: u8) -> LResult {
        self.named(wp).is_some_and(|at| at.read().is(state)).into()
    }

    /// TBBUTTONINFO's button: by index under TBIF_BYINDEX, else by command.
    fn info_button(self, wp: WParam, info: GuestPtr<TbButtonInfoW>) -> Option<usize> {
        if info.is_null() || field!(info, TbButtonInfoW.cb_size).read() < size_of::<TbButtonInfoW>() as u32 {
            return None;
        }
        if field!(info, TbButtonInfoW.mask).read() & TBIF_BYINDEX == 0 {
            return self.index_of(wp.uint());
        }
        Some(wp.wide() as usize).filter(|&i| i < self.buttons().len())
    }

    /// The fields of `info` that its mask names, from button `i`, each its own
    /// store (D688 rule 10).
    fn get_info(self, i: usize, info: GuestPtr<TbButtonInfoW>, ansi: bool) {
        let button = self.buttons().at(i).read();
        let mask = field!(info, TbButtonInfoW.mask).read();
        let asks = |bit: u32| mask & bit != 0;
        if asks(TBIF_COMMAND) {
            field!(info, TbButtonInfoW.id_command).write(button.id as i32);
        }
        if asks(TBIF_IMAGE) {
            field!(info, TbButtonInfoW.image).write(button.bitmap);
        }
        if asks(TBIF_STATE) {
            field!(info, TbButtonInfoW.state).write(button.state);
        }
        if asks(TBIF_STYLE) {
            field!(info, TbButtonInfoW.style).write(button.style);
        }
        if asks(TBIF_SIZE) {
            field!(info, TbButtonInfoW.cx).write(button.rect().width() as u16);
        }
        if asks(TBIF_LPARAM) {
            field!(info, TbButtonInfoW.lparam).write(button.data.get().raw());
        }
        if asks(TBIF_TEXT) {
            let at = GuestPtr::new(nt_types::wide(field!(info, TbButtonInfoW.text).read()));
            self.text(&button).put(Buffer { at, max: field!(info, TbButtonInfoW.cch_text).read(), ansi });
        }
    }

    /// Button `i` as `info` says, the fields its mask names.
    fn set_info(self, i: usize, info: GuestPtr<TbButtonInfoW>, ansi: bool) -> Alive {
        let at = self.buttons().at(i);
        let mask = field!(info, TbButtonInfoW.mask).read();
        let has = |bit: u32| mask & bit != 0;
        if has(TBIF_COMMAND) {
            field!(at, Button.id).set(field!(info, TbButtonInfoW.id_command).read() as u32);
        }
        if has(TBIF_IMAGE) {
            field!(at, Button.bitmap).set(field!(info, TbButtonInfoW.image).read());
        }
        if has(TBIF_STATE) {
            field!(at, Button.state).set(field!(info, TbButtonInfoW.state).read());
        }
        if has(TBIF_STYLE) {
            field!(at, Button.style).set(field!(info, TbButtonInfoW.style).read());
        }
        if has(TBIF_SIZE) {
            field!(at, Button.cx).set(field!(info, TbButtonInfoW.cx).read().into());
        }
        if has(TBIF_LPARAM) {
            field!(at, Button.data).set(LParam::new(field!(info, TbButtonInfoW.lparam).read()));
        }
        if has(TBIF_TEXT) {
            let text = GuestPtr::new(nt_types::wide(field!(info, TbButtonInfoW.text).read()));
            field!(at, Button.text).swap(ItemText::copy(text, ansi)).free();
        }
        self.changed()
    }

    // -------------------------------------------------------- drawing

    /// Button `i`'s `CDIS_*`.
    fn draw_state(self, i: usize, button: &Button) -> u32 {
        [
            (button.is(tb::TBSTATE_CHECKED), CDIS_CHECKED),
            (button.is(tb::TBSTATE_PRESSED), CDIS_SELECTED),
            (!button.is(tb::TBSTATE_ENABLED), CDIS_DISABLED),
            (button.is(tb::TBSTATE_INDETERMINATE), CDIS_INDETERMINATE),
            (button.is(tb::TBSTATE_MARKED), CDIS_MARKED),
            (get!(self, Toolbar.hot) == Some(i), CDIS_HOT),
        ]
        .into_iter()
        .fold(0, |a, (on, bit)| if on { a | bit } else { a })
    }

    /// The image index of button `i`: its iBitmap, or what TBN_GETDISPINFO
    /// answers for I_IMAGECALLBACK.
    fn image_of(self, i: usize) -> Alive<Option<i32>> {
        let Some(button) = self.buttons().get(i) else { return Ok(None) };
        if button.bitmap != I_IMAGECALLBACK {
            return Ok(Some(button.bitmap).filter(|&i| i >= 0));
        }
        let mut nm = NmTbDispInfoW {
            mask: TBNF_IMAGE,
            id_command: button.id as i32,
            lparam: button.data.get().raw(),
            image: -1,
            ..Default::default()
        };
        self.notify(&mut nm, TBN_GETDISPINFOW)?;
        // The button found again: the parent may have added or removed
        // buttons while it answered, moving them.
        if nm.mask & TBNF_DI_SETITEM != 0
            && let Some(at) = self.buttons().find(i)
        {
            field!(at, Button.bitmap).set(nm.image);
        }
        Ok(Some(nm.image).filter(|&i| i >= 0))
    }

    /// The image list for a button that is `pressed`, `hot` or not `enabled`.
    fn images_for(self, enabled: bool, pressed: bool, hot: bool) -> HImageList {
        let first = [
            (!enabled, get!(self, Toolbar.disabled_images)),
            (pressed, get!(self, Toolbar.pressed_images)),
            (hot, get!(self, Toolbar.hot_images)),
        ];
        first.into_iter().find(|(is, l)| *is && !l.is_null()).map_or(get!(self, Toolbar.images), |(_, l)| l)
    }

    fn draw_button(self, dc: HDc, m: &Metrics, i: usize, nm: &mut NmTbCustomDraw, ask: bool) -> Alive {
        let Some(button) = self.buttons().get(i) else { return Ok(()) };
        let r = button.rect();
        if button.hidden() || r.is_empty() {
            return Ok(());
        }
        let flat = m.style & tb::TBSTYLE_FLAT != 0;
        if button.has(tb::BTNS_SEP) {
            if flat {
                let x = r.l + r.width() / 2 - 1;
                dc.line(x, r.t + 1, x, r.b - 1, COLOR_BTNSHADOW);
                dc.line(x + 1, r.t + 1, x + 1, r.b - 1, COLOR_BTNHIGHLIGHT);
            }
            return Ok(());
        }
        let state = self.draw_state(i, &button);
        let about = |button: &Button| Drawn { item: button.id.into(), state, data: button.data.get() };
        // NMTBCUSTOMDRAW's colours, filled with the defaults first; the rest
        // keeps what the stage before left (D688 rule 10).
        nm.clr_text = sys_color(COLOR_BTNTEXT);
        nm.clr_text_highlight = sys_color(COLOR_HIGHLIGHTTEXT);
        nm.clr_btn_face = sys_color(COLOR_BTNFACE);
        nm.clr_btn_highlight = sys_color(COLOR_BTNHIGHLIGHT);
        nm.clr_highlight_hot_track = sys_color(COLOR_HIGHLIGHT);
        nm.string_bk_mode = TRANSPARENT;
        let mut stage = Stage { item: about(&button), answer: 0 };
        if ask {
            stage.answer = self.custom_draw(nm, CDDS_ITEM | CDDS_PREPAINT, dc, r, stage.item)?;
            if stage.says(CDRF_SKIPDEFAULT) {
                return Ok(());
            }
        }
        // The button found again by its index after each send: the parent may
        // have moved or removed buttons, and a removed one has no text.
        let gone = Button { text: Slot::new(ItemText::NONE), ..button };
        let measured = self.measured(&self.buttons().get(i).unwrap_or(gone), true);
        let split = tb::split_arrow(m, &measured);
        let look = Look {
            r,
            face: if split { Rect { r: r.r - tb::DROPDOWN, ..r } } else { r },
            flat,
            beside: m.style & tb::TBSTYLE_LIST != 0,
            split,
            whole_arrow: button.has(tb::BTNS_WHOLEDROPDOWN),
            enabled: button.is(tb::TBSTATE_ENABLED),
            pressed: button.is(tb::TBSTATE_PRESSED),
            checked: button.is(tb::TBSTATE_CHECKED),
            hot: state & CDIS_HOT != 0 && button.is(tb::TBSTATE_ENABLED),
            arrow_pressed: button.is(tb::TBSTATE_PRESSED) && get!(self, Toolbar.arrow),
        };
        look.draw_frame(dc, nm, &stage);
        let shows = tb::shows_text(m, &measured);
        let text_h = if shows { self.font_height(self.font()) } else { 0 };
        let offset = (look.pressed || look.checked) && !stage.says(TBCDRF_NOOFFSET);
        let inside = if look.whole_arrow { Rect { r: r.r - tb::DROPDOWN, ..r } } else { look.face };
        let (img_r, text_r) = tb::content(m, inside, shows, text_h, offset);
        if let Some(img) = self.image_of(i)? {
            self.images_for(look.enabled, look.pressed, look.hot).draw(img & 0xFFFF, dc, img_r.l, img_r.t);
        }
        let now = self.buttons().get(i).unwrap_or(gone);
        if shows {
            self.draw_label(dc, &now, &look, text_r, nm, &stage);
        }
        look.draw_arrow(dc);
        if stage.says(CDRF_NOTIFYPOSTPAINT) {
            self.custom_draw(nm, CDDS_ITEM | CDDS_POSTPAINT, dc, r, about(&now))?;
        }
        Ok(())
    }

    fn draw_label(self, dc: HDc, button: &Button, look: &Look, r: Rect, nm: &NmTbCustomDraw, stage: &Stage) {
        let label = self.text(button).chars();
        let align = if look.beside { DT_VCENTER } else { DT_CENTER };
        let prefix = if button.has(tb::BTNS_NOPREFIX) { DT_NOPREFIX } else { 0 };
        let own = get!(self, Toolbar.dt_flags);
        let format = (DT_SINGLELINE | DT_END_ELLIPSIS | align | prefix) & !own.mask | own.flags & own.mask;
        if look.enabled {
            let highlight = look.hot && stage.says(TBCDRF_HILITEHOTTRACK);
            dc.text(r, label, format, if highlight { nm.clr_text_highlight } else { nm.clr_text });
        } else if stage.says(TBCDRF_NOETCHEDEFFECT) {
            dc.text(r, label, format, sys_color(COLOR_GRAYTEXT));
        } else {
            dc.text_disabled(r, label, format);
        }
    }

    fn paint(self, dc: HDc) -> Alive {
        let m = self.metrics();
        let c = self.client();
        let mut nm = NmTbCustomDraw::default();
        let first = self.custom_draw(&mut nm, CDDS_PREPAINT, dc, c, Drawn::ALL)?;
        if first & CDRF_SKIPDEFAULT != 0 {
            return Ok(());
        }
        let _font = dc.select(self.font());
        if m.style & tb::CCS_NODIVIDER == 0 {
            dc.line(0, 0, c.r, 0, COLOR_BTNSHADOW);
            dc.line(0, 1, c.r, 1, COLOR_BTNHIGHLIGHT);
        }
        for i in 0..self.buttons().len() {
            self.draw_button(dc, &m, i, &mut nm, first & CDRF_NOTIFYITEMDRAW != 0)?;
        }
        if first & CDRF_NOTIFYPOSTPAINT != 0 {
            self.custom_draw(&mut nm, CDDS_POSTPAINT, dc, c, Drawn::ALL)?;
        }
        Ok(())
    }

    /// WM_ERASEBKGND: TBSTYLE_CUSTOMERASE's CDDS_PREERASE first; the
    /// parent's background under TBSTYLE_TRANSPARENT, else the button face.
    fn erase(self, dc: HDc) -> Alive {
        let c = self.client();
        let mut nm = NmTbCustomDraw::default();
        let answer = if self.has(tb::TBSTYLE_CUSTOMERASE) {
            self.custom_draw(&mut nm, CDDS_PREERASE, dc, c, Drawn::ALL)?
        } else {
            0
        };
        if answer & CDRF_SKIPDEFAULT == 0 {
            if self.has(tb::TBSTYLE_TRANSPARENT) {
                dc.parent_background(self.window);
            } else {
                dc.fill(c, COLOR_BTNFACE);
            }
        }
        if answer & CDRF_NOTIFYPOSTERASE != 0 {
            self.custom_draw(&mut nm, CDDS_POSTERASE, dc, c, Drawn::ALL)?;
        }
        Ok(())
    }

    // -------------------------------------------------------- input

    /// The shown button at a point, and its index.
    fn button_at(self, (x, y): (i32, i32)) -> Option<(usize, Button)> {
        let buttons = self.buttons().places().map(GuestPtr::read).enumerate();
        buttons.into_iter().find(|(_, b)| !b.hidden() && contains(b.rect(), x, y))
    }

    /// The hot button is `new`, unless the parent objects to
    /// TBN_HOTITEMCHANGE.
    fn set_hot(self, new: Option<usize>, flags: u32) -> Alive {
        let old = get!(self, Toolbar.hot);
        if old == new {
            return Ok(());
        }
        let button = |i: Option<usize>| self.buttons().get(i?);
        let id = |i| button(i).map_or(0, |b| b.id as i32);
        let mut nm = NmTbHotItem {
            id_old: id(old),
            id_new: id(new),
            flags: flags | if new.is_none() { HICF_LEAVING } else { 0 },
            ..Default::default()
        };
        if !self.notify(&mut nm, TBN_HOTITEMCHANGE)?.is_zero() {
            return Ok(());
        }
        set!(self, Toolbar.hot, new);
        [old, new].into_iter().filter_map(button).for_each(|b| self.redraw_rect(b.rect()));
        Ok(())
    }

    /// TBN_DROPDOWN for `button`; the answer (TBDDRET_*). The NMTOOLBAR has
    /// the button's TBBUTTON and rectangle, every other byte zero.
    fn dropdown(self, button: &Button) -> Alive<LResult> {
        let mut nm = NmToolbarW {
            item: button.id as i32,
            button: button.tbbutton(),
            rc_button: button.rect,
            ..Default::default()
        };
        self.notify(&mut nm, TBN_DROPDOWN)
    }

    /// Button `i` looks pressed, or not any more; false without such a button.
    fn show_pressed(self, i: usize, pressed: bool) -> bool {
        let Some(at) = self.buttons().find(i) else { return false };
        let button = at.read();
        let others = button.state & !tb::TBSTATE_PRESSED;
        field!(at, Button.state).set(others | if pressed { tb::TBSTATE_PRESSED } else { 0 });
        self.redraw_rect(button.rect());
        true
    }

    fn press(self, pt: (i32, i32)) -> Alive {
        let Some((i, button)) = self.button_at(pt).filter(|(_, b)| b.usable()) else { return Ok(()) };
        let split = tb::split_arrow(&self.metrics(), &self.measured(&button, false));
        let on_arrow = split && pt.0 >= tb::arrow_part(button.rect()).l;
        let whole = button.has(tb::BTNS_DROPDOWN) && !split || button.has(tb::BTNS_WHOLEDROPDOWN);
        if on_arrow || whole {
            set!(self, Toolbar.arrow, on_arrow);
            self.show_pressed(i, true);
            self.update();
            self.alive()?;
            let button = self.buttons().get(i).unwrap_or(button);
            let answer = self.dropdown(&button)?;
            set!(self, Toolbar.arrow, false);
            // TBDDRET_TREATPRESSED: a press of the button itself.
            if answer.wide() != 2 || on_arrow {
                self.show_pressed(i, false);
                return Ok(());
            }
        }
        // The button found again by its index: WM_PAINT's custom draw and
        // TBN_DROPDOWN went to the parent, which may have moved or removed
        // buttons.
        let button = self.buttons().get(i).unwrap_or(button);
        self.notify_button(NM_LDOWN, Some(&button), pt)?;
        if self.buttons().find(i).is_none() {
            return Ok(());
        }
        set!(self, Toolbar.pressed, Some(i));
        self.capture();
        self.alive()?;
        self.show_pressed(i, true);
        Ok(())
    }

    /// NM_CLICK and the others about `button`, or none.
    fn notify_button(self, code: i32, button: Option<&Button>, pt: (i32, i32)) -> Alive {
        let (item, data) = button.map_or((u64::MAX, LParam::ZERO), |b| (b.id.into(), b.data.get()));
        self.notify_mouse(code, Mouse { item, data, pt, hit: 0 })?;
        Ok(())
    }

    /// The left button is up: a click of button `i` when it is still there.
    fn release(self, i: usize, pt: (i32, i32)) -> Alive {
        set!(self, Toolbar.pressed, None);
        if self.has_capture() {
            im::ReleaseCapture();
            self.alive()?;
        }
        self.show_pressed(i, false);
        let Some(at) = self.buttons().find(i) else { return Ok(()) };
        let button = at.read();
        if !contains(button.rect(), pt.0, pt.1) || !button.usable() {
            return Ok(());
        }
        if button.has(tb::BTNS_CHECK) {
            // One button of a group stays checked.
            let grouped = button.has(tb::BTNS_GROUP);
            if grouped && !button.is(tb::TBSTATE_CHECKED) {
                self.uncheck_group(i);
            }
            let checked = if grouped { button.state | tb::TBSTATE_CHECKED } else { button.state ^ tb::TBSTATE_CHECKED };
            field!(at, Button.state).set(checked);
            self.redraw();
        }
        self.notify_button(NM_CLICK, Some(&button), pt)?;
        // WM_COMMAND with BN_CLICKED to the parent (or TB_SETPARENT's window).
        let click = WParam::pair(button.id as u16, 0);
        self.forward(Message::new(WM_COMMAND, click, LParam::window(self.window)))?;
        self.alive()
    }

    fn mouse_move(self, pt: (i32, i32)) -> Alive {
        if let Some(i) = get!(self, Toolbar.pressed)
            && let Some(button) = self.buttons().get(i)
        {
            // The pressed look follows the cursor in and out.
            let inside = contains(button.rect(), pt.0, pt.1);
            if inside != button.is(tb::TBSTATE_PRESSED) {
                self.show_pressed(i, inside);
            }
        }
        if self.has(tb::TBSTYLE_FLAT) || get!(self, Toolbar.hot).is_some() {
            let new = self.button_at(pt).filter(|(_, b)| b.usable()).map(|(i, _)| i);
            self.set_hot(new, HICF_MOUSE)?;
            self.track_leave();
        }
        Ok(())
    }

    /// The tooltip asks for a button's text: the parent's answer to
    /// TTN_GETDISPINFO, else TBN_GETINFOTIP's, else the button's label (a
    /// label not shown is the button's tooltip, Learn's
    /// TBSTYLE_EX_MIXEDBUTTONS). `lpszText` and `szText` are at the same
    /// offsets in NMTTDISPINFOA and NMTTDISPINFOW, so the W form reaches both.
    fn tip_text(self, m: Message, ansi: bool) -> Alive<LResult> {
        let answer = self.forward(m)?;
        self.alive()?;
        let info: GuestPtr<NmTtDispInfoW> = m.lp.ptr();
        let given = GuestPtr::<u16>::new(nt_types::wide(field!(info, NmTtDispInfoW.text).read()));
        let buf: GuestPtr<u16> = field!(info, NmTtDispInfoW.sz_text).cast();
        let has_text = |p: GuestPtr<u16>| !p.is_null() && if ansi { p.cast::<u8>().read() != 0 } else { p.read() != 0 };
        if given != TEXT_CALLBACK && (has_text(given) || has_text(buf)) {
            return Ok(answer);
        }
        let id = field!(field!(info, NmTtDispInfoW.hdr), NmHdr.id_from).read();
        let Some(i) = self.index_of(nt_types::wide(id) as u32) else { return Ok(answer) };
        let button = self.buttons().at(i).read();
        let mut tip = [0u16; 80];
        let mut nm = NmTbGetInfoTipW {
            text: start_of_mut(&mut tip).arg(),
            cch_text_max: 80,
            item: button.id as i32,
            lparam: button.data.get().raw(),
            ..Default::default()
        };
        self.notify(&mut nm, TBN_GETINFOTIPW)?;
        let tip = wide_str(start_of(&tip));
        let label = self.buttons().get(i).map_or(ItemText::NONE, |b| self.text(&b)).chars();
        let text = if tip.is_empty() { label } else { tip };
        if !text.is_empty() {
            Buffer { at: buf, max: 80, ansi }.put(text);
            field!(info, NmTtDispInfoW.text).write(buf.arg());
        }
        Ok(answer)
    }

    // -------------------------------------------------------- messages

    fn made(self) -> Alive {
        if self.has(tb::TBSTYLE_TOOLTIPS) {
            let tip = Tip::make(self.window);
            set!(self, Toolbar.tip, tip);
            set!(self, Toolbar.own_tip, true);
            let mut nm = NmToolTipsCreated { hwnd_tooltips: tip.hwnd().raw(), ..Default::default() };
            self.notify(&mut nm, NM_TOOLTIPSCREATED)?;
        }
        self.autosize()
    }

    /// WM_DESTROY: everything the toolbar owns goes.
    fn empty(self) -> Alive {
        let tip = field!(self.block, Toolbar.tip).swap(Tip::NONE);
        if get!(self, Toolbar.own_tip) && !tip.is_none() {
            tip.destroy();
            self.alive()?;
        }
        self.buttons().places().for_each(|at| field!(at, Button.text).get().free());
        self.buttons().clear();
        self.strings().places().for_each(|at| at.get().free());
        self.strings().clear();
        self.tools().clear();
        let images = get!(self, Toolbar.own_images);
        if !images.is_null() {
            images.destroy();
        }
        Ok(())
    }

    /// TB_GETITEMDROPDOWNRECT: where button `i`'s arrow is.
    fn drop_rect(self, i: usize) -> Option<Rect> {
        let button = self.buttons().get(i)?;
        if !button.has(tb::BTNS_DROPDOWN | tb::BTNS_WHOLEDROPDOWN) {
            return None;
        }
        let split = tb::split_arrow(&self.metrics(), &self.measured(&button, false));
        let r = button.rect();
        Some(if split || button.has(tb::BTNS_WHOLEDROPDOWN) { tb::arrow_part(r) } else { r })
    }

    /// The buttons' size on one line, for TB_GETMAXSIZE and TB_GETIDEALSIZE.
    fn ideal_size(self) -> (i32, i32) {
        let mut m = self.metrics();
        m.style &= !tb::TBSTYLE_WRAPABLE;
        m.width = i32::MAX / 2;
        let (_, w, h) = self.laid_out(&m, &mut |_, _| {});
        (w, h)
    }

    /// TB_MAPACCELERATOR: the command of the button whose label has `ch` after
    /// an ampersand.
    fn accelerator(self, ch: u16) -> Option<u32> {
        let ch = ch | 0x20;
        self.buttons().places().map(GuestPtr::read).find_map(|button| {
            let s = self.text(&button).chars();
            let marks = (1..s.len()).any(|k| s.get(k - 1) == u16::from(b'&') && s.get(k) | 0x20 == ch);
            marks.then_some(button.id)
        })
    }

    /// TB_GETMETRICS and TB_SETMETRICS: the three pairs that TBMETRICS' mask
    /// names, each a field.
    fn use_metrics(self, tm: GuestPtr<TbMetrics>, set: bool) -> Alive {
        let mask = field!(tm, TbMetrics.mask).read();
        let of = |bit, own, default, cx, cy| (mask & bit != 0).then_some((own, default, cx, cy));
        let pairs = [
            of(
                1,
                field!(self.block, Toolbar.padding),
                tb::PADDING,
                field!(tm, TbMetrics.cx_pad),
                field!(tm, TbMetrics.cy_pad),
            ),
            of(
                2,
                field!(self.block, Toolbar.bar_pad),
                (0, 0),
                field!(tm, TbMetrics.cx_bar_pad),
                field!(tm, TbMetrics.cy_bar_pad),
            ),
            of(
                4,
                field!(self.block, Toolbar.spacing),
                (0, 0),
                field!(tm, TbMetrics.cx_button_spacing),
                field!(tm, TbMetrics.cy_button_spacing),
            ),
        ];
        for (own, default, cx, cy) in pairs.into_iter().flatten() {
            if set {
                own.set(Pair::metric((cx.read(), cy.read())));
            } else {
                let (x, y) = own.get().or(default);
                cx.write(x);
                cy.write(y);
            }
        }
        if set { self.changed() } else { Ok(()) }
    }

    /// The place of the image list that a message sets or gets.
    fn list(self, id: u32) -> GuestPtr<Slot<HImageList>> {
        match id {
            TB_SETIMAGELIST | TB_GETIMAGELIST => field!(self.block, Toolbar.images),
            TB_SETHOTIMAGELIST | TB_GETHOTIMAGELIST => field!(self.block, Toolbar.hot_images),
            TB_SETDISABLEDIMAGELIST | TB_GETDISABLEDIMAGELIST => field!(self.block, Toolbar.disabled_images),
            _ => field!(self.block, Toolbar.pressed_images),
        }
    }
}

/// How a button is drawn.
struct Look {
    r: Rect,
    /// `r` without the drop-down arrow's part.
    face: Rect,
    flat: bool,
    /// The label is beside the image (TBSTYLE_LIST), not under it.
    beside: bool,
    split: bool,
    whole_arrow: bool,
    enabled: bool,
    pressed: bool,
    checked: bool,
    hot: bool,
    arrow_pressed: bool,
}

impl Look {
    /// One of its edges: `down`, up, or none for a flat one that is not hot.
    fn draw_edge(&self, dc: HDc, r: Rect, down: bool) {
        if down {
            dc.edge(r, if self.flat { BDR_SUNKENOUTER } else { EDGE_SUNKEN }, BF_RECT);
        } else if !self.flat {
            dc.edge(r, EDGE_RAISED, BF_RECT | BF_SOFT);
        } else if self.hot {
            dc.edge(r, BDR_RAISEDINNER, BF_RECT);
        }
    }

    /// Its background and its edges, as the item stage asks.
    fn draw_frame(&self, dc: HDc, nm: &NmTbCustomDraw, stage: &Stage) {
        if !stage.says(TBCDRF_NOBACKGROUND) {
            if stage.says(TBCDRF_USECDCOLORS) {
                let highlight = self.hot && stage.says(TBCDRF_HILITEHOTTRACK);
                dc.fill_rgb(self.r, if highlight { nm.clr_highlight_hot_track } else { nm.clr_btn_face });
            } else if self.checked && !self.pressed && !self.hot {
                dc.fill(self.face, COLOR_3DLIGHT);
            }
        }
        if !stage.says(TBCDRF_NOEDGES) {
            let on_arrow = self.split && self.arrow_pressed;
            self.draw_edge(dc, self.face, self.pressed && !on_arrow || self.checked);
            if self.split {
                self.draw_edge(dc, tb::arrow_part(self.r), self.arrow_pressed);
            }
        }
    }

    fn draw_arrow(&self, dc: HDc) {
        let ink = if self.enabled { COLOR_BTNTEXT } else { COLOR_GRAYTEXT };
        if self.split {
            let a = tb::arrow_part(self.r);
            let d = i32::from(self.arrow_pressed);
            dc.down_arrow(a.l + a.width() / 2 + d, a.t + a.height() / 2 + d, ink);
        } else if self.whole_arrow {
            dc.down_arrow(self.r.r - tb::DROPDOWN / 2, self.r.t + self.r.height() / 2, ink);
        }
    }
}

/// An index answered, -1 for none.
fn index(i: Option<usize>) -> LResult {
    LResult::signed(i.map_or(-1, |i| i as i32))
}

impl Control for Toolbar {
    const CLASS: &'static [u16] = CLASS;
    const STYLE: u32 = 0x8;

    fn begin(c: Ctl<Toolbar>, _made: GuestPtr<CreateStructW>) {
        set!(c, Toolbar.hot, None);
        set!(c, Toolbar.pressed, None);
    }

    fn message(c: Ctl<Toolbar>, m: Message) -> Alive<LResult> {
        get!(c, Toolbar.tip).relay(c.window, m);
        c.alive()?;
        let Message { wp, lp, .. } = m;
        // The button that wParam's index names, where it names one.
        let i = wp.wide() as usize;
        let button = c.buttons().find(i);
        Ok(match m.id {
            WM_CREATE => {
                c.made()?;
                LResult::ZERO
            }
            WM_DESTROY => {
                c.empty()?;
                LResult::ZERO
            }
            WM_PAINT | WM_PRINTCLIENT => return c.painted(wp, |dc| c.paint(dc)),
            WM_ERASEBKGND => {
                // It is erased even if the toolbar ended meanwhile.
                let _ = c.erase(HDc::from_wide(wp.wide()));
                LResult::TRUE
            }
            WM_SIZE => {
                // A WM_SIZE of no size (sent by the parent) sizes the toolbar.
                if lp.is_zero() {
                    c.autosize()?
                } else {
                    c.relayout()?
                }
                LResult::ZERO
            }
            WM_STYLECHANGED => {
                c.changed()?;
                LResult::ZERO
            }
            WM_SETFONT => {
                c.set_font(HFont::from_wide(wp.wide()));
                c.changed()?;
                LResult::ZERO
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                c.press(lp.point())?;
                LResult::ZERO
            }
            WM_LBUTTONUP => {
                if let Some(i) = get!(c, Toolbar.pressed) {
                    c.release(i, lp.point())?;
                    c.notify_code(NM_RELEASEDCAPTURE)?;
                }
                LResult::ZERO
            }
            WM_RBUTTONUP => {
                let hit = c.button_at(lp.point());
                c.notify_button(NM_RCLICK, hit.as_ref().map(|(_, b)| b), lp.point())?;
                LResult::ZERO
            }
            WM_MOUSEMOVE => {
                c.mouse_move(lp.point())?;
                LResult::ZERO
            }
            WM_MOUSELEAVE => {
                if get!(c, Toolbar.pressed).is_none() {
                    c.set_hot(None, HICF_MOUSE)?;
                }
                LResult::ZERO
            }
            WM_CAPTURECHANGED => {
                if let Some(i) = get!(c, Toolbar.pressed)
                    && lp != LParam::window(c.window)
                {
                    set!(c, Toolbar.pressed, None);
                    c.show_pressed(i, false);
                }
                LResult::ZERO
            }
            WM_NOTIFY => {
                if !lp.is_zero() {
                    let nm = lp.ptr::<NmHdr>().read();
                    let code = nm.code as i32;
                    let asks = code == TTN_GETDISPINFOW || code == TTN_GETDISPINFOA;
                    if asks && Hwnd::new(nm.hwnd_from) == get!(c, Toolbar.tip).hwnd() {
                        return c.tip_text(m, code == TTN_GETDISPINFOA);
                    }
                }
                return c.forward(m);
            }
            TB_ENABLEBUTTON => c.set_state_bit(wp, tb::TBSTATE_ENABLED, lp)?,
            TB_CHECKBUTTON => c.set_state_bit(wp, tb::TBSTATE_CHECKED, lp)?,
            TB_PRESSBUTTON => c.set_state_bit(wp, tb::TBSTATE_PRESSED, lp)?,
            TB_HIDEBUTTON => c.set_state_bit(wp, tb::TBSTATE_HIDDEN, lp)?,
            TB_INDETERMINATE => c.set_state_bit(wp, tb::TBSTATE_INDETERMINATE, lp)?,
            TB_MARKBUTTON => c.set_state_bit(wp, tb::TBSTATE_MARKED, lp)?,
            TB_ISBUTTONENABLED => c.is_state(wp, tb::TBSTATE_ENABLED),
            TB_ISBUTTONCHECKED => c.is_state(wp, tb::TBSTATE_CHECKED),
            TB_ISBUTTONPRESSED => c.is_state(wp, tb::TBSTATE_PRESSED),
            TB_ISBUTTONHIDDEN => c.is_state(wp, tb::TBSTATE_HIDDEN),
            TB_ISBUTTONINDETERMINATE => c.is_state(wp, tb::TBSTATE_INDETERMINATE),
            TB_ISBUTTONHIGHLIGHTED => c.is_state(wp, tb::TBSTATE_MARKED),
            TB_SETSTATE => match c.named(wp) {
                Some(at) => {
                    c.set_state(at, lp.uint() as u8)?;
                    LResult::TRUE
                }
                None => LResult::ZERO,
            },
            TB_GETSTATE => LResult::signed(c.named(wp).map_or(-1, |at| at.read().state.into())),
            TB_ADDBITMAP if lp.is_zero() => index(None),
            TB_ADDBITMAP => LResult::signed(c.add_bitmap(wp.int().max(1), lp.ptr().read())?),
            TB_ADDBUTTONSA | TB_ADDBUTTONSW => c.insert(c.buttons().len(), i, lp.ptr(), m.id == TB_ADDBUTTONSA)?.into(),
            TB_INSERTBUTTONA | TB_INSERTBUTTONW => {
                let n = c.buttons().len();
                let i = usize::try_from(wp.int()).map_or(n, |i| i.min(n));
                c.insert(i, 1, lp.ptr(), m.id == TB_INSERTBUTTONA)?.into()
            }
            TB_DELETEBUTTON => c.delete(i)?.into(),
            TB_GETBUTTON => match button {
                Some(at) if !lp.is_zero() => {
                    lp.ptr().write(at.read().tbbutton());
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            TB_BUTTONCOUNT => LResult::number(c.buttons().len() as u64),
            TB_COMMANDTOINDEX => index(c.index_of(wp.uint())),
            TB_ADDSTRINGA | TB_ADDSTRINGW => {
                let first = c.add_strings(HModule::from_wide(wp.wide()), lp, m.id == TB_ADDSTRINGA);
                c.changed()?;
                index(first)
            }
            TB_GETITEMRECT | TB_GETRECT => {
                let at = if m.id == TB_GETRECT { c.named(wp) } else { button };
                let Some(button) = at.map(GuestPtr::read).filter(|b| !b.hidden()) else { return Ok(LResult::ZERO) };
                if !lp.is_zero() {
                    lp.ptr().write(button.rect);
                }
                LResult::TRUE
            }
            TB_GETITEMDROPDOWNRECT => match c.drop_rect(i) {
                Some(r) if !lp.is_zero() => {
                    lp.ptr().write(to_abi(r));
                    LResult::TRUE
                }
                _ => LResult::ZERO,
            },
            TB_BUTTONSTRUCTSIZE => {
                set!(c, Toolbar.button_struct, i);
                LResult::ZERO
            }
            TB_SETBUTTONSIZE => {
                set!(c, Toolbar.btn_size, Pair::given(lp));
                c.changed()?;
                LResult::TRUE
            }
            TB_SETBITMAPSIZE => {
                set!(c, Toolbar.bmp_size, Pair::given(lp));
                c.changed()?;
                LResult::TRUE
            }
            TB_GETBUTTONSIZE => {
                let (w, h) = c.metrics().button;
                LResult::pair(w, h)
            }
            TB_AUTOSIZE => {
                c.autosize()?;
                LResult::ZERO
            }
            TB_GETTOOLTIPS => LResult::window(get!(c, Toolbar.tip).hwnd()),
            TB_SETTOOLTIPS => {
                c.tools().clear();
                set!(c, Toolbar.tip, Tip::new(wp.to_window()));
                set!(c, Toolbar.own_tip, false);
                c.relayout()?;
                LResult::ZERO
            }
            TB_SETPARENT => LResult::window(c.notify_to(wp.to_window())),
            TB_SETROWS => {
                c.limited(2, b"TB_SETROWS");
                if !lp.is_zero() {
                    lp.ptr().write(to_abi(c.bounds()));
                }
                LResult::ZERO
            }
            TB_GETROWS => LResult::from(get!(c, Toolbar.rows).max(1)),
            TB_SETCMDID => {
                let Some(at) = button else { return Ok(LResult::ZERO) };
                field!(at, Button.id).set(lp.uint());
                c.relayout()?;
                LResult::TRUE
            }
            TB_CHANGEBITMAP => {
                let Some(at) = c.named(wp) else { return Ok(LResult::ZERO) };
                field!(at, Button.bitmap).set(lp.int());
                c.redraw_rect(at.read().rect());
                LResult::TRUE
            }
            TB_GETBITMAP => LResult::from(c.named(wp).map_or(0, |at| at.read().bitmap as u32)),
            TB_GETBUTTONTEXTA | TB_GETBUTTONTEXTW => {
                let Some(at) = c.named(wp) else { return Ok(index(None)) };
                let text = c.text(&at.read());
                let ansi = m.id == TB_GETBUTTONTEXTA;
                let to = Buffer { at: lp.ptr(), max: 0x7FFF, ansi };
                LResult::number(if lp.is_zero() { text.units(ansi) } else { text.put(to) } as u64)
            }
            TB_SETINDENT => {
                set!(c, Toolbar.indent, wp.int());
                c.changed()?;
                LResult::TRUE
            }
            TB_SETIMAGELIST | TB_SETHOTIMAGELIST | TB_SETDISABLEDIMAGELIST | TB_SETPRESSEDIMAGELIST => {
                let old = c.list(m.id).swap(HImageList::from_wide(lp.wide()));
                c.changed()?;
                LResult::number(old.wide())
            }
            TB_GETIMAGELIST | TB_GETHOTIMAGELIST | TB_GETDISABLEDIMAGELIST | TB_GETPRESSEDIMAGELIST => {
                LResult::number(c.list(m.id).get().wide())
            }
            TB_GETIMAGELISTCOUNT => (!get!(c, Toolbar.images).is_null()).into(),
            TB_SETSTYLE => {
                c.set_style(lp.uint());
                c.alive()?;
                c.changed()?;
                LResult::ZERO
            }
            TB_GETSTYLE => LResult::from(c.style()),
            TB_SETBUTTONWIDTH => {
                set!(c, Toolbar.button_width, lp.uint());
                LResult::TRUE
            }
            TB_SETMAXTEXTROWS => {
                set!(c, Toolbar.text_rows, Some(wp.uint()));
                c.changed()?;
                LResult::TRUE
            }
            TB_GETTEXTROWS => LResult::from(get!(c, Toolbar.text_rows).unwrap_or(1)),
            // E_NOINTERFACE.
            TB_GETOBJECT => LResult::from(0x8000_4002),
            TB_GETBUTTONINFOA | TB_GETBUTTONINFOW => {
                let i = c.info_button(wp, lp.ptr());
                if let Some(i) = i {
                    c.get_info(i, lp.ptr(), m.id == TB_GETBUTTONINFOA);
                }
                index(i)
            }
            TB_SETBUTTONINFOA | TB_SETBUTTONINFOW => {
                let Some(i) = c.info_button(wp, lp.ptr()) else { return Ok(LResult::ZERO) };
                c.set_info(i, lp.ptr(), m.id == TB_SETBUTTONINFOA)?;
                LResult::TRUE
            }
            TB_HITTEST if lp.is_zero() => index(None),
            TB_HITTEST => {
                let pt = lp.ptr::<Point>().read();
                // A button's index; a separator's index negated; -1 elsewhere
                // (Learn).
                match c.button_at((pt.x, pt.y)) {
                    Some((i, button)) if button.has(tb::BTNS_SEP) => LResult::signed(-(i as i32)),
                    hit => index(hit.map(|(i, _)| i)),
                }
            }
            TB_SETDRAWTEXTFLAGS => {
                let new = TextFlags { mask: wp.uint(), flags: lp.uint() & wp.uint() };
                LResult::from(field!(c.block, Toolbar.dt_flags).swap(new).flags)
            }
            TB_GETHOTITEM => index(get!(c, Toolbar.hot)),
            TB_SETHOTITEM | TB_SETHOTITEM2 => {
                let old = get!(c, Toolbar.hot);
                let new = usize::try_from(wp.int()).ok();
                let new = new.filter(|&i| c.buttons().get(i).is_some_and(|b| b.usable()));
                // The old one is the answer even if the toolbar ended meanwhile.
                let _ = c.set_hot(new, if m.id == TB_SETHOTITEM2 { lp.uint() } else { 0 });
                index(old)
            }
            TB_SETANCHORHIGHLIGHT => field!(c.block, Toolbar.anchor).swap(!wp.is_zero()).into(),
            TB_GETANCHORHIGHLIGHT => get!(c, Toolbar.anchor).into(),
            TB_MAPACCELERATORA | TB_MAPACCELERATORW => match c.accelerator(wp.low()) {
                Some(id) => {
                    if !lp.is_zero() {
                        lp.ptr().write(id);
                    }
                    LResult::TRUE
                }
                None => LResult::ZERO,
            },
            TB_GETINSERTMARK => {
                if !lp.is_zero() {
                    lp.ptr().write(get!(c, Toolbar.insert_mark).0);
                }
                LResult::ZERO
            }
            TB_SETINSERTMARK => {
                if !lp.is_zero() {
                    set!(c, Toolbar.insert_mark, InsertMark(lp.ptr().read()));
                }
                LResult::ZERO
            }
            TB_INSERTMARKHITTEST => LResult::ZERO,
            TB_SETINSERTMARKCOLOR => LResult::from(field!(c.block, Toolbar.insert_clr).swap(lp.uint())),
            TB_GETINSERTMARKCOLOR => LResult::from(get!(c, Toolbar.insert_clr)),
            TB_MOVEBUTTON => {
                let to = lp.wide() as usize;
                if button.is_none() || to >= c.buttons().len() {
                    return Ok(LResult::ZERO);
                }
                c.buttons().shift(i, to);
                c.changed()?;
                LResult::TRUE
            }
            TB_GETMAXSIZE | TB_GETIDEALSIZE => {
                if lp.is_zero() {
                    return Ok(LResult::ZERO);
                }
                let (cx, cy) = c.ideal_size();
                // Field stores: TB_GETIDEALSIZE writes the one it is asked for.
                let size: GuestPtr<Size> = lp.ptr();
                let ideal = m.id == TB_GETIDEALSIZE;
                if !ideal || wp.is_zero() {
                    field!(size, Size.cx).write(cx);
                }
                if !ideal || !wp.is_zero() {
                    field!(size, Size.cy).write(cy);
                }
                LResult::TRUE
            }
            TB_SETEXTENDEDSTYLE => {
                let old = get!(c, Toolbar.ex_style);
                let mask = if wp.is_zero() { u32::MAX } else { wp.uint() };
                set!(c, Toolbar.ex_style, (old & !mask) | (lp.uint() & mask));
                c.changed()?;
                LResult::from(old)
            }
            TB_GETEXTENDEDSTYLE => LResult::from(get!(c, Toolbar.ex_style)),
            TB_GETPADDING => {
                let (x, y) = c.padding();
                LResult::pair(x, y)
            }
            TB_SETPADDING => {
                let (x, y) = c.padding();
                set!(c, Toolbar.padding, Pair::given(lp));
                c.changed()?;
                LResult::pair(x, y)
            }
            TB_GETMETRICS | TB_SETMETRICS => {
                if !lp.is_zero() {
                    c.use_metrics(lp.ptr(), m.id == TB_SETMETRICS)?;
                }
                LResult::ZERO
            }
            TB_GETSTRINGA | TB_GETSTRINGW => {
                let Some(s) = c.strings().get(wp.high().into()) else { return Ok(index(None)) };
                let to = Buffer { at: lp.ptr(), max: wp.low().into(), ansi: m.id == TB_GETSTRINGA };
                LResult::number(if lp.is_zero() { s.get().chars().len() } else { s.get().put(to) } as u64)
            }
            TB_SETBOUNDINGSIZE | TB_SETLISTGAP => LResult::ZERO,
            TB_LOADIMAGES => {
                c.limited(4, b"TB_LOADIMAGES (the standard images)");
                LResult::ZERO
            }
            TB_REPLACEBITMAP => {
                c.limited(8, b"TB_REPLACEBITMAP");
                LResult::ZERO
            }
            TB_SAVERESTOREA | TB_SAVERESTOREW => {
                c.limited(16, b"TB_SAVERESTORE");
                LResult::ZERO
            }
            TB_CUSTOMIZE => {
                c.limited(32, b"TB_CUSTOMIZE (the customization dialog)");
                LResult::ZERO
            }
            CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => LResult::TRUE,
            WM_NCDESTROY | WM_GETFONT | WM_NOTIFYFORMAT | CCM_GETVERSION | CCM_SETWINDOWTHEME => c.default(m),
            _ => c.default_proc(m),
        })
    }
}
