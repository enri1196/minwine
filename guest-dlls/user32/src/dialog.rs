//! The dialog manager (M9 Task 26, D371, D397): the `#32770` class and
//! DefDlgProc, dialogs from templates (CreateDialog*, DialogBox* and the
//! modal loop), EndDialog, IsDialogMessage's keyboard, the item helpers,
//! the tab and group order, dialog units, and DefWindowProc's keyboard-cue
//! UI state. The orders are run r3's (`dlg-*`).
//!
//! A dialog's own state (font, base units, default id, saved focus, end
//! and result, the owner it disabled) is a heap block whose address is the
//! six private bytes at offset 24 of DLGWINDOWEXTRA, as Windows keeps its
//! dialog data there.

use crate::old::imports::{self as k, HeapBlock};
use crate::old::proc::Guard;
use crate::old::ptr::{GuestPtr, HeapUnits};
use crate::old::rect::Rc;
use crate::old::{call_e, ptr};
use controls::dialog::{self as dl, Ctl, Name, Words};
use core::mem::size_of;
use guest_common::field;
use nt_types::abi::{LogFontW, Msg, TextMetricW};
use nt_types::window::{self as op, gdi_text as t};
use nt_types::{Ptr, SPtr, winevent as we};

const WM_NULL: u32 = 0x00;
const WM_ACTIVATE: u32 = 0x06;
const WM_SETFOCUS: u32 = 0x07;
const WM_GETTEXT: u32 = 0x0D;
const WM_ERASEBKGND: u32 = 0x14;
const WM_SHOWWINDOW: u32 = 0x18;
const WM_CLOSE: u32 = 0x10;
const WM_NEXTDLGCTL: u32 = 0x28;
const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const WM_NCDESTROY: u32 = 0x82;
const WM_GETDLGCODE: u32 = 0x87;
const WM_KEYDOWN: u32 = 0x100;
const WM_CHAR: u32 = 0x102;
const WM_SYSCHAR: u32 = 0x106;
const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
const WM_ENTERIDLE: u32 = 0x121;
const WM_CHANGEUISTATE: u32 = 0x127;
const WM_UPDATEUISTATE: u32 = 0x128;
const WM_CTLCOLORDLG: u32 = 0x136;
const WM_COMPAREITEM: u32 = 0x39;
const WM_VKEYTOITEM: u32 = 0x2E;
const WM_CHARTOITEM: u32 = 0x2F;
const WM_QUERYDRAGICON: u32 = 0x37;
const DM_GETDEFID: u32 = 0x400;
const DM_SETDEFID: u32 = 0x401;
const DM_REPOSITION: u32 = 0x402;
const DC_HASDEFID: u64 = 0x534B;
const BM_GETCHECK: u32 = 0xF0;
const BM_SETCHECK: u32 = 0xF1;
const BM_SETSTYLE: u32 = 0xF4;
const BM_CLICK: u32 = 0xF5;
const BN_CLICKED: u64 = 0;

const DWLP_MSGRESULT: i32 = nt_types::window::dwlp::MSGRESULT;
const DWLP_DLGPROC: i32 = nt_types::window::dwlp::DLGPROC;
/// The private bytes after DWLP_USER (DLGWINDOWEXTRA is 30).
const PRIVATE: u64 = nt_types::window::dwlp::PRIVATE as u64;
/// The six private bytes hold the info block's address whole: every guest
/// mapping, the process heap's blocks included, lies below
/// `layout::GUEST_END` (2^46, D26), so an address needs at most 48 bits
/// (D683). This fails the build if the guest range ever grows past that.
const _: () = assert!(nt_types::layout::GUEST_END <= 1 << 48);

const DLGC_WANTARROWS: u64 = 0x1;
const DLGC_WANTTAB: u64 = 0x2;
const DLGC_WANTALLKEYS: u64 = 0x4;
const DLGC_WANTMESSAGE: u64 = 0x4;
const DLGC_HASSETSEL: u64 = 0x8;
const DLGC_DEFPUSHBUTTON: u64 = 0x10;
const DLGC_UNDEFPUSHBUTTON: u64 = 0x20;
const DLGC_RADIOBUTTON: u64 = 0x40;
const DLGC_WANTCHARS: u64 = 0x80;
const DLGC_STATIC: u64 = 0x100;
const DLGC_BUTTON: u64 = 0x2000;

const DS_ABSALIGN: u32 = 0x1;
const DS_3DLOOK: u32 = 0x4;
const DS_NOFAILCREATE: u32 = 0x10;
const DS_MODALFRAME: u32 = 0x80;
const DS_NOIDLEMSG: u32 = 0x100;
const DS_SETFOREGROUND: u32 = 0x200;
const DS_CONTROL: u32 = 0x400;
const DS_CENTER: u32 = 0x800;
const DS_CENTERMOUSE: u32 = 0x1000;
const DS_CONTEXTHELP: u32 = 0x2000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const WS_BORDER: u32 = 0x0080_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_DLGFRAME: u32 = 0x0040_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_EX_WINDOWEDGE: u32 = 0x100;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_EX_DLGMODALFRAME: u32 = 0x1;
const WS_EX_NOPARENTNOTIFY: u32 = 0x4;
const WS_EX_CLIENTEDGE: u32 = 0x200;
const WS_EX_CONTEXTHELP: u32 = 0x400;
const WS_EX_CONTROLPARENT: u32 = 0x1_0000;
const BS_PUSHBUTTON: u64 = 0;
const BS_DEFPUSHBUTTON: u64 = 1;
const IDOK: u32 = 1;
const IDCANCEL: u32 = 2;
const RT_DIALOG: u64 = 5;
const INVALID_WINDOW: u32 = 1400;
const WINDOW_NOT_DIALOG: u32 = 1420;
const UIS_SET: u64 = 1;
const UIS_CLEAR: u64 = 2;
const UIS_INITIALIZE: u64 = 3;
const UISF_HIDEFOCUS: u64 = 1;
const UISF_HIDEACCEL: u64 = 2;

const DIALOG: &[u16] = &[35, 51, 50, 55, 55, 48, 0];

/// Register `#32770`: style 0x808 (CS_DBLCLKS | CS_SAVEBITS),
/// DLGWINDOWEXTRA (30) extra bytes, the arrow, no brush (run r3
/// ctl-classinfo-dialog).
pub(crate) fn register(instance: u64) {
    let p = DefDlgProcW as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    crate::old::controls::class(DIALOG, 0x808, p as usize as u64, instance, crate::old::controls::ARROW, 30);
}

// ------------------------------------------------------------ state

const ENDED: u32 = 1;
const ANSI: u32 = 4;
const SHOWN: u32 = 8;
const MODAL: u32 = 16;

#[derive(Clone, Copy, Default)]
struct Info {
    font: u64,
    own_font: u32,
    base: (i32, i32),
    def_id: u32,
    focus: u64,
    result: u64,
    owner: u64,
    flags: u32,
    style: u32,
}

nt_types::abi_struct! {
    // Before: `WORDS` 14: the font at words 0-1, the base units 2-3, the
    // default id 4, the focus 5-6, the result 7-8, the owner 9-10, the flags
    // 11, the style 12, word 13 zero.
    #[layout(size = 56, no_padding)]
    /// The dialog's info block, whose address the six private bytes at
    /// DLGWINDOWEXTRA 24 hold: 56 bytes, the 14 words of before, so its size
    /// stays (D688 rule 3). Packed to 4, as the words were: the focus,
    /// result and owner `u64`s sit at 20, 28 and 36. [`info`] copies it out
    /// into an [`Info`] and [`save`] copies it back whole.
    #[repr(C, packed(4))]
    #[derive(Clone, Copy)]
    pub(crate) struct DialogInfo {
        font: u64 = 0,
        base_x: i32 = 8,
        base_y: i32 = 12,
        def_id: u32 = 16,
        focus: u64 = 20,
        result: u64 = 28,
        owner: u64 = 36,
        flags: u32 = 44,
        style: u32 = 48,
        /// The font the dialog made from its template, which it deletes
        /// (a GDI handle is 32-bit), or 0. `font` may be the program's,
        /// set with WM_SETFONT.
        own_font: u32 = 52,
    }
}

impl From<Info> for DialogInfo {
    fn from(i: Info) -> DialogInfo {
        DialogInfo {
            font: i.font,
            base_x: i.base.0,
            base_y: i.base.1,
            def_id: i.def_id,
            focus: i.focus,
            result: i.result,
            owner: i.owner,
            flags: i.flags,
            style: i.style,
            own_font: i.own_font,
        }
    }
}

impl From<DialogInfo> for Info {
    fn from(b: DialogInfo) -> Info {
        Info {
            font: b.font,
            base: (b.base_x, b.base_y),
            def_id: b.def_id,
            focus: b.focus,
            result: b.result,
            owner: b.owner,
            flags: b.flags,
            style: b.style,
            own_font: b.own_font,
        }
    }
}

/// The info block's address: the six private bytes read whole (48 bits,
/// which every guest address fits: `PRIVATE`'s assert).
fn info_block(h: u64) -> GuestPtr<DialogInfo> {
    GuestPtr::new(call_e(op::LONG, &[h, PRIVATE, 0, 0, 6, 0]).0)
}

/// Is `h` a dialog that this module made?
pub(crate) fn is_dialog(h: u64) -> bool {
    let (block, e) = call_e(op::LONG, &[h, PRIVATE, 0, 0, 6, 0]);
    e == 0 && block != 0
}

fn info(h: u64) -> Option<Info> {
    let b = info_block(h);
    if b.is_null() {
        return None;
    }
    Some(b.read().into())
}

fn save(h: u64, i: &Info) {
    let b = info_block(h);
    if b.is_null() {
        return;
    }
    b.write((*i).into());
}

fn send(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    crate::old::SendMessageW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
}

fn style_of(h: u64) -> u32 {
    crate::old::GetWindowLongW(nt_types::narrow(h), -16)
}

fn dlgcode(h: u64, msg: u64) -> u64 {
    let wp = if msg != 0 { field!(GuestPtr::<Msg>::new(msg), Msg.w_param).read() } else { 0 };
    send(h, WM_GETDLGCODE, nt_types::wide(wp), msg)
}

// ------------------------------------------------------------ the dialog procedure

/// DefDlgProc: the dialog procedure first (DWLP_DLGPROC); a TRUE answers
/// DWLP_MSGRESULT, or the procedure's own value for the messages that
/// return one (Windows documentation of DialogProc); otherwise the dialog
/// manager's default.
#[unsafe(no_mangle)]
pub extern "system" fn DefDlgProcW(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    def_dlg(h, m, wp, lp, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DefDlgProcA(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    def_dlg(h, m, wp, lp, true)
}

fn def_dlg(h: u64, m: u32, wp: u64, lp: u64, ansi: bool) -> u64 {
    crate::old::query::told(h, m, crate::old::query::Control::Dialog);
    let proc = crate::old::GetWindowLongPtrW(h, DWLP_DLGPROC);
    if proc != 0 {
        crate::old::SetWindowLongPtrW(h, DWLP_MSGRESULT, 0);
        let unicode = info(h).is_none_or(|i| i.flags & ANSI == 0);
        let r = crate::old::proc::call_proc(Guard::None, proc, unicode, h, m, wp, lp, ansi);
        if r as u32 != 0 || matches!(m, 0x132..=0x138) && r != 0 {
            return match m {
                0x132..=0x138 | WM_COMPAREITEM | WM_VKEYTOITEM | WM_CHARTOITEM | WM_QUERYDRAGICON | WM_INITDIALOG => r,
                _ => crate::old::GetWindowLongPtrW(h, DWLP_MSGRESULT),
            };
        }
    }
    default_dlg(h, m, wp, lp, ansi)
}

fn default_dlg(h: u64, m: u32, wp: u64, lp: u64, ansi: bool) -> u64 {
    match m {
        // The background in WM_CTLCOLORDLG's brush, asked of the dialog
        // itself (run r3 dlg-modeless-create-trace: ctlcolor:4,D).
        WM_ERASEBKGND => {
            let brush = send(h, WM_CTLCOLORDLG, wp, h);
            let brush = if brush != 0 { brush } else { crate::old::draw::GetSysColorBrush(15) };
            let mut cr = [0i32; 4];
            crate::old::GetClientRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut cr)));
            let _ = call_e(op::GDI_FILL_RECT, &[wp, ptr::addr_of(&mut cr), brush]);
            1
        }
        WM_SHOWWINDOW => {
            if wp == 0 {
                save_focus(h);
            }
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        WM_ACTIVATE => {
            if wp & 0xFFFF == 0 {
                save_focus(h);
            } else if let Some(i) = info(h)
                && i.focus != 0
                && crate::old::state::IsWindow(nt_types::narrow(i.focus)) != 0
                && crate::old::focus::IsChild(nt_types::narrow(h), nt_types::narrow(i.focus)) != 0
            {
                set_focus(h, i.focus);
            }
            0
        }
        // The dialog itself focused: its saved control, or its first tab
        // item; not once it ended (run r3 dlg-modal-trace: the focus stays
        // on the dialog while EndDialog hides it).
        WM_SETFOCUS => {
            if let Some(i) = info(h)
                && i.flags & ENDED == 0
            {
                let to = if i.focus != 0
                    && crate::old::focus::IsChild(nt_types::narrow(h), nt_types::narrow(i.focus)) != 0
                {
                    i.focus
                } else {
                    GetNextDlgTabItem(nt_types::narrow(h), 0, 0)
                };
                if to != 0 {
                    set_focus(h, to);
                }
            }
            0
        }
        // WM_CLOSE asks for IDCANCEL (posted, with the Cancel button);
        // a disabled Cancel button beeps.
        WM_CLOSE => {
            let cancel = crate::old::state::GetDlgItem(nt_types::narrow(h), IDCANCEL as i32);
            if cancel != 0 && crate::old::state::IsWindowEnabled(nt_types::narrow(cancel)) == 0 {
                crate::old::cursor::MessageBeep(0);
            } else {
                crate::old::PostMessageW(
                    nt_types::narrow(h),
                    WM_COMMAND,
                    nt_types::narrow(u64::from(IDCANCEL) | (BN_CLICKED << 16)),
                    nt_types::narrow(cancel),
                );
            }
            0
        }
        WM_NEXTDLGCTL => {
            let to = if lp & 0xFFFF != 0 {
                wp
            } else {
                let focus = crate::old::focus::GetFocus();
                GetNextDlgTabItem(nt_types::narrow(h), nt_types::narrow(focus), u32::from(wp != 0))
            };
            if to != 0 {
                set_focus(h, to);
            }
            0
        }
        DM_GETDEFID => {
            let Some(i) = info(h) else { return 0 };
            if i.def_id != 0 { u64::from(i.def_id) | (DC_HASDEFID << 16) } else { 0 }
        }
        DM_SETDEFID => {
            let Some(mut i) = info(h) else { return 0 };
            let old = i.def_id;
            i.def_id = wp as u32;
            save(h, &i);
            if old != 0 && old != wp as u32 {
                let b = crate::old::state::GetDlgItem(nt_types::narrow(h), old as i32);
                if b != 0 && send(b, WM_GETDLGCODE, 0, 0) & DLGC_DEFPUSHBUTTON != 0 {
                    send(b, BM_SETSTYLE, BS_PUSHBUTTON, 1);
                }
            }
            let b = crate::old::state::GetDlgItem(nt_types::narrow(h), wp as i32);
            if b != 0 && send(b, WM_GETDLGCODE, 0, 0) & DLGC_UNDEFPUSHBUTTON != 0 {
                send(b, BM_SETSTYLE, BS_DEFPUSHBUTTON, 1);
            }
            1
        }
        DM_REPOSITION => {
            keep_on_screen(h);
            0
        }
        WM_GETFONT => info(h).map_or(0, |i| i.font),
        WM_SETFONT => {
            if let Some(mut i) = info(h) {
                i.font = wp;
                save(h, &i);
            }
            0
        }
        WM_NCDESTROY => {
            if let Some(i) = info(h) {
                if i.own_font != 0 {
                    let _ = call_e(op::GDI_DELETE, &[i.own_font.into()]);
                }
                drop(HeapBlock::from_raw(info_block(h).addr()));
                let _ = call_e(op::LONG, &[h, PRIVATE, 1, 0, 6, 0]);
            }
            crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
        }
        _ => {
            if ansi {
                crate::old::DefWindowProcA(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
            } else {
                crate::old::DefWindowProcW(nt_types::narrow(h), m, nt_types::narrow(wp), nt_types::narrow(lp))
            }
        }
    }
}

fn save_focus(h: u64) {
    let f = crate::old::focus::GetFocus();
    if f != 0
        && crate::old::focus::IsChild(nt_types::narrow(h), nt_types::narrow(f)) != 0
        && let Some(mut i) = info(h)
    {
        i.focus = f;
        save(h, &i);
    }
}

// ------------------------------------------------------------ focus

fn is_push(code: u64) -> bool {
    code & (DLGC_DEFPUSHBUTTON | DLGC_UNDEFPUSHBUTTON) != 0
}

/// The dialog manager moves the focus to `to`: an edit's text selected
/// first, then the focus, then the default push button follows it (run r3
/// dlg-modal-trace: DM_GETDEFID unless the focus moves between two push
/// buttons).
fn set_focus(dlg: u64, to: u64) {
    let old = crate::old::focus::GetFocus();
    let code = send(to, WM_GETDLGCODE, 0, 0);
    if code & DLGC_HASSETSEL != 0 {
        send(to, crate::old::edit::EM_SETSEL, 0, u64::MAX);
    }
    crate::old::focus::SetFocus(nt_types::narrow(to));
    if old == to {
        return;
    }
    let old_code = if old != 0 && crate::old::focus::IsChild(nt_types::narrow(dlg), nt_types::narrow(old)) != 0 {
        send(old, WM_GETDLGCODE, 0, 0)
    } else {
        0
    };
    if is_push(code) && is_push(old_code) {
        send(old, BM_SETSTYLE, BS_PUSHBUTTON, 1);
        send(to, BM_SETSTYLE, BS_DEFPUSHBUTTON, 1);
        return;
    }
    let def = send(dlg, DM_GETDEFID, 0, 0);
    let def_btn = if def >> 16 == DC_HASDEFID {
        crate::old::state::GetDlgItem(nt_types::narrow(dlg), (def & 0xFFFF) as i32)
    } else {
        0
    };
    if is_push(code) {
        if def_btn != 0 && def_btn != to {
            send(def_btn, BM_SETSTYLE, BS_PUSHBUTTON, 1);
        }
        send(to, BM_SETSTYLE, BS_DEFPUSHBUTTON, 1);
    } else {
        if is_push(old_code) && old != def_btn {
            send(old, BM_SETSTYLE, BS_PUSHBUTTON, 1);
        }
        if def_btn != 0 && send(def_btn, WM_GETDLGCODE, 0, 0) & DLGC_UNDEFPUSHBUTTON != 0 {
            send(def_btn, BM_SETSTYLE, BS_DEFPUSHBUTTON, 1);
        }
    }
}

/// The dialog's controls in z-order (at most 256).
fn controls(dlg: u64, out: &mut [(u64, Ctl); 256]) -> usize {
    let mut n = 0;
    let mut c = crate::old::focus::GetWindow(nt_types::narrow(dlg), 5);
    while c != 0 && n < out.len() {
        let st = style_of(c);
        out[n] = (c, Ctl { style: st, usable: st & WS_VISIBLE != 0 && st & WS_DISABLED == 0 });
        n += 1;
        c = crate::old::focus::GetWindow(nt_types::narrow(c), 2);
    }
    n
}

/// The dialog's own control that is `h` or has it inside, as a combo box has
/// its edit control; 0 for a window elsewhere.
fn control_with(dlg: u64, mut h: u64) -> u64 {
    while h != 0 {
        let parent = crate::old::state::GetParent(nt_types::narrow(h));
        if parent == dlg {
            return h;
        }
        h = parent;
    }
    0
}

/// GetNextDlgTabItem (run r3 dlg-nexttab-*). From a window inside a control the
/// search starts at the control (D1236).
#[unsafe(no_mangle)]
pub extern "system" fn GetNextDlgTabItem(dlg: SPtr, ctl: SPtr, prev: u32) -> u64 {
    let dlg = nt_types::wide_s(dlg);
    let ctl = nt_types::wide_s(ctl);
    let mut all = [(0u64, Ctl::default()); 256];
    let n = controls(dlg, &mut all);
    let mut list = [Ctl::default(); 256];
    for (i, (_, c)) in all[..n].iter().enumerate() {
        list[i] = *c;
    }
    let own = control_with(dlg, ctl);
    let from = all[..n].iter().position(|(h, _)| *h == own && own != 0);
    dl::next_tab(&list[..n], from, prev != 0).map_or(ctl, |i| all[i].0)
}

/// GetNextDlgGroupItem (run r3 dlg-nextgroup-*).
#[unsafe(no_mangle)]
pub extern "system" fn GetNextDlgGroupItem(dlg: SPtr, ctl: SPtr, prev: u32) -> u64 {
    let dlg = nt_types::wide_s(dlg);
    let ctl = nt_types::wide_s(ctl);
    let mut all = [(0u64, Ctl::default()); 256];
    let n = controls(dlg, &mut all);
    let mut list = [Ctl::default(); 256];
    for (i, (_, c)) in all[..n].iter().enumerate() {
        list[i] = *c;
    }
    let Some(from) = all[..n].iter().position(|(h, _)| *h == ctl) else {
        return GetNextDlgTabItem(nt_types::narrow(dlg), 0, prev);
    };
    all[dl::next_group(&list[..n], from, prev != 0)].0
}

/// Tabbing into a radio group lands on its checked button (run r3
/// dlg-focus-step-3 R2).
fn checked_in_group(dlg: u64, radio: u64) -> u64 {
    let mut all = [(0u64, Ctl::default()); 256];
    let n = controls(dlg, &mut all);
    let mut list = [Ctl::default(); 256];
    for (i, (_, c)) in all[..n].iter().enumerate() {
        list[i] = *c;
    }
    let Some(at) = all[..n].iter().position(|(h, _)| *h == radio) else { return radio };
    let (s, e) = dl::group_of(&list[..n], at);
    for (h, c) in &all[s..e] {
        if c.usable && send(*h, WM_GETDLGCODE, 0, 0) & DLGC_RADIOBUTTON != 0 && send(*h, BM_GETCHECK, 0, 0) != 0 {
            return *h;
        }
    }
    radio
}

// ------------------------------------------------------------ IsDialogMessage

fn dispatch(msg: u64) -> u32 {
    crate::old::TranslateMessage(nt_types::narrow(msg));
    crate::old::DispatchMessageW(nt_types::narrow(msg));
    1
}

/// Show the keyboard cues the keyboard now uses: WM_CHANGEUISTATE clearing
/// UISF_HIDEFOCUS when it is set (run r3 dlg-isdialogmessage-tab-trace-0;
/// none later).
fn show_focus_cues(dlg: u64) {
    let state = call_e(op::UI_STATE, &[dlg, 0, 0]).0;
    if state & UISF_HIDEFOCUS != 0 {
        send(dlg, WM_CHANGEUISTATE, UIS_CLEAR | (UISF_HIDEFOCUS << 16), 0);
    }
}

/// The default button's command (Enter), or the focused push button's.
fn press_default(dlg: u64, focus: u64) {
    let code = if focus != 0 { send(focus, WM_GETDLGCODE, 0, 0) } else { 0 };
    let (id, btn) = if is_push(code) {
        (crate::old::focus::GetDlgCtrlID(nt_types::narrow(focus)) as u32, focus)
    } else {
        let def = send(dlg, DM_GETDEFID, 0, 0);
        if def >> 16 != DC_HASDEFID {
            return;
        }
        let id = (def & 0xFFFF) as u32;
        (id, crate::old::state::GetDlgItem(nt_types::narrow(dlg), id as i32))
    };
    if btn != 0 && crate::old::state::IsWindowEnabled(nt_types::narrow(btn)) == 0 {
        crate::old::cursor::MessageBeep(0);
        return;
    }
    send(dlg, WM_COMMAND, u64::from(id) | (BN_CLICKED << 16), btn);
}

/// A control's mnemonic `ch`: a button is clicked (a check box or radio
/// button focused first), a static or group box gives the focus to the
/// next control.
fn mnemonic(dlg: u64, ch: u16) -> bool {
    let up = |c: u16| if (b'a' as u16..=b'z' as u16).contains(&c) { c - 32 } else { c };
    let mut all = [(0u64, Ctl::default()); 256];
    let n = controls(dlg, &mut all);
    for &(h, c) in &all[..n] {
        if !c.usable {
            continue;
        }
        let code = send(h, WM_GETDLGCODE, 0, 0);
        if code & (DLGC_BUTTON | DLGC_STATIC) == 0 {
            continue;
        }
        let len = crate::old::state::default_gettextlength(h, false);
        let Some(mut b) = HeapUnits::zeroed(2 * len + 2) else { continue };
        let got = crate::old::state::default_gettext(h, len + 1, b.addr().addr(), false) as usize;
        b.set_len(got.min(b.cap()));
        let text = b.as_slice();
        let hit = text.windows(2).any(|w| w[0] == b'&' as u16 && w[1] != b'&' as u16 && up(w[1]) == up(ch));
        if !hit {
            continue;
        }
        if code & DLGC_STATIC != 0 || style_of(h) & 0xF == 7 {
            let next = GetNextDlgTabItem(nt_types::narrow(dlg), nt_types::narrow(h), 0);
            if next != 0 {
                set_focus(dlg, next);
            }
        } else if is_push(code) {
            send(h, BM_CLICK, 0, 0);
        } else {
            set_focus(dlg, h);
            send(h, BM_CLICK, 0, 0);
        }
        return true;
    }
    false
}

/// IsDialogMessage: a message for the dialog or one of its controls is
/// the dialog's (TRUE): Tab and the arrows move the focus, Enter and
/// Escape command, mnemonics choose, unless the control asks for the key
/// (WM_GETDLGCODE); the rest is dispatched (run r3 dlg-isdialogmessage-*).
#[unsafe(no_mangle)]
pub extern "system" fn IsDialogMessageW(dlg: SPtr, msg: Ptr) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let msg = nt_types::wide(msg);
    if msg == 0 || dlg == 0 || crate::old::state::IsWindow(nt_types::narrow(dlg)) == 0 {
        return 0;
    }
    let p = GuestPtr::<Msg>::new(msg);
    let hwnd = field!(p, Msg.hwnd).read();
    if hwnd != nt_types::narrow(dlg) && crate::old::focus::IsChild(nt_types::narrow(dlg), hwnd) == 0 {
        return 0;
    }
    let m = field!(p, Msg.message).read();
    let wp = field!(p, Msg.w_param).read();
    match m {
        WM_KEYDOWN => {
            let code = dlgcode(nt_types::wide_s(hwnd), msg);
            let focus = crate::old::focus::GetFocus();
            match wp {
                0x09 => {
                    if code & (DLGC_WANTTAB | DLGC_WANTALLKEYS) != 0 {
                        return dispatch(msg);
                    }
                    show_focus_cues(dlg);
                    // Shift+Tab goes back (M9 Task 27, r3 cc-dlg-shift-tab).
                    let back = u32::from(crate::old::keyboard::GetKeyState(0x10) < 0);
                    let mut next = GetNextDlgTabItem(nt_types::narrow(dlg), nt_types::narrow(focus), back);
                    if next != 0 && send(next, WM_GETDLGCODE, 0, 0) & DLGC_RADIOBUTTON != 0 {
                        next = checked_in_group(dlg, next);
                    }
                    if next != 0 {
                        set_focus(dlg, next);
                    }
                    1
                }
                0x25..=0x28 => {
                    if code & (DLGC_WANTARROWS | DLGC_WANTALLKEYS) != 0 {
                        return dispatch(msg);
                    }
                    show_focus_cues(dlg);
                    let next = GetNextDlgGroupItem(
                        nt_types::narrow(dlg),
                        nt_types::narrow(focus),
                        u32::from(wp == 0x25 || wp == 0x26),
                    );
                    if next != 0 && next != focus {
                        set_focus(dlg, next);
                        if send(next, WM_GETDLGCODE, 0, 0) & DLGC_RADIOBUTTON != 0 {
                            send(next, BM_CLICK, 0, 0);
                        }
                    }
                    1
                }
                0x0D | 0x2B => {
                    if code & (DLGC_WANTALLKEYS | DLGC_WANTMESSAGE) != 0 && !is_push(code) {
                        return dispatch(msg);
                    }
                    press_default(dlg, focus);
                    1
                }
                0x1B => {
                    if code & DLGC_WANTALLKEYS != 0 {
                        return dispatch(msg);
                    }
                    // IDCANCEL with the Cancel button (run r3
                    // dlg-isdialogmessage-escape-trace: cmd:2,0,Cancel).
                    let cancel = crate::old::state::GetDlgItem(nt_types::narrow(dlg), IDCANCEL as i32);
                    if cancel != 0 && crate::old::state::IsWindowEnabled(nt_types::narrow(cancel)) == 0 {
                        crate::old::cursor::MessageBeep(0);
                    } else {
                        send(dlg, WM_COMMAND, u64::from(IDCANCEL) | (BN_CLICKED << 16), cancel);
                    }
                    1
                }
                _ => dispatch(msg),
            }
        }
        WM_CHAR => {
            let code = dlgcode(nt_types::wide_s(hwnd), msg);
            if code & (DLGC_WANTCHARS | DLGC_WANTALLKEYS | DLGC_WANTMESSAGE) != 0 {
                return dispatch(msg);
            }
            if wp == 9 || mnemonic(dlg, wp as u16) {
                return 1;
            }
            dispatch(msg)
        }
        WM_SYSCHAR => {
            if mnemonic(dlg, wp as u16) {
                return 1;
            }
            dispatch(msg)
        }
        _ => dispatch(msg),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn IsDialogMessageA(dlg: SPtr, msg: Ptr) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let msg = nt_types::wide(msg);
    if msg == 0 {
        return 0;
    }
    let p = GuestPtr::<Msg>::new(msg);
    let m = field!(p, Msg.message).read();
    if matches!(m, WM_CHAR | WM_SYSCHAR) {
        let mut copy = p.read();
        let wp = field!(p, Msg.w_param).read();
        copy.w_param = nt_types::narrow(crate::old::proc::char_a_to_w(nt_types::wide(wp)));
        return IsDialogMessageW(nt_types::narrow(dlg), nt_types::narrow(ptr::addr_of(&mut copy)));
    }
    IsDialogMessageW(nt_types::narrow(dlg), nt_types::narrow(msg))
}

// ------------------------------------------------------------ creation

/// A template in guest memory, read by unit.
struct Tpl(u64);

impl Words for Tpl {
    fn word(&self, at: usize) -> u16 {
        GuestPtr::<u8>::new(self.0).add(at).cast::<u16>().read()
    }
}

/// A name field as a CreateWindow argument: a string's address, or an
/// ordinal (MAKEINTRESOURCE for a class atom; `0xFFFF, n` for a title in
/// `ord`).
fn name_arg(tpl: u64, n: Name, ord: &mut [u16; 2]) -> u64 {
    match n {
        Name::None => 0,
        Name::Text { at, .. } => tpl + at as u64,
        Name::Ordinal(v) => {
            *ord = [0xFFFF, v];
            ptr::addr_of(ord)
        }
    }
}

/// A font's dialog base units: the 52 letters' average width and the
/// height (Windows' GdiGetCharDimensions for dialogs).
fn base_units(font: u64) -> (i32, i32) {
    let hdc = crate::old::GetDC(0);
    if hdc == 0 {
        return (8, 16);
    }
    let old = if font != 0 { crate::old::controls::select(hdc, font) } else { 0 };
    let mut tm = TextMetricW::default();
    let tp = GuestPtr::of(&mut tm);
    let (ok, _) = call_e(op::GDI_TEXT, &[t::METRICS, hdc, tp.addr(), 0]);
    let height = if ok != 0 { field!(tp, TextMetricW.height).read() } else { 16 };
    let letters: [u16; 52] = core::array::from_fn(|i| if i < 26 { 65 + i as u16 } else { 97 + (i - 26) as u16 });
    let mut size = [0i32; 2];
    let (ok2, _) =
        call_e(op::GDI_TEXT, &[t::EXTENT, hdc, letters.as_ptr() as u64, 52, u64::MAX, 0, 0, ptr::addr_of(&mut size)]);
    if old != 0 {
        crate::old::controls::select(hdc, old);
    }
    crate::old::ReleaseDC(0, nt_types::narrow(hdc));
    let bx = if ok2 != 0 && size[0] > 0 { dl::base_x(size[0]) } else { 8 };
    (bx.max(1), height.max(1))
}

/// GetDialogBaseUnits: the system font's (run r3 dlg-base-units 0x100008).
#[unsafe(no_mangle)]
pub extern "system" fn GetDialogBaseUnits() -> u32 {
    let (x, y) = base_units(0);
    (x as u32 & 0xFFFF) | ((y as u32) << 16)
}

/// MapDialogRect: a dialog's units to pixels (run r3 dlg-mapdialogrect-*);
/// a window that is no dialog is ERROR_WINDOW_NOT_DIALOG.
#[unsafe(no_mangle)]
pub extern "system" fn MapDialogRect(dlg: SPtr, rect: Ptr) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let rect = nt_types::wide(rect);
    let Some(i) = info(dlg) else {
        ptr::set_last_error(WINDOW_NOT_DIALOG);
        return 0;
    };
    if rect == 0 {
        return 0;
    }
    let r = Rc::read(rect);
    Rc {
        l: dl::to_pixels(r.l, i.base.0, true),
        t: dl::to_pixels(r.t, i.base.1, false),
        r: dl::to_pixels(r.r, i.base.0, true),
        b: dl::to_pixels(r.b, i.base.1, false),
    }
    .write(rect);
    1
}

/// The dialog font of a template: its point size at the screen's 96 dots
/// per inch, weight, italic, charset and face (run r3 dlg-font-*: -11,
/// 400, MS Shell Dlg).
fn create_font(tpl: u64, f: &dl::Font) -> u64 {
    let dpi = crate::old::geometry::GetDpiForSystem().max(96) as i32;
    let mut lf = LogFontW {
        height: -dl::mul_div(i32::from(f.points), dpi, 72),
        weight: i32::from(f.weight),
        italic: u8::from(f.italic),
        char_set: f.charset,
        ..LogFontW::default()
    };
    if let Name::Text { at, len } = f.face {
        // The template's face, a unit stream (D688 rule 12's parse).
        let face = GuestPtr::<u8>::new(tpl).add(at).cast::<u16>();
        for (i, c) in lf.face_name[..len.min(31)].iter_mut().enumerate() {
            *c = face.add(i).read();
        }
    }
    call_e(op::GDI_TEXT, &[t::CREATE_FONT, GuestPtr::of(&mut lf).addr()]).0
}

fn keep_on_screen(h: u64) {
    let mut wr = [0i32; 4];
    crate::old::geometry::GetWindowRect(nt_types::narrow(h), nt_types::narrow(ptr::addr_of(&mut wr)));
    let mut work = [0i32; 4];
    crate::old::geometry::SystemParametersInfoW(0x30, 0, nt_types::narrow(ptr::addr_of(&mut work)), 0);
    let (w, hh) = (wr[2] - wr[0], wr[3] - wr[1]);
    let x = wr[0].min(work[2] - w).max(work[0]);
    let y = wr[1].min(work[3] - hh).max(work[1]);
    if (x, y) != (wr[0], wr[1]) {
        crate::old::geometry::set_window_pos(h, 0, x, y, 0, 0, 0x15, 0);
    }
}

/// Create a dialog from template `tpl` (CreateDialogIndirectParam's work,
/// and DialogBox's with `modal`): the window hidden with WS_CLIPSIBLINGS,
/// DS_3DLOOK and WS_EX_CONTROLPARENT (run r3 dlg-style 0x84c800c4,
/// dlg-exstyle 0x10101), WM_SETFONT, the items, WM_INITDIALOG and its
/// focus, the keyboard cues, then shown if the template says WS_VISIBLE.
pub(crate) fn create(inst: u64, tpl: u64, owner: u64, proc: u64, param: u64, ansi: bool, modal: bool) -> u64 {
    let w = Tpl(tpl);
    let hd = dl::header(&w);
    let mut style = hd.style | DS_3DLOOK;
    if style & WS_CHILD == 0 {
        style |= WS_CLIPSIBLINGS;
    }
    let mut ex = hd.ex_style | WS_EX_CONTROLPARENT;
    if style & DS_MODALFRAME != 0 {
        ex |= WS_EX_DLGMODALFRAME;
    }
    // A dialog frame or sizing border brings WS_EX_WINDOWEDGE (run r3
    // dlg-exstyle 0x10101, box-exstyle-*).
    if style & WS_CHILD == 0 && (style & (WS_DLGFRAME | WS_THICKFRAME) != 0 || ex & WS_EX_DLGMODALFRAME != 0) {
        ex |= WS_EX_WINDOWEDGE;
    }
    if style & DS_CONTEXTHELP != 0 {
        ex |= WS_EX_CONTEXTHELP;
    }
    if style & DS_CONTROL != 0 {
        style &= !(WS_CAPTION | WS_SYSMENU);
    }
    let font = hd.font.map_or(0, |f| create_font(tpl, &f));
    let base = base_units(font);
    // The client from the template's units, the frame around it.
    let cw = dl::to_pixels(i32::from(hd.cx), base.0, true);
    let ch = dl::to_pixels(i32::from(hd.cy), base.1, false);
    let mut menu_ord = [0u16; 2];
    let menu = match hd.menu {
        Name::None => 0,
        n => crate::old::menu::LoadMenuW(nt_types::narrow(inst), nt_types::narrow(name_arg(tpl, n, &mut menu_ord))),
    };
    let mut r = Rc { l: 0, t: 0, r: cw, b: ch };
    let mut rb = r.abi();
    crate::old::geometry::AdjustWindowRectEx(
        nt_types::narrow(ptr::addr_of(&mut rb)),
        style & !WS_VISIBLE,
        u32::from(menu != 0),
        ex,
    );
    r = Rc::from(rb);
    let (ww, wh) = (r.r - r.l, r.b - r.t);
    let mut x = dl::to_pixels(i32::from(hd.x), base.0, true);
    let mut y = dl::to_pixels(i32::from(hd.y), base.1, false);
    if style & (DS_CENTER | DS_CENTERMOUSE) != 0 {
        let mut work = [0i32; 4];
        crate::old::geometry::SystemParametersInfoW(0x30, 0, nt_types::narrow(ptr::addr_of(&mut work)), 0);
        let mut area = Rc { l: work[0], t: work[1], r: work[2], b: work[3] };
        if owner != 0 && style & DS_CENTERMOUSE == 0 {
            let mut o = [0i32; 4];
            crate::old::geometry::GetWindowRect(nt_types::narrow(owner), nt_types::narrow(ptr::addr_of(&mut o)));
            area = Rc { l: o[0], t: o[1], r: o[2], b: o[3] };
        }
        x = area.l + (area.r - area.l - ww) / 2;
        y = area.t + (area.b - area.t - wh) / 2;
    } else if style & WS_CHILD == 0 {
        x += r.l;
        y += r.t;
        if style & DS_ABSALIGN == 0 && owner != 0 {
            let mut pt = [0i32; 2];
            crate::old::geometry::ClientToScreen(nt_types::narrow(owner), nt_types::narrow(ptr::addr_of(&mut pt)));
            x += pt[0];
            y += pt[1];
        }
    }
    let mut class_ord = [0u16; 2];
    let class = match hd.class {
        Name::None => DIALOG.as_ptr() as u64,
        Name::Ordinal(v) => u64::from(v),
        n => name_arg(tpl, n, &mut class_ord),
    };
    let mut title_ord = [0u16; 2];
    let title = name_arg(tpl, hd.title, &mut title_ord);
    let h = crate::old::CreateWindowExW(
        ex,
        nt_types::narrow(class),
        nt_types::narrow(title),
        style & !WS_VISIBLE,
        x,
        y,
        ww,
        wh,
        nt_types::narrow(owner),
        nt_types::narrow(menu),
        nt_types::narrow(inst),
        nt_types::narrow(param),
    );
    if h == 0 {
        if font != 0 {
            let _ = call_e(op::GDI_DELETE, &[font]);
        }
        return 0;
    }
    if style & WS_CHILD == 0 && style & (DS_CENTER | DS_CENTERMOUSE) == 0 {
        keep_on_screen(h);
    }
    // The dialog's until WM_NCDESTROY.
    let block = HeapBlock::new_zeroed(size_of::<DialogInfo>() as u64).map_or(0, HeapBlock::into_raw);
    // Six bytes: 48 bits hold the address (`PRIVATE`'s assert).
    let _ = call_e(op::LONG, &[h, PRIVATE, 1, block, 6, 0]);
    let mut i = Info { font, own_font: font as u32, base, def_id: IDOK, style, ..Info::default() };
    if ansi {
        i.flags |= ANSI;
    }
    // A modal dialog disables its owner before it starts (run r3
    // dlg-owner-enabled 0 in WM_INITDIALOG).
    if modal {
        i.flags |= MODAL;
        if owner != 0 && crate::old::state::IsWindowEnabled(nt_types::narrow(owner)) != 0 {
            i.owner = owner;
        }
    }
    save(h, &i);
    crate::old::SetWindowLongPtrW(h, DWLP_DLGPROC, proc);
    if i.owner != 0 {
        crate::old::state::EnableWindow(nt_types::narrow(i.owner), 0);
    }
    if font != 0 {
        send(h, WM_SETFONT, font, 0);
    }
    if !create_items(h, inst, tpl, &hd, base, font) && style & DS_NOFAILCREATE == 0 {
        crate::old::DestroyWindow(nt_types::narrow(h));
        return 0;
    }
    let first = GetNextDlgTabItem(nt_types::narrow(h), 0, 0);
    let r = send(h, WM_INITDIALOG, first, param);
    if crate::old::state::IsWindow(nt_types::narrow(h)) == 0 {
        return 0;
    }
    if r != 0 && first != 0 && info(h).is_some_and(|i| i.flags & ENDED == 0) {
        set_focus(h, first);
    }
    send(h, WM_CHANGEUISTATE, UIS_INITIALIZE, 0);
    if style & WS_VISIBLE != 0 && info(h).is_some_and(|i| i.flags & ENDED == 0) {
        show(h);
        if let Some(mut i) = info(h) {
            i.flags |= SHOWN;
            save(h, &i);
        }
        if style & DS_SETFOREGROUND != 0 {
            crate::old::focus::SetForegroundWindow(nt_types::narrow(h));
        }
    }
    h
}

/// The template's items, in order: each a child with WS_EX_NOPARENTNOTIFY
/// (run r3 dlg-item-* exstyle 0x4); an edit's or list box's WS_BORDER
/// becomes WS_EX_CLIENTEDGE (DS_3DLOOK, `dlg-item-Ed` 0x204); the
/// creation data as its parameter; the dialog's font.
fn create_items(dlg: u64, inst: u64, tpl: u64, hd: &dl::Header, base: (i32, i32), font: u64) -> bool {
    let w = Tpl(tpl);
    let mut at = hd.items;
    for _ in 0..hd.count {
        let it = dl::item(&w, hd.ex, at);
        at = it.next;
        let mut class_buf = [0u16; 16];
        let mut class_ord = [0u16; 2];
        let (class, known) = match it.class {
            Name::Ordinal(o) => match dl::class_name(o) {
                Some(n) => {
                    for (i, c) in n.encode_utf16().enumerate() {
                        class_buf[i] = c;
                    }
                    (ptr::addr_of(&mut class_buf), n)
                }
                None => (u64::from(o), ""),
            },
            n => (name_arg(tpl, n, &mut class_ord), ""),
        };
        let mut style = it.style | WS_CHILD;
        let mut ex = it.ex_style | WS_EX_NOPARENTNOTIFY;
        if matches!(known, "Edit" | "ListBox") && style & WS_BORDER != 0 {
            style &= !WS_BORDER;
            ex |= WS_EX_CLIENTEDGE;
        }
        let mut title_ord = [0u16; 2];
        let title = name_arg(tpl, it.title, &mut title_ord);
        let x1 = dl::to_pixels(i32::from(it.x), base.0, true);
        let y1 = dl::to_pixels(i32::from(it.y), base.1, false);
        let x2 = dl::to_pixels(i32::from(it.x) + i32::from(it.cx), base.0, true);
        let y2 = dl::to_pixels(i32::from(it.y) + i32::from(it.cy), base.1, false);
        let data = if it.data_len > 0 { tpl + (it.data_at - 2) as u64 } else { 0 };
        let c = crate::old::CreateWindowExW(
            ex,
            nt_types::narrow(class),
            nt_types::narrow(title),
            style,
            x1,
            y1,
            x2 - x1,
            y2 - y1,
            nt_types::narrow(dlg),
            nt_types::narrow(u64::from(it.id)),
            nt_types::narrow(inst),
            nt_types::narrow(data),
        );
        if c == 0 {
            return false;
        }
        if font != 0 {
            send(c, WM_SETFONT, font, 0);
        }
    }
    true
}

/// Show the dialog: already active (its focus set), without activating
/// or moving it in z-order (run r3 dlg-modeless-create-trace: posing
/// 0x57).
fn show(h: u64) {
    let cmd = if crate::old::focus::GetActiveWindow() == h { 4 } else { 1 };
    crate::old::ShowWindow(nt_types::narrow(h), cmd);
}

fn resource(inst: u64, name: u64, ansi: bool) -> Option<u64> {
    let wide = if ansi && name > 0xFFFF { crate::old::proc::a_to_w(name) } else { None };
    let n = wide.as_ref().map_or(name, |b| b.addr());
    let res = k::FindResourceW(inst, n, RT_DIALOG);
    if res == 0 {
        return None;
    }
    let p = k::LockResource(k::LoadResource(inst, res));
    (p != 0).then_some(p)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateDialogIndirectParamW(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> u64 {
    let inst = nt_types::wide(inst);
    let tpl = nt_types::wide(tpl);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    if tpl == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    create(inst, tpl, owner, proc, param, false, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateDialogIndirectParamA(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> u64 {
    let inst = nt_types::wide(inst);
    let tpl = nt_types::wide(tpl);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    if tpl == 0 {
        ptr::set_last_error(87);
        return 0;
    }
    create(inst, tpl, owner, proc, param, true, false)
}

/// The one bit of their flags that the AorW functions look at, by phnt. That
/// it picks the A form is inferred: phnt names the bit's value only, and the
/// functions' name says what there is to pick.
const DIALOG_ANSI: u32 = 2;

/// `HWND CreateDialogIndirectParamAorW(HINSTANCE, LPCDLGTEMPLATE, HWND,
/// DLGPROC, LPARAM, ULONG Flags)` (phnt; D1314): the A form with
/// [`DIALOG_ANSI`], else the W one.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDialogIndirectParamAorW(
    inst: Ptr,
    tpl: Ptr,
    owner: SPtr,
    proc: Ptr,
    param: SPtr,
    flags: u32,
) -> u64 {
    if flags & DIALOG_ANSI != 0 {
        CreateDialogIndirectParamA(inst, tpl, owner, proc, param)
    } else {
        CreateDialogIndirectParamW(inst, tpl, owner, proc, param)
    }
}

/// `INT_PTR DialogBoxIndirectParamAorW(...)`: as
/// [`CreateDialogIndirectParamAorW`].
#[unsafe(no_mangle)]
pub extern "system" fn DialogBoxIndirectParamAorW(
    inst: Ptr,
    tpl: Ptr,
    owner: SPtr,
    proc: Ptr,
    param: SPtr,
    flags: u32,
) -> i64 {
    if flags & DIALOG_ANSI != 0 {
        DialogBoxIndirectParamA(inst, tpl, owner, proc, param)
    } else {
        DialogBoxIndirectParamW(inst, tpl, owner, proc, param)
    }
}

/// CreateDialogParam: a missing RT_DIALOG keeps FindResource's error (run
/// r3 dlg-modeless-missing-resource 0 1812).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDialogParamW(inst: Ptr, name: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> u64 {
    let inst = nt_types::wide(inst);
    let name = nt_types::wide(name);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    resource(inst, name, false).map_or(0, |t| create(inst, t, owner, proc, param, false, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateDialogParamA(inst: Ptr, name: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> u64 {
    let inst = nt_types::wide(inst);
    let name = nt_types::wide(name);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    resource(inst, name, true).map_or(0, |t| create(inst, t, owner, proc, param, true, false))
}

// ------------------------------------------------------------ the modal loop

/// DialogBox's loop: the dialog shown when the queue first runs dry (not
/// before: run r3 dlg-modal-visible 0 while messages keep coming), the
/// owner told WM_ENTERIDLE then (not under DS_NOIDLEMSG), each message
/// through IsDialogMessage, until EndDialog; the dialog destroyed, its
/// result answered with last error 0 (run r3 dlg-modal-result 44 0).
pub(crate) fn modal(inst: u64, tpl: u64, owner: u64, proc: u64, param: u64, ansi: bool) -> i64 {
    if owner != 0 && crate::old::state::IsWindow(nt_types::narrow(owner)) == 0 {
        // An invalid owner answers 0, not -1 (Windows documentation; run
        // r3 dlg-modal-garbage-owner 0 1400).
        ptr::set_last_error(INVALID_WINDOW);
        return 0;
    }
    let owner = if owner != 0 && style_of(owner) & WS_CHILD != 0 {
        crate::old::focus::GetAncestor(nt_types::narrow(owner), 2)
    } else {
        owner
    };
    let h = create(inst, tpl, owner, proc, param, ansi, true);
    if h == 0 {
        return -1;
    }
    let mut msg = Msg::default();
    let msg = GuestPtr::of(&mut msg);
    let mut quit: Option<u64> = None;
    while let Some(i) = info(h) {
        if i.flags & ENDED != 0 {
            break;
        }
        if crate::old::PeekMessageW(nt_types::narrow(msg.addr()), 0, 0, 0, 0) == 0 {
            if i.flags & SHOWN == 0 {
                let mut i = i;
                i.flags |= SHOWN;
                save(h, &i);
                show(h);
                crate::old::winevents::raise(we::event::DIALOG_START, h, we::objid::WINDOW);
                crate::old::UpdateWindow(nt_types::narrow(h));
                continue;
            }
            if i.style & DS_NOIDLEMSG == 0 && i.owner != 0 {
                send(i.owner, WM_ENTERIDLE, 0, h);
            }
        }
        if crate::old::GetMessageW(nt_types::narrow(msg.addr()), 0, 0, 0) <= 0 {
            quit = Some(nt_types::wide(field!(msg, Msg.w_param).read()));
            break;
        }
        // WH_SYSMSGFILTER and WH_MSGFILTER with MSGF_DIALOGBOX (a message
        // box's loop too, Learn's MessageProc; M9 Task 46, D442).
        if crate::old::hooks::msg_filter(msg.addr(), crate::old::hooks::MSGF_DIALOGBOX) {
            continue;
        }
        if IsDialogMessageW(nt_types::narrow(h), nt_types::narrow(msg.addr())) == 0 {
            crate::old::TranslateMessage(nt_types::narrow(msg.addr()));
            crate::old::DispatchMessageW(nt_types::narrow(msg.addr()));
        }
    }
    let result = info(h).map_or(0, |i| i.result);
    if let Some(i) = info(h)
        && i.owner != 0
        && i.flags & ENDED == 0
    {
        crate::old::state::EnableWindow(nt_types::narrow(i.owner), 1);
    }
    // One that ended before it was shown never started.
    if info(h).is_some_and(|i| i.flags & SHOWN != 0) {
        crate::old::winevents::raise(we::event::DIALOG_END, h, we::objid::WINDOW);
    }
    crate::old::DestroyWindow(nt_types::narrow(h));
    if let Some(code) = quit {
        // WM_QUIT ends the dialog and goes back to the caller's loop.
        crate::old::PostQuitMessage(code as i32);
    }
    ptr::set_last_error(0);
    result as i64
}

#[unsafe(no_mangle)]
pub extern "system" fn DialogBoxIndirectParamW(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> i64 {
    let inst = nt_types::wide(inst);
    let tpl = nt_types::wide(tpl);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    modal(inst, tpl, owner, proc, param, false)
}

#[unsafe(no_mangle)]
pub extern "system" fn DialogBoxIndirectParamA(inst: Ptr, tpl: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> i64 {
    let inst = nt_types::wide(inst);
    let tpl = nt_types::wide(tpl);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    modal(inst, tpl, owner, proc, param, true)
}

/// DialogBoxParam: a missing RT_DIALOG is -1 with FindResource's error (run
/// r3 dlg-modal-missing-resource -1 1812).
#[unsafe(no_mangle)]
pub extern "system" fn DialogBoxParamW(inst: Ptr, name: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> i64 {
    let inst = nt_types::wide(inst);
    let name = nt_types::wide(name);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    resource(inst, name, false).map_or(-1, |t| modal(inst, t, owner, proc, param, false))
}

#[unsafe(no_mangle)]
pub extern "system" fn DialogBoxParamA(inst: Ptr, name: Ptr, owner: SPtr, proc: Ptr, param: SPtr) -> i64 {
    let inst = nt_types::wide(inst);
    let name = nt_types::wide(name);
    let owner = nt_types::wide_s(owner);
    let proc = nt_types::wide(proc);
    let param = nt_types::wide_s(param);
    resource(inst, name, true).map_or(-1, |t| modal(inst, t, owner, proc, param, true))
}

/// EndDialog: the result kept (a second call replaces it: run r3
/// dlg-modal-result 44), the owner enabled, the focus given to the dialog
/// if it is inside it, the dialog hidden (SetWindowPos 0x97) and its loop
/// woken with WM_NULL (run r3 dlg-modal-trace, -escape-trace); the first
/// call ends with last error 0. A bad window is
/// ERROR_INVALID_WINDOW_HANDLE, a window that is no dialog
/// ERROR_WINDOW_NOT_DIALOG.
#[unsafe(no_mangle)]
pub extern "system" fn EndDialog(h: SPtr, result: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    let result = nt_types::wide_s(result) as i64;
    if crate::old::state::IsWindow(nt_types::narrow(h)) == 0 {
        ptr::set_last_error(INVALID_WINDOW);
        return 0;
    }
    let Some(mut i) = info(h) else {
        ptr::set_last_error(WINDOW_NOT_DIALOG);
        return 0;
    };
    let first = i.flags & ENDED == 0;
    i.flags |= ENDED;
    i.result = result as u64;
    save(h, &i);
    if first {
        if i.owner != 0 {
            crate::old::state::EnableWindow(nt_types::narrow(i.owner), 1);
        }
        let f = crate::old::focus::GetFocus();
        if f == h || (f != 0 && crate::old::focus::IsChild(nt_types::narrow(h), nt_types::narrow(f)) != 0) {
            crate::old::focus::SetFocus(nt_types::narrow(h));
        }
    }
    crate::old::geometry::set_window_pos(h, 0, 0, 0, 0, 0, 0x97, 0);
    crate::old::PostMessageW(nt_types::narrow(h), WM_NULL, 0, 0);
    if first {
        ptr::set_last_error(0);
    }
    1
}

// ------------------------------------------------------------ item helpers

fn item(dlg: u64, id: i32) -> u64 {
    crate::old::state::GetDlgItem(nt_types::narrow(dlg), id)
}

/// GetDlgItemText: the item's text (WM_GETTEXT), last error 0; a missing
/// item is 0 with ERROR_CONTROL_ID_NOT_FOUND (run r3 dlg-getitemtext-*).
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItemTextW(dlg: SPtr, id: i32, buf: Ptr, max: i32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let buf = nt_types::wide(buf);
    let c = item(dlg, id);
    if c == 0 {
        if buf != 0 && max > 0 {
            ptr::write_u16(buf, 0);
        }
        return 0;
    }
    let n = crate::old::state::GetWindowTextW(nt_types::narrow(c), nt_types::narrow(buf), max);
    ptr::set_last_error(0);
    n as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItemTextA(dlg: SPtr, id: i32, buf: Ptr, max: i32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let buf = nt_types::wide(buf);
    let c = item(dlg, id);
    if c == 0 {
        if buf != 0 && max > 0 {
            ptr::write_u8(buf, 0);
        }
        return 0;
    }
    let n = crate::old::state::GetWindowTextA(nt_types::narrow(c), nt_types::narrow(buf), max);
    ptr::set_last_error(0);
    n as u32
}

/// SetDlgItemText: WM_SETTEXT (run r3 dlg-setitemtext-trace), last error
/// 0.
#[unsafe(no_mangle)]
pub extern "system" fn SetDlgItemTextW(dlg: SPtr, id: i32, text: Ptr) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let text = nt_types::wide(text);
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    crate::old::state::SetWindowTextW(nt_types::narrow(c), nt_types::narrow(text));
    ptr::set_last_error(0);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn SetDlgItemTextA(dlg: SPtr, id: i32, text: Ptr) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let text = nt_types::wide(text);
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    crate::old::state::SetWindowTextA(nt_types::narrow(c), nt_types::narrow(text));
    ptr::set_last_error(0);
    1
}

/// GetDlgItemInt (run r3 dlg-getitemint-*): the item's number, and in
/// `ok` whether its whole text was one in range.
#[unsafe(no_mangle)]
pub extern "system" fn GetDlgItemInt(dlg: SPtr, id: i32, ok: Ptr, signed: u32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let ok = nt_types::wide(ok);
    if ok != 0 {
        ptr::write_u32(ok, 0);
    }
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    let mut b = [0u16; 64];
    let n = send(c, WM_GETTEXT, 64, ptr::addr_of(&mut b)) as usize;
    let (v, good) = dl::item_int(&b[..n.min(64)], signed != 0);
    if ok != 0 {
        ptr::write_u32(ok, u32::from(good));
    }
    ptr::set_last_error(0);
    v
}

/// SetDlgItemInt: the number in decimal (run r3 dlg-setitemint-*text).
#[unsafe(no_mangle)]
pub extern "system" fn SetDlgItemInt(dlg: SPtr, id: i32, value: u32, signed: u32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let mut b = [0u16; 16];
    let neg = signed != 0 && (value as i32) < 0;
    let mut v = if neg { (value as i32).unsigned_abs() } else { value };
    let mut digits = [0u16; 12];
    let mut n = 0;
    loop {
        digits[n] = b'0' as u16 + (v % 10) as u16;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    let mut k = 0;
    if neg {
        b[0] = b'-' as u16;
        k = 1;
    }
    for i in (0..n).rev() {
        b[k] = digits[i];
        k += 1;
    }
    SetDlgItemTextW(nt_types::narrow(dlg), id, nt_types::narrow(ptr::addr_of(&mut b)))
}

#[unsafe(no_mangle)]
pub extern "system" fn CheckDlgButton(dlg: SPtr, id: i32, check: u32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    send(c, BM_SETCHECK, u64::from(check), 0);
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn IsDlgButtonChecked(dlg: SPtr, id: i32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    send(c, BM_GETCHECK, 0, 0) as u32
}

/// CheckRadioButton: `check` checked, the others of `first..=last`
/// unchecked.
#[unsafe(no_mangle)]
pub extern "system" fn CheckRadioButton(dlg: SPtr, first: i32, last: i32, check: i32) -> u32 {
    let dlg = nt_types::wide_s(dlg);
    for id in first.min(last)..=first.max(last) {
        let c = crate::old::state::GetDlgItem(nt_types::narrow(dlg), id);
        if c != 0 {
            send(c, BM_SETCHECK, u64::from(id == check), 0);
        }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn SendDlgItemMessageW(dlg: SPtr, id: i32, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let dlg = nt_types::wide_s(dlg);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    crate::old::SendMessageW(nt_types::narrow(c), m, nt_types::narrow(wp), nt_types::narrow(lp))
}

#[unsafe(no_mangle)]
pub extern "system" fn SendDlgItemMessageA(dlg: SPtr, id: i32, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let dlg = nt_types::wide_s(dlg);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    let c = item(dlg, id);
    if c == 0 {
        return 0;
    }
    crate::old::SendMessageA(nt_types::narrow(c), m, nt_types::narrow(wp), nt_types::narrow(lp))
}

// ------------------------------------------------------------ keyboard cues

/// DefWindowProc's WM_CHANGEUISTATE: a child passes it to its parent; a
/// top-level window applies it and tells itself WM_UPDATEUISTATE when its
/// state changes; UIS_INITIALIZE hides both cues while no key was used
/// (run r3: chguistate:0x3 then upduistate:0x30001).
pub(crate) fn change_ui_state(h: u64, wp: u64) -> u64 {
    let parent = crate::old::state::GetParent(nt_types::narrow(h));
    if style_of(h) & WS_CHILD != 0 && parent != 0 {
        send(parent, WM_CHANGEUISTATE, wp, 0);
        return 0;
    }
    let old = call_e(op::UI_STATE, &[h, 0, 0]).0;
    let (action, flags) = (wp & 0xFFFF, (wp >> 16) & 7);
    let (new, update) = match action {
        UIS_SET => (old | flags, wp),
        UIS_CLEAR => (old & !flags, wp),
        UIS_INITIALIZE => {
            let f = UISF_HIDEFOCUS | UISF_HIDEACCEL;
            (old | f, UIS_SET | (f << 16))
        }
        _ => return 0,
    };
    if new != old {
        send(h, WM_UPDATEUISTATE, update, 0);
    }
    0
}

/// DefWindowProc's WM_UPDATEUISTATE: the state applied, and passed to the
/// children.
pub(crate) fn update_ui_state(h: u64, wp: u64) -> u64 {
    let old = call_e(op::UI_STATE, &[h, 0, 0]).0;
    let flags = (wp >> 16) & 7;
    let new = match wp & 0xFFFF {
        UIS_SET => old | flags,
        UIS_CLEAR => old & !flags,
        _ => old,
    };
    let _ = call_e(op::UI_STATE, &[h, 1, new]);
    let mut c = crate::old::focus::GetWindow(nt_types::narrow(h), 5);
    let mut n = 0;
    while c != 0 && n < 1024 {
        send(c, WM_UPDATEUISTATE, wp, 0);
        c = crate::old::focus::GetWindow(nt_types::narrow(c), 2);
        n += 1;
    }
    0
}

/// WM_QUERYUISTATE: the state.
pub(crate) fn query_ui_state(h: u64) -> u64 {
    call_e(op::UI_STATE, &[h, 0, 0]).0
}
