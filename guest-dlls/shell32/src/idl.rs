//! Shell ID lists and shell items (M9 Task 22 follow-up, D348, amending
//! D325): the minimum namespace that makes `SHGetFolderLocation`,
//! `SHGetSpecialFolderLocation`, `SHGetKnownFolderIDList` and
//! `SHGetKnownFolderItem` usable: file-system folders, This PC and the
//! desktop.
//!
//! An ID list is minwine's own (programs treat items as opaque): a root item
//! for This PC (20 bytes, type 0x1F, CLSID_MyComputer, the size and type
//! Windows' has, shell-idlist probe run r1), a drive item ("C:\", 25 bytes,
//! type 0x2F) and one item per path component (type 0x31, then its UTF-16
//! name), then the 2-byte terminator. The desktop is the empty list. Lists
//! are COM task memory (`CoTaskMemAlloc`), as on Windows.

use guest_common::ptr::{
    addr_of, fetch_add_u64, read_u8, read_u16, read_u64, write_u8, write_u16, write_u32, write_u64,
};
use shell::hr;
use shell::known::{self, Csidl, PathBuf, kf};

use crate::imports::{self as k, CoTaskBlock};
use crate::{User, read_guid, resolve, user_of};

const T_ROOT: u8 = 0x1F;
const T_DRIVE: u8 = 0x2F;
const T_FOLDER: u8 = 0x31;
const ROOT_SIZE: usize = 20;
const DRIVE_SIZE: usize = 25;
/// CLSID_MyComputer {20D04FE0-3AEA-1069-A2D8-08002B30309D}.
const MY_COMPUTER: [u8; 16] =
    [0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30, 0x9D];
const COMPUTER_PARSING: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

const MK_E_NOOBJECT: u32 = 0x8004_01E5;
const E_NOINTERFACE: u32 = 0x8000_4002;
const MAX_PATH: u64 = 260;
/// The largest list built here: a path's units twice, and its items' heads.
const LIST_BYTES: usize = 2 * known::PATH_UNITS + 1024;

/// What an ID list names. (No allocator here to box the path; a target
/// lives on the stack for one call.)
#[allow(clippy::large_enum_variant)]
enum Target {
    Desktop,
    Computer,
    /// A file-system path (a drive root ends with its backslash).
    Path(PathBuf),
}

// ------------------------------------------------------------ building

/// A new ID list of `bytes` (the terminator added).
fn alloc_list(bytes: &[u8]) -> Option<CoTaskBlock> {
    let p = CoTaskBlock::new(bytes.len() as u64 + 2)?;
    for (i, &b) in bytes.iter().enumerate() {
        write_u8(p.addr() + i as u64, b);
    }
    write_u16(p.addr() + bytes.len() as u64, 0);
    Some(p)
}

/// The items of `t`, into `out`; `None` if they do not fit or a path is
/// not a drive path.
fn items(t: &Target, out: &mut [u8; LIST_BYTES]) -> Option<usize> {
    let mut n = 0usize;
    let mut put = |b: &[u8], n: &mut usize| -> Option<()> {
        out.get_mut(*n..*n + b.len())?.copy_from_slice(b);
        *n += b.len();
        Some(())
    };
    if matches!(t, Target::Desktop) {
        return Some(0);
    }
    let mut root = [0u8; ROOT_SIZE];
    root[0] = ROOT_SIZE as u8;
    root[2] = T_ROOT;
    root[3] = 0x50;
    root[4..20].copy_from_slice(&MY_COMPUTER);
    put(&root, &mut n)?;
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
    put(&drive, &mut n)?;
    // The path so far, to look each component up on disk.
    let mut so_far = PathBuf::new();
    for &c in &u[..2] {
        so_far.push(c);
    }
    let mut found = [0u16; FIND_DATA_UNITS];
    for given in u[2..].split(|&c| c == u16::from(b'\\')).filter(|c| !c.is_empty()) {
        if !so_far.push(u16::from(b'\\')) || !given.iter().all(|&c| so_far.push(c)) {
            return None;
        }
        let comp = disk_name(&mut so_far, &mut found).unwrap_or(given);
        let cb = 4 + 2 * (comp.len() + 1);
        if cb > 0xFFFF {
            return None;
        }
        put(&(cb as u16).to_le_bytes(), &mut n)?;
        put(&[T_FOLDER, 0], &mut n)?;
        for &c in comp {
            put(&c.to_le_bytes(), &mut n)?;
        }
        put(&[0, 0], &mut n)?;
    }
    Some(n)
}

/// `WIN32_FIND_DATAW`: its size in units, and `cFileName`'s offset.
const FIND_DATA_UNITS: usize = 592 / 2;
const FIND_NAME_AT: usize = 44 / 2;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

/// The name of the last component of `p` as the file system spells it
/// (Windows' items hold that spelling: run r3 kfidl-path-system, "other"
/// than the known folder's "system32"); `None` when it is not there (a
/// folder asked for with `KF_FLAG_DONT_VERIFY`), and the given name is used.
fn disk_name<'a>(p: &mut PathBuf, data: &'a mut [u16; FIND_DATA_UNITS]) -> Option<&'a [u16]> {
    let h = k::FindFirstFileW(crate::terminated(p), addr_of(data));
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    k::FindClose(h);
    let name = &data[FIND_NAME_AT..FIND_NAME_AT + 260];
    match name.iter().position(|&c| c == 0)? {
        0 => None,
        n => Some(&name[..n]),
    }
}

fn list_of(t: &Target) -> Result<CoTaskBlock, u32> {
    let mut b = [0u8; LIST_BYTES];
    let n = items(t, &mut b).ok_or(hr::E_FAIL)?;
    alloc_list(&b[..n]).ok_or(hr::E_OUTOFMEMORY)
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
fn desktop_path(out: &mut PathBuf) -> bool {
    match known::by_id(&known::Guid::from_bytes(&DESKTOP_ID)) {
        Some(i) => resolve(i, kf::DONT_VERIFY, User::Current, out).is_ok(),
        None => false,
    }
}

/// FOLDERID_Desktop {B4BFCC3A-DB2C-424C-B029-7FE99A87C641}.
const DESKTOP_ID: [u8; 16] =
    [0x3A, 0xCC, 0xBF, 0xB4, 0x2C, 0xDB, 0x4C, 0x42, 0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41];

// ------------------------------------------------------------ reading

/// The size of list `p` with its terminator (0 for NULL).
fn size_of(p: u64) -> u64 {
    if p == 0 {
        return 0;
    }
    let mut at = p;
    loop {
        let cb = u64::from(read_u16(at));
        if cb == 0 {
            return at - p + 2;
        }
        at += cb;
    }
}

/// What list `p` names, if it is one of minwine's.
fn target_of(p: u64) -> Option<Target> {
    let cb0 = read_u16(p) as u64;
    if cb0 == 0 {
        return Some(Target::Desktop);
    }
    if cb0 != ROOT_SIZE as u64 || read_u8(p + 2) != T_ROOT {
        return None;
    }
    let mut at = p + cb0;
    let cb1 = read_u16(at) as u64;
    if cb1 == 0 {
        return Some(Target::Computer);
    }
    if cb1 != DRIVE_SIZE as u64 || read_u8(at + 2) != T_DRIVE {
        return None;
    }
    let mut out = PathBuf::new();
    for i in 3..6 {
        out.push(u16::from(read_u8(at + i)));
    }
    at += cb1;
    let mut first = true;
    loop {
        let cb = read_u16(at) as u64;
        if cb == 0 {
            return Some(Target::Path(out));
        }
        if cb < 6 || read_u8(at + 2) != T_FOLDER {
            return None;
        }
        if !first && !out.push(u16::from(b'\\')) {
            return None;
        }
        first = false;
        let mut i = 4;
        while i + 1 < cb {
            let c = read_u16(at + i);
            if c == 0 {
                break;
            }
            if !out.push(c) {
                return None;
            }
            i += 2;
        }
        at += cb;
    }
}

/// The file-system path of list `p`: the desktop's for the empty list.
fn path_of(p: u64, out: &mut PathBuf) -> bool {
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
pub extern "system" fn ILGetSize(p: u64) -> u32 {
    size_of(p) as u32
}

/// `PIDLIST_RELATIVE ILClone(PCUIDLIST_RELATIVE pidl)`: NULL for NULL.
#[unsafe(no_mangle)]
pub extern "system" fn ILClone(p: u64) -> u64 {
    let n = size_of(p);
    if n == 0 {
        return 0;
    }
    let Some(c) = CoTaskBlock::new(n) else { return 0 };
    for i in 0..n {
        write_u8(c.addr() + i, read_u8(p + i));
    }
    // The caller's, for `ILFree`.
    c.into_raw()
}

/// `void ILFree(PIDLIST_RELATIVE pidl)`
#[unsafe(no_mangle)]
pub extern "system" fn ILFree(p: u64) {
    drop(CoTaskBlock::from_raw(p));
}

/// `BOOL ILIsEqual(PCIDLIST_ABSOLUTE pidl1, PCIDLIST_ABSOLUTE pidl2)`: two
/// NULLs are equal, one is not (run r1); minwine's lists compare as bytes.
#[unsafe(no_mangle)]
pub extern "system" fn ILIsEqual(a: u64, b: u64) -> u32 {
    if a == 0 || b == 0 {
        return u32::from(a == b);
    }
    let n = size_of(a);
    u32::from(n == size_of(b) && (0..n).all(|i| read_u8(a + i) == read_u8(b + i)))
}

/// Write `p`'s units and a NUL to `buf` (`cch` units); false, with a cut
/// and terminated copy, when it does not fit (run r2 path-ex-short).
fn copy_out(p: &PathBuf, buf: u64, cch: u64) -> bool {
    let u = p.units();
    let fit = (u.len() as u64).min(cch - 1);
    for (i, &c) in u.iter().take(fit as usize).enumerate() {
        write_u16(buf + 2 * i as u64, c);
    }
    write_u16(buf + 2 * fit, 0);
    fit == u.len() as u64
}

/// `BOOL SHGetPathFromIDListEx(PCIDLIST_ABSOLUTE pidl, PWSTR pszPath, DWORD
/// cchPath, GPFIDL_FLAGS uOpts)` (run r2 path-ex-*): the flags are taken;
/// the last error is 0 except for a zero-sized buffer, which is left alone.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListEx(pidl: u64, buf: u64, cch: u32, _flags: u32) -> u32 {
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
pub extern "system" fn SHGetPathFromIDListW(pidl: u64, buf: u64) -> u32 {
    SHGetPathFromIDListEx(pidl, buf, MAX_PATH as u32, 0)
}

/// `BOOL SHGetPathFromIDListA(PCIDLIST_ABSOLUTE pidl, LPSTR pszPath)`: the
/// path in the process code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetPathFromIDListA(pidl: u64, buf: u64) -> u32 {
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
pub extern "system" fn SHGetKnownFolderIDList(rfid: u64, flags: u32, token: u64, out: u64) -> u32 {
    if out == 0 || rfid == 0 {
        return hr::E_INVALIDARG;
    }
    write_u64(out, 0);
    match known_list(rfid, flags, token) {
        Ok(p) => {
            // The caller's, for `ILFree`/`CoTaskMemFree`.
            write_u64(out, p.into_raw());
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
pub extern "system" fn SHGetFolderLocation(_hwnd: u64, csidl: i32, token: u64, _reserved: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_u64(out, 0);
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
            write_u64(out, p.into_raw());
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `HRESULT SHGetSpecialFolderLocation(HWND hwnd, int csidl, PIDLIST_ABSOLUTE *ppidl)`
#[unsafe(no_mangle)]
pub extern "system" fn SHGetSpecialFolderLocation(hwnd: u64, csidl: i32, out: u64) -> u32 {
    SHGetFolderLocation(hwnd, csidl, 0, 0, out)
}

// ------------------------------------------------------------ IShellItem

/// IID_IUnknown, IID_IShellItem.
const IID_IUNKNOWN: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_ISHELLITEM: [u8; 16] =
    [0x1E, 0x6D, 0x82, 0x43, 0x18, 0xE7, 0xEE, 0x42, 0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE];

/// An item: its vtable, its references and its ID list.
mod item {
    pub const VTBL: u64 = 0;
    pub const REFS: u64 = 8;
    pub const LIST: u64 = 16;
    pub const SIZE: u64 = 24;
}

/// The vtable, made once.
static VTBL: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn vtable() -> u64 {
    use core::sync::atomic::Ordering;
    let v = VTBL.load(Ordering::Acquire);
    if v != 0 {
        return v;
    }
    let fns: [u64; 8] = [
        qi as *const () as u64,
        add_ref as *const () as u64,
        release as *const () as u64,
        bind_to_handler as *const () as u64,
        get_parent as *const () as u64,
        get_display_name as *const () as u64,
        get_attributes as *const () as u64,
        compare as *const () as u64,
    ];
    let Some(t) = CoTaskBlock::new(8 * fns.len() as u64) else { return 0 };
    for (i, &f) in fns.iter().enumerate() {
        write_u64(t.addr() + 8 * i as u64, f);
    }
    match VTBL.compare_exchange(0, t.addr(), Ordering::AcqRel, Ordering::Acquire) {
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
    let o = CoTaskBlock::new(item::SIZE).ok_or(hr::E_OUTOFMEMORY)?.into_raw();
    write_u64(o + item::VTBL, vt);
    write_u64(o + item::REFS, 1);
    write_u64(o + item::LIST, list.into_raw());
    Ok(o)
}

fn guid_is(p: u64, g: &[u8; 16]) -> bool {
    p != 0 && (0..16).all(|i| read_u8(p + i as u64) == g[i])
}

extern "system" fn qi(this: u64, riid: u64, out: u64) -> u32 {
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    if guid_is(riid, &IID_IUNKNOWN) || guid_is(riid, &IID_ISHELLITEM) {
        add_ref(this);
        write_u64(out, this);
        return hr::S_OK;
    }
    write_u64(out, 0);
    E_NOINTERFACE
}

extern "system" fn add_ref(this: u64) -> u32 {
    (fetch_add_u64(this + item::REFS, 1) + 1) as u32
}

extern "system" fn release(this: u64) -> u32 {
    let left = fetch_add_u64(this + item::REFS, u64::MAX) - 1;
    if left == 0 {
        drop(CoTaskBlock::from_raw(read_u64(this + item::LIST)));
        drop(CoTaskBlock::from_raw(this));
    }
    left as u32
}

/// No handler is supported here: `MK_E_NOOBJECT`, Windows' answer for a
/// handler an item does not have (run r2 item-bind-bogus), output NULL.
extern "system" fn bind_to_handler(_this: u64, _bc: u64, _bhid: u64, _riid: u64, out: u64) -> u32 {
    if out != 0 {
        write_u64(out, 0);
    }
    MK_E_NOOBJECT
}

/// The parent: a folder's parent folder, a drive's This PC, This PC's the
/// desktop; the desktop has none (`MK_E_NOOBJECT`, run r2 item-parent-*).
extern "system" fn get_parent(this: u64, out: u64) -> u32 {
    write_u64(out, 0);
    let parent = match target_of(read_u64(this + item::LIST)) {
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
            write_u64(out, o);
            hr::S_OK
        }
        Err(h) => h,
    }
}

/// `SIGDN_*`.
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
const SIGDN_DESKTOPABSOLUTEPARSING: u32 = 0x8002_8000;
const SIGDN_PARENTRELATIVEPARSING: u32 = 0x8001_8001;
const SIGDN_DESKTOPABSOLUTEEDITING: u32 = 0x8004_C000;
const SIGDN_URL: u32 = 0x8006_8000;

/// A name as Windows gives it (run r2 item-name-*): the path for the
/// file-system and absolute forms, `file:///` and forward slashes for the
/// URL, the last component for the relative and display forms (an
/// unknown form too). This PC's parsing name is its CLSID, its display
/// name "This PC", and it has no file-system path (`E_INVALIDARG`).
extern "system" fn get_display_name(this: u64, sigdn: u32, out: u64) -> u32 {
    write_u64(out, 0);
    let mut name = PathBuf::new();
    let absolute = matches!(sigdn, SIGDN_FILESYSPATH | SIGDN_DESKTOPABSOLUTEPARSING | SIGDN_DESKTOPABSOLUTEEDITING);
    match target_of(read_u64(this + item::LIST)) {
        None => return hr::E_FAIL,
        Some(Target::Computer) => {
            if sigdn == SIGDN_FILESYSPATH || sigdn == SIGDN_URL {
                return hr::E_INVALIDARG;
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
                return hr::E_FAIL;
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
    let Some(s) = CoTaskBlock::from_units(name.units().iter().copied()) else { return hr::E_OUTOFMEMORY };
    // The caller's, for `CoTaskMemFree`.
    write_u64(out, s.into_raw());
    hr::S_OK
}

/// `SFGAO_FILESYSTEM`, `SFGAO_FOLDER`, `SFGAO_FILESYSANCESTOR`.
const SFGAO_FILESYSTEM: u32 = 0x4000_0000;
const SFGAO_FOLDER: u32 = 0x2000_0000;
const SFGAO_FILESYSANCESTOR: u32 = 0x1000_0000;

/// The attributes of `mask` the item has; `S_OK` when it has them all,
/// else `S_FALSE` (run r2 item-attributes-*). Only the three file-system
/// and folder attributes are known here.
extern "system" fn get_attributes(this: u64, mask: u32, out: u64) -> u32 {
    let has = match target_of(read_u64(this + item::LIST)) {
        Some(Target::Computer) => SFGAO_FOLDER | SFGAO_FILESYSANCESTOR,
        Some(_) => SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_FILESYSANCESTOR,
        None => 0,
    };
    let got = has & mask;
    write_u32(out, got);
    if got == mask { hr::S_OK } else { hr::S_FALSE }
}

/// The parsing name of item `o`, for comparing.
fn parsing(o: u64, out: &mut PathBuf) -> bool {
    match target_of(read_u64(o + item::LIST)) {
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
extern "system" fn compare(this: u64, other: u64, _hint: u32, out: u64) -> u32 {
    let (mut a, mut b) = (PathBuf::new(), PathBuf::new());
    if !parsing(this, &mut a) || !parsing(other, &mut b) {
        return hr::E_INVALIDARG;
    }
    let ord = a.units().iter().map(|&c| upper(c)).cmp(b.units().iter().map(|&c| upper(c)));
    let v: i32 = match ord {
        core::cmp::Ordering::Less => -1,
        core::cmp::Ordering::Equal => 0,
        core::cmp::Ordering::Greater => 1,
    };
    write_u32(out, v as u32);
    if v == 0 { hr::S_OK } else { hr::S_FALSE }
}

/// `CO_E_NOTINITIALIZED`.
const CO_E_NOTINITIALIZED: u32 = 0x8004_01F0;

/// `HRESULT SHGetKnownFolderItem(REFKNOWNFOLDERID rfid, KNOWN_FOLDER_FLAG
/// flags, HANDLE hToken, REFIID riid, void **ppv)`: an `IShellItem` (or its
/// `IUnknown`) of the folder, in a thread that initialized COM
/// (`CO_E_NOTINITIALIZED` otherwise, run r2 item-without-com).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetKnownFolderItem(rfid: u64, flags: u32, token: u64, riid: u64, out: u64) -> u32 {
    write_u64(out, 0);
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
            write_u64(out, o);
            hr::S_OK
        }
        Err(h) => h,
    }
}
