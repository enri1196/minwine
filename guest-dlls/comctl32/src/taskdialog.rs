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

use controls::theme::Rect;
use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut, wide_str};
use nt_types::abi::{self, NonClientMetricsW, TaskDialogButton, TaskDialogConfig};
use nt_types::{Ptr, SPtr};

use crate::ctl::*;
use crate::imports::{self as im, HeapBlock};
use crate::window::{DlgProc, callback};

const S_OK: u32 = 0;
const S_FALSE: u32 = 1;
const E_INVALIDARG: u32 = 0x8007_0057;
const E_OUTOFMEMORY: u32 = 0x8007_000E;
const E_FAIL: u32 = 0x8000_4005;
/// sizeof(TASKDIALOGCONFIG): 160 bytes in a 64-bit program (the structure is
/// packed to 1 byte).
const CONFIG_SIZE: u32 = size_of::<TaskDialogConfig>() as u32;

/// The program's TASKDIALOGCONFIG.
type Config = GuestPtr<TaskDialogConfig>;

/// A PFTASKDIALOGCALLBACK: the dialog, a [`Tdn`], what it is about, and the
/// program's own data.
type CallbackFn = extern "system" fn(Hwnd, u32, WParam, LParam, SPtr) -> u32;

// TDF_* flags.
const TDF_ENABLE_HYPERLINKS: u32 = 0x1;
const TDF_USE_HICON_MAIN: u32 = 0x2;
const TDF_ALLOW_DIALOG_CANCELLATION: u32 = 0x8;
/// TDF_USE_COMMAND_LINKS and TDF_USE_COMMAND_LINKS_NO_ICON.
const TDF_COMMAND_LINKS: u32 = 0x10 | 0x20;
const TDF_EXPANDED_BY_DEFAULT: u32 = 0x80;
const TDF_VERIFICATION_FLAG_CHECKED: u32 = 0x100;
const TDF_SHOW_PROGRESS_BAR: u32 = 0x200;
const TDF_SHOW_MARQUEE_PROGRESS_BAR: u32 = 0x400;
const TDF_CALLBACK_TIMER: u32 = 0x800;
const TDF_POSITION_RELATIVE_TO_WINDOW: u32 = 0x1000;
const TDF_NO_DEFAULT_RADIO_BUTTON: u32 = 0x4000;
const TDF_CAN_BE_MINIMIZED: u32 = 0x8000;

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
const BN_CLICKED: u16 = 0;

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
const TIMER_ID: u32 = 0x7D01;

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
/// SWP_NOZORDER | SWP_NOACTIVATE.
const PLACE: u32 = 0x4 | 0x10;

/// A notification to the callback, `TDN_*`.
#[derive(Clone, Copy)]
enum Tdn {
    Created = 0,
    ButtonClicked = 2,
    Timer = 4,
    Destroyed = 5,
    RadioButtonClicked = 6,
    DialogConstructed = 7,
    VerificationClicked = 8,
    Help = 9,
}

/// A common button, in their order: its `TDCBF_*` flag, id and label.
struct Common {
    flag: u32,
    id: u32,
    label: [u16; 8],
}

impl Common {
    const fn new(flag: u32, id: u32, label: &str) -> Common {
        let (mut units, mut i) = ([0; 8], 0);
        while i < label.len() {
            units[i] = label.as_bytes()[i] as u16;
            i += 1;
        }
        Common { flag, id, label: units }
    }
}

static COMMON: [Common; 6] = [
    Common::new(0x1, IDOK, "OK"),
    Common::new(0x2, 6, "&Yes"),
    Common::new(0x4, 7, "&No"),
    Common::new(0x10, 4, "&Retry"),
    Common::new(0x8, IDCANCEL, "Cancel"),
    Common::new(0x20, 8, "&Close"),
];

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// A push button of the dialog: an item of the button list, comctl32's
    /// own block.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(crate) struct ButtonEntry {
        /// The id the dialog ends with.
        id: Slot<u32> = 0,
        /// The label (the program's string, a string resource or ours), and
        /// its length: a string resource has no NUL.
        text: Slot<GuestPtr<u16>> = 8,
        len: Slot<usize> = 16,
    }
}

impl ButtonEntry {
    fn new(id: u32, label: GuestSlice<u16>) -> ButtonEntry {
        ButtonEntry { id: Slot::new(id), text: Slot::new(label.ptr()), len: Slot::new(label.len()) }
    }

    fn label(&self) -> GuestSlice<u16> {
        GuestSlice::new(self.text.get(), self.len.get())
    }
}

nt_types::abi_struct! {
    #[layout(size = 128, no_padding)]
    /// The dialog's state, on TaskDialogIndirect's stack; the dialog procedure
    /// reaches it through DWLP_USER. It is reached through `GuestPtr`
    /// projections and each field is read again where it is used (D688 rule
    /// 1): the program's callback runs while the dialog does, and the TDM_*
    /// messages it sends back change the state.
    #[repr(C)]
    struct TaskState {
        config: Slot<Config> = 0,
        /// `TDF_*`.
        flags: Slot<u32> = 8,
        /// Push buttons: count, and a block of [`ButtonEntry`]s.
        buttons: Slot<usize> = 16,
        button_list: Slot<GuestPtr<ButtonEntry>> = 24,
        /// Radio buttons: count, and a block of their ids.
        radios: Slot<usize> = 32,
        radio_list: Slot<GuestPtr<u64>> = 40,
        /// The id of the radio button that is selected, or 0.
        radio: Slot<u32> = 48,
        verify: Slot<bool> = 56,
        /// The id of the button the dialog ended with, once it has `ended`.
        result: Slot<u32> = 64,
        /// The tick count that TDN_TIMER counts from.
        start: Slot<u32> = 72,
        /// The main instruction's font, the dialog's own.
        font: Slot<HFont> = 80,
        /// The dialog may be cancelled.
        cancel: Slot<bool> = 88,
        icon: Slot<HIcon> = 96,
        /// The default push button's index.
        default_button: Slot<usize> = 104,
        has_verify: Slot<bool> = 112,
        ended: Slot<bool> = 120,
    }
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

/// A string argument: a pointer, or a resource id of `module`'s string table.
/// A string resource ends without a NUL.
fn string(module: HModule, p: Ptr) -> GuestSlice<u16> {
    const NONE: GuestSlice<u16> = GuestSlice::new(GuestPtr::null(), 0);
    if p > 0xFFFF {
        return wide_str(GuestPtr::new(nt_types::wide(p)));
    }
    if p == 0 || module.is_null() {
        return NONE;
    }
    // Asked with no room, it gives the resource's address.
    let mut at = GuestPtr::<u16>::null();
    let n = im::LoadStringW(module, nt_types::wide(p) as u32, GuestPtr::of(&mut at).cast(), 0);
    if n <= 0 || at.is_null() { NONE } else { GuestSlice::new(at, n as usize) }
}

/// A dialog template being written, by unit.
struct Template {
    block: HeapBlock,
    /// The room in it, and how much is written.
    units: GuestSlice<u16>,
    len: usize,
}

impl Template {
    fn new(room: usize) -> Option<Template> {
        let block = HeapBlock::new_zeroed(2 * room as u64)?;
        let units = GuestSlice::new(GuestPtr::new(block.addr()), room);
        Some(Template { block, units, len: 0 })
    }

    fn word(&mut self, v: u16) {
        if self.len < self.units.len() {
            self.units.set(self.len, v);
            self.len += 1;
        }
    }

    fn words(&mut self, all: &[u16]) {
        all.iter().for_each(|&v| self.word(v));
    }

    fn dword(&mut self, v: u32) {
        self.words(&[v as u16, (v >> 16) as u16]);
    }

    /// `s`, then a NUL; hyperlink markup (`<a ...>`, `</a>`) left out when
    /// `strip`.
    fn text(&mut self, s: GuestSlice<u16>, strip: bool) {
        let at = |i: usize| if i < s.len() { s.get(i) } else { 0 };
        let lower = |c: u16| c | 0x20;
        let mut i = 0;
        while i < s.len() {
            let c = at(i);
            if strip && c == u16::from(b'<') {
                let open = lower(at(i + 1)) == u16::from(b'a') && matches!(at(i + 2), 0x20 | 0x3E);
                let close = at(i + 1) == u16::from(b'/') && lower(at(i + 2)) == u16::from(b'a') && at(i + 3) == 0x3E;
                if open || close {
                    while i < s.len() && at(i) != 0x3E {
                        i += 1;
                    }
                    i += 1;
                    continue;
                }
            }
            self.word(c);
            i += 1;
        }
        self.word(0);
    }

    /// A DLGITEMTEMPLATE of `class`; its text follows.
    fn item(&mut self, style: u32, id: u16, class: u16) {
        if !self.len.is_multiple_of(2) {
            self.word(0);
        }
        self.dword(WS_CHILD_VISIBLE | style);
        self.dword(0);
        self.words(&[0; 4]);
        self.words(&[id, 0xFFFF, class]);
    }

    /// The same with its text, and no creation data.
    fn text_item(&mut self, style: u32, id: u16, class: u16, text: GuestSlice<u16>, strip: bool) {
        self.item(style, id, class);
        self.text(text, strip);
        self.word(0);
    }
}

/// NONCLIENTMETRICSW's lfMessageFont in points at the system DPI, and its
/// face; Segoe UI 9 if unanswered.
fn message_font() -> (u16, [u16; 33]) {
    let size = size_of::<NonClientMetricsW>() as u32;
    let mut metrics = NonClientMetricsW { cb_size: size, ..NonClientMetricsW::default() };
    let mut face = [0u16; 33];
    // SPI_GETNONCLIENTMETRICS.
    if im::SystemParametersInfoW(0x29, size, GuestPtr::of(&mut metrics).cast(), 0) != 0 {
        let font = metrics.message_font;
        face[..32].copy_from_slice(&font.face_name);
        let dpi = im::GetDpiForSystem().max(1) as i32;
        if face[0] != 0 && font.height != 0 {
            let points = controls::dialog::mul_div(font.height.abs(), 72, dpi);
            return (points.clamp(1, 72) as u16, face);
        }
    }
    for (to, c) in face.iter_mut().zip("Segoe UI".encode_utf16()) {
        *to = c;
    }
    (9, face)
}

// ------------------------------------------------------------ the call

/// An icon member or TDM_UPDATE_ICON's value: a handle under
/// TDF_USE_HICON_MAIN, a TD_*_ICON (one of the system icons), a resource of
/// `module`, or a system icon.
fn icon(module: HModule, v: Ptr, handle: bool) -> HIcon {
    if v == 0 || handle {
        return HIcon::from_wide(nt_types::wide(v));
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
    match system {
        Some(id) => im::LoadIconW(HModule::NULL, GuestPtr::new(id)),
        None => im::LoadIconW(module, GuestPtr::new(nt_types::wide(v))),
    }
}

/// `HRESULT TaskDialogIndirect(const TASKDIALOGCONFIG *pTaskConfig, int
/// *pnButton, int *pnRadioButton, BOOL *pfVerificationFlagChecked)`: the
/// button, radio button and check box state the dialog ended with. A NULL
/// configuration, a size other than TASKDIALOGCONFIG's, or buttons named
/// with no array is E_INVALIDARG.
pub extern "system" fn TaskDialogIndirect(
    config: GuestPtr<TaskDialogConfig>,
    button_out: GuestPtr<u32>,
    radio_out: GuestPtr<u32>,
    verify_out: GuestPtr<u32>,
) -> u32 {
    if config.is_null() || field!(config, TaskDialogConfig.cb_size).read() != CONFIG_SIZE {
        return E_INVALIDARG;
    }
    let c = config.read();
    let flags = c.flags;
    let has = |bits: u32| flags & bits != 0;
    let (nb, nr) = (c.c_buttons, c.c_radio_buttons);
    if (nb != 0 && c.buttons == 0) || (nr != 0 && c.radio_buttons == 0) || nb > MAX_ITEMS || nr > MAX_ITEMS {
        return E_INVALIDARG;
    }
    // The program's own buttons, packed.
    let customs = GuestSlice::<TaskDialogButton>::new(GuestPtr::new(nt_types::wide(c.buttons)), nb as usize);
    let radios = GuestSlice::<TaskDialogButton>::new(GuestPtr::new(nt_types::wide(c.radio_buttons)), nr as usize);
    if has(TDF_SHOW_PROGRESS_BAR | TDF_SHOW_MARQUEE_PROGRESS_BAR) {
        not_built(0x1, b"the progress bar");
    }
    if has(TDF_ENABLE_HYPERLINKS) {
        not_built(0x2, b"hyperlinks (shown as plain text)");
    }
    if c.expanded_information != 0 && !has(TDF_EXPANDED_BY_DEFAULT) {
        not_built(0x4, b"the expando button (the expanded information shows)");
    }
    if c.footer_icon != 0 {
        not_built(0x10, b"the footer icon");
    }
    let strip = has(TDF_ENABLE_HYPERLINKS);
    let module = HModule::from_wide(nt_types::wide(c.hinstance));

    // The push buttons, custom ones first; OK when there is none.
    let commons = if nb == 0 && COMMON.iter().all(|b| c.common_buttons & b.flag == 0) {
        COMMON[0].flag
    } else {
        c.common_buttons
    };
    let commons = COMMON.iter().filter(|b| commons & b.flag != 0);
    let total = customs.len() + commons.clone().count();
    let (Some(buttons_block), Some(radios_block)) = (
        HeapBlock::new_zeroed((size_of::<ButtonEntry>() * total) as u64),
        HeapBlock::new_zeroed((size_of::<u64>() * radios.len().max(1)) as u64),
    ) else {
        return E_OUTOFMEMORY;
    };
    let buttons = GuestSlice::<ButtonEntry>::new(GuestPtr::new(buttons_block.addr()), total);
    let radio_ids = GuestSlice::<u64>::new(GuestPtr::new(radios_block.addr()), radios.len());
    let own = customs.iter().map(|b| {
        let mut label = string(module, b.button_text);
        if has(TDF_COMMAND_LINKS) {
            // A command link's first line is its label here.
            let line = label.iter().position(|u| u == 0x0A).unwrap_or(label.len());
            label = GuestSlice::new(label.ptr(), line);
        }
        ButtonEntry::new(b.button_id as u32, label)
    });
    let commons = commons.map(|b| ButtonEntry::new(b.id, wide_str(start_of(&b.label))));
    own.chain(commons).enumerate().for_each(|(i, entry)| buttons.set(i, entry));
    radios.iter().enumerate().for_each(|(i, b)| radio_ids.set(i, u64::from(b.button_id as u32)));
    let cancel = has(TDF_ALLOW_DIALOG_CANCELLATION) || buttons.iter().any(|b| b.id.get() == IDCANCEL);
    // nDefaultButton when it is one, else the first.
    let want = c.default_button as u32;
    let default_button = buttons.iter().position(|b| want != 0 && b.id.get() == want).unwrap_or(0);

    // The template.
    let title = string(module, c.window_title);
    let texts = [
        (ID_INSTRUCTION, string(module, c.main_instruction)),
        (ID_CONTENT, string(module, c.content)),
        (ID_EXPANDED, string(module, c.expanded_information)),
    ];
    let footer = string(module, c.footer);
    let verification = string(module, c.verification_text);
    let has_verify = !verification.is_empty();
    let icon = icon(module, c.main_icon, has(TDF_USE_HICON_MAIN));
    let radio_label = |b: TaskDialogButton| string(module, b.button_text);
    let room = 256
        + title.len()
        + texts.iter().map(|(_, s)| s.len()).sum::<usize>()
        + footer.len()
        + verification.len()
        + buttons.iter().map(|b| b.label().len()).sum::<usize>()
        + radios.iter().map(|b| radio_label(b).len()).sum::<usize>()
        + 16 * (total + radios.len() + 8);
    let Some(mut template) = Template::new(room) else { return E_OUTOFMEMORY };
    template.dword(DIALOG_STYLE | if has(TDF_CAN_BE_MINIMIZED) { WS_MINIMIZEBOX } else { 0 });
    template.dword(0);
    let items = usize::from(!icon.is_null())
        + texts.iter().filter(|(_, s)| !s.is_empty()).count()
        + radios.len()
        + usize::from(has_verify)
        + total
        + usize::from(!footer.is_empty());
    template.word(items as u16);
    // Its place, no menu and the dialog class.
    template.words(&[0; 6]);
    // The caption: the title, else the program's file name.
    if title.is_empty() {
        let mut path = [0u16; 260];
        let n = im::GetModuleFileNameW(HModule::NULL, start_of_mut(&mut path), 260) as usize;
        let name = path[..n].iter().rposition(|&c| c == u16::from(b'\\') || c == u16::from(b'/')).map_or(0, |i| i + 1);
        template.text(GuestSlice::new(start_of(&path[name..]), n - name), false);
    } else {
        template.text(title, false);
    }
    let (points, face) = message_font();
    template.word(points);
    template.text(wide_str(start_of(&face)), false);
    if !icon.is_null() {
        template.item(SS_ICON, ID_ICON, CLASS_STATIC);
        template.words(&[0; 2]);
    }
    for (id, text) in texts {
        if !text.is_empty() {
            template.text_item(SS_NOPREFIX, id, CLASS_STATIC, text, strip);
        }
    }
    // The first of a kind begins a group.
    let group = |i: usize| if i == 0 { WS_GROUP } else { 0 };
    for (i, b) in radios.iter().enumerate() {
        let style = WS_TABSTOP | BS_AUTORADIOBUTTON | group(i);
        template.text_item(style, RADIO_BASE + i as u16, CLASS_BUTTON, radio_label(b), false);
    }
    if has_verify {
        let style = WS_TABSTOP | WS_GROUP | BS_AUTOCHECKBOX;
        template.text_item(style, ID_VERIFY, CLASS_BUTTON, verification, false);
    }
    for (i, b) in buttons.iter().enumerate() {
        let style = WS_TABSTOP | group(i) | if i == default_button { BS_DEFPUSHBUTTON } else { 0 };
        template.text_item(style, BUTTON_BASE + i as u16, CLASS_BUTTON, b.label(), false);
    }
    if !footer.is_empty() {
        template.text_item(SS_NOPREFIX | WS_GROUP, ID_FOOTER, CLASS_STATIC, footer, strip);
    }

    let mut state = TaskState {
        config: Slot::new(config),
        flags: Slot::new(flags),
        buttons: Slot::new(total),
        button_list: Slot::new(buttons.ptr()),
        radios: Slot::new(radios.len()),
        radio_list: Slot::new(radio_ids.ptr()),
        radio: Slot::new(0),
        verify: Slot::new(has_verify && has(TDF_VERIFICATION_FLAG_CHECKED)),
        result: Slot::new(0),
        start: Slot::new(0),
        font: Slot::new(HFont::NULL),
        cancel: Slot::new(cancel),
        icon: Slot::new(icon),
        default_button: Slot::new(default_button),
        has_verify: Slot::new(has_verify),
        ended: Slot::new(false),
    };
    // Reached only through `state` from here on: the dialog procedure changes
    // it while the dialog runs.
    let state = GuestPtr::of(&mut state);
    let parent = Hwnd::new(c.hwnd_parent);
    let at = GuestPtr::new(template.block.addr());
    let answer = im::DialogBoxIndirectParamW(module, at, parent, DlgProc::ours(dialog_proc), LParam::at(state));
    let error = ptr::last_error();
    drop((template, buttons_block, radios_block));
    if answer == SPtr::MAX {
        return match error {
            0 => E_FAIL,
            e => 0x8007_0000 | (e & 0xFFFF),
        };
    }
    // A dialog ended by someone else's EndDialog answers its value.
    let ended = field!(state, TaskState.ended).get();
    let button = if ended { field!(state, TaskState.result).get() } else { answer as u32 };
    if !button_out.is_null() {
        button_out.write(button);
    }
    if !radio_out.is_null() {
        radio_out.write(field!(state, TaskState.radio).get());
    }
    if !verify_out.is_null() {
        verify_out.write(field!(state, TaskState.verify).get().into());
    }
    S_OK
}

/// `HRESULT TaskDialog(HWND hwndOwner, HINSTANCE hInstance, PCWSTR
/// pszWindowTitle, PCWSTR pszMainInstruction, PCWSTR pszContent,
/// TASKDIALOG_COMMON_BUTTON_FLAGS dwCommonButtons, PCWSTR pszIcon, int
/// *pnButton)`: TaskDialogIndirect with those members.
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TaskDialog(
    owner: Hwnd,
    module: HModule,
    title: GuestPtr<u16>,
    instruction: GuestPtr<u16>,
    content: GuestPtr<u16>,
    common_buttons: u32,
    icon: GuestPtr<u16>,
    button_out: GuestPtr<u32>,
) -> u32 {
    let mut config = TaskDialogConfig {
        cb_size: CONFIG_SIZE,
        hwnd_parent: owner.raw(),
        hinstance: nt_types::narrow(module.wide()),
        common_buttons,
        window_title: title.arg(),
        main_icon: icon.arg(),
        main_instruction: instruction.arg(),
        content: content.arg(),
        ..TaskDialogConfig::default()
    };
    TaskDialogIndirect(GuestPtr::of(&mut config), button_out, GuestPtr::null(), GuestPtr::null())
}

// ------------------------------------------------------------ the dialog

/// A task dialog that runs: its window and its state.
#[derive(Clone, Copy)]
struct Dialog {
    window: Hwnd,
    block: GuestPtr<TaskState>,
}

impl Dialog {
    /// The one whose window it is, once WM_INITDIALOG came.
    fn of(window: Hwnd) -> Option<Dialog> {
        let block = GuestPtr::new(im::GetWindowLongPtrW(window, DWLP_USER));
        (!block.is_null()).then_some(Dialog { window, block })
    }

    fn config(self) -> Config {
        get!(self, TaskState.config)
    }

    /// Has it any of these `TDF_*`?
    fn has(self, flags: u32) -> bool {
        get!(self, TaskState.flags) & flags != 0
    }

    /// The program's hInstance.
    fn module(self) -> HModule {
        HModule::from_wide(nt_types::wide(field!(self.config(), TaskDialogConfig.hinstance).read()))
    }

    fn buttons(self) -> GuestSlice<ButtonEntry> {
        GuestSlice::new(get!(self, TaskState.button_list), get!(self, TaskState.buttons))
    }

    /// The radio buttons' ids.
    fn radios(self) -> GuestSlice<u64> {
        GuestSlice::new(get!(self, TaskState.radio_list), get!(self, TaskState.radios))
    }

    fn button_index(self, id: u32) -> Option<usize> {
        self.buttons().iter().position(|b| b.id.get() == id)
    }

    fn radio_index(self, id: u32) -> Option<usize> {
        self.radios().iter().position(|r| r as u32 == id)
    }

    /// The control `id`, NULL when the dialog has none.
    fn item(self, id: u16) -> Hwnd {
        im::GetDlgItem(self.window, id.into())
    }

    fn button(self, i: usize) -> Hwnd {
        self.item(BUTTON_BASE + i as u16)
    }

    fn radio(self, i: usize) -> Hwnd {
        self.item(RADIO_BASE + i as u16)
    }

    fn focus_on(self, item: Hwnd) {
        self.window.send(WM_NEXTDLGCTL, WParam::window(item), LParam::number(1));
    }

    /// Tell the program's callback, if it has one; its answer.
    fn notify(self, code: Tdn, about: u32) -> u32 {
        let config = self.config();
        let Some(callback) = callback::<CallbackFn>(field!(config, TaskDialogConfig.callback).read()) else {
            return S_OK;
        };
        let data = field!(config, TaskDialogConfig.callback_data).read();
        callback.call((self.window, code as u32, WParam::number(about.into()), LParam::ZERO, data))
    }

    fn end(self, id: u32) {
        if field!(self.block, TaskState.ended).swap(true) {
            return;
        }
        set!(self, TaskState.result, id);
        self.window.kill_timer(TIMER_ID);
        im::EndDialog(self.window, id.into());
    }

    /// A button pressed (by the user or TDM_CLICK_BUTTON): TDN_BUTTON_CLICKED,
    /// then the end unless the callback answers S_FALSE. IDCANCEL counts when
    /// the dialog may be cancelled; another id that is no button of the
    /// dialog, or a disabled button, does nothing.
    fn click(self, id: u32) {
        let known = match self.button_index(id) {
            Some(i) => self.button(i).is_enabled(),
            None => id == IDCANCEL && get!(self, TaskState.cancel),
        };
        if known && !get!(self, TaskState.ended) && self.notify(Tdn::ButtonClicked, id) != S_FALSE {
            self.end(id);
        }
    }

    /// Select radio button `i`; its id.
    fn select_radio(self, i: usize) -> u32 {
        for j in 0..self.radios().len() {
            self.radio(j).send(BM_SETCHECK, WParam::number((j == i).into()), LParam::ZERO);
        }
        let id = self.radios().get(i) as u32;
        set!(self, TaskState.radio, id);
        id
    }

    fn click_radio(self, i: usize) {
        let id = self.select_radio(i);
        self.notify(Tdn::RadioButtonClicked, id);
    }

    fn set_verify(self, on: bool) {
        self.item(ID_VERIFY).send(BM_SETCHECK, WParam::number(on.into()), LParam::ZERO);
        set!(self, TaskState.verify, on);
    }

    /// Lay the dialog out from its controls' text: icon and texts at the top,
    /// radio buttons, the check box, the buttons right-aligned in a row (or
    /// command links one a row), the footer; the window centred on the parent
    /// (TDF_POSITION_RELATIVE_TO_WINDOW) or the work area.
    fn layout(self) {
        const MARGIN: i32 = 12;
        const GAP: i32 = 8;
        let config = self.config();
        let links = self.has(TDF_COMMAND_LINKS);
        let dc = self.window.dc();
        let font = dc.select(font_of(self.window));
        let line = match dc.metrics().height {
            0 => 16,
            height => height,
        };
        let mut work = abi::Rect::default();
        // SPI_GETWORKAREA.
        im::SystemParametersInfoW(0x30, 0, GuestPtr::of(&mut work).cast(), 0);
        let work = from_abi(work);
        let icon = if get!(self, TaskState.icon).is_null() { 0 } else { 32 };
        let text_x = MARGIN + if icon != 0 { icon + MARGIN } else { 0 };
        // The buttons' widths.
        let n = self.buttons().len();
        let mut widths = [75i32; 64];
        let mut row_w = 0;
        for i in 0..n {
            let w = (text_extent(*dc, self.button(i), 10_000).natural + 24).max(75);
            if let Some(kept) = widths.get_mut(i) {
                *kept = w;
            }
            row_w += w + if i > 0 { 6 } else { 0 };
        }
        let texts = [ID_INSTRUCTION, ID_CONTENT, ID_EXPANDED];
        // The text width: cxWidth (dialog units) when given, else the widest
        // line, from 260 to 460 pixels (within three fifths of the work area).
        let max_w = (work.width() * 3 / 5).clamp(260, 460);
        let given = field!(config, TaskDialogConfig.cx_width).read() as i32;
        let mut text_w = if given > 0 {
            let mut r = abi::Rect { right: given, ..abi::Rect::default() };
            im::MapDialogRect(self.window, GuestPtr::of(&mut r));
            r.right - text_x
        } else {
            let natural = texts.iter().map(|&id| text_extent(*dc, self.item(id), max_w).natural).max().unwrap_or(0);
            natural.clamp(260, max_w)
        };
        if !links {
            text_w = text_w.max(row_w + 2 * MARGIN - text_x);
        }
        let client_w = text_x + text_w + MARGIN;
        let place = |item: Hwnd, x: i32, y: i32, w: i32, h: i32| {
            if !item.is_null() {
                item.place(Hwnd::NULL, Rect { l: x, t: y, r: x + w, b: y + h }, PLACE);
            }
        };
        let mut y = MARGIN;
        if icon != 0 {
            place(self.item(ID_ICON), MARGIN, MARGIN, icon, icon);
        }
        for id in texts {
            let item = self.item(id);
            if !item.is_null() {
                let height = text_extent(*dc, item, text_w).height.max(line);
                place(item, text_x, y, text_w, height);
                y += height + GAP;
            }
        }
        y = y.max(MARGIN + icon + GAP);
        for i in 0..self.radios().len() {
            place(self.radio(i), text_x, y, text_w, line + 4);
            y += line + 6;
        }
        let button_h = line + 10;
        if links {
            for i in 0..n {
                place(self.button(i), text_x, y, text_w, button_h + 6);
                y += button_h + 10;
            }
        }
        y += GAP / 2;
        if get!(self, TaskState.has_verify) {
            place(self.item(ID_VERIFY), MARGIN, y, client_w - 2 * MARGIN, line + 4);
            y += line + 4 + GAP;
        }
        if !links {
            let mut x = client_w - MARGIN - row_w;
            for i in 0..n {
                let w = widths.get(i).copied().unwrap_or(75);
                place(self.button(i), x, y, w, button_h);
                x += w + 6;
            }
            y += button_h + MARGIN;
        }
        let footer = self.item(ID_FOOTER);
        if !footer.is_null() {
            let height = text_extent(*dc, footer, client_w - 2 * MARGIN).height.max(line);
            place(footer, MARGIN, y, client_w - 2 * MARGIN, height);
            y += height + MARGIN;
        }
        drop((font, dc));
        let size = self.window.window_size(Rect { l: 0, t: 0, r: client_w, b: y });
        let parent = Hwnd::new(field!(config, TaskDialogConfig.hwnd_parent).read());
        let relative = self.has(TDF_POSITION_RELATIVE_TO_WINDOW) && !parent.is_null() && parent.is_visible();
        let area = if relative { parent.bounds() } else { work };
        let x = (area.l + (area.width() - size.width()) / 2).max(work.l);
        let y = (area.t + (area.height() - size.height()) / 2).max(work.t);
        place(self.window, x, y, size.width(), size.height());
    }

    /// The main instruction's font: the dialog's, a third larger.
    fn instruction_font(self) {
        let item = self.item(ID_INSTRUCTION);
        let font = font_of(self.window);
        if item.is_null() || font.is_null() {
            return;
        }
        let Some(mut lf) = font.logfont() else { return };
        lf.height = lf.height * 4 / 3;
        let big = HFont::like(lf);
        if !big.is_null() {
            set!(self, TaskState.font, big);
            item.send(WM_SETFONT, WParam::number(big.wide()), LParam::ZERO);
        }
    }

    fn show_icon(self, icon: HIcon) {
        let item = self.item(ID_ICON);
        if !item.is_null() {
            item.send(STM_SETICON, WParam::number(icon.wide()), LParam::ZERO);
        }
    }

    /// WM_INITDIALOG.
    fn init(self) {
        im::SetWindowLongPtrW(self.window, DWLP_USER, self.block.addr());
        self.instruction_font();
        let icon = get!(self, TaskState.icon);
        if !icon.is_null() {
            self.show_icon(icon);
        }
        // The default radio button: nDefaultRadioButton when it is one, else
        // the first unless TDF_NO_DEFAULT_RADIO_BUTTON (which leaves an
        // explicit default selected, as Wine 11.22 does; D434).
        let want = field!(self.config(), TaskDialogConfig.default_radio_button).read() as u32;
        let first = !self.has(TDF_NO_DEFAULT_RADIO_BUTTON) && !self.radios().is_empty();
        let chosen = self.radio_index(want).filter(|_| want != 0).or(first.then_some(0));
        let chosen = chosen.map(|i| self.select_radio(i));
        if get!(self, TaskState.has_verify) {
            self.set_verify(get!(self, TaskState.verify));
        }
        if !get!(self, TaskState.cancel) {
            // No cancel: the close command is greyed (SC_CLOSE, MF_GRAYED).
            im::EnableMenuItem(im::GetSystemMenu(self.window, 0), 0xF060, 1);
        }
        self.layout();
        let default = BUTTON_BASE + get!(self, TaskState.default_button) as u16;
        self.window.send(DM_SETDEFID, WParam::number(default.into()), LParam::ZERO);
        self.focus_on(self.item(default));
        set!(self, TaskState.start, im::GetTickCount());
        if self.has(TDF_CALLBACK_TIMER) {
            self.window.set_timer(TIMER_ID, 200);
        }
        self.notify(Tdn::DialogConstructed, 0);
        self.notify(Tdn::Created, 0);
        // The default radio button announced after TDN_CREATED, as Wine 11.22
        // does (D434), unless the dialog ended or another one was chosen.
        if let Some(id) = chosen
            && !get!(self, TaskState.ended)
            && get!(self, TaskState.radio) == id
        {
            self.notify(Tdn::RadioButtonClicked, id);
        }
    }

    /// TDM_SET_ELEMENT_TEXT and TDM_UPDATE_ELEMENT_TEXT: the element's new
    /// text (a pointer or a string resource id); whether it has the element.
    fn set_element(self, element: WParam, text: LParam) -> bool {
        let id = match element.wide() {
            0 => ID_CONTENT,
            1 => ID_EXPANDED,
            2 => ID_FOOTER,
            3 => ID_INSTRUCTION,
            _ => return false,
        };
        let item = self.item(id);
        if item.is_null() {
            return false;
        }
        let Some(text) = HeapBlock::from_units(string(self.module(), text.raw()).iter()) else { return false };
        item.send(WM_SETTEXT, WParam::ZERO, LParam::at(GuestPtr::<u16>::new(text.addr())));
        true
    }

    /// One of the `TDM_*` messages; false for another.
    fn told(self, m: Message) -> bool {
        let Message { wp, lp, .. } = m;
        match m.id {
            TDM_CLICK_BUTTON => self.click(wp.uint()),
            TDM_CLICK_RADIO_BUTTON => {
                if let Some(i) = self.radio_index(wp.uint()) {
                    self.click_radio(i);
                }
            }
            TDM_CLICK_VERIFICATION => {
                if get!(self, TaskState.has_verify) {
                    let on = !wp.is_zero();
                    self.set_verify(on);
                    self.notify(Tdn::VerificationClicked, on.into());
                    if !lp.is_zero() {
                        self.focus_on(self.item(ID_VERIFY));
                    }
                }
            }
            TDM_ENABLE_BUTTON => {
                if let Some(i) = self.button_index(wp.uint()) {
                    self.button(i).enable(!lp.is_zero());
                }
            }
            TDM_ENABLE_RADIO_BUTTON => {
                if let Some(i) = self.radio_index(wp.uint()) {
                    self.radio(i).enable(!lp.is_zero());
                }
            }
            TDM_SET_ELEMENT_TEXT => {
                if self.set_element(wp, lp) {
                    self.layout();
                    self.window.redraw();
                }
            }
            TDM_UPDATE_ELEMENT_TEXT => {
                self.set_element(wp, lp);
            }
            // TDIE_ICON_MAIN.
            TDM_UPDATE_ICON if wp.is_zero() => {
                self.show_icon(icon(self.module(), lp.raw(), self.has(TDF_USE_HICON_MAIN)));
            }
            TDM_UPDATE_ICON => not_built(0x10, b"the footer icon"),
            TDM_NAVIGATE_PAGE => not_built(0x8, b"page navigation (TDM_NAVIGATE_PAGE)"),
            TDM_SET_MARQUEE_PROGRESS_BAR..=TDM_SET_PROGRESS_BAR_MARQUEE => not_built(0x1, b"the progress bar"),
            TDM_SET_BUTTON_ELEVATION_REQUIRED_STATE => not_built(0x20, b"the shield icon"),
            _ => return false,
        }
        im::SetWindowLongPtrW(self.window, DWLP_MSGRESULT, 0);
        true
    }

    /// WM_COMMAND of the control `id`.
    fn command(self, id: u16, code: u16) {
        let button = id.checked_sub(BUTTON_BASE).map(usize::from).filter(|&i| i < self.buttons().len());
        let radio = id.checked_sub(RADIO_BASE).map(usize::from).filter(|&i| i < self.radios().len());
        if u32::from(id) == IDCANCEL {
            // Escape, Alt+F4 and the close box.
            self.click(IDCANCEL);
        } else if let Some(i) = button {
            self.click(self.buttons().get(i).id.get());
        } else if let Some(i) = radio.filter(|_| code == BN_CLICKED) {
            self.click_radio(i);
        } else if id == ID_VERIFY && code == BN_CLICKED {
            let on = !self.item(ID_VERIFY).ask(BM_GETCHECK).is_zero();
            set!(self, TaskState.verify, on);
            self.notify(Tdn::VerificationClicked, on.into());
        }
    }
}

/// The font a window draws with.
fn font_of(window: Hwnd) -> HFont {
    HFont::from_wide(window.ask(WM_GETFONT).wide())
}

/// How much room a text needs.
#[derive(Default)]
struct Extent {
    /// Its height, word-wrapped at the width asked.
    height: i32,
    /// The width of its longest line.
    natural: i32,
}

/// The room a control's text needs in its font, at most `width` wide.
fn text_extent(dc: HDc, item: Hwnd, width: i32) -> Extent {
    if item.is_null() {
        return Extent::default();
    }
    let len = item.ask(WM_GETTEXTLENGTH).wide();
    let Some(text) = HeapBlock::new_zeroed(2 * len + 2) else { return Extent::default() };
    item.send(WM_GETTEXT, WParam::number(len + 1), LParam::at(GuestPtr::<u16>::new(text.addr())));
    let text = Text::kept(text);
    let _font = dc.select(font_of(item));
    let room = |r: i32, format: u32| dc.draw_text(Rect { l: 0, t: 0, r, b: 0 }, text.chars(), format).0;
    // DT_CALCRECT | DT_WORDBREAK | DT_EXPANDTABS | DT_NOPREFIX.
    let wrapped = room(width, 0x400 | 0x10 | 0x40 | 0x800);
    // DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX.
    let line = room(0, 0x400 | 0x20 | 0x800);
    Extent { height: wrapped.height(), natural: line.width() }
}

/// The task dialog's dialog procedure.
extern "system" fn dialog_proc(window: Hwnd, id: u32, wp: WParam, lp: LParam) -> Ptr {
    const DONE: Ptr = 1;
    if id == WM_INITDIALOG {
        Dialog { window, block: lp.ptr() }.init();
        return 0;
    }
    let Some(d) = Dialog::of(window) else { return 0 };
    match id {
        WM_COMMAND => {
            d.command(wp.low(), wp.high());
            DONE
        }
        WM_TIMER if wp.wide() == u64::from(TIMER_ID) => {
            let now = im::GetTickCount();
            if d.notify(Tdn::Timer, now.wrapping_sub(get!(d, TaskState.start))) == S_FALSE {
                set!(d, TaskState.start, now);
            }
            DONE
        }
        WM_HELP => {
            d.notify(Tdn::Help, 0);
            DONE
        }
        WM_CTLCOLORSTATIC if lp == LParam::window(d.item(ID_INSTRUCTION)) => {
            // The main instruction in blue (RGB(0, 51, 153)).
            let dc = HDc::from_wide(wp.wide());
            im::SetTextColor(dc, 0x0099_3300);
            im::SetBkMode(dc, TRANSPARENT);
            im::GetSysColorBrush(COLOR_BTNFACE).raw()
        }
        WM_DESTROY => {
            window.kill_timer(TIMER_ID);
            d.notify(Tdn::Destroyed, 0);
            field!(d.block, TaskState.font).swap(HFont::NULL).delete();
            0
        }
        _ => d.told(Message { id, wp, lp }).into(),
    }
}
