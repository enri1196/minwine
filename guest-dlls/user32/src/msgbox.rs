//! MessageBox (M9 Task 26, D371, D397): a modal `#32770` dialog from a
//! template user32 builds, as Windows does (run r3 `box-*`): style
//! 0x94c801c5 and extended style 0x10101 once created; its buttons first
//! (MB_OK's one button is id 2 and answers IDOK), then the icon (static id
//! 20) and the text (static id 0xFFFF, SS_NOPREFIX | SS_EDITCONTROL); laid
//! out at WM_INITDIALOG in the message font; WM_CLOSE and Escape answer
//! the Cancel button's id where there is one.

use crate::old::imports::HeapBlock;
use crate::old::ptr::GuestPtr;
use crate::old::{call_e, ptr};
use core::mem::size_of;
use guest_common::field;
use nt_types::abi::{HelpInfo, MsgBoxParamsW, NonClientMetricsW, TextMetricW};
use nt_types::window::{self as op, gdi_text as t};
use nt_types::{Ptr, SPtr};

const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
const WM_TIMER: u32 = 0x113;
/// The timer of a box that closes by itself, and what it answers then
/// (phnt: `MB_TIMEDOUT`).
const TIMEOUT_TIMER: Ptr = 0x7FFF;
const MB_TIMEDOUT: SPtr = 32000;
const NEVER: u32 = u32::MAX;
const WM_NEXTDLGCTL: u32 = 0x28;
const WM_GETFONT: u32 = 0x31;
const WM_HELP: u32 = 0x53;
const DM_SETDEFID: u32 = 0x401;
const STM_SETICON: u32 = 0x170;
const DWLP_USER: i32 = nt_types::window::dwlp::USER;

const MB_TYPEMASK: u32 = 0xF;
const MB_ICONMASK: u32 = 0xF0;
const MB_DEFMASK: u32 = 0xF00;
const MB_USERICON: u32 = 0x80;
const MB_SYSTEMMODAL: u32 = 0x1000;
const MB_HELP: u32 = 0x4000;
const MB_SETFOREGROUND: u32 = 0x1_0000;
const MB_TOPMOST: u32 = 0x4_0000;
const WS_EX_TOPMOST: u32 = 0x8;
/// WS_POPUP | WS_VISIBLE | WS_CAPTION | WS_SYSMENU | DS_ABSALIGN |
/// DS_SETFONT | DS_MODALFRAME | DS_NOIDLEMSG; CreateDialog adds
/// WS_CLIPSIBLINGS and DS_3DLOOK (run r3 box-style-* 0x94c801c5).
const BOX_STYLE: u32 = 0x90C8_01C1;
const DS_SETFOREGROUND: u32 = 0x200;
const BUTTON_STYLE: u32 = 0x5001_0000;
const WS_GROUP: u32 = 0x2_0000;
const BS_DEFPUSHBUTTON: u32 = 1;
const ICON_STYLE: u32 = 0x5002_0003;
const TEXT_STYLE: u32 = 0x5002_2080;
const ICON_ID: u16 = 20;
const TEXT_ID: u16 = 0xFFFF;
const IDCANCEL: u16 = 2;

/// The buttons of an MB_* type: label and id.
fn buttons(kind: u32) -> &'static [(&'static str, u16)] {
    match kind {
        1 => &[("OK", 1), ("Cancel", 2)],
        2 => &[("&Abort", 3), ("&Retry", 4), ("&Ignore", 5)],
        3 => &[("&Yes", 6), ("&No", 7), ("Cancel", 2)],
        4 => &[("&Yes", 6), ("&No", 7)],
        5 => &[("&Retry", 4), ("Cancel", 2)],
        6 => &[("Cancel", 2), ("&Try Again", 10), ("&Continue", 11)],
        // MB_OK: one button, id 2 (run r3 box-child-ok-command).
        _ => &[("OK", 2)],
    }
}

nt_types::abi_struct! {
    // Before: `read`'s literals, the type at 0 and the owner, icon, help id
    // and callback at 8, 16, 24 and 32; the hole at 4 is the local's own, as
    // before (the struct is only read through a GuestPtr); since D1314 the
    // timeout is there.
    #[layout(size = 40)]
    /// What the box procedure knows: the type, the owner, the icon, the help
    /// id and callback. `message_box`'s local, whose address is the dialog's
    /// init parameter (WM_INITDIALOG's lParam, then DWLP_USER); the box
    /// procedure copies it out through [`read`].
    #[derive(Clone, Copy, Default)]
    #[repr(C)]
    pub(crate) struct MsgBoxInit {
        kind: u32 = 0,
        /// Milliseconds until the box closes by itself; u32::MAX: never
        /// (D1314).
        timeout: u32 = 4,
        owner: u64 = 8,
        icon: u64 = 16,
        help_id: u64 = 24,
        callback: u64 = 32,
    }
}

/// A template being written, by unit.
pub(crate) struct Writer {
    b: HeapBlock,
    n: usize,
    cap: usize,
}

impl Writer {
    /// A template in `b`, which holds `cap` units.
    pub(crate) fn new(b: HeapBlock, cap: usize) -> Writer {
        Writer { b, n: 0, cap }
    }
    pub(crate) fn addr(&self) -> u64 {
        self.b.addr()
    }
    pub(crate) fn w(&mut self, v: u16) {
        if self.n < self.cap {
            GuestPtr::<u16>::new(self.b.addr()).add(self.n).write(v);
            self.n += 1;
        }
    }
    pub(crate) fn dw(&mut self, v: u32) {
        self.w(v as u16);
        self.w((v >> 16) as u16);
    }
    pub(crate) fn s(&mut self, t: &str) {
        for c in t.encode_utf16() {
            self.w(c);
        }
        self.w(0);
    }
    fn ws(&mut self, p: u64) {
        if p != 0 {
            let mut i = 0;
            loop {
                let c = GuestPtr::<u16>::new(p).add(i).read();
                if c == 0 {
                    break;
                }
                self.w(c);
                i += 1;
            }
        }
        self.w(0);
    }
    pub(crate) fn align(&mut self) {
        if self.n % 2 == 1 {
            self.w(0);
        }
    }
    fn item(&mut self, style: u32, id: u16, class: u16) {
        self.align();
        self.dw(style);
        self.dw(0);
        for _ in 0..4 {
            self.w(0);
        }
        self.w(id);
        self.w(0xFFFF);
        self.w(class);
    }
}

/// NONCLIENTMETRICSW's lfMessageFont: its height in points at the system
/// DPI and its face; Segoe UI 9 if unanswered.
fn message_font() -> (u16, [u16; 33]) {
    let mut ncm = NonClientMetricsW { cb_size: size_of::<NonClientMetricsW>() as u32, ..NonClientMetricsW::default() };
    let np = GuestPtr::of(&mut ncm);
    let mut face = [0u16; 33];
    if crate::old::geometry::SystemParametersInfoW(
        0x29,
        size_of::<NonClientMetricsW>() as u32,
        nt_types::narrow(np.addr()),
        0,
    ) != 0
    {
        let font = field!(np, NonClientMetricsW.message_font).read();
        let height = font.height;
        face[..32].copy_from_slice(&font.face_name);
        let dpi = crate::old::geometry::GetDpiForSystem().max(1) as i32;
        if face[0] != 0 && height != 0 {
            let points = controls::dialog::mul_div(height.abs(), 72, dpi);
            return (points.clamp(1, 72) as u16, face);
        }
    }
    for (i, c) in "Segoe UI".encode_utf16().enumerate() {
        face[i] = c;
    }
    (9, face)
}

fn icon_of(kind: u32, inst: u64, user: u64) -> u64 {
    let id = match kind & MB_ICONMASK {
        0x10 => 32513,
        0x20 => 32514,
        0x30 => 32515,
        0x40 => 32516,
        MB_USERICON => {
            return if user != 0 {
                crate::old::cursor::LoadIconW(nt_types::narrow(inst), nt_types::narrow(user))
            } else {
                0
            };
        }
        _ => return 0,
    };
    crate::old::cursor::LoadIconW(0, id)
}

/// The message box: its template, then DialogBoxIndirectParam; the button's
/// id, with last error 0 (run r3 box-result-* 0).
#[allow(clippy::too_many_arguments)]
fn message_box(
    owner: u64,
    text: u64,
    caption: u64,
    kind: u32,
    inst: u64,
    user_icon: u64,
    help: u64,
    callback: u64,
    timeout: u32,
) -> i32 {
    let list = buttons(kind & MB_TYPEMASK);
    let with_help = kind & MB_HELP != 0;
    let icon = icon_of(kind, inst, user_icon);
    let text_len = if text != 0 { ptr::wcslen(text) } else { 0 };
    let cap_len = if caption != 0 { ptr::wcslen(caption) } else { 5 };
    let cap = 256 + text_len + cap_len;
    let Some(b) = crate::old::proc::buf(2 * cap as u64) else {
        ptr::set_last_error(8);
        return 0;
    };
    let mut wr = Writer { b, n: 0, cap };
    let mut style = BOX_STYLE;
    if kind & MB_SETFOREGROUND != 0 {
        style |= DS_SETFOREGROUND;
    }
    wr.dw(style);
    wr.dw(if kind & (MB_TOPMOST | MB_SYSTEMMODAL) != 0 { WS_EX_TOPMOST } else { 0 });
    let count = list.len() + usize::from(with_help) + usize::from(icon != 0) + 1;
    wr.w(count as u16);
    for _ in 0..4 {
        wr.w(0);
    }
    wr.w(0);
    wr.w(0);
    if caption != 0 {
        wr.ws(caption);
    } else {
        wr.s("Error");
    }
    // The message font: NONCLIENTMETRICS' lfMessageFont, in points.
    let (points, face) = message_font();
    wr.w(points);
    wr.ws(ptr::addr_of(&mut face.clone()));
    let default = (((kind & MB_DEFMASK) >> 8) as usize).min(list.len() + usize::from(with_help) - 1);
    let mut all: [(&str, u16); 5] = [("", 0); 5];
    for (i, b) in list.iter().enumerate() {
        all[i] = *b;
    }
    let n = list.len() + usize::from(with_help);
    if with_help {
        all[list.len()] = ("Help", 9);
    }
    for (i, (label, id)) in all[..n].iter().enumerate() {
        let mut s = BUTTON_STYLE;
        if i == 0 {
            s |= WS_GROUP;
        }
        if i == default {
            s |= BS_DEFPUSHBUTTON;
        }
        wr.item(s, *id, 0x80);
        wr.s(label);
        wr.w(0);
    }
    if icon != 0 {
        wr.item(ICON_STYLE, ICON_ID, 0x82);
        wr.w(0);
        wr.w(0);
    }
    wr.item(TEXT_STYLE, TEXT_ID, 0x82);
    wr.ws(text);
    wr.w(0);
    let mut info = MsgBoxInit { kind, timeout, owner, icon, help_id: help, callback };
    let p = box_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let r = crate::old::dialog::modal(inst, wr.b.addr(), owner, p as usize as u64, ptr::addr_of(&mut info), false);
    ptr::set_last_error(0);
    r as i32
}

/// Lay the box out: the text measured in the dialog font (word-wrapped at
/// three fifths of the work area), the icon left of it, the buttons
/// centred below; the box centred on its owner or the work area.
fn layout(h: u64, b: &MsgBoxInit) {
    let font = crate::old::SendMessageW(nt_types::narrow(h), WM_GETFONT, 0, 0);
    let text = crate::old::state::GetDlgItem(nt_types::narrow(h), i32::from(TEXT_ID));
    let mut work = [0i32; 4];
    crate::old::geometry::SystemParametersInfoW(0x30, 0, nt_types::narrow(ptr::addr_of(&mut work)), 0);
    let max_w = ((work[2] - work[0]) * 3 / 5).max(200);
    let hdc = crate::old::GetDC(nt_types::narrow(h));
    let old = if font != 0 && hdc != 0 { crate::old::controls::select(hdc, font) } else { 0 };
    let mut r = [0i32, 0, max_w, 0];
    let len = crate::old::state::default_gettextlength(text, false);
    let tb = crate::old::proc::buf(2 * len + 2);
    if let Some(tb) = &tb {
        crate::old::state::default_gettext(text, len + 1, tb.addr(), false);
        // DT_CALCRECT | DT_WORDBREAK | DT_EXPANDTABS | DT_NOPREFIX |
        // DT_EDITCONTROL.
        crate::old::draw::DrawTextW(
            nt_types::narrow(hdc),
            nt_types::narrow(tb.addr()),
            -1,
            nt_types::narrow(ptr::addr_of(&mut r)),
            0x400 | 0x10 | 0x40 | 0x800 | 0x2000,
        );
    }
    let mut tm = TextMetricW::default();
    let tp = GuestPtr::of(&mut tm);
    let (ok, _) = call_e(op::GDI_TEXT, &[t::METRICS, hdc, tp.addr(), 0]);
    let line = if ok != 0 { field!(tp, TextMetricW.height).read() } else { 16 };
    // The widest button label.
    let list = buttons(b.kind & MB_TYPEMASK);
    let mut bw = 75;
    for (label, _) in list {
        let u: [u16; 16] = core::array::from_fn(|i| label.encode_utf16().nth(i).unwrap_or(0));
        let n = label.encode_utf16().count();
        let mut size = [0i32; 2];
        call_e(op::GDI_TEXT, &[t::EXTENT, hdc, u.as_ptr() as u64, n as u64, u64::MAX, 0, 0, ptr::addr_of(&mut size)]);
        bw = bw.max(size[0] + 24);
    }
    if old != 0 {
        crate::old::controls::select(hdc, old);
    }
    if hdc != 0 {
        crate::old::ReleaseDC(nt_types::narrow(h), nt_types::narrow(hdc));
    }
    let margin = 12;
    let icon = if b.icon != 0 { 32 } else { 0 };
    let (tw, th) = (r[2] - r[0], (r[3] - r[1]).max(line));
    let content_h = th.max(icon);
    let text_x = margin + if icon != 0 { icon + margin } else { 0 };
    let text_y = margin + (content_h - th) / 2;
    let n = list.len() + usize::from(b.kind & MB_HELP != 0);
    let bh = line + 10;
    let gap = 6;
    let row_w = n as i32 * bw + (n as i32 - 1) * gap;
    let client_w = (text_x + tw + margin).max(row_w + 2 * margin);
    let row_y = margin + content_h + margin;
    let client_h = row_y + bh + margin;
    let place = |c: u64, x: i32, y: i32, w: i32, hh: i32| {
        if c != 0 {
            crate::old::geometry::set_window_pos(c, 0, x, y, w, hh, 0x14, 0);
        }
    };
    if b.icon != 0 {
        let ic = crate::old::state::GetDlgItem(nt_types::narrow(h), i32::from(ICON_ID));
        crate::old::SendMessageW(nt_types::narrow(ic), STM_SETICON, nt_types::narrow(b.icon), 0);
        place(ic, margin, margin + (content_h - icon) / 2, icon, icon);
    }
    place(text, text_x, text_y, tw, th);
    let mut x = (client_w - row_w) / 2;
    let mut ids = [0u16; 5];
    for (i, (_, id)) in list.iter().enumerate() {
        ids[i] = *id;
    }
    if b.kind & MB_HELP != 0 {
        ids[list.len()] = 9;
    }
    for id in &ids[..n] {
        place(crate::old::state::GetDlgItem(nt_types::narrow(h), i32::from(*id)), x, row_y, bw, bh);
        x += bw + gap;
    }
    // The window around that client, centred.
    let style = crate::old::GetWindowLongW(nt_types::narrow(h), -16);
    let ex = crate::old::GetWindowLongW(nt_types::narrow(h), -20);
    let mut wr = [0i32, 0, client_w, client_h];
    crate::old::geometry::AdjustWindowRectEx(nt_types::narrow(ptr::addr_of(&mut wr)), style, 0, ex);
    let (ww, wh) = (wr[2] - wr[0], wr[3] - wr[1]);
    let mut area = work;
    if b.owner != 0 && crate::old::state::IsWindowVisible(nt_types::narrow(b.owner)) != 0 {
        crate::old::geometry::GetWindowRect(nt_types::narrow(b.owner), nt_types::narrow(ptr::addr_of(&mut area)));
    }
    let x = (area[0] + (area[2] - area[0] - ww) / 2).max(work[0]);
    let y = (area[1] + (area[3] - area[1] - wh) / 2).max(work[1]);
    crate::old::geometry::set_window_pos(h, 0, x, y, ww, wh, 0x14, 0);
}

/// The box's dialog procedure.
pub extern "system" fn box_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    match m {
        WM_INITDIALOG => {
            crate::old::SetWindowLongPtrW(h, DWLP_USER, lp);
            let b = read(lp);
            layout(h, &b);
            // The default button focused; the box's sound.
            let list = buttons(b.kind & MB_TYPEMASK);
            let n = list.len() + usize::from(b.kind & MB_HELP != 0);
            let d = (((b.kind & MB_DEFMASK) >> 8) as usize).min(n - 1);
            let id = if d < list.len() { list[d].1 } else { 9 };
            let btn = crate::old::state::GetDlgItem(nt_types::narrow(h), i32::from(id));
            if btn != 0 {
                crate::old::SendMessageW(nt_types::narrow(h), DM_SETDEFID, nt_types::narrow(u64::from(id)), 0);
                crate::old::SendMessageW(nt_types::narrow(h), WM_NEXTDLGCTL, nt_types::narrow(btn), 1);
            }
            if b.timeout != NEVER {
                crate::old::SetTimer(nt_types::narrow(h), TIMEOUT_TIMER, b.timeout, 0);
            }
            if b.kind & MB_ICONMASK != 0 {
                crate::old::cursor::MessageBeep(b.kind & MB_ICONMASK);
            }
            0
        }
        WM_TIMER if wp == nt_types::wide(TIMEOUT_TIMER) => {
            // A box with an OK button alone answers something else (native run
            // r2, D1419): IDOK, as for every other end of it (inferred).
            let b = read(crate::old::GetWindowLongPtrW(h, DWLP_USER));
            crate::old::dialog::EndDialog(nt_types::narrow(h), if b.kind & MB_TYPEMASK == 0 { 1 } else { MB_TIMEDOUT });
            1
        }
        WM_COMMAND => {
            let b = read(crate::old::GetWindowLongPtrW(h, DWLP_USER));
            let id = (wp & 0xFFFF) as u16;
            if id == 9 && b.kind & MB_HELP != 0 {
                help(h, &b);
                return 1;
            }
            // Only the box's own buttons end it: IDOK does nothing to an
            // MB_OK box, whose button is id 2 (run r3
            // box-alive-after-command-ok-command 1); MB_YESNO has no
            // Cancel, so WM_CLOSE does nothing (box-alive-after-close-
            // yesno-close-then-no 1).
            let list = buttons(b.kind & MB_TYPEMASK);
            if list.iter().any(|(_, i)| *i == id) {
                let result = if b.kind & MB_TYPEMASK == 0 && id == IDCANCEL { 1 } else { i64::from(id) };
                crate::old::dialog::EndDialog(nt_types::narrow(h), nt_types::narrow(result as u64));
            }
            1
        }
        _ => 0,
    }
}

fn read(p: u64) -> MsgBoxInit {
    let p = GuestPtr::<MsgBoxInit>::new(p);
    if p.is_null() {
        return MsgBoxInit::default();
    }
    p.read()
}

/// The Help button: MSGBOXPARAMS' callback, else WM_HELP to the owner,
/// with a HELPINFO for the box.
fn help(h: u64, b: &MsgBoxInit) {
    // HELPINFO_WINDOW (1); the control id and the mouse position zero.
    let mut hi = HelpInfo {
        cb_size: size_of::<HelpInfo>() as u32,
        context_type: 1,
        item_handle: nt_types::narrow(h),
        context_id: nt_types::narrow(b.help_id),
        ..HelpInfo::default()
    };
    let hp = GuestPtr::of(&mut hi);
    if b.callback != 0 {
        ptr::call1(b.callback, hp.addr());
    } else if b.owner != 0 {
        crate::old::SendMessageW(nt_types::narrow(b.owner), WM_HELP, 0, nt_types::narrow(hp.addr()));
    }
}

// ------------------------------------------------------------ exports

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxW(owner: SPtr, text: Ptr, caption: Ptr, kind: u32) -> i32 {
    let owner = nt_types::wide_s(owner);
    let text = nt_types::wide(text);
    let caption = nt_types::wide(caption);
    message_box(owner, text, caption, kind, 0, 0, 0, 0, NEVER)
}

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxExW(owner: SPtr, text: Ptr, caption: Ptr, kind: u32, _lang: u16) -> i32 {
    let owner = nt_types::wide_s(owner);
    let text = nt_types::wide(text);
    let caption = nt_types::wide(caption);
    message_box(owner, text, caption, kind, 0, 0, 0, 0, NEVER)
}

fn wide(p: u64) -> Option<HeapBlock> {
    if p == 0 { None } else { crate::old::proc::a_to_w(p) }
}

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxA(owner: SPtr, text: Ptr, caption: Ptr, kind: u32) -> i32 {
    let owner = nt_types::wide_s(owner);
    let text = nt_types::wide(text);
    let caption = nt_types::wide(caption);
    let (t, c) = (wide(text), wide(caption));
    message_box(owner, t.as_ref().map_or(0, |b| b.addr()), c.as_ref().map_or(0, |b| b.addr()), kind, 0, 0, 0, 0, NEVER)
}

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxExA(owner: SPtr, text: Ptr, caption: Ptr, kind: u32, _lang: u16) -> i32 {
    let owner = nt_types::wide_s(owner);
    let text = nt_types::wide(text);
    let caption = nt_types::wide(caption);
    MessageBoxA(nt_types::narrow(owner), nt_types::narrow(text), nt_types::narrow(caption), kind)
}

/// MessageBoxIndirect: MSGBOXPARAMS (80 bytes): an MB_USERICON from its
/// module, its help id and callback.
fn indirect(p: u64, ansi: bool) -> i32 {
    let p = GuestPtr::<MsgBoxParamsW>::new(p);
    if p.is_null() || field!(p, MsgBoxParamsW.cb_size).read() != size_of::<MsgBoxParamsW>() as u32 {
        ptr::set_last_error(87);
        return 0;
    }
    // The fields used, each read once, in order (dwLanguageId is not).
    let owner = field!(p, MsgBoxParamsW.hwnd_owner).read();
    let inst = field!(p, MsgBoxParamsW.instance).read();
    let (text, caption) = (field!(p, MsgBoxParamsW.text).read(), field!(p, MsgBoxParamsW.caption).read());
    let kind = field!(p, MsgBoxParamsW.style).read();
    let icon = field!(p, MsgBoxParamsW.icon).read();
    let help = field!(p, MsgBoxParamsW.context_help_id).read();
    let callback = field!(p, MsgBoxParamsW.callback).read();
    if ansi {
        let (t, c) = (wide(nt_types::wide(text)), wide(nt_types::wide(caption)));
        let ic = if icon > 0xFFFF { wide(nt_types::wide(icon)) } else { None };
        return message_box(
            nt_types::wide(owner),
            t.as_ref().map_or(0, |b| b.addr()),
            c.as_ref().map_or(0, |b| b.addr()),
            kind,
            nt_types::wide(inst),
            ic.as_ref().map_or(nt_types::wide(icon), |b| b.addr()),
            nt_types::wide(help),
            nt_types::wide(callback),
            NEVER,
        );
    }
    message_box(
        nt_types::wide(owner),
        nt_types::wide(text),
        nt_types::wide(caption),
        kind,
        nt_types::wide(inst),
        nt_types::wide(icon),
        nt_types::wide(help),
        nt_types::wide(callback),
        NEVER,
    )
}

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxIndirectW(p: Ptr) -> i32 {
    let p = nt_types::wide(p);
    indirect(p, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxIndirectA(p: Ptr) -> i32 {
    let p = nt_types::wide(p);
    indirect(p, true)
}

/// `int MessageBoxTimeoutW(HWND, LPCWSTR text, LPCWSTR caption, UINT type, WORD
/// language, DWORD milliseconds)` (phnt, D1314): MessageBoxEx, which answers
/// MB_TIMEDOUT when nobody chose a button in time, and IDOK then for an MB_OK
/// box. INFINITE never ends it (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxTimeoutW(owner: SPtr, text: Ptr, caption: Ptr, kind: u32, _lang: u16, ms: u32) -> i32 {
    message_box(nt_types::wide_s(owner), nt_types::wide(text), nt_types::wide(caption), kind, 0, 0, 0, 0, ms)
}

#[unsafe(no_mangle)]
pub extern "system" fn MessageBoxTimeoutA(owner: SPtr, text: Ptr, caption: Ptr, kind: u32, lang: u16, ms: u32) -> i32 {
    let (t, c) = (wide(nt_types::wide(text)), wide(nt_types::wide(caption)));
    let at = |b: &Option<HeapBlock>| b.as_ref().map_or(0, |b| nt_types::narrow(b.addr()));
    MessageBoxTimeoutW(owner, at(&t), at(&c), kind, lang, ms)
}
