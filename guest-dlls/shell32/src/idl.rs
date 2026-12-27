//! Shell ID lists and shell items (M9 Task 22 follow-up, D348, amending
//! D325): the minimum namespace that makes `SHGetFolderLocation`,
//! `SHGetSpecialFolderLocation`, `SHGetKnownFolderIDList` and
//! `SHGetKnownFolderItem` usable: file-system folders, This PC and the
//! desktop.
//!
//! An ID list is minwine's own (programs treat items as opaque): a root item
//! for This PC (20 bytes, type 0x1F, CLSID_MyComputer, the size and type
//! Windows' has, shell-idlist probe run r1), a drive item ("C:\", 25 bytes,
//! type 0x2F) and one item per path component (type 0x31 for a folder,
//! 0x32 for a file (D753 §5), then its UTF-16 name), then the 2-byte
//! terminator. The desktop is the empty list. Lists
//! are COM task memory (`CoTaskMemAlloc`), as on Windows.
//!
//! A list has two types (D1343): [`Pidl`] is the address of one, a program's
//! or shell32's, and [`IdList`] owns one that shell32 made.

use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{IShellItemVtbl, IUnknownVtbl, ShItemId, Win32FindDataW};
use shell::hr;
use shell::known::{self, Csidl, PathBuf, kf};

use crate::com::{E_NOINTERFACE, IID_IUNKNOWN, IShellItem, IUnknown, Vtable, asks_for, f, give};
use crate::handle::{Handle, Hwnd, Search};
use crate::imports::{self as k, CoTaskBlock};
use crate::ptr::{self, GuestPtr, GuestSlice, start_of_mut};
use crate::{User, ansi_out, resolve, task_string, user_of};

const T_ROOT: u8 = 0x1F;
const T_DRIVE: u8 = 0x2F;
const T_FOLDER: u8 = 0x31;
/// A file component (D753 §5, inferred: Windows' simple-item type).
const T_FILE: u8 = 0x32;
const ROOT_SIZE: usize = 20;
const DRIVE_SIZE: usize = 25;
/// CLSID_MyComputer {20D04FE0-3AEA-1069-A2D8-08002B30309D}.
const MY_COMPUTER: [u8; 16] =
    [0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30, 0x9D];
const COMPUTER_PARSING: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

const MK_E_NOOBJECT: u32 = 0x8004_01E5;
const MAX_PATH: usize = 260;
/// The largest list built here: a path's units twice, and its items' heads.
const LIST_BYTES: usize = 2 * known::PATH_UNITS + 1024;

/// What an ID list names. (No allocator here to box the path; a target
/// lives on the stack for one call.)
#[allow(clippy::large_enum_variant)]
pub(crate) enum Target {
    Desktop,
    Computer,
    /// A file-system path (a drive root ends with its backslash).
    Path(PathBuf),
}

// ------------------------------------------------------------ building

/// The two bytes that end a list: an empty `SHITEMID`'s `cb`.
const TERMINATOR: u64 = 2;

/// An ID list that shell32 made: COM task memory, freed when dropped.
pub(crate) struct IdList(CoTaskBlock);

impl IdList {
    /// A list of `items`, with its terminator.
    fn new(items: &[u8]) -> Result<IdList, u32> {
        let block = CoTaskBlock::new(items.len() as u64 + TERMINATOR).ok_or(hr::E_OUTOFMEMORY)?;
        let list = GuestPtr::<u8>::new(block.addr());
        ptr::write_bytes(list, items);
        field!(list.add(items.len()).cast(), ShItemId.cb).write(0);
        Ok(IdList(block))
    }

    /// The list that names `t`.
    pub(crate) fn of(t: &Target) -> Result<IdList, u32> {
        let mut b = [0u8; LIST_BYTES];
        let n = items(t, &mut b).ok_or(hr::E_FAIL)?;
        IdList::new(&b[..n])
    }

    /// The list of the file-system path `p`.
    pub(crate) fn of_path(p: PathBuf) -> Result<IdList, u32> {
        IdList::of(&Target::Path(p))
    }

    /// The list of `rest`, a path below `dir` (without a backslash at its
    /// end), relative to `dir`.
    pub(crate) fn below(dir: PathBuf, rest: &[u16]) -> Result<IdList, u32> {
        let mut b = [0u8; LIST_BYTES];
        let n = components(dir, rest, &mut b, 0).ok_or(hr::E_FAIL)?;
        IdList::new(&b[..n])
    }

    /// The list of the one file or folder `data` describes, relative to its
    /// folder.
    pub(crate) fn found(data: &Win32FindDataW) -> Result<IdList, u32> {
        let len = data.file_name.iter().position(|&c| c == 0).unwrap_or(data.file_name.len());
        let ty = if data.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0 { T_FOLDER } else { T_FILE };
        let mut b = [0u8; LIST_BYTES];
        let mut n = 0;
        component(&data.file_name[..len], ty, &mut b, &mut n).ok_or(hr::E_FAIL)?;
        IdList::new(&b[..n])
    }

    /// The list a parsing name gives: a path's, or This PC's by its CLSID.
    pub(crate) fn parse(name: GuestPtr<u16>) -> Result<IdList, u32> {
        let mut p = PathBuf::new();
        if crate::read_wide(name, &mut p)
            && p.len == COMPUTER_PARSING.len()
            && p.units().iter().zip(COMPUTER_PARSING.encode_utf16()).all(|(&a, b)| upper(a) == b)
        {
            return IdList::of(&Target::Computer);
        }
        IdList::of_path(existing(name)?)
    }

    /// The items of `folder`, then those of `rel`: the absolute list of what
    /// `rel` names in `folder`, or of `folder` itself for a NULL `rel`.
    pub(crate) fn joined(folder: Pidl, rel: Pidl) -> Result<IdList, u32> {
        let head = folder.size() - TERMINATOR;
        let tail = rel.size().max(TERMINATOR);
        let block = CoTaskBlock::new(head + tail).ok_or(hr::E_OUTOFMEMORY)?;
        ptr::copy(block.addr(), folder.0.addr(), head);
        let end = block.addr() + head;
        if rel.is_null() {
            field!(GuestPtr::new(end), ShItemId.cb).write(0);
        } else {
            ptr::copy(end, rel.0.addr(), tail);
        }
        Ok(IdList(block))
    }

    /// The list without its first item, This PC's.
    pub(crate) fn below_computer(&self) -> Result<IdList, u32> {
        let rest = self.pidl().0.addr() + ROOT_SIZE as u64;
        Pidl(GuestPtr::new(rest)).duplicate().ok_or(hr::E_OUTOFMEMORY)
    }

    /// Take back a list that [`into_raw`](Self::into_raw) handed out; `None`
    /// for NULL.
    pub(crate) fn from_raw(p: Pidl) -> Option<IdList> {
        CoTaskBlock::from_raw(p.0.addr()).map(IdList)
    }

    pub(crate) fn pidl(&self) -> Pidl {
        Pidl(GuestPtr::new(self.0.addr()))
    }

    /// Hand the list over: the program's, for `ILFree` or `CoTaskMemFree`.
    pub(crate) fn into_raw(self) -> Pidl {
        Pidl(GuestPtr::new(self.0.into_raw()))
    }
}

/// The items of `t`, into `out`; `None` if they do not fit or a path is
/// not a drive path.
fn items(t: &Target, out: &mut [u8; LIST_BYTES]) -> Option<usize> {
    let mut n = 0usize;
    if matches!(t, Target::Desktop) {
        return Some(0);
    }
    let mut root = [0u8; ROOT_SIZE];
    root[0] = ROOT_SIZE as u8;
    root[2] = T_ROOT;
    root[3] = 0x50;
    root[4..20].copy_from_slice(&MY_COMPUTER);
    put(out, &root, &mut n)?;
    let Target::Path(p) = t else { return Some(n) };
    let u = p.units();
    // "X:" or "X:\..." only (no UNC paths, D348).
    if u.len() < 2 || u[1] != u16::from(b':') || !(u[0] as u8).is_ascii_alphabetic() || u[0] > 0x7F {
        return None;
    }
    let mut drive = [0u8; DRIVE_SIZE];
    drive[0] = DRIVE_SIZE as u8;
    drive[2] = T_DRIVE;
    drive[3] = (u[0] as u8).to_ascii_uppercase();
    drive[4] = b':';
    drive[5] = b'\\';
    put(out, &drive, &mut n)?;
    let mut so_far = PathBuf::new();
    for &c in &u[..2] {
        so_far.push(c);
    }
    components(so_far, &u[2..], out, n)
}

/// `b` at `n` in `out`, and `n` past it.
fn put(out: &mut [u8; LIST_BYTES], b: &[u8], n: &mut usize) -> Option<()> {
    out.get_mut(*n..*n + b.len())?.copy_from_slice(b);
    *n += b.len();
    Some(())
}

/// The items of the components of `rest`, a path below `so_far` (without a
/// backslash at its end), into `out` from `n`; each is looked up on disk.
fn components(mut so_far: PathBuf, rest: &[u16], out: &mut [u8; LIST_BYTES], mut n: usize) -> Option<usize> {
    let mut found = Win32FindDataW::default();
    for given in rest.split(|&c| c == u16::from(b'\\')).filter(|c| !c.is_empty()) {
        if !so_far.push(u16::from(b'\\')) || !given.iter().all(|&c| so_far.push(c)) {
            return None;
        }
        // A component the disk has as a file is a file item; one not
        // there (KF_FLAG_DONT_VERIFY) is a folder, as before.
        let (comp, ty) = match disk_name(&mut so_far, &mut found) {
            Some(n) if found.file_attributes & FILE_ATTRIBUTE_DIRECTORY == 0 => (&found.file_name[..n], T_FILE),
            Some(n) => (&found.file_name[..n], T_FOLDER),
            None => (given, T_FOLDER),
        };
        component(comp, ty, out, &mut n)?;
    }
    Some(n)
}

/// The item of one component.
fn component(name: &[u16], ty: u8, out: &mut [u8; LIST_BYTES], n: &mut usize) -> Option<()> {
    let cb = 4 + 2 * (name.len() + 1);
    if cb > 0xFFFF {
        return None;
    }
    put(out, &(cb as u16).to_le_bytes(), n)?;
    put(out, &[ty, 0], n)?;
    for &c in name {
        put(out, &c.to_le_bytes(), n)?;
    }
    put(out, &[0, 0], n)
}

const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
pub(crate) const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// The length of the last component of `p` as the file system spells it,
/// in `data.file_name` (Windows' items hold that spelling: run r3
/// kfidl-path-system, "other" than the known folder's "system32"), with
/// its attributes in `data`; `None` when it is not there (a folder asked
/// for with `KF_FLAG_DONT_VERIFY`), and the given name is used.
fn disk_name(p: &mut PathBuf, data: &mut Win32FindDataW) -> Option<usize> {
    drop(Search::first(crate::terminated(p), data)?);
    match data.file_name.iter().position(|&c| c == 0)? {
        0 => None,
        n => Some(n),
    }
}

/// Known folder `i`'s target: the desktop and This PC are their own; any
/// other virtual folder has none here (`E_FAIL`, as its path, D326).
fn known_target(i: usize, flags: u32, user: User) -> Result<Target, u32> {
    match known::folder(i).symbol {
        "Desktop" => Ok(Target::Desktop),
        "ComputerFolder" => Ok(Target::Computer),
        _ => {
            let mut p = PathBuf::new();
            resolve(i, flags, user, &mut p)?;
            Ok(Target::Path(p))
        }
    }
}

/// The desktop's path (the current user's).
pub(crate) fn desktop_path(out: &mut PathBuf) -> bool {
    match known::by_id(&known::Guid::from_bytes(DESKTOP_ID)) {
        Some(i) => resolve(i, kf::DONT_VERIFY, User::Current, out).is_ok(),
        None => false,
    }
}

/// FOLDERID_Desktop {B4BFCC3A-DB2C-424C-B029-7FE99A87C641}.
const DESKTOP_ID: [u8; 16] =
    [0x3A, 0xCC, 0xBF, 0xB4, 0x2C, 0xDB, 0x4C, 0x42, 0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41];

// ------------------------------------------------------------ reading

/// A `PIDLIST_ABSOLUTE`, `PIDLIST_RELATIVE` or `PITEMID_CHILD`: the address
/// of an ID list, or NULL. It owns nothing. All its methods but
/// [`size`](Self::size) and [`is_null`](Self::is_null) read the list, so NULL
/// faults in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Pidl(GuestPtr<ShItemId>);

#[cfg(target_arch = "x86")]
impl ptr::Arg32 for Pidl {}

/// An item of a list, with its `cb`: the bytes it takes, those two included.
#[derive(Clone, Copy)]
struct Item {
    at: GuestPtr<ShItemId>,
    size: usize,
}

impl Item {
    /// The item at `at`; `None` for a list's terminator.
    fn at(at: GuestPtr<ShItemId>) -> Option<Item> {
        let size = usize::from(field!(at, ShItemId.cb).read());
        (size != 0).then_some(Item { at, size })
    }

    /// Its first data byte: minwine's item type.
    fn kind(self) -> u8 {
        field!(self.at, ShItemId.ab_id).read()[0]
    }

    fn bytes(self) -> GuestSlice<u8> {
        GuestSlice::new(self.at.cast(), self.size)
    }

    fn end(self) -> GuestPtr<ShItemId> {
        self.at.cast::<u8>().add(self.size).cast()
    }
}

/// The items from an address to the list's terminator. An item is read when
/// it is asked for, and nothing past it: a list that is not minwine's is left
/// at the first item that says so.
struct Items(GuestPtr<ShItemId>);

impl Iterator for Items {
    type Item = Item;

    fn next(&mut self) -> Option<Item> {
        let item = Item::at(self.0)?;
        self.0 = item.end();
        Some(item)
    }
}

impl Pidl {
    pub const NULL: Pidl = Pidl(GuestPtr::null());

    /// The list at `p`, a parameter that is one or something else as the
    /// call's flags say.
    pub(crate) fn of<T>(p: GuestPtr<T>) -> Pidl {
        Pidl(p.cast())
    }

    pub const fn is_null(self) -> bool {
        self.0.is_null()
    }

    fn items(self) -> Items {
        Items(self.0)
    }

    /// The list's bytes with its terminator; 0 for NULL.
    fn size(self) -> u64 {
        if self.is_null() { 0 } else { self.items().map(|i| i.size as u64).sum::<u64>() + TERMINATOR }
    }

    /// A copy; `None` for NULL or without memory.
    fn duplicate(self) -> Option<IdList> {
        let n = self.size();
        if n == 0 {
            return None;
        }
        let block = CoTaskBlock::new(n)?;
        ptr::copy(block.addr(), self.0.addr(), n);
        Some(IdList(block))
    }

    /// What the list names, if it is one of minwine's.
    pub(crate) fn target(self) -> Option<Target> {
        let mut items = self.items();
        let Some(root) = items.next() else { return Some(Target::Desktop) };
        if root.size != ROOT_SIZE || root.kind() != T_ROOT {
            return None;
        }
        let Some(drive) = items.next() else { return Some(Target::Computer) };
        if drive.size != DRIVE_SIZE || drive.kind() != T_DRIVE {
            return None;
        }
        let mut out = PathBuf::new();
        // The drive item's "X:\" at 3.
        for i in 3..6 {
            out.push(u16::from(drive.bytes().get(i)));
        }
        for (i, item) in items.enumerate() {
            if item.size < 6 || !matches!(item.kind(), T_FOLDER | T_FILE) {
                return None;
            }
            if i != 0 && !out.push(u16::from(b'\\')) {
                return None;
            }
            // The folder item's name from 4: the whole units the item holds.
            let name = GuestSlice::<u16>::new(item.bytes().ptr().add(4).cast(), (item.size - 4) / 2);
            if !name.iter().take_while(|&c| c != 0).all(|c| out.push(c)) {
                return None;
            }
        }
        Some(Target::Path(out))
    }

    /// The list's file-system path: the desktop's for the empty list.
    pub(crate) fn path(self, out: &mut PathBuf) -> bool {
        match self.target() {
            Some(Target::Path(q)) => {
                out.clear();
                q.units().iter().all(|&c| out.push(c))
            }
            Some(Target::Desktop) => desktop_path(out),
            _ => false,
        }
    }

    /// The last item's type (0 for the desktop's empty list).
    fn last_kind(self) -> u8 {
        self.items().last().map_or(0, Item::kind)
    }
}

// ------------------------------------------------------------ IL functions

/// `UINT ILGetSize(PCUIDLIST_RELATIVE pidl)`: 0 for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn ILGetSize(p: Pidl) -> u32 {
    p.size() as u32
}

/// `PIDLIST_RELATIVE ILClone(PCUIDLIST_RELATIVE pidl)`: NULL for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn ILClone(p: Pidl) -> Pidl {
    p.duplicate().map_or(Pidl::NULL, IdList::into_raw)
}

/// `void ILFree(PIDLIST_RELATIVE pidl)`
#[unsafe(no_mangle)]
pub extern "system" fn ILFree(p: Pidl) {
    drop(IdList::from_raw(p));
}

/// `BOOL ILIsEqual(PCIDLIST_ABSOLUTE pidl1, PCIDLIST_ABSOLUTE pidl2)`: two
/// NULLs are equal, one is not (run r1); minwine's lists compare as bytes.
#[unsafe(no_mangle)]
pub extern "system" fn ILIsEqual(a: Pidl, b: Pidl) -> u32 {
    if a.is_null() || b.is_null() {
        return u32::from(a == b);
    }
    let n = a.size();
    let bytes = |p: Pidl| GuestSlice::<u8>::new(p.0.cast(), n as usize).iter();
    u32::from(n == b.size() && bytes(a).eq(bytes(b)))
}

/// Write `p`'s units and a NUL to `buf` (`cch` units); false, with a cut
/// and terminated copy, when it does not fit (run r2 path-ex-short).
fn copy_out(p: &PathBuf, buf: GuestPtr<u16>, cch: u64) -> bool {
    let u = p.units();
    let fit = (u.len() as u64).min(cch - 1) as usize;
    let out = GuestSlice::new(buf, fit + 1);
    for (i, &c) in u.iter().take(fit).enumerate() {
        out.set(i, c);
    }
    out.set(fit, 0);
    fit == u.len()
}

/// `BOOL SHGetPathFromIDListEx(PCIDLIST_ABSOLUTE pidl, PWSTR pszPath, DWORD
/// cchPath, GPFIDL_FLAGS uOpts)` (run r2 path-ex-*): the flags are taken;
/// the last error is 0 except for a zero-sized buffer, which is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListEx(pidl: Pidl, buf: GuestPtr<u16>, cch: u32, _flags: u32) -> u32 {
    if cch == 0 {
        return 0;
    }
    k::SetLastError(0);
    let mut p = PathBuf::new();
    if pidl.is_null() || !pidl.path(&mut p) {
        buf.write(0);
        return 0;
    }
    u32::from(copy_out(&p, buf, u64::from(cch)))
}

/// `BOOL SHGetPathFromIDListW(PCIDLIST_ABSOLUTE pidl, LPWSTR pszPath)`: a
/// `MAX_PATH` buffer.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListW(pidl: Pidl, buf: GuestPtr<u16>) -> u32 {
    SHGetPathFromIDListEx(pidl, buf, MAX_PATH as u32, 0)
}

/// `BOOL SHGetPathFromIDListA(PCIDLIST_ABSOLUTE pidl, LPSTR pszPath)`: the
/// path in the process code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListA(pidl: Pidl, buf: GuestPtr<u8>) -> u32 {
    k::SetLastError(0);
    let mut p = PathBuf::new();
    if pidl.is_null() || !pidl.path(&mut p) || p.len >= MAX_PATH {
        buf.write(0);
        return 0;
    }
    u32::from(ansi_out(crate::terminated(&mut p), buf, MAX_PATH))
}

// ------------------------------------------------------------ the folder functions

/// `HRESULT SHGetKnownFolderIDList(REFKNOWNFOLDERID rfid, DWORD dwFlags,
/// HANDLE hToken, PIDLIST_ABSOLUTE *ppidl)`: the flags and the token as
/// `SHGetKnownFolderPath` takes them (D326); NULL on failure.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetKnownFolderIDList(
    rfid: GuestPtr<known::Guid>,
    flags: u32,
    token: Handle,
    out: GuestPtr<Pidl>,
) -> u32 {
    if out.is_null() || rfid.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(Pidl::NULL);
    give(out, known_list(rfid, flags, token).map(IdList::into_raw))
}

fn known_list(rfid: GuestPtr<known::Guid>, flags: u32, token: Handle) -> Result<IdList, u32> {
    IdList::of(&known_target_of(rfid, flags, token)?)
}

fn known_target_of(rfid: GuestPtr<known::Guid>, flags: u32, token: Handle) -> Result<Target, u32> {
    let id = rfid.read();
    if !known::flags_ok(flags) {
        return Err(hr::E_INVALIDARG);
    }
    let user = user_of(token)?;
    let i = known::by_id(&id).ok_or(hr::FILE_NOT_FOUND)?;
    known_target(i, flags, user)
}

/// `CSIDL_DESKTOP`, `CSIDL_DRIVES`.
const CSIDL_DESKTOP: u32 = 0x00;
const CSIDL_DRIVES: u32 = 0x11;

/// `HRESULT SHGetFolderLocation(HWND hwnd, int csidl, HANDLE hToken, DWORD
/// dwReserved, PIDLIST_ABSOLUTE *ppidl)`: the CSIDL as `SHGetFolderPathW`
/// takes it, its flags included; `dwReserved` is not checked (run r1
/// location-windows-reserved1: S_OK).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetFolderLocation(
    _hwnd: Hwnd,
    csidl: i32,
    token: Handle,
    _reserved: u32,
    out: GuestPtr<Pidl>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(Pidl::NULL);
    let c = csidl as u32;
    let r = (|| -> Result<IdList, u32> {
        let user = user_of(token)?;
        let t = match c & 0xFF {
            CSIDL_DESKTOP if c & !0xFFFF == 0 => Target::Desktop,
            CSIDL_DRIVES if c & !0xFFFF == 0 => Target::Computer,
            _ => match known::by_csidl(c) {
                Csidl::Invalid => return Err(hr::E_INVALIDARG),
                Csidl::Virtual => return Err(hr::E_FAIL),
                Csidl::Folder(i) => known_target(i, known::csidl::kf_flags(c, false), user)?,
            },
        };
        IdList::of(&t)
    })();
    give(out, r.map(IdList::into_raw))
}

/// `HRESULT SHGetSpecialFolderLocation(HWND hwnd, int csidl, PIDLIST_ABSOLUTE *ppidl)`
#[unsafe(no_mangle)]
pub extern "system" fn SHGetSpecialFolderLocation(hwnd: Hwnd, csidl: i32, out: GuestPtr<Pidl>) -> u32 {
    SHGetFolderLocation(hwnd, csidl, Handle::NULL, 0, out)
}

// ------------------------------------------------------------ IShellItem

const IID_ISHELLITEM: known::Guid =
    known::guid(0x4382_6D1E, 0xE718, 0x42EE, [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE]);

nt_types::abi_struct! {
    #[layout(size = 24, x86 = 24, no_padding)]
    /// An item, in COM task memory: its vtable (the COM head, at 0), its
    /// ID list, which it owns, and its references, which change only
    /// atomically. Before: `VTBL` 0, `REFS` 8, `LIST` 16, `SIZE` 24.
    #[repr(C)]
    struct ItemBlock {
        vtbl: GuestPtr<IShellItemVtbl> = 0 | 0,
        list: Pidl = 8 | 4,
        refs: u32 = 16 | 8,
        /// Keeps the block's size, from when each word took 8 bytes.
        _pad: [u8; nt_types::pick(4, 12)] = 20 | 12,
    }
}

/// An item of shell32's own: what `this` is in its methods. It holds no
/// reference.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub(crate) struct ShellItem(GuestPtr<ItemBlock>);

static VTBL: Vtable<IShellItemVtbl> = Vtable::new();

/// Its methods (`shobjidl_core.h`).
impl ShellItem {
    fn vtable() -> IShellItemVtbl {
        IShellItemVtbl {
            unknown: IUnknownVtbl {
                query_interface: f!(Self::query_interface),
                add_ref: f!(Self::add_ref),
                release: f!(Self::release),
            },
            bind_to_handler: f!(Self::bind_to_handler),
            get_parent: f!(Self::get_parent),
            get_display_name: f!(Self::get_display_name),
            get_attributes: f!(Self::get_attributes),
            compare: f!(Self::compare),
        }
    }

    /// A new item owning `list` (freed on failure), with one reference: the
    /// caller's, until `release` drops the last.
    fn new(list: IdList) -> Result<ShellItem, u32> {
        let vtbl = VTBL.get(Self::vtable).ok_or(hr::E_OUTOFMEMORY)?;
        let block = CoTaskBlock::new(size_of::<ItemBlock>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
        let o = GuestPtr::<ItemBlock>::new(block.into_raw());
        field!(o, ItemBlock.vtbl).write(vtbl);
        field!(o, ItemBlock.list).write(list.into_raw());
        field!(o, ItemBlock.refs).write(1);
        Ok(ShellItem(o))
    }

    /// The item at `o` when it is one of shell32's own (its vtable is this
    /// DLL's); a program's own `IShellItem` is not read
    /// (`SHAddToRecentDocs`, D748 §1).
    pub(crate) fn of(o: GuestPtr<IShellItem>) -> Option<ShellItem> {
        let item = ShellItem(o.cast());
        let vtbl = VTBL.made();
        (!o.is_null() && !vtbl.is_null() && field!(item.0, ItemBlock.vtbl).read() == vtbl).then_some(item)
    }

    /// The program's pointer to it.
    fn interface<I>(self) -> GuestPtr<I> {
        self.0.cast()
    }

    pub(crate) fn list(self) -> Pidl {
        field!(self.0, ItemBlock.list).read()
    }

    extern "system" fn query_interface(self, riid: GuestPtr<known::Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
        if out.is_null() {
            return hr::E_INVALIDARG;
        }
        if is_item(riid) {
            self.add_ref();
            out.write(self.interface());
            return hr::S_OK;
        }
        out.write(GuestPtr::null());
        E_NOINTERFACE
    }

    extern "system" fn add_ref(self) -> u32 {
        field!(self.0, ItemBlock.refs).fetch_add(1).wrapping_add(1)
    }

    extern "system" fn release(self) -> u32 {
        let left = field!(self.0, ItemBlock.refs).fetch_sub(1).wrapping_sub(1);
        if left == 0 {
            drop(IdList::from_raw(self.list()));
            drop(CoTaskBlock::from_raw(self.0.addr()));
        }
        left
    }

    /// No handler is supported here: `MK_E_NOOBJECT`, Windows' answer for a
    /// handler an item does not have (run r2 item-bind-bogus), output NULL.
    extern "system" fn bind_to_handler(
        self,
        _bc: Ptr,
        _bhid: GuestPtr<known::Guid>,
        _riid: GuestPtr<known::Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        if !out.is_null() {
            out.write(GuestPtr::null());
        }
        MK_E_NOOBJECT
    }

    /// The parent: a folder's parent folder, a drive's This PC, This PC's the
    /// desktop; the desktop has none (`MK_E_NOOBJECT`, run r2 item-parent-*).
    extern "system" fn get_parent(self, out: GuestPtr<GuestPtr<IShellItem>>) -> u32 {
        out.write(GuestPtr::null());
        let parent = match self.list().target() {
            Some(Target::Desktop) | None => return MK_E_NOOBJECT,
            Some(Target::Computer) => Target::Desktop,
            Some(Target::Path(p)) => {
                let u = p.units();
                if u.len() <= 3 {
                    Target::Computer
                } else {
                    let cut = u.iter().rposition(|&c| c == u16::from(b'\\')).unwrap_or(2).max(2);
                    let mut q = PathBuf::new();
                    // "C:" keeps its backslash: "C:\".
                    let keep = if cut == 2 { 3 } else { cut };
                    for &c in &u[..keep] {
                        q.push(c);
                    }
                    Target::Path(q)
                }
            }
        };
        give(out, IdList::of(&parent).and_then(ShellItem::new).map(ShellItem::interface))
    }

    /// A name as Windows gives it ([`Pidl::name`]).
    extern "system" fn get_display_name(self, sigdn: u32, out: GuestPtr<GuestPtr<u16>>) -> u32 {
        out.write(GuestPtr::null());
        give(out, self.list().name(sigdn))
    }

    /// The attributes of `mask` the item has; `S_OK` when it has them all,
    /// else `S_FALSE` (run r2 item-attributes-*).
    extern "system" fn get_attributes(self, mask: u32, out: GuestPtr<u32>) -> u32 {
        let got = self.list().attributes() & mask;
        out.write(got);
        if got == mask { hr::S_OK } else { hr::S_FALSE }
    }

    /// Compare by parsing name, case-insensitively: `S_OK` and 0 when equal,
    /// else `S_FALSE` and the order (run r2 item-compare-*). A NULL item
    /// faults, as on Windows (item-compare-null). `other` is taken for an
    /// item of shell32's own.
    extern "system" fn compare(self, other: ShellItem, _hint: u32, out: GuestPtr<i32>) -> u32 {
        let Some(v) = self.list().order(other.list()) else { return hr::E_INVALIDARG };
        out.write(v);
        if v == 0 { hr::S_OK } else { hr::S_FALSE }
    }
}

/// Does `iid` ask for an interface that a [`ShellItem`] has?
fn is_item(iid: GuestPtr<known::Guid>) -> bool {
    asks_for(iid, &IID_IUNKNOWN) || asks_for(iid, &IID_ISHELLITEM)
}

// ------------------------------------------------------------ names and attributes

/// `SIGDN_*`.
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
pub(crate) const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
pub(crate) const SIGDN_PARENTRELATIVEPARSING: u32 = 0x8001_8001;
const SIGDN_DESKTOPABSOLUTEEDITING: u32 = 0x8004_C000;
const SIGDN_URL: u32 = 0x8006_8000;

/// `SFGAO_FILESYSTEM`, `SFGAO_FOLDER`, `SFGAO_FILESYSANCESTOR`,
/// `SFGAO_READONLY`.
const SFGAO_FILESYSTEM: u32 = 0x4000_0000;
pub(crate) const SFGAO_FOLDER: u32 = 0x2000_0000;
const SFGAO_FILESYSANCESTOR: u32 = 0x1000_0000;
const SFGAO_READONLY: u32 = 0x0004_0000;

fn upper(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

impl Pidl {
    /// A name as Windows gives it (run r2 item-name-*), in a block of its
    /// own, the caller's for `CoTaskMemFree`: the path for the file-system
    /// and absolute forms, `file:///` and forward slashes for the URL, the
    /// last component for the relative and display forms (an unknown form
    /// too). This PC's parsing name is its CLSID, its display name "This PC",
    /// and it has no file-system path (`E_INVALIDARG`).
    pub(crate) fn name(self, sigdn: u32) -> Result<GuestPtr<u16>, u32> {
        let mut name = PathBuf::new();
        let absolute = matches!(sigdn, SIGDN_FILESYSPATH | SIGDN_DESKTOPABSOLUTEPARSING | SIGDN_DESKTOPABSOLUTEEDITING);
        match self.target() {
            None => return Err(hr::E_FAIL),
            Some(Target::Computer) => {
                if sigdn == SIGDN_FILESYSPATH || sigdn == SIGDN_URL {
                    return Err(hr::E_INVALIDARG);
                }
                let parsing = matches!(sigdn, SIGDN_DESKTOPABSOLUTEPARSING | SIGDN_PARENTRELATIVEPARSING);
                name.push_str(if parsing { COMPUTER_PARSING } else { "This PC" });
            }
            Some(t) => {
                let mut p = PathBuf::new();
                let ok = match t {
                    Target::Desktop => desktop_path(&mut p),
                    Target::Path(q) => {
                        p = q;
                        true
                    }
                    Target::Computer => false,
                };
                if !ok {
                    return Err(hr::E_FAIL);
                }
                if absolute {
                    name = p;
                } else if sigdn == SIGDN_URL {
                    name.push_str("file:///");
                    for &c in p.units() {
                        name.push(if c == u16::from(b'\\') { u16::from(b'/') } else { c });
                    }
                } else {
                    let u = p.units();
                    let last = match u.iter().rposition(|&c| c == u16::from(b'\\')) {
                        Some(i) if i + 1 < u.len() => &u[i + 1..],
                        _ => u,
                    };
                    for &c in last {
                        name.push(c);
                    }
                }
            }
        }
        task_string(name.units().iter().copied())
    }

    /// The `SFGAO_*` attributes of what the list names. Only the file-system,
    /// folder and read-only attributes are known here. A path's are read from
    /// the disk (D753 §5): a directory is a folder, a file is not, a
    /// read-only file is `SFGAO_READONLY`; a path the disk does not have keeps
    /// its item's type.
    pub(crate) fn attributes(self) -> u32 {
        let folder = SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR;
        match self.target() {
            Some(Target::Computer) => SFGAO_FOLDER | SFGAO_FILESYSANCESTOR,
            Some(Target::Path(mut q)) => match k::GetFileAttributesW(crate::terminated(&mut q)) {
                INVALID_FILE_ATTRIBUTES if self.last_kind() == T_FILE => SFGAO_FILESYSTEM,
                INVALID_FILE_ATTRIBUTES => folder,
                a if a & FILE_ATTRIBUTE_DIRECTORY != 0 => folder,
                a if a & FILE_ATTRIBUTE_READONLY != 0 => SFGAO_FILESYSTEM | SFGAO_READONLY,
                _ => SFGAO_FILESYSTEM,
            },
            Some(Target::Desktop) => folder,
            None => 0,
        }
    }

    /// The parsing name, for comparing.
    fn parsing(self, out: &mut PathBuf) -> bool {
        match self.target() {
            Some(Target::Computer) => out.push_str(COMPUTER_PARSING),
            Some(Target::Desktop) => desktop_path(out),
            Some(Target::Path(p)) => {
                *out = p;
                true
            }
            None => false,
        }
    }

    /// The order of the two lists by their parsing names: -1, 0 or 1.
    pub(crate) fn order(self, other: Pidl) -> Option<i32> {
        let (mut a, mut b) = (PathBuf::new(), PathBuf::new());
        if !self.parsing(&mut a) || !other.parsing(&mut b) {
            return None;
        }
        Some(a.units().iter().map(|&c| upper(c)).cmp(b.units().iter().map(|&c| upper(c))) as i32)
    }
}

/// `CO_E_NOTINITIALIZED`.
const CO_E_NOTINITIALIZED: u32 = 0x8004_01F0;

/// `HRESULT SHGetKnownFolderItem(REFKNOWNFOLDERID rfid, KNOWN_FOLDER_FLAG
/// flags, HANDLE hToken, REFIID riid, void **ppv)`: an `IShellItem` (or its
/// `IUnknown`) of the folder, in a thread that initialized COM
/// (`CO_E_NOTINITIALIZED` otherwise, run r2 item-without-com).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetKnownFolderItem(
    rfid: GuestPtr<known::Guid>,
    flags: u32,
    token: Handle,
    riid: GuestPtr<known::Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    out.write(GuestPtr::null());
    let (mut ty, mut qualifier) = (0u32, 0u32);
    if k::CoGetApartmentType(GuestPtr::of(&mut ty), GuestPtr::of(&mut qualifier)) == CO_E_NOTINITIALIZED {
        return CO_E_NOTINITIALIZED;
    }
    if !is_item(riid) {
        // The folder is looked up first (run r2: a bogus folder is
        // FILE_NOT_FOUND whatever the interface).
        return match known_target_of(rfid, flags, token) {
            Ok(_) => E_NOINTERFACE,
            Err(h) => h,
        };
    }
    give(out, known_list(rfid, flags, token).and_then(ShellItem::new).map(ShellItem::interface))
}

/// The file-system path the program's string at `path` names, as the
/// functions that parse names take it: absolute, on a drive, and there.
pub(crate) fn existing(path: GuestPtr<u16>) -> Result<PathBuf, u32> {
    let mut p = PathBuf::new();
    if !crate::read_wide(path, &mut p) {
        return Err(hr::E_INVALIDARG);
    }
    let u = p.units();
    let drive = u.len() >= 2 && u[1] == u16::from(b':') && u[0] < 0x80 && (u[0] as u8).is_ascii_alphabetic();
    if !drive || (u.len() > 2 && u[2] != u16::from(b'\\')) {
        return Err(hr::E_INVALIDARG);
    }
    // "C:" names the drive's root.
    if u.len() == 2 {
        p.push(u16::from(b'\\'));
    }
    if k::GetFileAttributesW(crate::terminated(&mut p)) == INVALID_FILE_ATTRIBUTES {
        return Err(hr::FILE_NOT_FOUND);
    }
    // A trailing backslash names the same folder (dropped, the root's kept).
    while p.len > 3 && p.u[p.len - 1] == u16::from(b'\\') {
        p.len -= 1;
    }
    Ok(p)
}

/// `HRESULT SHParseDisplayName(PCWSTR pszName, IBindCtx *pbc,
/// PIDLIST_ABSOLUTE *ppidl, SFGAOF sfgaoIn, SFGAOF *psfgaoOut)` (D1145): a
/// path that is there, or This PC. `psfgaoOut` gets the attributes asked for
/// that the item has.
#[unsafe(no_mangle)]
pub extern "system" fn SHParseDisplayName(
    name: GuestPtr<u16>,
    _bc: Ptr,
    out: GuestPtr<Pidl>,
    ask: u32,
    attributes: GuestPtr<u32>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(Pidl::NULL);
    if !attributes.is_null() {
        attributes.write(0);
    }
    if name.is_null() {
        return hr::E_INVALIDARG;
    }
    let list = IdList::parse(name).map(|l| {
        if !attributes.is_null() {
            attributes.write(l.pidl().attributes() & ask);
        }
        l.into_raw()
    });
    give(out, list)
}

/// `PIDLIST_ABSOLUTE ILCreateFromPathW(PCWSTR pszPath)` (D1145): NULL when
/// the path is not there.
#[unsafe(no_mangle)]
pub extern "system" fn ILCreateFromPathW(path: GuestPtr<u16>) -> Pidl {
    if path.is_null() {
        return Pidl::NULL;
    }
    IdList::parse(path).map_or(Pidl::NULL, IdList::into_raw)
}

/// `PIDLIST_ABSOLUTE ILCreateFromPathA(PCSTR pszPath)`.
#[unsafe(no_mangle)]
pub extern "system" fn ILCreateFromPathA(path: GuestPtr<u8>) -> Pidl {
    if path.is_null() {
        return Pidl::NULL;
    }
    let mut p = PathBuf::new();
    if k::MultiByteToWideChar(0, 0, path, -1, start_of_mut(&mut p.u), (known::PATH_UNITS - 1) as i32) <= 0 {
        return Pidl::NULL;
    }
    ILCreateFromPathW(start_of_mut(&mut p.u))
}

/// `HRESULT SHCreateItemFromParsingName(PCWSTR pszPath, IBindCtx *pbc,
/// REFIID riid, void **ppv)` (D753 §5): an `IShellItem` (or its
/// `IUnknown`) of an existing file or folder named by a drive path; a
/// bind context is ignored. NULL is `E_INVALIDARG`; a path not there is
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`; a path that is not a drive
/// path (relative, UNC, a parsing name) is `E_INVALIDARG` (inferred), and
/// so is a drive path with forward slashes (D758: observed in run 4).
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateItemFromParsingName(
    path: GuestPtr<u16>,
    _bc: Ptr,
    riid: GuestPtr<known::Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if path.is_null() {
        return hr::E_INVALIDARG;
    }
    let p = match existing(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if !is_item(riid) {
        return E_NOINTERFACE;
    }
    give(out, IdList::of_path(p).and_then(ShellItem::new).map(ShellItem::interface))
}
