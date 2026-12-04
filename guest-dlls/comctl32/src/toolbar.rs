//! `ToolbarWindow32` (D440): buttons with images, labels, states and
//! styles, separators, drop-down buttons, check groups, image lists,
//! TB_ADDBITMAP and TB_ADDSTRING, the size messages, hot tracking, custom
//! draw, tooltips and the classic (flat or raised) look.

use crate::ctl::{self, *};
use crate::imagelist as il;
use crate::imports as im;
use controls::theme::Rect;
use controls::toolbar::{self as tb, Button, Metrics};
use guest_common::ptr;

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

// The block.
const BUTTONS: u64 = S_FIRST; // 3 slots
const STRINGS: u64 = S_FIRST + 3; // 3 slots
const TOOLS: u64 = S_FIRST + 6; // 3 slots
const S_BTNSIZE: u64 = S_FIRST + 9;
const S_BMPSIZE: u64 = S_FIRST + 10;
const S_PADDING: u64 = S_FIRST + 11;
const S_EXSTYLE: u64 = S_FIRST + 12;
const S_IL: u64 = S_FIRST + 13;
const S_IL_HOT: u64 = S_FIRST + 14;
const S_IL_DIS: u64 = S_FIRST + 15;
const S_IL_PRESSED: u64 = S_FIRST + 16;
/// The image list TB_ADDBITMAP made (destroyed with the toolbar).
const S_IL_OWN: u64 = S_FIRST + 17;
const S_TIP: u64 = S_FIRST + 18;
const S_OWN_TIP: u64 = S_FIRST + 19;
/// The hot button as i64 (-1: none).
const S_HOT: u64 = S_FIRST + 20;
/// The button the left button went down on, index + 1, and whether its
/// arrow part.
const S_PRESSED: u64 = S_FIRST + 21;
const S_ARROW: u64 = S_FIRST + 22;
const S_INDENT: u64 = S_FIRST + 23;
const S_SPACING: u64 = S_FIRST + 24;
const S_ROWS: u64 = S_FIRST + 25;
const S_STRUCT: u64 = S_FIRST + 26;
/// TB_SETMAXTEXTROWS + 1 (0: the default, one row).
const S_TEXTROWS: u64 = S_FIRST + 27;
/// TB_SETDRAWTEXTFLAGS: the mask in the high half, the flags in the low.
const S_DTFLAGS: u64 = S_FIRST + 28;
const S_ANCHOR: u64 = S_FIRST + 29;
const S_INSERTMARK: u64 = S_FIRST + 30;
const S_INSERTCLR: u64 = S_FIRST + 31;
const S_BUTTONWIDTH: u64 = S_FIRST + 32;
const S_BARPAD: u64 = S_FIRST + 33;
const S_NOTED: u64 = S_FIRST + 34;
/// TB_AUTOSIZE is under way (its own WM_SIZE does not size again).
const S_SIZING: u64 = S_FIRST + 35;
const SLOTS: u64 = S_FIRST + 36;

// A button.
const B_BITMAP: u64 = 0;
const B_ID: u64 = 4;
const B_STATE: u64 = 8;
const B_STYLE: u64 = 9;
const B_DATA: u64 = 16;
const B_STRING: u64 = 24;
/// The button's own text (a copy), else 0 and the string pool's.
const B_TEXT: u64 = 32;
const B_CX: u64 = 40;
const B_RECT: u64 = 44;
const BUTTON: u64 = 64;

fn buttons(b: u64) -> Arr {
    Arr { b, slot: BUTTONS, size: BUTTON }
}

fn strings(b: u64) -> Arr {
    Arr { b, slot: STRINGS, size: 8 }
}

fn tools(b: u64) -> Arr {
    Arr { b, slot: TOOLS, size: 8 }
}

fn pair(v: u64, default: (i32, i32)) -> (i32, i32) {
    if v == 0 { default } else { (v as u16 as i16 as i32, (v >> 16) as u16 as i16 as i32) }
}

fn state(at: u64) -> u8 {
    ptr::read_u8(at + B_STATE)
}

fn bstyle(at: u64) -> u8 {
    ptr::read_u8(at + B_STYLE)
}

fn rect(b: u64, i: usize) -> Rect {
    ctl::read_rect(buttons(b).at(i) + B_RECT)
}

/// Button `i`'s text: its own, or the string pool's entry iString.
fn text(b: u64, i: usize) -> u64 {
    let at = buttons(b).at(i);
    let own = ptr::read_u64(at + B_TEXT);
    if own != 0 {
        return own;
    }
    let s = ptr::read_u64(at + B_STRING) as i64;
    let pool = strings(b);
    if s >= 0 && (s as usize) < pool.len() { ptr::read_u64(pool.at(s as usize)) } else { 0 }
}

fn bitmap_size(b: u64) -> (i32, i32) {
    let l = get(b, S_IL);
    if l != 0 {
        let (mut cx, mut cy) = (0i32, 0i32);
        if il::ImageList_GetIconSize(l, ptr::addr_of(&mut cx), ptr::addr_of(&mut cy)) != 0 {
            return (cx, cy);
        }
    }
    pair(get(b, S_BMPSIZE), tb::BITMAP_SIZE)
}

fn labels_on(b: u64) -> bool {
    get(b, S_TEXTROWS) != 1
}

/// The widest label shown and the text height.
fn label_size(h: u64, b: u64, m: &Metrics) -> (i32, i32) {
    if !labels_on(b) {
        return (0, 0);
    }
    let font = ctl::font(b);
    let a = buttons(b);
    let mut w = 0;
    for i in 0..a.len() {
        let bt = button_of(h, b, i, false);
        if tb::shows_text(m, &Button { text: 1, ..bt }) {
            let s = text(b, i);
            w = w.max(ctl::extent(h, font, s, ctl::len(s)).0);
        }
    }
    if w == 0 { (0, 0) } else { (w, ctl::font_height(h, font)) }
}

/// Button `i` as the layout sees it (`measure`: its label's width).
fn button_of(h: u64, b: u64, i: usize, measure: bool) -> Button {
    let at = buttons(b).at(i);
    let s = text(b, i);
    let w = if measure && labels_on(b) && ctl::len(s) > 0 {
        ctl::extent(h, ctl::font(b), s, ctl::len(s)).0.max(1)
    } else {
        0
    };
    Button {
        style: bstyle(at),
        state: state(at),
        bitmap: ptr::read_u32(at + B_BITMAP) as i32,
        cx: ptr::read_u32(at + B_CX) as i32,
        text: w,
    }
}

fn metrics(h: u64, b: u64) -> Metrics {
    let mut m = Metrics {
        width: ctl::client(h).width(),
        style: ctl::style(h),
        ex_style: get(b, S_EXSTYLE) as u32,
        button: (0, 0),
        bitmap: bitmap_size(b),
        padding: pair(get(b, S_PADDING), tb::PADDING),
        indent: get(b, S_INDENT) as i32,
        spacing: pair(get(b, S_SPACING), (0, 0)),
        labels: labels_on(b),
    };
    let label = label_size(h, b, &m);
    m.button = tb::button_size(
        pair(get(b, S_BTNSIZE), tb::BUTTON_SIZE),
        m.bitmap,
        m.padding,
        m.style & tb::TBSTYLE_LIST != 0,
        label,
    );
    m
}

/// Lay the buttons out again, and the tooltip's tools (one a shown
/// button, its id the command id).
fn relayout(h: u64, b: u64) {
    let m = metrics(h, b);
    let a = buttons(b);
    let (rows, _, _) =
        tb::layout(&m, a.len(), &|i| button_of(h, b, i, true), &mut |i, r| ctl::write_rect(a.at(i) + B_RECT, r));
    set(b, S_ROWS, u64::from(rows));
    let tip = get(b, S_TIP);
    if tip != 0 {
        let t = tools(b);
        for k in 0..t.len() {
            ctl::del_tool(tip, h, ptr::read_u64(t.at(k)));
        }
        t.clear();
        for i in 0..a.len() {
            let at = a.at(i);
            if bstyle(at) & tb::BTNS_SEP != 0 || state(at) & tb::TBSTATE_HIDDEN != 0 {
                continue;
            }
            let id = u64::from(ptr::read_u32(at + B_ID));
            ctl::set_tool(tip, h, id, rect(b, i), true);
            if let Some(p) = t.insert(t.len()) {
                ptr::write_u64(p, id);
            }
        }
    }
}

fn changed(h: u64, b: u64) {
    relayout(h, b);
    ctl::redraw(h);
}

fn index_of(b: u64, id: u64) -> Option<usize> {
    let a = buttons(b);
    (0..a.len()).find(|&i| ptr::read_u32(a.at(i) + B_ID) == id as u32)
}

/// TB_AUTOSIZE: unless CCS_NORESIZE, the height of the rows and, unless
/// CCS_NOPARENTALIGN, the parent's width at its top or bottom (Learn,
/// "Common Control Styles").
fn autosize(h: u64, b: u64) {
    if get(b, S_SIZING) != 0 {
        return;
    }
    set(b, S_SIZING, 1);
    fit(h, b);
    set(b, S_SIZING, 0);
}

fn fit(h: u64, b: u64) {
    relayout(h, b);
    let style = ctl::style(h);
    if style & tb::CCS_NORESIZE != 0 {
        return;
    }
    let m = metrics(h, b);
    let ch = tb::height(&m, get(b, S_ROWS) as u32);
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

/// TBBUTTON at `p` (`size` bytes) into the new button at `at`.
fn read_tbbutton(at: u64, p: u64, ansi: bool) {
    ptr::write_u32(at + B_BITMAP, ptr::read_u32(p));
    ptr::write_u32(at + B_ID, ptr::read_u32(p + 4));
    ptr::write_u8(at + B_STATE, ptr::read_u8(p + 8));
    ptr::write_u8(at + B_STYLE, ptr::read_u8(p + 9));
    ptr::write_u64(at + B_DATA, ptr::read_u64(p + 16));
    let s = ptr::read_u64(p + 24);
    ptr::write_u64(at + B_STRING, s);
    // A pointer rather than an index: the button keeps a copy.
    if s > 0xFFFF && s as i64 > 0 {
        ptr::write_u64(at + B_TEXT, ctl::dup(s, ansi));
    }
}

fn struct_size(b: u64) -> u64 {
    match get(b, S_STRUCT) {
        0 => 32,
        n => n,
    }
}

fn insert(h: u64, b: u64, at_index: usize, count: usize, array: u64, ansi: bool) -> u64 {
    if array == 0 {
        return 0;
    }
    let a = buttons(b);
    let size = struct_size(b);
    for k in 0..count {
        let Some(at) = a.insert(at_index + k) else { return 0 };
        read_tbbutton(at, array + size * k as u64, ansi);
    }
    // The hot and pressed indexes move.
    let hot = get(b, S_HOT) as i64;
    if hot >= at_index as i64 {
        set(b, S_HOT, (hot + count as i64) as u64);
    }
    set(b, S_PRESSED, 0);
    changed(h, b);
    1
}

fn delete(h: u64, b: u64, i: usize) -> u64 {
    let a = buttons(b);
    if i >= a.len() {
        return 0;
    }
    // TBN_DELETINGBUTTON is not sent (D440); the button's copy goes.
    ctl::free_text(ptr::read_u64(a.at(i) + B_TEXT));
    a.remove(i);
    set(b, S_HOT, u64::MAX);
    set(b, S_PRESSED, 0);
    changed(h, b);
    1
}

/// TB_ADDSTRING: a resource string (its first character separates the
/// strings), or a list of strings ending with an empty one; the index of
/// the first (Learn).
fn add_strings(b: u64, inst: u64, p: u64, ansi: bool) -> u64 {
    let pool = strings(b);
    let first = pool.len() as u64;
    if inst != 0 {
        let mut buf = [0u16; 1024];
        let n = im::LoadStringW(inst, p as u32, buf.as_mut_ptr() as u64, 1024);
        if n <= 1 {
            return u64::MAX;
        }
        let n = n as usize;
        let sep = buf[0];
        let mut start = 1;
        for k in 1..=n {
            if k == n || buf[k] == sep {
                let mut piece = [0u16; 1024];
                piece[..k - start].copy_from_slice(&buf[start..k]);
                if let Some(at) = pool.insert(pool.len()) {
                    ptr::write_u64(at, ctl::dup(piece.as_ptr() as u64, false));
                }
                start = k + 1;
            }
        }
        return first;
    }
    if p == 0 {
        return u64::MAX;
    }
    let mut s = p;
    loop {
        let (n, unit) = if ansi { (ptr::strlen(s), 1) } else { (ptr::wcslen(s), 2) };
        if n == 0 {
            break;
        }
        if let Some(at) = pool.insert(pool.len()) {
            ptr::write_u64(at, ctl::dup(s, ansi));
        }
        s += unit * (n as u64 + 1);
    }
    first
}

/// TB_ADDBITMAP: images from a bitmap handle (hInst NULL, nID the
/// HBITMAP) into the toolbar's own image list; the index of the first.
fn add_bitmap(h: u64, b: u64, count: u64, p: u64) -> u64 {
    if p == 0 {
        return u64::MAX;
    }
    let (inst, id) = (ptr::read_u64(p), ptr::read_u64(p + 8));
    if inst != 0 {
        // HINST_COMMCTRL's standard bitmaps and a module's bitmap resource
        // are not drawn (D440).
        if get(b, S_NOTED) & 1 == 0 {
            set(b, S_NOTED, get(b, S_NOTED) | 1);
            let what: &[u8] =
                if inst == HINST_COMMCTRL { b"the standard bitmaps (HINST_COMMCTRL)" } else { b"a bitmap resource" };
            crate::log(&[b"comctl32: toolbar TB_ADDBITMAP of ", what, b" adds blank images (D440)"]);
        }
    }
    let (bw, bh) = bitmap_size(b);
    let mut list = get(b, S_IL_OWN);
    if list == 0 {
        list = il::ImageList_Create(bw, bh, 0x20 | 0x1, 8, 8);
        set(b, S_IL_OWN, list);
        if get(b, S_IL) == 0 {
            set(b, S_IL, list);
        }
    }
    let first = il::ImageList_GetImageCount(list).max(0) as u64;
    if inst == 0 && id != 0 {
        il::ImageList_AddMasked(list, id, 0xC0C0C0);
    } else {
        // Blank images keep the indexes the program counts on.
        let blank = im::CreateBitmap(bw * count.max(1) as i32, bh, 1, 32, 0);
        il::ImageList_Add(list, blank, 0);
        im::DeleteObject(blank);
    }
    changed(h, b);
    first
}

fn set_state_bit(h: u64, b: u64, id: u64, bit: u8, on: bool) -> u64 {
    let Some(i) = index_of(b, id) else { return 0 };
    let at = buttons(b).at(i);
    let old = state(at);
    let new = if on { old | bit } else { old & !bit };
    // Checking a button of a check group unchecks its group's others.
    if bit == tb::TBSTATE_CHECKED && on && bstyle(at) & tb::BTNS_GROUP != 0 {
        uncheck_group(b, i);
    }
    ptr::write_u8(at + B_STATE, new);
    if (old ^ new) & tb::TBSTATE_HIDDEN != 0 {
        changed(h, b);
    } else {
        ctl::redraw_rect(h, rect(b, i));
    }
    1
}

/// The group of check button `i` (adjacent BTNS_GROUP buttons): every
/// other button unchecked.
fn uncheck_group(b: u64, i: usize) {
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
        ptr::write_u8(at + B_STATE, state(at) & !tb::TBSTATE_CHECKED);
    }
}

fn is_state(b: u64, id: u64, bit: u8) -> u64 {
    match index_of(b, id) {
        Some(i) => u64::from(state(buttons(b).at(i)) & bit != 0),
        None => 0,
    }
}

/// TBBUTTONINFO's button: by index under TBIF_BYINDEX, else by command.
fn info_index(b: u64, wp: u64, p: u64) -> Option<usize> {
    if p == 0 || ptr::read_u32(p) < 32 {
        return None;
    }
    let mask = ptr::read_u32(p + 4);
    if mask & TBIF_BYINDEX != 0 { ((wp as usize) < buttons(b).len()).then_some(wp as usize) } else { index_of(b, wp) }
}

fn get_info(b: u64, i: usize, p: u64, ansi: bool) {
    let at = buttons(b).at(i);
    let mask = ptr::read_u32(p + 4);
    if mask & TBIF_COMMAND != 0 {
        ptr::write_u32(p + 8, ptr::read_u32(at + B_ID));
    }
    if mask & TBIF_IMAGE != 0 {
        ptr::write_u32(p + 12, ptr::read_u32(at + B_BITMAP));
    }
    if mask & TBIF_STATE != 0 {
        ptr::write_u8(p + 16, state(at));
    }
    if mask & TBIF_STYLE != 0 {
        ptr::write_u8(p + 17, bstyle(at));
    }
    if mask & TBIF_SIZE != 0 {
        ptr::write_u16(p + 18, rect(b, i).width() as u16);
    }
    if mask & TBIF_LPARAM != 0 {
        ptr::write_u64(p + 24, ptr::read_u64(at + B_DATA));
    }
    if mask & TBIF_TEXT != 0 {
        ctl::put(ptr::read_u64(p + 32), ptr::read_u32(p + 40) as i32, text(b, i), ansi);
    }
}

fn set_info(h: u64, b: u64, i: usize, p: u64, ansi: bool) {
    let at = buttons(b).at(i);
    let mask = ptr::read_u32(p + 4);
    if mask & TBIF_COMMAND != 0 {
        ptr::write_u32(at + B_ID, ptr::read_u32(p + 8));
    }
    if mask & TBIF_IMAGE != 0 {
        ptr::write_u32(at + B_BITMAP, ptr::read_u32(p + 12));
    }
    if mask & TBIF_STATE != 0 {
        ptr::write_u8(at + B_STATE, ptr::read_u8(p + 16));
    }
    if mask & TBIF_STYLE != 0 {
        ptr::write_u8(at + B_STYLE, ptr::read_u8(p + 17));
    }
    if mask & TBIF_SIZE != 0 {
        ptr::write_u32(at + B_CX, u32::from(ptr::read_u16(p + 18)));
    }
    if mask & TBIF_LPARAM != 0 {
        ptr::write_u64(at + B_DATA, ptr::read_u64(p + 24));
    }
    if mask & TBIF_TEXT != 0 {
        ctl::free_text(ptr::read_u64(at + B_TEXT));
        ptr::write_u64(at + B_TEXT, ctl::dup(ptr::read_u64(p + 32), ansi));
    }
    changed(h, b);
}

// ------------------------------------------------------------ drawing

fn custom_state(b: u64, i: usize, at: u64) -> u32 {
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
    if get(b, S_HOT) == i as u64 {
        v |= CDIS_HOT;
    }
    v
}

/// The image index of button `i`: its iBitmap, or what TBN_GETDISPINFO
/// answers for I_IMAGECALLBACK.
fn image_of(h: u64, b: u64, i: usize) -> i32 {
    let at = buttons(b).at(i);
    let img = ptr::read_u32(at + B_BITMAP) as i32;
    if img != I_IMAGECALLBACK {
        return img;
    }
    // NMTBDISPINFOW: dwMask, idCommand, lParam, iImage, pszText, cchText.
    let mut nm = [0u8; 64];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u32(p + 24, 1);
    ptr::write_u32(p + 28, ptr::read_u32(at + B_ID));
    ptr::write_u64(p + 32, ptr::read_u64(at + B_DATA));
    ptr::write_u32(p + 40, u32::MAX);
    ctl::notify(h, p, TBN_GETDISPINFOW);
    let got = ptr::read_u32(p + 40) as i32;
    if ptr::read_u32(p + 24) & 0x1000_0000 != 0 {
        ptr::write_u32(at + B_BITMAP, got as u32);
    }
    got
}

fn draw_button(h: u64, b: u64, hdc: u64, m: &Metrics, i: usize, nm: u64, item_draw: bool) {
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
    // NMTBCUSTOMDRAW's colours, filled with the defaults first.
    ptr::write_u32(nm + 104, im::GetSysColor(COLOR_BTNTEXT));
    ptr::write_u32(nm + 112, im::GetSysColor(COLOR_HIGHLIGHTTEXT));
    ptr::write_u32(nm + 116, im::GetSysColor(COLOR_BTNFACE));
    ptr::write_u32(nm + 120, im::GetSysColor(COLOR_BTNHIGHLIGHT));
    ptr::write_u32(nm + 124, im::GetSysColor(COLOR_HIGHLIGHT));
    ptr::write_u32(nm + 144, TRANSPARENT as u32);
    let mut answer = 0;
    if item_draw {
        answer = ctl::custom_draw(
            h,
            nm,
            CDDS_ITEM | CDDS_PREPAINT,
            hdc,
            r,
            u64::from(ptr::read_u32(at + B_ID)),
            cstate,
            ptr::read_u64(at + B_DATA),
        );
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
        let c =
            if hot && answer & TBCDRF_HILITEHOTTRACK != 0 { ptr::read_u32(nm + 124) } else { ptr::read_u32(nm + 116) };
        ctl::fill_rgb(hdc, r, c);
    } else if checked && !pressed && !hot && answer & TBCDRF_NOBACKGROUND == 0 {
        ctl::fill(hdc, face, 22);
    }
    if answer & TBCDRF_NOEDGES == 0 {
        if pressed && !(split && get(b, S_ARROW) != 0) || checked {
            ctl::edge(hdc, face, if flat { BDR_SUNKENOUTER } else { EDGE_SUNKEN }, BF_RECT);
        } else if !flat {
            ctl::edge(hdc, face, EDGE_RAISED, BF_RECT | BF_SOFT);
        } else if hot {
            ctl::edge(hdc, face, 0x4, BF_RECT);
        }
        if split {
            let arrow = tb::arrow_part(r);
            let down = pressed && get(b, S_ARROW) != 0;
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
    let font = ctl::font(b);
    let text_h = if shows { ctl::font_height(h, font) } else { 0 };
    let (img_r, text_r) = tb::content(m, content_r, shows, text_h, offset);
    let img = image_of(h, b, i);
    if img >= 0 {
        let list = if !enabled && get(b, S_IL_DIS) != 0 {
            get(b, S_IL_DIS)
        } else if pressed && get(b, S_IL_PRESSED) != 0 {
            get(b, S_IL_PRESSED)
        } else if hot && get(b, S_IL_HOT) != 0 {
            get(b, S_IL_HOT)
        } else {
            get(b, S_IL)
        };
        if list != 0 {
            il::ImageList_Draw(list, img & 0xFFFF, hdc, img_r.l, img_r.t, 1);
        }
    }
    if shows {
        let s = text(b, i);
        let mut format = DT_SINGLELINE | DT_END_ELLIPSIS;
        format |= if m.style & tb::TBSTYLE_LIST != 0 { DT_VCENTER } else { DT_CENTER };
        if st & tb::BTNS_NOPREFIX != 0 {
            format |= DT_NOPREFIX;
        }
        let dt = get(b, S_DTFLAGS);
        let mask = (dt >> 32) as u32;
        format = (format & !mask) | (dt as u32 & mask);
        if enabled {
            let c = if hot && answer & TBCDRF_HILITEHOTTRACK != 0 {
                ptr::read_u32(nm + 112)
            } else {
                ptr::read_u32(nm + 104)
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
        let d = i32::from(pressed && get(b, S_ARROW) != 0);
        ctl::down_arrow(hdc, a.l + a.width() / 2 + d, a.t + a.height() / 2 + d, ink);
    } else if st & tb::BTNS_WHOLEDROPDOWN != 0 {
        ctl::down_arrow(hdc, r.r - tb::DROPDOWN / 2, r.t + r.height() / 2, ink);
    }
    if answer & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(
            h,
            nm,
            CDDS_ITEM | CDDS_POSTPAINT,
            hdc,
            r,
            u64::from(ptr::read_u32(at + B_ID)),
            cstate,
            ptr::read_u64(at + B_DATA),
        );
    }
}

fn paint(h: u64, b: u64, hdc: u64) {
    let m = metrics(h, b);
    let c = ctl::client(h);
    let mut nm = [0u8; 160];
    let p = ptr::addr_of(&mut nm);
    let first = ctl::custom_draw(h, p, CDDS_PREPAINT, hdc, c, 0, 0, 0);
    if first & CDRF_SKIPDEFAULT != 0 {
        return;
    }
    let old = im::SelectObject(hdc, ctl::font(b));
    if m.style & tb::CCS_NODIVIDER == 0 {
        ctl::line(hdc, 0, 0, c.r, 0, COLOR_BTNSHADOW);
        ctl::line(hdc, 0, 1, c.r, 1, COLOR_BTNHIGHLIGHT);
    }
    for i in 0..buttons(b).len() {
        draw_button(h, b, hdc, &m, i, p, first & CDRF_NOTIFYITEMDRAW != 0);
    }
    if first & CDRF_NOTIFYPOSTPAINT != 0 {
        ctl::custom_draw(h, p, CDDS_POSTPAINT, hdc, c, 0, 0, 0);
    }
    im::SelectObject(hdc, old);
}

/// WM_ERASEBKGND: TBSTYLE_CUSTOMERASE's CDDS_PREERASE first; the
/// parent's background under TBSTYLE_TRANSPARENT, else the button face.
fn erase(h: u64, b: u64, hdc: u64) -> u64 {
    let c = ctl::client(h);
    let style = ctl::style(h);
    let mut nm = [0u8; 160];
    let p = ptr::addr_of(&mut nm);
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
fn button_at(b: u64, x: i32, y: i32) -> Option<usize> {
    let a = buttons(b);
    (0..a.len()).find(|&i| {
        let at = a.at(i);
        state(at) & tb::TBSTATE_HIDDEN == 0 && controls::tabs::contains(rect(b, i), x, y)
    })
}

fn usable(b: u64, i: usize) -> bool {
    let at = buttons(b).at(i);
    bstyle(at) & tb::BTNS_SEP == 0 && state(at) & tb::TBSTATE_ENABLED != 0
}

fn set_hot(h: u64, b: u64, new: i64, flags: u32) {
    let old = get(b, S_HOT) as i64;
    if old == new {
        return;
    }
    // NMTBHOTITEM: idOld, idNew, dwFlags; nonzero keeps the old one.
    let id = |i: i64| {
        if i >= 0 && (i as usize) < buttons(b).len() { ptr::read_u32(buttons(b).at(i as usize) + B_ID) } else { 0 }
    };
    let mut nm = [0u8; 40];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u32(p + 24, id(old));
    ptr::write_u32(p + 28, id(new));
    ptr::write_u32(p + 32, flags | if new < 0 { 0x20 } else { 0 });
    if ctl::notify(h, p, TBN_HOTITEMCHANGE) != 0 {
        return;
    }
    set(b, S_HOT, new as u64);
    for i in [old, new] {
        if i >= 0 && (i as usize) < buttons(b).len() {
            ctl::redraw_rect(h, rect(b, i as usize));
        }
    }
}

/// TBN_DROPDOWN for button `i`; the answer (TBDDRET_*).
fn dropdown(h: u64, b: u64, i: usize) -> u64 {
    let at = buttons(b).at(i);
    let mut nm = [0u8; 96];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u32(p + 24, ptr::read_u32(at + B_ID));
    ptr::copy(p + 32, at + B_BITMAP, 8);
    ptr::write_u8(p + 40, state(at));
    ptr::write_u8(p + 41, bstyle(at));
    ptr::write_u64(p + 48, ptr::read_u64(at + B_DATA));
    ptr::write_u64(p + 56, ptr::read_u64(at + B_STRING));
    ctl::write_rect(p + 80, rect(b, i));
    ctl::notify(h, p, TBN_DROPDOWN)
}

fn press(h: u64, b: u64, x: i32, y: i32) {
    let Some(i) = button_at(b, x, y).filter(|&i| usable(b, i)) else { return };
    let at = buttons(b).at(i);
    let m = metrics(h, b);
    let bt = button_of(h, b, i, false);
    let on_arrow = tb::split_arrow(&m, &bt) && x >= tb::arrow_part(rect(b, i)).l;
    let whole =
        bt.style & tb::BTNS_DROPDOWN != 0 && !tb::split_arrow(&m, &bt) || bt.style & tb::BTNS_WHOLEDROPDOWN != 0;
    if on_arrow || whole {
        ptr::write_u8(at + B_STATE, state(at) | tb::TBSTATE_PRESSED);
        set(b, S_ARROW, u64::from(on_arrow));
        ctl::redraw_rect(h, rect(b, i));
        im::UpdateWindow(h);
        let r = dropdown(h, b, i);
        // TBDDRET_TREATPRESSED: a press of the button itself.
        if r != 2 || on_arrow {
            set(b, S_ARROW, 0);
            if i < buttons(b).len() {
                let at = buttons(b).at(i);
                ptr::write_u8(at + B_STATE, state(at) & !tb::TBSTATE_PRESSED);
                ctl::redraw_rect(h, rect(b, i));
            }
            return;
        }
        set(b, S_ARROW, 0);
    }
    ctl::notify_mouse(h, NM_LDOWN, u64::from(ptr::read_u32(at + B_ID)), ptr::read_u64(at + B_DATA), (x, y), 0);
    if i >= buttons(b).len() {
        return;
    }
    let at = buttons(b).at(i);
    ptr::write_u8(at + B_STATE, state(at) | tb::TBSTATE_PRESSED);
    set(b, S_PRESSED, i as u64 + 1);
    im::SetCapture(h);
    ctl::redraw_rect(h, rect(b, i));
}

fn release(h: u64, b: u64, x: i32, y: i32) {
    let p = get(b, S_PRESSED) as usize;
    if p == 0 {
        return;
    }
    set(b, S_PRESSED, 0);
    if im::GetCapture() == h {
        im::ReleaseCapture();
    }
    if p > buttons(b).len() {
        return;
    }
    let i = p - 1;
    let at = buttons(b).at(i);
    ptr::write_u8(at + B_STATE, state(at) & !tb::TBSTATE_PRESSED);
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
                ptr::write_u8(at + B_STATE, state(at) | tb::TBSTATE_CHECKED);
            }
        } else {
            ptr::write_u8(at + B_STATE, state(at) ^ tb::TBSTATE_CHECKED);
        }
        ctl::redraw(h);
    }
    let id = ptr::read_u32(at + B_ID);
    ctl::notify_mouse(h, NM_CLICK, u64::from(id), ptr::read_u64(at + B_DATA), (x, y), 0);
    // WM_COMMAND with BN_CLICKED to the parent (or TB_SETPARENT's window).
    let parent = common(b, cc::parent);
    if parent != 0 {
        im::SendMessageW(parent, WM_COMMAND, u64::from(id & 0xFFFF), h);
    }
}

/// The tooltip asks for a button's text: the parent's answer to
/// TTN_GETDISPINFO, else TBN_GETINFOTIP's, else the button's label (a
/// label not shown is the button's tooltip, Learn's
/// TBSTYLE_EX_MIXEDBUTTONS).
fn tip_text(h: u64, b: u64, wp: u64, lp: u64, ansi: bool) -> u64 {
    let r = ctl::forward(h, WM_NOTIFY, wp, lp);
    let given = ptr::read_u64(lp + 24);
    let buf = lp + 32;
    let empty = |p: u64| p == 0 || if ansi { ptr::read_u8(p) == 0 } else { ptr::read_u16(p) == 0 };
    if !(empty(given) && empty(buf)) && given != TEXT_CALLBACK {
        return r;
    }
    let id = ptr::read_u64(lp + 8);
    let Some(i) = index_of(b, id) else { return r };
    let at = buttons(b).at(i);
    let mut tip = [0u16; 80];
    let mut nm = [0u8; 56];
    let p = ptr::addr_of(&mut nm);
    ptr::write_u64(p + 24, tip.as_mut_ptr() as u64);
    ptr::write_u32(p + 32, 80);
    ptr::write_u32(p + 36, ptr::read_u32(at + B_ID));
    ptr::write_u64(p + 40, ptr::read_u64(at + B_DATA));
    ctl::notify(h, p, TBN_GETINFOTIPW);
    let src = if tip[0] != 0 { tip.as_ptr() as u64 } else { text(b, i) };
    if ctl::len(src) > 0 {
        ctl::put(buf, 80, src, ansi);
        ptr::write_u64(lp + 24, buf);
    }
    r
}

pub(crate) fn register() -> bool {
    let p = proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    ctl::register_class(&CLASS, 0x8, p as usize as u64, 32512, 0)
}

fn limited(b: u64, bit: u64, what: &[u8]) {
    if get(b, S_NOTED) & bit == 0 {
        set(b, S_NOTED, get(b, S_NOTED) | bit);
        crate::log(&[b"comctl32: toolbar ", what, b" is not implemented (D440)"]);
    }
}

extern "system" fn proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let b = ctl::block(h);
    if b != 0 && (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&m) {
        ctl::relay(get(b, S_TIP), h, m, wp, lp);
    }
    match m {
        WM_NCCREATE => {
            if !ctl::create_block(h, lp, SLOTS) {
                return 0;
            }
            let b = ctl::block(h);
            set(b, S_HOT, u64::MAX);
            im::DefWindowProcW(h, m, wp, lp)
        }
        WM_CREATE => {
            if ctl::style(h) & tb::TBSTYLE_TOOLTIPS != 0 {
                let tip = ctl::make_tooltip(h);
                set(b, S_TIP, tip);
                set(b, S_OWN_TIP, 1);
                // NMTOOLTIPSCREATED.
                let mut nm = [0u8; 32];
                let p = ptr::addr_of(&mut nm);
                ptr::write_u64(p + 24, tip);
                ctl::notify(h, p, NM_TOOLTIPSCREATED);
            }
            autosize(h, b);
            0
        }
        WM_DESTROY => {
            if get(b, S_OWN_TIP) != 0 && get(b, S_TIP) != 0 {
                im::DestroyWindow(get(b, S_TIP));
            }
            set(b, S_TIP, 0);
            let a = buttons(b);
            for i in 0..a.len() {
                ctl::free_text(ptr::read_u64(a.at(i) + B_TEXT));
            }
            a.clear();
            let pool = strings(b);
            for i in 0..pool.len() {
                ctl::free_text(ptr::read_u64(pool.at(i)));
            }
            pool.clear();
            tools(b).clear();
            if get(b, S_IL_OWN) != 0 {
                il::ImageList_Destroy(get(b, S_IL_OWN));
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
            set_common(b, cc::font, wp);
            changed(h, b);
            0
        }
        WM_GETFONT => common(b, cc::font),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = ctl::point(lp);
            press(h, b, x, y);
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = ctl::point(lp);
            let had = get(b, S_PRESSED) != 0;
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
                    (u64::from(ptr::read_u32(at + B_ID)), ptr::read_u64(at + B_DATA))
                }
                None => (u64::MAX, 0),
            };
            ctl::notify_mouse(h, NM_RCLICK, id, data, (x, y), 0);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = ctl::point(lp);
            let p = get(b, S_PRESSED) as usize;
            if p != 0 && p <= buttons(b).len() {
                // The pressed look follows the cursor in and out.
                let at = buttons(b).at(p - 1);
                let inside = controls::tabs::contains(rect(b, p - 1), x, y);
                let s = state(at);
                let n = if inside { s | tb::TBSTATE_PRESSED } else { s & !tb::TBSTATE_PRESSED };
                if n != s {
                    ptr::write_u8(at + B_STATE, n);
                    ctl::redraw_rect(h, rect(b, p - 1));
                }
            }
            if ctl::style(h) & tb::TBSTYLE_FLAT != 0 || get(b, S_HOT) as i64 >= 0 {
                let new = button_at(b, x, y).filter(|&i| usable(b, i)).map_or(-1, |i| i as i64);
                set_hot(h, b, new, 1);
                ctl::track_leave(h);
            }
            0
        }
        WM_MOUSELEAVE => {
            if get(b, S_PRESSED) == 0 {
                set_hot(h, b, -1, 1);
            }
            0
        }
        WM_CAPTURECHANGED => {
            let p = get(b, S_PRESSED) as usize;
            if p != 0 && lp != h {
                set(b, S_PRESSED, 0);
                if p <= buttons(b).len() {
                    let at = buttons(b).at(p - 1);
                    ptr::write_u8(at + B_STATE, state(at) & !tb::TBSTATE_PRESSED);
                    ctl::redraw_rect(h, rect(b, p - 1));
                }
            }
            0
        }
        WM_NOTIFY => {
            let code = ptr::read_u32(lp + 16) as i32;
            if lp != 0 && ptr::read_u64(lp) == get(b, S_TIP) && (code == TTN_GETDISPINFOW || code == TTN_GETDISPINFOA) {
                return tip_text(h, b, wp, lp, code == TTN_GETDISPINFOA);
            }
            ctl::forward(h, m, wp, lp)
        }
        WM_NOTIFYFORMAT => ctl::notify_format(h, b, lp),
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
                ptr::write_u8(at + B_STATE, lp as u8);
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
        TB_ADDBUTTONSA | TB_ADDBUTTONSW => insert(h, b, buttons(b).len(), wp as usize, lp, m == TB_ADDBUTTONSA),
        TB_INSERTBUTTONA | TB_INSERTBUTTONW => {
            let i = wp as i32;
            let at = if i < 0 { buttons(b).len() } else { (i as usize).min(buttons(b).len()) };
            insert(h, b, at, 1, lp, m == TB_INSERTBUTTONA)
        }
        TB_DELETEBUTTON => delete(h, b, wp as usize),
        TB_GETBUTTON => {
            if wp as usize >= buttons(b).len() || lp == 0 {
                return 0;
            }
            let at = buttons(b).at(wp as usize);
            ptr::fill(lp, 32, 0);
            ptr::write_u32(lp, ptr::read_u32(at + B_BITMAP));
            ptr::write_u32(lp + 4, ptr::read_u32(at + B_ID));
            ptr::write_u8(lp + 8, state(at));
            ptr::write_u8(lp + 9, bstyle(at));
            ptr::write_u64(lp + 16, ptr::read_u64(at + B_DATA));
            ptr::write_u64(lp + 24, ptr::read_u64(at + B_STRING));
            1
        }
        TB_BUTTONCOUNT => buttons(b).len() as u64,
        TB_COMMANDTOINDEX => index_of(b, wp).map_or(u64::MAX, |i| i as u64),
        TB_ADDSTRINGA | TB_ADDSTRINGW => {
            let r = add_strings(b, wp, lp, m == TB_ADDSTRINGA);
            changed(h, b);
            r
        }
        TB_GETITEMRECT => {
            let i = wp as usize;
            if i >= buttons(b).len() || state(buttons(b).at(i)) & tb::TBSTATE_HIDDEN != 0 {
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
            if i >= buttons(b).len() || lp == 0 {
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
            set(b, S_STRUCT, wp);
            0
        }
        TB_SETBUTTONSIZE => {
            set(b, S_BTNSIZE, lp & 0xFFFF_FFFF);
            changed(h, b);
            1
        }
        TB_SETBITMAPSIZE => {
            set(b, S_BMPSIZE, lp & 0xFFFF_FFFF);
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
        TB_GETTOOLTIPS => get(b, S_TIP),
        TB_SETTOOLTIPS => {
            tools(b).clear();
            set(b, S_TIP, wp);
            set(b, S_OWN_TIP, 0);
            relayout(h, b);
            0
        }
        TB_SETPARENT => {
            let old = common(b, cc::parent);
            set_common(b, cc::parent, wp);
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
        TB_GETROWS => get(b, S_ROWS).max(1),
        TB_SETCMDID => {
            if (wp as usize) < buttons(b).len() {
                ptr::write_u32(buttons(b).at(wp as usize) + B_ID, lp as u32);
                relayout(h, b);
                1
            } else {
                0
            }
        }
        TB_CHANGEBITMAP => match index_of(b, wp) {
            Some(i) => {
                ptr::write_u32(buttons(b).at(i) + B_BITMAP, lp as u32);
                ctl::redraw_rect(h, rect(b, i));
                1
            }
            None => 0,
        },
        TB_GETBITMAP => index_of(b, wp).map_or(0, |i| u64::from(ptr::read_u32(buttons(b).at(i) + B_BITMAP))),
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
            set(b, S_INDENT, wp & 0xFFFF_FFFF);
            changed(h, b);
            1
        }
        TB_SETIMAGELIST | TB_SETHOTIMAGELIST | TB_SETDISABLEDIMAGELIST | TB_SETPRESSEDIMAGELIST => {
            let slot = match m {
                TB_SETIMAGELIST => S_IL,
                TB_SETHOTIMAGELIST => S_IL_HOT,
                TB_SETDISABLEDIMAGELIST => S_IL_DIS,
                _ => S_IL_PRESSED,
            };
            let old = get(b, slot);
            set(b, slot, lp);
            changed(h, b);
            old
        }
        TB_GETIMAGELIST => get(b, S_IL),
        TB_GETHOTIMAGELIST => get(b, S_IL_HOT),
        TB_GETDISABLEDIMAGELIST => get(b, S_IL_DIS),
        TB_GETPRESSEDIMAGELIST => get(b, S_IL_PRESSED),
        TB_GETIMAGELISTCOUNT => u64::from(get(b, S_IL) != 0),
        TB_SETSTYLE => {
            im::SetWindowLongPtrW(h, GWL_STYLE, lp & 0xFFFF_FFFF);
            changed(h, b);
            0
        }
        TB_GETSTYLE => u64::from(ctl::style(h)),
        TB_SETBUTTONWIDTH => {
            set(b, S_BUTTONWIDTH, lp & 0xFFFF_FFFF);
            1
        }
        TB_SETMAXTEXTROWS => {
            set(b, S_TEXTROWS, wp + 1);
            changed(h, b);
            1
        }
        TB_GETTEXTROWS => match get(b, S_TEXTROWS) {
            0 => 1,
            n => n - 1,
        },
        TB_GETOBJECT => 0x8000_4002, // E_NOINTERFACE
        TB_GETBUTTONINFOA | TB_GETBUTTONINFOW => match info_index(b, wp, lp) {
            Some(i) => {
                get_info(b, i, lp, m == TB_GETBUTTONINFOA);
                i as u64
            }
            None => u64::MAX,
        },
        TB_SETBUTTONINFOA | TB_SETBUTTONINFOW => match info_index(b, wp, lp) {
            Some(i) => {
                set_info(h, b, i, lp, m == TB_SETBUTTONINFOA);
                1
            }
            None => 0,
        },
        TB_HITTEST => {
            if lp == 0 {
                return u64::MAX;
            }
            let (x, y) = (ptr::read_u32(lp) as i32, ptr::read_u32(lp + 4) as i32);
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
            let old = get(b, S_DTFLAGS) as u32;
            set(b, S_DTFLAGS, ((wp & 0xFFFF_FFFF) << 32) | (lp & wp & 0xFFFF_FFFF));
            u64::from(old)
        }
        TB_GETHOTITEM => get(b, S_HOT) as i64 as i32 as i64 as u64,
        TB_SETHOTITEM | TB_SETHOTITEM2 => {
            let old = get(b, S_HOT);
            let i = wp as i32 as i64;
            let i = if i >= 0 && (i as usize) < buttons(b).len() && usable(b, i as usize) { i } else { -1 };
            set_hot(h, b, i, if m == TB_SETHOTITEM2 { lp as u32 } else { 0 });
            old as i64 as i32 as i64 as u64
        }
        TB_SETANCHORHIGHLIGHT => {
            let old = get(b, S_ANCHOR);
            set(b, S_ANCHOR, u64::from(wp != 0));
            old
        }
        TB_GETANCHORHIGHLIGHT => get(b, S_ANCHOR),
        TB_MAPACCELERATORA | TB_MAPACCELERATORW => {
            let ch = wp as u16 | 0x20;
            let a = buttons(b);
            for i in 0..a.len() {
                let s = text(b, i);
                let n = ctl::len(s);
                for k in 0..n.saturating_sub(1) {
                    if ptr::read_u16(s + 2 * k as u64) == u16::from(b'&')
                        && ptr::read_u16(s + 2 * k as u64 + 2) | 0x20 == ch
                    {
                        if lp != 0 {
                            ptr::write_u32(lp, ptr::read_u32(a.at(i) + B_ID));
                        }
                        return 1;
                    }
                }
            }
            0
        }
        TB_GETINSERTMARK => {
            if lp != 0 {
                let v = get(b, S_INSERTMARK);
                let i = if v == 0 { -1 } else { (v as u32 as i32) - 1 };
                ptr::write_u32(lp, i as u32);
                ptr::write_u32(lp + 4, (v >> 32) as u32);
            }
            0
        }
        TB_SETINSERTMARK => {
            if lp != 0 {
                let i = ptr::read_u32(lp) as i32;
                let v = u64::from((i + 1) as u32) | (u64::from(ptr::read_u32(lp + 4)) << 32);
                set(b, S_INSERTMARK, v);
            }
            0
        }
        TB_INSERTMARKHITTEST => 0,
        TB_SETINSERTMARKCOLOR => {
            let old = get(b, S_INSERTCLR);
            set(b, S_INSERTCLR, lp & 0xFFFF_FFFF);
            old
        }
        TB_GETINSERTMARKCOLOR => get(b, S_INSERTCLR),
        TB_MOVEBUTTON => {
            let n = buttons(b).len();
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
            let (_, w, hh) = tb::layout(&mt, buttons(b).len(), &|i| button_of(h, b, i, true), &mut |_, _| {});
            if m == TB_GETIDEALSIZE && wp != 0 {
                ptr::write_u32(lp + 4, hh as u32);
            } else if m == TB_GETIDEALSIZE {
                ptr::write_u32(lp, w as u32);
            } else {
                ptr::write_u32(lp, w as u32);
                ptr::write_u32(lp + 4, hh as u32);
            }
            1
        }
        TB_SETEXTENDEDSTYLE => {
            let old = get(b, S_EXSTYLE);
            let mask = if wp == 0 { 0xFFFF_FFFF } else { wp };
            set(b, S_EXSTYLE, (old & !mask) | (lp & mask));
            changed(h, b);
            old
        }
        TB_GETEXTENDEDSTYLE => get(b, S_EXSTYLE),
        TB_GETPADDING => {
            let (px, py) = pair(get(b, S_PADDING), tb::PADDING);
            ctl::pack(px, py) & 0xFFFF_FFFF
        }
        TB_SETPADDING => {
            let (px, py) = pair(get(b, S_PADDING), tb::PADDING);
            set(b, S_PADDING, lp & 0xFFFF_FFFF);
            changed(h, b);
            ctl::pack(px, py) & 0xFFFF_FFFF
        }
        TB_GETMETRICS | TB_SETMETRICS => {
            // TBMETRICS: cbSize, dwMask, cxPad, cyPad, cxBarPad, cyBarPad,
            // cxButtonSpacing, cyButtonSpacing.
            if lp == 0 {
                return 0;
            }
            let mask = ptr::read_u32(lp + 4);
            let fields = [(1u32, S_PADDING, tb::PADDING, 8u64), (2, S_BARPAD, (0, 0), 16), (4, S_SPACING, (0, 0), 24)];
            for (bit, slot, default, at) in fields {
                if mask & bit == 0 {
                    continue;
                }
                if m == TB_GETMETRICS {
                    let (x, y) = pair(get(b, slot), default);
                    ptr::write_u32(lp + at, x as u32);
                    ptr::write_u32(lp + at + 4, y as u32);
                } else {
                    let (x, y) = (ptr::read_u32(lp + at) as i32, ptr::read_u32(lp + at + 4) as i32);
                    set(b, slot, ctl::pack(x, y) & 0xFFFF_FFFF | if x == 0 && y == 0 { 1 << 40 } else { 0 });
                }
            }
            if m == TB_SETMETRICS {
                changed(h, b);
            }
            0
        }
        TB_GETSTRINGA | TB_GETSTRINGW => {
            let (max, i) = (wp as u16 as i32, (wp >> 16) as u16 as usize);
            let pool = strings(b);
            if i >= pool.len() {
                return u64::MAX;
            }
            let s = ptr::read_u64(pool.at(i));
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
