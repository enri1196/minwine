//! The folder dialog of shell32's `SHBrowseForFolder` (D1145): a tree of
//! This PC, its drives and their folders in a dialog made here, as the other
//! dialogs of this DLL are. shell32 loads this DLL for it and calls the
//! private export [`minwine_browse_for_folder`]; the ID lists are shell32's.
//!
//! A folder is read when it is first opened. The tree has no icons, the
//! dialog keeps its size, and a new folder gets its name in a dialog of its
//! own, not in the tree.

use commdlg::browse as rules;
use commdlg::name;
use guest_common::field;
use guest_common::message::{LParam, WParam};
use nt_types::Ptr;
use nt_types::abi::{BrowseInfoW, NmHdr, NmTreeViewW, TvInsertStructW, TvItemExW, Win32FindDataW};

use crate::file::{self, IDCANCEL, IDOK, List};
use crate::handle::{HModule, HTreeItem, Handle, Hwnd, IdList, Pidl, Search, found_name};
use crate::imports as k;
use crate::modal::{self, End, Message, Modal, Running, WM_COMMAND, WM_INITDIALOG, WM_NOTIFY};
use crate::ptr::{GuestFn, GuestPtr, start_of, start_of_mut};
use crate::text::{self, Text, W, until_nul};
use crate::tpl::{self, Tpl};
use crate::window::{Control, Dialog};

const BIF_RETURNONLYFSDIRS: u32 = 0x1;
const BIF_STATUSTEXT: u32 = 0x4;
const BIF_EDITBOX: u32 = 0x10;
const BIF_VALIDATE: u32 = 0x20;
const BIF_NEWDIALOGSTYLE: u32 = 0x40;
const BIF_NONEWFOLDERBUTTON: u32 = 0x200;
const BIF_BROWSEFORCOMPUTER: u32 = 0x1000;
const BIF_BROWSEFORPRINTER: u32 = 0x2000;
const BIF_BROWSEINCLUDEFILES: u32 = 0x4000;

// The callback's messages, and those it may send the dialog.
const BFFM_INITIALIZED: u32 = 1;
const BFFM_SELCHANGED: u32 = 2;
const BFFM_VALIDATEFAILEDA: u32 = 3;
const BFFM_VALIDATEFAILEDW: u32 = 4;
const BFFM_SETSTATUSTEXTA: u32 = 0x464;
const BFFM_ENABLEOK: u32 = 0x465;
const BFFM_SETSELECTIONA: u32 = 0x466;
const BFFM_SETSELECTIONW: u32 = 0x467;
const BFFM_SETSTATUSTEXTW: u32 = 0x468;
const BFFM_SETOKTEXT: u32 = 0x469;
const BFFM_SETEXPANDED: u32 = 0x46A;

// The dialog's controls (minwine's own numbers).
const TITLE: u16 = 0x101;
const STATUS: u16 = 0x102;
const TREE: u16 = 0x103;
const NAME_LABEL: u16 = 0x104;
const NAME: u16 = 0x105;
const NEW_FOLDER: u16 = 0x106;

const TVM_EXPAND: u32 = 0x1102;
const TVM_SELECTITEM: u32 = 0x110B;
const TVM_INSERTITEMW: u32 = 0x1132;
const TVM_SETITEMW: u32 = 0x113F;
const TVN_SELCHANGEDA: i32 = -402;
const TVN_SELCHANGEDW: i32 = -451;
const TVN_ITEMEXPANDINGA: i32 = -405;
const TVN_ITEMEXPANDINGW: i32 = -454;
const TVE_EXPAND: u32 = 2;
const TVGN_CARET: u64 = 9;
const TVI_LAST: HTreeItem = HTreeItem::from_wide(-0xFFFEi64 as u64);
const TVI_SORT: HTreeItem = HTreeItem::from_wide(-0xFFFDi64 as u64);
const TVIF_TEXT_PARAM_CHILDREN: u32 = 0x1 | 0x4 | 0x40;
const TVIF_CHILDREN: u32 = 0x40;
/// TVS_HASBUTTONS | TVS_HASLINES | TVS_LINESATROOT | TVS_SHOWSELALWAYS.
const TREE_STYLE: u32 = 0x1 | 0x2 | 0x4 | 0x20;

const SS_NOPREFIX: u32 = 0x80;
const SS_PATHELLIPSIS: u32 = 0x8000;
const ES_AUTOHSCROLL: u32 = 0x80;
const EM_SETSEL: u32 = 0xB1;
const BS_DEFPUSHBUTTON: u32 = 1;
const MB_ICONWARNING: u32 = 0x30;

const CSIDL_DESKTOP: i32 = 0;
const CSIDL_DRIVES: i32 = 0x11;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const MAX_PATH: usize = 260;
const BACKSLASH: u16 = b'\\' as u16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Desktop,
    Computer,
    Folder,
    File,
}

/// An entry of the tree; its number is the item's `lParam`.
#[derive(Clone)]
struct Node {
    kind: Kind,
    parent: Option<usize>,
    /// The file-system path (none for This PC).
    path: W,
    name: W,
    /// The tree's item.
    item: HTreeItem,
    /// Its folders are in the tree.
    filled: bool,
}

struct State {
    info: BrowseInfoW,
    /// `SHBrowseForFolderA`: which `BFFM_VALIDATEFAILED` is sent.
    ansi: bool,
    nodes: List<Node>,
    selected: Option<usize>,
    /// The callback is told of the selection.
    open: bool,
    /// The answer: its ID list and its display name.
    result: Option<IdList>,
    name: W,
}

type Browsing<'a> = Running<'a, State>;

/// The code of the program's `BFFCALLBACK`: the dialog, one of `BFFM_*`, what
/// that one says, and the program's own value.
type Callback = extern "system" fn(Hwnd, u32, LParam, LParam) -> u32;

/// `PIDLIST_ABSOLUTE minwine_browse_for_folder(BROWSEINFO *, BOOL ansi)`:
/// `SHBrowseForFolderA/W` for shell32, not a Windows export. The title and
/// the display name are in the ANSI code page with `ansi`.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_browse_for_folder(p: GuestPtr<BrowseInfoW>, ansi: u32) -> Pidl {
    let ansi = ansi != 0;
    if p.is_null() {
        return Pidl::null();
    }
    let info = p.read();
    if info.flags & (BIF_BROWSEFORCOMPUTER | BIF_BROWSEFORPRINTER) != 0 {
        crate::NOTED
            .log(0x400, &[b"comdlg32: SHBrowseForFolder: no network to browse for computers or printers (D1145)"]);
        return Pidl::null();
    }
    let title = Text::new(info.title, ansi).read();
    let tpl = build(info.flags, &title);
    init_common_controls();
    let (owner, shown) = (Hwnd::new(info.owner), Text::new(info.display_name, ansi));
    let st = State { info, ansi, nodes: file::list(), selected: None, open: false, result: None, name: text::new() };
    let (end, st) = modal::run(&tpl, owner, st);
    let Some(list) = st.result.filter(|_| end == End::Accepted) else { return Pidl::null() };
    if !shown.is_null() {
        shown.write(MAX_PATH, &st.name[..st.name.len().min(MAX_PATH - 1)]);
    }
    field!(p, BrowseInfoW.image).write(0);
    list.into_raw()
}

/// comctl32's classes, for the tree. The DLL stays loaded, as its classes
/// do.
fn init_common_controls() {
    let dll = k::LoadLibraryExW(text::z(&text::lit("comctl32.dll")).ptr(), Handle::NULL, 0);
    let init = if dll == HModule::NULL { 0 } else { k::GetProcAddress(dll, start_of(b"InitCommonControls\0")) };
    if init != 0 {
        GuestFn::<extern "system" fn()>::new(nt_types::wide(init)).call(());
    }
}

// ------------------------------------------------------------ the dialog

const WIDTH: i16 = 218;

fn build(flags: u32, title: &[u16]) -> Tpl {
    let s = |x: &str| text::lit(x);
    let child = tpl::CHILD;
    let status = flags & BIF_STATUSTEXT != 0 && flags & BIF_NEWDIALOGSTYLE == 0;
    let edit = flags & BIF_EDITBOX != 0;
    let tree_y = if status { 42 } else { 30 };
    let edit_y = tree_y + 122;
    let buttons_y = edit_y + if edit { 20 } else { 0 };
    let mut t = Tpl::new(tpl::DIALOG, WIDTH, buttons_y + 21, &s("Browse For Folder"));
    t.item(tpl::STATIC, child | SS_NOPREFIX, TITLE, 7, 7, WIDTH - 14, 18, title);
    if status {
        t.item(tpl::STATIC, child | SS_NOPREFIX | SS_PATHELLIPSIS, STATUS, 7, 29, WIDTH - 14, 9, &[]);
    }
    let tree = child | tpl::WS_BORDER | tpl::WS_TABSTOP | TREE_STYLE;
    t.item_of(&s("SysTreeView32"), tree, TREE, 7, tree_y, WIDTH - 14, 116, &[]);
    if edit {
        t.item(tpl::STATIC, child, NAME_LABEL, 7, edit_y + 2, 28, 9, &s("&Folder:"));
        let e = child | tpl::WS_BORDER | tpl::WS_TABSTOP | ES_AUTOHSCROLL;
        t.item(tpl::EDIT, e, NAME, 37, edit_y, WIDTH - 44, 12, &[]);
    }
    let button = child | tpl::WS_TABSTOP;
    if flags & BIF_NEWDIALOGSTYLE != 0 && flags & BIF_NONEWFOLDERBUTTON == 0 {
        t.item(tpl::BUTTON, button, NEW_FOLDER, 7, buttons_y, 72, 14, &s("&Make New Folder"));
    }
    t.item(tpl::BUTTON, button | BS_DEFPUSHBUTTON, IDOK, WIDTH - 111, buttons_y, 50, 14, &s("OK"));
    t.item(tpl::BUTTON, button, IDCANCEL, WIDTH - 57, buttons_y, 50, 14, &s("Cancel"));
    t
}

/// The dialog's tree view.
#[derive(Clone, Copy)]
struct Tree(Control);

impl Tree {
    /// Put an item under `parent`, whose number is `n`.
    fn insert(self, parent: HTreeItem, after: HTreeItem, name: &[u16], n: usize, children: bool) -> HTreeItem {
        let name = text::z(name);
        let mut ins = TvInsertStructW {
            parent: nt_types::narrow(parent.wide()),
            after: nt_types::narrow(after.wide()),
            item: TvItemExW {
                mask: TVIF_TEXT_PARAM_CHILDREN,
                text: name.ptr().arg(),
                children: i32::from(children),
                lparam: nt_types::narrow(n as u64),
                ..TvItemExW::default()
            },
        };
        HTreeItem::from_wide(self.0.send(TVM_INSERTITEMW, WParam::ZERO, LParam::at(GuestPtr::of(&mut ins))) as u64)
    }

    /// Whether `item` is shown with something to open.
    fn set_children(self, item: HTreeItem, children: bool) {
        let mut it = TvItemExW {
            mask: TVIF_CHILDREN,
            item: nt_types::narrow(item.wide()),
            children: i32::from(children),
            ..TvItemExW::default()
        };
        self.0.send(TVM_SETITEMW, WParam::ZERO, LParam::at(GuestPtr::of(&mut it)));
    }

    fn expand(self, item: HTreeItem) {
        self.0.send(TVM_EXPAND, WParam::number(u64::from(TVE_EXPAND)), LParam::number(item.wide()));
    }

    fn select(self, item: HTreeItem) {
        self.0.send(TVM_SELECTITEM, WParam::number(TVGN_CARET), LParam::number(item.wide()));
    }
}

impl Modal for State {
    fn message(dialog: Browsing, m: Message) -> Ptr {
        Ptr::from(dialog.answer(m))
    }
}

impl Browsing<'_> {
    /// Whether the message is one the dialog handles.
    fn answer(self, m: Message) -> bool {
        let h = self.window;
        match m.id {
            WM_INITDIALOG => self.init(),
            WM_COMMAND => match (m.wp.low(), m.wp.high()) {
                (IDOK, 0) => self.ok(),
                (IDCANCEL, 0) => h.end(false),
                (NEW_FOLDER, 0) => self.make_folder(),
                _ => return false,
            },
            WM_NOTIFY => return self.tree_notified(m.lp),
            BFFM_SETSTATUSTEXTA | BFFM_SETSTATUSTEXTW => {
                let t = Text::at(m.lp.ptr::<u16>(), m.id == BFFM_SETSTATUSTEXTA).read();
                let status = h.item(STATUS);
                if status.exists() {
                    status.set_text(&t);
                }
            }
            BFFM_ENABLEOK => h.item(IDOK).enable(!m.lp.is_zero()),
            BFFM_SETOKTEXT => h.item(IDOK).set_text(&text::read(m.lp.ptr())),
            BFFM_SETSELECTIONA | BFFM_SETSELECTIONW | BFFM_SETEXPANDED => {
                let n = if m.wp == WParam::ZERO {
                    self.find_list(m.lp.ptr())
                } else {
                    self.find_path(&Text::at(m.lp.ptr::<u16>(), m.id == BFFM_SETSELECTIONA).read())
                };
                if let Some(n) = n {
                    let at = self.item(n);
                    if m.id == BFFM_SETEXPANDED { self.tree().expand(at) } else { self.tree().select(at) }
                }
            }
            _ => return false,
        }
        true
    }

    fn tree(self) -> Tree {
        Tree(self.window.item(TREE))
    }

    /// `WM_NOTIFY`: whether it is one of the tree's that the dialog handles.
    fn tree_notified(self, lp: LParam) -> bool {
        let hdr = lp.ptr::<NmHdr>();
        if field!(hdr, NmHdr.id_from).read() as u16 != TREE {
            return false;
        }
        let p = lp.ptr::<NmTreeViewW>();
        match field!(hdr, NmHdr.code).read() as i32 {
            TVN_ITEMEXPANDINGA | TVN_ITEMEXPANDINGW => {
                if field!(p, NmTreeViewW.action).read() & 3 == TVE_EXPAND {
                    self.fill(nt_types::wide_s(p.read().new.lparam) as usize);
                }
            }
            TVN_SELCHANGEDA | TVN_SELCHANGEDW => {
                let new = p.read().new;
                self.selected((new.item != 0).then(|| nt_types::wide_s(new.lparam) as usize));
            }
            _ => return false,
        }
        true
    }

    /// Is `flag` asked for?
    fn asked(self, flag: u32) -> bool {
        self.state.borrow().info.flags & flag != 0
    }

    /// The tree's item of entry `n`.
    fn item(self, n: usize) -> HTreeItem {
        self.state.borrow().nodes[n].item
    }

    fn node(self, n: usize) -> Node {
        self.state.borrow().nodes[n].clone()
    }

    /// The first entry that `is` one looked for.
    fn position(self, is: impl Fn(&Node) -> bool) -> Option<usize> {
        self.state.borrow().nodes.iter().position(is)
    }

    /// Call the program's callback, if it has one: its answer, or 0.
    fn tell(self, msg: u32, lp: LParam) -> u32 {
        let (f, param) = {
            let s = self.state.borrow();
            (s.info.callback, LParam::number(nt_types::wide_s(s.info.param)))
        };
        if f == 0 {
            return 0;
        }
        GuestFn::<Callback>::new(nt_types::wide(f)).call((self.window.hwnd(), msg, lp, param))
    }

    fn init(self) {
        // The root: the desktop, or the folder the program gave.
        let root = Pidl::new(nt_types::wide(self.state.borrow().info.root));
        let (kind, path) = if root.is_null() { (Kind::Desktop, desktop()) } else { list_kind(root) };
        let name = match kind {
            Kind::Desktop => text::lit("Desktop"),
            Kind::Computer => text::lit("This PC"),
            _ => text::of(display(&path)),
        };
        let top = self.add(None, kind, path, &name, true, TVI_LAST);
        self.tree().expand(self.item(top));
        // This PC opens with the desktop, which shows the drives.
        if let Some(pc) = self.position(|n| n.kind == Kind::Computer) {
            self.tree().expand(self.item(pc));
        }
        // The root is selected when the callback first hears of the dialog, so
        // that what it sets then stays; it is told of that selection after.
        self.tree().select(self.item(top));
        self.state.borrow_mut().open = true;
        self.tell(BFFM_INITIALIZED, LParam::ZERO);
        if self.state.borrow().selected == Some(top) {
            self.tell_selection(top);
        }
    }

    // -------------------------------------------------------- the tree

    /// Put an entry in the tree; its number.
    fn add(self, parent: Option<usize>, kind: Kind, path: W, name: &[u16], children: bool, after: HTreeItem) -> usize {
        let (n, under) = {
            let mut s = self.state.borrow_mut();
            let under = parent.map_or(HTreeItem::NULL, |p| s.nodes[p].item);
            s.nodes.push(Node { kind, parent, path, name: text::of(name), item: HTreeItem::NULL, filled: false });
            (s.nodes.len() - 1, under)
        };
        let item = self.tree().insert(under, after, name, n, children);
        self.state.borrow_mut().nodes[n].item = item;
        n
    }

    /// Put what entry `n` holds in the tree, the first time it is opened.
    fn fill(self, n: usize) {
        let (kind, path) = {
            let mut s = self.state.borrow_mut();
            let Some(node) = s.nodes.get_mut(n) else { return };
            if core::mem::replace(&mut node.filled, true) {
                return;
            }
            (node.kind, node.path.clone())
        };
        let files = self.asked(BIF_BROWSEINCLUDEFILES);
        if kind == Kind::Desktop {
            self.add(Some(n), Kind::Computer, text::new(), &text::lit("This PC"), true, TVI_LAST);
        }
        if kind == Kind::Computer {
            file::each_drive(|d| {
                let root = text::of(&[d, u16::from(b':'), BACKSLASH]);
                let more = opens(&root, files);
                self.add(Some(n), Kind::Folder, root.clone(), &root, more, TVI_LAST);
            });
            return;
        }
        let mut found: List<(W, bool)> = file::list();
        entries(&path, |name, folder| {
            if folder || files {
                found.push((text::of(name), folder));
            }
            true
        });
        // Folders before files, each in the tree's order.
        for folders in [true, false] {
            for (name, _) in found.iter().filter(|(_, f)| *f == folders) {
                let p = join(&path, name);
                let more = folders && opens(&p, files);
                let after = if folders && kind != Kind::Desktop { TVI_SORT } else { TVI_LAST };
                self.add(Some(n), if folders { Kind::Folder } else { Kind::File }, p, name, more, after);
            }
        }
        if self.position(|m| m.parent == Some(n)).is_none() {
            self.tree().set_children(self.item(n), false);
        }
    }

    /// The entry for the ID list at `list`.
    fn find_list(self, list: Pidl) -> Option<usize> {
        if list.is_null() {
            return None;
        }
        match list_kind(list) {
            (Kind::Folder, p) => self.find_path(&p),
            (kind, _) => self.position(|n| n.kind == kind),
        }
    }

    /// The entry for `path`, its folders put in the tree down to it; `None`
    /// when it does not exist or is not under the root.
    fn find_path(self, path: &[u16]) -> Option<usize> {
        if !file::exists(path) {
            return None;
        }
        let top = self.state.borrow().nodes.first().map(|n| n.kind)?;
        let mut at = match top {
            Kind::Desktop | Kind::Computer => {
                let pc = self.position(|n| n.kind == Kind::Computer)?;
                self.fill(pc);
                self.position(|n| n.parent == Some(pc) && rules::below(&n.path, path).is_some())?
            }
            _ => 0,
        };
        let root = self.node(at).path;
        for part in rules::below(&root, path)? {
            self.fill(at);
            at = match self.position(|n| n.parent == Some(at) && rules::same(&n.name, part)) {
                Some(n) => n,
                None => {
                    // A hidden folder on the way: named, it is shown.
                    let p = join(&self.node(at).path, part);
                    if !file::is_dir(&p) {
                        return None;
                    }
                    self.tree().set_children(self.item(at), true);
                    let more = opens(&p, self.asked(BIF_BROWSEINCLUDEFILES));
                    self.add(Some(at), Kind::Folder, p, part, more, TVI_SORT)
                }
            };
        }
        Some(at)
    }

    /// The tree's selection moved to entry `n`.
    fn selected(self, n: Option<usize>) {
        self.state.borrow_mut().selected = n;
        let Some(n) = n else { return };
        let node = self.node(n);
        let real = node.kind == Kind::Folder || node.kind == Kind::Desktop && !node.path.is_empty();
        self.window.item(IDOK).enable(real || !self.asked(BIF_RETURNONLYFSDIRS));
        let make = self.window.item(NEW_FOLDER);
        if make.exists() {
            make.enable(real);
        }
        let edit = self.window.item(NAME);
        if edit.exists() {
            edit.set_text(&node.name);
        }
        if self.state.borrow().open {
            self.tell_selection(n);
        }
    }

    /// `BFFM_SELCHANGED` for entry `n`.
    fn tell_selection(self, n: usize) {
        if let Some(list) = self.node(n).list() {
            self.tell(BFFM_SELCHANGED, LParam::at(list.pidl()));
        }
    }

    fn ok(self) {
        let Some(n) = self.state.borrow().selected else { return };
        let node = self.node(n);
        let edit = self.window.item(NAME);
        let typed = if edit.exists() { edit.text() } else { text::new() };
        let (mut list, mut shown) = (None, node.name.clone());
        if !name::is_blank(&typed) && typed != node.name {
            // A name typed: a path, or a folder in the selected one.
            let p = typed_path(&node.path, &typed);
            let there = if self.asked(BIF_BROWSEINCLUDEFILES) { file::exists(&p) } else { file::is_dir(&p) };
            if there {
                (list, shown) = (IdList::of_path(&p), text::of(display(&p)));
            } else if self.asked(BIF_VALIDATE) {
                let refused = if self.state.borrow().ansi { self.refuse_a(&typed) } else { self.refuse_w(&typed) };
                if refused == 0 {
                    self.window.end(false);
                }
                return;
            }
        }
        let list = list.or_else(|| node.list());
        {
            let mut s = self.state.borrow_mut();
            (s.result, s.name) = (list, shown);
        }
        self.window.end(true);
    }

    /// `BFFM_VALIDATEFAILEDA` for the name `typed`.
    fn refuse_a(self, typed: &[u16]) -> u32 {
        let mut name = text::to_a(typed);
        name.push(0);
        self.tell(BFFM_VALIDATEFAILEDA, LParam::at(start_of(&name)))
    }

    /// `BFFM_VALIDATEFAILEDW` for the name `typed`.
    fn refuse_w(self, typed: &[u16]) -> u32 {
        self.tell(BFFM_VALIDATEFAILEDW, LParam::at(text::z(typed).ptr()))
    }

    /// "Make New Folder": ask for a name, make the folder in the selected one
    /// and select it.
    fn make_folder(self) {
        let Some(at) = self.state.borrow().selected else { return };
        let dir = self.node(at).path;
        if dir.is_empty() {
            return;
        }
        let offered = (1..1000).find_map(|n| {
            let mut b = commdlg::Buf::<32>::new();
            rules::new_folder(n, &mut b);
            (!file::exists(&join(&dir, b.units()))).then(|| text::of(b.units()))
        });
        let Some(given) = Naming::ask(self.window, offered.unwrap_or_else(text::new)) else { return };
        let path = join(&dir, &given);
        let bad = name::is_blank(&given)
            || name::has_wildcard(&given)
            || name::has_invalid(&given)
            || given.iter().any(|&u| u == BACKSLASH || u == u16::from(b'/') || u == u16::from(b':'));
        if bad || k::CreateDirectoryW(text::z(&path).ptr(), GuestPtr::null()) == 0 {
            let msg = text::cat(&given, "\nThe folder could not be made.", &[]);
            self.window.message(&msg, &text::lit("Make New Folder"), MB_ICONWARNING);
            return;
        }
        self.tree().set_children(self.item(at), true);
        self.fill(at);
        let there = self.position(|m| m.parent == Some(at) && rules::same(&m.name, &given));
        let n = there.unwrap_or_else(|| self.add(Some(at), Kind::Folder, path, &given, false, TVI_SORT));
        self.tree().select(self.item(n));
    }
}

impl Node {
    /// Its ID list.
    fn list(&self) -> Option<IdList> {
        let csidl = match self.kind {
            Kind::Desktop => CSIDL_DESKTOP,
            Kind::Computer => CSIDL_DRIVES,
            _ => return IdList::of_path(&self.path),
        };
        let mut out = Pidl::null();
        if k::SHGetFolderLocation(Hwnd::NULL, csidl, Handle::NULL, 0, GuestPtr::of(&mut out)) != 0 {
            return None;
        }
        IdList::given(out)
    }
}

/// The desktop folder's path (empty when there is none).
fn desktop() -> W {
    let mut b = [0u16; MAX_PATH];
    if k::SHGetFolderPathW(Hwnd::NULL, CSIDL_DESKTOP, Handle::NULL, 0, start_of_mut(&mut b)) != 0 {
        return text::new();
    }
    text::of(until_nul(&b))
}

/// What the ID list at `list` names.
fn list_kind(list: Pidl) -> (Kind, W) {
    let mut b = [0u16; MAX_PATH];
    // The desktop's list has no item: its size is its terminator's.
    if k::ILGetSize(list) <= 2 {
        return (Kind::Desktop, desktop());
    }
    if k::SHGetPathFromIDListW(list, start_of_mut(&mut b)) == 0 {
        return (Kind::Computer, text::new());
    }
    (Kind::Folder, text::of(until_nul(&b)))
}

/// What a path is called in the tree: its last name, a drive as "C:\".
fn display(path: &[u16]) -> &[u16] {
    if path.len() <= 3 { path } else { name::file_name(path) }
}

/// `dir` and a name in it.
fn join(dir: &[u16], n: &[u16]) -> W {
    text::cat(dir, if dir.ends_with(&[BACKSLASH]) { "" } else { "\\" }, n)
}

/// Each entry of the folder `dir` that is not hidden, until `f` says stop.
fn entries(dir: &[u16], mut f: impl FnMut(&[u16], bool) -> bool) {
    if dir.is_empty() {
        return;
    }
    let mut data = Win32FindDataW::default();
    let Some(search) = Search::first(&join(dir, &[u16::from(b'*')]), &mut data) else { return };
    loop {
        let (name, a) = (found_name(&data), data.file_attributes);
        let dots = name.iter().all(|&u| u == u16::from(b'.'));
        if !dots && a & FILE_ATTRIBUTE_HIDDEN == 0 && !f(name, a & FILE_ATTRIBUTE_DIRECTORY != 0) {
            break;
        }
        if !search.next(&mut data) {
            break;
        }
    }
}

/// Whether the folder `dir` opens to anything the tree shows.
fn opens(dir: &[u16], files: bool) -> bool {
    let mut any = false;
    entries(dir, |_, folder| {
        any = folder || files;
        !any
    });
    any
}

/// What `typed` names from the folder `dir`.
fn typed_path(dir: &[u16], typed: &[u16]) -> W {
    let drive = text::lit("C:\\");
    // This PC has no path: only an absolute one is one in it.
    let dir = match dir {
        [] if name::root_len(typed) == 0 => return text::new(),
        [] => &drive,
        d => d,
    };
    let mut out = text::new();
    if name::resolve(dir, typed, &mut file::Push(&mut out)) { out } else { text::new() }
}

// ------------------------------------------------------------ Make New Folder

/// The dialog that asks for a new folder's name: the name offered, then the
/// one given.
struct Naming(W);

impl Naming {
    /// Ask over `owner`; `None` when the user cancels.
    fn ask(owner: Dialog, offered: W) -> Option<W> {
        let s = |x: &str| text::lit(x);
        let mut t = Tpl::new(tpl::DIALOG, 180, 51, &s("Make New Folder"));
        t.item(tpl::STATIC, tpl::CHILD, NAME_LABEL, 7, 9, 28, 9, &s("&Name:"));
        let e = tpl::CHILD | tpl::WS_BORDER | tpl::WS_TABSTOP | ES_AUTOHSCROLL;
        t.item(tpl::EDIT, e, NAME, 37, 7, 136, 12, &[]);
        let button = tpl::CHILD | tpl::WS_TABSTOP;
        t.item(tpl::BUTTON, button | BS_DEFPUSHBUTTON, IDOK, 69, 30, 50, 14, &s("OK"));
        t.item(tpl::BUTTON, button, IDCANCEL, 123, 30, 50, 14, &s("Cancel"));
        let (end, given) = modal::run(&t, owner.hwnd(), Naming(offered));
        (end == End::Accepted).then_some(given.0)
    }
}

impl Modal for Naming {
    fn message(dialog: Running<Self>, m: Message) -> Ptr {
        let h = dialog.window;
        match (m.id, m.wp.low()) {
            (WM_INITDIALOG, _) => {
                let offered = dialog.state.borrow().0.clone();
                h.item(NAME).set_text(&offered);
                h.item(NAME).send(EM_SETSEL, WParam::ZERO, LParam::number(u64::MAX));
            }
            (WM_COMMAND, IDOK) => {
                let typed = h.item(NAME).text();
                dialog.state.borrow_mut().0 = typed;
                h.end(true);
            }
            (WM_COMMAND, IDCANCEL) => h.end(false),
            _ => return 0,
        }
        1
    }
}
