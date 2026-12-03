//! TaskDialogIndirect and TaskDialog, ordinals 345 and 344 (D434).
//!
//! A task dialog is a modal `#32770` dialog from a template comctl32
//! builds, run by user32's dialog manager as MessageBox is (D397), with
//! standard controls where Windows draws its own (DirectUI): the main
//! icon, the main instruction (larger, in blue), the content, the expanded
//! information, radio buttons, the verification check box, the push
//! buttons (custom ones first, then the common ones) and the footer, laid
//! out at WM_INITDIALOG.
//!
//! The callback gets TDN_DIALOG_CONSTRUCTED and TDN_CREATED before the
//! dialog shows, TDN_BUTTON_CLICKED (S_FALSE keeps the dialog open),
//! TDN_RADIO_BUTTON_CLICKED, TDN_VERIFICATION_CLICKED, TDN_TIMER under
//! TDF_CALLBACK_TIMER, TDN_HELP and TDN_DESTROYED. The TDM_* messages for
//! buttons, radio buttons, the check box, element text and icons work.
//!
//! Not built (each says so in a diagnostic, once a process): progress
//! bars, hyperlinks (their text shows without the markup), the expando
//! button (expanded information always shows), page navigation, the
//! footer icon and the elevation shield. Command links are push buttons,
//! one a row, labelled with their first line.

use crate::imports::{self as im, HeapBlock};
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::ptr;

const S_OK: u32 = 0;
const S_FALSE: u64 = 1;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const E_FAIL: u32 = 0x8000_4005;
/// sizeof(TASKDIALOGCONFIG) on x64 (the structure is packed to 1 byte).
const CONFIG_SIZE: u32 = 160;
/// sizeof(TASKDIALOG_BUTTON), packed.
const BUTTON_SIZE: u64 = 12;

// TASKDIALOGCONFIG's fields.
const C_PARENT: u64 = 4;
const C_INSTANCE: u64 = 12;
const C_FLAGS: u64 = 20;
const C_COMMON: u64 = 24;
const C_TITLE: u64 = 28;
const C_MAIN_ICON: u64 = 36;
const C_INSTRUCTION: u64 = 44;
const C_CONTENT: u64 = 52;
const C_BUTTON_COUNT: u64 = 60;
const C_BUTTONS: u64 = 64;
const C_DEFAULT_BUTTON: u64 = 72;
const C_RADIO_COUNT: u64 = 76;
const C_RADIOS: u64 = 80;
const C_DEFAULT_RADIO: u64 = 88;
const C_VERIFICATION: u64 = 92;
const C_EXPANDED: u64 = 100;
const C_FOOTER_ICON: u64 = 124;
const C_FOOTER: u64 = 132;
const C_CALLBACK: u64 = 140;
const C_DATA: u64 = 148;
const C_WIDTH: u64 = 156;

// TDF_* flags.
const TDF_ENABLE_HYPERLINKS: u32 = 0x1;
const TDF_USE_HICON_MAIN: u32 = 0x2;
const TDF_ALLOW_DIALOG_CANCELLATION: u32 = 0x8;
const TDF_USE_COMMAND_LINKS: u32 = 0x10;
const TDF_USE_COMMAND_LINKS_NO_ICON: u32 = 0x20;
const TDF_EXPANDED_BY_DEFAULT: u32 = 0x80;
const TDF_VERIFICATION_FLAG_CHECKED: u32 = 0x100;
const TDF_SHOW_PROGRESS_BAR: u32 = 0x200;
const TDF_SHOW_MARQUEE_PROGRESS_BAR: u32 = 0x400;
const TDF_CALLBACK_TIMER: u32 = 0x800;
const TDF_POSITION_RELATIVE_TO_WINDOW: u32 = 0x1000;
const TDF_NO_DEFAULT_RADIO_BUTTON: u32 = 0x4000;
const TDF_CAN_BE_MINIMIZED: u32 = 0x8000;

// Notifications.
const TDN_CREATED: u64 = 0;
const TDN_BUTTON_CLICKED: u64 = 2;
const TDN_TIMER: u64 = 4;
const TDN_DESTROYED: u64 = 5;
const TDN_RADIO_BUTTON_CLICKED: u64 = 6;
const TDN_DIALOG_CONSTRUCTED: u64 = 7;
const TDN_VERIFICATION_CLICKED: u64 = 8;
const TDN_HELP: u64 = 9;

// Messages.
const WM_DESTROY: u32 = 0x02;
const WM_SETTEXT: u32 = 0x0C;
const WM_GETTEXT: u32 = 0x0D;
const WM_GETTEXTLENGTH: u32 = 0x0E;
const WM_NEXTDLGCTL: u32 = 0x28;
const WM_SETFONT: u32 = 0x30;
const WM_GETFONT: u32 = 0x31;
const WM_HELP: u32 = 0x53;
const WM_INITDIALOG: u32 = 0x110;
const WM_COMMAND: u32 = 0x111;
const WM_TIMER: u32 = 0x113;
const WM_CTLCOLORSTATIC: u32 = 0x138;
const BM_GETCHECK: u32 = 0xF0;
const BM_SETCHECK: u32 = 0xF1;
const STM_SETICON: u32 = 0x170;
const DM_SETDEFID: u32 = 0x401;
const TDM_NAVIGATE_PAGE: u32 = 0x465;
const TDM_CLICK_BUTTON: u32 = 0x466;
const TDM_SET_MARQUEE_PROGRESS_BAR: u32 = 0x467;
const TDM_SET_PROGRESS_BAR_MARQUEE: u32 = 0x46B;
const TDM_SET_ELEMENT_TEXT: u32 = 0x46C;
const TDM_CLICK_RADIO_BUTTON: u32 = 0x46E;
const TDM_ENABLE_BUTTON: u32 = 0x46F;
const TDM_ENABLE_RADIO_BUTTON: u32 = 0x470;
const TDM_CLICK_VERIFICATION: u32 = 0x471;
const TDM_UPDATE_ELEMENT_TEXT: u32 = 0x472;
const TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE: u32 = 0x473;
const TDM_UPDATE_ICON: u32 = 0x474;
const DWLP_MSGRESULT: i32 = 0;
const DWLP_USER: i32 = 16;
const BN_CLICKED: u64 = 0;

// Control ids: ours, out of the way of the caller's button ids, which map
// to them by index.
const ID_ICON: u16 = 0x3E00;
const ID_INSTRUCTION: u16 = 0x3E01;
const ID_CONTENT: u16 = 0x3E02;
const ID_EXPANDED: u16 = 0x3E03;
const ID_FOOTER: u16 = 0x3E04;
const ID_VERIFY: u16 = 0x3E05;
const BUTTON_BASE: u16 = 0x3000;
const RADIO_BASE: u16 = 0x3800;
const MAX_ITEMS: u32 = 0x600;
const IDOK: u32 = 1;
const IDCANCEL: u32 = 2;
const TIMER_ID: u64 = 0x7D01;

// Styles.
const WS_CHILD_VISIBLE: u32 = 0x5000_0000;
const WS_TABSTOP: u32 = 0x1_0000;
const WS_GROUP: u32 = 0x2_0000;
/// WS_POPUP | WS_VISIBLE | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME |
/// DS_SETFONT.
const DIALOG_STYLE: u32 = 0x90C8_00C0;
const WS_MINIMIZEBOX: u32 = 0x2_0000;
const SS_NOPREFIX: u32 = 0x80;
const SS_ICON: u32 = 0x3;
const BS_DEFPUSHBUTTON: u32 = 1;
const BS_AUTOCHECKBOX: u32 = 3;
const BS_AUTORADIOBUTTON: u32 = 9;
const CLASS_BUTTON: u16 = 0x80;
const CLASS_STATIC: u16 = 0x82;

/// The common buttons in their order: flag, id, label.
const COMMON: [(u32, u32, &str); 6] = [
    (0x1, IDOK, "OK"),
    (0x2, 6, "&Yes"),
    (0x4, 7, "&No"),
    (0x10, 4, "&Retry"),
    (0x8, IDCANCEL, "Cancel"),
    (0x20, 8, "&Close"),
];

// The state, words on TaskDialogIndirect's stack the dialog procedure
// reaches through DWLP_USER.
const S_CONFIG: u64 = 0;
const S_FLAGS: u64 = 1;
/// Push buttons: count, and a block of (id, label pointer, label length)
/// as three words each.
const S_BUTTONS: u64 = 2;
const S_BUTTON_LIST: u64 = 3;
const S_RADIOS: u64 = 4;
const S_RADIO_LIST: u64 = 5;
const S_RADIO: u64 = 6;
const S_VERIFY: u64 = 7;
const S_RESULT: u64 = 8;
const S_START: u64 = 9;
const S_FONT: u64 = 10;
const S_CANCEL: u64 = 11;
const S_ICON: u64 = 12;
const S_DEFAULT: u64 = 13;
const S_HAS_VERIFY: u64 = 14;
const S_ENDED: u64 = 15;
const STATE_WORDS: usize = 16;

fn get(st: u64, f: u64) -> u64 {
    ptr::read_u64(st + 8 * f)
}

fn set(st: u64, f: u64, v: u64) {
    ptr::write_u64(st + 8 * f, v)
}

// ------------------------------------------------------------ diagnostics

static NOTED: AtomicU32 = AtomicU32::new(0);

/// One diagnostic a process per feature not built.
fn not_built(bit: u32, what: &[u8]) {
    if NOTED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        crate::log(&[b"comctl32: TaskDialogIndirect: ", what, b" not built yet (D434)"]);
    }
}

// ------------------------------------------------------------ text

/// A string argument: a pointer, or a resource id of `inst`'s string
/// table; as (pointer, length) with no terminating NUL needed.
fn text(inst: u64, p: u64) -> (u64, usize) {
    if p == 0 {
        return (0, 0);
    }
    if p > 0xFFFF {
        return (p, ptr::wcslen(p));
    }
    if inst == 0 {
        return (0, 0);
    }
    let mut s = 0u64;
    let n = im::LoadStringW(inst, p as u32, ptr::addr_of(&mut s), 0);
    if n <= 0 || s == 0 { (0, 0) } else { (s, n as usize) }
}

/// A template being written, by unit.
struct Writer {
    b: u64,
    n: usize,
    cap: usize,
}

impl Writer {
    fn w(&mut self, v: u16) {
        if self.n < self.cap {
            ptr::write_u16(self.b + 2 * self.n as u64, v);
            self.n += 1;
        }
    }
    fn dw(&mut self, v: u32) {
        self.w(v as u16);
        self.w((v >> 16) as u16);
    }
    /// `len` units of `p`, then NUL; hyperlink markup (`<a ...>`, `</a>`)
    /// left out when `strip`.
    fn text(&mut self, (p, len): (u64, usize), strip: bool) {
        let at = |i: usize| if i < len { ptr::read_u16(p + 2 * i as u64) } else { 0 };
        let lower = |c: u16| c | 0x20;
        let mut i = 0;
        while i < len {
            let c = at(i);
            if strip && c == u16::from(b'<') {
                let open = lower(at(i + 1)) == u16::from(b'a') && matches!(at(i + 2), 0x20 | 0x3E);
                let close = at(i + 1) == u16::from(b'/') && lower(at(i + 2)) == u16::from(b'a') && at(i + 3) == 0x3E;
                if open || close {
                    while i < len && at(i) != 0x3E {
                        i += 1;
                    }
                    i += 1;
                    continue;
                }
            }
            self.w(c);
            i += 1;
        }
        self.w(0);
    }
    fn align(&mut self) {
        if self.n % 2 == 1 {
            self.w(0);
        }
    }
    /// A DLGITEMTEMPLATE of `class`; its text follows.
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

/// NONCLIENTMETRICSW's lfMessageFont (at 408 of 504 bytes) in points at
/// the system DPI, and its face; Segoe UI 9 if unanswered.
fn message_font() -> (u16, [u16; 33]) {
    let mut ncm = [0u8; 504];
    ncm[..4].copy_from_slice(&504u32.to_le_bytes());
    let mut face = [0u16; 33];
    if im::SystemParametersInfoW(0x29, 504, ptr::addr_of(&mut ncm), 0) != 0 {
        let height = i32::from_le_bytes(ncm[408..412].try_into().expect("4"));
        for (i, c) in face[..32].iter_mut().enumerate() {
            *c = u16::from_le_bytes([ncm[436 + 2 * i], ncm[437 + 2 * i]]);
        }
        let dpi = im::GetDpiForSystem().max(1) as i32;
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

// ------------------------------------------------------------ the call

/// The main icon: a handle under TDF_USE_HICON_MAIN; TD_*_ICON as the
/// system icons; a resource of hInstance; else a system icon.
fn main_icon(cfg: u64, flags: u32) -> u64 {
    icon_of(ptr::read_u64(cfg + C_INSTANCE), ptr::read_u64(cfg + C_MAIN_ICON), flags & TDF_USE_HICON_MAIN != 0)
}

/// An icon member or TDM_UPDATE_ICON's value: a handle, a TD_*_ICON, a
/// resource of `inst`, or a system icon.
fn icon_of(inst: u64, v: u64, handle: bool) -> u64 {
    if v == 0 {
        return 0;
    }
    if handle {
        return v;
    }
    let system = match v {
        0xFFFF => Some(32515), // TD_WARNING_ICON: IDI_WARNING
        0xFFFE => Some(32513), // TD_ERROR_ICON: IDI_ERROR
        0xFFFD => Some(32516), // TD_INFORMATION_ICON: IDI_INFORMATION
        0xFFFC => {
            not_built(0x20, b"the shield icon (TD_SHIELD_ICON; the warning icon shows)");
            Some(32515)
        }
        _ => None,
    };
    if let Some(id) = system {
        return im::LoadIconW(0, id);
    }
    im::LoadIconW(inst, v)
}

/// `HRESULT TaskDialogIndirect(const TASKDIALOGCONFIG *pTaskConfig, int
/// *pnButton, int *pnRadioButton, BOOL *pfVerificationFlagChecked)`: the
/// button, radio button and check box state the dialog ended with. A NULL
/// configuration, a size other than TASKDIALOGCONFIG's, or buttons named
/// with no array is E_INVALIDARG.
pub extern "system" fn TaskDialogIndirect(cfg: u64, button_out: u64, radio_out: u64, verify_out: u64) -> u32 {
    if cfg == 0 || ptr::read_u32(cfg) != CONFIG_SIZE {
        return E_INVALIDARG;
    }
    let flags = ptr::read_u32(cfg + C_FLAGS);
    let inst = ptr::read_u64(cfg + C_INSTANCE);
    let (nb, nr) = (ptr::read_u32(cfg + C_BUTTON_COUNT), ptr::read_u32(cfg + C_RADIO_COUNT));
    let (buttons, radios) = (ptr::read_u64(cfg + C_BUTTONS), ptr::read_u64(cfg + C_RADIOS));
    if (nb != 0 && buttons == 0) || (nr != 0 && radios == 0) || nb > MAX_ITEMS || nr > MAX_ITEMS {
        return E_INVALIDARG;
    }
    if flags & (TDF_SHOW_PROGRESS_BAR | TDF_SHOW_MARQUEE_PROGRESS_BAR) != 0 {
        not_built(0x1, b"the progress bar");
    }
    if flags & TDF_ENABLE_HYPERLINKS != 0 {
        not_built(0x2, b"hyperlinks (shown as plain text)");
    }
    if ptr::read_u64(cfg + C_EXPANDED) != 0 && flags & TDF_EXPANDED_BY_DEFAULT == 0 {
        not_built(0x4, b"the expando button (the expanded information shows)");
    }
    if ptr::read_u64(cfg + C_FOOTER_ICON) != 0 {
        not_built(0x10, b"the footer icon");
    }
    let strip = flags & TDF_ENABLE_HYPERLINKS != 0;
    let links = flags & (TDF_USE_COMMAND_LINKS | TDF_USE_COMMAND_LINKS_NO_ICON) != 0;

    // The push buttons: (id, label pointer, label length), custom first.
    let common = ptr::read_u32(cfg + C_COMMON);
    let n_common = COMMON.iter().filter(|(f, _, _)| common & f != 0).count() as u64;
    let mut total = u64::from(nb) + n_common;
    let ok_only = total == 0;
    if ok_only {
        total = 1;
    }
    let (Some(buttons_block), Some(radios_block)) =
        (HeapBlock::new_zeroed(24 * total), HeapBlock::new_zeroed(8 * u64::from(nr).max(1)))
    else {
        return E_OUTOFMEMORY;
    };
    let (list, rlist) = (buttons_block.addr(), radios_block.addr());
    let mut k = 0u64;
    let mut put = |id: u32, (p, len): (u64, usize)| {
        ptr::write_u64(list + 24 * k, u64::from(id));
        ptr::write_u64(list + 24 * k + 8, p);
        ptr::write_u64(list + 24 * k + 16, len as u64);
        k += 1;
    };
    for i in 0..u64::from(nb) {
        let b = buttons + BUTTON_SIZE * i;
        let (p, mut len) = text(inst, ptr::read_u64(b + 4));
        if links {
            // A command link's first line is its label here.
            len = (0..len).find(|&j| ptr::read_u16(p + 2 * j as u64) == 0x0A).unwrap_or(len);
        }
        put(ptr::read_u32(b), (p, len));
    }
    let mut labels: [[u16; 8]; 6] = [[0; 8]; 6];
    for (j, (_, _, l)) in COMMON.iter().enumerate() {
        for (i, c) in l.encode_utf16().enumerate() {
            labels[j][i] = c;
        }
    }
    for (j, (f, id, l)) in COMMON.iter().enumerate() {
        if common & f != 0 || (ok_only && *id == IDOK) {
            put(*id, (labels[j].as_ptr() as u64, l.len()));
        }
    }
    let ids = |i: u64| ptr::read_u64(list + 24 * i) as u32;
    let cancel = flags & TDF_ALLOW_DIALOG_CANCELLATION != 0 || (0..total).any(|i| ids(i) == IDCANCEL);
    for i in 0..u64::from(nr) {
        ptr::write_u64(rlist + 8 * i, u64::from(ptr::read_u32(radios + BUTTON_SIZE * i)));
    }

    // The template.
    let lens = [C_TITLE, C_INSTRUCTION, C_CONTENT, C_EXPANDED, C_FOOTER, C_VERIFICATION]
        .iter()
        .map(|&f| text(inst, ptr::read_u64(cfg + f)).1)
        .sum::<usize>();
    let blens = (0..total).map(|i| ptr::read_u64(list + 24 * i + 16) as usize).sum::<usize>();
    let rlens = (0..u64::from(nr)).map(|i| text(inst, ptr::read_u64(radios + BUTTON_SIZE * i + 4)).1).sum::<usize>();
    let cap = 256 + lens + blens + rlens + 16 * (total as usize + nr as usize + 8);
    let Some(template) = HeapBlock::new_zeroed(2 * cap as u64) else { return E_OUTOFMEMORY };
    let tpl = template.addr();
    let mut wr = Writer { b: tpl, n: 0, cap };
    wr.dw(DIALOG_STYLE | if flags & TDF_CAN_BE_MINIMIZED != 0 { WS_MINIMIZEBOX } else { 0 });
    wr.dw(0);
    let icon = main_icon(cfg, flags);
    let get_text = |f: u64| text(inst, ptr::read_u64(cfg + f));
    let present = |f: u64| get_text(f).1 != 0;
    let has = |f: u64| u16::from(present(f));
    let has_verify = present(C_VERIFICATION);
    let count = u16::from(icon != 0)
        + has(C_INSTRUCTION)
        + has(C_CONTENT)
        + has(C_EXPANDED)
        + nr as u16
        + u16::from(has_verify)
        + total as u16
        + has(C_FOOTER);
    wr.w(count);
    for _ in 0..4 {
        wr.w(0);
    }
    wr.w(0);
    wr.w(0);
    // The caption: the title, else the program's file name.
    let title = get_text(C_TITLE);
    if title.1 != 0 {
        wr.text(title, false);
    } else {
        let mut path = [0u16; 260];
        let n = im::GetModuleFileNameW(0, path.as_mut_ptr() as u64, 260) as usize;
        let start = path[..n].iter().rposition(|&c| c == u16::from(b'\\') || c == u16::from(b'/')).map_or(0, |i| i + 1);
        wr.text((path.as_ptr() as u64 + 2 * start as u64, n - start), false);
    }
    let (points, face) = message_font();
    wr.w(points);
    wr.text((face.as_ptr() as u64, face.iter().position(|&c| c == 0).unwrap_or(32)), false);
    if icon != 0 {
        wr.item(WS_CHILD_VISIBLE | SS_ICON, ID_ICON, CLASS_STATIC);
        wr.w(0);
        wr.w(0);
    }
    for (f, id) in [(C_INSTRUCTION, ID_INSTRUCTION), (C_CONTENT, ID_CONTENT), (C_EXPANDED, ID_EXPANDED)] {
        if present(f) {
            wr.item(WS_CHILD_VISIBLE | SS_NOPREFIX, id, CLASS_STATIC);
            wr.text(get_text(f), strip);
            wr.w(0);
        }
    }
    for i in 0..u64::from(nr) {
        let style = WS_CHILD_VISIBLE | WS_TABSTOP | BS_AUTORADIOBUTTON | if i == 0 { WS_GROUP } else { 0 };
        wr.item(style, RADIO_BASE + i as u16, CLASS_BUTTON);
        wr.text(text(inst, ptr::read_u64(radios + BUTTON_SIZE * i + 4)), false);
        wr.w(0);
    }
    if has_verify {
        wr.item(WS_CHILD_VISIBLE | WS_TABSTOP | WS_GROUP | BS_AUTOCHECKBOX, ID_VERIFY, CLASS_BUTTON);
        wr.text(get_text(C_VERIFICATION), false);
        wr.w(0);
    }
    // The default button: nDefaultButton when it is one, else the first.
    let want = ptr::read_u32(cfg + C_DEFAULT_BUTTON);
    let default = (0..total).find(|&i| want != 0 && ids(i) == want).unwrap_or(0);
    for i in 0..total {
        let mut style = WS_CHILD_VISIBLE | WS_TABSTOP | if i == 0 { WS_GROUP } else { 0 };
        if i == default {
            style |= BS_DEFPUSHBUTTON;
        }
        wr.item(style, BUTTON_BASE + i as u16, CLASS_BUTTON);
        wr.text((ptr::read_u64(list + 24 * i + 8), ptr::read_u64(list + 24 * i + 16) as usize), false);
        wr.w(0);
    }
    if present(C_FOOTER) {
        wr.item(WS_CHILD_VISIBLE | SS_NOPREFIX | WS_GROUP, ID_FOOTER, CLASS_STATIC);
        wr.text(get_text(C_FOOTER), strip);
        wr.w(0);
    }

    let mut st = [0u64; STATE_WORDS];
    let s = ptr::addr_of(&mut st);
    set(s, S_CONFIG, cfg);
    set(s, S_FLAGS, u64::from(flags));
    set(s, S_BUTTONS, total);
    set(s, S_BUTTON_LIST, list);
    set(s, S_RADIOS, u64::from(nr));
    set(s, S_RADIO_LIST, rlist);
    set(s, S_CANCEL, u64::from(cancel));
    set(s, S_ICON, icon);
    set(s, S_DEFAULT, default);
    set(s, S_HAS_VERIFY, u64::from(has_verify));
    set(s, S_VERIFY, u64::from(has_verify && flags & TDF_VERIFICATION_FLAG_CHECKED != 0));
    let p = dialog_proc as extern "system" fn(u64, u32, u64, u64) -> u64;
    let r = im::DialogBoxIndirectParamW(inst, tpl, ptr::read_u64(cfg + C_PARENT), p as usize as u64, s);
    let error = ptr::last_error();
    drop((template, buttons_block, radios_block));
    if r == -1 {
        return match error {
            0 => E_FAIL,
            e => 0x8007_0000 | (e & 0xFFFF),
        };
    }
    // A dialog ended by someone else's EndDialog answers its value.
    let result = if get(s, S_ENDED) != 0 { get(s, S_RESULT) as u32 } else { r as u32 };
    if button_out != 0 {
        ptr::write_u32(button_out, result);
    }
    if radio_out != 0 {
        ptr::write_u32(radio_out, get(s, S_RADIO) as u32);
    }
    if verify_out != 0 {
        ptr::write_u32(verify_out, get(s, S_VERIFY) as u32);
    }
    S_OK
}

/// `HRESULT TaskDialog(HWND hwndOwner, HINSTANCE hInstance, PCWSTR
/// pszWindowTitle, PCWSTR pszMainInstruction, PCWSTR pszContent,
/// TASKDIALOG_COMMON_BUTTON_FLAGS dwCommonButtons, PCWSTR pszIcon, int
/// *pnButton)`: TaskDialogIndirect with those members.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TaskDialog(
    owner: u64,
    inst: u64,
    title: u64,
    instruction: u64,
    content: u64,
    common: u32,
    icon: u64,
    button_out: u64,
) -> u32 {
    let mut cfg = [0u8; CONFIG_SIZE as usize];
    let mut put = |at: u64, v: u64, width: usize| {
        let a = at as usize;
        cfg[a..a + width].copy_from_slice(&v.to_le_bytes()[..width]);
    };
    put(0, u64::from(CONFIG_SIZE), 4);
    put(C_PARENT, owner, 8);
    put(C_INSTANCE, inst, 8);
    put(C_COMMON, u64::from(common), 4);
    put(C_TITLE, title, 8);
    put(C_MAIN_ICON, icon, 8);
    put(C_INSTRUCTION, instruction, 8);
    put(C_CONTENT, content, 8);
    TaskDialogIndirect(ptr::addr_of(&mut cfg), button_out, 0, 0)
}

// ------------------------------------------------------------ the dialog

fn notify(h: u64, st: u64, n: u64, wp: u64, lp: u64) -> u64 {
    let cfg = get(st, S_CONFIG);
    let cb = ptr::read_u64(cfg + C_CALLBACK);
    if cb == 0 {
        return 0;
    }
    ptr::call5(cb, h, n, wp, lp, ptr::read_u64(cfg + C_DATA))
}

fn button_index(st: u64, id: u32) -> Option<u64> {
    let list = get(st, S_BUTTON_LIST);
    (0..get(st, S_BUTTONS)).find(|&i| ptr::read_u64(list + 24 * i) as u32 == id)
}

fn radio_index(st: u64, id: u32) -> Option<u64> {
    let list = get(st, S_RADIO_LIST);
    (0..get(st, S_RADIOS)).find(|&i| ptr::read_u64(list + 8 * i) as u32 == id)
}

fn end(h: u64, st: u64, id: u32) {
    if get(st, S_ENDED) != 0 {
        return;
    }
    set(st, S_ENDED, 1);
    set(st, S_RESULT, u64::from(id));
    im::KillTimer(h, TIMER_ID);
    im::EndDialog(h, i64::from(id));
}

/// A button pressed (by the user or TDM_CLICK_BUTTON): TDN_BUTTON_CLICKED,
/// then the end unless the callback answers S_FALSE. IDCANCEL counts when
/// the dialog may be cancelled; another id that is no button of the
/// dialog, or a disabled button, does nothing.
fn click(h: u64, st: u64, id: u32) {
    let ok = match button_index(st, id) {
        Some(i) => im::IsWindowEnabled(im::GetDlgItem(h, i32::from(BUTTON_BASE + i as u16))) != 0,
        None => id == IDCANCEL && get(st, S_CANCEL) != 0,
    };
    if !ok || get(st, S_ENDED) != 0 {
        return;
    }
    if notify(h, st, TDN_BUTTON_CLICKED, u64::from(id), 0) != S_FALSE {
        end(h, st, id);
    }
}

fn select_radio(h: u64, st: u64, i: u64, notice: bool) {
    let list = get(st, S_RADIO_LIST);
    for j in 0..get(st, S_RADIOS) {
        im::SendMessageW(im::GetDlgItem(h, i32::from(RADIO_BASE + j as u16)), BM_SETCHECK, u64::from(j == i), 0);
    }
    let id = ptr::read_u64(list + 8 * i);
    set(st, S_RADIO, id);
    if notice {
        notify(h, st, TDN_RADIO_BUTTON_CLICKED, id, 0);
    }
}

fn set_verify(h: u64, st: u64, on: bool, notice: bool) {
    im::SendMessageW(im::GetDlgItem(h, i32::from(ID_VERIFY)), BM_SETCHECK, u64::from(on), 0);
    set(st, S_VERIFY, u64::from(on));
    if notice {
        notify(h, st, TDN_VERIFICATION_CLICKED, u64::from(on), 0);
    }
}

/// A control's text height at `width`, word-wrapped in its font.
fn text_height(hdc: u64, ctl: u64, width: i32) -> (i32, i32) {
    if ctl == 0 {
        return (0, 0);
    }
    let len = im::SendMessageW(ctl, WM_GETTEXTLENGTH, 0, 0);
    let Some(text) = HeapBlock::new_zeroed(2 * len + 2) else { return (0, 0) };
    let buf = text.addr();
    im::SendMessageW(ctl, WM_GETTEXT, len + 1, buf);
    let font = im::SendMessageW(ctl, WM_GETFONT, 0, 0);
    let old = if font != 0 { im::SelectObject(hdc, font) } else { 0 };
    // DT_CALCRECT | DT_WORDBREAK | DT_EXPANDTABS | DT_NOPREFIX.
    let mut wrapped = [0i32, 0, width, 0];
    im::DrawTextW(hdc, buf, -1, ptr::addr_of(&mut wrapped), 0x400 | 0x10 | 0x40 | 0x800);
    // DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX: the natural width.
    let mut line = [0i32, 0, 0, 0];
    im::DrawTextW(hdc, buf, -1, ptr::addr_of(&mut line), 0x400 | 0x20 | 0x800);
    if old != 0 {
        im::SelectObject(hdc, old);
    }
    (wrapped[3] - wrapped[1], line[2] - line[0])
}

/// A label's width in the dialog font.
fn label_width(hdc: u64, ctl: u64) -> i32 {
    text_height(hdc, ctl, 10_000).1
}

/// Lay the dialog out from its controls' text: icon and texts at the top,
/// radio buttons, the check box, the buttons right-aligned in a row (or
/// command links one a row), the footer; the window centred on the parent
/// (TDF_POSITION_RELATIVE_TO_WINDOW) or the work area.
fn layout(h: u64, st: u64) {
    let cfg = get(st, S_CONFIG);
    let flags = get(st, S_FLAGS) as u32;
    let links = flags & (TDF_USE_COMMAND_LINKS | TDF_USE_COMMAND_LINKS_NO_ICON) != 0;
    let item = |id: u16| im::GetDlgItem(h, i32::from(id));
    let hdc = im::GetDC(h);
    let font = im::SendMessageW(h, WM_GETFONT, 0, 0);
    let old = if font != 0 && hdc != 0 { im::SelectObject(hdc, font) } else { 0 };
    let mut tm = [0u8; 60];
    let line = if im::GetTextMetricsW(hdc, ptr::addr_of(&mut tm)) != 0 {
        i32::from_le_bytes(tm[..4].try_into().expect("4"))
    } else {
        16
    };
    let mut work = [0i32; 4];
    im::SystemParametersInfoW(0x30, 0, ptr::addr_of(&mut work), 0);
    let (margin, gap) = (12, 8);
    let icon = if get(st, S_ICON) != 0 { 32 } else { 0 };
    let text_x = margin + if icon != 0 { icon + margin } else { 0 };
    // The buttons' widths.
    let n = get(st, S_BUTTONS);
    let mut widths = [0i32; 64];
    let mut row_w = 0;
    for i in 0..n {
        let w = (label_width(hdc, item(BUTTON_BASE + i as u16)) + 24).max(75);
        if (i as usize) < widths.len() {
            widths[i as usize] = w;
        }
        row_w += w + if i > 0 { 6 } else { 0 };
    }
    let texts = [ID_INSTRUCTION, ID_CONTENT, ID_EXPANDED];
    // The text width: cxWidth (dialog units) when given, else the widest
    // line, from 260 to 460 pixels (within three fifths of the work area).
    let max_w = ((work[2] - work[0]) * 3 / 5).clamp(260, 460);
    let given = ptr::read_u32(cfg + C_WIDTH) as i32;
    let mut text_w = if given > 0 {
        let mut r = [0i32, 0, given, 0];
        im::MapDialogRect(h, ptr::addr_of(&mut r));
        r[2] - text_x
    } else {
        let natural = texts.iter().map(|&id| text_height(hdc, item(id), max_w).1).max().unwrap_or(0);
        natural.clamp(260, max_w)
    };
    if !links {
        text_w = text_w.max(row_w + 2 * margin - text_x);
    }
    let client_w = text_x + text_w + margin;
    let place = |c: u64, x: i32, y: i32, w: i32, hh: i32| {
        if c != 0 {
            im::SetWindowPos(c, 0, x, y, w, hh, 0x14);
        }
    };
    let mut y = margin;
    if icon != 0 {
        place(item(ID_ICON), margin, margin, icon, icon);
    }
    for id in texts {
        let c = item(id);
        if c != 0 {
            let th = text_height(hdc, c, text_w).0.max(line);
            place(c, text_x, y, text_w, th);
            y += th + gap;
        }
    }
    y = y.max(margin + icon + gap);
    for i in 0..get(st, S_RADIOS) {
        place(item(RADIO_BASE + i as u16), text_x, y, text_w, line + 4);
        y += line + 6;
    }
    let bh = line + 10;
    if links {
        for i in 0..n {
            place(item(BUTTON_BASE + i as u16), text_x, y, text_w, bh + 6);
            y += bh + 10;
        }
    }
    y += gap / 2;
    if get(st, S_HAS_VERIFY) != 0 {
        place(item(ID_VERIFY), margin, y, client_w - 2 * margin, line + 4);
        y += line + 4 + gap;
    }
    if !links {
        let mut x = client_w - margin - row_w;
        for i in 0..n {
            let w = widths.get(i as usize).copied().unwrap_or(75);
            place(item(BUTTON_BASE + i as u16), x, y, w, bh);
            x += w + 6;
        }
        y += bh + margin;
    }
    let footer = item(ID_FOOTER);
    if footer != 0 {
        let fh = text_height(hdc, footer, client_w - 2 * margin).0.max(line);
        place(footer, margin, y, client_w - 2 * margin, fh);
        y += fh + margin;
    }
    if old != 0 {
        im::SelectObject(hdc, old);
    }
    if hdc != 0 {
        im::ReleaseDC(h, hdc);
    }
    let style = im::GetWindowLongW(h, -16);
    let ex = im::GetWindowLongW(h, -20);
    let mut wr = [0i32, 0, client_w, y];
    im::AdjustWindowRectEx(ptr::addr_of(&mut wr), style, 0, ex);
    let (ww, wh) = (wr[2] - wr[0], wr[3] - wr[1]);
    let parent = ptr::read_u64(cfg + C_PARENT);
    let mut area = work;
    if flags & TDF_POSITION_RELATIVE_TO_WINDOW != 0 && parent != 0 && im::IsWindowVisible(parent) != 0 {
        im::GetWindowRect(parent, ptr::addr_of(&mut area));
    }
    let x = (area[0] + (area[2] - area[0] - ww) / 2).max(work[0]);
    let y = (area[1] + (area[3] - area[1] - wh) / 2).max(work[1]);
    im::SetWindowPos(h, 0, x, y, ww, wh, 0x14);
}

/// The main instruction's font: the dialog's, a third larger.
fn instruction_font(h: u64, st: u64) {
    let c = im::GetDlgItem(h, i32::from(ID_INSTRUCTION));
    let font = im::SendMessageW(h, WM_GETFONT, 0, 0);
    if c == 0 || font == 0 {
        return;
    }
    let mut lf = [0u8; 92];
    if im::GetObjectW(font, 92, ptr::addr_of(&mut lf)) == 0 {
        return;
    }
    let height = i32::from_le_bytes(lf[..4].try_into().expect("4"));
    lf[..4].copy_from_slice(&(height * 4 / 3).to_le_bytes());
    let big = im::CreateFontIndirectW(ptr::addr_of(&mut lf));
    if big != 0 {
        set(st, S_FONT, big);
        im::SendMessageW(c, WM_SETFONT, big, 0);
    }
}

fn init(h: u64, st: u64) {
    im::SetWindowLongPtrW(h, DWLP_USER, st);
    let flags = get(st, S_FLAGS) as u32;
    let cfg = get(st, S_CONFIG);
    instruction_font(h, st);
    let icon = get(st, S_ICON);
    if icon != 0 {
        im::SendMessageW(im::GetDlgItem(h, i32::from(ID_ICON)), STM_SETICON, icon, 0);
    }
    // The default radio button: nDefaultRadioButton when it is one, else
    // the first unless TDF_NO_DEFAULT_RADIO_BUTTON (which leaves an
    // explicit default selected, as Wine 11.22 does; D434).
    let nr = get(st, S_RADIOS);
    let want = ptr::read_u32(cfg + C_DEFAULT_RADIO);
    let default_radio = match radio_index(st, want).filter(|_| want != 0) {
        Some(i) => Some(i),
        None if flags & TDF_NO_DEFAULT_RADIO_BUTTON == 0 && nr != 0 => Some(0),
        None => None,
    };
    if let Some(i) = default_radio {
        select_radio(h, st, i, false);
    }
    if get(st, S_HAS_VERIFY) != 0 {
        set_verify(h, st, get(st, S_VERIFY) != 0, false);
    }
    if get(st, S_CANCEL) == 0 {
        // No cancel: the close command is greyed (SC_CLOSE, MF_GRAYED).
        im::EnableMenuItem(im::GetSystemMenu(h, 0), 0xF060, 1);
    }
    layout(h, st);
    let def = BUTTON_BASE + get(st, S_DEFAULT) as u16;
    im::SendMessageW(h, DM_SETDEFID, u64::from(def), 0);
    im::SendMessageW(h, WM_NEXTDLGCTL, im::GetDlgItem(h, i32::from(def)), 1);
    set(st, S_START, u64::from(im::GetTickCount()));
    if flags & TDF_CALLBACK_TIMER != 0 {
        im::SetTimer(h, TIMER_ID, 200, 0);
    }
    notify(h, st, TDN_DIALOG_CONSTRUCTED, 0, 0);
    notify(h, st, TDN_CREATED, 0, 0);
    // The default radio button announced after TDN_CREATED, as Wine 11.22
    // does (D434), unless the dialog ended or another one was chosen.
    if let Some(i) = default_radio {
        let id = ptr::read_u64(get(st, S_RADIO_LIST) + 8 * i);
        if get(st, S_ENDED) == 0 && get(st, S_RADIO) == id {
            notify(h, st, TDN_RADIO_BUTTON_CLICKED, id, 0);
        }
    }
}

/// TDM_SET_ELEMENT_TEXT and TDM_UPDATE_ELEMENT_TEXT: the element's new
/// text (a pointer or a string resource id); SET lays the dialog out again.
fn element_text(h: u64, st: u64, element: u64, value: u64, relayout: bool) {
    let id = match element {
        0 => ID_CONTENT,
        1 => ID_EXPANDED,
        2 => ID_FOOTER,
        3 => ID_INSTRUCTION,
        _ => return,
    };
    let c = im::GetDlgItem(h, i32::from(id));
    if c == 0 {
        return;
    }
    let inst = ptr::read_u64(get(st, S_CONFIG) + C_INSTANCE);
    let (p, len) = text(inst, value);
    let Some(text) = HeapBlock::new_zeroed(2 * len as u64 + 2) else { return };
    if len != 0 {
        ptr::copy(text.addr(), p, 2 * len as u64);
    }
    im::SendMessageW(c, WM_SETTEXT, 0, text.addr());
    drop(text);
    if relayout {
        layout(h, st);
        im::InvalidateRect(h, 0, 1);
    }
}

fn message(h: u64, st: u64, m: u32, wp: u64, lp: u64) -> bool {
    match m {
        TDM_CLICK_BUTTON => click(h, st, wp as u32),
        TDM_CLICK_RADIO_BUTTON => {
            if let Some(i) = radio_index(st, wp as u32) {
                select_radio(h, st, i, true);
            }
        }
        TDM_CLICK_VERIFICATION => {
            if get(st, S_HAS_VERIFY) != 0 {
                set_verify(h, st, wp != 0, true);
                if lp != 0 {
                    im::SendMessageW(h, WM_NEXTDLGCTL, im::GetDlgItem(h, i32::from(ID_VERIFY)), 1);
                }
            }
        }
        TDM_ENABLE_BUTTON => {
            if let Some(i) = button_index(st, wp as u32) {
                im::EnableWindow(im::GetDlgItem(h, i32::from(BUTTON_BASE + i as u16)), u32::from(lp != 0));
            }
        }
        TDM_ENABLE_RADIO_BUTTON => {
            if let Some(i) = radio_index(st, wp as u32) {
                im::EnableWindow(im::GetDlgItem(h, i32::from(RADIO_BASE + i as u16)), u32::from(lp != 0));
            }
        }
        TDM_SET_ELEMENT_TEXT => element_text(h, st, wp, lp, true),
        TDM_UPDATE_ELEMENT_TEXT => element_text(h, st, wp, lp, false),
        TDM_UPDATE_ICON => {
            if wp == 0 {
                let c = im::GetDlgItem(h, i32::from(ID_ICON));
                let inst = ptr::read_u64(get(st, S_CONFIG) + C_INSTANCE);
                let icon = icon_of(inst, lp, get(st, S_FLAGS) as u32 & TDF_USE_HICON_MAIN != 0);
                if c != 0 {
                    im::SendMessageW(c, STM_SETICON, icon, 0);
                }
            } else {
                not_built(0x10, b"the footer icon");
            }
        }
        TDM_NAVIGATE_PAGE => not_built(0x8, b"page navigation (TDM_NAVIGATE_PAGE)"),
        TDM_SET_MARQUEE_PROGRESS_BAR..=TDM_SET_PROGRESS_BAR_MARQUEE => not_built(0x1, b"the progress bar"),
        TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE => not_built(0x20, b"the shield icon"),
        _ => return false,
    }
    im::SetWindowLongPtrW(h, DWLP_MSGRESULT, 0);
    true
}

/// The task dialog's dialog procedure.
extern "system" fn dialog_proc(h: u64, m: u32, wp: u64, lp: u64) -> u64 {
    if m == WM_INITDIALOG {
        init(h, lp);
        return 0;
    }
    let st = im::GetWindowLongPtrW(h, DWLP_USER);
    if st == 0 {
        return 0;
    }
    match m {
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as u16;
            let code = (wp >> 16) & 0xFFFF;
            if id == IDCANCEL as u16 {
                // Escape, Alt+F4 and the close box.
                click(h, st, IDCANCEL);
            } else if (BUTTON_BASE..BUTTON_BASE + get(st, S_BUTTONS) as u16).contains(&id) {
                let list = get(st, S_BUTTON_LIST);
                click(h, st, ptr::read_u64(list + 24 * u64::from(id - BUTTON_BASE)) as u32);
            } else if (RADIO_BASE..RADIO_BASE + get(st, S_RADIOS) as u16).contains(&id) && code == BN_CLICKED {
                select_radio(h, st, u64::from(id - RADIO_BASE), true);
            } else if id == ID_VERIFY && code == BN_CLICKED {
                let on = im::SendMessageW(im::GetDlgItem(h, i32::from(ID_VERIFY)), BM_GETCHECK, 0, 0) != 0;
                set(st, S_VERIFY, u64::from(on));
                notify(h, st, TDN_VERIFICATION_CLICKED, u64::from(on), 0);
            }
            1
        }
        WM_TIMER if wp == TIMER_ID => {
            let now = im::GetTickCount();
            let elapsed = now.wrapping_sub(get(st, S_START) as u32);
            if notify(h, st, TDN_TIMER, u64::from(elapsed), 0) == S_FALSE {
                set(st, S_START, u64::from(now));
            }
            1
        }
        WM_HELP => {
            notify(h, st, TDN_HELP, 0, 0);
            1
        }
        WM_CTLCOLORSTATIC if lp == im::GetDlgItem(h, i32::from(ID_INSTRUCTION)) => {
            // The main instruction in blue (RGB(0, 51, 153)).
            im::SetTextColor(wp, 0x0099_3300);
            im::SetBkMode(wp, 1);
            im::GetSysColorBrush(15)
        }
        WM_DESTROY => {
            im::KillTimer(h, TIMER_ID);
            notify(h, st, TDN_DESTROYED, 0, 0);
            let font = get(st, S_FONT);
            if font != 0 {
                im::DeleteObject(font);
                set(st, S_FONT, 0);
            }
            0
        }
        _ => u64::from(message(h, st, m, wp, lp)),
    }
}
