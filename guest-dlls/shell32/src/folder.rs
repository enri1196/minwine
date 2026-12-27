//! `SHGetDesktopFolder` and the shell folder object (D1204): `IShellFolder`
//! over the ID lists of [`idl`](crate::idl) (D348), for the desktop, This PC
//! and the folders of the file system, with its enumerator, `IEnumIDList`.
//!
//! An object holds the absolute list of its folder; the lists it takes and
//! gives are relative to that one. A list below the desktop starts at This
//! PC, as `SHParseDisplayName`'s do, also for the files of the desktop
//! directory. What needs an object minwine does not have (a view, a context
//! menu, an icon handler) is refused and logged once.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use nt_types::abi::{Guid, IEnumIdListVtbl, IShellFolderVtbl, IUnknownVtbl, StrRetWstr, Win32FindDataW};
use nt_types::{Ptr, SPtr};
use shell::hr;
use shell::known::PathBuf;

use crate::com::{
    E_NOINTERFACE, IEnumIDList, IID_IUNKNOWN, IShellFolder, IUnknown, Vtable, asks_for, f, give, ole_guid,
};
use crate::fileinfo::FILE_ATTRIBUTE_HIDDEN;
use crate::handle::{Handle, Hwnd, INVALID_HANDLE_VALUE, Search};
use crate::idl::{
    self, FILE_ATTRIBUTE_DIRECTORY, IdList, Pidl, SFGAO_FOLDER, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_PARENTRELATIVEPARSING, Target,
};
use crate::imports::{self as k, CoTaskBlock};
use crate::ptr::{GuestPtr, GuestSlice};

const IID_ISHELLFOLDER: Guid = ole_guid(0x0002_14E6);
const IID_IENUMIDLIST: Guid = ole_guid(0x0002_14F2);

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
    #[layout(size = 48, x86 = 48, no_padding)]
    /// A folder or an enumerator, in COM task memory: its vtable (the COM
    /// head, at 0), its folder's absolute list, which it owns, and its
    /// references, which change only atomically. The rest is the
    /// enumerator's: the search (NULL before it, `INVALID_HANDLE_VALUE` after
    /// it), its `SHCONTF_*` flags and the steps taken.
    #[repr(C)]
    struct Object {
        vtbl: GuestPtr<IUnknownVtbl> = 0 | 0,
        list: Pidl = 8 | 4,
        find: Handle = 16 | 8,
        refs: u32 = 24 | 12,
        flags: u32 = 28 | 16,
        at: u32 = 32 | 20,
        /// Keeps the block's size, from when each word took 8 bytes.
        _pad: [u8; nt_types::pick(12, 24)] = 36 | 24,
    }
}

/// What a [`Folder`] and an [`Enumerator`] share.
impl Object {
    /// A new object with one reference, the caller's.
    fn create<V>(vtbl: Option<GuestPtr<V>>, list: IdList, flags: u32) -> Result<GuestPtr<Object>, u32> {
        let vtbl = vtbl.ok_or(hr::E_OUTOFMEMORY)?;
        let block = CoTaskBlock::new(size_of::<Object>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
        let o = GuestPtr::<Object>::new(block.into_raw());
        field!(o, Object.vtbl).write(vtbl.cast());
        field!(o, Object.list).write(list.into_raw());
        field!(o, Object.find).write(Handle::NULL);
        field!(o, Object.refs).write(1);
        field!(o, Object.flags).write(flags);
        field!(o, Object.at).write(0);
        Ok(o)
    }

    /// `QueryInterface` of an object whose one interface is `own`.
    fn query(o: GuestPtr<Object>, riid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>, own: &Guid) -> u32 {
        if out.is_null() {
            return hr::E_INVALIDARG;
        }
        if asks_for(riid, &IID_IUNKNOWN) || asks_for(riid, own) {
            Object::add_ref(o);
            out.write(o.cast());
            return hr::S_OK;
        }
        out.write(GuestPtr::null());
        E_NOINTERFACE
    }

    extern "system" fn add_ref(o: GuestPtr<Object>) -> u32 {
        field!(o, Object.refs).fetch_add(1).wrapping_add(1)
    }

    extern "system" fn release(o: GuestPtr<Object>) -> u32 {
        let left = field!(o, Object.refs).fetch_sub(1).wrapping_sub(1);
        if left == 0 {
            Object::close_search(o);
            drop(IdList::from_raw(field!(o, Object.list).read()));
            drop(CoTaskBlock::from_raw(o.addr()));
        }
        left
    }

    fn close_search(o: GuestPtr<Object>) {
        let find = field!(o, Object.find);
        let h = find.read();
        if !h.is_null() && h != INVALID_HANDLE_VALUE {
            drop(Search::from_raw(h));
        }
        find.write(Handle::NULL);
    }
}

/// The method `what` needs an object minwine does not have; logged once.
fn refused(logged: &AtomicU32, what: &[u8]) {
    if logged.swap(1, Ordering::Relaxed) == 0 {
        guest_common::log::log(&[b"shell32: IShellFolder::", what, b" is not implemented; the call fails (D1204)"]);
    }
}

// ------------------------------------------------------------ IShellFolder

/// A folder: what `this` is in `IShellFolder`'s methods. It holds no
/// reference.
#[derive(Clone, Copy)]
#[repr(transparent)]
struct Folder(GuestPtr<Object>);

static FOLDER: Vtable<IShellFolderVtbl> = Vtable::new();

/// `HRESULT SHGetDesktopFolder(IShellFolder **ppshf)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn SHGetDesktopFolder(out: GuestPtr<GuestPtr<IShellFolder>>) -> u32 {
    if out.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    give(out, IdList::of(&Target::Desktop).and_then(Folder::new).map(Folder::interface))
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

/// Its methods (`shobjidl_core.h`).
impl Folder {
    fn vtable() -> IShellFolderVtbl {
        IShellFolderVtbl {
            unknown: IUnknownVtbl {
                query_interface: f!(Self::query_interface),
                add_ref: f!(Object::add_ref),
                release: f!(Object::release),
            },
            parse_display_name: f!(Self::parse_display_name),
            enum_objects: f!(Self::enum_objects),
            bind_to_object: f!(Self::bind_to_object),
            bind_to_storage: f!(Self::bind_to_storage),
            compare_ids: f!(Self::compare_ids),
            create_view_object: f!(Self::create_view_object),
            get_attributes_of: f!(Self::get_attributes_of),
            get_ui_object_of: f!(Self::get_ui_object_of),
            get_display_name_of: f!(Self::get_display_name_of),
            set_name_of: f!(Self::set_name_of),
        }
    }

    /// The folder that `list` names, with one reference, the caller's.
    fn new(list: IdList) -> Result<Folder, u32> {
        Object::create(FOLDER.get(Self::vtable), list, 0).map(Folder)
    }

    /// The program's pointer to it.
    fn interface(self) -> GuestPtr<IShellFolder> {
        self.0.cast()
    }

    fn list(self) -> Pidl {
        field!(self.0, Object.list).read()
    }

    /// The absolute list of `rel` in the folder; NULL is the folder itself.
    fn absolute(self, rel: Pidl) -> Result<IdList, u32> {
        IdList::joined(self.list(), rel)
    }

    /// The list of `name` in the folder, and the name's units.
    fn parse(self, name: GuestPtr<u16>) -> Result<(IdList, usize), u32> {
        let mut given = PathBuf::new();
        if name.is_null() || !crate::read_wide(name, &mut given) {
            return Err(hr::E_INVALIDARG);
        }
        let u = given.units();
        let l = match self.list().target().ok_or(hr::E_FAIL)? {
            Target::Desktop if is_absolute(u) => IdList::parse(name)?,
            // Also the desktop directory's own files.
            Target::Desktop => {
                let mut dir = PathBuf::new();
                if !idl::desktop_path(&mut dir) {
                    return Err(hr::E_FAIL);
                }
                IdList::of_path(below(&dir, u)?)?
            }
            Target::Computer => IdList::of_path(idl::existing(name)?)?.below_computer()?,
            Target::Path(mut dir) => {
                below(&dir, u)?;
                while dir.units().last() == Some(&BACKSLASH) {
                    dir.len -= 1;
                }
                IdList::below(dir, u)?
            }
        };
        Ok((l, u.len()))
    }

    extern "system" fn query_interface(self, riid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
        Object::query(self.0, riid, out, &IID_ISHELLFOLDER)
    }

    /// `HRESULT ParseDisplayName(HWND, IBindCtx *, LPWSTR, ULONG *pchEaten,
    /// PIDLIST_RELATIVE *, ULONG *pdwAttributes)`: a name that is there, whole;
    /// the attributes asked for that the item has.
    extern "system" fn parse_display_name(
        self,
        _w: Hwnd,
        _bc: Ptr,
        name: GuestPtr<u16>,
        eaten: GuestPtr<u32>,
        out: GuestPtr<Pidl>,
        attributes: GuestPtr<u32>,
    ) -> u32 {
        if out.is_null() {
            return hr::E_INVALIDARG;
        }
        out.write(Pidl::NULL);
        let r = self.parse(name).and_then(|(l, n)| {
            if !attributes.is_null() {
                attributes.write(attributes.read() & self.absolute(l.pidl())?.pidl().attributes());
            }
            if !eaten.is_null() {
                eaten.write(n as u32);
            }
            Ok(l.into_raw())
        });
        give(out, r)
    }

    extern "system" fn enum_objects(self, _w: Hwnd, flags: u32, out: GuestPtr<GuestPtr<IEnumIDList>>) -> u32 {
        if out.is_null() {
            return hr::E_INVALIDARG;
        }
        out.write(GuestPtr::null());
        let made = self.absolute(Pidl::NULL).and_then(|l| Enumerator::new(l, flags));
        give(out, made.map(Enumerator::interface))
    }

    /// `HRESULT BindToObject(PCUIDLIST_RELATIVE, IBindCtx *, REFIID, void **)`:
    /// the `IShellFolder` of a folder below this one.
    extern "system" fn bind_to_object(
        self,
        pidl: Pidl,
        _bc: Ptr,
        riid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        if out.is_null() {
            return hr::E_INVALIDARG;
        }
        out.write(GuestPtr::null());
        if pidl.is_null() {
            return hr::E_INVALIDARG;
        }
        if !asks_for(riid, &IID_IUNKNOWN) && !asks_for(riid, &IID_ISHELLFOLDER) {
            return E_NOINTERFACE;
        }
        let r = self.absolute(pidl).and_then(|l| match l.pidl().target() {
            Some(_) if l.pidl().attributes() & SFGAO_FOLDER != 0 => Folder::new(l),
            Some(_) => Err(hr::E_FAIL),
            None => Err(hr::E_INVALIDARG),
        });
        give(out, r.map(|folder| folder.interface().cast()))
    }

    /// `BindToStorage`: not implemented, which Learn allows.
    extern "system" fn bind_to_storage(
        self,
        _pidl: Pidl,
        _bc: Ptr,
        _riid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        if !out.is_null() {
            out.write(GuestPtr::null());
        }
        hr::E_NOTIMPL
    }

    /// `HRESULT CompareIDs(LPARAM, PCUIDLIST_RELATIVE, PCUIDLIST_RELATIVE)`: by
    /// name, whatever the column; the order is the low word's sign.
    extern "system" fn compare_ids(self, _how: SPtr, a: Pidl, b: Pidl) -> u32 {
        if a.is_null() || b.is_null() {
            return hr::E_INVALIDARG;
        }
        let r = self.absolute(a).and_then(|a| {
            let b = self.absolute(b)?;
            a.pidl().order(b.pidl()).ok_or(hr::E_INVALIDARG)
        });
        r.map_or_else(|h| h, |v| u32::from(v as u16))
    }

    extern "system" fn create_view_object(
        self,
        _w: Hwnd,
        _riid: GuestPtr<Guid>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        static LOGGED: AtomicU32 = AtomicU32::new(0);
        if !out.is_null() {
            out.write(GuestPtr::null());
        }
        refused(&LOGGED, b"CreateViewObject");
        E_NOINTERFACE
    }

    /// `HRESULT GetAttributesOf(UINT cidl, PCUITEMID_CHILD_ARRAY apidl, SFGAOF
    /// *rgfInOut)`: the attributes asked for that all the items have; the
    /// folder's own for no item.
    extern "system" fn get_attributes_of(self, count: u32, items: GuestPtr<Pidl>, inout: GuestPtr<u32>) -> u32 {
        if inout.is_null() || count != 0 && items.is_null() {
            return hr::E_INVALIDARG;
        }
        let mut all = inout.read();
        if count == 0 {
            all &= self.list().attributes();
        }
        for item in GuestSlice::new(items, count as usize).iter() {
            match self.absolute(item) {
                Ok(l) => all &= l.pidl().attributes(),
                Err(h) => return h,
            }
        }
        inout.write(all);
        hr::S_OK
    }

    extern "system" fn get_ui_object_of(
        self,
        _w: Hwnd,
        _count: u32,
        _items: GuestPtr<Pidl>,
        _riid: GuestPtr<Guid>,
        _reserved: GuestPtr<u32>,
        out: GuestPtr<GuestPtr<IUnknown>>,
    ) -> u32 {
        static LOGGED: AtomicU32 = AtomicU32::new(0);
        if !out.is_null() {
            out.write(GuestPtr::null());
        }
        refused(&LOGGED, b"GetUIObjectOf");
        E_NOINTERFACE
    }

    /// `HRESULT GetDisplayNameOf(PCUITEMID_CHILD, SHGDNF, STRRET *)`: always a
    /// string of its own (`STRRET_WSTR`), which the caller frees.
    extern "system" fn get_display_name_of(self, pidl: Pidl, flags: u32, out: GuestPtr<StrRetWstr>) -> u32 {
        if pidl.is_null() || out.is_null() {
            return hr::E_INVALIDARG;
        }
        let form = match (flags & SHGDN_FORPARSING != 0, flags & SHGDN_INFOLDER != 0) {
            (true, false) => SIGDN_DESKTOPABSOLUTEPARSING,
            (true, true) => SIGDN_PARENTRELATIVEPARSING,
            // SIGDN_NORMALDISPLAY.
            (false, _) => 0,
        };
        match self.absolute(pidl).and_then(|l| l.pidl().name(form)) {
            Ok(s) => {
                field!(out, StrRetWstr.kind).write(STRRET_WSTR);
                field!(out, StrRetWstr.ole_str).write(s.arg());
                hr::S_OK
            }
            Err(h) => h,
        }
    }

    extern "system" fn set_name_of(
        self,
        _w: Hwnd,
        _pidl: Pidl,
        _name: GuestPtr<u16>,
        _flags: u32,
        out: GuestPtr<Pidl>,
    ) -> u32 {
        static LOGGED: AtomicU32 = AtomicU32::new(0);
        if !out.is_null() {
            out.write(Pidl::NULL);
        }
        refused(&LOGGED, b"SetNameOf");
        hr::E_NOTIMPL
    }
}

// ------------------------------------------------------------ IEnumIDList

/// A folder's enumerator: what `this` is in `IEnumIDList`'s methods. It holds
/// no reference.
#[derive(Clone, Copy)]
#[repr(transparent)]
struct Enumerator(GuestPtr<Object>);

static ENUM: Vtable<IEnumIdListVtbl> = Vtable::new();

/// Its methods (`shobjidl_core.h`).
impl Enumerator {
    fn vtable() -> IEnumIdListVtbl {
        IEnumIdListVtbl {
            unknown: IUnknownVtbl {
                query_interface: f!(Self::query_interface),
                add_ref: f!(Object::add_ref),
                release: f!(Object::release),
            },
            next: f!(Self::next),
            skip: f!(Self::skip),
            reset: f!(Self::reset),
            clone: f!(Self::clone_enum),
        }
    }

    /// The items of the folder `list` names that `flags` ask for, with one
    /// reference, the caller's.
    fn new(list: IdList, flags: u32) -> Result<Enumerator, u32> {
        Object::create(ENUM.get(Self::vtable), list, flags).map(Enumerator)
    }

    /// The program's pointer to it.
    fn interface(self) -> GuestPtr<IEnumIDList> {
        self.0.cast()
    }

    fn flags(self) -> u32 {
        field!(self.0, Object.flags).read()
    }

    /// The next entry of `dir` that the flags ask for.
    fn next_found(self, dir: &PathBuf, data: &mut Win32FindDataW) -> bool {
        let (find, flags) = (field!(self.0, Object.find), self.flags());
        loop {
            let found = match find.read() {
                INVALID_HANDLE_VALUE => return false,
                Handle::NULL => {
                    let mut p = dir.clone();
                    if p.units().last() != Some(&BACKSLASH) {
                        p.push(BACKSLASH);
                    }
                    p.push(u16::from(b'*'));
                    Search::first(crate::terminated(&mut p), data)
                }
                h => {
                    let search = Search::from_raw(h);
                    // Without a next entry the search ends here.
                    search.next(data).then_some(search)
                }
            };
            let Some(search) = found else {
                find.write(INVALID_HANDLE_VALUE);
                return false;
            };
            find.write(search.into_raw());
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
    fn next_item(self) -> Result<Option<IdList>, u32> {
        let (at, flags) = (field!(self.0, Object.at), self.flags());
        let mut data = Win32FindDataW::default();
        match field!(self.0, Object.list).read().target().ok_or(hr::E_FAIL)? {
            Target::Desktop => {
                if at.read() == 0 {
                    at.write(1);
                    if flags & SHCONTF_FOLDERS != 0 {
                        return IdList::of(&Target::Computer).map(Some);
                    }
                }
                let mut dir = PathBuf::new();
                if !idl::desktop_path(&mut dir) || !self.next_found(&dir, &mut data) {
                    return Ok(None);
                }
                dir.push(BACKSLASH);
                data.file_name.iter().take_while(|&&c| c != 0).all(|&c| dir.push(c));
                IdList::of_path(dir).map(Some)
            }
            Target::Computer => {
                while flags & SHCONTF_FOLDERS != 0 && at.read() < 26 {
                    let i = at.read() as u16;
                    at.write(u32::from(i) + 1);
                    let mut root = PathBuf::new();
                    for c in [u16::from(b'A') + i, u16::from(b':'), BACKSLASH] {
                        root.push(c);
                    }
                    if !matches!(k::GetDriveTypeW(crate::terminated(&mut root)), DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR) {
                        return IdList::of_path(root)?.below_computer().map(Some);
                    }
                }
                Ok(None)
            }
            Target::Path(dir) => {
                if !self.next_found(&dir, &mut data) {
                    return Ok(None);
                }
                IdList::found(&data).map(Some)
            }
        }
    }

    extern "system" fn query_interface(self, riid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
        Object::query(self.0, riid, out, &IID_IENUMIDLIST)
    }

    /// `HRESULT Next(ULONG celt, PITEMID_CHILD *rgelt, ULONG *pceltFetched)`:
    /// `S_FALSE` for fewer than asked; the count may be NULL for one (Learn).
    extern "system" fn next(self, count: u32, out: GuestPtr<Pidl>, fetched: GuestPtr<u32>) -> u32 {
        if out.is_null() || fetched.is_null() && count != 1 {
            return hr::E_INVALIDARG;
        }
        let mut n = 0;
        let mut r = hr::S_OK;
        while n < count {
            match self.next_item() {
                Ok(Some(l)) => {
                    out.add(n as usize).write(l.into_raw());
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
            out.write(Pidl::NULL);
        }
        if !fetched.is_null() {
            fetched.write(n);
        }
        r
    }

    extern "system" fn skip(self, count: u32) -> u32 {
        for _ in 0..count {
            match self.next_item() {
                Ok(Some(_)) => {}
                Ok(None) => return hr::S_FALSE,
                Err(h) => return h,
            }
        }
        hr::S_OK
    }

    extern "system" fn reset(self) -> u32 {
        Object::close_search(self.0);
        field!(self.0, Object.at).write(0);
        hr::S_OK
    }

    /// `Clone`: the search's place cannot be copied, which Learn allows
    /// (`E_NOTIMPL`).
    extern "system" fn clone_enum(self, out: GuestPtr<GuestPtr<IEnumIDList>>) -> u32 {
        if !out.is_null() {
            out.write(GuestPtr::null());
        }
        hr::E_NOTIMPL
    }
}
