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

use guest_common::field;
use guest_common::ptr::{
    GuestPtr, GuestSlice, addr_of, fetch_add_u64, write_bytes, write_ptr, write_u8, write_u16, write_u32,
};
use nt_types::abi::{IShellItemVtbl, IUnknownVtbl, ShItemId, Win32FindDataW};
use shell::hr;
use shell::known::{self, Csidl, PathBuf, kf};

use crate::imports::{self as k, CoTaskBlock};
use crate::{User, read_guid, resolve, user_of};
use nt_types::{Ptr, SPtr};

const T_ROOT: u8 = 0x1F;
const T_DRIVE: u8 = 0x2F;
const T_FOLDER: u8 = 0x31;
/// A file component (D753 §5, inferred: Windows' simple-item type).
const T_FILE: u8 = 0x32;
pub(crate) const ROOT_SIZE: usize = 20;
const DRIVE_SIZE: usize = 25;
/// CLSID_MyComputer {20D04FE0-3AEA-1069-A2D8-08002B30309D}.
const MY_COMPUTER: [u8; 16] =
    [0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30, 0x9D];
const COMPUTER_PARSING: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

const MK_E_NOOBJECT: u32 = 0x8004_01E5;
pub(crate) const E_NOINTERFACE: u32 = 0x8000_4002;
const MAX_PATH: u64 = 260;
/// The largest list built here: a path's units twice, and its items' heads.
pub(crate) const LIST_BYTES: usize = 2 * known::PATH_UNITS + 1024;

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

/// A new ID list of `bytes` (the terminator, an empty `SHITEMID`'s `cb`,
/// added).
pub(crate) fn alloc_list(bytes: &[u8]) -> Option<CoTaskBlock> {
    let p = CoTaskBlock::new(bytes.len() as u64 + 2)?;
    let list = GuestPtr::<u8>::new(p.addr());
    write_bytes(list, bytes);
    field!(list.add(bytes.len()).cast(), ShItemId.cb).write(0);
    Some(p)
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
pub(crate) fn components(mut so_far: PathBuf, rest: &[u16], out: &mut [u8; LIST_BYTES], mut n: usize) -> Option<usize> {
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

/// The list of the one file or folder `data` describes, relative to its
/// folder.
pub(crate) fn found_item(data: &Win32FindDataW) -> Result<CoTaskBlock, u32> {
    let len = data.file_name.iter().position(|&c| c == 0).unwrap_or(data.file_name.len());
    let ty = if data.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0 { T_FOLDER } else { T_FILE };
    let mut b = [0u8; LIST_BYTES];
    let mut n = 0;
    component(&data.file_name[..len], ty, &mut b, &mut n).ok_or(hr::E_FAIL)?;
    alloc_list(&b[..n]).ok_or(hr::E_OUTOFMEMORY)
}

pub(crate) const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
pub(crate) const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// The length of the last component of `p` as the file system spells it,
/// in `data.file_name` (Windows' items hold that spelling: run r3
/// kfidl-path-system, "other" than the known folder's "system32"), with
/// its attributes in `data`; `None` when it is not there (a folder asked
/// for with `KF_FLAG_DONT_VERIFY`), and the given name is used.
fn disk_name(p: &mut PathBuf, data: &mut Win32FindDataW) -> Option<usize> {
    let h = k::FindFirstFileW(crate::terminated(p), addr_of(data));
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    k::FindClose(h);
    match data.file_name.iter().position(|&c| c == 0)? {
        0 => None,
        n => Some(n),
    }
}

pub(crate) fn list_of(t: &Target) -> Result<CoTaskBlock, u32> {
    let mut b = [0u8; LIST_BYTES];
    let n = items(t, &mut b).ok_or(hr::E_FAIL)?;
    alloc_list(&b[..n]).ok_or(hr::E_OUTOFMEMORY)
}

/// The ID list of the file-system path `p`.
pub(crate) fn of_path(p: PathBuf) -> Result<CoTaskBlock, u32> {
    list_of(&Target::Path(p))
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

/// The `SHITEMID` at `at`: its `cb`, and its first data byte (minwine's
/// item type).
fn cb(at: u64) -> u64 {
    u64::from(field!(GuestPtr::new(at), ShItemId.cb).read())
}

fn kind(at: u64) -> u8 {
    field!(GuestPtr::new(at), ShItemId.ab_id).read()[0]
}

/// The size of list `p` with its terminator (0 for NULL).
pub(crate) fn size_of(p: u64) -> u64 {
    if p == 0 {
        return 0;
    }
    let mut at = p;
    loop {
        let cb = cb(at);
        if cb == 0 {
            return at - p + 2;
        }
        at += cb;
    }
}

/// What list `p` names, if it is one of minwine's.
pub(crate) fn target_of(p: u64) -> Option<Target> {
    let cb0 = cb(p);
    if cb0 == 0 {
        return Some(Target::Desktop);
    }
    if cb0 != ROOT_SIZE as u64 || kind(p) != T_ROOT {
        return None;
    }
    let mut at = p + cb0;
    let cb1 = cb(at);
    if cb1 == 0 {
        return Some(Target::Computer);
    }
    if cb1 != DRIVE_SIZE as u64 || kind(at) != T_DRIVE {
        return None;
    }
    let mut out = PathBuf::new();
    // The drive item's "X:\" at 3.
    let drive = GuestSlice::<u8>::new(GuestPtr::new(at), DRIVE_SIZE);
    for i in 3..6 {
        out.push(u16::from(drive.get(i)));
    }
    at += cb1;
    let mut first = true;
    loop {
        let cb = cb(at);
        if cb == 0 {
            return Some(Target::Path(out));
        }
        if cb < 6 || !matches!(kind(at), T_FOLDER | T_FILE) {
            return None;
        }
        if !first && !out.push(u16::from(b'\\')) {
            return None;
        }
        first = false;
        // The folder item's name from 4: the whole units the item holds.
        let name = GuestSlice::<u16>::new(GuestPtr::<u8>::new(at).add(4).cast(), (cb as usize - 4) / 2);
        for c in name.iter() {
            if c == 0 {
                break;
            }
            if !out.push(c) {
                return None;
            }
        }
        at += cb;
    }
}

/// The file-system path of list `p`: the desktop's for the empty list.
pub(crate) fn path_of(p: u64, out: &mut PathBuf) -> bool {
    match target_of(p) {
        Some(Target::Path(q)) => {
            out.clear();
            q.units().iter().all(|&c| out.push(c))
        }
        Some(Target::Desktop) => desktop_path(out),
        _ => false,
    }
}

// ------------------------------------------------------------ IL functions

/// `UINT ILGetSize(PCUIDLIST_RELATIVE pidl)`: 0 for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn ILGetSize(p: Ptr) -> u32 {
    let p = nt_types::wide(p);
    size_of(p) as u32
}

/// `PIDLIST_RELATIVE ILClone(PCUIDLIST_RELATIVE pidl)`: NULL for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn ILClone(p: Ptr) -> u64 {
    let p = nt_types::wide(p);
    let n = size_of(p);
    if n == 0 {
        return 0;
    }
    let Some(c) = CoTaskBlock::new(n) else { return 0 };
    let (from, to) = (
        GuestSlice::<u8>::new(GuestPtr::new(p), n as usize),
        GuestSlice::<u8>::new(GuestPtr::new(c.addr()), n as usize),
    );
    for i in 0..n as usize {
        to.set(i, from.get(i));
    }
    // The caller's, for `ILFree`.
    c.into_raw()
}

/// `void ILFree(PIDLIST_RELATIVE pidl)`
#[unsafe(no_mangle)]
pub extern "system" fn ILFree(p: Ptr) {
    let p = nt_types::wide(p);
    drop(CoTaskBlock::from_raw(p));
}

/// `BOOL ILIsEqual(PCIDLIST_ABSOLUTE pidl1, PCIDLIST_ABSOLUTE pidl2)`: two
/// NULLs are equal, one is not (run r1); minwine's lists compare as bytes.
#[unsafe(no_mangle)]
pub extern "system" fn ILIsEqual(a: Ptr, b: Ptr) -> u32 {
    let a = nt_types::wide(a);
    let b = nt_types::wide(b);
    if a == 0 || b == 0 {
        return u32::from(a == b);
    }
    let n = size_of(a);
    let (x, y) =
        (GuestSlice::<u8>::new(GuestPtr::new(a), n as usize), GuestSlice::<u8>::new(GuestPtr::new(b), n as usize));
    u32::from(n == size_of(b) && (0..n as usize).all(|i| x.get(i) == y.get(i)))
}

/// Write `p`'s units and a NUL to `buf` (`cch` units); false, with a cut
/// and terminated copy, when it does not fit (run r2 path-ex-short).
fn copy_out(p: &PathBuf, buf: u64, cch: u64) -> bool {
    let u = p.units();
    let fit = (u.len() as u64).min(cch - 1) as usize;
    let out = GuestSlice::<u16>::new(GuestPtr::new(buf), fit + 1);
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
pub extern "system" fn SHGetPathFromIDListEx(pidl: Ptr, buf: Ptr, cch: u32, _flags: u32) -> u32 {
    let pidl = nt_types::wide(pidl);
    let buf = nt_types::wide(buf);
    if cch == 0 {
        return 0;
    }
    k::SetLastError(0);
    let mut p = PathBuf::new();
    if pidl == 0 || !path_of(pidl, &mut p) {
        write_u16(buf, 0);
        return 0;
    }
    u32::from(copy_out(&p, buf, u64::from(cch)))
}

/// `BOOL SHGetPathFromIDListW(PCIDLIST_ABSOLUTE pidl, LPWSTR pszPath)`: a
/// `MAX_PATH` buffer.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListW(pidl: Ptr, buf: Ptr) -> u32 {
    let pidl = nt_types::wide(pidl);
    let buf = nt_types::wide(buf);
    SHGetPathFromIDListEx(nt_types::narrow(pidl), nt_types::narrow(buf), MAX_PATH as u32, 0)
}

/// `BOOL SHGetPathFromIDListA(PCIDLIST_ABSOLUTE pidl, LPSTR pszPath)`: the
/// path in the process code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListA(pidl: Ptr, buf: Ptr) -> u32 {
    let pidl = nt_types::wide(pidl);
    let buf = nt_types::wide(buf);
    k::SetLastError(0);
    let mut p = PathBuf::new();
    if pidl == 0 || !path_of(pidl, &mut p) || p.len as u64 >= MAX_PATH {
        write_u8(buf, 0);
        return 0;
    }
    let src = crate::terminated(&mut p);
    u32::from(k::WideCharToMultiByte(0, 0, src, -1, buf, MAX_PATH as i32, 0, 0) != 0)
}

// ------------------------------------------------------------ the folder functions

/// `HRESULT SHGetKnownFolderIDList(REFKNOWNFOLDERID rfid, DWORD dwFlags,
/// HANDLE hToken, PIDLIST_ABSOLUTE *ppidl)`: the flags and the token as
/// `SHGetKnownFolderPath` takes them (D326); NULL on failure.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetKnownFolderIDList(rfid: Ptr, flags: u32, token: SPtr, out: Ptr) -> u32 {
    let rfid = nt_types::wide(rfid);
    let token = nt_types::wide_s(token);
    let out = nt_types::wide(out);
    if out == 0 || rfid == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    match known_list(rfid, flags, token) {
        Ok(p) => {
            // The caller's, for `ILFree`/`CoTaskMemFree`.
            write_ptr(out, p.into_raw());
            hr::S_OK
        }
        Err(h) => h,
    }
}

fn known_list(rfid: u64, flags: u32, token: u64) -> Result<CoTaskBlock, u32> {
    let t = known_target_of(rfid, flags, token)?;
    list_of(&t)
}

fn known_target_of(rfid: u64, flags: u32, token: u64) -> Result<Target, u32> {
    let id = read_guid(rfid);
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
pub extern "system" fn SHGetFolderLocation(_hwnd: SPtr, csidl: i32, token: SPtr, _reserved: u32, out: Ptr) -> u32 {
    let _hwnd = nt_types::wide_s(_hwnd);
    let token = nt_types::wide_s(token);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    let c = csidl as u32;
    let r = (|| -> Result<CoTaskBlock, u32> {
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
        list_of(&t)
    })();
    match r {
        Ok(p) => {
            // The caller's, for `ILFree`/`CoTaskMemFree`.
            write_ptr(out, p.into_raw());
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT SHGetSpecialFolderLocation(HWND hwnd, int csidl, PIDLIST_ABSOLUTE *ppidl)`
#[unsafe(no_mangle)]
pub extern "system" fn SHGetSpecialFolderLocation(hwnd: SPtr, csidl: i32, out: Ptr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    let out = nt_types::wide(out);
    SHGetFolderLocation(nt_types::narrow(hwnd), csidl, 0, 0, nt_types::narrow(out))
}

// ------------------------------------------------------------ IShellItem

/// IID_IUnknown, IID_IShellItem.
pub(crate) const IID_IUNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_ISHELLITEM: [u8; 16] =
    [0x1E, 0x6D, 0x82, 0x43, 0x18, 0xE7, 0xEE, 0x42, 0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE];

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// An item, in COM task memory: its vtable (the COM head, at 0), its
    /// references and its ID list (minwine's, private). Before: `mod item`
    /// (`VTBL` 0, `REFS` 8, `LIST` 16, `SIZE` 24).
    #[repr(C)]
    struct ShellItem {
        vtbl: u64 = 0,
        refs: u64 = 8,
        list: u64 = 16,
    }
}

/// Item `this`.
fn item(this: u64) -> GuestPtr<ShellItem> {
    GuestPtr::new(this)
}

/// Item `this`'s ID list.
fn list(this: u64) -> u64 {
    field!(item(this), ShellItem.list).read()
}

/// The file-system path of item `o` when it is one of shell32's own (its
/// vtable is this DLL's); a program's own `IShellItem` is not read
/// (`SHAddToRecentDocs`, D748 §1).
pub(crate) fn item_path(o: u64, out: &mut PathBuf) -> bool {
    let vt = VTBL.load(core::sync::atomic::Ordering::Acquire);
    o != 0 && vt != 0 && field!(item(o), ShellItem.vtbl).read() == vt && path_of(list(o), out)
}

/// The vtable, made once.
static VTBL: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn vtable() -> u64 {
    vtable_once(&VTBL, || IShellItemVtbl {
        unknown: IUnknownVtbl {
            query_interface: nt_types::narrow(qi as *const () as u64),
            add_ref: nt_types::narrow(add_ref as *const () as u64),
            release: nt_types::narrow(release as *const () as u64),
        },
        bind_to_handler: nt_types::narrow(bind_to_handler as *const () as u64),
        get_parent: nt_types::narrow(get_parent as *const () as u64),
        get_display_name: nt_types::narrow(get_display_name as *const () as u64),
        get_attributes: nt_types::narrow(get_attributes as *const () as u64),
        compare: nt_types::narrow(compare as *const () as u64),
    })
}

/// The vtable `cell` holds, made by `make` at the first call; 0 without
/// memory.
pub(crate) fn vtable_once<V: guest_common::ptr::Pod>(
    cell: &core::sync::atomic::AtomicU64,
    make: impl FnOnce() -> V,
) -> u64 {
    use core::sync::atomic::Ordering;
    let v = cell.load(Ordering::Acquire);
    if v != 0 {
        return v;
    }
    let Some(t) = CoTaskBlock::new(core::mem::size_of::<V>() as u64) else { return 0 };
    GuestPtr::new(t.addr()).write(make());
    match cell.compare_exchange(0, t.addr(), Ordering::AcqRel, Ordering::Acquire) {
        // Kept for the rest of the process.
        Ok(_) => t.into_raw(),
        Err(other) => other,
    }
}

/// A new item owning `list` (freed on failure), with one reference: the
/// caller's, until `release` drops the last.
fn new_item(list: CoTaskBlock) -> Result<u64, u32> {
    let vt = vtable();
    if vt == 0 {
        return Err(hr::E_OUTOFMEMORY);
    }
    let o = CoTaskBlock::new(core::mem::size_of::<ShellItem>() as u64).ok_or(hr::E_OUTOFMEMORY)?.into_raw();
    let it = item(o);
    field!(it, ShellItem.vtbl).write(vt);
    field!(it, ShellItem.refs).write(1);
    field!(it, ShellItem.list).write(list.into_raw());
    Ok(o)
}

pub(crate) fn guid_is(p: u64, g: &[u8; 16]) -> bool {
    let b = GuestSlice::<u8>::new(GuestPtr::new(p), 16);
    p != 0 && (0..16).all(|i| b.get(i) == g[i])
}

extern "system" fn qi(this: Ptr, riid: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let riid = nt_types::wide(riid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    if guid_is(riid, &IID_IUNKNOWN) || guid_is(riid, &IID_ISHELLITEM) {
        add_ref(nt_types::narrow(this));
        write_ptr(out, this);
        return hr::S_OK;
    }
    write_ptr(out, 0);
    E_NOINTERFACE
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    (fetch_add_u64(field!(item(this), ShellItem.refs).addr(), 1) + 1) as u32
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let left = fetch_add_u64(field!(item(this), ShellItem.refs).addr(), u64::MAX) - 1;
    if left == 0 {
        drop(CoTaskBlock::from_raw(list(this)));
        drop(CoTaskBlock::from_raw(this));
    }
    left as u32
}

/// No handler is supported here: `MK_E_NOOBJECT`, Windows' answer for a
/// handler an item does not have (run r2 item-bind-bogus), output NULL.
extern "system" fn bind_to_handler(_this: Ptr, _bc: Ptr, _bhid: Ptr, _riid: Ptr, out: Ptr) -> u32 {
    let _this = nt_types::wide(_this);
    let _bc = nt_types::wide(_bc);
    let _bhid = nt_types::wide(_bhid);
    let _riid = nt_types::wide(_riid);
    let out = nt_types::wide(out);
    if out != 0 {
        write_ptr(out, 0);
    }
    MK_E_NOOBJECT
}

/// The parent: a folder's parent folder, a drive's This PC, This PC's the
/// desktop; the desktop has none (`MK_E_NOOBJECT`, run r2 item-parent-*).
extern "system" fn get_parent(this: Ptr, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    write_ptr(out, 0);
    let parent = match target_of(list(this)) {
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
    let r = list_of(&parent).and_then(new_item);
    match r {
        Ok(o) => {
            write_ptr(out, o);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `SIGDN_*`.
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
pub(crate) const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
pub(crate) const SIGDN_PARENTRELATIVEPARSING: u32 = 0x8001_8001;
const SIGDN_DESKTOPABSOLUTEEDITING: u32 = 0x8004_C000;
const SIGDN_URL: u32 = 0x8006_8000;

/// A name as Windows gives it (run r2 item-name-*): the path for the
/// file-system and absolute forms, `file:///` and forward slashes for the
/// URL, the last component for the relative and display forms (an
/// unknown form too). This PC's parsing name is its CLSID, its display
/// name "This PC", and it has no file-system path (`E_INVALIDARG`).
extern "system" fn get_display_name(this: Ptr, sigdn: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    write_ptr(out, 0);
    match name_of(list(this), sigdn) {
        Ok(s) => {
            // The caller's, for `CoTaskMemFree`.
            write_ptr(out, s.into_raw());
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// The name of list `p` in the form `sigdn`.
pub(crate) fn name_of(p: u64, sigdn: u32) -> Result<CoTaskBlock, u32> {
    let mut name = PathBuf::new();
    let absolute = matches!(sigdn, SIGDN_FILESYSPATH | SIGDN_DESKTOPABSOLUTEPARSING | SIGDN_DESKTOPABSOLUTEEDITING);
    match target_of(p) {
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
    CoTaskBlock::from_units(name.units().iter().copied()).ok_or(hr::E_OUTOFMEMORY)
}

/// `SFGAO_FILESYSTEM`, `SFGAO_FOLDER`, `SFGAO_FILESYSANCESTOR`,
/// `SFGAO_READONLY`.
const SFGAO_FILESYSTEM: u32 = 0x4000_0000;
pub(crate) const SFGAO_FOLDER: u32 = 0x2000_0000;
const SFGAO_FILESYSANCESTOR: u32 = 0x1000_0000;
const SFGAO_READONLY: u32 = 0x0004_0000;

/// The type of list `p`'s last item (0 for the desktop's empty list).
fn last_kind(p: u64) -> u8 {
    let mut at = p;
    let mut last = 0;
    loop {
        let cb = cb(at);
        if cb == 0 {
            return last;
        }
        last = kind(at);
        at += cb;
    }
}

/// The attributes of `mask` the item has; `S_OK` when it has them all,
/// else `S_FALSE` (run r2 item-attributes-*). Only the file-system,
/// folder and read-only attributes are known here. A path's are read from
/// the disk (D753 §5): a directory is a folder, a file is not, a
/// read-only file is `SFGAO_READONLY`; a path the disk does not have keeps
/// its item's type.
extern "system" fn get_attributes(this: Ptr, mask: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let out = nt_types::wide(out);
    let got = attributes_of(list(this)) & mask;
    write_u32(out, got);
    if got == mask { hr::S_OK } else { hr::S_FALSE }
}

/// The attributes the item list `p` names has.
pub(crate) fn attributes_of(p: u64) -> u32 {
    let folder = SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR;
    match target_of(p) {
        Some(Target::Computer) => SFGAO_FOLDER | SFGAO_FILESYSANCESTOR,
        Some(Target::Path(mut q)) => match k::GetFileAttributesW(crate::terminated(&mut q)) {
            INVALID_FILE_ATTRIBUTES if last_kind(p) == T_FILE => SFGAO_FILESYSTEM,
            INVALID_FILE_ATTRIBUTES => folder,
            a if a & FILE_ATTRIBUTE_DIRECTORY != 0 => folder,
            a if a & FILE_ATTRIBUTE_READONLY != 0 => SFGAO_FILESYSTEM | SFGAO_READONLY,
            _ => SFGAO_FILESYSTEM,
        },
        Some(Target::Desktop) => folder,
        None => 0,
    }
}

/// The parsing name of list `p`, for comparing.
fn parsing(p: u64, out: &mut PathBuf) -> bool {
    match target_of(p) {
        Some(Target::Computer) => out.push_str(COMPUTER_PARSING),
        Some(Target::Desktop) => desktop_path(out),
        Some(Target::Path(p)) => {
            *out = p;
            true
        }
        None => false,
    }
}

fn upper(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

/// Compare by parsing name, case-insensitively: `S_OK` and 0 when equal,
/// else `S_FALSE` and the order (run r2 item-compare-*). A NULL item
/// faults, as on Windows (item-compare-null).
extern "system" fn compare(this: Ptr, other: Ptr, _hint: u32, out: Ptr) -> u32 {
    let this = nt_types::wide(this);
    let other = nt_types::wide(other);
    let out = nt_types::wide(out);
    let Some(v) = order(list(this), list(other)) else { return hr::E_INVALIDARG };
    write_u32(out, v as u32);
    if v == 0 { hr::S_OK } else { hr::S_FALSE }
}

/// The order of lists `x` and `y` by their parsing names: -1, 0 or 1.
pub(crate) fn order(x: u64, y: u64) -> Option<i32> {
    let (mut a, mut b) = (PathBuf::new(), PathBuf::new());
    if !parsing(x, &mut a) || !parsing(y, &mut b) {
        return None;
    }
    let ord = a.units().iter().map(|&c| upper(c)).cmp(b.units().iter().map(|&c| upper(c)));
    Some(match ord {
        core::cmp::Ordering::Less => -1,
        core::cmp::Ordering::Equal => 0,
        core::cmp::Ordering::Greater => 1,
    })
}

/// `CO_E_NOTINITIALIZED`.
const CO_E_NOTINITIALIZED: u32 = 0x8004_01F0;

/// `HRESULT SHGetKnownFolderItem(REFKNOWNFOLDERID rfid, KNOWN_FOLDER_FLAG
/// flags, HANDLE hToken, REFIID riid, void **ppv)`: an `IShellItem` (or its
/// `IUnknown`) of the folder, in a thread that initialized COM
/// (`CO_E_NOTINITIALIZED` otherwise, run r2 item-without-com).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetKnownFolderItem(rfid: Ptr, flags: u32, token: SPtr, riid: Ptr, out: Ptr) -> u32 {
    let rfid = nt_types::wide(rfid);
    let token = nt_types::wide_s(token);
    let riid = nt_types::wide(riid);
    let out = nt_types::wide(out);
    write_ptr(out, 0);
    let mut ty = [0u32; 2];
    if k::CoGetApartmentType(addr_of(&mut ty[0]), addr_of(&mut ty[1])) == CO_E_NOTINITIALIZED {
        return CO_E_NOTINITIALIZED;
    }
    if !guid_is(riid, &IID_IUNKNOWN) && !guid_is(riid, &IID_ISHELLITEM) {
        // The folder is looked up first (run r2: a bogus folder is
        // FILE_NOT_FOUND whatever the interface).
        return match known_target_of(rfid, flags, token) {
            Ok(_) => E_NOINTERFACE,
            Err(h) => h,
        };
    }
    match known_list(rfid, flags, token).and_then(new_item) {
        Ok(o) => {
            write_ptr(out, o);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// The file-system path the program's string at `path` names, as the
/// functions that parse names take it: absolute, on a drive, and there.
pub(crate) fn existing(path: u64) -> Result<PathBuf, u32> {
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

/// The list a parsing name gives: a path's, or This PC's by its CLSID.
pub(crate) fn parse(name: u64) -> Result<CoTaskBlock, u32> {
    let mut p = PathBuf::new();
    if crate::read_wide(name, &mut p)
        && p.len == COMPUTER_PARSING.len()
        && p.units().iter().zip(COMPUTER_PARSING.encode_utf16()).all(|(&a, b)| upper(a) == b)
    {
        return list_of(&Target::Computer);
    }
    of_path(existing(name)?)
}

/// `HRESULT SHParseDisplayName(PCWSTR pszName, IBindCtx *pbc,
/// PIDLIST_ABSOLUTE *ppidl, SFGAOF sfgaoIn, SFGAOF *psfgaoOut)` (D1145): a
/// path that is there, or This PC. `psfgaoOut` gets the attributes asked for
/// that the item has.
#[unsafe(no_mangle)]
pub extern "system" fn SHParseDisplayName(name: Ptr, _bc: Ptr, out: Ptr, ask: u32, attributes: Ptr) -> u32 {
    let (name, out, attributes) = (nt_types::wide(name), nt_types::wide(out), nt_types::wide(attributes));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    if attributes != 0 {
        write_u32(attributes, 0);
    }
    if name == 0 {
        return hr::E_INVALIDARG;
    }
    match parse(name) {
        Ok(l) => {
            if attributes != 0 {
                write_u32(attributes, attributes_of(l.addr()) & ask);
            }
            // The caller's, for `ILFree`.
            write_ptr(out, l.into_raw());
            hr::S_OK
        }
        Err(e) => e,
    }
}

/// `PIDLIST_ABSOLUTE ILCreateFromPathW(PCWSTR pszPath)` (D1145): NULL when
/// the path is not there.
#[unsafe(no_mangle)]
pub extern "system" fn ILCreateFromPathW(path: Ptr) -> u64 {
    let path = nt_types::wide(path);
    if path == 0 {
        return 0;
    }
    // The caller's, for `ILFree`.
    parse(path).map_or(0, CoTaskBlock::into_raw)
}

/// `PIDLIST_ABSOLUTE ILCreateFromPathA(PCSTR pszPath)`.
#[unsafe(no_mangle)]
pub extern "system" fn ILCreateFromPathA(path: Ptr) -> u64 {
    let path = nt_types::wide(path);
    if path == 0 {
        return 0;
    }
    let mut p = PathBuf::new();
    if k::MultiByteToWideChar(0, 0, path, -1, addr_of(&mut p.u), (known::PATH_UNITS - 1) as i32) <= 0 {
        return 0;
    }
    ILCreateFromPathW(nt_types::narrow(addr_of(&mut p.u)))
}

/// `HRESULT SHCreateItemFromParsingName(PCWSTR pszPath, IBindCtx *pbc,
/// REFIID riid, void **ppv)` (D753 §5): an `IShellItem` (or its
/// `IUnknown`) of an existing file or folder named by a drive path; a
/// bind context is ignored. NULL is `E_INVALIDARG`; a path not there is
/// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`; a path that is not a drive
/// path (relative, UNC, a parsing name) is `E_INVALIDARG` (inferred), and
/// so is a drive path with forward slashes (D758: observed in run 4).
#[unsafe(no_mangle)]
pub extern "system" fn SHCreateItemFromParsingName(path: Ptr, _bc: Ptr, riid: Ptr, out: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let _bc = nt_types::wide(_bc);
    let riid = nt_types::wide(riid);
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    if path == 0 {
        return hr::E_INVALIDARG;
    }
    let p = match existing(path) {
        Ok(p) => p,
        Err(e) => return e,
    };
    if !guid_is(riid, &IID_IUNKNOWN) && !guid_is(riid, &IID_ISHELLITEM) {
        return E_NOINTERFACE;
    }
    match list_of(&Target::Path(p)).and_then(new_item) {
        Ok(o) => {
            write_ptr(out, o);
            hr::S_OK
        }
        Err(h) => h,
    }
}
