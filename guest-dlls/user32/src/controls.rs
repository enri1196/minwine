//! The Button and Static classes (M9 Task 26, D371, D387): user32's own
//! window procedures, registered as system classes at process start with
//! run r3's class data (`ctl-classinfo-button`, `-static`), drawn in the
//! classic look through GDI, talking to their parents with messages in r3's
//! orders (`ctl-*-trace`).

use crate::old::imports::HeapBlock;
use crate::old::ptr::GuestPtr;
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use guest_common::field;
use nt_types::abi::{DrawItemStruct, Rect, TextMetricW, WndClassExW};
use nt_types::window::{self as op, gdi_dc, gdi_text as t};
use nt_types::{Ptr, SPtr};

const WM_ENABLE: u32 = 0x0A;
const WM_SETTEXT: u32 = 0x0C;
const WM_PAINT: u32 = 0x0F;
const WM_ERASEBKGND: u32 = 0x14;
const WM_SETFOCUS: u32 = 0x07;
const WM_KILLFOCUS: u32 = 0x08;
const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const WM_DRAWITEM: u32 = 0x2B;
const WM_NCHITTEST: u32 = 0x84;
const WM_GETDLGCODE: u32 = 0x87;
const WM_KEYDOWN: u32 = 0x100;
const WM_KEYUP: u32 = 0x101;
const WM_COMMAND: u32 = 0x111;
const WM_MOUSEMOVE: u32 = 0x200;
const WM_LBUTTONDOWN: u32 = 0x201;
const WM_LBUTTONUP: u32 = 0x202;
const WM_LBUTTONDBLCLK: u32 = 0x203;
const WM_CAPTURECHANGED: u32 = 0x215;
const WM_CTLCOLORBTN: u32 = 0x135;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const BM_GETCHECK: u32 = 0xF0;
const BM_SETCHECK: u32 = 0xF1;
const BM_GETSTATE: u32 = 0xF2;
const BM_SETSTATE: u32 = 0xF3;
const BM_SETSTYLE: u32 = 0xF4;
const BM_CLICK: u32 = 0xF5;
const BM_GETIMAGE: u32 = 0xF6;
const BM_SETIMAGE: u32 = 0xF7;
const STM_SETICON: u32 = 0x170;
const STM_GETICON: u32 = 0x171;
const STM_SETIMAGE: u32 = 0x172;
const STM_GETIMAGE: u32 = 0x173;
const DLGC_STATIC: u64 = 0x100;
const DLGC_BUTTON: u64 = 0x2000;
const DLGC_DEFPUSHBUTTON: u64 = 0x10;
const DLGC_UNDEFPUSHBUTTON: u64 = 0x20;
const DLGC_RADIOBUTTON: u64 = 0x40;
const HTTRANSPARENT: u64 = u64::MAX;
const BST_CHECKED: u64 = 1;
const BST_INDETERMINATE: u64 = 2;
const BST_PUSHED: u64 = 4;
const BST_FOCUS: u64 = 8;
/// The button's own bit: the mouse (or BM_CLICK) is down on it.
const DOWN: u64 = 0x100;
/// The button's own bit: the mouse holds it (the press took the capture).
const TRACK: u64 = 0x1000;
/// BM_GETSTATE's bits while the mouse holds a button (run r5
/// `snap:...,B1=0x6c` pushed, `0x68` off it; undocumented, D449).
const TRACK_STATE: u64 = 0x60;
const MK_LBUTTON: u64 = 0x1;
const WS_GROUP: u32 = 0x0002_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const GWL_STYLE: i32 = -16;
const COLOR_GRAYTEXT: u32 = 17;
const COLOR_BTNTEXT: u32 = 18;
const COLOR_WINDOWTEXT: u32 = 8;
const COLOR_WINDOWFRAME: u64 = 6;

/// The button types (BS_TYPEMASK).
const BS_PUSHBUTTON: u32 = 0;
const BS_DEFPUSHBUTTON: u32 = 1;
const BS_CHECKBOX: u32 = 2;
const BS_AUTOCHECKBOX: u32 = 3;
const BS_RADIOBUTTON: u32 = 4;
const BS_3STATE: u32 = 5;
const BS_AUTO3STATE: u32 = 6;
const BS_GROUPBOX: u32 = 7;
const BS_USERBUTTON: u32 = 8;
const BS_AUTORADIOBUTTON: u32 = 9;
const BS_PUSHBOX: u32 = 0xA;
const BS_OWNERDRAW: u32 = 0xB;
const BS_NOTIFY: u32 = 0x4000;

/// Register system class `name` with `extra` window bytes and system
/// cursor `cursor` (run r3 ctl-classinfo-*).
pub(crate) fn class(name: &[u16], style: u32, procedure: u64, instance: u64, cursor: u64, extra: u32) {
    let mut wc = WndClassExW {
        cb_size: size_of::<WndClassExW>() as u32,
        style,
        wnd_proc: nt_types::narrow(procedure),
        wnd_extra: extra as i32,
        instance: nt_types::narrow(instance),
        cursor: nt_types::narrow(crate::old::cursor::LoadCursorW(0, nt_types::narrow(cursor))),
        class_name: nt_types::narrow(name.as_ptr() as u64),
        ..WndClassExW::default()
    };
    let _ = call_e(op::REGISTER, &[ptr::addr_of(&mut wc), 2]);
}

const BUTTON: &[u16] = &[66, 117, 116, 116, 111, 110, 0];
const STATIC: &[u16] = &[83, 116, 97, 116, 105, 99, 0];

/// IDC_ARROW.
pub(crate) const ARROW: u64 = 32512;

/// Register Button (style 0x8b) and Static (0x88) with the arrow cursor, as
/// r3 shows them, Edit (D394), ScrollBar (D395), ListBox, ComboBox and
/// ComboLBox (D396).
pub(crate) fn register(instance: u64) {
    let b = button_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let s = static_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    class(BUTTON, 0x8B, b as usize as u64, instance, ARROW, 8);
    class(STATIC, 0x88, s as usize as u64, instance, ARROW, 8);
    crate::old::edit::register(instance);
    crate::old::scroll::register(instance);
    crate::old::listbox::register(instance);
    crate::old::combo::register(instance);
    crate::old::dialog::register(instance);
    crate::old::mdi::register(instance);
}

pub(crate) fn send(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    crate::old::SendMessageW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
}

pub(crate) fn style_of(h: u64) -> u32 {
    crate::old::GetWindowLongW(nt_types::narrow(h), GWL_STYLE)
}

pub(crate) fn rect_of(h: u64) -> Rc {
    let mut b = Rect::default();
    crate::old::GetClientRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut b)));
    Rc::from(b)
}

/// The window's text in a heap buffer, and its length: read as Windows'
/// controls read theirs, with no WM_GETTEXT (run r3 traces show none).
pub(crate) fn text_of(h: u64) -> Option<(HeapBlock, i32)> {
    let n = crate::old::state::default_gettextlength(h, false);
    let b = crate::old::proc::buf(2 * (n + 1))?;
    ptr::write_u16(b.addr(), 0);
    let got = crate::old::state::default_gettext(h, n + 1, b.addr(), false);
    Some((b, got as i32))
}

pub(crate) fn set_text_color(hdc: u64, color: u32) {
    let _ = call_e(op::GDI_TEXT, &[t::STATE, hdc, 0, 1, u64::from(color)]);
}

pub(crate) fn set_bk_mode(hdc: u64, mode: u64) -> u64 {
    call_e(op::GDI_TEXT, &[t::STATE, hdc, 2, 1, mode]).0
}

pub(crate) fn select(hdc: u64, object: u64) -> u64 {
    let mut free = op::FreeBits::default();
    call_e(op::GDI_SELECT, &[hdc, object, ptr::addr_of(&mut free)]).0
}

fn draw_text(hdc: u64, text: u64, n: i32, r: &mut Rc, flags: u32) -> i32 {
    let mut b = r.abi();
    let v = crate::old::draw::DrawTextW(
        nt_types::narrow(hdc),
        nt_types::narrow(text),
        n,
        nt_types::narrow(ptr::addr_of(&mut b)),
        flags,
    );
    *r = Rc::from(b);
    v
}

pub(crate) fn notify_parent(h: u64, code: u32) {
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
    if parent != 0 {
        send(parent, WM_COMMAND, u64::from(id & 0xFFFF) | (u64::from(code) << 16), h);
    }
}

// ------------------------------------------------------------ Button

/// UISF_HIDEFOCUS: the keyboard has not been used in the dialog (D397).
fn hides_focus(h: u64) -> bool {
    crate::old::dialog::query_ui_state(h) & 1 != 0
}

fn kind(style: u32) -> u32 {
    style & 0xF
}

/// The button's state (window extra bytes 0 to 3) and font (4 to 7: GDI
/// handles are 32-bit), as LONGs: a LONG_PTR is one of them in the 32-bit
/// build.
fn state(h: u64) -> u64 {
    u64::from(crate::old::GetWindowLongW(nt_types::narrow(h), 0))
}

fn font(h: u64) -> u64 {
    u64::from(crate::old::GetWindowLongW(nt_types::narrow(h), 4))
}

fn set_state(h: u64, s: u64) {
    crate::old::SetWindowLongW(nt_types::narrow(h), 0, s as u32);
}

fn set_font(h: u64, f: u64) {
    crate::old::SetWindowLongW(nt_types::narrow(h), 4, f as u32);
}

fn dlgcode(style: u32) -> u64 {
    match kind(style) {
        BS_PUSHBUTTON | BS_PUSHBOX | BS_OWNERDRAW | BS_USERBUTTON => DLGC_BUTTON | DLGC_UNDEFPUSHBUTTON,
        BS_DEFPUSHBUTTON => DLGC_BUTTON | DLGC_DEFPUSHBUTTON,
        BS_RADIOBUTTON | BS_AUTORADIOBUTTON => DLGC_BUTTON | DLGC_RADIOBUTTON,
        BS_GROUPBOX => DLGC_STATIC,
        _ => DLGC_BUTTON,
    }
}

/// Push-like buttons ask their parent with WM_CTLCOLORBTN, check boxes,
/// radio buttons and group boxes with WM_CTLCOLORSTATIC (run r3
/// `ctlcolor:3,Push`, `ctlcolor:6,Chk`).
fn ctlcolor_message(style: u32) -> u32 {
    match kind(style) {
        BS_PUSHBUTTON | BS_DEFPUSHBUTTON | BS_PUSHBOX | BS_OWNERDRAW | BS_USERBUTTON => WM_CTLCOLORBTN,
        _ => WM_CTLCOLORSTATIC,
    }
}

/// Take the visible siblings above `h` out of `hdc`'s clipping region: a
/// group box is made after the controls in it, so it is painted after them
/// and its background would hide them (D1141).
fn exclude_siblings_above(h: u64, hdc: u64) {
    let mut above = h;
    loop {
        above = crate::old::focus::GetWindow(nt_types::narrow(above), 3);
        if above == 0 {
            return;
        }
        if crate::old::state::IsWindowVisible(nt_types::narrow(above)) == 0 {
            continue;
        }
        let mut r = Rect::default();
        let at = nt_types::narrow(ptr::addr_of(&mut r));
        crate::old::geometry::GetWindowRect(nt_types::narrow(above), at);
        crate::old::geometry::MapWindowPoints(nt_types::narrow(0), nt_types::narrow(h), at, 2);
        let side = |v: i32| v as i64 as u64;
        call_e(op::GDI_DC, &[gdi_dc::CLIP_RECT, hdc, side(r.left), side(r.top), side(r.right), side(r.bottom), 1]);
    }
}

/// Paint button `h` on `hdc` (the parent is asked for its colours first).
fn paint_button(h: u64, hdc: u64) {
    let style = style_of(h);
    let st = state(h);
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    let brush = if parent != 0 { send(parent, ctlcolor_message(style), hdc, h) } else { 0 };
    let r = rect_of(h);
    let disabled = style & WS_DISABLED != 0;
    if kind(style) == BS_OWNERDRAW {
        // DRAWITEMSTRUCT: CtlType ODT_BUTTON (4), CtlID, itemID 0, the action
        // and state, the window, the DC, the rectangle, item data 0.
        let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
        let mut ods = 0u32;
        if st & BST_PUSHED != 0 {
            ods |= 1;
        }
        if disabled {
            ods |= 4;
        }
        if st & BST_FOCUS != 0 {
            ods |= 0x10;
        }
        let mut dis = DrawItemStruct {
            ctl_type: 4,
            ctl_id: id,
            item_action: 1,
            item_state: ods,
            hwnd_item: nt_types::narrow(h),
            hdc: nt_types::narrow(hdc),
            rc_item: r.abi(),
            ..DrawItemStruct::default()
        };
        if parent != 0 {
            send(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
        }
        return;
    }
    let old_font = if font(h) != 0 { select(hdc, font(h)) } else { 0 };
    let old_mode = set_bk_mode(hdc, 1);
    let text = text_of(h);
    let (tp, tn) = text.as_ref().map_or((0, 0), |(b, n)| (b.addr(), *n));
    let ink = if disabled { COLOR_GRAYTEXT } else { COLOR_BTNTEXT };
    match kind(style) {
        BS_GROUPBOX => {
            call_e(op::GDI_DC, &[gdi_dc::SAVE, hdc]);
            exclude_siblings_above(h, hdc);
            fill_brush(hdc, r, brush);
            let mut m = TextMetricW::default();
            let mp = GuestPtr::of(&mut m);
            call_e(op::GDI_TEXT, &[t::METRICS, hdc, mp.addr(), 0]);
            let th = field!(mp, TextMetricW.height).read();
            let mut frame = Rc { t: r.t + th / 2, ..r }.abi();
            crate::old::draw::DrawEdge(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut frame)), 6, 0xF);
            if tn > 0 {
                let mut tr = Rc { l: r.l + 8, t: r.t, r: r.r - 8, b: r.t + th };
                draw_text(hdc, tp, tn, &mut tr, 0x420);
                fill_brush(hdc, Rc { l: tr.l - 2, r: tr.r + 2, ..tr }, brush);
                set_text_color(hdc, crate::old::draw::GetSysColor(ink as i32));
                let mut tr2 = Rc { l: r.l + 8, t: r.t, r: r.r - 8, b: r.t + th };
                draw_text(hdc, tp, tn, &mut tr2, 0x20);
            }
            // No bitmap was selected since: nothing to free.
            let mut free = op::FreeBits::default();
            call_e(op::GDI_DC, &[gdi_dc::RESTORE, hdc, -1i64 as u64, ptr::addr_of(&mut free)]);
        }
        BS_CHECKBOX | BS_AUTOCHECKBOX | BS_3STATE | BS_AUTO3STATE | BS_RADIOBUTTON | BS_AUTORADIOBUTTON => {
            fill_brush(hdc, r, brush);
            let radio = matches!(kind(style), BS_RADIOBUTTON | BS_AUTORADIOBUTTON);
            let three = matches!(kind(style), BS_3STATE | BS_AUTO3STATE);
            let size = 13;
            let top = r.t + (r.b - r.t - size) / 2;
            let mut boxr = Rc { l: r.l, t: top, r: r.l + size, b: top + size }.abi();
            let mut dfcs = if radio {
                4
            } else if three {
                8
            } else {
                0
            };
            if st & (BST_CHECKED | BST_INDETERMINATE) != 0 {
                dfcs |= 0x400;
            }
            if st & BST_PUSHED != 0 {
                dfcs |= 0x200;
            }
            if disabled {
                dfcs |= 0x100;
            }
            crate::old::draw::DrawFrameControl(
                nt_types::narrow(hdc),
                nt_types::narrow(ptr::addr_of(&mut boxr)),
                4,
                dfcs,
            );
            set_text_color(
                hdc,
                crate::old::draw::GetSysColor(if disabled { COLOR_GRAYTEXT } else { COLOR_WINDOWTEXT } as i32),
            );
            let mut tr = Rc { l: r.l + size + 4, ..r };
            draw_text(hdc, tp, tn, &mut tr, 0x24);
            if st & BST_FOCUS != 0 && tn > 0 && !hides_focus(h) {
                let mut fr = Rc { l: r.l + size + 4, ..r };
                draw_text(hdc, tp, tn, &mut fr, 0x424);
                let h2 = fr.b - fr.t;
                let ft = r.t + (r.b - r.t - h2) / 2;
                let mut f = Rc { l: fr.l - 1, t: ft - 1, r: fr.r + 1, b: ft + h2 + 1 }.abi();
                crate::old::draw::DrawFocusRect(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut f)));
            }
        }
        _ => {
            // Push buttons: the face, a frame when default, the text
            // centred, the focus rectangle inside.
            let mut face = r;
            if kind(style) == BS_DEFPUSHBUTTON {
                fill(hdc, Rc { b: r.t + 1, ..r }, COLOR_WINDOWFRAME);
                fill(hdc, Rc { t: r.b - 1, ..r }, COLOR_WINDOWFRAME);
                fill(hdc, Rc { r: r.l + 1, ..r }, COLOR_WINDOWFRAME);
                fill(hdc, Rc { l: r.r - 1, ..r }, COLOR_WINDOWFRAME);
                face = Rc { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 };
            }
            let mut fb = face.abi();
            let pushed = if st & BST_PUSHED != 0 { 0x200 } else { 0 };
            crate::old::draw::DrawFrameControl(
                nt_types::narrow(hdc),
                nt_types::narrow(ptr::addr_of(&mut fb)),
                4,
                0x10 | pushed,
            );
            set_text_color(hdc, crate::old::draw::GetSysColor(ink as i32));
            let off = if pushed != 0 { 1 } else { 0 };
            let mut tr = Rc { l: face.l + off, t: face.t + off, r: face.r + off, b: face.b + off };
            draw_text(hdc, tp, tn, &mut tr, 0x25);
            if st & BST_FOCUS != 0 && !hides_focus(h) {
                let mut f = Rc { l: face.l + 3, t: face.t + 3, r: face.r - 3, b: face.b - 3 }.abi();
                crate::old::draw::DrawFocusRect(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut f)));
            }
        }
    }
    set_bk_mode(hdc, old_mode);
    if old_font != 0 {
        select(hdc, old_font);
    }
}

fn fill(hdc: u64, r: Rc, color: u64) {
    if r.empty() {
        return;
    }
    let mut b = r.abi();
    let _ = call_e(op::GDI_FILL_RECT, &[hdc, ptr::addr_of(&mut b), color + 1]);
}

pub(crate) fn fill_brush(hdc: u64, r: Rc, brush: u64) {
    if r.empty() || brush == 0 {
        return;
    }
    let mut b = r.abi();
    let _ = call_e(op::GDI_FILL_RECT, &[hdc, ptr::addr_of(&mut b), brush]);
}

/// Paint a visible control now through its DC, `times` times (the number
/// of WM_CTLCOLOR* r3 shows for the change).
fn repaint(h: u64, times: u32, paint: fn(u64, u64)) {
    if crate::old::state::IsWindowVisible(nt_types::narrow(h)) == 0 {
        return;
    }
    for _ in 0..times {
        let hdc = crate::old::GetDC(nt_types::narrow(h));
        if hdc != 0 {
            paint(h, hdc);
            crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
        }
    }
}

pub(crate) fn invalidate(h: u64, erase: bool) {
    crate::old::InvalidateRect(nt_types::narrow(h), 0, u32::from(erase));
}

/// The next sibling of `h`, wrapping to the first.
fn next_sibling(h: u64) -> u64 {
    let n = crate::old::focus::GetWindow(nt_types::narrow(h), 2);
    if n != 0 { n } else { crate::old::focus::GetWindow(nt_types::narrow(h), 0) }
}

fn prev_sibling(h: u64) -> u64 {
    let n = crate::old::focus::GetWindow(nt_types::narrow(h), 3);
    if n != 0 { n } else { crate::old::focus::GetWindow(nt_types::narrow(h), 1) }
}

/// An auto radio button checked: itself, then the other radio buttons of
/// its group unchecked, each asked WM_GETDLGCODE, walking from it to the
/// group's end and around (run r3 ctl-radio2-click-trace).
fn check_radio_group(h: u64) {
    send(h, WM_GETDLGCODE, 0, 0);
    send(h, BM_SETCHECK, BST_CHECKED, 0);
    // The group's first item: the nearest WS_GROUP at or before `h`.
    let mut first = h;
    for _ in 0..1024 {
        if style_of(first) & WS_GROUP != 0 {
            break;
        }
        let p = prev_sibling(first);
        if p == h || p == 0 {
            break;
        }
        first = p;
    }
    let mut s = next_sibling(h);
    for _ in 0..1024 {
        if s == h || s == 0 {
            break;
        }
        // A WS_GROUP item starts the next group (the group's own first
        // item is in it).
        if s != first && style_of(s) & WS_GROUP != 0 {
            // Past the group's end: on to its start.
            s = first;
            if s == h {
                break;
            }
            continue;
        }
        if send(s, WM_GETDLGCODE, 0, 0) & DLGC_RADIOBUTTON != 0 {
            send(s, BM_SETCHECK, 0, 0);
        }
        s = next_sibling(s);
    }
}

/// Is client point `lp` (a mouse message's) inside button `h`?
fn inside(h: u64, lp: u64) -> bool {
    let r = rect_of(h);
    let (x, y) = (i32::from(lp as u16 as i16), i32::from((lp >> 16) as u16 as i16));
    x >= r.l && x < r.r && y >= r.t && y < r.b
}

/// The click's end (WM_LBUTTONUP, or the key-up of the space bar): the
/// face back up if it was down, then, when the button comes up over the
/// button (`click`), an automatic button's check; the capture released;
/// then BN_CLICKED for a click only (run r3 ctl-check-click-trace; run r5
/// `t-bt-press-out-release`: no BM_SETSTATE and no BN_CLICKED off the
/// button, D449).
fn release(h: u64, click: bool) {
    let st = state(h);
    if st & DOWN == 0 {
        return;
    }
    set_state(h, st & !(DOWN | TRACK));
    if st & BST_PUSHED != 0 {
        send(h, BM_SETSTATE, 0, 0);
    }
    let style = style_of(h);
    match kind(style) {
        _ if !click => {}
        BS_AUTOCHECKBOX => {
            send(h, BM_SETCHECK, if state(h) & BST_CHECKED != 0 { 0 } else { BST_CHECKED }, 0);
        }
        BS_AUTO3STATE => {
            let next = match state(h) & 3 {
                0 => 1,
                1 => 2,
                _ => 0,
            };
            send(h, BM_SETCHECK, next, 0);
        }
        BS_AUTORADIOBUTTON => check_radio_group(h),
        _ => {}
    }
    if crate::old::focus::GetCapture() == h {
        crate::old::focus::ReleaseCapture();
    }
    if click {
        notify_parent(h, 0);
    }
}

/// The Button window procedure.
pub extern "system" fn button_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::Button);
    match m {
        WM_GETDLGCODE => dlgcode(style_of(h)),
        WM_PAINT => {
            let mut ps = [0u8; 72];
            let hdc = crate::old::BeginPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
            if hdc != 0 {
                paint_button(h, hdc);
                crate::old::EndPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST if kind(style_of(h)) == BS_GROUPBOX => HTTRANSPARENT,
        WM_SETTEXT => {
            let v = crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp));
            repaint(h, 2, paint_button);
            v
        }
        WM_ENABLE => {
            repaint(h, 2, paint_button);
            0
        }
        WM_SETFONT => {
            set_font(h, wp);
            if lp != 0 {
                invalidate(h, true);
            }
            0
        }
        WM_GETFONT => font(h),
        WM_SETFOCUS => {
            set_state(h, state(h) | BST_FOCUS);
            repaint(h, 1, paint_button);
            if style_of(h) & BS_NOTIFY != 0 {
                notify_parent(h, 6);
            }
            // An unchecked radio button focused from the keyboard tells
            // BN_CLICKED (run r3 dlg-isdialogmessage-tab-trace-2:
            // cmd:204,0,R1; D397).
            let st = state(h);
            if matches!(kind(style_of(h)), BS_RADIOBUTTON | BS_AUTORADIOBUTTON)
                && st & DOWN == 0
                && st & (BST_CHECKED | BST_INDETERMINATE) == 0
            {
                notify_parent(h, 0);
            }
            0
        }
        // The keyboard cues changed: drawn again, twice (run r3
        // dlg-isdialogmessage-tab-trace-0, D397).
        0x128 => {
            let before = crate::old::dialog::query_ui_state(h);
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp));
            if (before ^ crate::old::dialog::query_ui_state(h)) & 3 != 0 {
                repaint(h, 2, paint_button);
            }
            0
        }
        WM_KILLFOCUS => {
            let st = state(h);
            set_state(h, st & !BST_FOCUS);
            if st & DOWN != 0 {
                set_state(h, state(h) & !(DOWN | TRACK));
                send(h, BM_SETSTATE, 0, 0);
                if crate::old::focus::GetCapture() == h {
                    crate::old::focus::ReleaseCapture();
                }
            }
            repaint(h, 1, paint_button);
            invalidate(h, false);
            if style_of(h) & BS_NOTIFY != 0 {
                notify_parent(h, 7);
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if kind(style_of(h)) == BS_GROUPBOX {
                return 0;
            }
            // Down before the focus: a click's focus is not the
            // keyboard's (no BN_CLICKED from WM_SETFOCUS). A double click
            // is another press: BN_CLICKED again, no BN_DBLCLK without
            // BS_NOTIFY (run r5 `t-bt-dbl`, `t-bt-dbl-check`,
            // `t-bt-dbl-radio`).
            set_state(h, state(h) | DOWN | TRACK);
            crate::old::focus::SetFocus(nt_types::narrow(h));
            crate::old::focus::SetCapture(nt_types::narrow(h));
            send(h, BM_SETSTATE, 1, 0);
            0
        }
        // While the mouse holds the button, every move pushes it or lets
        // it up by where the pointer is (run r5 `t-bt-press-out-back-release`:
        // `bmstate:0` off it, `bmstate:1` back on it, sent at each move).
        WM_MOUSEMOVE => {
            if state(h) & TRACK != 0 && wp & MK_LBUTTON != 0 && crate::old::focus::GetCapture() == h {
                send(h, BM_SETSTATE, u64::from(inside(h, lp)), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            release(h, inside(h, lp));
            0
        }
        WM_CAPTURECHANGED => {
            let st = state(h);
            if st & DOWN != 0 && lp != h {
                set_state(h, st & !(DOWN | TRACK));
                if st & BST_PUSHED != 0 {
                    send(h, BM_SETSTATE, 0, 0);
                }
            }
            0
        }
        // The space bar pushes and clicks (keyboard input is Task 27's;
        // posted keys work now).
        WM_KEYDOWN if wp == 0x20 => {
            if state(h) & DOWN == 0 {
                set_state(h, state(h) | DOWN);
                send(h, BM_SETSTATE, 1, 0);
            }
            0
        }
        WM_KEYUP if wp == 0x20 => {
            release(h, true);
            0
        }
        BM_GETCHECK => state(h) & (BST_CHECKED | BST_INDETERMINATE),
        BM_SETCHECK => {
            let style = style_of(h);
            if matches!(kind(style), BS_PUSHBUTTON | BS_DEFPUSHBUTTON | BS_GROUPBOX | BS_OWNERDRAW) {
                return 0;
            }
            let three = matches!(kind(style), BS_3STATE | BS_AUTO3STATE);
            let want = if three { wp & 3 } else { wp & 1 };
            let st = state(h);
            if st & 3 != want {
                set_state(h, (st & !3) | want);
                repaint(h, 1, paint_button);
            }
            0
        }
        BM_GETSTATE => {
            let st = state(h);
            let track = if st & TRACK != 0 { TRACK_STATE } else { 0 };
            st & (BST_CHECKED | BST_INDETERMINATE | BST_PUSHED | BST_FOCUS) | track
        }
        BM_SETSTATE => {
            let st = state(h);
            let want = if wp != 0 { st | BST_PUSHED } else { st & !BST_PUSHED };
            if want != st {
                set_state(h, want);
                repaint(h, 1, paint_button);
            }
            0
        }
        BM_SETSTYLE => {
            let style = style_of(h);
            // Set as the button's own state, with no WM_STYLECHANGING (run
            // r3 ctl-push-setstyle-def-trace).
            let value = u64::from((style & !0xFFFF) | (wp as u32 & 0xFFFF));
            let _ = call_e(op::LONG, &[h, GWL_STYLE as i64 as u64, 1, value, 4, 0]);
            if lp != 0 {
                invalidate(h, true);
            }
            0
        }
        BM_CLICK => {
            // A disabled button does nothing (run r3
            // ctl-push-click-disabled-check-trace).
            if style_of(h) & WS_DISABLED != 0 {
                return 0;
            }
            send(h, WM_LBUTTONDOWN, 0, 0);
            send(h, WM_LBUTTONUP, 0, 0);
            0
        }
        BM_GETIMAGE | BM_SETIMAGE => 0,
        _ => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}

// ------------------------------------------------------------ Static

const SS_ICON: u32 = 3;
const SS_BLACKRECT: u32 = 4;
const SS_GRAYRECT: u32 = 5;
const SS_WHITERECT: u32 = 6;
const SS_BLACKFRAME: u32 = 7;
const SS_GRAYFRAME: u32 = 8;
const SS_WHITEFRAME: u32 = 9;
const SS_SIMPLE: u32 = 0xB;
const SS_LEFTNOWORDWRAP: u32 = 0xC;
const SS_OWNERDRAW: u32 = 0xD;
const SS_BITMAP: u32 = 0xE;
const SS_ETCHEDHORZ: u32 = 0x10;
const SS_ETCHEDVERT: u32 = 0x11;
const SS_ETCHEDFRAME: u32 = 0x12;
const SS_REALSIZECONTROL: u32 = 0x40;
const SS_NOPREFIX: u32 = 0x80;
const SS_NOTIFY: u32 = 0x100;
const SS_CENTERIMAGE: u32 = 0x200;
const SS_SUNKEN: u32 = 0x1000;

fn static_type(style: u32) -> u32 {
    style & 0x1F
}

fn image_type(style: u32) -> bool {
    matches!(static_type(style), SS_ICON | SS_BITMAP)
}

/// A static's window extra bytes hold its image (icon and bitmap styles)
/// or its font (the text styles).
fn static_slot(h: u64) -> u64 {
    crate::old::GetWindowLongPtrW(h, 0)
}

fn paint_static(h: u64, hdc: u64) {
    let style = style_of(h);
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    let brush = if parent != 0 { send(parent, WM_CTLCOLORSTATIC, hdc, h) } else { 0 };
    let mut r = rect_of(h);
    let disabled = style & WS_DISABLED != 0;
    if style & SS_SUNKEN != 0 {
        let mut b = r.abi();
        crate::old::draw::DrawEdge(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut b)), 0xA, 0xF | 0x2000);
        r = Rc::from(b);
    }
    match static_type(style) {
        SS_BLACKRECT => fill(hdc, r, 6),
        SS_GRAYRECT => fill(hdc, r, 1),
        SS_WHITERECT => fill(hdc, r, 5),
        SS_BLACKFRAME | SS_GRAYFRAME | SS_WHITEFRAME => {
            let c = match static_type(style) {
                SS_BLACKFRAME => 6,
                SS_GRAYFRAME => 1,
                _ => 5,
            };
            fill(hdc, Rc { b: r.t + 1, ..r }, c);
            fill(hdc, Rc { t: r.b - 1, ..r }, c);
            fill(hdc, Rc { r: r.l + 1, ..r }, c);
            fill(hdc, Rc { l: r.r - 1, ..r }, c);
        }
        SS_ETCHEDHORZ | SS_ETCHEDVERT | SS_ETCHEDFRAME => {
            let flags = match static_type(style) {
                SS_ETCHEDHORZ => 0x2,
                SS_ETCHEDVERT => 0x1,
                _ => 0xF,
            };
            let mut b = r.abi();
            crate::old::draw::DrawEdge(nt_types::narrow(hdc), nt_types::narrow(ptr::addr_of(&mut b)), 6, flags);
        }
        SS_ICON => {
            fill_brush(hdc, r, brush);
            let icon = static_slot(h);
            if icon != 0 {
                let (x, y, w, hh) = if style & SS_CENTERIMAGE != 0 {
                    ((r.l + r.r) / 2 - 16, (r.t + r.b) / 2 - 16, 0, 0)
                } else {
                    (r.l, r.t, r.r - r.l, r.b - r.t)
                };
                crate::old::cursor::DrawIconEx(nt_types::narrow(hdc), x, y, nt_types::narrow(icon), w, hh, 0, 0, 3);
            }
        }
        SS_OWNERDRAW => {
            let id = crate::old::focus::GetDlgCtrlID(nt_types::narrow(h)) as u32;
            let mut dis = DrawItemStruct {
                ctl_type: 6,
                ctl_id: id,
                item_action: 1,
                hwnd_item: nt_types::narrow(h),
                hdc: nt_types::narrow(hdc),
                rc_item: r.abi(),
                ..DrawItemStruct::default()
            };
            if parent != 0 {
                send(parent, WM_DRAWITEM, u64::from(id), GuestPtr::of(&mut dis).addr());
            }
        }
        SS_BITMAP => {
            fill_brush(hdc, r, brush);
            let bitmap = static_slot(h);
            if let Some(size) = crate::old::drawstate::bitmap_size(bitmap) {
                let client = (r.r - r.l, r.b - r.t);
                let (at, to) = if style & SS_REALSIZECONTROL != 0 {
                    ((r.l, r.t), client)
                } else if style & SS_CENTERIMAGE != 0 {
                    ((r.l + (client.0 - size.0) / 2, r.t + (client.1 - size.1) / 2), size)
                } else {
                    ((r.l, r.t), size)
                };
                crate::old::drawstate::draw_bitmap(hdc, bitmap, at, to, size);
            }
        }
        ty => {
            // Text: SS_LEFT, SS_CENTER, SS_RIGHT word-wrapped; SS_SIMPLE and
            // SS_LEFTNOWORDWRAP on one line each.
            fill_brush(hdc, r, brush);
            let font = static_slot(h);
            let old_font = if font != 0 { select(hdc, font) } else { 0 };
            // The text's background is the parent's answer too: the DC is
            // opaque in the colour WM_CTLCOLORSTATIC left, unless the
            // parent made it transparent (D1141).
            if disabled {
                set_text_color(hdc, crate::old::draw::GetSysColor(COLOR_GRAYTEXT as i32));
            }
            let mut flags = match ty {
                1 => 0x1 | 0x10 | 0x40,
                2 => 0x2 | 0x10 | 0x40,
                SS_SIMPLE => 0x20 | 0x100,
                SS_LEFTNOWORDWRAP => 0x40,
                _ => 0x10 | 0x40,
            };
            if style & SS_NOPREFIX != 0 {
                flags |= 0x800;
            }
            if style & 0xC000 != 0 {
                flags |= match style & 0xC000 {
                    0x4000 => 0x8000,
                    0x8000 => 0x4000,
                    _ => 0x40000,
                };
            }
            if style & SS_CENTERIMAGE != 0 {
                flags |= 0x24;
            }
            if let Some((b, n)) = text_of(h) {
                let mut tr = r;
                draw_text(hdc, b.addr(), n, &mut tr, flags);
            }
            if old_font != 0 {
                select(hdc, old_font);
            }
        }
    }
}

/// Give the bitmap static `h` its bitmap's size (Learn, SS_BITMAP: "The
/// control ... ignores the specified width and height"), unless its style
/// keeps its own.
fn size_to_bitmap(h: u64, bitmap: u64) {
    let style = style_of(h);
    if static_type(style) != SS_BITMAP || style & (SS_CENTERIMAGE | SS_REALSIZECONTROL) != 0 {
        return;
    }
    let Some((w, hh)) = crate::old::drawstate::bitmap_size(bitmap) else { return };
    let client = rect_of(h);
    if (client.r, client.b) == (w, hh) {
        return;
    }
    // The window is larger than its client area by its borders.
    let mut outer = Rect::default();
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut outer)));
    let cx = w + (outer.right - outer.left) - client.r;
    let cy = hh + (outer.bottom - outer.top) - client.b;
    const NOMOVE_NOZORDER_NOACTIVATE: u32 = 0x16;
    crate::old::geometry::SetWindowPos(
        nt_types::narrow(h),
        nt_types::narrow(0),
        0,
        0,
        cx,
        cy,
        NOMOVE_NOZORDER_NOACTIVATE,
    );
}

/// The Static window procedure.
pub extern "system" fn static_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    crate::old::query::told(h, m, crate::old::query::Control::Static);
    match m {
        WM_GETDLGCODE => DLGC_STATIC,
        WM_PAINT => {
            let mut ps = [0u8; 72];
            let hdc = crate::old::BeginPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
            if hdc != 0 {
                paint_static(h, hdc);
                crate::old::EndPaint(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut ps)));
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            if style_of(h) & SS_NOTIFY != 0 {
                crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
            } else {
                HTTRANSPARENT
            }
        }
        WM_SETTEXT => {
            let v = crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp));
            repaint(h, 1, paint_static);
            v
        }
        WM_ENABLE => {
            repaint(h, 1, paint_static);
            if style_of(h) & SS_NOTIFY != 0 {
                notify_parent(h, if wp != 0 { 2 } else { 3 });
            }
            0
        }
        WM_SETFONT => {
            if !image_type(style_of(h)) {
                crate::old::SetWindowLongPtrW(h, 0, wp);
            }
            if lp != 0 {
                invalidate(h, true);
            }
            0
        }
        WM_GETFONT => {
            if image_type(style_of(h)) {
                0
            } else {
                static_slot(h)
            }
        }
        STM_SETICON | STM_SETIMAGE => {
            let image = if m == STM_SETICON { wp } else { lp };
            if !image_type(style_of(h)) {
                return 0;
            }
            let old = crate::old::SetWindowLongPtrW(h, 0, image);
            size_to_bitmap(h, image);
            invalidate(h, true);
            old
        }
        STM_GETICON | STM_GETIMAGE => {
            if image_type(style_of(h)) {
                static_slot(h)
            } else {
                0
            }
        }
        WM_LBUTTONDOWN if style_of(h) & SS_NOTIFY != 0 => {
            notify_parent(h, 0);
            0
        }
        WM_LBUTTONDBLCLK if style_of(h) & SS_NOTIFY != 0 => {
            notify_parent(h, 1);
            0
        }
        _ => crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp)),
    }
}
