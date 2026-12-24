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
use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{LogFontW, NonClientMetricsW, TaskDialogButton, TaskDialogConfig, TextMetricW};
use nt_types::{Ptr, SPtr};

const S_OK: u32 = 0;
const S_FALSE: u64 = 1;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const E_FAIL: u32 = 0x8000_4005;
/// sizeof(TASKDIALOGCONFIG) on x64 (the structure is packed to 1 byte).
const CONFIG_SIZE: u32 = size_of::<TaskDialogConfig>() as u32;

/// The program's TASKDIALOGCONFIG.
type Cfg = GuestPtr<TaskDialogConfig>;

/// TASKDIALOG_BUTTON `i` of the program's array at `p` (packed, 12 bytes
/// each).
fn button_at(p: u64, i: u64) -> GuestPtr<TaskDialogButton> {
    GuestPtr::<TaskDialogButton>::new(p).add(i as usize)
}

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
const DWLP_MSGRESULT: i32 = nt_types::window::dwlp::MSGRESULT;
const DWLP_USER: i32 = nt_types::window::dwlp::USER;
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

nt_types::abi_struct! {
    // Before: words `S_CONFIG` 0, `S_FLAGS` 1, `S_BUTTONS` 2, `S_BUTTON_LIST`
    // 3, `S_RADIOS` 4, `S_RADIO_LIST` 5, `S_RADIO` 6, `S_VERIFY` 7, `S_RESULT`
    // 8, `S_START` 9, `S_FONT` 10, `S_CANCEL` 11, `S_ICON` 12, `S_DEFAULT` 13,
    // `S_HAS_VERIFY` 14, `S_ENDED` 15 and `STATE_WORDS` 16.
    #[layout(size = 128, no_padding)]
    /// The dialog's state, on TaskDialogIndirect's stack, in 8-byte words as
    /// before; the dialog procedure reaches it through DWLP_USER. It is reached
    /// through `GuestPtr` projections and each field is read again where it is
    /// used (D688 rule 1): the program's callback runs while the dialog does,
    /// and the TDM_* messages it sends back change the state.
    #[repr(C)]
    struct TaskState {
        /// The program's TASKDIALOGCONFIG.
        config: u64 = 0,
        flags: u64 = 8,
        /// Push buttons: count, and a block of [`ButtonEntry`]s.
        buttons: u64 = 16,
        button_list: u64 = 24,
        /// Radio buttons: count, and a block of their ids (`u64`s).
        radios: u64 = 32,
        radio_list: u64 = 40,
        radio: u64 = 48,
        verify: u64 = 56,
        result: u64 = 64,
        start: u64 = 72,
        font: u64 = 80,
        cancel: u64 = 88,
        icon: u64 = 96,
        /// The default push button's index.
        default_button: u64 = 104,
        has_verify: u64 = 112,
        ended: u64 = 120,
    }
}

type St = GuestPtr<TaskState>;

/// Field `$f` of the state `$st`.
macro_rules! get {
    ($st:expr, $f:ident) => {{
        let st: St = $st;
        field!(st, TaskState.$f).read()
    }};
}

/// Set field `$f` of the state `$st`.
macro_rules! set {
    ($st:expr, $f:ident, $v:expr) => {{
        let st: St = $st;
        let v: u64 = $v;
        field!(st, TaskState.$f).write(v);
    }};
}

nt_types::abi_struct! {
    // Before: (id, label pointer, label length) as three words, stride 24.
    #[layout(size = 24, no_padding)]
    /// A push button of the dialog (24 bytes): an item of the button list,
    /// comctl32's own block.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct ButtonEntry {
        /// The id the dialog ends with.
        id: u64 = 0,
        /// The label (the program's string, a string resource or ours).
        text: u64 = 8,
        /// The label's length.
        len: u64 = 16,
    }
}

/// Entry `i` of the button list at `list`.
fn entry(list: u64, i: u64) -> GuestPtr<ButtonEntry> {
    GuestPtr::<ButtonEntry>::new(list).add(i as usize)
}

/// Radio button `i`'s id in the radio list at `list`.
fn radio_at(list: u64, i: u64) -> GuestPtr<u64> {
    GuestPtr::<u64>::new(list).add(i as usize)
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
            GuestPtr::<u16>::new(self.b).add(self.n).write(v);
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
        let at = |i: usize| if i < len { GuestPtr::<u16>::new(p).add(i).read() } else { 0 };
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

/// NONCLIENTMETRICSW's lfMessageFont in points at the system DPI, and its
/// face; Segoe UI 9 if unanswered.
fn message_font() -> (u16, [u16; 33]) {
    let mut ncm = NonClientMetricsW { cb_size: size_of::<NonClientMetricsW>() as u32, ..NonClientMetricsW::default() };
    let np = GuestPtr::of(&mut ncm);
    let mut face = [0u16; 33];
    if im::SystemParametersInfoW(0x29, size_of::<NonClientMetricsW>() as u32, np.addr(), 0) != 0 {
        let font = field!(np, NonClientMetricsW.message_font).read();
        let height = font.height;
        face[..32].copy_from_slice(&font.face_name);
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
fn main_icon(cfg: Cfg, flags: u32) -> u64 {
    icon_of(
        nt_types::wide(field!(cfg, TaskDialogConfig.hinstance).read()),
        nt_types::wide(field!(cfg, TaskDialogConfig.main_icon).read()),
        flags & TDF_USE_HICON_MAIN != 0,
    )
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
pub extern "system" fn TaskDialogIndirect(cfg: Ptr, button_out: Ptr, radio_out: Ptr, verify_out: Ptr) -> u32 {
    let cfg = nt_types::wide(cfg);
    let button_out = nt_types::wide(button_out);
    let radio_out = nt_types::wide(radio_out);
    let verify_out = nt_types::wide(verify_out);
    let c = Cfg::new(cfg);
    if c.is_null() || field!(c, TaskDialogConfig.cb_size).read() != CONFIG_SIZE {
        return E_INVALIDARG;
    }
    let flags = field!(c, TaskDialogConfig.flags).read();
    let inst = field!(c, TaskDialogConfig.hinstance).read();
    let (nb, nr) = (field!(c, TaskDialogConfig.c_buttons).read(), field!(c, TaskDialogConfig.c_radio_buttons).read());
    let (buttons, radios) =
        (field!(c, TaskDialogConfig.buttons).read(), field!(c, TaskDialogConfig.radio_buttons).read());
    if (nb != 0 && buttons == 0) || (nr != 0 && radios == 0) || nb > MAX_ITEMS || nr > MAX_ITEMS {
        return E_INVALIDARG;
    }
    if flags & (TDF_SHOW_PROGRESS_BAR | TDF_SHOW_MARQUEE_PROGRESS_BAR) != 0 {
        not_built(0x1, b"the progress bar");
    }
    if flags & TDF_ENABLE_HYPERLINKS != 0 {
        not_built(0x2, b"hyperlinks (shown as plain text)");
    }
    if field!(c, TaskDialogConfig.expanded_information).read() != 0 && flags & TDF_EXPANDED_BY_DEFAULT == 0 {
        not_built(0x4, b"the expando button (the expanded information shows)");
    }
    if field!(c, TaskDialogConfig.footer_icon).read() != 0 {
        not_built(0x10, b"the footer icon");
    }
    let strip = flags & TDF_ENABLE_HYPERLINKS != 0;
    let links = flags & (TDF_USE_COMMAND_LINKS | TDF_USE_COMMAND_LINKS_NO_ICON) != 0;

    // The push buttons: (id, label pointer, label length), custom first.
    let common = field!(c, TaskDialogConfig.common_buttons).read();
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
        entry(list, k).write(ButtonEntry { id: u64::from(id), text: p, len: len as u64 });
        k += 1;
    };
    for i in 0..u64::from(nb) {
        let b = button_at(nt_types::wide(buttons), i);
        let (p, mut len) = text(nt_types::wide(inst), nt_types::wide(field!(b, TaskDialogButton.button_text).read()));
        if links {
            // A command link's first line is its label here.
            len = (0..len).find(|&j| GuestPtr::<u16>::new(p).add(j).read() == 0x0A).unwrap_or(len);
        }
        put(field!(b, TaskDialogButton.button_id).read() as u32, (p, len));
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
    let ids = |i: u64| field!(entry(list, i), ButtonEntry.id).read() as u32;
    let cancel = flags & TDF_ALLOW_DIALOG_CANCELLATION != 0 || (0..total).any(|i| ids(i) == IDCANCEL);
    for i in 0..u64::from(nr) {
        radio_at(rlist, i)
            .write(u64::from(field!(button_at(nt_types::wide(radios), i), TaskDialogButton.button_id).read() as u32));
    }

    // The template.
    let lens = [
        field!(c, TaskDialogConfig.window_title),
        field!(c, TaskDialogConfig.main_instruction),
        field!(c, TaskDialogConfig.content),
        field!(c, TaskDialogConfig.expanded_information),
        field!(c, TaskDialogConfig.footer),
        field!(c, TaskDialogConfig.verification_text),
    ]
    .iter()
    .map(|f| text(nt_types::wide(inst), nt_types::wide(f.read())).1)
    .sum::<usize>();
    let blens = (0..total).map(|i| field!(entry(list, i), ButtonEntry.len).read() as usize).sum::<usize>();
    let rlens = (0..u64::from(nr))
        .map(|i| {
            text(
                nt_types::wide(inst),
                nt_types::wide(field!(button_at(nt_types::wide(radios), i), TaskDialogButton.button_text).read()),
            )
            .1
        })
        .sum::<usize>();
    let cap = 256 + lens + blens + rlens + 16 * (total as usize + nr as usize + 8);
    let Some(template) = HeapBlock::new_zeroed(2 * cap as u64) else { return E_OUTOFMEMORY };
    let tpl = template.addr();
    let mut wr = Writer { b: tpl, n: 0, cap };
    wr.dw(DIALOG_STYLE | if flags & TDF_CAN_BE_MINIMIZED != 0 { WS_MINIMIZEBOX } else { 0 });
    wr.dw(0);
    let icon = main_icon(c, flags);
    let get_text = |f: GuestPtr<nt_types::Ptr>| text(nt_types::wide(inst), nt_types::wide(f.read()));
    let present = |f: GuestPtr<nt_types::Ptr>| get_text(f).1 != 0;
    let has = |f: GuestPtr<nt_types::Ptr>| u16::from(present(f));
    let has_verify = present(field!(c, TaskDialogConfig.verification_text));
    let count = u16::from(icon != 0)
        + has(field!(c, TaskDialogConfig.main_instruction))
        + has(field!(c, TaskDialogConfig.content))
        + has(field!(c, TaskDialogConfig.expanded_information))
        + nr as u16
        + u16::from(has_verify)
        + total as u16
        + has(field!(c, TaskDialogConfig.footer));
    wr.w(count);
    for _ in 0..4 {
        wr.w(0);
    }
    wr.w(0);
    wr.w(0);
    // The caption: the title, else the program's file name.
    let title = get_text(field!(c, TaskDialogConfig.window_title));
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
    for (f, id) in [
        (field!(c, TaskDialogConfig.main_instruction), ID_INSTRUCTION),
        (field!(c, TaskDialogConfig.content), ID_CONTENT),
        (field!(c, TaskDialogConfig.expanded_information), ID_EXPANDED),
    ] {
        if present(f) {
            wr.item(WS_CHILD_VISIBLE | SS_NOPREFIX, id, CLASS_STATIC);
            wr.text(get_text(f), strip);
            wr.w(0);
        }
    }
    for i in 0..u64::from(nr) {
        let style = WS_CHILD_VISIBLE | WS_TABSTOP | BS_AUTORADIOBUTTON | if i == 0 { WS_GROUP } else { 0 };
        wr.item(style, RADIO_BASE + i as u16, CLASS_BUTTON);
        wr.text(
            text(
                nt_types::wide(inst),
                nt_types::wide(field!(button_at(nt_types::wide(radios), i), TaskDialogButton.button_text).read()),
            ),
            false,
        );
        wr.w(0);
    }
    if has_verify {
        wr.item(WS_CHILD_VISIBLE | WS_TABSTOP | WS_GROUP | BS_AUTOCHECKBOX, ID_VERIFY, CLASS_BUTTON);
        wr.text(get_text(field!(c, TaskDialogConfig.verification_text)), false);
        wr.w(0);
    }
    // The default button: nDefaultButton when it is one, else the first.
    let want = field!(c, TaskDialogConfig.default_button).read() as u32;
    let default = (0..total).find(|&i| want != 0 && ids(i) == want).unwrap_or(0);
    for i in 0..total {
        let mut style = WS_CHILD_VISIBLE | WS_TABSTOP | if i == 0 { WS_GROUP } else { 0 };
        if i == default {
            style |= BS_DEFPUSHBUTTON;
        }
        wr.item(style, BUTTON_BASE + i as u16, CLASS_BUTTON);
        let e = entry(list, i);
        wr.text((field!(e, ButtonEntry.text).read(), field!(e, ButtonEntry.len).read() as usize), false);
        wr.w(0);
    }
    if present(field!(c, TaskDialogConfig.footer)) {
        wr.item(WS_CHILD_VISIBLE | SS_NOPREFIX | WS_GROUP, ID_FOOTER, CLASS_STATIC);
        wr.text(get_text(field!(c, TaskDialogConfig.footer)), strip);
        wr.w(0);
    }

    // The state as before: these words, the others zero.
    let mut st = TaskState {
        config: cfg,
        flags: u64::from(flags),
        buttons: total,
        button_list: list,
        radios: u64::from(nr),
        radio_list: rlist,
        radio: 0,
        verify: u64::from(has_verify && flags & TDF_VERIFICATION_FLAG_CHECKED != 0),
        result: 0,
        start: 0,
        font: 0,
        cancel: u64::from(cancel),
        icon,
        default_button: default,
        has_verify: u64::from(has_verify),
        ended: 0,
    };
    // Reached only through `s` from here on: the dialog procedure changes
    // it while the dialog runs.
    let s = St::of(&mut st);
    let p = dialog_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let parent = field!(c, TaskDialogConfig.hwnd_parent).read();
    let r = im::DialogBoxIndirectParamW(nt_types::wide(inst), tpl, nt_types::wide(parent), p as usize as u64, s.addr());
    let error = ptr::last_error();
    drop((template, buttons_block, radios_block));
    if r == -1 {
        return match error {
            0 => E_FAIL,
            e => 0x8007_0000 | (e & 0xFFFF),
        };
    }
    // A dialog ended by someone else's EndDialog answers its value.
    let result = if get!(s, ended) != 0 { get!(s, result) as u32 } else { r as u32 };
    if button_out != 0 {
        ptr::write_u32(button_out, result);
    }
    if radio_out != 0 {
        ptr::write_u32(radio_out, get!(s, radio) as u32);
    }
    if verify_out != 0 {
        ptr::write_u32(verify_out, get!(s, verify) as u32);
    }
    S_OK
}

/// `HRESULT TaskDialog(HWND hwndOwner, HINSTANCE hInstance, PCWSTR
/// pszWindowTitle, PCWSTR pszMainInstruction, PCWSTR pszContent,
/// TASKDIALOG_COMMON_BUTTON_FLAGS dwCommonButtons, PCWSTR pszIcon, int
/// *pnButton)`: TaskDialogIndirect with those members.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TaskDialog(
    owner: SPtr,
    inst: Ptr,
    title: Ptr,
    instruction: Ptr,
    content: Ptr,
    common: u32,
    icon: Ptr,
    button_out: Ptr,
) -> u32 {
    let owner = nt_types::wide_s(owner);
    let inst = nt_types::wide(inst);
    let title = nt_types::wide(title);
    let instruction = nt_types::wide(instruction);
    let content = nt_types::wide(content);
    let icon = nt_types::wide(icon);
    let button_out = nt_types::wide(button_out);
    // The same 160 bytes as before: these members, every other byte zero.
    let mut cfg = TaskDialogConfig {
        cb_size: CONFIG_SIZE,
        hwnd_parent: nt_types::narrow(owner),
        hinstance: nt_types::narrow(inst),
        common_buttons: common,
        window_title: nt_types::narrow(title),
        main_icon: nt_types::narrow(icon),
        main_instruction: nt_types::narrow(instruction),
        content: nt_types::narrow(content),
        ..TaskDialogConfig::default()
    };
    TaskDialogIndirect(nt_types::narrow(GuestPtr::of(&mut cfg).addr()), nt_types::narrow(button_out), 0, 0)
}

// ------------------------------------------------------------ the dialog

fn notify(h: u64, st: St, n: u64, wp: u64, lp: u64) -> u64 {
    let cfg = Cfg::new(get!(st, config));
    let cb = field!(cfg, TaskDialogConfig.callback).read();
    if cb == 0 {
        return 0;
    }
    ptr::call5(nt_types::wide(cb), h, n, wp, lp, nt_types::wide(field!(cfg, TaskDialogConfig.callback_data).read()))
}

fn button_index(st: St, id: u32) -> Option<u64> {
    let list = get!(st, button_list);
    (0..get!(st, buttons)).find(|&i| field!(entry(list, i), ButtonEntry.id).read() as u32 == id)
}

fn radio_index(st: St, id: u32) -> Option<u64> {
    let list = get!(st, radio_list);
    (0..get!(st, radios)).find(|&i| radio_at(list, i).read() as u32 == id)
}

fn end(h: u64, st: St, id: u32) {
    if get!(st, ended) != 0 {
        return;
    }
    set!(st, ended, 1);
    set!(st, result, u64::from(id));
    im::KillTimer(h, TIMER_ID);
    im::EndDialog(h, u64::from(id));
}

/// A button pressed (by the user or TDM_CLICK_BUTTON): TDN_BUTTON_CLICKED,
/// then the end unless the callback answers S_FALSE. IDCANCEL counts when
/// the dialog may be cancelled; another id that is no button of the
/// dialog, or a disabled button, does nothing.
fn click(h: u64, st: St, id: u32) {
    let ok = match button_index(st, id) {
        Some(i) => im::IsWindowEnabled(im::GetDlgItem(h, i32::from(BUTTON_BASE + i as u16))) != 0,
        None => id == IDCANCEL && get!(st, cancel) != 0,
    };
    if !ok || get!(st, ended) != 0 {
        return;
    }
    if notify(h, st, TDN_BUTTON_CLICKED, u64::from(id), 0) != S_FALSE {
        end(h, st, id);
    }
}

fn select_radio(h: u64, st: St, i: u64, notice: bool) {
    let list = get!(st, radio_list);
    for j in 0..get!(st, radios) {
        im::SendMessageW(im::GetDlgItem(h, i32::from(RADIO_BASE + j as u16)), BM_SETCHECK, u64::from(j == i), 0);
    }
    let id = radio_at(list, i).read();
    set!(st, radio, id);
    if notice {
        notify(h, st, TDN_RADIO_BUTTON_CLICKED, id, 0);
    }
}

fn set_verify(h: u64, st: St, on: bool, notice: bool) {
    im::SendMessageW(im::GetDlgItem(h, i32::from(ID_VERIFY)), BM_SETCHECK, u64::from(on), 0);
    set!(st, verify, u64::from(on));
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
fn layout(h: u64, st: St) {
    let cfg = Cfg::new(get!(st, config));
    let flags = get!(st, flags) as u32;
    let links = flags & (TDF_USE_COMMAND_LINKS | TDF_USE_COMMAND_LINKS_NO_ICON) != 0;
    let item = |id: u16| im::GetDlgItem(h, i32::from(id));
    let hdc = im::GetDC(h);
    let font = im::SendMessageW(h, WM_GETFONT, 0, 0);
    let old = if font != 0 && hdc != 0 { im::SelectObject(hdc, font) } else { 0 };
    let mut tm = TextMetricW::default();
    let tp = GuestPtr::of(&mut tm);
    let line = if im::GetTextMetricsW(hdc, tp.addr()) != 0 { field!(tp, TextMetricW.height).read() } else { 16 };
    let mut work = [0i32; 4];
    im::SystemParametersInfoW(0x30, 0, ptr::addr_of(&mut work), 0);
    let (margin, gap) = (12, 8);
    let icon = if get!(st, icon) != 0 { 32 } else { 0 };
    let text_x = margin + if icon != 0 { icon + margin } else { 0 };
    // The buttons' widths.
    let n = get!(st, buttons);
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
    let given = field!(cfg, TaskDialogConfig.cx_width).read() as i32;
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
    for i in 0..get!(st, radios) {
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
    if get!(st, has_verify) != 0 {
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
    let parent = field!(cfg, TaskDialogConfig.hwnd_parent).read();
    let mut area = work;
    if flags & TDF_POSITION_RELATIVE_TO_WINDOW != 0 && parent != 0 && im::IsWindowVisible(nt_types::wide(parent)) != 0 {
        im::GetWindowRect(nt_types::wide(parent), ptr::addr_of(&mut area));
    }
    let x = (area[0] + (area[2] - area[0] - ww) / 2).max(work[0]);
    let y = (area[1] + (area[3] - area[1] - wh) / 2).max(work[1]);
    im::SetWindowPos(h, 0, x, y, ww, wh, 0x14);
}

/// The main instruction's font: the dialog's, a third larger.
fn instruction_font(h: u64, st: St) {
    let c = im::GetDlgItem(h, i32::from(ID_INSTRUCTION));
    let font = im::SendMessageW(h, WM_GETFONT, 0, 0);
    if c == 0 || font == 0 {
        return;
    }
    let mut lf = LogFontW::default();
    if im::GetObjectW(font, size_of::<LogFontW>() as i32, ptr::addr_of(&mut lf)) == 0 {
        return;
    }
    lf.height = lf.height * 4 / 3;
    let big = im::CreateFontIndirectW(ptr::addr_of(&mut lf));
    if big != 0 {
        set!(st, font, big);
        im::SendMessageW(c, WM_SETFONT, big, 0);
    }
}

fn init(h: u64, st: St) {
    im::SetWindowLongPtrW(h, DWLP_USER, st.addr());
    let flags = get!(st, flags) as u32;
    let cfg = Cfg::new(get!(st, config));
    instruction_font(h, st);
    let icon = get!(st, icon);
    if icon != 0 {
        im::SendMessageW(im::GetDlgItem(h, i32::from(ID_ICON)), STM_SETICON, icon, 0);
    }
    // The default radio button: nDefaultRadioButton when it is one, else
    // the first unless TDF_NO_DEFAULT_RADIO_BUTTON (which leaves an
    // explicit default selected, as Wine 11.22 does; D434).
    let nr = get!(st, radios);
    let want = field!(cfg, TaskDialogConfig.default_radio_button).read() as u32;
    let default_radio = match radio_index(st, want).filter(|_| want != 0) {
        Some(i) => Some(i),
        None if flags & TDF_NO_DEFAULT_RADIO_BUTTON == 0 && nr != 0 => Some(0),
        None => None,
    };
    if let Some(i) = default_radio {
        select_radio(h, st, i, false);
    }
    if get!(st, has_verify) != 0 {
        set_verify(h, st, get!(st, verify) != 0, false);
    }
    if get!(st, cancel) == 0 {
        // No cancel: the close command is greyed (SC_CLOSE, MF_GRAYED).
        im::EnableMenuItem(im::GetSystemMenu(h, 0), 0xF060, 1);
    }
    layout(h, st);
    let def = BUTTON_BASE + get!(st, default_button) as u16;
    im::SendMessageW(h, DM_SETDEFID, u64::from(def), 0);
    im::SendMessageW(h, WM_NEXTDLGCTL, im::GetDlgItem(h, i32::from(def)), 1);
    set!(st, start, u64::from(im::GetTickCount()));
    if flags & TDF_CALLBACK_TIMER != 0 {
        im::SetTimer(h, TIMER_ID, 200, 0);
    }
    notify(h, st, TDN_DIALOG_CONSTRUCTED, 0, 0);
    notify(h, st, TDN_CREATED, 0, 0);
    // The default radio button announced after TDN_CREATED, as Wine 11.22
    // does (D434), unless the dialog ended or another one was chosen.
    if let Some(i) = default_radio {
        let id = radio_at(get!(st, radio_list), i).read();
        if get!(st, ended) == 0 && get!(st, radio) == id {
            notify(h, st, TDN_RADIO_BUTTON_CLICKED, id, 0);
        }
    }
}

/// TDM_SET_ELEMENT_TEXT and TDM_UPDATE_ELEMENT_TEXT: the element's new
/// text (a pointer or a string resource id); SET lays the dialog out again.
fn element_text(h: u64, st: St, element: u64, value: u64, relayout: bool) {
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
    let inst = field!(Cfg::new(get!(st, config)), TaskDialogConfig.hinstance).read();
    let (p, len) = text(nt_types::wide(inst), value);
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

fn message(h: u64, st: St, m: u32, wp: u64, lp: u64) -> bool {
    match m {
        TDM_CLICK_BUTTON => click(h, st, wp as u32),
        TDM_CLICK_RADIO_BUTTON => {
            if let Some(i) = radio_index(st, wp as u32) {
                select_radio(h, st, i, true);
            }
        }
        TDM_CLICK_VERIFICATION => {
            if get!(st, has_verify) != 0 {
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
                let inst = field!(Cfg::new(get!(st, config)), TaskDialogConfig.hinstance).read();
                let icon = icon_of(nt_types::wide(inst), lp, get!(st, flags) as u32 & TDF_USE_HICON_MAIN != 0);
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
extern "system" fn dialog_proc(h: SPtr, m: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if m == WM_INITDIALOG {
        init(h, St::new(lp));
        return 0;
    }
    let st = St::new(im::GetWindowLongPtrW(h, DWLP_USER));
    if st.is_null() {
        return 0;
    }
    match m {
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as u16;
            let code = (wp >> 16) & 0xFFFF;
            if id == IDCANCEL as u16 {
                // Escape, Alt+F4 and the close box.
                click(h, st, IDCANCEL);
            } else if (BUTTON_BASE..BUTTON_BASE + get!(st, buttons) as u16).contains(&id) {
                let list = get!(st, button_list);
                click(h, st, field!(entry(list, u64::from(id - BUTTON_BASE)), ButtonEntry.id).read() as u32);
            } else if (RADIO_BASE..RADIO_BASE + get!(st, radios) as u16).contains(&id) && code == BN_CLICKED {
                select_radio(h, st, u64::from(id - RADIO_BASE), true);
            } else if id == ID_VERIFY && code == BN_CLICKED {
                let on = im::SendMessageW(im::GetDlgItem(h, i32::from(ID_VERIFY)), BM_GETCHECK, 0, 0) != 0;
                set!(st, verify, u64::from(on));
                notify(h, st, TDN_VERIFICATION_CLICKED, u64::from(on), 0);
            }
            1
        }
        WM_TIMER if wp == TIMER_ID => {
            let now = im::GetTickCount();
            let elapsed = now.wrapping_sub(get!(st, start) as u32);
            if notify(h, st, TDN_TIMER, u64::from(elapsed), 0) == S_FALSE {
                set!(st, start, u64::from(now));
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
            let font = get!(st, font);
            if font != 0 {
                im::DeleteObject(font);
                set!(st, font, 0);
            }
            0
        }
        _ => u64::from(message(h, st, m, wp, lp)),
    }
}
