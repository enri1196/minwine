//! The folder dialog of shell32's `SHBrowseForFolder` (D1145): a tree of
//! This PC, its drives and their folders in a dialog made here, as the other
//! dialogs of this DLL are. shell32 loads this DLL for it and calls the
//! private export [`minwine_browse_for_folder`]; the ID lists are shell32's.
//!
//! A folder is read when it is first opened. The tree has no icons, the
//! dialog keeps its size, and a new folder gets its name in a dialog of its
//! own, not in the tree.

use core::cell::RefCell;
use core::mem::size_of;

use commdlg::browse as rules;
use commdlg::name;
use guest_common::field;
use nt_types::abi::{BrowseInfoW, NmHdr, NmTreeViewW, TvInsertStructW, TvItemExW, Win32FindDataW};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::file::{self, IDCANCEL, IDOK, List, WM_COMMAND, WM_INITDIALOG, WM_NCDESTROY, WM_NOTIFY};
use crate::imports::{self as k, ProcessHeap};
use crate::prop;
use crate::ptr::{self, GuestPtr, addr_of};
use crate::text::{self, W};
use crate::tpl::{self, Tpl};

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
const TVI_LAST: u32 = 0xFFFF_0002;
const TVI_SORT: u32 = 0xFFFF_0003;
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
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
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
    item: u64,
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
    result: u64,
    name: W,
}

type St = RefCell<State>;

/// Is `flag` asked for?
fn asked(c: &St, flag: u32) -> bool {
    c.borrow().info.flags & flag != 0
}

/// `PIDLIST_ABSOLUTE minwine_browse_for_folder(BROWSEINFO *, BOOL ansi)`:
/// `SHBrowseForFolderA/W` for shell32, not a Windows export. The title and
/// the display name are in the ANSI code page with `ansi`.
#[unsafe(no_mangle)]
pub extern "system" fn minwine_browse_for_folder(p: Ptr, ansi: u32) -> Ptr {
    let p = GuestPtr::<BrowseInfoW>::new(wide(p));
    if p.addr() == 0 {
        return 0;
    }
    let info = p.read();
    if info.flags & (BIF_BROWSEFORCOMPUTER | BIF_BROWSEFORPRINTER) != 0 {
        crate::NOTED
            .log(0x400, &[b"comdlg32: SHBrowseForFolder: no network to browse for computers or printers (D1145)"]);
        return 0;
    }
    let title = if ansi != 0 { text::read_a(wide(info.title)) } else { text::read(wide(info.title)) };
    let tpl = build(info.flags, &title);
    let st =
        State { info, ansi: ansi != 0, nodes: file::list(), selected: None, open: false, result: 0, name: text::new() };
    init_common_controls();
    let b = alloc::boxed::Box::new_in(RefCell::new(st), ProcessHeap::new());
    let (raw, heap) = alloc::boxed::Box::into_raw_with_allocator(b);
    let f = dialog_proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    let r = k::DialogBoxIndirectParamW(0, tpl.addr(), wide_s(info.owner), f as usize as u64, raw as u64);
    let st = ptr::unleak(raw, heap).into_inner();
    if r != 1 || st.result == 0 {
        return 0;
    }
    let display = wide(info.display_name);
    if display != 0 {
        let cut = &st.name[..st.name.len().min(MAX_PATH - 1)];
        if ansi != 0 {
            text::write_a(display, MAX_PATH, cut);
        } else {
            text::write(display, MAX_PATH, cut);
        }
    }
    field!(p, BrowseInfoW.image).write(0);
    narrow(st.result)
}

/// comctl32's classes, for the tree. The DLL stays loaded, as its classes
/// do.
fn init_common_controls() {
    let dll = text::z(&text::lit("comctl32.dll"));
    let m = k::LoadLibraryExW(text::addr(&dll), 0, 0);
    let f = if m == 0 { 0 } else { k::GetProcAddress(m, c"InitCommonControls".as_ptr() as u64) };
    if f != 0 {
        ptr::call0(f);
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

fn item(h: u64, id: u16) -> u64 {
    k::GetDlgItem(h, i32::from(id))
}

fn tree(h: u64, msg: u32, wp: u64, lp: u64) -> u64 {
    k::SendMessageW(item(h, TREE), msg, wp, lp)
}

extern "system" fn dialog_proc(h: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64 {
    let (h, wp, lp) = (wide_s(h), wide(wp), wide_s(lp));
    if msg == WM_INITDIALOG {
        prop::set(h, lp);
    }
    let s = prop::get(h);
    if s == 0 {
        return 0;
    }
    let c = ptr::leaked::<St>(s);
    match msg {
        WM_INITDIALOG => {
            init(c, h);
            1
        }
        WM_NCDESTROY => {
            prop::remove(h);
            0
        }
        WM_COMMAND => {
            match (wp as u16, (wp >> 16) as u16) {
                (IDOK, 0) => ok(c, h),
                (IDCANCEL, 0) => {
                    k::EndDialog(h, 0);
                }
                (NEW_FOLDER, 0) => make_folder(c, h),
                _ => return 0,
            }
            1
        }
        WM_NOTIFY => {
            let hdr = GuestPtr::<NmHdr>::new(lp);
            if field!(hdr, NmHdr.id_from).read() as u16 != TREE {
                return 0;
            }
            let p = GuestPtr::<NmTreeViewW>::new(lp);
            match field!(hdr, NmHdr.code).read() as i32 {
                TVN_ITEMEXPANDINGA | TVN_ITEMEXPANDINGW => {
                    if field!(p, NmTreeViewW.action).read() & 3 == TVE_EXPAND {
                        fill(c, h, wide_s(p.read().new.lparam) as usize);
                    }
                }
                TVN_SELCHANGEDA | TVN_SELCHANGEDW => {
                    let new = p.read().new;
                    selected(c, h, (new.item != 0).then(|| wide_s(new.lparam) as usize));
                }
                _ => return 0,
            }
            1
        }
        BFFM_SETSTATUSTEXTA | BFFM_SETSTATUSTEXTW => {
            let t = if msg == BFFM_SETSTATUSTEXTA { text::read_a(lp) } else { text::read(lp) };
            let to = item(h, STATUS);
            if to != 0 {
                text::set_window(to, &t);
            }
            1
        }
        BFFM_ENABLEOK => {
            k::EnableWindow(item(h, IDOK), u32::from(lp != 0));
            1
        }
        BFFM_SETOKTEXT => {
            text::set_window(item(h, IDOK), &text::read(lp));
            1
        }
        BFFM_SETSELECTIONA | BFFM_SETSELECTIONW | BFFM_SETEXPANDED => {
            let n = match wp {
                0 => find_list(c, h, lp),
                _ => {
                    let t = if msg == BFFM_SETSELECTIONA { text::read_a(lp) } else { text::read(lp) };
                    find_path(c, h, &t)
                }
            };
            if let Some(n) = n {
                let at = c.borrow().nodes[n].item;
                if msg == BFFM_SETEXPANDED {
                    tree(h, TVM_EXPAND, u64::from(TVE_EXPAND), at);
                } else {
                    tree(h, TVM_SELECTITEM, TVGN_CARET, at);
                }
            }
            1
        }
        _ => 0,
    }
}

/// The program's callback, if it has one.
fn tell(c: &St, h: u64, msg: u32, lp: u64) -> u32 {
    let (f, param) = {
        let s = c.borrow();
        (wide(s.info.callback), wide_s(s.info.param))
    };
    if f == 0 { 0 } else { ptr::call4(f, h, u64::from(msg), lp, param) as u32 }
}

fn init(c: &St, h: u64) {
    // The root: the desktop, or the folder the program gave.
    let root = wide(c.borrow().info.root);
    let (kind, path) = if root == 0 { (Kind::Desktop, desktop()) } else { list_kind(root) };
    let name = match kind {
        Kind::Desktop => text::lit("Desktop"),
        Kind::Computer => text::lit("This PC"),
        _ => text::of(display(&path)),
    };
    let top = add(c, h, None, kind, path, &name, true, TVI_LAST);
    let at = c.borrow().nodes[top].item;
    tree(h, TVM_EXPAND, u64::from(TVE_EXPAND), at);
    // This PC opens with the desktop, which shows the drives.
    let pc = c.borrow().nodes.iter().find(|n| n.kind == Kind::Computer).map(|n| n.item);
    if let Some(pc) = pc {
        tree(h, TVM_EXPAND, u64::from(TVE_EXPAND), pc);
    }
    // The root is selected when the callback first hears of the dialog, so
    // that what it sets then stays; it is told of that selection after.
    tree(h, TVM_SELECTITEM, TVGN_CARET, at);
    c.borrow_mut().open = true;
    tell(c, h, BFFM_INITIALIZED, 0);
    if c.borrow().selected == Some(top) {
        tell_selection(c, h, top);
    }
}

/// The desktop folder's path (empty when there is none).
fn desktop() -> W {
    let mut b = [0u16; MAX_PATH];
    if k::SHGetFolderPathW(0, CSIDL_DESKTOP, 0, 0, addr_of(&mut b)) != 0 {
        return text::new();
    }
    text::of(&b[..b.iter().position(|&u| u == 0).unwrap_or(0)])
}

/// What the ID list at `list` names.
fn list_kind(list: u64) -> (Kind, W) {
    let mut b = [0u16; MAX_PATH];
    // The desktop's list has no item: its size is its terminator's.
    if k::ILGetSize(list) <= 2 {
        return (Kind::Desktop, desktop());
    }
    if k::SHGetPathFromIDListW(list, addr_of(&mut b)) == 0 {
        return (Kind::Computer, text::new());
    }
    (Kind::Folder, text::of(&b[..b.iter().position(|&u| u == 0).unwrap_or(0)]))
}

/// What a path is called in the tree: its last name, a drive as "C:\".
fn display(path: &[u16]) -> &[u16] {
    if path.len() <= 3 { path } else { name::file_name(path) }
}

/// `dir` and a name in it.
fn join(dir: &[u16], n: &[u16]) -> W {
    text::cat(dir, if dir.ends_with(&[BACKSLASH]) { "" } else { "\\" }, n)
}

// ------------------------------------------------------------ the tree

/// Put an entry in the tree; its number.
#[allow(clippy::too_many_arguments)]
fn add(c: &St, h: u64, parent: Option<usize>, kind: Kind, path: W, name: &[u16], children: bool, after: u32) -> usize {
    let (n, under) = {
        let mut s = c.borrow_mut();
        let under = parent.map_or(0, |p| s.nodes[p].item);
        s.nodes.push(Node { kind, parent, path, name: text::of(name), item: 0, filled: false });
        (s.nodes.len() - 1, under)
    };
    let z = text::z(name);
    let mut ins = TvInsertStructW {
        parent: narrow(under),
        after: narrow(u64::from(after) | if size_of::<Ptr>() == 8 { 0xFFFF_FFFF_0000_0000 } else { 0 }),
        item: TvItemExW {
            mask: TVIF_TEXT_PARAM_CHILDREN,
            text: narrow(text::addr(&z)),
            children: i32::from(children),
            lparam: narrow(n as u64),
            ..TvItemExW::default()
        },
    };
    let at = tree(h, TVM_INSERTITEMW, 0, GuestPtr::of(&mut ins).addr());
    c.borrow_mut().nodes[n].item = at;
    n
}

/// Each entry of the folder `dir` that is not hidden, until `f` says stop.
fn entries(dir: &[u16], mut f: impl FnMut(&[u16], bool) -> bool) {
    if dir.is_empty() {
        return;
    }
    let spec = text::z(&join(dir, &[u16::from(b'*')]));
    let mut data = Win32FindDataW::default();
    let fd = addr_of(&mut data);
    let find = k::FindFirstFileW(text::addr(&spec), fd);
    if find == INVALID_HANDLE_VALUE {
        return;
    }
    loop {
        let n = data.file_name.iter().position(|&u| u == 0).unwrap_or(data.file_name.len());
        let (name, a) = (&data.file_name[..n], data.file_attributes);
        let dots = name.iter().all(|&u| u == u16::from(b'.'));
        if !dots && a & FILE_ATTRIBUTE_HIDDEN == 0 && !f(name, a & FILE_ATTRIBUTE_DIRECTORY != 0) {
            break;
        }
        if k::FindNextFileW(find, fd) == 0 {
            break;
        }
    }
    k::FindClose(find);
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

/// Put what entry `n` holds in the tree, the first time it is opened.
fn fill(c: &St, h: u64, n: usize) {
    let (kind, path) = {
        let mut s = c.borrow_mut();
        let Some(node) = s.nodes.get_mut(n) else { return };
        if core::mem::replace(&mut node.filled, true) {
            return;
        }
        (node.kind, node.path.clone())
    };
    let files = asked(c, BIF_BROWSEINCLUDEFILES);
    if kind == Kind::Desktop {
        add(c, h, Some(n), Kind::Computer, text::new(), &text::lit("This PC"), true, TVI_LAST);
    }
    if kind == Kind::Computer {
        let drives = k::GetLogicalDrives();
        for d in (0..26u16).filter(|d| drives & (1 << d) != 0) {
            let root = text::of(&[u16::from(b'A') + d, u16::from(b':'), BACKSLASH]);
            let more = opens(&root, files);
            add(c, h, Some(n), Kind::Folder, root.clone(), &root, more, TVI_LAST);
        }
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
            add(c, h, Some(n), if folders { Kind::Folder } else { Kind::File }, p, name, more, after);
        }
    }
    if c.borrow().nodes.iter().all(|m| m.parent != Some(n)) {
        childless(c, h, n, false);
    }
}

/// Whether entry `n` is shown with something to open.
fn childless(c: &St, h: u64, n: usize, more: bool) {
    let mut it = TvItemExW {
        mask: TVIF_CHILDREN,
        item: narrow(c.borrow().nodes[n].item),
        children: i32::from(more),
        ..TvItemExW::default()
    };
    tree(h, TVM_SETITEMW, 0, GuestPtr::of(&mut it).addr());
}

/// The entry for the ID list at `list`.
fn find_list(c: &St, h: u64, list: u64) -> Option<usize> {
    if list == 0 {
        return None;
    }
    match list_kind(list) {
        (Kind::Folder, p) => find_path(c, h, &p),
        (kind, _) => c.borrow().nodes.iter().position(|n| n.kind == kind),
    }
}

/// The entry for `path`, its folders put in the tree down to it; `None`
/// when it does not exist or is not under the root.
fn find_path(c: &St, h: u64, path: &[u16]) -> Option<usize> {
    if !file::exists(path) {
        return None;
    }
    let top = c.borrow().nodes.first().map(|n| n.kind)?;
    let mut at = match top {
        Kind::Desktop | Kind::Computer => {
            let pc = c.borrow().nodes.iter().position(|n| n.kind == Kind::Computer)?;
            fill(c, h, pc);
            let s = c.borrow();
            s.nodes.iter().position(|n| n.parent == Some(pc) && rules::below(&n.path, path).is_some())?
        }
        _ => 0,
    };
    let root = c.borrow().nodes[at].path.clone();
    for part in rules::below(&root, path)? {
        fill(c, h, at);
        let next = c.borrow().nodes.iter().position(|n| n.parent == Some(at) && rules::same(&n.name, part));
        at = match next {
            Some(n) => n,
            None => {
                // A hidden folder on the way: named, it is shown.
                let p = join(&c.borrow().nodes[at].path, part);
                if !file::is_dir(&p) {
                    return None;
                }
                childless(c, h, at, true);
                let more = opens(&p, asked(c, BIF_BROWSEINCLUDEFILES));
                add(c, h, Some(at), Kind::Folder, p, part, more, TVI_SORT)
            }
        };
    }
    Some(at)
}

/// The ID list of entry `n` (the caller's, for `ILFree`), or 0.
fn list_of(c: &St, n: usize) -> u64 {
    let node = c.borrow().nodes[n].clone();
    let csidl = match node.kind {
        Kind::Desktop => CSIDL_DESKTOP,
        Kind::Computer => CSIDL_DRIVES,
        _ => return wide(k::ILCreateFromPathW(text::addr(&text::z(&node.path)))),
    };
    let mut out: Ptr = 0;
    if k::SHGetFolderLocation(0, csidl, 0, 0, addr_of(&mut out)) != 0 {
        return 0;
    }
    wide(out)
}

/// The tree's selection moved to entry `n`.
fn selected(c: &St, h: u64, n: Option<usize>) {
    c.borrow_mut().selected = n;
    let Some(n) = n else { return };
    let node = c.borrow().nodes[n].clone();
    let real = node.kind == Kind::Folder || node.kind == Kind::Desktop && !node.path.is_empty();
    k::EnableWindow(item(h, IDOK), u32::from(real || !asked(c, BIF_RETURNONLYFSDIRS)));
    let make = item(h, NEW_FOLDER);
    if make != 0 {
        k::EnableWindow(make, u32::from(real));
    }
    let edit = item(h, NAME);
    if edit != 0 {
        text::set_window(edit, &node.name);
    }
    if c.borrow().open {
        tell_selection(c, h, n);
    }
}

/// `BFFM_SELCHANGED` for entry `n`.
fn tell_selection(c: &St, h: u64, n: usize) {
    let list = list_of(c, n);
    if list != 0 {
        tell(c, h, BFFM_SELCHANGED, list);
        k::ILFree(list);
    }
}

fn ok(c: &St, h: u64) {
    let Some(n) = c.borrow().selected else { return };
    let node = c.borrow().nodes[n].clone();
    let edit = item(h, NAME);
    let typed = if edit != 0 { text::window(edit) } else { text::new() };
    let mut answer = (0, node.name.clone());
    if !name::is_blank(&typed) && typed != node.name {
        // A name typed: a path, or a folder in the selected one.
        let p = typed_path(&node.path, &typed);
        let there = if asked(c, BIF_BROWSEINCLUDEFILES) { file::exists(&p) } else { file::is_dir(&p) };
        if there {
            answer = (wide(k::ILCreateFromPathW(text::addr(&text::z(&p)))), text::of(display(&p)));
        } else if asked(c, BIF_VALIDATE) {
            let refused = if c.borrow().ansi {
                let mut a = text::to_a(&typed);
                a.push(0);
                tell(c, h, BFFM_VALIDATEFAILEDA, a.as_ptr() as u64)
            } else {
                tell(c, h, BFFM_VALIDATEFAILEDW, text::addr(&text::z(&typed)))
            };
            if refused == 0 {
                k::EndDialog(h, 0);
            }
            return;
        }
    }
    if answer.0 == 0 {
        answer.0 = list_of(c, n);
    }
    {
        let mut s = c.borrow_mut();
        (s.result, s.name) = answer;
    }
    k::EndDialog(h, 1);
}

/// What `typed` names from the folder `dir`.
fn typed_path(dir: &[u16], typed: &[u16]) -> W {
    struct Out(W);
    impl commdlg::Sink for Out {
        fn push(&mut self, u: u16) -> bool {
            self.0.push(u);
            true
        }
    }
    let mut out = Out(text::new());
    let drive = text::lit("C:\\");
    // This PC has no path: only an absolute one is one in it.
    let dir = match dir {
        [] if name::root_len(typed) == 0 => return out.0,
        [] => &drive,
        d => d,
    };
    if !name::resolve(dir, typed, &mut out) {
        out.0.clear();
    }
    out.0
}

// ------------------------------------------------------------ Make New Folder

/// The name dialog's state: the name offered, then the one given.
type Asked = RefCell<W>;

/// "Make New Folder": ask for a name, make the folder in the selected one
/// and select it.
fn make_folder(c: &St, h: u64) {
    let Some(at) = c.borrow().selected else { return };
    let dir = c.borrow().nodes[at].path.clone();
    if dir.is_empty() {
        return;
    }
    let offered = (1..1000).find_map(|n| {
        let mut b = commdlg::Buf::<32>::new();
        rules::new_folder(n, &mut b);
        (!file::exists(&join(&dir, b.units()))).then(|| text::of(b.units()))
    });
    let s = |x: &str| text::lit(x);
    let mut t = Tpl::new(tpl::DIALOG, 180, 51, &s("Make New Folder"));
    t.item(tpl::STATIC, tpl::CHILD, NAME_LABEL, 7, 9, 28, 9, &s("&Name:"));
    let e = tpl::CHILD | tpl::WS_BORDER | tpl::WS_TABSTOP | ES_AUTOHSCROLL;
    t.item(tpl::EDIT, e, NAME, 37, 7, 136, 12, &[]);
    let button = tpl::CHILD | tpl::WS_TABSTOP;
    t.item(tpl::BUTTON, button | BS_DEFPUSHBUTTON, IDOK, 69, 30, 50, 14, &s("OK"));
    t.item(tpl::BUTTON, button, IDCANCEL, 123, 30, 50, 14, &s("Cancel"));
    let given: Asked = RefCell::new(offered.unwrap_or_else(text::new));
    let f = name_proc as extern "system" fn(SPtr, u32, Ptr, SPtr) -> u64;
    if k::DialogBoxIndirectParamW(0, t.addr(), h, f as usize as u64, &raw const given as u64) != 1 {
        return;
    }
    let given = given.into_inner();
    let path = join(&dir, &given);
    let bad = name::is_blank(&given)
        || name::has_wildcard(&given)
        || name::has_invalid(&given)
        || given.iter().any(|&u| u == BACKSLASH || u == u16::from(b'/') || u == u16::from(b':'));
    if bad || k::CreateDirectoryW(text::addr(&text::z(&path)), 0) == 0 {
        let msg = text::cat(&given, "\nThe folder could not be made.", &[]);
        text::message(h, &msg, &s("Make New Folder"), MB_ICONWARNING);
        return;
    }
    childless(c, h, at, true);
    fill(c, h, at);
    let there = c.borrow().nodes.iter().position(|m| m.parent == Some(at) && rules::same(&m.name, &given));
    let n = there.unwrap_or_else(|| add(c, h, Some(at), Kind::Folder, path, &given, false, TVI_SORT));
    let made = c.borrow().nodes[n].item;
    tree(h, TVM_SELECTITEM, TVGN_CARET, made);
}

extern "system" fn name_proc(h: SPtr, msg: u32, wp: Ptr, lp: SPtr) -> u64 {
    let (h, wp, lp) = (wide_s(h), wide(wp), wide_s(lp));
    if msg == WM_INITDIALOG {
        prop::set(h, lp);
    }
    let s = prop::get(h);
    if s == 0 {
        return 0;
    }
    let given = ptr::leaked::<Asked>(s);
    let edit = item(h, NAME);
    match (msg, wp as u16) {
        (WM_INITDIALOG, _) => {
            let offered = given.borrow().clone();
            text::set_window(edit, &offered);
            k::SendMessageW(edit, EM_SETSEL, 0, u64::MAX);
            1
        }
        (WM_COMMAND, IDOK) => {
            let typed = text::window(edit);
            *given.borrow_mut() = typed;
            k::EndDialog(h, 1);
            1
        }
        (WM_COMMAND, IDCANCEL) => {
            k::EndDialog(h, 0);
            1
        }
        (WM_NCDESTROY, _) => {
            prop::remove(h);
            0
        }
        _ => 0,
    }
}
