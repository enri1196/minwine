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
//! The dialog's state is a [`Session`] in a `RefCell`, boxed for the
//! dialog's life and kept in `DWLP_USER`. It is borrowed only for steps
//! that call neither user32 (whose controls notify the dialog back) nor
//! the program.

use alloc::vec::Vec;
use core::cell::RefCell;

use commdlg::{filter, name};
use nt_types::abi::Win32FindDataW;

use crate::imports::{self as k, ProcessHeap};
use crate::text::{self, W};
use crate::tpl::{self, Tpl};
use crate::{com, ofn, ptr};
use nt_types::{Ptr, SPtr};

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

// Messages and notifications.
pub const WM_INITDIALOG: u32 = 0x110;
pub const WM_COMMAND: u32 = 0x111;
pub const WM_NOTIFY: u32 = 0x4E;
pub const WM_NCDESTROY: u32 = 0x82;
const LB_ADDSTRING: u32 = 0x180;
const LB_RESETCONTENT: u32 = 0x184;
const LB_GETCURSEL: u32 = 0x188;
const LB_GETTEXT: u32 = 0x189;
const LB_GETTEXTLEN: u32 = 0x18A;
const LB_GETSELCOUNT: u32 = 0x190;
const LB_GETSELITEMS: u32 = 0x191;
pub const CB_ADDSTRING: u32 = 0x143;
pub const CB_DELETESTRING: u32 = 0x144;
pub const CB_GETCURSEL: u32 = 0x147;
pub const CB_SETCURSEL: u32 = 0x14E;
pub const CB_INSERTSTRING: u32 = 0x14A;
const CB_GETLBTEXT: u32 = 0x148;
const CB_GETLBTEXTLEN: u32 = 0x149;
pub const BM_GETCHECK: u32 = 0xF0;
pub const BM_SETCHECK: u32 = 0xF1;
const LBN_SELCHANGE: u16 = 1;
const LBN_DBLCLK: u16 = 2;
const CBN_SELCHANGE: u16 = 1;
const BN_CLICKED: u16 = 0;
pub const DWLP_MSGRESULT: i32 = nt_types::window::dwlp::MSGRESULT;
pub const DWLP_USER: i32 = nt_types::window::dwlp::USER;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOW: i32 = 5;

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
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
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
pub enum Host {
    /// Nobody.
    #[allow(dead_code)]
    Plain,
    /// A flat call (with or without an Explorer-style hook): the address
    /// of its [`ofn::Call`], alive for the dialog's life.
    Ofn(u64),
    /// A COM dialog: its object's address.
    Com(u64),
}

/// What the caller asks for.
pub struct Spec {
    pub save: bool,
    pub owner: u64,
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
    pub host: Host,
}

impl Spec {
    pub fn new(save: bool) -> Spec {
        Spec {
            save,
            owner: 0,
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
            host: Host::Plain,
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
pub struct Session {
    pub spec: Spec,
    pub hwnd: u64,
    /// The current folder; empty for "This PC" (the drives).
    pub folder: W,
    /// A folder has been entered (none yet at `CDN_INITDONE`).
    pub entered: bool,
    /// A pattern the user typed, which replaces the type's.
    pub pattern: W,
    pub result: Option<Outcome>,
    pub closed: Option<u32>,
    /// The Explorer hook's child dialog.
    pub hook: u64,
}

/// The session of dialog `h`, while it runs (a COM object's methods reach
/// it through the window they keep).
pub fn session(h: u64) -> Option<&'static RefCell<Session>> {
    if h == 0 || k::IsWindow(h) == 0 {
        return None;
    }
    let s = k::GetWindowLongPtrW(h, DWLP_USER);
    (s != 0).then(|| ptr::leaked::<RefCell<Session>>(s))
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

fn notify(c: &RefCell<Session>, h: u64, e: Event) -> u32 {
    let host = c.borrow().spec.host;
    match host {
        Host::Plain => 0,
        Host::Ofn(call) => ofn::notify(call, h, e),
        Host::Com(obj) => com::notify(obj, h, e),
    }
}

// ------------------------------------------------------------ running

/// Run the dialog for `spec`.
pub fn run(spec: Spec) -> Ended {
    let tpl = build(&spec);
    let owner = spec.owner;
    let mut folder = spec.folder.clone();
    if folder.is_empty() {
        folder = current_dir();
    }
    let session =
        Session { spec, hwnd: 0, folder, entered: false, pattern: text::new(), result: None, closed: None, hook: 0 };
    let b = alloc::boxed::Box::new_in(RefCell::new(session), ProcessHeap::new());
    let (raw, heap) = alloc::boxed::Box::into_raw_with_allocator(b);
    let p = dialog_proc as extern "system" fn(nt_types::SPtr, u32, nt_types::Ptr, nt_types::SPtr) -> u64;
    let r = k::DialogBoxIndirectParamW(0, tpl.addr(), owner, p as usize as u64, raw as u64);
    // SAFETY-free: the dialog has ended (the call returned), so nothing
    // reaches the session any more; the box is taken back and dropped.
    let b = boxed_back(raw, heap);
    let s = b.into_inner();
    Ended { outcome: if r == 1 { s.result } else { None }, closed: s.closed, failed: r == -1 }
}

/// The box [`run`] gave the dialog, back.
fn boxed_back(raw: *mut RefCell<Session>, heap: ProcessHeap) -> alloc::boxed::Box<RefCell<Session>, ProcessHeap> {
    ptr::unleak(raw, heap)
}

/// The process's current directory, without a trailing backslash (a
/// root's kept).
pub fn current_dir() -> W {
    let mut w = text::new();
    w.resize(name::MAX, 0);
    let n = k::GetCurrentDirectoryW(name::MAX as u32, w.as_mut_ptr() as u64) as usize;
    w.truncate(if n < name::MAX { n } else { 0 });
    w
}

/// The attributes of `path` (`INVALID_FILE_ATTRIBUTES` when it is not
/// there).
pub fn attributes(path: &[u16]) -> u32 {
    let z = text::z(path);
    k::GetFileAttributesW(text::addr(&z))
}

pub fn is_dir(path: &[u16]) -> bool {
    let a = attributes(path);
    a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY != 0
}

pub fn exists(path: &[u16]) -> bool {
    attributes(path) != INVALID_FILE_ATTRIBUTES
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

// ------------------------------------------------------------ the procedure

extern "system" fn dialog_proc(h: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64 {
    let h = nt_types::wide_s(h);
    let wp = nt_types::wide(wp);
    let lp = nt_types::wide_s(lp);
    if msg == WM_INITDIALOG {
        k::SetWindowLongPtrW(h, DWLP_USER, lp);
    }
    let s = k::GetWindowLongPtrW(h, DWLP_USER);
    if s == 0 {
        return 0;
    }
    let c = ptr::leaked::<RefCell<Session>>(s);
    match msg {
        WM_INITDIALOG => {
            init(c, h);
            0
        }
        WM_COMMAND => {
            command(c, h, wp as u16, (wp >> 16) as u16);
            1
        }
        crate::ofn::CDM_FIRST..=crate::ofn::CDM_LAST => match cdm(c, h, msg, wp, lp) {
            Some(v) => {
                k::SetWindowLongPtrW(h, DWLP_MSGRESULT, v);
                1
            }
            None => 0,
        },
        _ => 0,
    }
}

fn item(h: u64, id: u16) -> u64 {
    k::GetDlgItem(h, i32::from(id))
}

fn send(h: u64, id: u16, msg: u32, wp: u64, lp: u64) -> u64 {
    k::SendMessageW(item(h, id), msg, wp, lp)
}

/// Add `s` to list or combo `id` with `msg`.
fn add(h: u64, id: u16, msg: u32, s: &[u16]) -> u64 {
    let z = text::z(s);
    send(h, id, msg, 0, text::addr(&z))
}

fn init(c: &RefCell<Session>, h: u64) {
    let (filters, filter, name, places, custom, host) = {
        let mut s = c.borrow_mut();
        s.hwnd = h;
        let sp = &s.spec;
        (
            {
                let mut ds: List<W> = list();
                ds.extend(sp.filters.iter().map(|(d, _)| d.clone()));
                ds
            },
            sp.filter,
            sp.name.clone(),
            sp.places.clone(),
            sp.custom.clone(),
            sp.host,
        )
    };
    for d in &filters {
        add(h, CMB1, CB_ADDSTRING, d);
    }
    if !filters.is_empty() {
        send(h, CMB1, CB_SETCURSEL, filter.min(filters.len() - 1) as u64, 0);
    }
    // "Look in": the drives, then the program's places.
    let drives = k::GetLogicalDrives();
    for d in 0..26u16 {
        if drives & (1 << d) != 0 {
            add(h, CMB2, CB_ADDSTRING, &[u16::from(b'A') + d, u16::from(b':'), u16::from(b'\\')]);
        }
    }
    for p in &places {
        add(h, CMB2, CB_ADDSTRING, p);
    }
    let readonly = c.borrow().spec.opts & READONLY != 0;
    send(h, CHX1, BM_SETCHECK, u64::from(readonly), 0);
    text::set_window(item(h, CMB13), &name);
    // The program's controls' states.
    for (i, cu) in custom.iter().enumerate() {
        let id = CUSTOM_BASE + i as u16;
        match cu.kind {
            Kind::Check => {
                send(h, id, BM_SETCHECK, u64::from(cu.checked), 0);
            }
            Kind::Combo => {
                for it in &cu.items {
                    add(h, id, CB_ADDSTRING, &it.text);
                }
                if let Some(sel) = cu.selected.and_then(|s| cu.items.iter().position(|it| it.id == s)) {
                    send(h, id, CB_SETCURSEL, sel as u64, 0);
                }
            }
            Kind::Radio => {
                for it in &cu.items {
                    k::SendMessageW(item(h, it.wid), BM_SETCHECK, u64::from(cu.selected == Some(it.id)), 0);
                }
            }
            _ => {}
        }
    }
    if let Host::Ofn(call) = host {
        let child = ofn::make_hook(call, h);
        c.borrow_mut().hook = child;
    }
    // CDN_INITDONE comes before the first folder is entered, and the first
    // CDN_FOLDERCHANGE after it; CDM_GETFOLDERPATH answers -1 there,
    // writing nothing (D756, D757: observed in runs 2 and 3).
    let folder = core::mem::replace(&mut c.borrow_mut().folder, text::new());
    notify(c, h, Event::InitDone);
    if !go(c, h, &folder, true) {
        go(c, h, &[], true);
    }
    k::SetFocus(item(h, CMB13));
}

fn command(c: &RefCell<Session>, h: u64, id: u16, code: u16) {
    match (id, code) {
        (IDOK, BN_CLICKED) => ok(c, h),
        (IDCANCEL, BN_CLICKED) => {
            k::EndDialog(h, 0);
        }
        (PSH_HELP, BN_CLICKED) => {
            notify(c, h, Event::Help);
        }
        (LST2, LBN_DBLCLK) => {
            if let Some(d) = list_text(h, LST2, send(h, LST2, LB_GETCURSEL, 0, 0)) {
                enter(c, h, &d);
            }
        }
        (LST1, LBN_SELCHANGE) => selected(c, h),
        (LST1, LBN_DBLCLK) => ok(c, h),
        (CMB1, CBN_SELCHANGE) => {
            let i = send(h, CMB1, CB_GETCURSEL, 0, 0) as i64;
            if i >= 0 {
                {
                    let mut s = c.borrow_mut();
                    s.spec.filter = i as usize;
                    s.pattern.clear();
                }
                relist(c, h);
                notify(c, h, Event::TypeChange(i as usize));
            }
        }
        (CMB2, CBN_SELCHANGE) => {
            let i = send(h, CMB2, CB_GETCURSEL, 0, 0);
            if let Some(p) = combo_text(h, CMB2, i) {
                go(c, h, &p, false);
            }
        }
        (CUSTOM_BASE..LABEL_BASE, _) => custom(c, h, id, code),
        (ITEM_BASE..=0x3FFF, BN_CLICKED) => radio(c, h, id),
        _ => {}
    }
}

/// A program's control notified the dialog.
fn custom(c: &RefCell<Session>, h: u64, wid: u16, code: u16) {
    let i = usize::from(wid - CUSTOM_BASE);
    let Some((kind, id, items)) = c.borrow().spec.custom.get(i).map(|cu| (cu.kind, cu.id, cu.items.clone())) else {
        return;
    };
    match (kind, code) {
        (Kind::Push, BN_CLICKED) => {
            notify(c, h, Event::Button(id));
        }
        (Kind::Check, BN_CLICKED) => {
            let on = send(h, wid, BM_GETCHECK, 0, 0) == 1;
            notify(c, h, Event::Check(id, on));
        }
        (Kind::Combo, CBN_SELCHANGE) => {
            let sel = send(h, wid, CB_GETCURSEL, 0, 0) as i64;
            if let Some(it) = usize::try_from(sel).ok().and_then(|s| items.get(s)) {
                notify(c, h, Event::ItemSelected(id, it.id));
            }
        }
        _ => {}
    }
}

/// A radio item was clicked.
fn radio(c: &RefCell<Session>, h: u64, wid: u16) {
    let found =
        c.borrow().spec.custom.iter().find_map(|cu| cu.items.iter().find(|it| it.wid == wid).map(|it| (cu.id, it.id)));
    if let Some((ctl, it)) = found {
        notify(c, h, Event::ItemSelected(ctl, it));
    }
}

// ------------------------------------------------------------ folders and lists

fn list_text(h: u64, id: u16, i: u64) -> Option<W> {
    if i as i64 == -1 {
        return None;
    }
    let n = send(h, id, LB_GETTEXTLEN, i, 0) as i64;
    if n < 0 {
        return None;
    }
    let mut w = text::new();
    w.resize(n as usize + 1, 0);
    let got = send(h, id, LB_GETTEXT, i, w.as_mut_ptr() as u64) as i64;
    w.truncate(got.max(0) as usize);
    Some(w)
}

fn combo_text(h: u64, id: u16, i: u64) -> Option<W> {
    if i as i64 == -1 {
        return None;
    }
    let n = send(h, id, CB_GETLBTEXTLEN, i, 0) as i64;
    if n < 0 {
        return None;
    }
    let mut w = text::new();
    w.resize(n as usize + 1, 0);
    let got = send(h, id, CB_GETLBTEXT, i, w.as_mut_ptr() as u64) as i64;
    w.truncate(got.max(0) as usize);
    Some(w)
}

/// The text "..", the folders list's way up.
const UP: [u16; 2] = [b'.' as u16, b'.' as u16];

/// Enter the folder list's entry `d`: "..", a drive ("C:") or a folder.
fn enter(c: &RefCell<Session>, h: u64, d: &[u16]) {
    let folder = c.borrow().folder.clone();
    let target = if d == UP {
        if folder.len() <= 3 { text::new() } else { text::of(name::parent(&folder)) }
    } else if folder.is_empty() {
        text::cat(d, "\\", &[])
    } else {
        let mut out = text::new();
        resolve_into(&folder, d, &mut out);
        out
    };
    go(c, h, &target, false);
}

/// Resolve `typed` in `dir` into `out` (cleared first); false when it
/// cannot be.
fn resolve_into(dir: &[u16], typed: &[u16], out: &mut W) -> bool {
    struct Into<'a>(&'a mut W);
    impl commdlg::Sink for Into<'_> {
        fn push(&mut self, c: u16) -> bool {
            self.0.push(c);
            self.0.len() <= name::MAX
        }
    }
    out.clear();
    let root = [u16::from(b'C'), u16::from(b':'), u16::from(b'\\')];
    let dir = if dir.is_empty() { &root[..] } else { dir };
    name::resolve(dir, typed, &mut Into(out))
}

/// Go to folder `to` (empty for the drives); false, and nothing changed,
/// when the host refuses or it is no folder.
pub fn go(c: &RefCell<Session>, h: u64, to: &[u16], initial: bool) -> bool {
    if !to.is_empty() && !is_dir(to) {
        return false;
    }
    if !initial && notify(c, h, Event::FolderChanging(to)) != 0 {
        return false;
    }
    {
        let mut s = c.borrow_mut();
        s.folder = text::of(to);
        s.entered = true;
    }
    let shown = if to.is_empty() { text::lit("This PC") } else { text::of(to) };
    text::set_window(item(h, STC1), &shown);
    send(h, CMB2, CB_SETCURSEL, u64::MAX, 0);
    relist(c, h);
    notify(c, h, Event::FolderChange);
    true
}

/// Fill the folder and file lists for the current folder and pattern.
pub fn relist(c: &RefCell<Session>, h: u64) {
    let (folder, pattern, opts) = {
        let s = c.borrow();
        let pat = if !s.pattern.is_empty() {
            s.pattern.clone()
        } else {
            s.spec.filters.get(s.spec.filter).map_or_else(|| text::lit("*.*"), |(_, p)| p.clone())
        };
        (s.folder.clone(), pat, s.spec.opts)
    };
    send(h, LST2, LB_RESETCONTENT, 0, 0);
    send(h, LST1, LB_RESETCONTENT, 0, 0);
    if folder.is_empty() {
        let drives = k::GetLogicalDrives();
        for d in 0..26u16 {
            if drives & (1 << d) != 0 {
                add(h, LST2, LB_ADDSTRING, &[u16::from(b'A') + d, u16::from(b':')]);
            }
        }
        return;
    }
    add(h, LST2, LB_ADDSTRING, &UP);
    let spec = text::cat(&folder, if folder.ends_with(&[u16::from(b'\\')]) { "*" } else { "\\*" }, &[]);
    let z = text::z(&spec);
    let mut data = Win32FindDataW::default();
    let fd = ptr::addr_of(&mut data);
    let f = k::FindFirstFileW(text::addr(&z), fd);
    if f == INVALID_HANDLE_VALUE {
        return;
    }
    loop {
        let n = data.file_name.iter().position(|&u| u == 0).unwrap_or(data.file_name.len());
        let nm = text::of(&data.file_name[..n]);
        let a = data.file_attributes;
        let dots = nm == [u16::from(b'.')] || nm == UP;
        let hidden = a & FILE_ATTRIBUTE_HIDDEN != 0 && opts & SHOW_HIDDEN == 0;
        if !dots && !hidden {
            if a & FILE_ATTRIBUTE_DIRECTORY != 0 {
                add(h, LST2, LB_ADDSTRING, &nm);
            } else if opts & PICK_FOLDERS == 0 && filter::matches(&nm, &pattern) {
                add(h, LST1, LB_ADDSTRING, &nm);
            }
        }
        if k::FindNextFileW(f, fd) == 0 {
            break;
        }
    }
    k::FindClose(f);
}

/// The names selected in the file list.
fn selection_names(h: u64) -> List<W> {
    let mut out = list();
    let n = send(h, LST1, LB_GETSELCOUNT, 0, 0) as i64;
    if n == -1 {
        // A single-selection list.
        if let Some(t) = list_text(h, LST1, send(h, LST1, LB_GETCURSEL, 0, 0)) {
            out.push(t);
        }
        return out;
    }
    if n <= 0 {
        return out;
    }
    let mut idx: List<i32> = list();
    idx.resize(n as usize, 0);
    let got = send(h, LST1, LB_GETSELITEMS, n as u64, idx.as_mut_ptr() as u64) as i64;
    for &i in idx.iter().take(got.max(0) as usize) {
        if let Some(t) = list_text(h, LST1, i as u64) {
            out.push(t);
        }
    }
    out
}

/// The file list's selection changed: the name field shows it (quoted
/// names for several).
fn selected(c: &RefCell<Session>, h: u64) {
    let names = selection_names(h);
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
    } else if let Some(n) = names.first() {
        n.clone()
    } else {
        return;
    };
    text::set_window(item(h, CMB13), &shown);
    notify(c, h, Event::SelChange);
}

/// The full paths the dialog's current selection names: the typed names,
/// else the selected files.
pub fn current_selection(c: &RefCell<Session>, h: u64) -> List<W> {
    let folder = c.borrow().folder.clone();
    let typed = text::window(item(h, CMB13));
    let mut out = list();
    for n in name::split_names(&typed) {
        let mut p = text::new();
        if resolve_into(&folder, n, &mut p) {
            out.push(p);
        }
    }
    out
}

/// The text in the name field.
pub fn typed_name(h: u64) -> W {
    text::window(item(h, CMB13))
}

pub fn set_typed_name(h: u64, s: &[u16]) {
    text::set_window(item(h, CMB13), s);
}

// ------------------------------------------------------------ OK

fn caption(c: &RefCell<Session>, h: u64) -> W {
    let _ = c;
    text::window(h)
}

/// Tell the user `what` about `name` and keep the dialog open.
fn complain(c: &RefCell<Session>, h: u64, name: &[u16], what: &str) {
    let msg = text::cat(name, what, &[]);
    text::message(h, &msg, &caption(c, h), MB_ICONWARNING);
}

fn ask(c: &RefCell<Session>, h: u64, name: &[u16], what: &str) -> bool {
    let msg = text::cat(name, what, &[]);
    text::message(h, &msg, &caption(c, h), MB_YESNO | MB_ICONWARNING) == IDYES
}

/// The extension a name without one gets: under a save, the current
/// type's plain extension when the caller gave a default extension at all
/// (Learn's `SetDefaultExtension`; inferred for the flat functions), else
/// the default extension.
fn default_ext(s: &Session) -> Option<W> {
    let def = s.spec.def_ext.as_ref()?;
    if s.spec.save
        && s.pattern.is_empty()
        && let Some(e) = s.spec.filters.get(s.spec.filter).and_then(|(_, p)| filter::extension_of(p))
    {
        return Some(text::of(e));
    }
    (!def.is_empty()).then(|| def.clone())
}

fn ok(c: &RefCell<Session>, h: u64) {
    let typed = typed_name(h);
    let (folder, opts, save, ext) = {
        let s = c.borrow();
        (s.folder.clone(), s.spec.opts, s.spec.save, default_ext(&s))
    };
    let validate = opts & NO_VALIDATE == 0;
    if opts & PICK_FOLDERS != 0 {
        let chosen = if name::is_blank(&typed) {
            folder.clone()
        } else {
            let mut p = text::new();
            if !resolve_into(&folder, &typed, &mut p) {
                complain(c, h, &typed, "\nThe folder name is not valid.");
                return;
            }
            p
        };
        if chosen.is_empty() {
            return;
        }
        if validate && !is_dir(&chosen) {
            complain(c, h, &typed, "\nPath does not exist.\nCheck the path and try again.");
            return;
        }
        let parent = text::of(name::parent(&chosen));
        let mut paths = list();
        paths.push(chosen);
        let filter = c.borrow().spec.filter;
        finish(c, h, Outcome { folder: parent, paths, filter, readonly: false });
        return;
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
        if !dir.is_empty() && dir != n {
            let mut d = text::new();
            if resolve_into(&folder, dir, &mut d) && !go(c, h, &d, false) {
                return;
            }
        }
        c.borrow_mut().pattern = text::of(pat);
        relist(c, h);
        set_typed_name(h, pat);
        return;
    }
    if names.len() > 1 && opts & MULTI == 0 {
        complain(c, h, &typed, "\nThe file name is not valid.");
        return;
    }
    // One name that is a folder: enter it.
    if names.len() == 1 {
        let mut p = text::new();
        if resolve_into(&folder, names[0], &mut p) && is_dir(&p) {
            if go(c, h, &p, false) {
                set_typed_name(h, &[]);
            }
            return;
        }
    }
    let mut paths = list();
    for n in names.iter() {
        if validate && (name::has_invalid(n) || name::has_wildcard(n)) {
            complain(c, h, n, "\nThe file name is not valid.");
            return;
        }
        let mut p = text::new();
        if !resolve_into(&folder, n, &mut p) {
            complain(c, h, n, "\nThe file name is not valid.");
            return;
        }
        if let Some(e) = ext.as_ref().filter(|_| name::wants_extension(n)) {
            let mut with = text::new();
            let _ = name::with_extension(&p, e, &mut Push(&mut with));
            // An open keeps the name as typed when that file exists.
            if save || !exists(&p) {
                p = with;
            }
        }
        if validate {
            let parent = name::parent(&p);
            if opts & PATH_MUST_EXIST != 0 && !is_dir(parent) {
                complain(c, h, n, "\nPath does not exist.\nCheck the path and try again.");
                return;
            }
            let there = exists(&p);
            if !save && !there && opts & FILE_MUST_EXIST != 0 {
                complain(c, h, name::file_name(&p), "\nFile not found.\nCheck the file name and try again.");
                return;
            }
            if !there
                && opts & CREATE_PROMPT != 0
                && !ask(c, h, name::file_name(&p), "\nThis file does not exist.\nDo you want to create it?")
            {
                return;
            }
            if save && there && opts & OVERWRITE_PROMPT != 0 {
                match notify(c, h, Event::Overwrite(&p)) {
                    1 => {}
                    2 => return,
                    _ => {
                        if !ask(c, h, name::file_name(&p), " already exists.\nDo you want to replace it?") {
                            return;
                        }
                    }
                }
            }
        }
        paths.push(p);
    }
    let first_parent = text::of(name::parent(&paths[0]));
    let readonly = send(h, CHX1, BM_GETCHECK, 0, 0) == 1;
    let filter = c.borrow().spec.filter;
    finish(c, h, Outcome { folder: first_parent, paths, filter, readonly });
}

/// A [`commdlg::Sink`] into one of comdlg32's strings.
pub struct Push<'a>(pub &'a mut W);

impl commdlg::Sink for Push<'_> {
    fn push(&mut self, c: u16) -> bool {
        self.0.push(c);
        true
    }
}

/// The user's choice, offered to the host; the dialog ends unless it
/// refuses.
fn finish(c: &RefCell<Session>, h: u64, o: Outcome) {
    c.borrow_mut().result = Some(o.clone());
    if notify(c, h, Event::FileOk(&o)) != 0 {
        c.borrow_mut().result = None;
        return;
    }
    k::EndDialog(h, 1);
}

/// `IFileDialog::Close(hr)`: end the dialog so `Show` answers `hr`.
pub fn close(h: u64, hr: u32) {
    if let Some(c) = session(h) {
        c.borrow_mut().closed = Some(hr);
        k::EndDialog(h, 0);
    }
}

// ------------------------------------------------------------ CDM_*

/// A `CDM_*` message from the Explorer hook (D753 §3); `None` for one not
/// answered.
fn cdm(c: &RefCell<Session>, h: u64, msg: u32, wp: u64, lp: u64) -> Option<u64> {
    use crate::ofn::{
        CDM_GETFILEPATH, CDM_GETFOLDERIDLIST, CDM_GETFOLDERPATH, CDM_GETSPEC, CDM_HIDECONTROL, CDM_SETCONTROLTEXT,
        CDM_SETDEFEXT,
    };
    let host = c.borrow().spec.host;
    let ansi = match host {
        Host::Ofn(call) => ofn::is_ansi(call),
        _ => false,
    };
    let give = |s: &[u16]| -> u64 {
        // The units (or bytes) needed with the NUL; the text when it fits.
        if ansi {
            let b = text::to_a(s);
            let _ = text::write_a(lp, wp as usize, s);
            b.len() as u64 + 1
        } else {
            let _ = text::write(lp, wp as usize, s);
            s.len() as u64 + 1
        }
    };
    match msg {
        CDM_GETSPEC => Some(give(&typed_name(h))),
        CDM_GETFILEPATH => {
            let folder = c.borrow().folder.clone();
            let mut p = text::new();
            let typed = typed_name(h);
            if !resolve_into(&folder, &typed, &mut p) {
                p = folder;
            }
            Some(give(&p))
        }
        CDM_GETFOLDERPATH => {
            let (entered, folder) = {
                let s = c.borrow();
                (s.entered, s.folder.clone())
            };
            Some(if entered { give(&folder) } else { u64::MAX })
        }
        CDM_GETFOLDERIDLIST => Some(u64::MAX),
        CDM_SETCONTROLTEXT => {
            let t = if ansi { text::read_a(lp) } else { text::read(lp) };
            text::set_window(item(h, wp as u16), &t);
            Some(0)
        }
        CDM_HIDECONTROL => {
            k::ShowWindow(item(h, wp as u16), SW_HIDE);
            Some(0)
        }
        CDM_SETDEFEXT => {
            let t = if ansi { text::read_a(lp) } else { text::read(lp) };
            let t = t.strip_prefix(&[u16::from(b'.')]).map_or(t.clone(), text::of);
            c.borrow_mut().spec.def_ext = Some(t);
            Some(0)
        }
        _ => None,
    }
}

/// Show or hide, and enable or disable, the window of a program's
/// control or item.
pub fn apply_state(h: u64, wid: u16, state: u32) {
    let w = item(h, wid);
    if w == 0 {
        return;
    }
    k::ShowWindow(w, if state & CDCS_VISIBLE != 0 { SW_SHOW } else { SW_HIDE });
    k::EnableWindow(w, u32::from(state & CDCS_ENABLED != 0));
}

/// Window `wid` of dialog `h`.
pub fn control(h: u64, wid: u16) -> u64 {
    item(h, wid)
}

/// Send `msg` to window `wid` of dialog `h`.
pub fn send_to(h: u64, wid: u16, msg: u32, wp: u64, lp: u64) -> u64 {
    send(h, wid, msg, wp, lp)
}

/// Add `s` to combo `wid` of dialog `h`.
pub fn combo_add(h: u64, wid: u16, s: &[u16]) {
    add(h, wid, CB_ADDSTRING, s);
}
