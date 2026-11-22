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

use crate::controls::{fill_brush, invalidate, rect_of, select, send, set_bk_mode, style_of};
use crate::listbox as lbm;
use crate::rect::Rc;
use crate::{call_e, ptr};
use nt_types::window as op;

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
const CB_ADDSTRING: u32 = 0x143;
const CB_DELETESTRING: u32 = 0x144;
const CB_DIR: u32 = 0x145;
const CB_GETCOUNT: u32 = 0x146;
const CB_GETCURSEL: u32 = 0x147;
const CB_GETLBTEXT: u32 = 0x148;
const CB_GETLBTEXTLEN: u32 = 0x149;
const CB_INSERTSTRING: u32 = 0x14A;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_FINDSTRING: u32 = 0x14C;
const CB_SELECTSTRING: u32 = 0x14D;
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
const CB_FINDSTRINGEXACT: u32 = 0x158;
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
    let c = combo_proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    let l = combolbox_proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    crate::controls::class(COMBOBOX, 0x8B, c as usize as u64, instance, crate::controls::ARROW, 8);
    crate::controls::class(COMBOLBOX, 0x808, l as usize as u64, instance, crate::controls::ARROW, 8);
}

// ------------------------------------------------------------ state

const DROPPED: u32 = 1;
const FOCUSED: u32 = 2;
const EXTENDED_UI: u32 = 4;
const PRESSED: u32 = 8;

#[derive(Clone, Copy, Default)]
struct State {
    list: u64,
    edit: u64,
    font: u32,
    flags: u32,
    /// The face's height, the dropped list's height, its width (0: the
    /// combo box's), the selection when the list dropped.
    face: i32,
    drop_h: i32,
    drop_w: i32,
    sel_at_drop: i32,
    /// The list's style bits the combo box gave it (its own scroll bars).
    scroll: u32,
}

const WORDS: usize = 12;

fn block(h: u64) -> u64 {
    crate::GetWindowLongPtrW(h, 0)
}

fn load(h: u64) -> Option<State> {
    let b = block(h);
    if b == 0 {
        return None;
    }
    let w = |i: u64| ptr::read_u32(b + 4 * i);
    let q = |i: u64| u64::from(w(i)) | (u64::from(w(i + 1)) << 32);
    Some(State {
        list: q(0),
        edit: q(2),
        font: w(4),
        flags: w(5),
        face: w(6) as i32,
        drop_h: w(7) as i32,
        drop_w: w(8) as i32,
        sel_at_drop: w(9) as i32,
        scroll: w(10),
    })
}

fn save(h: u64, st: &State) {
    let b = block(h);
    if b == 0 {
        return;
    }
    let v = [
        st.list as u32,
        (st.list >> 32) as u32,
        st.edit as u32,
        (st.edit >> 32) as u32,
        st.font,
        st.flags,
        st.face as u32,
        st.drop_h as u32,
        st.drop_w as u32,
        st.sel_at_drop as u32,
        st.scroll,
        0,
    ];
    for (i, x) in v.iter().enumerate() {
        ptr::write_u32(b + 4 * i as u64, *x);
    }
}

fn kind(style: u32) -> u32 {
    style & 3
}

fn notify(h: u64, code: u32) {
    let parent = crate::state::GetParent(h);
    if parent != 0 {
        let id = crate::focus::GetDlgCtrlID(h) as u32;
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
    crate::geometry::GetSystemMetricsForDpi(2, crate::geometry::GetDpiForWindow(h))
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
    let hdc = crate::GetDC(h);
    if hdc == 0 {
        return 22;
    }
    let old = if font != 0 { select(hdc, u64::from(font)) } else { 0 };
    let mut tm = [0u8; 60];
    let (ok, _) = call_e(op::GDI_TEXT, &[nt_types::window::gdi_text::METRICS, hdc, ptr::addr_of(&mut tm), 0]);
    if old != 0 {
        select(hdc, old);
    }
    crate::ReleaseDC(h, hdc);
    let lh = if ok != 0 { i32::from_le_bytes(tm[..4].try_into().expect("4")) } else { 16 };
    lh + 6
}

/// Place the edit (and a simple combo box's list) in the face.
fn layout(h: u64) {
    let Some(st) = load(h) else { return };
    if st.edit != 0 {
        let t = text_rect(h, &st);
        crate::geometry::set_window_pos(st.edit, 0, t.l, t.t, t.r - t.l, t.b - t.t, 0x14, 0);
    }
    if kind(style_of(h)) == CBS_SIMPLE && st.list != 0 {
        let r = rect_of(h);
        crate::geometry::set_window_pos(st.list, 0, 0, st.face, r.r, (r.b - st.face).max(0), 0x14, 0);
    }
}

// ------------------------------------------------------------ drawing

fn ctlcolor(h: u64, hdc: u64) -> u64 {
    let parent = crate::state::GetParent(h);
    if parent != 0 {
        send(parent, WM_CTLCOLOREDIT, hdc, h)
    } else {
        crate::draw::default_ctlcolor(WM_CTLCOLOREDIT, hdc)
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
        let mut dis = [0u8; 64];
        dis[..4].copy_from_slice(&ODT_COMBOBOX.to_le_bytes());
        let id = crate::focus::GetDlgCtrlID(h) as u32;
        dis[4..8].copy_from_slice(&id.to_le_bytes());
        dis[8..12].copy_from_slice(&(sel as u32).to_le_bytes());
        dis[12..16].copy_from_slice(&1u32.to_le_bytes());
        let mut ods = ODS_COMBOBOXEDIT;
        if focused {
            ods |= 0x11;
        }
        dis[16..20].copy_from_slice(&ods.to_le_bytes());
        dis[24..32].copy_from_slice(&h.to_le_bytes());
        dis[32..40].copy_from_slice(&hdc.to_le_bytes());
        dis[40..56].copy_from_slice(&t.bytes());
        let data = if sel >= 0 { list_send(st, lbm::LB_GETITEMDATA, sel as u64, 0) } else { 0 };
        dis[56..64].copy_from_slice(&data.to_le_bytes());
        let parent = crate::state::GetParent(h);
        if parent != 0 {
            send(parent, WM_DRAWITEM, u64::from(id), ptr::addr_of(&mut dis));
        }
        return;
    }
    let old_text = call_e(op::GDI_TEXT, &[nt_types::window::gdi_text::STATE, hdc, 0, 0, 0]).0 as u32;
    if focused {
        fill_brush(hdc, t, crate::draw::GetSysColorBrush(COLOR_HIGHLIGHT));
        crate::controls::set_text_color(hdc, crate::draw::GetSysColor(COLOR_HIGHLIGHTTEXT));
    } else {
        fill_brush(hdc, t, brush);
        if style & WS_DISABLED != 0 {
            crate::controls::set_text_color(hdc, crate::draw::GetSysColor(COLOR_GRAYTEXT));
        }
    }
    if sel >= 0 {
        let n = list_send(st, lbm::LB_GETTEXTLEN, sel as u64, 0);
        if n != CB_ERR
            && let Some(b) = crate::proc::Buf::new(2 * n + 2)
        {
            list_send(st, lbm::LB_GETTEXT, sel as u64, b.0);
            let mut r = Rc { l: t.l + 2, ..t }.bytes();
            crate::draw::DrawTextW(hdc, b.0, n as i32, ptr::addr_of(&mut r), 0x20 | 0x4 | 0x800);
        }
    }
    crate::controls::set_text_color(hdc, old_text);
    if focused {
        let mut f = t.bytes();
        crate::draw::DrawFocusRect(hdc, ptr::addr_of(&mut f));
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
    let r = rect_of(h);
    let face = Rc { b: r.t + st.face, ..r };
    let mut e = face.bytes();
    crate::draw::DrawEdge(hdc, ptr::addr_of(&mut e), 0xA, 0xF);
    if kind(style) != CBS_SIMPLE {
        let mut b = button_rect(h, &st).bytes();
        let mut state = 5 | if st.flags & PRESSED != 0 { 0x200 } else { 0 };
        if style & WS_DISABLED != 0 {
            state |= 0x100;
        }
        crate::draw::DrawFrameControl(hdc, ptr::addr_of(&mut b), 3, state);
    }
    if kind(style) == CBS_DROPDOWNLIST {
        let brush = ctlcolor(h, hdc);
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
    let hdc = crate::BeginPaint(h, ptr::addr_of(&mut ps));
    if hdc != 0 {
        paint_face(h, hdc);
        crate::EndPaint(h, ptr::addr_of(&mut ps));
    }
}

/// Draw a drop-down list's face now, asking once (run r3
/// ctl-cb-setcursel-trace).
fn redraw_selection(h: u64) {
    if crate::state::IsWindowVisible(h) == 0 {
        return;
    }
    let Some(st) = load(h) else { return };
    if kind(style_of(h)) != CBS_DROPDOWNLIST {
        return;
    }
    let hdc = crate::GetDC(h);
    if hdc == 0 {
        return;
    }
    let old_font = if st.font != 0 { select(hdc, u64::from(st.font)) } else { 0 };
    let old_mode = set_bk_mode(hdc, 1);
    let brush = ctlcolor(h, hdc);
    draw_selection(h, &st, hdc, brush);
    set_bk_mode(hdc, old_mode);
    if old_font != 0 {
        select(hdc, old_font);
    }
    crate::ReleaseDC(h, hdc);
}

/// Repaint the face now (invalidated and updated).
fn repaint_now(h: u64) {
    invalidate(h, true);
    crate::UpdateWindow(h);
}

// ------------------------------------------------------------ the edit's text

/// The edit shows item `i` (an empty text for -1).
fn edit_from_item(st: &State, i: i32) {
    if st.edit == 0 {
        return;
    }
    let n = if i >= 0 { list_send(st, lbm::LB_GETTEXTLEN, i as u64, 0) } else { CB_ERR };
    let buf = crate::proc::Buf::new(if n == CB_ERR { 2 } else { 2 * n + 2 });
    let Some(b) = buf else { return };
    ptr::write_u16(b.0, 0);
    if n != CB_ERR {
        list_send(st, lbm::LB_GETTEXT, i as u64, b.0);
    }
    crate::edit::set_text_quiet(st.edit, b.0);
    send(st.edit, crate::edit::EM_SETSEL, 0, u64::MAX);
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

/// Drop the list down (CBN_DROPDOWN, the face repainted, the list shown
/// below the combo box holding the capture; the focus stays: run r3
/// ctl-cb-showdropdown-trace, state-ctl-cb-dropped).
fn drop_down(h: u64) {
    let Some(mut st) = load(h) else { return };
    if st.flags & DROPPED != 0 || kind(style_of(h)) == CBS_SIMPLE || st.list == 0 {
        return;
    }
    notify(h, CBN_DROPDOWN);
    let Some(mut st2) = load(h) else { return };
    st2.flags |= DROPPED;
    st2.sel_at_drop = cursel(&st2);
    st = st2;
    save(h, &st);
    repaint_now(h);
    // Below the combo box, in screen coordinates: the dropped height, or
    // the items' if fewer.
    let mut wr = [0i32; 4];
    crate::geometry::GetWindowRect(h, ptr::addr_of(&mut wr));
    let count = list_send(&st, lbm::LB_GETCOUNT, 0, 0) as i32;
    let ih = list_send(&st, lbm::LB_GETITEMHEIGHT, 0, 0) as i32;
    let want = (count.max(1) * ih.max(1) + 2).min(st.drop_h.max(ih + 2));
    let w = if st.drop_w > 0 { st.drop_w.max(wr[2] - wr[0]) } else { wr[2] - wr[0] };
    // SWP_SHOWWINDOW | SWP_NOACTIVATE.
    crate::geometry::set_window_pos(st.list, 0, wr[0], wr[3], w, want, 0x50, 0);
    let sel = cursel(&st);
    if sel >= 0 {
        send(st.list, lbm::LB_SETTOPINDEX, sel as u64, 0);
    }
    crate::focus::SetCapture(st.list);
}

/// Close the dropped list: CBN_SELENDOK or CBN_SELENDCANCEL, the list
/// drawn twice as it gives back the selection, hidden, the face resized
/// (SetWindowPos 0x16), repainted, then CBN_CLOSEUP (run r3
/// ctl-cb-hidedropdown-trace); an accepted change tells CBN_SELCHANGE.
fn close_up(h: u64, ok: bool) {
    let Some(mut st) = load(h) else { return };
    if st.flags & DROPPED == 0 {
        return;
    }
    st.flags &= !DROPPED;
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
    if crate::focus::GetCapture() == st.list {
        crate::focus::ReleaseCapture();
    }
    // SWP_HIDEWINDOW | SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
    crate::geometry::set_window_pos(st.list, 0, 0, 0, 0, 0, 0x97, 0);
    let mut wr = [0i32; 4];
    crate::geometry::GetWindowRect(h, ptr::addr_of(&mut wr));
    // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE.
    crate::geometry::set_window_pos(h, 0, 0, 0, wr[2] - wr[0], wr[3] - wr[1], 0x16, 0);
    if ok && sel != st.sel_at_drop {
        selection_shown(h);
    }
    repaint_now(h);
    if ok && sel != st.sel_at_drop {
        notify(h, CBN_SELCHANGE);
    }
    notify(h, CBN_CLOSEUP);
}

/// The dropped list's choice (its button came up over an item).
pub(crate) fn list_chosen(combo: u64) {
    close_up(combo, true);
}

// ------------------------------------------------------------ creation

fn create(h: u64, cs: u64) -> bool {
    let b = k_alloc(4 * WORDS as u64);
    if b == 0 {
        return false;
    }
    crate::SetWindowLongPtrW(h, 0, b);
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
    let cy = if cs != 0 { ptr::read_u32(cs + 32) as i32 } else { 0 };
    st.drop_h = (cy - st.face).max(st.face);
    save(h, &st);
    true
}

fn k_alloc(size: u64) -> u64 {
    crate::imports::RtlAllocateHeap(crate::imports::GetProcessHeap(), 8, size)
}

/// WM_CREATE: the edit and the list.
fn create_children(h: u64) -> bool {
    let Some(mut st) = load(h) else { return false };
    let style = style_of(h);
    let instance = crate::GetWindowLongPtrW(h, -6);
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
        st.edit = crate::CreateWindowExW(
            0,
            EDIT.as_ptr() as u64,
            0,
            es,
            t.l,
            t.t,
            t.r - t.l,
            t.b - t.t,
            h,
            EDIT_ID,
            instance,
            0,
        );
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
        crate::CreateWindowExW(
            0,
            COMBOLBOX.as_ptr() as u64,
            0,
            ls | WS_VISIBLE,
            0,
            st.face,
            r.r,
            (r.b - st.face).max(0),
            h,
            0,
            instance,
            h,
        )
    } else {
        // A child of the desktop (run r3 ctl-combo-list-parent desk,
        // -exstyle 0x80), the combo box its creation parameter.
        crate::CreateWindowExW(
            WS_EX_TOOLWINDOW,
            COMBOLBOX.as_ptr() as u64,
            0,
            ls,
            0,
            0,
            r.r.max(1),
            st.drop_h.max(1),
            crate::geometry::GetDesktopWindow(),
            0,
            instance,
            h,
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
        crate::geometry::GetWindowRect(h, ptr::addr_of(&mut wr));
        let frame = (wr[3] - wr[1]) - (r.b - r.t);
        crate::geometry::set_window_pos(h, 0, 0, 0, wr[2] - wr[0], st.face + frame, 0x16, 0);
    }
    true
}

fn destroy(h: u64) {
    if let Some(st) = load(h) {
        if st.list != 0 && kind(style_of(h)) != CBS_SIMPLE {
            crate::DestroyWindow(st.list);
        }
        crate::imports::RtlFreeHeap(crate::imports::GetProcessHeap(), 0, block(h));
        crate::SetWindowLongPtrW(h, 0, 0);
    }
}

// ------------------------------------------------------------ forwarding

/// An owner-draw message from the list, as the combo box's own: CtlType
/// ODT_COMBOBOX, its id and window (Windows documentation of
/// WM_DRAWITEM for combo boxes).
fn forward_owner_draw(h: u64, m: u32, lp: u64) -> u64 {
    let parent = crate::state::GetParent(h);
    if parent == 0 || lp == 0 {
        return 0;
    }
    let id = crate::focus::GetDlgCtrlID(h) as u32;
    ptr::write_u32(lp, ODT_COMBOBOX);
    ptr::write_u32(lp + 4, id);
    match m {
        WM_DRAWITEM => ptr::write_u64(lp + 24, h),
        WM_DELETEITEM => ptr::write_u64(lp + 16, h),
        WM_COMPAREITEM => ptr::write_u64(lp + 8, h),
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
            0x100 => {
                if let Some(mut st) = load(h) {
                    st.flags |= FOCUSED;
                    save(h, &st);
                }
                notify(h, CBN_SETFOCUS);
            }
            0x200 => {
                if st.flags & DROPPED != 0 {
                    close_up(h, false);
                } else {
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
                        selection_shown(h);
                        notify(h, CBN_SELCHANGE);
                    }
                } else if st.edit != 0 {
                    edit_from_item(&st, cursel(&st));
                }
            }
            2 => notify(h, CBN_DBLCLK),
            _ => {}
        }
    }
}

// ------------------------------------------------------------ keys and mouse

/// A key changed a closed drop-down's selection: CBN_SELENDOK, then
/// CBN_SELCHANGE (M9 Task 27 r3 cc-combo-down-closed, cc-combo-type-d).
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

fn on_key(h: u64, wp: u64, lp: u64) -> u64 {
    let Some(st) = load(h) else { return 0 };
    let dropped = st.flags & DROPPED != 0;
    match wp {
        // F4 drops or closes; closing so accepts (r3 cc-combo-f4-again:
        // CBN_SELENDOK, CBN_CLOSEUP).
        0x73 => {
            if dropped {
                close_up(h, true);
            } else {
                drop_down(h);
            }
            0
        }
        0x0D if dropped => {
            close_up(h, true);
            0
        }
        0x1B if dropped => {
            close_up(h, false);
            0
        }
        0x21..=0x28 => {
            if dropped || st.edit == 0 || kind(style_of(h)) == CBS_SIMPLE {
                let before = cursel(&st);
                send(st.list, WM_KEYDOWN, wp, lp);
                if cursel(&st) != before {
                    if dropped {
                        dropped_change(h);
                    } else if kind(style_of(h)) == CBS_SIMPLE {
                        selection_shown(h);
                        notify(h, CBN_SELCHANGE);
                    } else {
                        closed_change(h);
                    }
                }
            } else {
                // The edit's own keys, the list moved by Up and Down.
                let before = cursel(&st);
                send(st.list, WM_KEYDOWN, wp, lp);
                if cursel(&st) != before {
                    selection_shown(h);
                    notify(h, CBN_SELCHANGE);
                }
            }
            0
        }
        _ => crate::DefWindowProcW(h, WM_KEYDOWN, wp, lp),
    }
}

fn mouse_xy(lp: u64) -> (i32, i32) {
    (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16))
}

// ------------------------------------------------------------ the procedures

/// The ComboBox window procedure.
pub extern "system" fn combo_proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    match m {
        WM_NCCREATE => {
            if !create(h, lp) {
                return 0;
            }
            crate::DefWindowProcW(h, m, wp, lp)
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
        WM_NCDESTROY => crate::DefWindowProcW(h, m, wp, lp),
        _ if load(h).is_none() => crate::DefWindowProcW(h, m, wp, lp),
        // DLGC_WANTCHARS | DLGC_WANTARROWS (run r3 ctl-dlgcode-combo-* 0x81).
        WM_GETDLGCODE => 0x81,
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
                    crate::state::EnableWindow(st.edit, u32::from(wp != 0));
                }
                crate::state::EnableWindow(st.list, u32::from(wp != 0));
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
                crate::focus::SetFocus(st.edit);
                send(st.edit, crate::edit::EM_SETSEL, 0, u64::MAX);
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
                    close_up(h, false);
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
            let parent = crate::state::GetParent(h);
            if parent != 0 { send(parent, m, wp, lp) } else { crate::draw::default_ctlcolor(m, wp) }
        }
        WM_DRAWITEM | WM_MEASUREITEM | WM_DELETEITEM | WM_COMPAREITEM => forward_owner_draw(h, m, lp),
        WM_KEYDOWN => on_key(h, wp, lp),
        // Alt+Down and Alt+Up toggle the list as F4 does (M9 Task 27,
        // D412: r3 cc-combo-alt-down, cc-combo-alt-up).
        WM_SYSKEYDOWN if matches!(wp, 0x26 | 0x28) => on_key(h, 0x73, lp),
        WM_CHAR => {
            let Some(st) = load(h) else { return 0 };
            if st.edit == 0 {
                let before = cursel(&st);
                send(st.list, WM_CHAR, wp, lp);
                if cursel(&st) != before {
                    if st.flags & DROPPED != 0 {
                        dropped_change(h);
                    } else if kind(style_of(h)) == CBS_SIMPLE {
                        selection_shown(h);
                        notify(h, CBN_SELCHANGE);
                    } else {
                        closed_change(h);
                    }
                }
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let Some(st) = load(h) else { return 0 };
            if crate::focus::GetFocus() != h && crate::focus::GetFocus() != st.edit {
                crate::focus::SetFocus(h);
            }
            let (x, y) = mouse_xy(lp);
            let b = button_rect(h, &st);
            let on_button = x >= b.l && x < b.r && y >= b.t && y < b.b;
            if kind(style_of(h)) == CBS_DROPDOWNLIST || on_button {
                if st.flags & DROPPED != 0 {
                    close_up(h, true);
                } else {
                    drop_down(h);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            let Some(st) = load(h) else { return 0 };
            if st.flags & DROPPED == 0 {
                let key = if (wp >> 16) as u16 as i16 > 0 { 0x26 } else { 0x28 };
                on_key(h, key, 0);
            } else {
                send(st.list, m, wp, lp);
            }
            0
        }
        WM_SETTEXT => {
            let Some(st) = load(h) else { return 0 };
            if st.edit != 0 {
                crate::edit::set_text_quiet(st.edit, lp)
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
            let Some(b) = crate::proc::Buf::new(2 * n + 2) else { return 0 };
            list_send(&st, lbm::LB_GETTEXT, sel as u64, b.0);
            let k = n.min(wp - 1);
            ptr::copy(lp, b.0, 2 * k);
            ptr::write_u16(lp + 2 * k, 0);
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
                crate::edit::set_text_quiet(st.edit, ptr::addr_of(&mut z));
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
                drop_down(h);
            } else {
                close_up(h, false);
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
            crate::geometry::GetWindowRect(h, ptr::addr_of(&mut wr));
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
                        crate::edit::EM_SETSEL,
                        lp as u16 as i16 as i64 as u64,
                        (lp >> 16) as u16 as i16 as i64 as u64,
                    );
                    1
                }
            }
        }
        CB_DIR => {
            ptr::set_last_error(50);
            CB_ERR
        }
        CB_GETCOMBOBOXINFO => {
            let Some(st) = load(h) else { return 0 };
            if lp == 0 || ptr::read_u32(lp) != 64 {
                ptr::set_last_error(INVALID_PARAMETER);
                return 0;
            }
            let t = text_rect(h, &st);
            let b = if kind(style_of(h)) == CBS_SIMPLE { Rc::default() } else { button_rect(h, &st) };
            t.write(lp + 4);
            b.write(lp + 20);
            ptr::write_u32(lp + 36, if st.flags & PRESSED != 0 { 8 } else { 0 });
            ptr::write_u64(lp + 40, h);
            ptr::write_u64(lp + 48, st.edit);
            ptr::write_u64(lp + 56, st.list);
            1
        }
        _ => crate::DefWindowProcW(h, m, wp, lp),
    }
}

/// The ComboLBox window procedure: the ListBox procedure, plus a dropped
/// list's mouse while it holds the capture: an item follows the mouse, a
/// click outside cancels, the capture lost closes it.
pub extern "system" fn combolbox_proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    let dropped = || {
        let c = list_combo(h);
        c != 0 && load(c).is_some_and(|s| s.flags & DROPPED != 0)
    };
    match m {
        WM_LBUTTONDOWN if dropped() => {
            let (x, y) = mouse_xy(lp);
            let r = rect_of(h);
            if x < r.l || y < r.t || x >= r.r || y >= r.b {
                close_up(list_combo(h), false);
                return 0;
            }
            lbm::listbox_proc(h, m, wp, lp)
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
        WM_LBUTTONUP if dropped() => {
            let (x, y) = mouse_xy(lp);
            let r = rect_of(h);
            if x >= r.l && y >= r.t && x < r.r && y < r.b {
                list_chosen(list_combo(h));
            }
            0
        }
        WM_CAPTURECHANGED if dropped() && lp != h => {
            close_up(list_combo(h), false);
            0
        }
        _ => lbm::listbox_proc(h, m, wp, lp),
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
pub extern "system" fn GetComboBoxInfo(h: u64, info: u64) -> u32 {
    crate::SendMessageW(h, CB_GETCOMBOBOXINFO, 0, info) as u32
}
