//! `SHGetDesktopFolder` and the shell folder object (D1204): `IShellFolder`
//! over the ID lists of [`idl`](crate::idl) (D348), for the desktop, This PC
//! and the folders of the file system, with its enumerator, `IEnumIDList`.
//!
//! An object holds the absolute list of its folder; the lists it takes and
//! gives are relative to that one. A list below the desktop starts at This
//! PC, as `SHParseDisplayName`'s do, also for the files of the desktop
//! directory. What needs an object minwine does not have (a view, a context
//! menu, an icon handler) is refused and logged once.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, fetch_add_u64, write_ptr, write_u32};
use nt_types::abi::{IEnumIdListVtbl, IShellFolderVtbl, IUnknownVtbl, StrRetWstr, Win32FindDataW};
use nt_types::{Ptr, SPtr, narrow, wide};
use shell::hr;
use shell::known::PathBuf;

use crate::fileinfo::FILE_ATTRIBUTE_HIDDEN;
use crate::idl::{
    self, E_NOINTERFACE, FILE_ATTRIBUTE_DIRECTORY, IID_IUNKNOWN, INVALID_HANDLE_VALUE, LIST_BYTES, ROOT_SIZE,
    SFGAO_FOLDER, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_PARENTRELATIVEPARSING, Target,
};
use crate::imports::{self as k, CoTaskBlock};

/// {000214E6-0000-0000-C000-000000000046}, {000214F2-...}.
const IID_ISHELLFOLDER: [u8; 16] = [0xE6, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_IENUMIDLIST: [u8; 16] = [0xF2, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

/// `SHCONTF_*`.
const SHCONTF_FOLDERS: u32 = 0x20;
const SHCONTF_NONFOLDERS: u32 = 0x40;
const SHCONTF_INCLUDEHIDDEN: u32 = 0x80;
/// `SHGDN_*`.
const SHGDN_INFOLDER: u32 = 1;
const SHGDN_FORPARSING: u32 = 0x8000;
/// `STRRET_WSTR`.
const STRRET_WSTR: u32 = 0;
/// `GetDriveType`'s answers for a letter without a drive.
const DRIVE_UNKNOWN: u32 = 0;
const DRIVE_NO_ROOT_DIR: u32 = 1;

const BACKSLASH: u16 = b'\\' as u16;

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// A folder or an enumerator, in COM task memory: its vtable (the COM
    /// head, at 0), its references and its folder's absolute list, which it
    /// owns. The rest is the enumerator's: its `SHCONTF_*` flags, the search
    /// handle (0 before the search, `INVALID_HANDLE_VALUE` after it) and the
    /// steps taken.
    #[repr(C)]
    struct Object {
        vtbl: u64 = 0,
        refs: u64 = 8,
        list: u64 = 16,
        flags: u64 = 24,
        find: u64 = 32,
        at: u64 = 40,
    }
}

fn object(this: u64) -> GuestPtr<Object> {
    GuestPtr::new(this)
}

fn list(this: u64) -> u64 {
    field!(object(this), Object.list).read()
}

/// A new object with one reference, the caller's.
fn new_object(vtbl: u64, list: CoTaskBlock, flags: u32) -> Result<u64, u32> {
    if vtbl == 0 {
        return Err(hr::E_OUTOFMEMORY);
    }
    let o = CoTaskBlock::new(size_of::<Object>() as u64).ok_or(hr::E_OUTOFMEMORY)?.into_raw();
    let p = object(o);
    field!(p, Object.vtbl).write(vtbl);
    field!(p, Object.refs).write(1);
    field!(p, Object.list).write(list.into_raw());
    field!(p, Object.flags).write(u64::from(flags));
    field!(p, Object.find).write(0);
    field!(p, Object.at).write(0);
    Ok(o)
}

/// Object `r` into `*out`, or its error.
fn give(out: u64, r: Result<u64, u32>) -> u32 {
    match r {
        Ok(o) => {
            write_ptr(out, o);
            hr::S_OK
        }
        Err(h) => h,
    }
}

fn query(this: Ptr, riid: Ptr, out: Ptr, own: &[u8; 16]) -> u32 {
    let (riid, to) = (wide(riid), wide(out));
    if to == 0 {
        return hr::E_INVALIDARG;
    }
    if idl::guid_is(riid, &IID_IUNKNOWN) || idl::guid_is(riid, own) {
        add_ref(this);
        write_ptr(to, wide(this));
        return hr::S_OK;
    }
    write_ptr(to, 0);
    E_NOINTERFACE
}

extern "system" fn add_ref(this: Ptr) -> u32 {
    (fetch_add_u64(field!(object(wide(this)), Object.refs).addr(), 1) + 1) as u32
}

extern "system" fn release(this: Ptr) -> u32 {
    let this = wide(this);
    let left = fetch_add_u64(field!(object(this), Object.refs).addr(), u64::MAX) - 1;
    if left == 0 {
        close_search(this);
        drop(CoTaskBlock::from_raw(list(this)));
        drop(CoTaskBlock::from_raw(this));
    }
    left as u32
}

/// The method `what` needs an object minwine does not have; logged once.
fn refused(logged: &AtomicU32, what: &[u8]) {
    if logged.swap(1, Ordering::Relaxed) == 0 {
        guest_common::log::log(&[b"shell32: IShellFolder::", what, b" is not implemented; the call fails (D1204)"]);
    }
}

// ------------------------------------------------------------ IShellFolder

static FOLDER: AtomicU64 = AtomicU64::new(0);

fn new_folder(list: CoTaskBlock) -> Result<u64, u32> {
    let vtbl = idl::vtable_once(&FOLDER, || IShellFolderVtbl {
        unknown: IUnknownVtbl {
            query_interface: narrow(f_query as *const () as u64),
            add_ref: narrow(add_ref as *const () as u64),
            release: narrow(release as *const () as u64),
        },
        parse_display_name: narrow(f_parse as *const () as u64),
        enum_objects: narrow(f_enum as *const () as u64),
        bind_to_object: narrow(f_bind as *const () as u64),
        bind_to_storage: narrow(f_storage as *const () as u64),
        compare_ids: narrow(f_compare as *const () as u64),
        create_view_object: narrow(f_view as *const () as u64),
        get_attributes_of: narrow(f_attributes as *const () as u64),
        get_ui_object_of: narrow(f_ui as *const () as u64),
        get_display_name_of: narrow(f_name as *const () as u64),
        set_name_of: narrow(f_rename as *const () as u64),
    });
    new_object(vtbl, list, 0)
}

/// `HRESULT SHGetDesktopFolder(IShellFolder **ppshf)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetDesktopFolder(out: Ptr) -> u32 {
    let out = wide(out);
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    give(out, idl::list_of(&Target::Desktop).and_then(new_folder))
}

extern "system" fn f_query(this: Ptr, riid: Ptr, out: Ptr) -> u32 {
    query(this, riid, out, &IID_ISHELLFOLDER)
}

/// The absolute list of `rel` in folder `this`; NULL is the folder itself.
fn absolute(this: u64, rel: u64) -> Result<CoTaskBlock, u32> {
    let base = list(this);
    // Without its terminator.
    let head = idl::size_of(base) - 2;
    let tail = idl::size_of(rel).max(2);
    let b = CoTaskBlock::new(head + tail).ok_or(hr::E_OUTOFMEMORY)?;
    ptr::copy(b.addr(), base, head);
    if rel == 0 {
        GuestPtr::<u16>::new(b.addr() + head).write(0);
    } else {
        ptr::copy(b.addr() + head, rel, tail);
    }
    Ok(b)
}

/// List `l` without its first `skip` bytes, whole items.
fn after(l: CoTaskBlock, skip: u64) -> Result<CoTaskBlock, u32> {
    let n = idl::size_of(l.addr()) - skip;
    let b = CoTaskBlock::new(n).ok_or(hr::E_OUTOFMEMORY)?;
    ptr::copy(b.addr(), l.addr() + skip, n);
    Ok(b)
}

/// A name with a drive or a CLSID in front, which only the desktop and This
/// PC parse.
fn is_absolute(u: &[u16]) -> bool {
    u.get(1) == Some(&u16::from(b':')) || u.starts_with(&[u16::from(b':'); 2])
}

/// `dir` and the relative name `u`, checked: there, and below `dir`.
fn below(dir: &PathBuf, u: &[u16]) -> Result<PathBuf, u32> {
    let dots = |c: &[u16]| !c.is_empty() && c.len() <= 2 && c.iter().all(|&d| d == u16::from(b'.'));
    if u.is_empty() || u[0] == BACKSLASH || is_absolute(u) || u.split(|&c| c == BACKSLASH).any(dots) {
        return Err(hr::E_INVALIDARG);
    }
    let mut p = dir.clone();
    if p.units().last() != Some(&BACKSLASH) {
        p.push(BACKSLASH);
    }
    if !u.iter().all(|&c| p.push(c)) {
        return Err(hr::E_INVALIDARG);
    }
    idl::existing(crate::terminated(&mut p))
}

fn parse_in(this: u64, name: u64) -> Result<(CoTaskBlock, usize), u32> {
    let mut given = PathBuf::new();
    if name == 0 || !crate::read_wide(name, &mut given) {
        return Err(hr::E_INVALIDARG);
    }
    let u = given.units();
    let l = match idl::target_of(list(this)).ok_or(hr::E_FAIL)? {
        Target::Desktop if is_absolute(u) => idl::parse(name)?,
        // Also the desktop directory's own files.
        Target::Desktop => {
            let mut dir = PathBuf::new();
            if !idl::desktop_path(&mut dir) {
                return Err(hr::E_FAIL);
            }
            idl::of_path(below(&dir, u)?)?
        }
        Target::Computer => after(idl::of_path(idl::existing(name)?)?, ROOT_SIZE as u64)?,
        Target::Path(mut dir) => {
            below(&dir, u)?;
            while dir.units().last() == Some(&BACKSLASH) {
                dir.len -= 1;
            }
            let mut b = [0u8; LIST_BYTES];
            let n = idl::components(dir, u, &mut b, 0).ok_or(hr::E_FAIL)?;
            idl::alloc_list(&b[..n]).ok_or(hr::E_OUTOFMEMORY)?
        }
    };
    Ok((l, u.len()))
}

/// `HRESULT ParseDisplayName(HWND, IBindCtx *, LPWSTR, ULONG *pchEaten,
/// PIDLIST_RELATIVE *, ULONG *pdwAttributes)`: a name that is there, whole;
/// the attributes asked for that the item has.
extern "system" fn f_parse(this: Ptr, _w: SPtr, _bc: Ptr, name: Ptr, eaten: Ptr, out: Ptr, attributes: Ptr) -> u32 {
    let (this, eaten, out, attributes) = (wide(this), wide(eaten), wide(out), wide(attributes));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    let r = parse_in(this, wide(name)).and_then(|(l, n)| {
        if attributes != 0 {
            let a = GuestPtr::<u32>::new(attributes);
            a.write(a.read() & idl::attributes_of(absolute(this, l.addr())?.addr()));
        }
        if eaten != 0 {
            write_u32(eaten, n as u32);
        }
        Ok(l.into_raw())
    });
    give(out, r)
}

extern "system" fn f_enum(this: Ptr, _w: SPtr, flags: u32, out: Ptr) -> u32 {
    let (this, out) = (wide(this), wide(out));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    give(out, absolute(this, 0).and_then(|l| new_enum(l, flags)))
}

/// `HRESULT BindToObject(PCUIDLIST_RELATIVE, IBindCtx *, REFIID, void **)`:
/// the `IShellFolder` of a folder below this one.
extern "system" fn f_bind(this: Ptr, pidl: Ptr, _bc: Ptr, riid: Ptr, out: Ptr) -> u32 {
    let (this, pidl, riid, out) = (wide(this), wide(pidl), wide(riid), wide(out));
    if out == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(out, 0);
    if pidl == 0 {
        return hr::E_INVALIDARG;
    }
    if !idl::guid_is(riid, &IID_IUNKNOWN) && !idl::guid_is(riid, &IID_ISHELLFOLDER) {
        return E_NOINTERFACE;
    }
    let r = absolute(this, pidl).and_then(|l| match idl::target_of(l.addr()) {
        Some(_) if idl::attributes_of(l.addr()) & SFGAO_FOLDER != 0 => new_folder(l),
        Some(_) => Err(hr::E_FAIL),
        None => Err(hr::E_INVALIDARG),
    });
    give(out, r)
}

/// `BindToStorage`: not implemented, which Learn allows.
extern "system" fn f_storage(_this: Ptr, _pidl: Ptr, _bc: Ptr, _riid: Ptr, out: Ptr) -> u32 {
    if out != 0 {
        write_ptr(wide(out), 0);
    }
    hr::E_NOTIMPL
}

/// `HRESULT CompareIDs(LPARAM, PCUIDLIST_RELATIVE, PCUIDLIST_RELATIVE)`: by
/// name, whatever the column; the order is the low word's sign.
extern "system" fn f_compare(this: Ptr, _how: Ptr, a: Ptr, b: Ptr) -> u32 {
    let (this, a, b) = (wide(this), wide(a), wide(b));
    if a == 0 || b == 0 {
        return hr::E_INVALIDARG;
    }
    let r = absolute(this, a).and_then(|a| {
        let b = absolute(this, b)?;
        idl::order(a.addr(), b.addr()).ok_or(hr::E_INVALIDARG)
    });
    r.map_or_else(|h| h, |v| u32::from(v as u16))
}

extern "system" fn f_view(_this: Ptr, _w: SPtr, _riid: Ptr, out: Ptr) -> u32 {
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if out != 0 {
        write_ptr(wide(out), 0);
    }
    refused(&LOGGED, b"CreateViewObject");
    E_NOINTERFACE
}

/// `HRESULT GetAttributesOf(UINT cidl, PCUITEMID_CHILD_ARRAY apidl, SFGAOF
/// *rgfInOut)`: the attributes asked for that all the items have; the
/// folder's own for no item.
extern "system" fn f_attributes(this: Ptr, count: u32, items: Ptr, inout: Ptr) -> u32 {
    let (this, items, inout) = (wide(this), wide(items), wide(inout));
    if inout == 0 || count != 0 && items == 0 {
        return hr::E_INVALIDARG;
    }
    let to = GuestPtr::<u32>::new(inout);
    let mut all = to.read();
    if count == 0 {
        all &= idl::attributes_of(list(this));
    }
    for i in 0..count as usize {
        match absolute(this, wide(GuestPtr::<Ptr>::new(items).add(i).read())) {
            Ok(l) => all &= idl::attributes_of(l.addr()),
            Err(h) => return h,
        }
    }
    to.write(all);
    hr::S_OK
}

extern "system" fn f_ui(_this: Ptr, _w: SPtr, _n: u32, _items: Ptr, _riid: Ptr, _r: Ptr, out: Ptr) -> u32 {
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if out != 0 {
        write_ptr(wide(out), 0);
    }
    refused(&LOGGED, b"GetUIObjectOf");
    E_NOINTERFACE
}

/// `HRESULT GetDisplayNameOf(PCUITEMID_CHILD, SHGDNF, STRRET *)`: always a
/// string of its own (`STRRET_WSTR`), which the caller frees.
extern "system" fn f_name(this: Ptr, pidl: Ptr, flags: u32, out: Ptr) -> u32 {
    let (this, pidl, out) = (wide(this), wide(pidl), wide(out));
    if pidl == 0 || out == 0 {
        return hr::E_INVALIDARG;
    }
    let form = match (flags & SHGDN_FORPARSING != 0, flags & SHGDN_INFOLDER != 0) {
        (true, false) => SIGDN_DESKTOPABSOLUTEPARSING,
        (true, true) => SIGDN_PARENTRELATIVEPARSING,
        // SIGDN_NORMALDISPLAY.
        (false, _) => 0,
    };
    match absolute(this, pidl).and_then(|l| idl::name_of(l.addr(), form)) {
        Ok(s) => {
            let to = GuestPtr::<StrRetWstr>::new(out);
            field!(to, StrRetWstr.kind).write(STRRET_WSTR);
            field!(to, StrRetWstr.ole_str).write(narrow(s.into_raw()));
            hr::S_OK
        }
        Err(h) => h,
    }
}

extern "system" fn f_rename(_this: Ptr, _w: SPtr, _pidl: Ptr, _name: Ptr, _flags: u32, out: Ptr) -> u32 {
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if out != 0 {
        write_ptr(wide(out), 0);
    }
    refused(&LOGGED, b"SetNameOf");
    hr::E_NOTIMPL
}

// ------------------------------------------------------------ IEnumIDList

static ENUM: AtomicU64 = AtomicU64::new(0);

fn new_enum(list: CoTaskBlock, flags: u32) -> Result<u64, u32> {
    let vtbl = idl::vtable_once(&ENUM, || IEnumIdListVtbl {
        unknown: IUnknownVtbl {
            query_interface: narrow(e_query as *const () as u64),
            add_ref: narrow(add_ref as *const () as u64),
            release: narrow(release as *const () as u64),
        },
        next: narrow(e_next as *const () as u64),
        skip: narrow(e_skip as *const () as u64),
        reset: narrow(e_reset as *const () as u64),
        clone: narrow(e_clone as *const () as u64),
    });
    new_object(vtbl, list, flags)
}

fn close_search(this: u64) {
    let find = field!(object(this), Object.find);
    let h = find.read();
    if h != 0 && h != INVALID_HANDLE_VALUE {
        k::FindClose(h);
    }
    find.write(0);
}

/// The next entry of `dir` that the flags ask for.
fn next_found(this: u64, dir: &PathBuf, data: &mut Win32FindDataW) -> bool {
    let (find, flags) = (field!(object(this), Object.find), field!(object(this), Object.flags).read() as u32);
    loop {
        let h = find.read();
        let more = match h {
            INVALID_HANDLE_VALUE => return false,
            0 => {
                let mut p = dir.clone();
                if p.units().last() != Some(&BACKSLASH) {
                    p.push(BACKSLASH);
                }
                p.push(u16::from(b'*'));
                let h = k::FindFirstFileW(crate::terminated(&mut p), addr_of(data));
                find.write(h);
                h != INVALID_HANDLE_VALUE
            }
            h => k::FindNextFileW(h, addr_of(data)) != 0,
        };
        if !more {
            close_search(this);
            find.write(INVALID_HANDLE_VALUE);
            return false;
        }
        let dots = data.file_name[0] == u16::from(b'.')
            && (data.file_name[1] == 0 || data.file_name[1] == u16::from(b'.') && data.file_name[2] == 0);
        let kind =
            if data.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0 { SHCONTF_FOLDERS } else { SHCONTF_NONFOLDERS };
        let hidden = data.file_attributes & FILE_ATTRIBUTE_HIDDEN != 0 && flags & SHCONTF_INCLUDEHIDDEN == 0;
        if !dots && flags & kind != 0 && !hidden {
            return true;
        }
    }
}

/// The next item's list, relative to the folder; `None` at the end. The
/// desktop has This PC and then its directory's entries, This PC the drives.
fn next_item(this: u64) -> Result<Option<CoTaskBlock>, u32> {
    let (at, flags) = (field!(object(this), Object.at), field!(object(this), Object.flags).read() as u32);
    let mut data = Win32FindDataW::default();
    match idl::target_of(list(this)).ok_or(hr::E_FAIL)? {
        Target::Desktop => {
            if at.read() == 0 {
                at.write(1);
                if flags & SHCONTF_FOLDERS != 0 {
                    return idl::list_of(&Target::Computer).map(Some);
                }
            }
            let mut dir = PathBuf::new();
            if !idl::desktop_path(&mut dir) || !next_found(this, &dir, &mut data) {
                return Ok(None);
            }
            dir.push(BACKSLASH);
            data.file_name.iter().take_while(|&&c| c != 0).all(|&c| dir.push(c));
            idl::of_path(dir).map(Some)
        }
        Target::Computer => {
            while flags & SHCONTF_FOLDERS != 0 && at.read() < 26 {
                let i = at.read() as u16;
                at.write(u64::from(i) + 1);
                let mut root = PathBuf::new();
                for c in [u16::from(b'A') + i, u16::from(b':'), BACKSLASH] {
                    root.push(c);
                }
                if !matches!(k::GetDriveTypeW(crate::terminated(&mut root)), DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR) {
                    return after(idl::of_path(root)?, ROOT_SIZE as u64).map(Some);
                }
            }
            Ok(None)
        }
        Target::Path(dir) => {
            if !next_found(this, &dir, &mut data) {
                return Ok(None);
            }
            idl::found_item(&data).map(Some)
        }
    }
}

extern "system" fn e_query(this: Ptr, riid: Ptr, out: Ptr) -> u32 {
    query(this, riid, out, &IID_IENUMIDLIST)
}

/// `HRESULT Next(ULONG celt, PITEMID_CHILD *rgelt, ULONG *pceltFetched)`:
/// `S_FALSE` for fewer than asked; the count may be NULL for one (Learn).
extern "system" fn e_next(this: Ptr, count: u32, out: Ptr, fetched: Ptr) -> u32 {
    let (this, out, fetched) = (wide(this), wide(out), wide(fetched));
    if out == 0 || fetched == 0 && count != 1 {
        return hr::E_INVALIDARG;
    }
    let to = GuestPtr::<Ptr>::new(out);
    let mut n = 0;
    let mut r = hr::S_OK;
    while n < count {
        match next_item(this) {
            Ok(Some(l)) => {
                // The caller's, for `CoTaskMemFree`.
                to.add(n as usize).write(narrow(l.into_raw()));
                n += 1;
            }
            Ok(None) => {
                r = hr::S_FALSE;
                break;
            }
            Err(h) => {
                r = if n == 0 { h } else { hr::S_FALSE };
                break;
            }
        }
    }
    if n == 0 && count != 0 {
        to.write(0);
    }
    if fetched != 0 {
        write_u32(fetched, n);
    }
    r
}

extern "system" fn e_skip(this: Ptr, count: u32) -> u32 {
    let this = wide(this);
    for _ in 0..count {
        match next_item(this) {
            Ok(Some(_)) => {}
            Ok(None) => return hr::S_FALSE,
            Err(h) => return h,
        }
    }
    hr::S_OK
}

extern "system" fn e_reset(this: Ptr) -> u32 {
    let this = wide(this);
    close_search(this);
    field!(object(this), Object.at).write(0);
    hr::S_OK
}

/// `Clone`: the search's place cannot be copied, which Learn allows
/// (`E_NOTIMPL`).
extern "system" fn e_clone(_this: Ptr, out: Ptr) -> u32 {
    if out != 0 {
        write_ptr(wide(out), 0);
    }
    hr::E_NOTIMPL
}
