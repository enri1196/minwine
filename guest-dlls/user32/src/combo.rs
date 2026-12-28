//! The ComboBox and ComboLBox classes (M9 Task 26, D371, D396).
//!
//! A combo box is a face (an Edit child, id 1001, or the selected item
//! drawn), a button, and a list: a ComboLBox, the ListBox procedure under
//! LBS_COMBOBOX. A simple combo box's list is its child; a drop-down's is
//! a WS_CHILD window of the desktop (run r3 ctl-combo-list-*), shown as an
//! SDL popup of the combo box's toplevel while dropped, holding the
//! capture (`state-ctl-cb-dropped`). The combo box forwards its children's
//! WM_CTLCOLOR* and owner-draw messages to its parent and turns their
//! notifications into CBN_*.

use crate::old::controls::{fill_brush, invalidate, rect_of, select, send, set_bk_mode, style_of};
use crate::old::imports::HeapBlock;
use crate::old::listbox as lbm;
use crate::old::ptr::GuestPtr;
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use controls::boxtext::{
    CB_ADDSTRING, CB_DIR, CB_FINDSTRING, CB_FINDSTRINGEXACT, CB_GETLBTEXT, CB_GETLBTEXTLEN, CB_INSERTSTRING,
    CB_SELECTSTRING,
};
use core::mem::size_of;
use guest_common::field;
use nt_types::abi::{
    ComboBoxInfo, CompareItemStruct, CreateStructW, DeleteItemStruct, DrawItemStruct, MeasureItemStruct, Msg,
    TextMetricW,
};
use nt_types::window as op;
use nt_types::{Ptr, SPtr};

const WM_CREATE: u32 = 0x01;
const WM_DESTROY: u32 = 0x02;
const WM_NCCREATE: u32 = 0x81;
const WM_NCDESTROY: u32 = 0x82;
const WM_SIZE: u32 = 0x05;
const WM_SETFOCUS: u32 = 0x07;
const WM_KILLFOCUS: u32 = 0x08;
const WM_ENABLE: u32 = 0x0A;
const WM_SETTEXT: u32 = 0x0C;
const WM_GETTEXT: u32 = 0x0D;
const WM_GETTEXTLENGTH: u32 = 0x0E;
const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const WM_DRAWITEM: u32 = 0x2B;
const WM_MEASUREITEM: u32 = 0x2C;
const WM_DELETEITEM: u32 = 0x2D;
const WM_COMPAREITEM: u32 = 0x39;
const WM_GETDLGCODE: u32 = 0x87;
const WM_KEYDOWN: u32 = 0x100;
const WM_SYSKEYDOWN: u32 = 0x104;
const WM_CHAR: u32 = 0x102;
const WM_COMMAND: u32 = 0x111;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONUP: u32 = 0x202;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_MOUSEWHEEL: u32 = 0x20A;
const WM_CAPTURECHANGED: u32 = 0x215;
const WM_CTLCOLOREDIT: u32 = 0x133;

const CB_GETEDITSEL: u32 = 0x140;
const CB_LIMITTEXT: u32 = 0x141;
const CB_SETEDITSEL: u32 = 0x142;
const CB_DELETESTRING: u32 = 0x144;
const CB_GETCOUNT: u32 = 0x146;
const CB_GETCURSEL: u32 = 0x147;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_SETCURSEL: u32 = 0x14E;
const CB_SHOWDROPDOWN: u32 = 0x14F;
const CB_GETITEMDATA: u32 = 0x150;
const CB_SETITEMDATA: u32 = 0x151;
const CB_GETDROPPEDCONTROLRECT: u32 = 0x152;
const CB_SETITEMHEIGHT: u32 = 0x153;
const CB_GETITEMHEIGHT: u32 = 0x154;
const CB_SETEXTENDEDUI: u32 = 0x155;
const CB_GETEXTENDEDUI: u32 = 0x156;
const CB_GETDROPPEDSTATE: u32 = 0x157;
const CB_SETLOCALE: u32 = 0x159;
const CB_GETLOCALE: u32 = 0x15A;
const CB_GETTOPINDEX: u32 = 0x15B;
const CB_SETTOPINDEX: u32 = 0x15C;
const CB_GETHORIZONTALEXTENT: u32 = 0x15D;
const CB_SETHORIZONTALEXTENT: u32 = 0x15E;
const CB_GETDROPPEDWIDTH: u32 = 0x15F;
const CB_SETDROPPEDWIDTH: u32 = 0x160;
const CB_INITSTORAGE: u32 = 0x161;
const CB_GETCOMBOBOXINFO: u32 = 0x164;

const CBN_SELCHANGE: u32 = 1;
const CBN_DBLCLK: u32 = 2;
const CBN_SETFOCUS: u32 = 3;
const CBN_KILLFOCUS: u32 = 4;
const CBN_EDITCHANGE: u32 = 5;
const CBN_EDITUPDATE: u32 = 6;
const CBN_DROPDOWN: u32 = 7;
const CBN_CLOSEUP: u32 = 8;
const CBN_SELENDOK: u32 = 9;
const CBN_SELENDCANCEL: u32 = 10;

const CBS_SIMPLE: u32 = 1;
const CBS_DROPDOWNLIST: u32 = 3;
const CBS_OWNERDRAWFIXED: u32 = 0x10;
const CBS_OWNERDRAWVARIABLE: u32 = 0x20;
const CBS_AUTOHSCROLL: u32 = 0x40;
const CBS_OEMCONVERT: u32 = 0x80;
const CBS_SORT: u32 = 0x100;
const CBS_HASSTRINGS: u32 = 0x200;
const CBS_NOINTEGRALHEIGHT: u32 = 0x400;
const CBS_DISABLENOSCROLL: u32 = 0x800;
const CBS_UPPERCASE: u32 = 0x2000;
const CBS_LOWERCASE: u32 = 0x4000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const LBS_NOTIFY: u32 = 0x1;
const LBS_SORT: u32 = 0x2;
const LBS_OWNERDRAWFIXED: u32 = 0x10;
const LBS_OWNERDRAWVARIABLE: u32 = 0x20;
const LBS_HASSTRINGS: u32 = 0x40;
const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
const LBS_DISABLENOSCROLL: u32 = 0x1000;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_OEMCONVERT: u32 = 0x400;
const ES_UPPERCASE: u32 = 0x8;
const ES_LOWERCASE: u32 = 0x10;
const DLGC_WANTMESSAGE: u64 = 0x4;
const CB_ERR: u64 = u64::MAX;
const INVALID_COMBOBOX_MESSAGE: u32 = 1422;
const INVALID_PARAMETER: u32 = 87;
const COLOR_HIGHLIGHT: i32 = 13;
const COLOR_HIGHLIGHTTEXT: i32 = 14;
const COLOR_GRAYTEXT: i32 = 17;
const ODT_COMBOBOX: u32 = 3;
const ODS_COMBOBOXEDIT: u32 = 0x1000;
/// The edit's control id (run r3 ctl-combo-drop-item-id 1001).
const EDIT_ID: u64 = 1001;
/// The ComboLBox's style beyond the list kind's bits (run r3
/// ctl-combo-list-style 0x44808041: WS_CHILD | WS_CLIPSIBLINGS |
/// WS_BORDER | LBS_COMBOBOX | LBS_HASSTRINGS | LBS_NOTIFY).
const LIST_STYLE: u32 = WS_CHILD | WS_CLIPSIBLINGS | WS_BORDER | lbm::LBS_COMBOBOX | LBS_NOTIFY;

const COMBOBOX: &[u16] = &[67, 111, 109, 98, 111, 66, 111, 120, 0];
const COMBOLBOX: &[u16] = &[67, 111, 109, 98, 111, 76, 66, 111, 120, 0];
const EDIT: &[u16] = &[69, 100, 105, 116, 0];

/// Register ComboBox (style 0x8b) and ComboLBox (0x808), 8 extra bytes,
/// the arrow (run r3 ctl-classinfo-combobox, -combolbox).
pub(crate) fn register(instance: u64) {
    let c = combo_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let l = combolbox_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    crate::old::controls::class(COMBOBOX, 0x8B, c as usize as u64, instance, crate::old::controls::ARROW, 8);
    crate::old::controls::class(COMBOLBOX, 0x808, l as usize as u64, instance, crate::old::controls::ARROW, 8);
}

// ------------------------------------------------------------ state

const DROPPED: u32 = 1;
const FOCUSED: u32 = 2;
const EXTENDED_UI: u32 = 4;
/// The face's press holds the capture (the button drawn pushed) until it
/// comes up or the drag enters the list (D449).
const PRESSED: u32 = 8;
/// The dropped list's button came up: its LBN_SELCHANGE leaves the edit
/// to the close, after CBN_SELCHANGE (run r5
/// `t-cb-dd-click-button-click-item`: `P.cmd:C2,1 CE2.emsetsel`, D449).
const CHOOSING: u32 = 16;
/// EM_SETSEL's end for all the text, as the combo box sends it (run r5
/// `CE2.emsetsel:0,2147483647`).
const ALL: u64 = 0x7FFF_FFFF;
const MK_LBUTTON: u64 = 0x1;

nt_types::abi_struct! {
    // Before: 12 words (`WORDS`), the list at words 0-1, the edit at 2-3, then
    // font, flags, face, drop height, drop width, selection at drop and
    // scroll at 4 to 10, word 11 zero.
    #[layout(size = 48, no_padding)]
    /// The combo box's state between messages: the 48-byte block whose
    /// address is the window's extra slot 0 (a program can read it, or replace
    /// it with SetWindowLongPtr, so its size stays: D688 rule 3). [`load`]
    /// copies it out and [`save`] copies it back whole, each time through the
    /// slot; a copy is loaded again after a message that reaches the parent
    /// before it is used or saved (D688 rule 1).
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub(crate) struct State {
        list: u64 = 0,
        edit: u64 = 8,
        font: u32 = 16,
        flags: u32 = 20,
        /// The face's height, the dropped list's height, its width (0: the
        /// combo box's), the selection when the list dropped.
        face: i32 = 24,
        drop_h: i32 = 28,
        drop_w: i32 = 32,
        sel_at_drop: i32 = 36,
        /// The list's style bits the combo box gave it (its own scroll bars).
        scroll: u32 = 40,
        /// The last word, zero.
        _pad0: u32 = 44,
    }
}

fn block(h: u64) -> GuestPtr<State> {
    GuestPtr::new(crate::old::GetWindowLongPtrW(h, 0))
}

fn load(h: u64) -> Option<State> {
    let b = block(h);
    if b.is_null() {
        return None;
    }
    Some(b.read())
}

fn save(h: u64, st: &State) {
    let b = block(h);
    if b.is_null() {
        return;
    }
    b.write(State { _pad0: 0, ..*st });
}

fn kind(style: u32) -> u32 {
    style & 3
}

fn notify(h: u64, code: u32) {
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    if parent != 0 {
        let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
        send(parent, WM_COMMAND, u64::from(id & 0xFFFF) | (u64::from(code) << 16), h);
    }
}

fn list_send(st: &State, m: u32, wp: u64, lp: u64) -> u64 {
    if st.list == 0 { CB_ERR } else { send(st.list, m, wp, lp) }
}

fn cursel(st: &State) -> i32 {
    list_send(st, lbm::LB_GETCURSEL, 0, 0) as i32
}

// ------------------------------------------------------------ layout

fn button_width(h: u64) -> i32 {
    crate::old::geometry::GetSystemMetricsForDpi(2, crate::old::geometry::GetDpiForWindow(nt_types::narrow(h)))
}

/// The face's rectangle inside the sunken edge, less the button.
fn text_rect(h: u64, st: &State) -> Rc {
    let r = rect_of(h);
    let b = if kind(style_of(h)) == CBS_SIMPLE { 0 } else { button_width(h) };
    Rc { l: r.l + 2, t: r.t + 2, r: (r.r - 2 - b).max(r.l + 2), b: (r.t + st.face - 2).max(r.t + 2) }
}

fn button_rect(h: u64, st: &State) -> Rc {
    let r = rect_of(h);
    Rc { l: (r.r - 2 - button_width(h)).max(r.l), t: r.t + 2, r: r.r - 2, b: r.t + st.face - 2 }
}

/// The face's height: the font's line, the edit's margins and the edge.
fn face_height(h: u64, font: u32) -> i32 {
    let hdc = crate::old::GetDC(nt_types::narrow(h));
    if hdc == 0 {
        return 22;
    }
    let old = if font != 0 { select(hdc, u64::from(font)) } else { 0 };
    let mut tm = TextMetricW::default();
    let p = GuestPtr::of(&mut tm);
    let (ok, _) = call_e(op::GDI_TEXT, &[nt_types::window::gdi_text::METRICS, hdc, p.addr(), 0]);
    if old != 0 {
        select(hdc, old);
    }
    crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
    let lh = if ok != 0 { field!(p, TextMetricW.height).read() } else { 16 };
    lh + 6
}

/// Place the edit (and a simple combo box's list) in the face.
fn layout(h: u64) {
    let Some(st) = load(h) else { return };
    if st.edit != 0 {
        let t = text_rect(h, &st);
        crate::old::geometry::set_window_pos(st.edit, 0, t.l, t.t, t.r - t.l, t.b - t.t, 0x14, 0);
    }
    if kind(style_of(h)) == CBS_SIMPLE && st.list != 0 {
        let r = rect_of(h);
        crate::old::geometry::set_window_pos(st.list, 0, 0, st.face, r.r, (r.b - st.face).max(0), 0x14, 0);
    }
}

// ------------------------------------------------------------ drawing

fn ctlcolor(h: u64, hdc: u64) -> u64 {
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    if parent != 0 {
        send(parent, WM_CTLCOLOREDIT, hdc, h)
    } else {
        crate::old::draw::default_ctlcolor(WM_CTLCOLOREDIT, hdc)
    }
}

/// The selected item drawn in the face of a drop-down list (owner-draw:
/// WM_DRAWITEM with ODS_COMBOBOXEDIT).
fn draw_selection(h: u64, st: &State, hdc: u64, brush: u64) {
    let style = style_of(h);
    let t = text_rect(h, st);
    let sel = cursel(st);
    let focused = st.flags & FOCUSED != 0 && st.flags & DROPPED == 0;
    if style & (CBS_OWNERDRAWFIXED | CBS_OWNERDRAWVARIABLE) != 0 {
        let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
        let mut ods = ODS_COMBOBOXEDIT;
        if focused {
            ods |= 0x11;
        }
        let data = if sel >= 0 { list_send(st, lbm::LB_GETITEMDATA, sel as u64, 0) } else { 0 };
        let mut dis = DrawItemStruct {
            ctl_type: ODT_COMBOBOX,
            ctl_id: id,
            item_id: sel as u32,
            item_action: 1,
            item_state: ods,
            hwnd_item: nt_types::narrow(h),
            hdc: nt_types::narrow(hdc),
            rc_item: t.abi(),
            item_data: nt_types::narrow(data),
            ..DrawItemStruct::default()
        };
        let parent = crate::old::state::GetParent(nt_types::narrow(h));
        if parent != 0 {
            send(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
        }
        return;
    }
    let old_text = call_e(op::GDI_TEXT, &[nt_types::window::gdi_text::STATE, hdc, 0, 0, 0]).0 as u32;
    if focused {
        fill_brush(hdc, t, crate::old::draw::GetSysColorBrush(COLOR_HIGHLIGHT));
        crate::old::controls::set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_HIGHLIGHTTEXT));
    } else {
        fill_brush(hdc, t, brush);
        if style & WS_DISABLED != 0 {
            crate::old::controls::set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_GRAYTEXT));
        }
    }
    if sel >= 0 {
        let n = list_send(st, lbm::LB_GETTEXTLEN, sel as u64, 0);
        if n != CB_ERR
            && let Some(b) = crate::old::proc::buf(2 * n + 2)
        {
            list_send(st, lbm::LB_GETTEXT, sel as u64, b.addr());
            let mut r = Rc { l: t.l + 2, ..t }.abi();
            crate::old::draw::DrawTextW(
                nt_types::narrow(hdc),
                nt_types::narrow(b.addr()),
                n as i32,
                nt_types::narrow(ptr::addr_of(&mut r)),
                0x20 | 0x4 | 0x800,
            );
        }
    }
    crate::old::controls::set_text_color(hdc, old_text);
    if focused {
        let mut f = t.abi();
        crate::old::draw::DrawFocusRect(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut f)));
    }
}

/// The face: the sunken edge, the button, and a drop-down list's item;
/// the parent asked once for a combo box with an edit, twice otherwise
/// (run r3 ctl-create-combo-drop-trace, ctl-create-combo-list-trace).
fn paint_face(h: u64, hdc: u64) {
    let Some(st) = load(h) else { return };
    let style = style_of(h);
    let old_font = if st.font != 0 { select(hdc, u64::from(st.font)) } else { 0 };
    let old_mode = set_bk_mode(hdc, 1);
    let brush = ctlcolor(h, hdc);
    // Again after the parent's WM_CTLCOLOREDIT (D688 rule 1).
    let st = load(h).unwrap_or(st);
    let r = rect_of(h);
    let face = Rc { b: r.t + st.face, ..r };
    let mut e = face.abi();
    crate::old::draw::DrawEdge(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut e)), 0xA, 0xF);
    if kind(style) != CBS_SIMPLE {
        let mut b = button_rect(h, &st).abi();
        let mut state = 5 | if st.flags & PRESSED != 0 { 0x200 } else { 0 };
        if style & WS_DISABLED != 0 {
            state |= 0x100;
        }
        crate::old::draw::DrawFrameControl(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut b)), 3, state);
    }
    if kind(style) == CBS_DROPDOWNLIST {
        let brush = ctlcolor(h, hdc);
        let st = load(h).unwrap_or(st);
        draw_selection(h, &st, hdc, brush);
    } else {
        fill_brush(hdc, Rc { t: face.b, ..r }, brush);
    }
    set_bk_mode(hdc, old_mode);
    if old_font != 0 {
        select(hdc, old_font);
    }
}

fn paint(h: u64) {
    let mut ps = [0u8; 72];
    let hdc = crate::old::BeginPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
    if hdc != 0 {
        paint_face(h, hdc);
        crate::old::EndPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
    }
}

/// Draw a drop-down list's face now, asking once (run r3
/// ctl-cb-setcursel-trace).
fn redraw_selection(h: u64) {
    if crate::old::state::IsWindowVisible(nt_types::narrow(h)) == 0 {
        return;
    }
    let Some(st) = load(h) else { return };
    if kind(style_of(h)) != CBS_DROPDOWNLIST {
        return;
    }
    let hdc = crate::old::GetDC(nt_types::narrow(h));
    if hdc == 0 {
        return;
    }
    let old_font = if st.font != 0 { select(hdc, u64::from(st.font)) } else { 0 };
    let old_mode = set_bk_mode(hdc, 1);
    let brush = ctlcolor(h, hdc);
    // Again after the parent's WM_CTLCOLOREDIT (D688 rule 1).
    let st = load(h).unwrap_or(st);
    draw_selection(h, &st, hdc, brush);
    set_bk_mode(hdc, old_mode);
    if old_font != 0 {
        select(hdc, old_font);
    }
    crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
}

/// Repaint the face now (invalidated and updated).
fn repaint_now(h: u64) {
    invalidate(h, true);
    crate::old::UpdateWindow(nt_types::narrow(h));
}

// ------------------------------------------------------------ the edit's text

/// The edit shows item `i` (an empty text for -1).
fn edit_from_item(st: &State, i: i32) {
    if st.edit == 0 {
        return;
    }
    let n = if i >= 0 { list_send(st, lbm::LB_GETTEXTLEN, i as u64, 0) } else { CB_ERR };
    let buf = crate::old::proc::buf(if n == CB_ERR { 2 } else { 2 * n + 2 });
    let Some(b) = buf else { return };
    ptr::write_u16(b.addr(), 0);
    if n != CB_ERR {
        list_send(st, lbm::LB_GETTEXT, i as u64, b.addr());
    }
    crate::old::edit::set_text_quiet(st.edit, b.addr());
    send(st.edit, crate::old::edit::EM_SETSEL, 0, ALL);
}

/// After the list's selection changed: the face follows.
fn selection_shown(h: u64) {
    let Some(st) = load(h) else { return };
    if st.edit != 0 {
        edit_from_item(&st, cursel(&st));
    } else {
        redraw_selection(h);
    }
}

// ------------------------------------------------------------ the list

/// A drop-down's list follows its edit's text: the item matching it
/// selected, or none, its caret and the first item shown there (run r5
/// `t-cb-dd-click-button-click-item`: `CL2.lbsetcur:-1 CL2.lbcaret:0
/// CL2.lbtop:0` for an empty text, at the drop and again as the face's
/// press ends, D449).
fn list_from_edit(st: &State) {
    if st.edit == 0 {
        return;
    }
    let n = send(st.edit, WM_GETTEXTLENGTH, 0, 0);
    let mut i = -1i64;
    if n > 0
        && n < 0x1_0000
        && let Some(b) = crate::old::proc::buf(2 * n + 2)
    {
        send(st.edit, WM_GETTEXT, n + 1, b.addr());
        let r = list_send(st, lbm::LB_FINDSTRINGEXACT, u64::MAX, b.addr());
        if r != CB_ERR {
            i = r as i64;
        }
    }
    list_send(st, lbm::LB_SETCURSEL, i as u64, 0);
    list_send(st, lbm::LB_SETCARETINDEX, i.max(0) as u64, 0);
    list_send(st, lbm::LB_SETTOPINDEX, i.max(0) as u64, 0);
}

/// Drop the list down (CBN_DROPDOWN, the face repainted, the list shown
/// below the combo box; the focus stays: run r3 ctl-cb-showdropdown-trace,
/// state-ctl-cb-dropped). The list holds the capture at once (`capture`:
/// the keys, CB_SHOWDROPDOWN), or once the face's press ends (D449).
fn drop_down(h: u64, capture: bool) {
    let Some(mut st) = load(h) else { return };
    if st.flags & DROPPED != 0 || kind(style_of(h)) == CBS_SIMPLE || st.list == 0 {
        return;
    }
    notify(h, CBN_DROPDOWN);
    let Some(mut st2) = load(h) else { return };
    st2.flags |= DROPPED;
    st = st2;
    save(h, &st);
    repaint_now(h);
    // Again after the repaint's messages to the parent (D688 rule 1).
    let st = load(h).unwrap_or(st);
    // Below the combo box, in screen coordinates: the dropped height, or
    // the items' if fewer.
    let mut wr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
    let count = list_send(&st, lbm::LB_GETCOUNT, 0, 0) as i32;
    let ih = list_send(&st, lbm::LB_GETITEMHEIGHT, 0, 0) as i32;
    let want = (count.max(1) * ih.max(1) + 2).min(st.drop_h.max(ih + 2));
    let w = if st.drop_w > 0 { st.drop_w.max(wr[2] - wr[0]) } else { wr[2] - wr[0] };
    // SWP_SHOWWINDOW | SWP_NOACTIVATE.
    crate::old::geometry::set_window_pos(st.list, 0, wr[0], wr[3], w, want, 0x50, 0);
    // The first item shown is the selected one, or the first (run r5
    // `CL1.lbtop:0` with nothing selected).
    if st.edit != 0 {
        list_from_edit(&st);
    } else {
        send(st.list, lbm::LB_SETTOPINDEX, cursel(&st).max(0) as u64, 0);
    }
    if let Some(mut st) = load(h) {
        st.sel_at_drop = cursel(&st);
        save(h, &st);
    }
    if capture {
        crate::old::focus::SetCapture(nt_types::narrow(st.list));
    }
}

/// Close the dropped list: CBN_SELENDOK or CBN_SELENDCANCEL, the list
/// drawn twice as it gives back the selection, hidden, the face resized
/// (SetWindowPos 0x16), repainted, then CBN_CLOSEUP (run r3
/// ctl-cb-hidedropdown-trace); an accepted change tells CBN_SELCHANGE,
/// after CBN_CLOSEUP when the mouse chose (`mouse`: run r5
/// `t-cb-dl-click-button-click-item`: `P.cmd:C1,9 P.cmd:C1,8 P.cmd:C1,1`,
/// the edit's text after it, D449).
fn close_up(h: u64, ok: bool, mouse: bool) {
    let Some(mut st) = load(h) else { return };
    if st.flags & DROPPED == 0 {
        return;
    }
    st.flags &= !(DROPPED | PRESSED | CHOOSING);
    save(h, &st);
    notify(h, if ok { CBN_SELENDOK } else { CBN_SELENDCANCEL });
    let Some(st) = load(h) else { return };
    if !ok {
        send(st.list, lbm::LB_SETCURSEL, st.sel_at_drop as i64 as u64, 0);
    }
    let sel = cursel(&st);
    if sel >= 0 {
        send(st.list, lbm::LB_SETCURSEL, sel as u64, 0);
    }
    if crate::old::focus::GetCapture() == st.list {
        crate::old::focus::ReleaseCapture();
    }
    // SWP_HIDEWINDOW | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
    crate::old::geometry::set_window_pos(st.list, 0, 0, 0, 0, 0, 0x97, 0);
    let mut wr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
    // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
    crate::old::geometry::set_window_pos(h, 0, 0, 0, wr[2] - wr[0], wr[3] - wr[1], 0x16, 0);
    let changed = ok && sel != st.sel_at_drop;
    if mouse {
        repaint_now(h);
        notify(h, CBN_CLOSEUP);
        if changed {
            notify(h, CBN_SELCHANGE);
            selection_shown(h);
        }
        return;
    }
    if changed {
        selection_shown(h);
    }
    repaint_now(h);
    if changed {
        notify(h, CBN_SELCHANGE);
    }
    notify(h, CBN_CLOSEUP);
}

/// The dropped list's choice (its button came up after a press on it).
pub(crate) fn list_chosen(combo: u64) {
    close_up(combo, true, true);
}

/// The face's press ends: the capture goes to the dropped list, which
/// then follows the pointer (run r5 `C1.lup C1.capchg:0 CL1.move`; a
/// drop-down's list follows its text again first, D449).
fn face_released(h: u64) {
    let Some(mut st) = load(h) else { return };
    if st.flags & PRESSED == 0 {
        return;
    }
    st.flags &= !PRESSED;
    save(h, &st);
    if st.flags & DROPPED != 0 {
        list_from_edit(&st);
    }
    if crate::old::focus::GetCapture() == h {
        crate::old::focus::ReleaseCapture();
    }
    if st.flags & DROPPED != 0 {
        crate::old::focus::SetCapture(nt_types::narrow(st.list));
    }
    invalidate(h, false);
}

// ------------------------------------------------------------ creation

fn create(h: u64, cs: u64) -> bool {
    let Some(b) = HeapBlock::new_zeroed(size_of::<State>() as u64) else { return false };
    // The window's until `destroy`.
    crate::old::SetWindowLongPtrW(h, 0, b.into_raw());
    let style = style_of(h);
    // The scroll bars are the list's: the combo box keeps none; a list of
    // strings says CBS_HASSTRINGS (run r3 dlg-item-CB style 0x50010203).
    let scroll = style & (WS_VSCROLL | WS_HSCROLL);
    let mut own = style & !scroll;
    if style & (CBS_OWNERDRAWFIXED | CBS_OWNERDRAWVARIABLE) == 0 {
        own |= CBS_HASSTRINGS;
    }
    if own != style {
        let _ = call_e(op::LONG, &[h, (-16i64) as u64, 1, u64::from(own), 4, 0]);
    }
    let mut st = State { scroll, sel_at_drop: -1, ..State::default() };
    st.face = face_height(h, 0);
    let cy = if cs != 0 { field!(GuestPtr::<CreateStructW>::new(cs), CreateStructW.cy).read() } else { 0 };
    st.drop_h = (cy - st.face).max(st.face);
    save(h, &st);
    true
}

/// WM_CREATE: the edit and the list.
fn create_children(h: u64) -> bool {
    let Some(mut st) = load(h) else { return false };
    let style = style_of(h);
    let instance = crate::old::GetWindowLongPtrW(h, -6);
    let r = rect_of(h);
    if kind(style) != CBS_DROPDOWNLIST {
        let mut es = WS_CHILD | WS_VISIBLE;
        if style & CBS_AUTOHSCROLL != 0 {
            es |= ES_AUTOHSCROLL;
        }
        if style & CBS_OEMCONVERT != 0 {
            es |= ES_OEMCONVERT;
        }
        if style & CBS_UPPERCASE != 0 {
            es |= ES_UPPERCASE;
        }
        if style & CBS_LOWERCASE != 0 {
            es |= ES_LOWERCASE;
        }
        if style & WS_DISABLED != 0 {
            es |= WS_DISABLED;
        }
        let t = text_rect(h, &st);
        st.edit = crate::old::CreateWindowExW(
            0,
            nt_types::narrow(EDIT.as_ptr() as u64),
            0,
            es,
            t.l,
            t.t,
            t.r - t.l,
            t.b - t.t,
            nt_types::narrow(h),
            nt_types::narrow(EDIT_ID),
            nt_types::narrow(instance),
            0,
        );
        crate::old::edit::mark_in_combo(st.edit);
    }
    let mut ls = LIST_STYLE | st.scroll;
    if style & CBS_SORT != 0 {
        ls |= LBS_SORT;
    }
    if style & CBS_OWNERDRAWFIXED != 0 {
        ls |= LBS_OWNERDRAWFIXED;
    }
    if style & CBS_OWNERDRAWVARIABLE != 0 {
        ls |= LBS_OWNERDRAWVARIABLE;
    }
    if style & CBS_HASSTRINGS != 0 || style & (CBS_OWNERDRAWFIXED | CBS_OWNERDRAWVARIABLE) == 0 {
        ls |= LBS_HASSTRINGS;
    }
    if style & CBS_NOINTEGRALHEIGHT != 0 {
        ls |= LBS_NOINTEGRALHEIGHT;
    }
    if style & CBS_DISABLENOSCROLL != 0 {
        ls |= LBS_DISABLENOSCROLL;
    }
    st.list = if kind(style) == CBS_SIMPLE {
        crate::old::CreateWindowExW(
            0,
            nt_types::narrow(COMBOLBOX.as_ptr() as u64),
            0,
            ls | WS_VISIBLE,
            0,
            st.face,
            r.r,
            (r.b - st.face).max(0),
            nt_types::narrow(h),
            0,
            nt_types::narrow(instance),
            nt_types::narrow(h),
        )
    } else {
        // A child of the desktop (run r3 ctl-combo-list-parent desk,
        // -exstyle 0x80), the combo box its creation parameter.
        crate::old::CreateWindowExW(
            WS_EX_TOOLWINDOW,
            nt_types::narrow(COMBOLBOX.as_ptr() as u64),
            0,
            ls,
            0,
            0,
            r.r.max(1),
            st.drop_h.max(1),
            nt_types::narrow(crate::old::geometry::GetDesktopWindow()),
            0,
            nt_types::narrow(instance),
            nt_types::narrow(h),
        )
    };
    if st.list == 0 {
        return false;
    }
    lbm::set_combo(st.list, h);
    save(h, &st);
    // The face's height (a drop-down's window is its face).
    if kind(style) != CBS_SIMPLE {
        let mut wr = [0i32; 4];
        crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
        let frame = (wr[3] - wr[1]) - (r.b - r.t);
        crate::old::geometry::set_window_pos(h, 0, 0, 0, wr[2] - wr[0], st.face + frame, 0x16, 0);
    }
    true
}

fn destroy(h: u64) {
    if let Some(st) = load(h) {
        if st.list != 0 && kind(style_of(h)) != CBS_SIMPLE {
            crate::old::DestroyWindow(nt_types::narrow(st.list));
        }
        drop(HeapBlock::from_raw(block(h).addr()));
        crate::old::SetWindowLongPtrW(h, 0, 0);
    }
}

// ------------------------------------------------------------ forwarding

/// An owner-draw message from the list, as the combo box's own: CtlType
/// ODT_COMBOBOX, its id and window (Windows documentation of
/// WM_DRAWITEM for combo boxes).
fn forward_owner_draw(h: u64, m: u32, lp: u64) -> u64 {
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    if parent == 0 || lp == 0 {
        return 0;
    }
    let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
    // CtlType and CtlID head all four structures (MEASUREITEMSTRUCT's are
    // DRAWITEMSTRUCT's, asserted at 0 and 4); hwndItem is each one's own.
    let head = GuestPtr::<MeasureItemStruct>::new(lp);
    field!(head, MeasureItemStruct.ctl_type).write(ODT_COMBOBOX);
    field!(head, MeasureItemStruct.ctl_id).write(id);
    match m {
        WM_DRAWITEM => field!(GuestPtr::<DrawItemStruct>::new(lp), DrawItemStruct.hwnd_item).write(nt_types::narrow(h)),
        WM_DELETEITEM => {
            field!(GuestPtr::<DeleteItemStruct>::new(lp), DeleteItemStruct.hwnd_item).write(nt_types::narrow(h))
        }
        WM_COMPAREITEM => {
            field!(GuestPtr::<CompareItemStruct>::new(lp), CompareItemStruct.hwnd_item).write(nt_types::narrow(h))
        }
        _ => {}
    }
    send(parent, m, u64::from(id), lp)
}

/// A child's notification: the edit's changes and focus, the list's
/// selection and double click.
fn child_command(h: u64, wp: u64, lp: u64) {
    let Some(st) = load(h) else { return };
    let code = (wp >> 16) as u32 & 0xFFFF;
    if lp == st.edit && st.edit != 0 {
        match code {
            0x300 => {
                // EN_CHANGE: a simple combo box's list follows the text.
                notify(h, CBN_EDITCHANGE);
            }
            0x400 => notify(h, CBN_EDITUPDATE),
            // The edit's focus: all its text selected, then CBN_SETFOCUS
            // (run r5 `C2.cmd:CE2,256 CE2.emsetsel:0,2147483647
            // P.cmd:C2,3`).
            0x100 => {
                if let Some(mut st) = load(h) {
                    st.flags |= FOCUSED;
                    save(h, &st);
                }
                send(st.edit, crate::old::edit::EM_SETSEL, 0, ALL);
                notify(h, CBN_SETFOCUS);
            }
            0x200 => {
                // Not for a simple combo box (Learn, CBN_SELENDCANCEL).
                if st.flags & DROPPED != 0 {
                    close_up(h, false, false);
                } else if kind(style_of(h)) != CBS_SIMPLE {
                    notify(h, CBN_SELENDCANCEL);
                }
                if let Some(mut st) = load(h) {
                    st.flags &= !FOCUSED;
                    save(h, &st);
                }
                notify(h, CBN_KILLFOCUS);
            }
            _ => {}
        }
    } else if lp == st.list && st.list != 0 {
        match code {
            1 => {
                // LBN_SELCHANGE: a simple combo box takes it at once; a
                // closed drop-down's keys tell it themselves (on_key); a
                // dropped list's choice waits for its close.
                if st.flags & DROPPED == 0 {
                    if kind(style_of(h)) == CBS_SIMPLE {
                        closed_change(h);
                    }
                } else if st.edit != 0 && st.flags & CHOOSING == 0 {
                    edit_from_item(&st, cursel(&st));
                }
            }
            2 => notify(h, CBN_DBLCLK),
            _ => {}
        }
    }
}

// ------------------------------------------------------------ keys and mouse

/// The user changed the selection of a list that is not dropped down:
/// CBN_SELENDOK, then CBN_SELCHANGE (M9 Task 27 r3 cc-combo-down-closed,
/// cc-combo-type-d; Learn, CBN_SELENDOK, for a simple combo box, D1235).
fn closed_change(h: u64) {
    selection_shown(h);
    notify(h, CBN_SELENDOK);
    notify(h, CBN_SELCHANGE);
}

/// An arrow in the dropped list selects at once: CBN_SELCHANGE now, and
/// the close neither tells it again nor takes it back (r3
/// cc-combo-alt-down-down-enter, cc-combo-alt-down-up-escape).
fn dropped_change(h: u64) {
    if let Some(mut st) = load(h) {
        st.sel_at_drop = cursel(&st);
        save(h, &st);
    }
    notify(h, CBN_SELCHANGE);
}

/// F4, Alt+Up and Alt+Down drop the list or close it; closing so accepts (r3
/// cc-combo-f4-again, cc-combo-alt-up: CBN_SELENDOK, CBN_CLOSEUP).
fn toggle(h: u64) {
    if load(h).is_some_and(|s| s.flags & DROPPED != 0) {
        close_up(h, true, false);
    } else {
        drop_down(h, true);
    }
}

/// A key moves the list's selection. A simple combo box hears of it from its
/// list, as of the mouse ([`child_command`]).
fn list_key(h: u64, wp: u64, lp: u64) {
    let Some(st) = load(h) else { return };
    let before = cursel(&st);
    send(st.list, WM_KEYDOWN, wp, lp);
    if cursel(&st) == before || kind(style_of(h)) == CBS_SIMPLE {
        return;
    }
    if st.flags & DROPPED != 0 {
        dropped_change(h);
    } else {
        closed_change(h);
    }
}

/// The combo box's keys, whether it has the focus or its edit control; false
/// for a key that is not its own (now).
fn on_key(h: u64, wp: u64, lp: u64) -> bool {
    let Some(st) = load(h) else { return false };
    let dropped = st.flags & DROPPED != 0;
    let extended = st.flags & EXTENDED_UI != 0;
    match wp {
        // The extended user interface has no F4, and Down drops the list
        // (Learn, CB_SETEXTENDEDUI).
        0x73 if extended => {}
        0x73 => toggle(h),
        0x28 if extended && !dropped => drop_down(h, true),
        0x0D | 0x1B if dropped => close_up(h, wp == 0x0D, false),
        // Page Up, Page Down, Up and Down.
        0x21 | 0x22 | 0x26 | 0x28 => list_key(h, wp, lp),
        // End, Home, Left and Right move an edit control's caret (inferred).
        0x23..=0x25 | 0x27 if st.edit == 0 => list_key(h, wp, lp),
        _ => return false,
    }
    true
}

/// The combo box whose edit control `edit` is: its parent, if that says so (a
/// program may have moved the edit control away).
fn of_edit(edit: u64) -> Option<u64> {
    let h = crate::old::state::GetParent(nt_types::narrow(edit));
    let mut info = ComboBoxInfo { cb_size: size_of::<ComboBoxInfo>() as u32, ..ComboBoxInfo::default() };
    let p = GuestPtr::of(&mut info);
    let ok = h != 0 && send(h, CB_GETCOMBOBOXINFO, 0, p.addr()) != 0;
    (ok && field!(p, ComboBoxInfo.hwnd_item).read() == nt_types::narrow(edit)).then_some(h)
}

/// WM_KEYDOWN or WM_SYSKEYDOWN (`m`) of a combo box's edit control, which
/// passes certain keys on (Learn, "Default Combo Box Behavior": such as Up,
/// Down and F4); false for a key that stays with it (D1235).
pub(crate) fn edit_key(edit: u64, m: u32, wp: u64, lp: u64) -> bool {
    match (m, wp) {
        (WM_KEYDOWN, 0x0D | 0x1B | 0x21 | 0x22 | 0x26 | 0x28 | 0x73) => {
            of_edit(edit).is_some_and(|h| on_key(h, wp, lp))
        }
        (WM_SYSKEYDOWN, 0x26 | 0x28) => of_edit(edit).map(toggle).is_some(),
        _ => false,
    }
}

/// What WM_GETDLGCODE adds for the message at `msg`: RETURN and ESC are the
/// combo box's while its list is dropped, not the dialog's default button's
/// and Cancel's (DLGC_WANTMESSAGE; inferred, D1235).
fn dlgcode(h: u64, msg: u64) -> u64 {
    let own = returns_or_escapes(msg) && load(h).is_some_and(|s| s.flags & DROPPED != 0);
    if own { DLGC_WANTMESSAGE } else { 0 }
}

fn returns_or_escapes(msg: u64) -> bool {
    let p = GuestPtr::<Msg>::new(msg);
    msg != 0 && field!(p, Msg.message).read() == WM_KEYDOWN && matches!(field!(p, Msg.w_param).read(), 0x0D | 0x1B)
}

/// [`dlgcode`] for a combo box's edit control.
pub(crate) fn edit_dlgcode(edit: u64, msg: u64) -> u64 {
    if !returns_or_escapes(msg) {
        return 0;
    }
    of_edit(edit).map_or(0, |h| dlgcode(h, msg))
}

fn mouse_xy(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

// ------------------------------------------------------------ the procedures

/// The ComboBox window procedure.
pub extern "system" fn combo_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::ComboBox);
    match m {
        WM_NCCREATE => {
            if !create(h, lp) {
                return 0;
            }
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        WM_CREATE => {
            if create_children(h) {
                0
            } else {
                u64::MAX
            }
        }
        WM_DESTROY => {
            destroy(h);
            0
        }
        WM_NCDESTROY => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
        _ if load(h).is_none() => {
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        // DLGC_WANTCHARS | DLGC_WANTARROWS (run r3 ctl-dlgcode-combo-* 0x81).
        WM_GETDLGCODE => 0x81 | dlgcode(h, lp),
        WM_PAINT => {
            paint(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            layout(h);
            0
        }
        WM_ENABLE => {
            if let Some(st) = load(h) {
                if st.edit != 0 {
                    crate::old::state::EnableWindow(nt_types::narrow(st.edit), u32::from(wp != 0));
                }
                crate::old::state::EnableWindow(nt_types::narrow(st.list), u32::from(wp != 0));
            }
            invalidate(h, true);
            0
        }
        WM_SETFONT => {
            let Some(mut st) = load(h) else { return 0 };
            st.font = wp as u32;
            st.face = face_height(h, st.font);
            save(h, &st);
            if st.edit != 0 {
                send(st.edit, WM_SETFONT, wp, 0);
            }
            send(st.list, WM_SETFONT, wp, 0);
            layout(h);
            if lp != 0 {
                invalidate(h, true);
            }
            0
        }
        WM_GETFONT => load(h).map_or(0, |s| u64::from(s.font)),
        WM_SETFOCUS => {
            let Some(mut st) = load(h) else { return 0 };
            if st.edit != 0 {
                // The edit's EN_SETFOCUS selects all its text.
                crate::old::focus::SetFocus(nt_types::narrow(st.edit));
            } else {
                st.flags |= FOCUSED;
                save(h, &st);
                redraw_selection(h);
                notify(h, CBN_SETFOCUS);
            }
            0
        }
        // CBN_SELENDCANCEL even with nothing dropped, the face drawn, then
        // CBN_KILLFOCUS (run r3 dlg-isdialogmessage-escape-trace).
        WM_KILLFOCUS => {
            let Some(mut st) = load(h) else { return 0 };
            if st.edit == 0 {
                if st.flags & DROPPED != 0 {
                    close_up(h, false, false);
                } else {
                    notify(h, CBN_SELENDCANCEL);
                }
                st = load(h).unwrap_or(st);
                st.flags &= !FOCUSED;
                save(h, &st);
                redraw_selection(h);
                notify(h, CBN_KILLFOCUS);
            }
            0
        }
        WM_COMMAND => {
            child_command(h, wp, lp);
            0
        }
        // The children's colours are the parent's to choose.
        0x132..=0x138 => {
            let parent = crate::old::state::GetParent(nt_types::narrow(h));
            if parent != 0 { send(parent, m, wp, lp) } else { crate::old::draw::default_ctlcolor(m, wp) }
        }
        WM_DRAWITEM | WM_MEASUREITEM | WM_DELETEITEM | WM_COMPAREITEM => forward_owner_draw(h, m, lp),
        // The edit control's (Learn, "Default Combo Box Behavior"), which
        // gives back the combo box's own keys.
        WM_KEYDOWN | WM_CHAR if load(h).is_some_and(|s| s.edit != 0) => send(load(h).map_or(0, |s| s.edit), m, wp, lp),
        WM_KEYDOWN => {
            if on_key(h, wp, lp) {
                0
            } else {
                crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
            }
        }
        // Alt+Down and Alt+Up toggle the list as F4 does (M9 Task 27,
        // D412: r3 cc-combo-alt-down, cc-combo-alt-up).
        WM_SYSKEYDOWN if matches!(wp, 0x26 | 0x28) => {
            toggle(h);
            0
        }
        WM_CHAR => {
            let Some(st) = load(h) else { return 0 };
            let before = cursel(&st);
            send(st.list, WM_CHAR, wp, lp);
            if cursel(&st) != before {
                if st.flags & DROPPED != 0 {
                    dropped_change(h);
                } else {
                    closed_change(h);
                }
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let Some(st) = load(h) else { return 0 };
            if crate::old::focus::GetFocus() != h && crate::old::focus::GetFocus() != st.edit {
                crate::old::focus::SetFocus(nt_types::narrow(h));
            }
            let (x, y) = mouse_xy(lp);
            let b = button_rect(h, &st);
            let on_button = x >= b.l && x < b.r && y >= b.t && y < b.b;
            // A press on the face drops the list and holds the capture
            // until it comes up; a press while dropped (its list had lost
            // the capture) cancels, as a press off the list does (run r5
            // `t-cb-dl-click-button-twice`, D449).
            if kind(style_of(h)) == CBS_DROPDOWNLIST || on_button {
                if st.flags & DROPPED != 0 {
                    close_up(h, false, false);
                } else {
                    drop_down(h, false);
                    if let Some(mut st) = load(h)
                        && st.flags & DROPPED != 0
                    {
                        st.flags |= PRESSED;
                        save(h, &st);
                        invalidate(h, false);
                        crate::old::focus::SetCapture(nt_types::narrow(h));
                    }
                }
            }
            0
        }
        // The face's press dragged onto the dropped list hands it the
        // press: the combo box lets the capture go and the list gets a
        // WM_LBUTTONDOWN at that point (run r5 `t-cb-dl-press-drag-release`:
        // `C1.capchg:0 CL1.ldown:0x1,122,4 C1.lbtrack:0,...`, D449).
        WM_MOUSEMOVE => {
            let Some(mut st) = load(h) else { return 0 };
            if st.flags & (PRESSED | DROPPED) != (PRESSED | DROPPED) {
                return 0;
            }
            let (x, y) = mouse_xy(lp);
            let mut p = [x, y];
            crate::old::geometry::ClientToScreen(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut p)));
            let mut lr = [0i32; 4];
            crate::old::geometry::GetWindowRect(nt_types::narrow(st.list), nt_types::narrow(ptr::addr_of(&mut lr)));
            if p[0] < lr[0] || p[0] >= lr[2] || p[1] < lr[1] || p[1] >= lr[3] {
                return 0;
            }
            st.flags &= !PRESSED;
            save(h, &st);
            invalidate(h, false);
            if crate::old::focus::GetCapture() == h {
                crate::old::focus::ReleaseCapture();
            }
            crate::old::geometry::ScreenToClient(nt_types::narrow(st.list), nt_types::narrow(ptr::addr_of(&mut p)));
            let at = u64::from(p[0] as u16) | (u64::from(p[1] as u16) << 16);
            send(st.list, WM_LBUTTONDOWN, MK_LBUTTON, at);
            0
        }
        WM_LBUTTONUP => {
            face_released(h);
            0
        }
        WM_CAPTURECHANGED => {
            if let Some(mut st) = load(h)
                && st.flags & PRESSED != 0
                && lp != h
            {
                st.flags &= !PRESSED;
                save(h, &st);
                invalidate(h, false);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let Some(st) = load(h) else { return 0 };
            if st.flags & DROPPED == 0 {
                // Nothing under the extended user interface (Learn).
                if st.flags & EXTENDED_UI == 0 {
                    list_key(h, if (wp >> 16) as u16 as i16 > 0 { 0x26 } else { 0x28 }, 0);
                }
            } else {
                send(st.list, m, wp, lp);
            }
            0
        }
        WM_SETTEXT => {
            let Some(st) = load(h) else { return 0 };
            if st.edit != 0 {
                crate::old::edit::set_text_quiet(st.edit, lp)
            } else {
                // A drop-down list shows only its items: the exact one.
                let i = list_send(&st, lbm::LB_FINDSTRINGEXACT, u64::MAX, lp);
                if i == CB_ERR {
                    return CB_ERR;
                }
                send(h, CB_SETCURSEL, i, 0);
                1
            }
        }
        WM_GETTEXT | WM_GETTEXTLENGTH => {
            let Some(st) = load(h) else { return 0 };
            if st.edit != 0 {
                return send(st.edit, m, wp, lp);
            }
            let sel = cursel(&st);
            if sel < 0 {
                if m == WM_GETTEXT && wp > 0 && lp != 0 {
                    ptr::write_u16(lp, 0);
                }
                return 0;
            }
            let n = list_send(&st, lbm::LB_GETTEXTLEN, sel as u64, 0);
            if m == WM_GETTEXTLENGTH || n == CB_ERR {
                return if n == CB_ERR { 0 } else { n };
            }
            if wp == 0 || lp == 0 {
                return 0;
            }
            let Some(b) = crate::old::proc::buf(2 * n + 2) else { return 0 };
            list_send(&st, lbm::LB_GETTEXT, sel as u64, b.addr());
            let k = n.min(wp - 1);
            ptr::copy(lp, b.addr(), 2 * k);
            GuestPtr::<u16>::new(lp).add(k as usize).write(0);
            k
        }
        CB_ADDSTRING => list_send(&load(h).unwrap_or_default(), lbm::LB_ADDSTRING, 0, lp),
        CB_INSERTSTRING => list_send(&load(h).unwrap_or_default(), lbm::LB_INSERTSTRING, wp, lp),
        CB_DELETESTRING => list_send(&load(h).unwrap_or_default(), lbm::LB_DELETESTRING, wp, 0),
        CB_GETCOUNT => list_send(&load(h).unwrap_or_default(), lbm::LB_GETCOUNT, 0, 0),
        CB_GETLBTEXT => list_send(&load(h).unwrap_or_default(), lbm::LB_GETTEXT, wp, lp),
        CB_GETLBTEXTLEN => list_send(&load(h).unwrap_or_default(), lbm::LB_GETTEXTLEN, wp, 0),
        CB_GETITEMDATA => list_send(&load(h).unwrap_or_default(), lbm::LB_GETITEMDATA, wp, 0),
        CB_SETITEMDATA => list_send(&load(h).unwrap_or_default(), lbm::LB_SETITEMDATA, wp, lp),
        CB_FINDSTRING => list_send(&load(h).unwrap_or_default(), lbm::LB_FINDSTRING, wp, lp),
        CB_FINDSTRINGEXACT => list_send(&load(h).unwrap_or_default(), lbm::LB_FINDSTRINGEXACT, wp, lp),
        CB_GETTOPINDEX => list_send(&load(h).unwrap_or_default(), lbm::LB_GETTOPINDEX, 0, 0),
        CB_SETTOPINDEX => list_send(&load(h).unwrap_or_default(), lbm::LB_SETTOPINDEX, wp, 0),
        CB_GETHORIZONTALEXTENT => list_send(&load(h).unwrap_or_default(), lbm::LB_GETHORIZONTALEXTENT, 0, 0),
        CB_SETHORIZONTALEXTENT => list_send(&load(h).unwrap_or_default(), lbm::LB_SETHORIZONTALEXTENT, wp, 0),
        CB_SETLOCALE => list_send(&load(h).unwrap_or_default(), lbm::LB_SETLOCALE, wp, 0),
        CB_GETLOCALE => list_send(&load(h).unwrap_or_default(), lbm::LB_GETLOCALE, 0, 0),
        CB_INITSTORAGE => list_send(&load(h).unwrap_or_default(), lbm::LB_INITSTORAGE, wp, lp),
        CB_GETCURSEL => load(h).map_or(CB_ERR, |s| cursel(&s) as i64 as u64),
        CB_RESETCONTENT => {
            let Some(st) = load(h) else { return CB_ERR };
            list_send(&st, lbm::LB_RESETCONTENT, 0, 0);
            if st.edit != 0 {
                let mut z = 0u16;
                crate::old::edit::set_text_quiet(st.edit, ptr::addr_of(&mut z));
            } else {
                invalidate(h, true);
            }
            // TRUE (run r3 ctl-cb-reset 1).
            1
        }
        CB_SETCURSEL => {
            let Some(st) = load(h) else { return CB_ERR };
            let r = list_send(&st, lbm::LB_SETCURSEL, wp, 0);
            selection_shown(h);
            r
        }
        CB_SELECTSTRING => {
            let Some(st) = load(h) else { return CB_ERR };
            let r = list_send(&st, lbm::LB_SELECTSTRING, wp, lp);
            if r != CB_ERR {
                selection_shown(h);
            }
            r
        }
        CB_SHOWDROPDOWN => {
            if wp != 0 {
                drop_down(h, true);
            } else {
                close_up(h, false, false);
            }
            1
        }
        CB_GETDROPPEDSTATE => load(h).map_or(0, |s| u64::from(s.flags & DROPPED != 0)),
        CB_GETDROPPEDCONTROLRECT => {
            let Some(st) = load(h) else { return CB_ERR };
            if lp == 0 {
                return CB_ERR;
            }
            let mut wr = [0i32; 4];
            crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
            let w = if st.drop_w > 0 { st.drop_w.max(wr[2] - wr[0]) } else { wr[2] - wr[0] };
            Rc { l: wr[0], t: wr[1], r: wr[0] + w, b: wr[3] + st.drop_h }.write(lp);
            1
        }
        CB_SETDROPPEDWIDTH => {
            let Some(mut st) = load(h) else { return CB_ERR };
            st.drop_w = wp as i32;
            save(h, &st);
            wp
        }
        CB_GETDROPPEDWIDTH => {
            let Some(st) = load(h) else { return CB_ERR };
            let r = rect_of(h);
            st.drop_w.max(r.r - r.l) as u64
        }
        CB_SETEXTENDEDUI => {
            let Some(mut st) = load(h) else { return CB_ERR };
            if kind(style_of(h)) == CBS_SIMPLE {
                return CB_ERR;
            }
            if wp != 0 {
                st.flags |= EXTENDED_UI;
            } else {
                st.flags &= !EXTENDED_UI;
            }
            save(h, &st);
            0
        }
        CB_GETEXTENDEDUI => load(h).map_or(0, |s| u64::from(s.flags & EXTENDED_UI != 0)),
        CB_SETITEMHEIGHT => {
            let Some(mut st) = load(h) else { return CB_ERR };
            if wp as i32 == -1 {
                st.face = (lp as u16) as i32 + 6;
                save(h, &st);
                layout(h);
                invalidate(h, true);
                0
            } else {
                list_send(&st, lbm::LB_SETITEMHEIGHT, wp, lp)
            }
        }
        CB_GETITEMHEIGHT => {
            let Some(st) = load(h) else { return CB_ERR };
            if wp as i32 == -1 { (st.face - 6).max(1) as u64 } else { list_send(&st, lbm::LB_GETITEMHEIGHT, wp, 0) }
        }
        CB_LIMITTEXT | CB_GETEDITSEL | CB_SETEDITSEL => {
            let Some(st) = load(h) else { return CB_ERR };
            // A drop-down list has no edit: ERROR_INVALID_COMBOBOX_MESSAGE
            // (run r3 ctl-cb-list-limittext -1 1422).
            if st.edit == 0 {
                ptr::set_last_error(INVALID_COMBOBOX_MESSAGE);
                return CB_ERR;
            }
            match m {
                CB_LIMITTEXT => {
                    send(st.edit, 0xC5, wp, 0);
                    1
                }
                CB_GETEDITSEL => send(st.edit, 0xB0, wp, lp),
                _ => {
                    send(
                        st.edit,
                        crate::old::edit::EM_SETSEL,
                        lp as u16 as i16 as i64 as u64,
                        (lp >> 16) as u16 as i16 as i64 as u64,
                    );
                    1
                }
            }
        }
        CB_DIR => {
            let Some(st) = load(h) else { return CB_ERR };
            list_send(&st, controls::boxtext::LB_DIR, wp, lp)
        }
        CB_GETCOMBOBOXINFO => {
            let Some(st) = load(h) else { return 0 };
            let info = GuestPtr::<ComboBoxInfo>::new(lp);
            if lp == 0 || field!(info, ComboBoxInfo.cb_size).read() != size_of::<ComboBoxInfo>() as u32 {
                ptr::set_last_error(INVALID_PARAMETER);
                return 0;
            }
            let t = text_rect(h, &st);
            let b = if kind(style_of(h)) == CBS_SIMPLE { Rc::default() } else { button_rect(h, &st) };
            // Every field but cbSize, in order, each a store of its own
            // (D688 rule 10).
            field!(info, ComboBoxInfo.rc_item).write(t.abi());
            field!(info, ComboBoxInfo.rc_button).write(b.abi());
            field!(info, ComboBoxInfo.state_button).write(if st.flags & PRESSED != 0 { 8 } else { 0 });
            field!(info, ComboBoxInfo.hwnd_combo).write(nt_types::narrow(h));
            field!(info, ComboBoxInfo.hwnd_item).write(nt_types::narrow(st.edit));
            field!(info, ComboBoxInfo.hwnd_list).write(nt_types::narrow(st.list));
            1
        }
        _ => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

/// The ComboLBox window procedure: the ListBox procedure, plus a dropped
/// list's mouse while it holds the capture: an item follows the mouse, a
/// click outside cancels, the capture lost closes it.
pub extern "system" fn combolbox_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::ComboLBox);
    let dropped = || {
        let c = list_combo(h);
        c != 0 && load(c).is_some_and(|s| s.flags & DROPPED != 0)
    };
    match m {
        // A press off the list (on the face too) cancels and is eaten; one
        // on it lets the capture go and tracks it as a list box press (run
        // r5 `t-cb-dl-click-outside`: `CL1.ldown P.cmd:C1,10 CL1.capchg:0
        // P.cmd:C1,8`, no press for P; `t-cb-dl-click-button-click-item`:
        // `CL1.ldown CL1.capchg:0 C1.lbtrack`, D449).
        WM_LBUTTONDOWN if dropped() => {
            let (x, y) = mouse_xy(lp);
            let r = rect_of(h);
            if x < r.l || y < r.t || x >= r.r || y >= r.b {
                close_up(list_combo(h), false, false);
                return 0;
            }
            if crate::old::focus::GetCapture() == h && !lbm::tracking(h) {
                lbm::release_quietly(h);
            }
            lbm::listbox_proc(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        WM_MOUSEMOVE if dropped() => {
            let (x, y) = mouse_xy(lp);
            let r = rect_of(h);
            if x >= r.l && y >= r.t && x < r.r && y < r.b {
                let i = send(h, 0x1A9, 0, lp);
                if i >> 16 == 0 && send(h, lbm::LB_GETCURSEL, 0, 0) != i & 0xFFFF {
                    send(h, lbm::LB_SETCURSEL, i & 0xFFFF, 0);
                }
            }
            0
        }
        // The button up after a press on the list: the list lets the
        // capture go and tells LBN_SELCHANGE, then the combo box closes
        // with CBN_SELENDOK, CBN_CLOSEUP and CBN_SELCHANGE (r5
        // `CL1.lup CL1.capchg:0 C1.cmd:CL1,1 P.cmd:C1,9 P.cmd:C1,8
        // P.cmd:C1,1`, D449). Without a press, over an item, it chooses.
        WM_LBUTTONUP if dropped() => {
            let c = list_combo(h);
            if lbm::tracking(h) {
                if let Some(mut st) = load(c) {
                    st.flags |= CHOOSING;
                    save(c, &st);
                }
                return lbm::listbox_proc(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp));
            }
            let (x, y) = mouse_xy(lp);
            let r = rect_of(h);
            if x >= r.l && y >= r.t && x < r.r && y < r.b {
                list_chosen(c);
            }
            0
        }
        WM_CAPTURECHANGED if dropped() && lp != h && !lbm::releasing(h) => {
            close_up(list_combo(h), false, false);
            0
        }
        _ => lbm::listbox_proc(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

/// The combo box of a ComboLBox.
fn list_combo(h: u64) -> u64 {
    lbm::combo_of(h)
}

/// GetComboBoxInfo: CB_GETCOMBOBOXINFO. A window that is no combo box
/// answers FALSE with no error, whatever the size (run r3
/// ctl-combo-info-not-combo 0 12345); a combo box wants cbSize 64
/// (ERROR_INVALID_PARAMETER, ctl-combo-info-bad-cbsize 0 87).
#[unsafe(no_mangle)]
pub extern "system" fn GetComboBoxInfo(h: SPtr, info: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let info = nt_types::wide(info);
    crate::old::SendMessageW(nt_types::narrow(h), CB_GETCOMBOBOXINFO, 0, nt_types::narrow(info)) as u32
}
