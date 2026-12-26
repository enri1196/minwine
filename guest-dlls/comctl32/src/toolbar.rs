//! `ToolbarWindow32` (D440): buttons with images, labels, states and
//! styles, separators, drop-down buttons, check groups, image lists,
//! TB_ADDBITMAP and TB_ADDSTRING, the size messages, hot tracking, custom
//! draw, tooltips and the classic (flat or raised) look.

use crate::ctl::{self, *};
use crate::imagelist as il;
use crate::imports as im;
use controls::theme::Rect;
use controls::toolbar::{self as tb, Metrics};
use core::mem::size_of;
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use nt_types::abi::{
    self, NmHdr, NmTbCustomDraw, NmTbDispInfoW, NmTbGetInfoTipW, NmTbHotItem, NmToolTipsCreated, NmToolbarW,
    NmTtDispInfoW, Point, Size, TbAddBitmap, TbButton, TbButtonInfoW, TbInsertMark, TbMetrics,
};
use nt_types::{Ptr, SPtr};

/// "ToolbarWindow32".
pub(crate) const CLASS: [u16; 16] = [84, 111, 111, 108, 98, 97, 114, 87, 105, 110, 100, 111, 119, 51, 50, 0];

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

const TBCDRF_NOEDGES: u64 = 0x1_0000;
const TBCDRF_HILITEHOTTRACK: u64 = 0x2_0000;
const TBCDRF_NOOFFSET: u64 = 0x4_0000;
const TBCDRF_NOETCHEDEFFECT: u64 = 0x10_0000;
const TBCDRF_NOBACKGROUND: u64 = 0x40_0000;
const TBCDRF_USECDCOLORS: u64 = 0x80_0000;

const I_IMAGECALLBACK: i32 = -1;
const HINST_COMMCTRL: u64 = u64::MAX;

/// NMTBDISPINFO's TBNF_IMAGE and TBNF_DI_SETITEM.
const TBNF_IMAGE: u32 = 0x1;
const TBNF_DI_SETITEM: u32 = 0x1000_0000;

nt_types::abi_struct! {
    // Before, in slots after `S_FIRST` 4: `BUTTONS` + 0, `STRINGS` + 3 and
    // `TOOLS` + 6 (3 slots each), `S_BTNSIZE` + 9, `S_BMPSIZE` + 10,
    // `S_PADDING` + 11, `S_EXSTYLE` + 12, `S_IL` + 13, `S_IL_HOT` + 14,
    // `S_IL_DIS` + 15, `S_IL_PRESSED` + 16, `S_IL_OWN` + 17, `S_TIP` + 18,
    // `S_OWN_TIP` + 19, `S_HOT` + 20, `S_PRESSED` + 21, `S_ARROW` + 22,
    // `S_INDENT` + 23, `S_SPACING` + 24, `S_ROWS` + 25, `S_STRUCT` + 26,
    // `S_TEXTROWS` + 27, `S_DTFLAGS` + 28, `S_ANCHOR` + 29, `S_INSERTMARK` +
    // 30, `S_INSERTCLR` + 31, `S_BUTTONWIDTH` + 32, `S_BARPAD` + 33,
    // `S_NOTED` + 34, `S_SIZING` + 35 and `SLOTS` + 36.
    #[layout(size = 320, no_padding)]
    /// The toolbar's block (`ctl.rs`): [`ControlCommon`], then the toolbar's
    /// own fields in 8-byte slots as before. A program can reach it through
    /// the window's extra bytes, so its size stays (D688 rule 3). It is
    /// reached through `GuestPtr` projections and each field is read again
    /// where it is used (D688 rule 1): the notifications and NM_CUSTOMDRAW go
    /// to the parent, which may send messages back or destroy the toolbar.
    #[repr(C)]
    struct Toolbar {
        common: ControlCommon = 0,
        /// The buttons ([`Button`]).
        buttons: ItemSlots = 32,
        /// TB_ADDSTRING's strings: heap copies ([`ctl::dup`]).
        strings: ItemSlots = 56,
        /// The tooltip's tools: their command ids.
        tools: ItemSlots = 80,
        btn_size: u64 = 104,
        bmp_size: u64 = 112,
        padding: u64 = 120,
        ex_style: u64 = 128,
        il: u64 = 136,
        il_hot: u64 = 144,
        il_dis: u64 = 152,
        il_pressed: u64 = 160,
        /// The image list TB_ADDBITMAP made (destroyed with the toolbar).
        il_own: u64 = 168,
        tip: u64 = 176,
        own_tip: u64 = 184,
        /// The hot button as i64 (-1: none).
        hot: u64 = 192,
        /// The button the left button went down on, index + 1, and whether its
        /// arrow part.
        pressed: u64 = 200,
        arrow: u64 = 208,
        indent: u64 = 216,
        spacing: u64 = 224,
        rows: u64 = 232,
        /// TB_BUTTONSTRUCTSIZE (0: TBBUTTON's).
        button_struct: u64 = 240,
        /// TB_SETMAXTEXTROWS + 1 (0: the default, one row).
        text_rows: u64 = 248,
        /// TB_SETDRAWTEXTFLAGS: the mask in the high half, the flags in the low.
        dt_flags: u64 = 256,
        anchor: u64 = 264,
        insert_mark: u64 = 272,
        insert_clr: u64 = 280,
        button_width: u64 = 288,
        bar_pad: u64 = 296,
        noted: u64 = 304,
        /// TB_AUTOSIZE is under way (its own WM_SIZE does not size again).
        sizing: u64 = 312,
    }
}

type Block = GuestPtr<Toolbar>;

/// Field `$f` of block `$b`; 0 without a block (as `ctl::get`).
macro_rules! get {
    ($b:expr, $f:ident) => {{
        let b: Block = $b;
        if b.is_null() { 0 } else { field!(b, Toolbar.$f).read() }
    }};
}

/// Set field `$f` of block `$b`; nothing without a block (as `ctl::set`).
macro_rules! set {
    ($b:expr, $f:ident, $v:expr) => {{
        let b: Block = $b;
        let v: u64 = $v;
        if !b.is_null() {
            field!(b, Toolbar.$f).write(v);
        }
    }};
}

/// Field `f` (a projection of block `b`, chosen at run time); 0 without a
/// block, as [`get!`].
fn get_at(b: Block, f: GuestPtr<u64>) -> u64 {
    if b.is_null() { 0 } else { f.read() }
}

/// Set field `f` of block `b`; nothing without a block, as [`set!`].
fn set_at(b: Block, f: GuestPtr<u64>, v: u64) {
    if !b.is_null() {
        f.write(v);
    }
}

nt_types::abi_struct! {
    // Before: `B_BITMAP` 0, `B_ID` 4, `B_STATE` 8, `B_STYLE` 9, `B_DATA` 16,
    // `B_STRING` 24, `B_TEXT` 32, `B_CX` 40, `B_RECT` 44 and `BUTTON` 64.
    #[layout(size = 64, no_padding)]
    /// A button (64 bytes): an item of the buttons' items block, which is
    /// comctl32's own. Its first 32 bytes are TBBUTTON's layout, of which the
    /// reserved bytes are never written (zero); [`tbbutton`] gives a program
    /// the TBBUTTON with them zero, as before.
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
        data: u64 = 16,
        /// iString as given: a string pool index, or a string ([`Button::text`]
        /// keeps a copy).
        string: u64 = 24,
        /// The button's own text (a copy), else 0 and the string pool's.
        text: u64 = 32,
        /// TBBUTTONINFO's cx (0: none).
        cx: u32 = 40,
        rect: abi::Rect = 44,
        /// Never written: zero.
        _pad: u32 = 60,
    }
}

type At = GuestPtr<Button>;

fn block(h: u64) -> Block {
    Block::new(ctl::block(h))
}

/// The buttons (of a block there is: an index the caller checked).
fn buttons(b: Block) -> Items<Button> {
    Items::new(field!(b, Toolbar.buttons))
}

/// How many buttons there are; 0 without a block.
fn count(b: Block) -> usize {
    if b.is_null() { 0 } else { buttons(b).len() }
}

/// The string pool (of a block there is).
fn strings(b: Block) -> Items<u64> {
    Items::new(field!(b, Toolbar.strings))
}

/// How many strings the pool has; 0 without a block.
fn string_count(b: Block) -> usize {
    if b.is_null() { 0 } else { strings(b).len() }
}

/// The tooltip's tools (of a block there is).
fn tools(b: Block) -> Items<u64> {
    Items::new(field!(b, Toolbar.tools))
}

fn pair(v: u64, default: (i32, i32)) -> (i32, i32) {
    if v == 0 { default } else { (v as u16 as i16 as i32, (v >> 16) as u16 as i16 as i32) }
}

fn state(at: At) -> u8 {
    field!(at, Button.state).read()
}

fn set_state(at: At, v: u8) {
    field!(at, Button.state).write(v);
}

fn bstyle(at: At) -> u8 {
    field!(at, Button.style).read()
}

/// The button's command id.
fn cmd(at: At) -> u32 {
    field!(at, Button.id).read()
}

fn data(at: At) -> u64 {
    field!(at, Button.data).read()
}

fn rect(b: Block, i: usize) -> Rect {
    ctl::read_rect(field!(buttons(b).at(i), Button.rect).addr())
}

fn abi_rect(r: Rect) -> abi::Rect {
    abi::Rect { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

/// The TBBUTTON of button `at`, as TB_GETBUTTON and NMTOOLBAR give it: its
/// fields, the reserved bytes zero.
fn tbbutton(at: At) -> TbButton {
    TbButton {
        bitmap: field!(at, Button.bitmap).read(),
        id_command: cmd(at) as i32,
        state: state(at),
        style: bstyle(at),
        reserved: Default::default(),
        data: nt_types::narrow(data(at)),
        string: nt_types::narrow(field!(at, Button.string).read()),
    }
}

/// Button `i`'s text: its own, or the string pool's entry iString.
fn text(b: Block, i: usize) -> u64 {
    let at = buttons(b).at(i);
    let own = field!(at, Button.text).read();
    if own != 0 {
        return own;
    }
    let s = field!(at, Button.string).read() as i64;
    let pool = strings(b);
    if s >= 0 && (s as usize) < pool.len() { pool.at(s as usize).read() } else { 0 }
}

fn bitmap_size(b: Block) -> (i32, i32) {
    let l = get!(b, il);
    if l != 0 {
        let (mut cx, mut cy) = (0i32, 0i32);
        if il::ImageList_GetIconSize(
            nt_types::narrow(l),
            nt_types::narrow(ptr::addr_of(&mut cx)),
            nt_types::narrow(ptr::addr_of(&mut cy)),
        ) != 0
        {
            return (cx, cy);
        }
    }
    pair(get!(b, bmp_size), tb::BITMAP_SIZE)
}

fn labels_on(b: Block) -> bool {
    get!(b, text_rows) != 1
}

/// The widest label shown and the text height.
fn label_size(h: u64, b: Block, m: &Metrics) -> (i32, i32) {
    if !labels_on(b) {
        return (0, 0);
    }
    let font = ctl::font(b.addr());
    let mut w = 0;
    for i in 0..count(b) {
        let bt = button_of(h, b, i, false);
        if tb::shows_text(m, &tb::Button { text: 1, ..bt }) {
            let s = text(b, i);
            w = w.max(ctl::extent(h, font, s, ctl::len(s)).0);
        }
    }
    if w == 0 { (0, 0) } else { (w, ctl::font_height(h, font)) }
}

/// Button `i` as the layout sees it (`measure`: its label's width).
fn button_of(h: u64, b: Block, i: usize, measure: bool) -> tb::Button {
    let at = buttons(b).at(i);
    let s = text(b, i);
    let w = if measure && labels_on(b) && ctl::len(s) > 0 {
        ctl::extent(h, ctl::font(b.addr()), s, ctl::len(s)).0.max(1)
    } else {
        0
    };
    tb::Button {
        style: bstyle(at),
        state: state(at),
        bitmap: field!(at, Button.bitmap).read(),
        cx: field!(at, Button.cx).read() as i32,
        text: w,
    }
}

fn metrics(h: u64, b: Block) -> Metrics {
    let mut m = Metrics {
        width: ctl::client(h).width(),
        style: ctl::style(h),
        ex_style: get!(b, ex_style) as u32,
        button: (0, 0),
        bitmap: bitmap_size(b),
        padding: pair(get!(b, padding), tb::PADDING),
        indent: get!(b, indent) as i32,
        spacing: pair(get!(b, spacing), (0, 0)),
        labels: labels_on(b),
    };
    let label = label_size(h, b, &m);
    m.button = tb::button_size(
        pair(get!(b, btn_size), tb::BUTTON_SIZE),
        m.bitmap,
        m.padding,
        m.style & tb::TBSTYLE_LIST != 0,
        label,
    );
    m
}

/// Lay the buttons out again, and the tooltip's tools (one a shown
/// button, its id the command id).
fn relayout(h: u64, b: Block) {
    let m = metrics(h, b);
    let (rows, _, _) = tb::layout(&m, count(b), &|i| button_of(h, b, i, true), &mut |i, r| {
        ctl::write_rect(field!(buttons(b).at(i), Button.rect).addr(), r)
    });
    set!(b, rows, u64::from(rows));
    let tip = get!(b, tip);
    if tip != 0 {
        let t = tools(b);
        for k in 0..t.len() {
            ctl::del_tool(tip, h, t.at(k).read());
        }
        t.clear();
        let a = buttons(b);
        for i in 0..a.len() {
            let at = a.at(i);
            if bstyle(at) & tb::BTNS_SEP != 0 || state(at) & tb::TBSTATE_HIDDEN != 0 {
                continue;
            }
            let id = u64::from(cmd(at));
            ctl::set_tool(tip, h, id, rect(b, i), true);
            if let Some(p) = t.insert(t.len()) {
                p.write(id);
            }
        }
    }
}

fn changed(h: u64, b: Block) {
    relayout(h, b);
    ctl::redraw(h);
}

fn index_of(b: Block, id: u64) -> Option<usize> {
    (0..count(b)).find(|&i| cmd(buttons(b).at(i)) == id as u32)
}

/// TB_AUTOSIZE: unless CCS_NORESIZE, the height of the rows and, unless
/// CCS_NOPARENTALIGN, the parent's width at its top or bottom (Learn,
/// "Common Control Styles").
fn autosize(h: u64, b: Block) {
    if get!(b, sizing) != 0 {
        return;
    }
    set!(b, sizing, 1);
    fit(h, b);
    set!(b, sizing, 0);
}

fn fit(h: u64, b: Block) {
    relayout(h, b);
    let style = ctl::style(h);
    if style & tb::CCS_NORESIZE != 0 {
        return;
    }
    let m = metrics(h, b);
    let ch = tb::height(&m, get!(b, rows) as u32);
    let mut r = [0i32, 0, 0, ch];
    im::AdjustWindowRectEx(ptr::addr_of(&mut r), style, 0, im::GetWindowLongW(h, GWL_EXSTYLE));
    let wh = r[3] - r[1];
    let parent = im::GetParent(h);
    if style & tb::CCS_NOPARENTALIGN != 0 || parent == 0 {
        let mut w = [0i32; 4];
        im::GetWindowRect(h, ptr::addr_of(&mut w));
        // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
        im::SetWindowPos(h, 0, 0, 0, w[2] - w[0], wh, 0x2 | 0x4 | 0x10);
    } else {
        let pc = ctl::client(parent);
        let y = if style & 3 == 3 { pc.b - wh } else { 0 };
        im::SetWindowPos(h, 0, 0, y, pc.width(), wh, 0x4 | 0x10);
    }
    relayout(h, b);
}

// ------------------------------------------------------------ buttons in and out

/// The program's TBBUTTON at `p` into the new button at `at`: its fields
/// (not the reserved bytes), as before.
fn read_tbbutton(at: At, p: GuestPtr<TbButton>, ansi: bool) {
    let t = p.read();
    field!(at, Button.bitmap).write(t.bitmap);
    field!(at, Button.id).write(t.id_command as u32);
    set_state(at, t.state);
    field!(at, Button.style).write(t.style);
    field!(at, Button.data).write(nt_types::wide(t.data));
    let s = t.string;
    field!(at, Button.string).write(nt_types::wide(s));
    // A pointer rather than an index: the button keeps a copy.
    if s > 0xFFFF && s as i64 > 0 {
        field!(at, Button.text).write(ctl::dup(nt_types::wide(s), ansi));
    }
}

/// The stride of a program's TBBUTTON array (TB_BUTTONSTRUCTSIZE).
fn struct_size(b: Block) -> u64 {
    match get!(b, button_struct) {
        0 => size_of::<TbButton>() as u64,
        n => n,
    }
}

fn insert(h: u64, b: Block, at_index: usize, n: usize, array: u64, ansi: bool) -> u64 {
    if array == 0 {
        return 0;
    }
    let a = buttons(b);
    let size = struct_size(b) as usize;
    for k in 0..n {
        let Some(at) = a.insert(at_index + k) else { return 0 };
        read_tbbutton(at, GuestPtr::<u8>::new(array).add(size * k).cast(), ansi);
    }
    // The hot and pressed indexes move.
    let hot = get!(b, hot) as i64;
    if hot >= at_index as i64 {
        set!(b, hot, (hot + n as i64) as u64);
    }
    set!(b, pressed, 0);
    changed(h, b);
    1
}

fn delete(h: u64, b: Block, i: usize) -> u64 {
    if i >= count(b) {
        return 0;
    }
    let a = buttons(b);
    // TBN_DELETINGBUTTON is not sent (D440); the button's copy goes.
    ctl::free_text(field!(a.at(i), Button.text).read());
    a.remove(i);
    set!(b, hot, u64::MAX);
    set!(b, pressed, 0);
    changed(h, b);
    1
}

/// TB_ADDSTRING: a resource string (its first character separates the
/// strings), or a list of strings ending with an empty one; the index of
/// the first (Learn).
fn add_strings(b: Block, inst: u64, p: u64, ansi: bool) -> u64 {
    let first = string_count(b) as u64;
    if inst != 0 {
        let mut buf = [0u16; 1024];
        let n = im::LoadStringW(inst, p as u32, buf.as_mut_ptr() as u64, 1024);
        if n <= 1 {
            return u64::MAX;
        }
        let n = n as usize;
        let sep = buf[0];
        let mut start = 1;
        let pool = strings(b);
        for k in 1..=n {
            if k == n || buf[k] == sep {
                let mut piece = [0u16; 1024];
                piece[..k - start].copy_from_slice(&buf[start..k]);
                if let Some(at) = pool.insert(pool.len()) {
                    at.write(ctl::dup(piece.as_ptr() as u64, false));
                }
                start = k + 1;
            }
        }
        return first;
    }
    if p == 0 {
        return u64::MAX;
    }
    let pool = strings(b);
    let mut s = p;
    loop {
        let (n, unit) = if ansi { (ptr::strlen(s), 1) } else { (ptr::wcslen(s), 2) };
        if n == 0 {
            break;
        }
        if let Some(at) = pool.insert(pool.len()) {
            at.write(ctl::dup(s, ansi));
        }
        s += unit * (n as u64 + 1);
    }
    first
}

/// TB_ADDBITMAP: images from a bitmap handle (hInst NULL, nID the
/// HBITMAP) into the toolbar's own image list; the index of the first.
fn add_bitmap(h: u64, b: Block, count: u64, p: u64) -> u64 {
    if p == 0 {
        return u64::MAX;
    }
    let TbAddBitmap { hinst: inst, id } = GuestPtr::<TbAddBitmap>::new(p).read();
    if inst != 0 {
        // HINST_COMMCTRL's standard bitmaps and a module's bitmap resource
        // are not drawn (D440).
        if get!(b, noted) & 1 == 0 {
            set!(b, noted, get!(b, noted) | 1);
            let what: &[u8] = if inst == nt_types::narrow(HINST_COMMCTRL) {
                b"the standard bitmaps (HINST_COMMCTRL)"
            } else {
                b"a bitmap resource"
            };
            crate::log(&[b"comctl32: toolbar TB_ADDBITMAP of ", what, b" adds blank images (D440)"]);
        }
    }
    let (bw, bh) = bitmap_size(b);
    let mut list = get!(b, il_own);
    if list == 0 {
        list = il::ImageList_Create(bw, bh, 0x20 | 0x1, 8, 8);
        set!(b, il_own, list);
        if get!(b, il) == 0 {
            set!(b, il, list);
        }
    }
    let first = il::ImageList_GetImageCount(nt_types::narrow(list)).max(0) as u64;
    if inst == 0 && id != 0 {
        il::ImageList_AddMasked(nt_types::narrow(list), id, 0xC0C0C0);
    } else {
        // Blank images keep the indexes the program counts on.
        let blank = im::CreateBitmap(bw * count.max(1) as i32, bh, 1, 32, 0);
        il::ImageList_Add(nt_types::narrow(list), nt_types::narrow(blank), 0);
        im::DeleteObject(blank);
    }
    changed(h, b);
    first
}

fn set_state_bit(h: u64, b: Block, id: u64, bit: u8, on: bool) -> u64 {
    let Some(i) = index_of(b, id) else { return 0 };
    let at = buttons(b).at(i);
    let old = state(at);
    let new = if on { old | bit } else { old & !bit };
    // Checking a button of a check group unchecks its group's others.
    if bit == tb::TBSTATE_CHECKED && on && bstyle(at) & tb::BTNS_GROUP != 0 {
        uncheck_group(b, i);
    }
    set_state(at, new);
    if (old ^ new) & tb::TBSTATE_HIDDEN != 0 {
        changed(h, b);
    } else {
        ctl::redraw_rect(h, rect(b, i));
    }
    1
}

/// The group of check button `i` (adjacent BTNS_GROUP buttons): every
/// other button unchecked.
fn uncheck_group(b: Block, i: usize) {
    let a = buttons(b);
    let in_group = |k: usize| bstyle(a.at(k)) & tb::BTNS_GROUP != 0 && bstyle(a.at(k)) & tb::BTNS_SEP == 0;
    let mut lo = i;
    while lo > 0 && in_group(lo - 1) {
        lo -= 1;
    }
    let mut hi = i;
    while hi + 1 < a.len() && in_group(hi + 1) {
        hi += 1;
    }
    for k in (lo..=hi).filter(|&k| k != i) {
        let at = a.at(k);
        set_state(at, state(at) & !tb::TBSTATE_CHECKED);
    }
}

fn is_state(b: Block, id: u64, bit: u8) -> u64 {
    match index_of(b, id) {
        Some(i) => u64::from(state(buttons(b).at(i)) & bit != 0),
        None => 0,
    }
}

type Info = GuestPtr<TbButtonInfoW>;

/// TBBUTTONINFO's button: by index under TBIF_BYINDEX, else by command.
fn info_index(b: Block, wp: u64, p: Info) -> Option<usize> {
    if p.is_null() || field!(p, TbButtonInfoW.cb_size).read() < size_of::<TbButtonInfoW>() as u32 {
        return None;
    }
    let mask = field!(p, TbButtonInfoW.mask).read();
    if mask & TBIF_BYINDEX != 0 { ((wp as usize) < count(b)).then_some(wp as usize) } else { index_of(b, wp) }
}

/// The fields the mask names, each its own store as before (D688 rule
/// 10).
fn get_info(b: Block, i: usize, p: Info, ansi: bool) {
    let at = buttons(b).at(i);
    let mask = field!(p, TbButtonInfoW.mask).read();
    if mask & TBIF_COMMAND != 0 {
        field!(p, TbButtonInfoW.id_command).write(cmd(at) as i32);
    }
    if mask & TBIF_IMAGE != 0 {
        field!(p, TbButtonInfoW.image).write(field!(at, Button.bitmap).read());
    }
    if mask & TBIF_STATE != 0 {
        field!(p, TbButtonInfoW.state).write(state(at));
    }
    if mask & TBIF_STYLE != 0 {
        field!(p, TbButtonInfoW.style).write(bstyle(at));
    }
    if mask & TBIF_SIZE != 0 {
        field!(p, TbButtonInfoW.cx).write(rect(b, i).width() as u16);
    }
    if mask & TBIF_LPARAM != 0 {
        field!(p, TbButtonInfoW.lparam).write(nt_types::narrow(data(at)));
    }
    if mask & TBIF_TEXT != 0 {
        ctl::put(
            nt_types::wide(field!(p, TbButtonInfoW.text).read()),
            field!(p, TbButtonInfoW.cch_text).read(),
            text(b, i),
            ansi,
        );
    }
}

fn set_info(h: u64, b: Block, i: usize, p: Info, ansi: bool) {
    let at = buttons(b).at(i);
    let mask = field!(p, TbButtonInfoW.mask).read();
    if mask & TBIF_COMMAND != 0 {
        field!(at, Button.id).write(field!(p, TbButtonInfoW.id_command).read() as u32);
    }
    if mask & TBIF_IMAGE != 0 {
        field!(at, Button.bitmap).write(field!(p, TbButtonInfoW.image).read());
    }
    if mask & TBIF_STATE != 0 {
        set_state(at, field!(p, TbButtonInfoW.state).read());
    }
    if mask & TBIF_STYLE != 0 {
        field!(at, Button.style).write(field!(p, TbButtonInfoW.style).read());
    }
    if mask & TBIF_SIZE != 0 {
        field!(at, Button.cx).write(u32::from(field!(p, TbButtonInfoW.cx).read()));
    }
    if mask & TBIF_LPARAM != 0 {
        field!(at, Button.data).write(nt_types::wide(field!(p, TbButtonInfoW.lparam).read()));
    }
    if mask & TBIF_TEXT != 0 {
        ctl::free_text(field!(at, Button.text).read());
        field!(at, Button.text).write(ctl::dup(nt_types::wide(field!(p, TbButtonInfoW.text).read()), ansi));
    }
    changed(h, b);
}

// ------------------------------------------------------------ drawing

fn custom_state(b: Block, i: usize, at: At) -> u32 {
    let s = state(at);
    let mut v = 0;
    if s & tb::TBSTATE_CHECKED != 0 {
        v |= CDIS_CHECKED;
    }
    if s & tb::TBSTATE_PRESSED != 0 {
        v |= CDIS_SELECTED;
    }
    if s & tb::TBSTATE_ENABLED == 0 {
        v |= CDIS_DISABLED;
    }
    if s & tb::TBSTATE_INDETERMINATE != 0 {
        v |= CDIS_INDETERMINATE;
    }
    if s & tb::TBSTATE_MARKED != 0 {
        v |= CDIS_MARKED;
    }
    if get!(b, hot) == i as u64 {
        v |= CDIS_HOT;
    }
    v
}

/// The image index of button `i`: its iBitmap, or what TBN_GETDISPINFO
/// answers for I_IMAGECALLBACK.
fn image_of(h: u64, b: Block, i: usize) -> i32 {
    let at = buttons(b).at(i);
    let img = field!(at, Button.bitmap).read();
    if img != I_IMAGECALLBACK {
        return img;
    }
    let mut nm = NmTbDispInfoW {
        mask: TBNF_IMAGE,
        id_command: cmd(at) as i32,
        lparam: nt_types::narrow(data(at)),
        image: -1,
        ..Default::default()
    };
    let p = GuestPtr::of(&mut nm);
    ctl::notify(h, p.addr(), TBN_GETDISPINFOW);
    let got = field!(p, NmTbDispInfoW.image).read();
    // The button found again: the parent may have added or removed
    // buttons while it answered, moving them.
    if field!(p, NmTbDispInfoW.mask).read() & TBNF_DI_SETITEM != 0 && i < count(b) {
        field!(buttons(b).at(i), Button.bitmap).write(got);
    }
    got
}

type Cd = GuestPtr<NmTbCustomDraw>;

fn draw_button(h: u64, b: Block, hdc: u64, m: &Metrics, i: usize, nm: Cd, item_draw: bool) {
    let at = buttons(b).at(i);
    let r = rect(b, i);
    let (s, st) = (state(at), bstyle(at));
    if s & tb::TBSTATE_HIDDEN != 0 || r.is_empty() {
        return;
    }
    let flat = m.style & tb::TBSTYLE_FLAT != 0;
    if st & tb::BTNS_SEP != 0 {
        if flat {
            let x = r.l + r.width() / 2 - 1;
            ctl::line(hdc, x, r.t + 1, x, r.b - 1, COLOR_BTNSHADOW);
            ctl::line(hdc, x + 1, r.t + 1, x + 1, r.b - 1, COLOR_BTNHIGHLIGHT);
        }
        return;
    }
    let cstate = custom_state(b, i, at);
    let (id0, data0) = (cmd(at), data(at));
    // NMTBCUSTOMDRAW's colours, filled with the defaults first: field
    // stores, the rest keeping what the stage before left (D688 rule 10).
    field!(nm, NmTbCustomDraw.clr_text).write(im::GetSysColor(COLOR_BTNTEXT));
    field!(nm, NmTbCustomDraw.clr_text_highlight).write(im::GetSysColor(COLOR_HIGHLIGHTTEXT));
    field!(nm, NmTbCustomDraw.clr_btn_face).write(im::GetSysColor(COLOR_BTNFACE));
    field!(nm, NmTbCustomDraw.clr_btn_highlight).write(im::GetSysColor(COLOR_BTNHIGHLIGHT));
    field!(nm, NmTbCustomDraw.clr_highlight_hot_track).write(im::GetSysColor(COLOR_HIGHLIGHT));
    field!(nm, NmTbCustomDraw.string_bk_mode).write(TRANSPARENT);
    let mut answer = 0;
    if item_draw {
        answer = ctl::custom_draw(h, nm.addr(), CDDS_ITEM | CDDS_PREPAINT, hdc, r, u64::from(id0), cstate, data0);
        if answer & CDRF_SKIPDEFAULT != 0 {
            return;
        }
    }
    let enabled = s & tb::TBSTATE_ENABLED != 0;
    let pressed = s & tb::TBSTATE_PRESSED != 0;
    let checked = s & tb::TBSTATE_CHECKED != 0;
    let hot = cstate & CDIS_HOT != 0 && enabled;
    let bt = button_of(h, b, i, true);
    let split = tb::split_arrow(m, &bt);
    let face = if split { Rect { r: r.r - tb::DROPDOWN, ..r } } else { r };
    if answer & TBCDRF_USECDCOLORS != 0 && answer & TBCDRF_NOBACKGROUND == 0 {
        let c = if hot && answer & TBCDRF_HILITEHOTTRACK != 0 {
            field!(nm, NmTbCustomDraw.clr_highlight_hot_track).read()
        } else {
            field!(nm, NmTbCustomDraw.clr_btn_face).read()
        };
        ctl::fill_rgb(hdc, r, c);
    } else if checked && !pressed && !hot && answer & TBCDRF_NOBACKGROUND == 0 {
        ctl::fill(hdc, face, 22);
    }
    if answer & TBCDRF_NOEDGES == 0 {
        if pressed && !(split && get!(b, arrow) != 0) || checked {
            ctl::edge(hdc, face, if flat { BDR_SUNKENOUTER } else { EDGE_SUNKEN }, BF_RECT);
        } else if !flat {
            ctl::edge(hdc, face, EDGE_RAISED, BF_RECT | BF_SOFT);
        } else if hot {
            ctl::edge(hdc, face, 0x4, BF_RECT);
        }
        if split {
            let arrow = tb::arrow_part(r);
            let down = pressed && get!(b, arrow) != 0;
            if down {
                ctl::edge(hdc, arrow, if flat { BDR_SUNKENOUTER } else { EDGE_SUNKEN }, BF_RECT);
            } else if !flat {
                ctl::edge(hdc, arrow, EDGE_RAISED, BF_RECT | BF_SOFT);
            } else if hot {
                ctl::edge(hdc, arrow, 0x4, BF_RECT);
            }
        }
    }
    let offset = (pressed || checked) && answer & TBCDRF_NOOFFSET == 0;
    let content_r = if st & tb::BTNS_WHOLEDROPDOWN != 0 { Rect { r: r.r - tb::DROPDOWN, ..r } } else { face };
    let shows = tb::shows_text(m, &bt);
    let font = ctl::font(b.addr());
    let text_h = if shows { ctl::font_height(h, font) } else { 0 };
    let (img_r, text_r) = tb::content(m, content_r, shows, text_h, offset);
    let img = image_of(h, b, i);
    if img >= 0 {
        let list = if !enabled && get!(b, il_dis) != 0 {
            get!(b, il_dis)
        } else if pressed && get!(b, il_pressed) != 0 {
            get!(b, il_pressed)
        } else if hot && get!(b, il_hot) != 0 {
            get!(b, il_hot)
        } else {
            get!(b, il)
        };
        if list != 0 {
            il::ImageList_Draw(nt_types::narrow(list), img & 0xFFFF, nt_types::narrow(hdc), img_r.l, img_r.t, 1);
        }
    }
    if shows {
        let s = text(b, i);
        let mut format = DT_SINGLELINE | DT_END_ELLIPSIS;
        format |= if m.style & tb::TBSTYLE_LIST != 0 { DT_VCENTER } else { DT_CENTER };
        if st & tb::BTNS_NOPREFIX != 0 {
            format |= DT_NOPREFIX;
        }
        let dt = get!(b, dt_flags);
        let mask = (dt >> 32) as u32;
        format = (format & !mask) | (dt as u32 & mask);
        if enabled {
            let c = if hot && answer & TBCDRF_HILITEHOTTRACK != 0 {
                field!(nm, NmTbCustomDraw.clr_text_highlight).read()
            } else {
                field!(nm, NmTbCustomDraw.clr_text).read()
            };
            ctl::text(hdc, text_r, s, ctl::len(s), format, c);
        } else if answer & TBCDRF_NOETCHEDEFFECT != 0 {
            ctl::text(hdc, text_r, s, ctl::len(s), format, im::GetSysColor(COLOR_GRAYTEXT));
        } else {
            ctl::text_disabled(hdc, text_r, s, ctl::len(s), format);
        }
    }
    let ink = if enabled { COLOR_BTNTEXT } else { COLOR_GRAYTEXT };
    if split {
        let a = tb::arrow_part(r);
        let d = i32::from(pressed && get!(b, arrow) != 0);
        ctl::down_arrow(hdc, a.l + a.width() / 2 + d, a.t + a.height() / 2 + d, ink);
    } else if st & tb::BTNS_WHOLEDROPDOWN != 0 {
        ctl::down_arrow(hdc, r.r - tb::DROPDOWN / 2, r.t + r.height() / 2, ink);
    }
    if answer & CDRF_NOTIFYPOSTPAINT != 0 {
        // The button found again by its index: the item stage and
        // TBN_GETDISPINFO went to the parent, which may have moved or
        // removed buttons (before, the address from before them was read).
        let (id, data) = buttons(b).get(i).map_or((id0, data0), |bt| (bt.id, bt.data));
        ctl::custom_draw(h, nm.addr(), CDDS_ITEM | CDDS_POSTPAINT, hdc, r, u64::from(id), cstate, data);
    }
}

fn paint(h: u64, b: Block, hdc: u64) {
    let m = metrics(h, b);
    let c = ctl::client(h);
    let mut nm = NmTbCustomDraw::default();
    let p = GuestPtr::of(&mut nm);
    let first = ctl::custom_draw(h, p.addr(), CDDS_PREPAINT, hdc, c, 0, 0, 0);
    if first & CDRF_SKIPDEFAULT != 0 {
        return;
    }
    let old = im::SelectObject(hdc, ctl::font(b.addr()));
    if m.style & tb::CCS_NODIVIDER == 0 {
        ctl::line(hdc, 0, 0, c.r, 0, COLOR_BTNSHADOW);
        ctl::line(hdc, 0, 1, c.r, 1, COLOR_BTNHIGHLIGHT);
    }
    for i in 0..count(b) {
        draw_button(h, b, hdc, &m, i, p, first & CDRF_NOTIFYITEMDRAW != 0);
    }
    if first & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(h, p.addr(), CDDS_POSTPAINT, hdc, c, 0, 0, 0);
    }
    im::SelectObject(hdc, old);
}

/// WM_ERASEBKGND: TBSTYLE_CUSTOMERASE's CDDS_PREERASE first; the
/// parent's background under TBSTYLE_TRANSPARENT, else the button face.
fn erase(h: u64, b: Block, hdc: u64) -> u64 {
    let c = ctl::client(h);
    let style = ctl::style(h);
    let mut nm = NmTbCustomDraw::default();
    let p = GuestPtr::of(&mut nm).addr();
    let mut answer = 0;
    if style & tb::TBSTYLE_CUSTOMERASE != 0 {
        answer = ctl::custom_draw(h, p, CDDS_PREERASE, hdc, c, 0, 0, 0);
    }
    if answer & CDRF_SKIPDEFAULT == 0 {
        if style & tb::TBSTYLE_TRANSPARENT != 0 {
            ctl::parent_background(h, hdc);
        } else {
            ctl::fill(hdc, c, COLOR_BTNFACE);
        }
    }
    if answer & CDRF_NOTIFYPOSTERASE != 0 {
        ctl::custom_draw(h, p, CDDS_POSTERASE, hdc, c, 0, 0, 0);
    }
    let _ = b;
    1
}

// ------------------------------------------------------------ input

/// The shown, enabled, non-separator button at a point.
fn button_at(b: Block, x: i32, y: i32) -> Option<usize> {
    (0..count(b)).find(|&i| {
        let at = buttons(b).at(i);
        state(at) & tb::TBSTATE_HIDDEN == 0 && controls::tabs::contains(rect(b, i), x, y)
    })
}

fn usable(b: Block, i: usize) -> bool {
    let at = buttons(b).at(i);
    bstyle(at) & tb::BTNS_SEP == 0 && state(at) & tb::TBSTATE_ENABLED != 0
}

fn set_hot(h: u64, b: Block, new: i64, flags: u32) {
    let old = get!(b, hot) as i64;
    if old == new {
        return;
    }
    // NMTBHOTITEM: idOld, idNew, dwFlags; nonzero keeps the old one.
    let id = |i: i64| if i >= 0 && (i as usize) < count(b) { cmd(buttons(b).at(i as usize)) } else { 0 };
    let mut nm = NmTbHotItem {
        id_old: id(old) as i32,
        id_new: id(new) as i32,
        flags: flags | if new < 0 { 0x20 } else { 0 },
        ..Default::default()
    };
    if ctl::notify(h, GuestPtr::of(&mut nm).addr(), TBN_HOTITEMCHANGE) != 0 {
        return;
    }
    set!(b, hot, new as u64);
    for i in [old, new] {
        if i >= 0 && (i as usize) < count(b) {
            ctl::redraw_rect(h, rect(b, i as usize));
        }
    }
}

/// TBN_DROPDOWN for button `i`; the answer (TBDDRET_*). The NMTOOLBAR has
/// the button's TBBUTTON (its reserved bytes zero) and rectangle, every
/// other byte zero, as the zeroed buffer before had them.
fn dropdown(h: u64, b: Block, i: usize) -> u64 {
    let at = buttons(b).at(i);
    let mut nm = NmToolbarW {
        item: cmd(at) as i32,
        button: tbbutton(at),
        rc_button: abi_rect(rect(b, i)),
        ..Default::default()
    };
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), TBN_DROPDOWN)
}

fn press(h: u64, b: Block, x: i32, y: i32) {
    let Some(i) = button_at(b, x, y).filter(|&i| usable(b, i)) else { return };
    let at = buttons(b).at(i);
    let (id0, data0) = (cmd(at), data(at));
    let m = metrics(h, b);
    let bt = button_of(h, b, i, false);
    let on_arrow = tb::split_arrow(&m, &bt) && x >= tb::arrow_part(rect(b, i)).l;
    let whole =
        bt.style & tb::BTNS_DROPDOWN != 0 && !tb::split_arrow(&m, &bt) || bt.style & tb::BTNS_WHOLEDROPDOWN != 0;
    if on_arrow || whole {
        set_state(at, state(at) | tb::TBSTATE_PRESSED);
        set!(b, arrow, u64::from(on_arrow));
        ctl::redraw_rect(h, rect(b, i));
        im::UpdateWindow(h);
        let r = dropdown(h, b, i);
        // TBDDRET_TREATPRESSED: a press of the button itself.
        if r != 2 || on_arrow {
            set!(b, arrow, 0);
            if i < count(b) {
                let at = buttons(b).at(i);
                set_state(at, state(at) & !tb::TBSTATE_PRESSED);
                ctl::redraw_rect(h, rect(b, i));
            }
            return;
        }
        set!(b, arrow, 0);
    }
    // The button found again by its index: WM_PAINT's custom draw and
    // TBN_DROPDOWN went to the parent, which may have moved or removed
    // buttons (before, the address from before them was read).
    let (id, data) = buttons(b).get(i).map_or((id0, data0), |bt| (bt.id, bt.data));
    ctl::notify_mouse(h, NM_LDOWN, u64::from(id), data, (x, y), 0);
    if i >= count(b) {
        return;
    }
    let at = buttons(b).at(i);
    set_state(at, state(at) | tb::TBSTATE_PRESSED);
    set!(b, pressed, i as u64 + 1);
    im::SetCapture(h);
    ctl::redraw_rect(h, rect(b, i));
}

fn release(h: u64, b: Block, x: i32, y: i32) {
    let p = get!(b, pressed) as usize;
    if p == 0 {
        return;
    }
    set!(b, pressed, 0);
    if im::GetCapture() == h {
        im::ReleaseCapture();
    }
    if p > count(b) {
        return;
    }
    let i = p - 1;
    let at = buttons(b).at(i);
    set_state(at, state(at) & !tb::TBSTATE_PRESSED);
    ctl::redraw_rect(h, rect(b, i));
    if !controls::tabs::contains(rect(b, i), x, y) || !usable(b, i) {
        return;
    }
    let st = bstyle(at);
    if st & tb::BTNS_CHECK != 0 {
        let checked = state(at) & tb::TBSTATE_CHECKED != 0;
        if st & tb::BTNS_GROUP != 0 {
            if !checked {
                uncheck_group(b, i);
                set_state(at, state(at) | tb::TBSTATE_CHECKED);
            }
        } else {
            set_state(at, state(at) ^ tb::TBSTATE_CHECKED);
        }
        ctl::redraw(h);
    }
    let id = cmd(at);
    ctl::notify_mouse(h, NM_CLICK, u64::from(id), data(at), (x, y), 0);
    // WM_COMMAND with BN_CLICKED to the parent (or TB_SETPARENT's window).
    let parent = common(b.addr(), cc::parent);
    if parent != 0 {
        im::SendMessageW(parent, WM_COMMAND, u64::from(id & 0xFFFF), h);
    }
}

/// The tooltip asks for a button's text: the parent's answer to
/// TTN_GETDISPINFO, else TBN_GETINFOTIP's, else the button's label (a
/// label not shown is the button's tooltip, Learn's
/// TBSTYLE_EX_MIXEDBUTTONS). `lpszText` and `szText` are at the same
/// offsets in NMTTDISPINFOA and NMTTDISPINFOW, so the W form reaches both.
fn tip_text(h: u64, b: Block, wp: u64, lp: u64, ansi: bool) -> u64 {
    let r = ctl::forward(h, WM_NOTIFY, wp, lp);
    let di = GuestPtr::<NmTtDispInfoW>::new(lp);
    let given = field!(di, NmTtDispInfoW.text).read();
    let buf = field!(di, NmTtDispInfoW.sz_text).addr();
    let empty = |p: u64| p == 0 || if ansi { ptr::read_u8(p) == 0 } else { ptr::read_u16(p) == 0 };
    if !(empty(nt_types::wide(given)) && empty(buf)) && given != nt_types::narrow(TEXT_CALLBACK) {
        return r;
    }
    let id = field!(field!(di, NmTtDispInfoW.hdr), NmHdr.id_from).read();
    let Some(i) = index_of(b, nt_types::wide(id)) else { return r };
    let at = buttons(b).at(i);
    let mut tip = [0u16; 80];
    let mut nm = NmTbGetInfoTipW {
        text: nt_types::narrow(tip.as_mut_ptr() as u64),
        cch_text_max: 80,
        item: cmd(at) as i32,
        lparam: nt_types::narrow(data(at)),
        ..Default::default()
    };
    ctl::notify(h, GuestPtr::of(&mut nm).addr(), TBN_GETINFOTIPW);
    let src = if tip[0] != 0 { tip.as_ptr() as u64 } else { text(b, i) };
    if ctl::len(src) > 0 {
        ctl::put(buf, 80, src, ansi);
        field!(di, NmTtDispInfoW.text).write(nt_types::narrow(buf));
    }
    r
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn limited(b: Block, bit: u64, what: &[u8]) {
    if get!(b, noted) & bit == 0 {
        set!(b, noted, get!(b, noted) | bit);
        crate::log(&[b"comctl32: toolbar ", what, b" is not implemented (D440)"]);
    }
}

extern "system" fn proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let b = block(h);
    if !b.is_null() && (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        ctl::relay(get!(b, tip), h, m, wp, lp);
    }
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, (size_of::<Toolbar>() / 8) as u64) {
                return 0;
            }
            let b = block(h);
            set!(b, hot, u64::MAX);
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            if ctl::style(h) & tb::TBSTYLE_TOOLTIPS != 0 {
                let tip = ctl::make_tooltip(h);
                set!(b, tip, tip);
                set!(b, own_tip, 1);
                let mut nm = NmToolTipsCreated { hwnd_tooltips: nt_types::narrow(tip), ..Default::default() };
                ctl::notify(h, GuestPtr::of(&mut nm).addr(), NM_TOOLTIPSCREATED);
            }
            autosize(h, b);
            0
        }
        WM_DESTROY => {
            if get!(b, own_tip) != 0 && get!(b, tip) != 0 {
                im::DestroyWindow(get!(b, tip));
            }
            set!(b, tip, 0);
            if !b.is_null() {
                let a = buttons(b);
                for i in 0..a.len() {
                    ctl::free_text(field!(a.at(i), Button.text).read());
                }
                a.clear();
                let pool = strings(b);
                for i in 0..pool.len() {
                    ctl::free_text(pool.at(i).read());
                }
                pool.clear();
                tools(b).clear();
            }
            if get!(b, il_own) != 0 {
                il::ImageList_Destroy(nt_types::narrow(get!(b, il_own)));
            }
            0
        }
        WM_NCDESTROY => {
            let r = im::DefWindowProcW(h, m, wp, lp);
            ctl::destroy_block(h);
            r
        }
        WM_PAINT | WM_PRINTCLIENT => ctl::paint(h, wp, |hdc| paint(h, b, hdc)),
        WM_ERASEBKGND => erase(h, b, wp),
        WM_SIZE => {
            // A WM_SIZE of no size (sent by the parent) sizes the toolbar.
            if lp == 0 {
                autosize(h, b);
            } else {
                relayout(h, b);
            }
            0
        }
        WM_STYLECHANGED => {
            changed(h, b);
            0
        }
        WM_SETFONT => {
            set_common(b.addr(), cc::font, wp);
            changed(h, b);
            0
        }
        WM_GETFONT => common(b.addr(), cc::font),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = ctl::point(lp);
            press(h, b, x, y);
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = ctl::point(lp);
            let had = get!(b, pressed) != 0;
            release(h, b, x, y);
            if had {
                ctl::notify_code(h, NM_RELEASEDCAPTURE);
            }
            0
        }
        WM_RBUTTONUP => {
            let (x, y) = ctl::point(lp);
            let (id, data) = match button_at(b, x, y) {
                Some(i) => {
                    let at = buttons(b).at(i);
                    (u64::from(cmd(at)), data(at))
                }
                None => (u64::MAX, 0),
            };
            ctl::notify_mouse(h, NM_RCLICK, id, data, (x, y), 0);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ctl::point(lp);
            let p = get!(b, pressed) as usize;
            if p != 0 && p <= count(b) {
                // The pressed look follows the cursor in and out.
                let at = buttons(b).at(p - 1);
                let inside = controls::tabs::contains(rect(b, p - 1), x, y);
                let s = state(at);
                let n = if inside { s | tb::TBSTATE_PRESSED } else { s & !tb::TBSTATE_PRESSED };
                if n != s {
                    set_state(at, n);
                    ctl::redraw_rect(h, rect(b, p - 1));
                }
            }
            if ctl::style(h) & tb::TBSTYLE_FLAT != 0 || get!(b, hot) as i64 >= 0 {
                let new = button_at(b, x, y).filter(|&i| usable(b, i)).map_or(-1, |i| i as i64);
                set_hot(h, b, new, 1);
                ctl::track_leave(h);
            }
            0
        }
        WM_MOUSELEAVE => {
            if get!(b, pressed) == 0 {
                set_hot(h, b, -1, 1);
            }
            0
        }
        WM_CAPTURECHANGED => {
            let p = get!(b, pressed) as usize;
            if p != 0 && lp != h {
                set!(b, pressed, 0);
                if p <= count(b) {
                    let at = buttons(b).at(p - 1);
                    set_state(at, state(at) & !tb::TBSTATE_PRESSED);
                    ctl::redraw_rect(h, rect(b, p - 1));
                }
            }
            0
        }
        WM_NOTIFY => {
            let hdr = GuestPtr::<NmHdr>::new(lp);
            let code = field!(hdr, NmHdr.code).read() as i32;
            if lp != 0
                && nt_types::wide_s(field!(hdr, NmHdr.hwnd_from).read()) == get!(b, tip)
                && (code == TTN_GETDISPINFOW || code == TTN_GETDISPINFOA)
            {
                return tip_text(h, b, wp, lp, code == TTN_GETDISPINFOA);
            }
            ctl::forward(h, m, wp, lp)
        }
        WM_NOTIFYFORMAT => ctl::notify_format(h, b.addr(), lp),
        TB_ENABLEBUTTON => set_state_bit(h, b, wp, tb::TBSTATE_ENABLED, lp & 0xFFFF != 0),
        TB_CHECKBUTTON => set_state_bit(h, b, wp, tb::TBSTATE_CHECKED, lp & 0xFFFF != 0),
        TB_PRESSBUTTON => set_state_bit(h, b, wp, tb::TBSTATE_PRESSED, lp & 0xFFFF != 0),
        TB_HIDEBUTTON => set_state_bit(h, b, wp, tb::TBSTATE_HIDDEN, lp & 0xFFFF != 0),
        TB_INDETERMINATE => set_state_bit(h, b, wp, tb::TBSTATE_INDETERMINATE, lp & 0xFFFF != 0),
        TB_MARKBUTTON => set_state_bit(h, b, wp, tb::TBSTATE_MARKED, lp & 0xFFFF != 0),
        TB_ISBUTTONENABLED => is_state(b, wp, tb::TBSTATE_ENABLED),
        TB_ISBUTTONCHECKED => is_state(b, wp, tb::TBSTATE_CHECKED),
        TB_ISBUTTONPRESSED => is_state(b, wp, tb::TBSTATE_PRESSED),
        TB_ISBUTTONHIDDEN => is_state(b, wp, tb::TBSTATE_HIDDEN),
        TB_ISBUTTONINDETERMINATE => is_state(b, wp, tb::TBSTATE_INDETERMINATE),
        TB_ISBUTTONHIGHLIGHTED => is_state(b, wp, tb::TBSTATE_MARKED),
        TB_SETSTATE => match index_of(b, wp) {
            Some(i) => {
                let at = buttons(b).at(i);
                let hidden = (state(at) ^ lp as u8) & tb::TBSTATE_HIDDEN != 0;
                set_state(at, lp as u8);
                if hidden {
                    changed(h, b);
                } else {
                    ctl::redraw_rect(h, rect(b, i));
                }
                1
            }
            None => 0,
        },
        TB_GETSTATE => match index_of(b, wp) {
            Some(i) => u64::from(state(buttons(b).at(i))),
            None => u64::MAX,
        },
        TB_ADDBITMAP => add_bitmap(h, b, wp, lp),
        TB_ADDBUTTONSA | TB_ADDBUTTONSW => insert(h, b, count(b), wp as usize, lp, m == TB_ADDBUTTONSA),
        TB_INSERTBUTTONA | TB_INSERTBUTTONW => {
            let i = wp as i32;
            let at = if i < 0 { count(b) } else { (i as usize).min(count(b)) };
            insert(h, b, at, 1, lp, m == TB_INSERTBUTTONA)
        }
        TB_DELETEBUTTON => delete(h, b, wp as usize),
        TB_GETBUTTON => {
            if wp as usize >= count(b) || lp == 0 {
                return 0;
            }
            // The whole TBBUTTON, as the zero fill and field stores before
            // left it.
            GuestPtr::<TbButton>::new(lp).write(tbbutton(buttons(b).at(wp as usize)));
            1
        }
        TB_BUTTONCOUNT => count(b) as u64,
        TB_COMMANDTOINDEX => index_of(b, wp).map_or(u64::MAX, |i| i as u64),
        TB_ADDSTRINGA | TB_ADDSTRINGW => {
            let r = add_strings(b, wp, lp, m == TB_ADDSTRINGA);
            changed(h, b);
            r
        }
        TB_GETITEMRECT => {
            let i = wp as usize;
            if i >= count(b) || state(buttons(b).at(i)) & tb::TBSTATE_HIDDEN != 0 {
                return 0;
            }
            if lp != 0 {
                ctl::write_rect(lp, rect(b, i));
            }
            1
        }
        TB_GETRECT => match index_of(b, wp) {
            Some(i) if state(buttons(b).at(i)) & tb::TBSTATE_HIDDEN == 0 => {
                if lp != 0 {
                    ctl::write_rect(lp, rect(b, i));
                }
                1
            }
            _ => 0,
        },
        TB_GETITEMDROPDOWNRECT => {
            let i = wp as usize;
            if i >= count(b) || lp == 0 {
                return 0;
            }
            let bt = button_of(h, b, i, false);
            let mt = metrics(h, b);
            if bt.style & (tb::BTNS_DROPDOWN | tb::BTNS_WHOLEDROPDOWN) == 0 {
                return 0;
            }
            let r = rect(b, i);
            let a =
                if tb::split_arrow(&mt, &bt) || bt.style & tb::BTNS_WHOLEDROPDOWN != 0 { tb::arrow_part(r) } else { r };
            ctl::write_rect(lp, a);
            1
        }
        TB_BUTTONSTRUCTSIZE => {
            set!(b, button_struct, wp);
            0
        }
        TB_SETBUTTONSIZE => {
            set!(b, btn_size, lp & 0xFFFF_FFFF);
            changed(h, b);
            1
        }
        TB_SETBITMAPSIZE => {
            set!(b, bmp_size, lp & 0xFFFF_FFFF);
            changed(h, b);
            1
        }
        TB_GETBUTTONSIZE => {
            let mt = metrics(h, b);
            ctl::pack(mt.button.0, mt.button.1) & 0xFFFF_FFFF
        }
        TB_AUTOSIZE => {
            autosize(h, b);
            0
        }
        TB_GETTOOLTIPS => get!(b, tip),
        TB_SETTOOLTIPS => {
            if !b.is_null() {
                tools(b).clear();
            }
            set!(b, tip, wp);
            set!(b, own_tip, 0);
            relayout(h, b);
            0
        }
        TB_SETPARENT => {
            let old = common(b.addr(), cc::parent);
            set_common(b.addr(), cc::parent, wp);
            old
        }
        TB_SETROWS => {
            limited(b, 2, b"TB_SETROWS");
            if lp != 0 {
                let mut w = [0i32; 4];
                im::GetWindowRect(h, ptr::addr_of(&mut w));
                ctl::write_rect(lp, Rect { l: w[0], t: w[1], r: w[2], b: w[3] });
            }
            0
        }
        TB_GETROWS => get!(b, rows).max(1),
        TB_SETCMDID => {
            if (wp as usize) < count(b) {
                field!(buttons(b).at(wp as usize), Button.id).write(lp as u32);
                relayout(h, b);
                1
            } else {
                0
            }
        }
        TB_CHANGEBITMAP => match index_of(b, wp) {
            Some(i) => {
                field!(buttons(b).at(i), Button.bitmap).write(lp as i32);
                ctl::redraw_rect(h, rect(b, i));
                1
            }
            None => 0,
        },
        TB_GETBITMAP => index_of(b, wp).map_or(0, |i| u64::from(field!(buttons(b).at(i), Button.bitmap).read() as u32)),
        TB_GETBUTTONTEXTA | TB_GETBUTTONTEXTW => match index_of(b, wp) {
            Some(i) => {
                let s = text(b, i);
                if lp != 0 {
                    ctl::put(lp, 0x7FFF, s, m == TB_GETBUTTONTEXTA) as u64
                } else if m == TB_GETBUTTONTEXTA {
                    im::WideCharToMultiByte(0, 0, s, ctl::len(s) as i32, 0, 0, 0, 0).max(0) as u64
                } else {
                    ctl::len(s) as u64
                }
            }
            None => u64::MAX,
        },
        TB_SETINDENT => {
            set!(b, indent, wp & 0xFFFF_FFFF);
            changed(h, b);
            1
        }
        TB_SETIMAGELIST | TB_SETHOTIMAGELIST | TB_SETDISABLEDIMAGELIST | TB_SETPRESSEDIMAGELIST => {
            let f = match m {
                TB_SETIMAGELIST => field!(b, Toolbar.il),
                TB_SETHOTIMAGELIST => field!(b, Toolbar.il_hot),
                TB_SETDISABLEDIMAGELIST => field!(b, Toolbar.il_dis),
                _ => field!(b, Toolbar.il_pressed),
            };
            let old = get_at(b, f);
            set_at(b, f, lp);
            changed(h, b);
            old
        }
        TB_GETIMAGELIST => get!(b, il),
        TB_GETHOTIMAGELIST => get!(b, il_hot),
        TB_GETDISABLEDIMAGELIST => get!(b, il_dis),
        TB_GETPRESSEDIMAGELIST => get!(b, il_pressed),
        TB_GETIMAGELISTCOUNT => u64::from(get!(b, il) != 0),
        TB_SETSTYLE => {
            im::SetWindowLongPtrW(h, GWL_STYLE, lp & 0xFFFF_FFFF);
            changed(h, b);
            0
        }
        TB_GETSTYLE => u64::from(ctl::style(h)),
        TB_SETBUTTONWIDTH => {
            set!(b, button_width, lp & 0xFFFF_FFFF);
            1
        }
        TB_SETMAXTEXTROWS => {
            set!(b, text_rows, wp + 1);
            changed(h, b);
            1
        }
        TB_GETTEXTROWS => match get!(b, text_rows) {
            0 => 1,
            n => n - 1,
        },
        TB_GETOBJECT => 0x8000_4002, // E_NOINTERFACE
        TB_GETBUTTONINFOA | TB_GETBUTTONINFOW => match info_index(b, wp, Info::new(lp)) {
            Some(i) => {
                get_info(b, i, Info::new(lp), m == TB_GETBUTTONINFOA);
                i as u64
            }
            None => u64::MAX,
        },
        TB_SETBUTTONINFOA | TB_SETBUTTONINFOW => match info_index(b, wp, Info::new(lp)) {
            Some(i) => {
                set_info(h, b, i, Info::new(lp), m == TB_SETBUTTONINFOA);
                1
            }
            None => 0,
        },
        TB_HITTEST => {
            if lp == 0 {
                return u64::MAX;
            }
            let Point { x, y } = GuestPtr::<Point>::new(lp).read();
            // A button's index; a separator's index negated; -1 elsewhere
            // (Learn).
            match button_at(b, x, y) {
                Some(i) if bstyle(buttons(b).at(i)) & tb::BTNS_SEP != 0 => (-(i as i64)) as u64,
                Some(i) => i as u64,
                None => u64::MAX,
            }
        }
        TB_SETDRAWTEXTFLAGS => {
            // The mask says which of the flags replace the toolbar's own.
            let old = get!(b, dt_flags) as u32;
            set!(b, dt_flags, ((wp & 0xFFFF_FFFF) << 32) | (lp & wp & 0xFFFF_FFFF));
            u64::from(old)
        }
        TB_GETHOTITEM => get!(b, hot) as i64 as i32 as i64 as u64,
        TB_SETHOTITEM | TB_SETHOTITEM2 => {
            let old = get!(b, hot);
            let i = wp as i32 as i64;
            let i = if i >= 0 && (i as usize) < count(b) && usable(b, i as usize) { i } else { -1 };
            set_hot(h, b, i, if m == TB_SETHOTITEM2 { lp as u32 } else { 0 });
            old as i64 as i32 as i64 as u64
        }
        TB_SETANCHORHIGHLIGHT => {
            let old = get!(b, anchor);
            set!(b, anchor, u64::from(wp != 0));
            old
        }
        TB_GETANCHORHIGHLIGHT => get!(b, anchor),
        TB_MAPACCELERATORA | TB_MAPACCELERATORW => {
            let ch = wp as u16 | 0x20;
            for i in 0..count(b) {
                let s = text(b, i);
                let n = ctl::len(s);
                let w = GuestSlice::new(GuestPtr::<u16>::new(s), n);
                for k in 0..n.saturating_sub(1) {
                    if w.get(k) == u16::from(b'&') && w.get(k + 1) | 0x20 == ch {
                        if lp != 0 {
                            ptr::write_u32(lp, cmd(buttons(b).at(i)));
                        }
                        return 1;
                    }
                }
            }
            0
        }
        TB_GETINSERTMARK => {
            if lp != 0 {
                let v = get!(b, insert_mark);
                let i = if v == 0 { -1 } else { (v as u32 as i32) - 1 };
                GuestPtr::<TbInsertMark>::new(lp).write(TbInsertMark { button: i, flags: (v >> 32) as u32 });
            }
            0
        }
        TB_SETINSERTMARK => {
            if lp != 0 {
                let mark = GuestPtr::<TbInsertMark>::new(lp).read();
                let v = u64::from((mark.button + 1) as u32) | (u64::from(mark.flags) << 32);
                set!(b, insert_mark, v);
            }
            0
        }
        TB_INSERTMARKHITTEST => 0,
        TB_SETINSERTMARKCOLOR => {
            let old = get!(b, insert_clr);
            set!(b, insert_clr, lp & 0xFFFF_FFFF);
            old
        }
        TB_GETINSERTMARKCOLOR => get!(b, insert_clr),
        TB_MOVEBUTTON => {
            let n = count(b);
            if wp as usize >= n || lp as usize >= n {
                return 0;
            }
            buttons(b).shift(wp as usize, lp as usize);
            changed(h, b);
            1
        }
        TB_GETMAXSIZE | TB_GETIDEALSIZE => {
            if lp == 0 {
                return 0;
            }
            let mut mt = metrics(h, b);
            mt.style &= !tb::TBSTYLE_WRAPABLE;
            mt.width = i32::MAX / 2;
            let (_, w, hh) = tb::layout(&mt, count(b), &|i| button_of(h, b, i, true), &mut |_, _| {});
            // Field stores: TB_GETIDEALSIZE writes the one it is asked for.
            let size = GuestPtr::<Size>::new(lp);
            if m == TB_GETIDEALSIZE && wp != 0 {
                field!(size, Size.cy).write(hh);
            } else if m == TB_GETIDEALSIZE {
                field!(size, Size.cx).write(w);
            } else {
                field!(size, Size.cx).write(w);
                field!(size, Size.cy).write(hh);
            }
            1
        }
        TB_SETEXTENDEDSTYLE => {
            let old = get!(b, ex_style);
            let mask = if wp == 0 { 0xFFFF_FFFF } else { wp };
            set!(b, ex_style, (old & !mask) | (lp & mask));
            changed(h, b);
            old
        }
        TB_GETEXTENDEDSTYLE => get!(b, ex_style),
        TB_GETPADDING => {
            let (px, py) = pair(get!(b, padding), tb::PADDING);
            ctl::pack(px, py) & 0xFFFF_FFFF
        }
        TB_SETPADDING => {
            let (px, py) = pair(get!(b, padding), tb::PADDING);
            set!(b, padding, lp & 0xFFFF_FFFF);
            changed(h, b);
            ctl::pack(px, py) & 0xFFFF_FFFF
        }
        TB_GETMETRICS | TB_SETMETRICS => {
            // TBMETRICS: the three pairs the mask names, each a field.
            if lp == 0 {
                return 0;
            }
            let tm = GuestPtr::<TbMetrics>::new(lp);
            let mask = field!(tm, TbMetrics.mask).read();
            let fields = [
                (
                    1u32,
                    field!(b, Toolbar.padding),
                    tb::PADDING,
                    field!(tm, TbMetrics.cx_pad),
                    field!(tm, TbMetrics.cy_pad),
                ),
                (
                    2,
                    field!(b, Toolbar.bar_pad),
                    (0, 0),
                    field!(tm, TbMetrics.cx_bar_pad),
                    field!(tm, TbMetrics.cy_bar_pad),
                ),
                (
                    4,
                    field!(b, Toolbar.spacing),
                    (0, 0),
                    field!(tm, TbMetrics.cx_button_spacing),
                    field!(tm, TbMetrics.cy_button_spacing),
                ),
            ];
            for (bit, slot, default, cx, cy) in fields {
                if mask & bit == 0 {
                    continue;
                }
                if m == TB_GETMETRICS {
                    let (x, y) = pair(get_at(b, slot), default);
                    cx.write(x);
                    cy.write(y);
                } else {
                    let (x, y) = (cx.read(), cy.read());
                    set_at(b, slot, ctl::pack(x, y) & 0xFFFF_FFFF | if x == 0 && y == 0 { 1 << 40 } else { 0 });
                }
            }
            if m == TB_SETMETRICS {
                changed(h, b);
            }
            0
        }
        TB_GETSTRINGA | TB_GETSTRINGW => {
            let (max, i) = (wp as u16 as i32, (wp >> 16) as u16 as usize);
            if i >= string_count(b) {
                return u64::MAX;
            }
            let s = strings(b).at(i).read();
            if lp == 0 {
                return ctl::len(s) as u64;
            }
            ctl::put(lp, max, s, m == TB_GETSTRINGA) as u64
        }
        TB_SETBOUNDINGSIZE => 0,
        TB_SETLISTGAP => 0,
        TB_LOADIMAGES => {
            limited(b, 4, b"TB_LOADIMAGES (the standard images)");
            0
        }
        TB_REPLACEBITMAP => {
            limited(b, 8, b"TB_REPLACEBITMAP");
            0
        }
        TB_SAVERESTOREA | TB_SAVERESTOREW => {
            limited(b, 16, b"TB_SAVERESTORE");
            0
        }
        TB_CUSTOMIZE => {
            limited(b, 32, b"TB_CUSTOMIZE (the customization dialog)");
            0
        }
        CCM_SETUNICODEFORMAT | CCM_GETUNICODEFORMAT => 1,
        CCM_GETVERSION => {
            if crate::v6() {
                6
            } else {
                5
            }
        }
        CCM_SETWINDOWTHEME => 0,
        _ => im::DefWindowProcW(h, m, wp, lp),
    }
}
