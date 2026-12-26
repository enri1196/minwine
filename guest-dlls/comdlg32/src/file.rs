//! The file dialog's engine (D753 §3): one modal dialog of user32's own
//! controls, carrying `dlgs.h`'s IDs, that [`ofn`](crate::ofn)'s flat
//! functions and [`com`](crate::com)'s classes both run. What the caller
//! wants is a [`Spec`]; what the user chose an [`Outcome`]; the caller's
//! own notifications (the Explorer hook, the COM events) go through
//! [`Host`].
//!
//! The form (minwine's layout, inferred): "Look in" (`cmb2`), the current
//! folder (`stc1`, a read-only edit), the folders (`lst2`) and the files
//! (`lst1`), the name (`cmb13`, a drop-down combo whose edit holds it), the
//! types (`cmb1`), "Open as read-only" (`chx1`), then a row of OK, Cancel
//! and Help (`pshHelp`), OK leftmost (Notepad++ looks for it there), and
//! below them the program's own controls (`IFileDialogCustomize`).
//!
//! The dialog's state is a [`Session`], which [`modal`] runs the dialog with
//! and which stays in `DWLP_USER` (see [`prop`](crate::prop)). The dialog's
//! methods are those of [`Form`], the session and its window.

use alloc::vec::Vec;
use core::cell::RefCell;

use commdlg::{filter, name};
use nt_types::Ptr;
use nt_types::abi::Win32FindDataW;

use crate::com::DialogRef;
use crate::handle::{Hwnd, Search, found_name};
use crate::imports::{self as k, ProcessHeap};
use crate::modal::{self, End, Message, Modal, Running, WM_COMMAND, WM_INITDIALOG};
use crate::ofn;
use crate::ptr::{self, GuestPtr, start_of_mut};
use crate::text::{self, Text, W};
use crate::tpl::{self, Tpl};
use crate::window::{Dialog, Strings};

// The engine's options (minwine's own bits; the callers map theirs).
pub const MULTI: u32 = 0x1;
pub const FILE_MUST_EXIST: u32 = 0x2;
pub const PATH_MUST_EXIST: u32 = 0x4;
pub const OVERWRITE_PROMPT: u32 = 0x8;
pub const CREATE_PROMPT: u32 = 0x10;
pub const NO_VALIDATE: u32 = 0x20;
pub const PICK_FOLDERS: u32 = 0x40;
pub const SHOW_HIDDEN: u32 = 0x80;
pub const HIDE_READONLY: u32 = 0x100;
pub const READONLY: u32 = 0x200;
pub const SHOW_HELP: u32 = 0x400;
pub const STRICT_TYPES: u32 = 0x800;

// Control IDs (dlgs.h).
pub const IDOK: u16 = 1;
pub const IDCANCEL: u16 = 2;
pub const PSH_HELP: u16 = 0x40E;
pub const CHX1: u16 = 0x410;
pub const STC1: u16 = 0x440;
pub const STC2: u16 = 0x441;
pub const STC3: u16 = 0x442;
pub const STC4: u16 = 0x443;
pub const LST1: u16 = 0x460;
pub const LST2: u16 = 0x461;
pub const CMB1: u16 = 0x470;
pub const CMB2: u16 = 0x471;
pub const CMB13: u16 = 0x47C;
/// The program's controls (`IFileDialogCustomize`): control `i` of the
/// list, its group label, and the radio items (numbered by `com`).
pub const CUSTOM_BASE: u16 = 0x2000;
pub const LABEL_BASE: u16 = 0x2800;
pub const ITEM_BASE: u16 = 0x3000;

// Notifications.
const LBN_SELCHANGE: u16 = 1;
const LBN_DBLCLK: u16 = 2;
const CBN_SELCHANGE: u16 = 1;
const BN_CLICKED: u16 = 0;
pub const DWLP_MSGRESULT: i32 = nt_types::window::dwlp::MSGRESULT;
const DWLP_USER: i32 = nt_types::window::dwlp::USER;

// Styles.
const LBS_NOTIFY: u32 = 0x1;
const LBS_SORT: u32 = 0x2;
const LBS_HASSTRINGS: u32 = 0x40;
const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
const LBS_EXTENDEDSEL: u32 = 0x800;
const CBS_DROPDOWN: u32 = 0x2;
pub const CBS_DROPDOWNLIST: u32 = 0x3;
const CBS_AUTOHSCROLL: u32 = 0x40;
pub const CBS_HASSTRINGS: u32 = 0x200;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_READONLY: u32 = 0x800;
pub const BS_PUSHBUTTON: u32 = 0x0;
const BS_DEFPUSHBUTTON: u32 = 0x1;
pub const BS_AUTOCHECKBOX: u32 = 0x3;
pub const BS_AUTORADIOBUTTON: u32 = 0x9;
const SS_NOPREFIX: u32 = 0x80;
const SS_ETCHEDHORZ: u32 = 0x10;

// Message boxes.
const MB_YESNO: u32 = 0x4;
const MB_ICONWARNING: u32 = 0x30;
const IDYES: i32 = 6;

// Files.
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
pub const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

pub type List<T> = Vec<T, ProcessHeap>;

pub fn list<T>() -> List<T> {
    Vec::new_in(ProcessHeap::new())
}

/// A control the program added with `IFileDialogCustomize` (D753 §4).
#[derive(Clone)]
pub struct Custom {
    /// The program's ID.
    pub id: u32,
    pub kind: Kind,
    pub label: W,
    /// `CDCS_ENABLED` (1) and `CDCS_VISIBLE` (2).
    pub state: u32,
    pub checked: bool,
    pub items: List<Item>,
    /// The selected item's ID (combo boxes and radio lists).
    pub selected: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Push,
    Check,
    Edit,
    Text,
    Separator,
    Combo,
    Radio,
    /// `StartVisualGroup`'s label.
    Group,
}

/// An item of a combo box or a radio list.
#[derive(Clone)]
pub struct Item {
    pub id: u32,
    pub text: W,
    /// `CDCS_ENABLED` and `CDCS_VISIBLE`.
    pub state: u32,
    /// A radio item's window ID.
    pub wid: u16,
}

pub const CDCS_ENABLED: u32 = 1;
pub const CDCS_VISIBLE: u32 = 2;

/// Who hears of what happens in the dialog.
#[derive(Clone, Copy)]
pub enum Host<'a> {
    /// A flat call, with or without an Explorer-style hook.
    Ofn(&'a ofn::Call),
    /// A COM dialog.
    Com(DialogRef),
}

/// What the caller asks for.
pub struct Spec {
    pub save: bool,
    pub owner: Hwnd,
    /// Empty for "Open" or "Save As".
    pub title: W,
    /// Empty for "&Open" or "&Save".
    pub ok_label: W,
    /// Empty for "File &name:".
    pub name_label: W,
    /// The types, as (description, patterns).
    pub filters: List<(W, W)>,
    /// The current type, from 0.
    pub filter: usize,
    /// The first folder, absolute; empty for the current directory.
    pub folder: W,
    /// The name the dialog starts with.
    pub name: W,
    /// The default extension, without its dot; `None` when the caller gave
    /// none (and none is appended).
    pub def_ext: Option<W>,
    pub opts: u32,
    pub custom: List<Custom>,
    /// Folders `AddPlace` added.
    pub places: List<W>,
}

impl Spec {
    pub fn new(save: bool) -> Spec {
        Spec {
            save,
            owner: Hwnd::NULL,
            title: text::new(),
            ok_label: text::new(),
            name_label: text::new(),
            filters: list(),
            filter: 0,
            folder: text::new(),
            name: text::new(),
            def_ext: None,
            opts: 0,
            custom: list(),
            places: list(),
        }
    }
}

/// What the user chose.
#[derive(Clone)]
pub struct Outcome {
    /// The folder the names are in.
    pub folder: W,
    /// The full paths chosen (one unless a multiple selection).
    pub paths: List<W>,
    /// The type chosen, from 0.
    pub filter: usize,
    /// "Open as read-only".
    pub readonly: bool,
}

/// How the dialog ended.
pub struct Ended {
    /// The choice; `None` when cancelled (or closed).
    pub outcome: Option<Outcome>,
    /// `IFileDialog::Close`'s code.
    pub closed: Option<u32>,
    /// The dialog could not be made.
    pub failed: bool,
}

/// The dialog's state.
pub struct Session<'a> {
    pub spec: Spec,
    host: Host<'a>,
    /// The current folder; empty for "This PC" (the drives).
    pub folder: W,
    /// A folder has been entered (none yet at `CDN_INITDONE`).
    entered: bool,
    /// A pattern the user typed, which replaces the type's.
    pattern: W,
    result: Option<Outcome>,
    closed: Option<u32>,
}

/// The dialog while it runs.
pub type Form<'a> = Running<'a, Session<'a>>;

impl Modal for Session<'_> {
    fn message(form: Running<Self>, m: Message) -> Ptr {
        form.message(m)
    }

    fn keep(h: Hwnd, state: GuestPtr<RefCell<Self>>) {
        k::SetWindowLongPtrW(h, DWLP_USER, state.addr());
    }

    fn kept(h: Hwnd) -> GuestPtr<RefCell<Self>> {
        GuestPtr::new(nt_types::wide_s(k::GetWindowLongPtrW(h, DWLP_USER)))
    }

    /// Nothing: the word goes with the window.
    fn forget(_h: Hwnd) {}
}

/// The file dialog whose window is `window`, while it runs: a COM object's
/// methods reach it through the window they keep.
pub fn form<'a>(window: Dialog) -> Option<Form<'a>> {
    if k::IsWindow(window.hwnd()) == 0 {
        return None;
    }
    let state = Session::kept(window.hwnd());
    (!state.is_null()).then(|| Running { state: ptr::leaked(state), window })
}

// ------------------------------------------------------------ events

/// What the engine tells its host.
pub enum Event<'a> {
    InitDone,
    /// The folder is about to change to this one; a nonzero answer refuses.
    FolderChanging(&'a [u16]),
    FolderChange,
    SelChange,
    TypeChange(usize),
    /// The user pressed OK on this choice; a nonzero answer refuses.
    FileOk(&'a Outcome),
    /// The file exists: 0 asks the user, 1 accepts, 2 refuses.
    Overwrite(&'a [u16]),
    Help,
    /// A program's push button was pressed.
    Button(u32),
    /// A program's check box changed.
    Check(u32, bool),
    /// An item of a program's combo box or radio list was chosen.
    ItemSelected(u32, u32),
}

// ------------------------------------------------------------ running

/// Run the dialog for `spec`, and tell `host` of what happens in it.
pub fn run(spec: Spec, host: Host) -> Ended {
    let tpl = build(&spec);
    let owner = spec.owner;
    let mut folder = spec.folder.clone();
    if folder.is_empty() {
        folder = current_dir();
    }
    let session = Session { spec, host, folder, entered: false, pattern: text::new(), result: None, closed: None };
    let (end, s) = modal::run(&tpl, owner, session);
    let outcome = s.result.filter(|_| end == End::Accepted);
    Ended { outcome, closed: s.closed, failed: end == End::Failed }
}

/// The process's current directory, without a trailing backslash (a
/// root's kept).
pub fn current_dir() -> W {
    let mut w = text::room(name::MAX);
    let n = k::GetCurrentDirectoryW(name::MAX as u32, start_of_mut(&mut w)) as usize;
    w.truncate(if n < name::MAX { n } else { 0 });
    w
}

/// The attributes of `path` (`INVALID_FILE_ATTRIBUTES` when it is not
/// there).
pub fn attributes(path: &[u16]) -> u32 {
    k::GetFileAttributesW(text::z(path).ptr())
}

pub fn is_dir(path: &[u16]) -> bool {
    let a = attributes(path);
    a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY != 0
}

pub fn exists(path: &[u16]) -> bool {
    attributes(path) != INVALID_FILE_ATTRIBUTES
}

/// An extension as the program gives it, without the dot it may start with.
pub fn undotted(e: W) -> W {
    match e.strip_prefix(&[u16::from(b'.')]) {
        Some(rest) => text::of(rest),
        None => e,
    }
}

/// Run `f` on the letter of each drive there is.
pub fn each_drive(f: impl FnMut(u16)) {
    let drives = k::GetLogicalDrives();
    (0..26u16).filter(|d| drives & (1 << d) != 0).map(|d| u16::from(b'A') + d).for_each(f);
}

// ------------------------------------------------------------ the template

/// Dialog units: the form's width, its rows and its columns.
const WIDTH: i16 = 300;
const LABEL_X: i16 = 7;
const FIELD_X: i16 = 65;
const FIELD_W: i16 = 228;
const ROW: i16 = 16;

fn build(spec: &Spec) -> Tpl {
    let save = spec.save;
    let pick = spec.opts & PICK_FOLDERS != 0;
    let title = if !spec.title.is_empty() {
        spec.title.clone()
    } else if pick {
        text::lit("Select Folder")
    } else {
        text::lit(if save { "Save As" } else { "Open" })
    };
    let rows = spec.custom.iter().map(rows_of).sum::<i16>();
    let readonly = spec.opts & HIDE_READONLY == 0 && !save;
    let buttons_y = 196 + if readonly { 14 } else { 0 };
    let height = buttons_y + 22 + rows * ROW;
    let mut t = Tpl::new(tpl::DIALOG, WIDTH, height, &title);
    let s = |x: &str| text::lit(x);
    let child = tpl::CHILD;
    t.item(tpl::STATIC, child | SS_NOPREFIX, STC4, LABEL_X, 8, 55, 9, &s("Look &in:"));
    t.item(
        tpl::COMBOBOX,
        child | tpl::WS_TABSTOP | tpl::WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
        CMB2,
        FIELD_X,
        6,
        FIELD_W,
        120,
        &[],
    );
    t.item(tpl::EDIT, child | tpl::WS_BORDER | ES_READONLY | ES_AUTOHSCROLL, STC1, LABEL_X, 24, WIDTH - 14, 12, &[]);
    let lists = child | tpl::WS_BORDER | tpl::WS_VSCROLL | tpl::WS_TABSTOP | LBS_NOTIFY | LBS_SORT | LBS_HASSTRINGS;
    let (dirs_w, files_x) = if pick { (WIDTH - 14, WIDTH) } else { (110, 122) };
    t.item(tpl::LISTBOX, lists | LBS_NOINTEGRALHEIGHT, LST2, LABEL_X, 42, dirs_w, 110, &[]);
    let multi = if spec.opts & MULTI != 0 { LBS_EXTENDEDSEL } else { 0 };
    let files_vis = if pick { lists & !tpl::WS_VISIBLE } else { lists };
    t.item(tpl::LISTBOX, files_vis | LBS_NOINTEGRALHEIGHT | multi, LST1, files_x, 42, WIDTH - 7 - files_x, 110, &[]);
    let name_label = if !spec.name_label.is_empty() {
        spec.name_label.clone()
    } else {
        s(if pick { "Fol&der:" } else { "File &name:" })
    };
    t.item(tpl::STATIC, child | SS_NOPREFIX, STC3, LABEL_X, 160, 55, 9, &name_label);
    t.item(
        tpl::COMBOBOX,
        child | tpl::WS_TABSTOP | tpl::WS_VSCROLL | CBS_DROPDOWN | CBS_AUTOHSCROLL | CBS_HASSTRINGS,
        CMB13,
        FIELD_X,
        158,
        FIELD_W,
        100,
        &[],
    );
    let types_style = child | tpl::WS_TABSTOP | tpl::WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS;
    let types_style = if pick { types_style & !tpl::WS_VISIBLE } else { types_style };
    t.item(
        tpl::STATIC,
        child | SS_NOPREFIX,
        STC2,
        LABEL_X,
        178,
        55,
        9,
        &s(if save { "Save as &type:" } else { "Files of &type:" }),
    );
    t.item(tpl::COMBOBOX, types_style, CMB1, FIELD_X, 176, FIELD_W, 100, &[]);
    if readonly {
        t.item(
            tpl::BUTTON,
            child | tpl::WS_TABSTOP | BS_AUTOCHECKBOX,
            CHX1,
            FIELD_X,
            194,
            140,
            10,
            &s("Open as &read-only"),
        );
    }
    let ok = if !spec.ok_label.is_empty() {
        spec.ok_label.clone()
    } else {
        s(if pick {
            "&Select Folder"
        } else if save {
            "&Save"
        } else {
            "&Open"
        })
    };
    let n = if spec.opts & SHOW_HELP != 0 { 3 } else { 2 };
    let bw = 56i16;
    let mut x = WIDTH - 7 - n * bw - (n - 1) * 4;
    t.item(tpl::BUTTON, child | tpl::WS_TABSTOP | tpl::WS_GROUP | BS_DEFPUSHBUTTON, IDOK, x, buttons_y, bw, 14, &ok);
    x += bw + 4;
    t.item(tpl::BUTTON, child | tpl::WS_TABSTOP | BS_PUSHBUTTON, IDCANCEL, x, buttons_y, bw, 14, &s("Cancel"));
    if n == 3 {
        x += bw + 4;
        t.item(tpl::BUTTON, child | tpl::WS_TABSTOP | BS_PUSHBUTTON, PSH_HELP, x, buttons_y, bw, 14, &s("&Help"));
    }
    // The program's controls, a row each (a radio list a row an item).
    let mut y = buttons_y + 22;
    for (i, c) in spec.custom.iter().enumerate() {
        let vis = if c.state & CDCS_VISIBLE != 0 { tpl::WS_VISIBLE } else { 0 };
        let dis = if c.state & CDCS_ENABLED == 0 { tpl::WS_DISABLED } else { 0 };
        let base = tpl::WS_CHILD | vis | dis | tpl::WS_TABSTOP;
        let id = CUSTOM_BASE + i as u16;
        match c.kind {
            Kind::Group => t.item(tpl::STATIC, tpl::WS_CHILD | vis | SS_NOPREFIX, id, LABEL_X, y + 2, 55, 9, &c.label),
            Kind::Push => t.item(tpl::BUTTON, base | BS_PUSHBUTTON, id, FIELD_X, y, 90, 14, &c.label),
            Kind::Check => t.item(tpl::BUTTON, base | BS_AUTOCHECKBOX, id, FIELD_X, y + 2, FIELD_W, 10, &c.label),
            Kind::Text => {
                t.item(tpl::STATIC, tpl::WS_CHILD | vis | dis | SS_NOPREFIX, id, FIELD_X, y + 2, FIELD_W, 9, &c.label)
            }
            Kind::Separator => {
                t.item(tpl::STATIC, tpl::WS_CHILD | vis | SS_ETCHEDHORZ, id, LABEL_X, y + 6, WIDTH - 14, 1, &[])
            }
            Kind::Edit => {
                t.item(
                    tpl::STATIC,
                    tpl::WS_CHILD | vis | SS_NOPREFIX,
                    LABEL_BASE + i as u16,
                    LABEL_X,
                    y + 2,
                    55,
                    9,
                    &[],
                );
                t.item(tpl::EDIT, base | tpl::WS_BORDER | ES_AUTOHSCROLL, id, FIELD_X, y, FIELD_W, 12, &c.label);
            }
            Kind::Combo => {
                t.item(
                    tpl::STATIC,
                    tpl::WS_CHILD | vis | SS_NOPREFIX,
                    LABEL_BASE + i as u16,
                    LABEL_X,
                    y + 2,
                    55,
                    9,
                    &c.label,
                );
                t.item(
                    tpl::COMBOBOX,
                    base | tpl::WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
                    id,
                    FIELD_X,
                    y,
                    FIELD_W,
                    100,
                    &[],
                );
            }
            Kind::Radio => {
                t.item(tpl::STATIC, tpl::WS_CHILD | vis | SS_NOPREFIX, id, LABEL_X, y + 2, 55, 9, &c.label);
                for (j, it) in c.items.iter().enumerate() {
                    let ivis = if it.state & CDCS_VISIBLE != 0 { vis } else { 0 };
                    let idis = if it.state & CDCS_ENABLED == 0 { tpl::WS_DISABLED } else { dis };
                    let grp = if j == 0 { tpl::WS_GROUP } else { 0 };
                    let style = tpl::WS_CHILD | ivis | idis | tpl::WS_TABSTOP | grp | BS_AUTORADIOBUTTON;
                    t.item(tpl::BUTTON, style, it.wid, FIELD_X, y + 2 + j as i16 * ROW, FIELD_W, 10, &it.text);
                }
            }
        }
        y += rows_of(c) * ROW;
    }
    t
}

/// The rows control `c` takes.
fn rows_of(c: &Custom) -> i16 {
    if c.kind == Kind::Radio { (c.items.len() as i16).max(1) } else { 1 }
}

// ------------------------------------------------------------ the dialog

/// The text "..", the folders list's way up.
const UP: [u16; 2] = [b'.' as u16, b'.' as u16];
const COLON: u16 = b':' as u16;
const BACKSLASH: u16 = b'\\' as u16;

impl Running<'_, Session<'_>> {
    fn message(self, m: Message) -> Ptr {
        match m.id {
            WM_INITDIALOG => self.init(),
            WM_COMMAND => {
                self.command(m.wp.low(), m.wp.high());
                return 1;
            }
            ofn::CDM_FIRST..=ofn::CDM_LAST => {
                if let Some(answer) = self.cdm(m) {
                    k::SetWindowLongPtrW(self.window.hwnd(), DWLP_MSGRESULT, answer);
                    return 1;
                }
            }
            _ => {}
        }
        0
    }

    /// Tell the host of `e`; its answer.
    fn notify(self, e: Event) -> u32 {
        let host = self.state.borrow().host;
        match host {
            Host::Ofn(call) => call.notify(self.window, e),
            Host::Com(object) => object.notify(self.window, e),
        }
    }

    fn init(self) {
        let h = self.window;
        let (filters, filter, name, places, custom, host, readonly) = {
            let s = self.state.borrow();
            let sp = &s.spec;
            let mut filters: List<W> = list();
            filters.extend(sp.filters.iter().map(|(d, _)| d.clone()));
            let readonly = sp.opts & READONLY != 0;
            (filters, sp.filter, sp.name.clone(), sp.places.clone(), sp.custom.clone(), s.host, readonly)
        };
        let types = h.combo(CMB1);
        for d in &filters {
            types.add(d);
        }
        if !filters.is_empty() {
            types.select(Some(filter.min(filters.len() - 1)));
        }
        // "Look in": the drives, then the program's places.
        let look_in = h.combo(CMB2);
        each_drive(|d| {
            look_in.add(&[d, COLON, BACKSLASH]);
        });
        for p in &places {
            look_in.add(p);
        }
        h.item(CHX1).check(readonly);
        self.set_typed_name(&name);
        for (i, cu) in custom.iter().enumerate() {
            let id = CUSTOM_BASE + i as u16;
            match cu.kind {
                Kind::Check => h.item(id).check(cu.checked),
                Kind::Combo => {
                    for it in &cu.items {
                        h.combo(id).add(&it.text);
                    }
                    if let Some(sel) = cu.selected.and_then(|s| cu.items.iter().position(|it| it.id == s)) {
                        h.combo(id).select(Some(sel));
                    }
                }
                Kind::Radio => {
                    for it in &cu.items {
                        h.item(it.wid).check(cu.selected == Some(it.id));
                    }
                }
                _ => {}
            }
        }
        if let Host::Ofn(call) = host {
            call.make_hook(h);
        }
        // CDN_INITDONE comes before the first folder is entered, and the first
        // CDN_FOLDERCHANGE after it; CDM_GETFOLDERPATH answers -1 there,
        // writing nothing (D756, D757: observed in runs 2 and 3).
        let folder = core::mem::replace(&mut self.state.borrow_mut().folder, text::new());
        self.notify(Event::InitDone);
        if !self.enter_folder(&folder) {
            self.enter_folder(&[]);
        }
        h.item(CMB13).focus();
    }

    fn command(self, id: u16, code: u16) {
        let h = self.window;
        match (id, code) {
            (IDOK, BN_CLICKED) => self.ok(),
            (IDCANCEL, BN_CLICKED) => h.end(false),
            (PSH_HELP, BN_CLICKED) => {
                self.notify(Event::Help);
            }
            (LST2, LBN_DBLCLK) => {
                let folders = h.list(LST2);
                if let Some(d) = folders.selected().and_then(|i| folders.get(i)) {
                    self.open_entry(&d);
                }
            }
            (LST1, LBN_SELCHANGE) => self.selected(),
            (LST1, LBN_DBLCLK) => self.ok(),
            (CMB1, CBN_SELCHANGE) => {
                if let Some(i) = h.combo(CMB1).selected() {
                    {
                        let mut s = self.state.borrow_mut();
                        s.spec.filter = i;
                        s.pattern.clear();
                    }
                    self.relist();
                    self.notify(Event::TypeChange(i));
                }
            }
            (CMB2, CBN_SELCHANGE) => {
                let look_in = h.combo(CMB2);
                if let Some(p) = look_in.selected().and_then(|i| look_in.get(i)) {
                    self.go(&p);
                }
            }
            (CUSTOM_BASE..LABEL_BASE, _) => self.custom(id, code),
            (ITEM_BASE..=0x3FFF, BN_CLICKED) => self.radio(id),
            _ => {}
        }
    }

    /// The program's control `wid` notified the dialog.
    fn custom(self, wid: u16, code: u16) {
        let i = usize::from(wid - CUSTOM_BASE);
        let found = self.state.borrow().spec.custom.get(i).map(|cu| (cu.kind, cu.id, cu.items.clone()));
        let Some((kind, id, items)) = found else { return };
        match (kind, code) {
            (Kind::Push, BN_CLICKED) => {
                self.notify(Event::Button(id));
            }
            (Kind::Check, BN_CLICKED) => {
                self.notify(Event::Check(id, self.window.item(wid).is_checked()));
            }
            (Kind::Combo, CBN_SELCHANGE) => {
                if let Some(it) = self.window.combo(wid).selected().and_then(|i| items.get(i)) {
                    self.notify(Event::ItemSelected(id, it.id));
                }
            }
            _ => {}
        }
    }

    /// The radio item `wid` was clicked.
    fn radio(self, wid: u16) {
        let item_of = |cu: &Custom| cu.items.iter().find(|it| it.wid == wid).map(|it| (cu.id, it.id));
        let found = self.state.borrow().spec.custom.iter().find_map(item_of);
        if let Some((control, item)) = found {
            self.notify(Event::ItemSelected(control, item));
        }
    }

    // -------------------------------------------------------- folders and lists

    /// Open the folder list's entry `d`: "..", a drive ("C:") or a folder.
    fn open_entry(self, d: &[u16]) {
        let folder = self.state.borrow().folder.clone();
        let target = if d == UP {
            if folder.len() <= 3 { text::new() } else { text::of(name::parent(&folder)) }
        } else if folder.is_empty() {
            text::cat(d, "\\", &[])
        } else {
            resolved(&folder, d).0
        };
        self.go(&target);
    }

    /// Go to folder `to` (empty for the drives); false, and nothing changed,
    /// when the host refuses or it is no folder.
    pub fn go(self, to: &[u16]) -> bool {
        if !to.is_empty() && !is_dir(to) {
            return false;
        }
        if self.notify(Event::FolderChanging(to)) != 0 {
            return false;
        }
        self.show_folder(to);
        true
    }

    /// Go to the folder the dialog starts in, which the host cannot refuse;
    /// false when it is no folder.
    fn enter_folder(self, to: &[u16]) -> bool {
        let there = to.is_empty() || is_dir(to);
        if there {
            self.show_folder(to);
        }
        there
    }

    fn show_folder(self, to: &[u16]) {
        {
            let mut s = self.state.borrow_mut();
            s.folder = text::of(to);
            s.entered = true;
        }
        let shown = if to.is_empty() { text::lit("This PC") } else { text::of(to) };
        self.window.item(STC1).set_text(&shown);
        self.window.combo(CMB2).select(None);
        self.relist();
        self.notify(Event::FolderChange);
    }

    /// Show the files of type `filter`, from 0.
    pub fn set_filter(self, filter: usize) {
        self.state.borrow_mut().spec.filter = filter;
        self.relist();
    }

    /// Fill the folder and file lists for the current folder and pattern.
    fn relist(self) {
        let (folder, pattern, opts) = {
            let s = self.state.borrow();
            let pat = if !s.pattern.is_empty() {
                s.pattern.clone()
            } else {
                s.spec.filters.get(s.spec.filter).map_or_else(|| text::lit("*.*"), |(_, p)| p.clone())
            };
            (s.folder.clone(), pat, s.spec.opts)
        };
        let (folders, files) = (self.window.list(LST2), self.window.list(LST1));
        folders.clear();
        files.clear();
        if folder.is_empty() {
            each_drive(|d| {
                folders.add(&[d, COLON]);
            });
            return;
        }
        folders.add(&UP);
        let mut data = Win32FindDataW::default();
        let all = text::cat(&folder, if folder.ends_with(&[BACKSLASH]) { "*" } else { "\\*" }, &[]);
        let Some(search) = Search::first(&all, &mut data) else { return };
        loop {
            let (nm, a) = (found_name(&data), data.file_attributes);
            let dots = nm == [u16::from(b'.')] || nm == UP;
            let hidden = a & FILE_ATTRIBUTE_HIDDEN != 0 && opts & SHOW_HIDDEN == 0;
            if !dots && !hidden {
                if a & FILE_ATTRIBUTE_DIRECTORY != 0 {
                    folders.add(nm);
                } else if opts & PICK_FOLDERS == 0 && filter::matches(nm, &pattern) {
                    files.add(nm);
                }
            }
            if !search.next(&mut data) {
                break;
            }
        }
    }

    /// The file list's selection changed: the name field shows it (quoted
    /// names for several).
    fn selected(self) {
        let mut names: List<W> = list();
        self.window.list(LST1).each_selected(|n| names.push(n));
        let shown = if names.len() > 1 {
            let mut w = text::new();
            for (i, n) in names.iter().enumerate() {
                if i > 0 {
                    w.push(u16::from(b' '));
                }
                w.push(u16::from(b'"'));
                w.extend_from_slice(n);
                w.push(u16::from(b'"'));
            }
            w
        } else if let Some(n) = names.pop() {
            n
        } else {
            return;
        };
        self.set_typed_name(&shown);
        self.notify(Event::SelChange);
    }

    /// The full paths the dialog's current selection names: the typed names,
    /// else the selected files.
    pub fn current_selection(self) -> List<W> {
        let folder = self.state.borrow().folder.clone();
        let mut out = list();
        out.extend(name::split_names(&typed_name(self.window)).filter_map(|n| resolve(&folder, n)));
        out
    }

    fn set_typed_name(self, s: &[u16]) {
        set_typed_name(self.window, s);
    }

    // -------------------------------------------------------- OK

    /// Tell the user `what` about `name` and keep the dialog open.
    fn complain(self, name: &[u16], what: &str) {
        self.say(name, what, MB_ICONWARNING);
    }

    fn ask(self, name: &[u16], what: &str) -> bool {
        self.say(name, what, MB_YESNO | MB_ICONWARNING) == IDYES
    }

    fn say(self, name: &[u16], what: &str, flags: u32) -> i32 {
        self.window.message(&text::cat(name, what, &[]), &self.window.title(), flags)
    }

    fn ok(self) {
        let typed = typed_name(self.window);
        let (folder, opts, save, ext) = {
            let s = self.state.borrow();
            (s.folder.clone(), s.spec.opts, s.spec.save, s.default_ext())
        };
        let validate = opts & NO_VALIDATE == 0;
        if opts & PICK_FOLDERS != 0 {
            let chosen = if name::is_blank(&typed) {
                folder
            } else {
                let Some(p) = resolve(&folder, &typed) else {
                    return self.complain(&typed, "\nThe folder name is not valid.");
                };
                p
            };
            if chosen.is_empty() {
                return;
            }
            if validate && !is_dir(&chosen) {
                return self.complain(&typed, "\nPath does not exist.\nCheck the path and try again.");
            }
            let mut paths = list();
            paths.push(chosen);
            return self.finish(paths, false);
        }
        if name::is_blank(&typed) {
            return;
        }
        let mut names: List<&[u16]> = list();
        names.extend(name::split_names(&typed));
        if names.is_empty() {
            return;
        }
        if names.len() == 1 && name::has_wildcard(names[0]) && !typed.contains(&u16::from(b'"')) {
            // A pattern: it filters the list (Learn).
            let n = names[0];
            let (dir, pat) = (name::parent(n), name::file_name(n));
            if !dir.is_empty()
                && dir != n
                && let Some(d) = resolve(&folder, dir)
                && !self.go(&d)
            {
                return;
            }
            self.state.borrow_mut().pattern = text::of(pat);
            self.relist();
            self.set_typed_name(pat);
            return;
        }
        if names.len() > 1 && opts & MULTI == 0 {
            return self.complain(&typed, "\nThe file name is not valid.");
        }
        // One name that is a folder: enter it.
        if names.len() == 1
            && let Some(p) = resolve(&folder, names[0])
            && is_dir(&p)
        {
            if self.go(&p) {
                self.set_typed_name(&[]);
            }
            return;
        }
        let mut paths = list();
        for &n in names.iter() {
            if validate && (name::has_invalid(n) || name::has_wildcard(n)) {
                return self.complain(n, "\nThe file name is not valid.");
            }
            let Some(mut p) = resolve(&folder, n) else {
                return self.complain(n, "\nThe file name is not valid.");
            };
            if let Some(e) = ext.as_ref().filter(|_| name::wants_extension(n)) {
                let mut with = text::new();
                let _ = name::with_extension(&p, e, &mut Push(&mut with));
                // An open keeps the name as typed when that file exists.
                if save || !exists(&p) {
                    p = with;
                }
            }
            if validate && !self.acceptable(n, &p, opts, save) {
                return;
            }
            paths.push(p);
        }
        self.finish(paths, self.window.item(CHX1).is_checked());
    }

    /// Whether `p`, typed as `n`, is a file the caller lets the user choose;
    /// the user is told, or asked, when it is not.
    fn acceptable(self, n: &[u16], p: &[u16], opts: u32, save: bool) -> bool {
        if opts & PATH_MUST_EXIST != 0 && !is_dir(name::parent(p)) {
            self.complain(n, "\nPath does not exist.\nCheck the path and try again.");
            return false;
        }
        let file = name::file_name(p);
        let there = exists(p);
        if !save && !there && opts & FILE_MUST_EXIST != 0 {
            self.complain(file, "\nFile not found.\nCheck the file name and try again.");
            return false;
        }
        if !there
            && opts & CREATE_PROMPT != 0
            && !self.ask(file, "\nThis file does not exist.\nDo you want to create it?")
        {
            return false;
        }
        if save && there && opts & OVERWRITE_PROMPT != 0 {
            return match self.notify(Event::Overwrite(p)) {
                1 => true,
                2 => false,
                _ => self.ask(file, " already exists.\nDo you want to replace it?"),
            };
        }
        true
    }

    /// The user's choice, offered to the host; the dialog ends unless it
    /// refuses.
    fn finish(self, paths: List<W>, readonly: bool) {
        let folder = text::of(name::parent(&paths[0]));
        let filter = self.state.borrow().spec.filter;
        let o = Outcome { folder, paths, filter, readonly };
        self.state.borrow_mut().result = Some(o.clone());
        if self.notify(Event::FileOk(&o)) != 0 {
            self.state.borrow_mut().result = None;
            return;
        }
        self.window.end(true);
    }

    /// `IFileDialog::Close(hr)`: end the dialog so `Show` answers `hr`.
    pub fn close(self, hr: u32) {
        self.state.borrow_mut().closed = Some(hr);
        self.window.end(false);
    }

    // -------------------------------------------------------- CDM_*

    /// A `CDM_*` message from the Explorer hook (D753 §3); `None` for one not
    /// answered.
    fn cdm(self, m: Message) -> Option<u64> {
        let host = self.state.borrow().host;
        let ansi = matches!(host, Host::Ofn(call) if call.ansi);
        let param = Text::at(m.lp.ptr::<u16>(), ansi);
        let give = |s: &[u16]| {
            // The units (or bytes) needed with the NUL; the text when it fits.
            let _ = param.write(m.wp.wide() as usize, s);
            param.needed(s) as u64
        };
        let control = || self.window.item(m.wp.low());
        Some(match m.id {
            ofn::CDM_GETSPEC => give(&typed_name(self.window)),
            ofn::CDM_GETFILEPATH => {
                let folder = self.state.borrow().folder.clone();
                give(&resolve(&folder, &typed_name(self.window)).unwrap_or(folder))
            }
            ofn::CDM_GETFOLDERPATH => {
                let folder = {
                    let s = self.state.borrow();
                    s.entered.then(|| s.folder.clone())
                };
                folder.map_or(u64::MAX, |f| give(&f))
            }
            ofn::CDM_GETFOLDERIDLIST => u64::MAX,
            ofn::CDM_SETCONTROLTEXT => {
                control().set_text(&param.read());
                0
            }
            ofn::CDM_HIDECONTROL => {
                control().show(false);
                0
            }
            ofn::CDM_SETDEFEXT => {
                let ext = undotted(param.read());
                self.state.borrow_mut().spec.def_ext = Some(ext);
                0
            }
            _ => return None,
        })
    }
}

impl Session<'_> {
    /// The extension a name without one gets: under a save, the current
    /// type's plain extension when the caller gave a default extension at all
    /// (Learn's `SetDefaultExtension`; inferred for the flat functions), else
    /// the default extension.
    fn default_ext(&self) -> Option<W> {
        let def = self.spec.def_ext.as_ref()?;
        if self.spec.save
            && self.pattern.is_empty()
            && let Some(e) = self.spec.filters.get(self.spec.filter).and_then(|(_, p)| filter::extension_of(p))
        {
            return Some(text::of(e));
        }
        (!def.is_empty()).then(|| def.clone())
    }
}

/// The text in the name field of file dialog `h`.
pub fn typed_name(h: Dialog) -> W {
    h.item(CMB13).text()
}

pub fn set_typed_name(h: Dialog, s: &[u16]) {
    h.item(CMB13).set_text(s);
}

/// Show or hide, and enable or disable, control `wid` of file dialog `h`: a
/// program's control or item.
pub fn apply_state(h: Dialog, wid: u16, state: u32) {
    let w = h.item(wid);
    if w.exists() {
        w.show(state & CDCS_VISIBLE != 0);
        w.enable(state & CDCS_ENABLED != 0);
    }
}

/// What `typed` names in the folder `dir`; `None` when it cannot be resolved.
fn resolve(dir: &[u16], typed: &[u16]) -> Option<W> {
    let (path, whole) = resolved(dir, typed);
    whole.then_some(path)
}

/// What `typed` names in the folder `dir`, and whether it could be resolved:
/// if not, as far as it could.
fn resolved(dir: &[u16], typed: &[u16]) -> (W, bool) {
    struct Into(W);
    impl commdlg::Sink for Into {
        fn push(&mut self, c: u16) -> bool {
            self.0.push(c);
            self.0.len() <= name::MAX
        }
    }
    let root = [u16::from(b'C'), COLON, BACKSLASH];
    let mut out = Into(text::new());
    let whole = name::resolve(if dir.is_empty() { &root } else { dir }, typed, &mut out);
    (out.0, whole)
}

/// A [`commdlg::Sink`] into one of comdlg32's strings.
pub struct Push<'a>(pub &'a mut W);

impl commdlg::Sink for Push<'_> {
    fn push(&mut self, c: u16) -> bool {
        self.0.push(c);
        true
    }
}
