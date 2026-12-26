//! `CLSID_ShellLink` (D1139): the object behind shortcuts, with
//! `IShellLinkW`, `IShellLinkA`, `IPersistFile` and `IPropertyStore` (what
//! the taskbar identifies a program by, such as its
//! `System.AppUserModel.ID`, is a property of its shortcut), over `shell::lnk`'s
//! reader and writer, and shell32's `DllGetClassObject`.
//!
//! The object lives in COM task memory: its interfaces are its first
//! words, then what the link holds, each string a COM task block of its own,
//! and the reference count. A program holds a pointer to one of the four
//! interfaces (`GuestPtr<IShellLinkA>`), which [`ShellLink::of`] turns into
//! the object (D1343). The class is apartment-threaded, so nothing but the
//! count is atomic. A link has no `IShellLinkDataList` here
//! (`E_NOINTERFACE`), and a saved file has no ID list (D748); what a loaded
//! file's ID list alone names is not read.

use core::iter;
use core::mem::{offset_of, size_of};

use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::Ptr;
use nt_types::abi::{
    Guid, IClassFactoryVtbl, IPersistFileVtbl, IPropertyStoreVtbl, IShellLinkVtbl, IUnknownVtbl, Plain, PropVariant,
    PropertyKey, Win32FileAttributeData, Win32FindDataW,
};
use shell::hr;
use shell::known::{self, PathBuf};
use shell::lnk::{self, Link, Property, Str, Target, Text, Value, Volume, vt};
use shell::text::QUOTE;

use crate::com::{
    E_NOINTERFACE, IClassFactory, IID_IUNKNOWN, IPersistFile, IPropertyStore, IShellLinkA, IShellLinkW, IUnknown,
    Vtable, f, give, ole_guid,
};
use crate::execute::Widened;
use crate::handle::{Handle, Hwnd, Owned};
use crate::idl::{IdList, Pidl};
use crate::imports::{self as k, CoTaskBlock, LocalBlock, VirtualRegion};
use crate::ptr::{self, GuestPtr, GuestSlice, start_of, start_of_mut};
use crate::recent::to_ansi;
use crate::{Z, read_wide, task_string, terminated};

const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;

const IID_ICLASSFACTORY: Guid = ole_guid(1);
const IID_IPERSIST: Guid = ole_guid(0x10C);
const IID_IPERSISTFILE: Guid = ole_guid(0x10B);
const IID_IPROPERTYSTORE: Guid =
    known::guid(0x886D_8EEB, 0x8CF2, 0x4446, [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99]);
const IID_ISHELLLINKA: Guid = ole_guid(0x2_14EE);
const IID_ISHELLLINKW: Guid = ole_guid(0x2_14F9);

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
/// Room for a volume label (`MAX_PATH + 1`, Learn's `GetVolumeInformationW`).
const LABEL_UNITS: usize = 261;
/// The largest link file read.
const MAX_FILE: u32 = 1 << 20;
/// `SLGP_RAWPATH`: GetPath's path with its environment variables.
const SLGP_RAWPATH: u32 = 4;
/// The properties a link holds at most.
const PROPERTIES: usize = 16;
const VT_EMPTY: u16 = 0;
const VT_I4: u16 = 3;
const VT_BSTR: u16 = 8;
/// A `WIN32_FIND_DATAA`: the W form with its two names in bytes.
pub(crate) type FindDataA = [u8; 320];

/// `HRESULT_FROM_WIN32(GetLastError())`.
fn last_hr() -> u32 {
    match k::GetLastError() {
        0 => hr::E_FAIL,
        e => of_win32(e),
    }
}

fn of_win32(e: u32) -> u32 {
    0x8007_0000 | (e & 0xFFFF)
}

// ------------------------------------------------------------ the object

/// The strings of a link, as indices of [`LinkBlock::strings`].
mod s {
    /// The target's full path.
    pub const PATH: usize = 0;
    /// The path as given, when it has environment variables in it.
    pub const RAW: usize = 1;
    pub const NAME: usize = 2;
    pub const RELATIVE: usize = 3;
    pub const DIR: usize = 4;
    pub const ARGS: usize = 5;
    pub const ICON: usize = 6;
    /// The link file loaded or saved last.
    pub const FILE: usize = 7;
    pub const COUNT: usize = 8;
}

nt_types::abi_struct! {
    #[layout(size = 248, x86 = 248, no_padding)]
    /// The object: four interfaces (the vtables), the strings and the
    /// properties (COM task blocks of its own, or NULL; the properties' are the
    /// first ones), the references and the numbers.
    #[repr(C)]
    struct LinkBlock {
        link_w: GuestPtr<IShellLinkVtbl> = 0 | 0,
        link_a: GuestPtr<IShellLinkVtbl> = 8 | 4,
        persist: GuestPtr<IPersistFileVtbl> = 16 | 8,
        store: GuestPtr<IPropertyStoreVtbl> = 24 | 12,
        strings: [GuestPtr<u16>; s::COUNT] = 32 | 16,
        properties: [GuestPtr<Entry>; PROPERTIES] = 96 | 48,
        refs: u32 = 224 | 112,
        icon_index: i32 = 228 | 116,
        show: u32 = 232 | 120,
        hot_key: u32 = 236 | 124,
        dirty: u32 = 240 | 128,
        /// Keeps the block's size, from when a pointer took 8 bytes.
        _pad: [u8; nt_types::pick(4, 116)] = 244 | 132,
    }
}

nt_types::abi_struct! {
    #[layout(size = 48, x86 = 40, no_padding)]
    /// A property: its key and its value, whose string or GUID is a COM
    /// task block (PropVariantClear frees it).
    #[repr(C)]
    struct Entry {
        key: PropertyKey = 0 | 0,
        reserved: u32 = 20 | 20,
        value: PropVariant = 24 | 24,
    }
}

/// A property of its own block; both are freed when dropped.
struct OwnedEntry(CoTaskBlock);

impl OwnedEntry {
    /// `key` with a copy of `value`.
    fn new(key: PropertyKey, value: &mut PropVariant) -> Result<OwnedEntry, u32> {
        let block = CoTaskBlock::new_zeroed(size_of::<Entry>() as u64).ok_or(hr::E_OUTOFMEMORY)?;
        let e = GuestPtr::<Entry>::new(block.addr());
        field!(e, Entry.key).write(key);
        match k::PropVariantCopy(field!(e, Entry.value), GuestPtr::of(value)) {
            hr::S_OK => Ok(OwnedEntry(block)),
            h => Err(h),
        }
    }

    /// Take back what [`into_raw`](Self::into_raw) gave; `None` for NULL.
    fn from_raw(e: GuestPtr<Entry>) -> Option<OwnedEntry> {
        CoTaskBlock::from_raw(e.addr()).map(OwnedEntry)
    }

    fn into_raw(self) -> GuestPtr<Entry> {
        let e = GuestPtr::new(self.0.addr());
        core::mem::forget(self);
        e
    }
}

impl Drop for OwnedEntry {
    fn drop(&mut self) {
        k::PropVariantClear(field!(GuestPtr::<Entry>::new(self.0.addr()), Entry.value));
    }
}

/// A link: what each interface's `this` is part of. It holds no reference;
/// [`LinkRef`] does.
#[derive(Clone, Copy)]
struct ShellLink(GuestPtr<LinkBlock>);

/// An interface of a [`ShellLink`]: where it stands in the object.
trait Interface {
    const AT: usize;
}

impl Interface for IShellLinkW {
    const AT: usize = offset_of!(LinkBlock, link_w);
}
impl Interface for IShellLinkA {
    const AT: usize = offset_of!(LinkBlock, link_a);
}
impl Interface for IPersistFile {
    const AT: usize = offset_of!(LinkBlock, persist);
}
impl Interface for IPropertyStore {
    const AT: usize = offset_of!(LinkBlock, store);
}

/// The object itself: its interfaces, its references and its fields.
impl ShellLink {
    /// The object that `this` is an interface of.
    fn of<I: Interface>(this: GuestPtr<I>) -> ShellLink {
        ShellLink(GuestPtr::new(this.addr() - I::AT as u64))
    }

    /// The program's pointer to its interface `I`.
    fn interface<I: Interface>(self) -> GuestPtr<I> {
        GuestPtr::new(self.0.addr() + I::AT as u64)
    }

    /// Interface `iid`, with a reference, into `out`; or NULL and the error.
    fn query(self, iid: GuestPtr<Guid>, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
        if out.is_null() || iid.is_null() {
            return hr::E_POINTER;
        }
        let interface: GuestPtr<IUnknown> = match iid.read() {
            IID_IUNKNOWN | IID_ISHELLLINKW => self.interface::<IShellLinkW>().cast(),
            IID_ISHELLLINKA => self.interface::<IShellLinkA>().cast(),
            IID_IPERSIST | IID_IPERSISTFILE => self.interface::<IPersistFile>().cast(),
            IID_IPROPERTYSTORE => self.interface::<IPropertyStore>().cast(),
            _ => {
                out.write(GuestPtr::null());
                return E_NOINTERFACE;
            }
        };
        self.add_ref();
        out.write(interface);
        hr::S_OK
    }

    fn add_ref(self) -> u32 {
        field!(self.0, LinkBlock.refs).fetch_add(1).wrapping_add(1)
    }

    fn release(self) -> u32 {
        let left = field!(self.0, LinkBlock.refs).fetch_sub(1).wrapping_sub(1);
        if left == 0 {
            self.clear_properties();
            for i in 0..s::COUNT {
                drop(CoTaskBlock::from_raw(self.string(i).addr()));
            }
            drop(CoTaskBlock::from_raw(self.0.addr()));
        }
        left
    }

    fn slot(self, i: usize) -> GuestPtr<GuestPtr<u16>> {
        field!(self.0, LinkBlock.strings).cast::<GuestPtr<u16>>().add(i)
    }

    /// String `i` (one of [`s`]), NULL without one.
    fn string(self, i: usize) -> GuestPtr<u16> {
        self.slot(i).read()
    }

    /// The units of string `i`, until the string is [`set`](Self::set) again.
    fn units<'a>(self, i: usize) -> &'a [u16] {
        units_at(self.string(i))
    }

    /// Make string `i` the units `u`, none for no units; false without memory.
    fn set(self, i: usize, u: impl Iterator<Item = u16> + Clone) -> bool {
        let new = if u.clone().next().is_none() {
            GuestPtr::null()
        } else {
            match task_string(u) {
                Ok(s) => s,
                Err(_) => return false,
            }
        };
        drop(CoTaskBlock::from_raw(self.string(i).addr()));
        self.slot(i).write(new);
        true
    }

    /// [`set`](Self::set) with the caller's NUL-terminated string (NULL
    /// clears), as a property's setter: the link is then dirty.
    fn put(self, i: usize, given: GuestPtr<u16>) -> u32 {
        let n = if given.is_null() { 0 } else { ptr::wcslen(given.addr()) };
        if !self.set(i, GuestSlice::new(given, n).iter()) {
            return hr::E_OUTOFMEMORY;
        }
        self.set_dirty(true);
        hr::S_OK
    }

    fn set_dirty(self, yes: bool) {
        field!(self.0, LinkBlock.dirty).write(u32::from(yes));
    }
}

/// The units of the string at `s`, one of shell32's own; none for NULL.
fn units_at<'a>(s: GuestPtr<u16>) -> &'a [u16] {
    if s.is_null() { &[] } else { ptr::units(s.addr(), ptr::wcslen(s.addr())) }
}

/// Copy `from` to the caller's buffer of `cap` units, cut to fit, with a
/// NUL.
fn copy_out(from: &[u16], out: GuestPtr<u16>, cap: i32) -> u32 {
    if out.is_null() || cap <= 0 {
        return hr::E_INVALIDARG;
    }
    let n = from.len().min(cap as usize - 1);
    GuestSlice::new(out, n).copy_from(&from[..n]);
    out.add(n).write(0);
    hr::S_OK
}

/// [`copy_out`] in the ANSI code page.
fn copy_out_a(from: &[u16], out: GuestPtr<u8>, cap: i32) -> u32 {
    if out.is_null() || cap <= 0 {
        return hr::E_INVALIDARG;
    }
    out.write(0);
    if from.is_empty() {
        return hr::S_OK;
    }
    let room = 3 * from.len() + 1;
    let Some(b) = LocalBlock::new(room as u64) else { return hr::E_OUTOFMEMORY };
    let Some((n, _)) = to_ansi(from, GuestPtr::new(b.addr()), room) else { return hr::E_FAIL };
    let n = n.min(cap as usize - 1);
    ptr::copy(out.addr(), b.addr(), n as u64);
    out.add(n).write(0);
    hr::S_OK
}

// ------------------------------------------------------------ the file

/// Read the file at `path`: its bytes and their number.
fn read_file(path: GuestPtr<u16>) -> Result<(VirtualRegion, usize), u32> {
    let (security, template) = (GuestPtr::null(), Handle::NULL);
    let h = k::CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, security, OPEN_EXISTING, 0, template);
    let file = Owned::file(h).ok_or_else(last_hr)?;
    let mut data = Win32FileAttributeData::default();
    if k::GetFileAttributesExW(path, 0, GuestPtr::of(&mut data)) == 0 {
        return Err(last_hr());
    }
    let size = data.file_size_low;
    if data.file_size_high != 0 || !(lnk::HEADER_SIZE..=MAX_FILE).contains(&size) {
        return Err(hr::E_FAIL);
    }
    let region = VirtualRegion::commit(u64::from(size)).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut done = 0u32;
    if k::ReadFile(file.handle(), GuestPtr::new(region.addr()), size, GuestPtr::of(&mut done), 0) == 0 {
        return Err(last_hr());
    }
    Ok((region, done as usize))
}

/// Append `t`'s characters to `out`.
fn append(t: Text, out: &mut PathBuf) -> bool {
    match t {
        Text::Wide(b) => b.as_chunks().0.iter().all(|&c| out.push(u16::from_le_bytes(c))),
        Text::Ansi([]) => true,
        Text::Ansi(b) => {
            let room = known::PATH_UNITS - 1 - out.len;
            let at = start_of_mut(&mut out.u).add(out.len);
            let n = k::MultiByteToWideChar(0, 0, start_of(b), b.len() as i32, at, room as i32);
            out.len += n.max(0) as usize;
            n > 0
        }
    }
}

/// Its target and its file.
impl ShellLink {
    /// Set the target from the path at `at`: without quotes around it, its
    /// environment variables expanded (the raw form is kept for the file), and
    /// made a full path. A path to nothing is kept too.
    fn set_path(self, at: GuestPtr<u16>) -> u32 {
        let mut given = PathBuf::new();
        if !at.is_null() && !read_wide(at, &mut given) {
            return hr::E_INVALIDARG;
        }
        if let [QUOTE, inner @ .., QUOTE] = given.units() {
            let n = inner.len();
            given.u.copy_within(1..=n, 0);
            given.len = n;
        }
        if given.len == 0 {
            self.set(s::PATH, iter::empty());
            self.set(s::RAW, iter::empty());
            self.set_dirty(true);
            return hr::S_OK;
        }
        let cap = known::PATH_UNITS as u32;
        let mut expanded = PathBuf::new();
        let n = k::ExpandEnvironmentStringsW(terminated(&mut given), start_of_mut(&mut expanded.u), cap) as usize;
        if n == 0 || n > cap as usize {
            return hr::E_INVALIDARG;
        }
        expanded.len = n - 1;
        let varies = expanded.units() != given.units();
        let mut full = PathBuf::new();
        let n =
            k::GetFullPathNameW(terminated(&mut expanded), cap, start_of_mut(&mut full.u), GuestPtr::null()) as usize;
        if n == 0 || n >= cap as usize {
            return last_hr();
        }
        full.len = n;
        let raw = if varies { given.units() } else { &[] };
        if !self.set(s::PATH, full.units().iter().copied()) || !self.set(s::RAW, raw.iter().copied()) {
            return hr::E_OUTOFMEMORY;
        }
        self.set_dirty(true);
        hr::S_OK
    }

    /// Make string `i` the file's `t`.
    fn set_text(self, i: usize, t: Text) -> bool {
        let mut p = PathBuf::new();
        append(t, &mut p) && self.set(i, p.units().iter().copied())
    }

    /// Fill the object from the link file at `path`.
    fn load(self, path: GuestPtr<u16>) -> Result<(), u32> {
        let (mut region, n) = read_file(path)?;
        let r = lnk::read(&region.as_mut_bytes()[..n]).ok_or(hr::E_FAIL)?;
        let mut target = PathBuf::new();
        let whole = append(r.base, &mut target)
            && (!r.network || r.suffix.is_empty() || target.push(shell::text::BACKSLASH))
            && append(r.suffix, &mut target);
        if !whole {
            return Err(hr::E_FAIL);
        }
        let mut raw = PathBuf::new();
        if !append(r.environment, &mut raw) {
            return Err(hr::E_FAIL);
        }
        // The path with variables wins: it follows the prefix's folders.
        let from = if raw.len != 0 { &mut raw } else { &mut target };
        match self.set_path(terminated(from)) {
            hr::S_OK => {}
            e => return Err(e),
        }
        let strings = [
            (s::NAME, r.name),
            (s::RELATIVE, r.relative_path),
            (s::DIR, r.working_dir),
            (s::ARGS, r.arguments),
            (s::ICON, r.icon_location),
        ];
        if !strings.into_iter().all(|(i, t)| self.set_text(i, t)) {
            return Err(hr::E_OUTOFMEMORY);
        }
        self.clear_properties();
        for p in lnk::properties(r.property_store) {
            self.load_property(p)?;
        }
        field!(self.0, LinkBlock.icon_index).write(r.header.icon_index);
        field!(self.0, LinkBlock.show).write(r.header.show_command);
        field!(self.0, LinkBlock.hot_key).write(u32::from(r.header.hot_key));
        self.remember(path)
    }

    /// `path` is the object's file, and the object is as the file has it.
    fn remember(self, path: GuestPtr<u16>) -> Result<(), u32> {
        let mut given = PathBuf::new();
        let mut full = PathBuf::new();
        if !read_wide(path, &mut given) {
            return Err(hr::E_INVALIDARG);
        }
        let cap = known::PATH_UNITS as u32;
        let n = k::GetFullPathNameW(terminated(&mut given), cap, start_of_mut(&mut full.u), GuestPtr::null()) as usize;
        full.len = if n < cap as usize { n } else { 0 };
        if !self.set(s::FILE, full.units().iter().copied()) {
            return Err(hr::E_OUTOFMEMORY);
        }
        self.set_dirty(false);
        Ok(())
    }
}

/// Write `link` to the file at `name`, with the target `path` when it is a
/// drive path below the root ([`lnk::target_path`]) and what the disk says
/// of it, if anything. A file left partly written is deleted (D748 §5).
pub(crate) fn save(path: &[u16], link: Link, name: GuestPtr<u16>) -> Result<(), u32> {
    let mut z = PathBuf::new();
    let local = lnk::target_path(path).is_some_and(|t| t.iter().all(|&c| z.push(c)));
    let mut data = Win32FileAttributeData::default();
    if local && k::GetFileAttributesExW(terminated(&mut z), 0, GuestPtr::of(&mut data)) == 0 {
        data = Win32FileAttributeData::default();
    }
    // The volume: the drive root's type, serial and label.
    let mut label = [0u16; LABEL_UNITS];
    let mut serial = 0u32;
    let mut drive_type = 0;
    if local {
        let mut root = Z::of(&[&z.units()[..3]]);
        drive_type = k::GetDriveTypeW(root.ptr());
        let (to, cap) = (start_of_mut(&mut label), LABEL_UNITS as u32);
        let (null, system) = (GuestPtr::null(), GuestPtr::null());
        if k::GetVolumeInformationW(root.ptr(), to, cap, GuestPtr::of(&mut serial), null, null, system, 0) == 0 {
            label[0] = 0;
        }
    }
    let label_len = label.iter().position(|&c| c == 0).unwrap_or(0);
    // A path that is no drive path is written as the environment form,
    // which a reader takes as it stands.
    let env = match link.environment {
        Some(e) => e.wide,
        None if !local => path,
        None => &[],
    };
    // The path, the label and the environment form in the code page, in one
    // scratch region.
    let room = [z.len, label_len, env.len()].map(|n| 3 * n + 1);
    let mut scratch = VirtualRegion::commit(room.iter().sum::<usize>() as u64).map_err(|_| hr::E_OUTOFMEMORY)?;
    let path_at = GuestPtr::<u8>::new(scratch.addr());
    let (label_at, env_at) = (path_at.add(room[0]), path_at.add(room[0] + room[1]));
    let path_a = to_ansi(z.units(), path_at, room[0]).ok_or(hr::E_FAIL)?;
    let label_a = to_ansi(&label[..label_len], label_at, room[1]).ok_or(hr::E_FAIL)?;
    let env_a = to_ansi(env, env_at, room[2]).ok_or(hr::E_FAIL)?;
    let (path_b, rest) = scratch.as_mut_bytes().split_at(room[0]);
    let (label_b, env_b) = rest.split_at(room[1]);
    let target = local.then(|| Target {
        path: Str { wide: z.units(), ansi: &path_b[..path_a.0], exact: path_a.1 },
        attributes: data.file_attributes,
        creation: data.creation_time.ticks(),
        access: data.last_access_time.ticks(),
        write: data.last_write_time.ticks(),
        size: (u64::from(data.file_size_high) << 32) | u64::from(data.file_size_low),
        volume: Volume {
            drive_type,
            serial,
            label: Str { wide: &label[..label_len], ansi: &label_b[..label_a.0], exact: label_a.1 },
        },
    });
    let environment = (!env.is_empty()).then(|| Str { wide: env, ansi: &env_b[..env_a.0], exact: env_a.1 });
    let link = Link { target, environment, ..link };
    let size = lnk::size_of_link(&link).ok_or(hr::E_INVALIDARG)?;
    let mut out = VirtualRegion::commit(size as u64).map_err(|_| hr::E_OUTOFMEMORY)?;
    if lnk::write_link(&link, out.as_mut_bytes()) != Some(size) {
        return Err(hr::E_FAIL);
    }
    let (security, template) = (GuestPtr::null(), Handle::NULL);
    let h = k::CreateFileW(name, GENERIC_WRITE, 0, security, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, template);
    let file = Owned::file(h).ok_or_else(last_hr)?;
    let (from, mut done) = (GuestPtr::new(out.addr()), 0u32);
    let ok = k::WriteFile(file.handle(), from, size as u32, GuestPtr::of(&mut done), 0) != 0 && done as usize == size;
    let e = last_hr();
    drop(file);
    if !ok {
        k::DeleteFileW(name);
        return Err(e);
    }
    Ok(())
}

// ------------------------------------------------------------ the methods

/// `IUnknown`'s methods, of each interface `I`.
extern "system" fn query_interface<I: Interface>(
    this: GuestPtr<I>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    ShellLink::of(this).query(iid, out)
}

extern "system" fn add_ref<I: Interface>(this: GuestPtr<I>) -> u32 {
    ShellLink::of(this).add_ref()
}

extern "system" fn release<I: Interface>(this: GuestPtr<I>) -> u32 {
    ShellLink::of(this).release()
}

fn unknown<I: Interface>() -> IUnknownVtbl {
    IUnknownVtbl { query_interface: f!(query_interface::<I>), add_ref: f!(add_ref::<I>), release: f!(release::<I>) }
}

// What `IShellLinkW` (`w_`) and `IShellLinkA` (`a_`) do alike is written once
// for an interface `I`. String `S` is one of `s`.

/// GetPath's string: S_FALSE's empty one when the link has no path.
fn path_out<'a>(link: ShellLink, flags: u32) -> (&'a [u16], u32) {
    let raw = link.units(s::RAW);
    let path = if flags & SLGP_RAWPATH != 0 && !raw.is_empty() { raw } else { link.units(s::PATH) };
    (path, if path.is_empty() { hr::S_FALSE } else { hr::S_OK })
}

extern "system" fn w_get_path(
    this: GuestPtr<IShellLinkW>,
    out: GuestPtr<u16>,
    cap: i32,
    data: GuestPtr<Win32FindDataW>,
    flags: u32,
) -> u32 {
    let link = ShellLink::of(this);
    let (path, r) = path_out(link, flags);
    if !data.is_null() {
        // The target's find data; zeros when it is not there.
        ptr::fill(data.addr(), size_of::<Win32FindDataW>() as u64, 0);
        let target = link.string(s::PATH);
        if !target.is_null() {
            k::FindClose(k::FindFirstFileW(target, data));
        }
    }
    match copy_out(path, out, cap) {
        hr::S_OK => r,
        e => e,
    }
}

extern "system" fn a_get_path(
    this: GuestPtr<IShellLinkA>,
    out: GuestPtr<u8>,
    cap: i32,
    data: GuestPtr<FindDataA>,
    flags: u32,
) -> u32 {
    let link = ShellLink::of(this);
    let (path, r) = path_out(link, flags);
    if !data.is_null() {
        ptr::fill(data.addr(), size_of::<FindDataA>() as u64, 0);
        let target = link.units(s::PATH);
        let room = 3 * target.len() + 1;
        let Some(b) = LocalBlock::new(room as u64) else { return hr::E_OUTOFMEMORY };
        let name = GuestPtr::<u8>::new(b.addr());
        if copy_out_a(target, name, room as i32) == hr::S_OK && !target.is_empty() {
            k::FindClose(k::FindFirstFileA(name, data));
        }
    }
    match copy_out_a(path, out, cap) {
        hr::S_OK => r,
        e => e,
    }
}

extern "system" fn w_get_string<const S: usize>(this: GuestPtr<IShellLinkW>, out: GuestPtr<u16>, cap: i32) -> u32 {
    copy_out(ShellLink::of(this).units(S), out, cap)
}

extern "system" fn w_set_string<const S: usize>(this: GuestPtr<IShellLinkW>, text: GuestPtr<u16>) -> u32 {
    ShellLink::of(this).put(S, text)
}

extern "system" fn a_get_string<const S: usize>(this: GuestPtr<IShellLinkA>, out: GuestPtr<u8>, cap: i32) -> u32 {
    copy_out_a(ShellLink::of(this).units(S), out, cap)
}

extern "system" fn a_set_string<const S: usize>(this: GuestPtr<IShellLinkA>, text: GuestPtr<u8>) -> u32 {
    from_ansi(text, |text| ShellLink::of(this).put(S, text))
}

/// `f` with the ANSI string `text` in UTF-16 (NULL stays NULL).
fn from_ansi(text: GuestPtr<u8>, f: impl FnOnce(GuestPtr<u16>) -> u32) -> u32 {
    match Widened::of(text) {
        Ok(wide) => f(wide.ptr()),
        Err(e) => of_win32(e),
    }
}

extern "system" fn get_id_list<I: Interface>(this: GuestPtr<I>, out: GuestPtr<Pidl>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(Pidl::NULL);
    let path = ShellLink::of(this).units(s::PATH);
    let mut p = PathBuf::new();
    if path.is_empty() || !path.iter().all(|&c| p.push(c)) {
        return hr::S_FALSE;
    }
    give(out, IdList::of_path(p).map(IdList::into_raw))
}

extern "system" fn set_id_list<I: Interface>(this: GuestPtr<I>, pidl: Pidl) -> u32 {
    let mut p = PathBuf::new();
    if pidl.is_null() || !pidl.path(&mut p) {
        return hr::E_INVALIDARG;
    }
    ShellLink::of(this).set_path(terminated(&mut p))
}

extern "system" fn get_hotkey<I: Interface>(this: GuestPtr<I>, out: GuestPtr<u16>) -> u32 {
    out.write(field!(ShellLink::of(this).0, LinkBlock.hot_key).read() as u16);
    hr::S_OK
}

extern "system" fn set_hotkey<I: Interface>(this: GuestPtr<I>, key: u16) -> u32 {
    let link = ShellLink::of(this);
    field!(link.0, LinkBlock.hot_key).write(u32::from(key));
    link.set_dirty(true);
    hr::S_OK
}

extern "system" fn get_show<I: Interface>(this: GuestPtr<I>, out: GuestPtr<u32>) -> u32 {
    out.write(field!(ShellLink::of(this).0, LinkBlock.show).read());
    hr::S_OK
}

extern "system" fn set_show<I: Interface>(this: GuestPtr<I>, show: u32) -> u32 {
    let link = ShellLink::of(this);
    field!(link.0, LinkBlock.show).write(show);
    link.set_dirty(true);
    hr::S_OK
}

/// The target is there or it is not: a moved one is not looked for.
extern "system" fn resolve<I: Interface>(this: GuestPtr<I>, _hwnd: Hwnd, _flags: u32) -> u32 {
    let path = ShellLink::of(this).string(s::PATH);
    if path.is_null() || k::GetFileAttributesW(path) != crate::INVALID_FILE_ATTRIBUTES { hr::S_OK } else { last_hr() }
}

extern "system" fn w_get_icon(this: GuestPtr<IShellLinkW>, out: GuestPtr<u16>, cap: i32, index: GuestPtr<i32>) -> u32 {
    let link = ShellLink::of(this);
    index.write(field!(link.0, LinkBlock.icon_index).read());
    copy_out(link.units(s::ICON), out, cap)
}

extern "system" fn w_set_icon(this: GuestPtr<IShellLinkW>, path: GuestPtr<u16>, index: i32) -> u32 {
    let link = ShellLink::of(this);
    field!(link.0, LinkBlock.icon_index).write(index);
    link.put(s::ICON, path)
}

extern "system" fn a_get_icon(this: GuestPtr<IShellLinkA>, out: GuestPtr<u8>, cap: i32, index: GuestPtr<i32>) -> u32 {
    let link = ShellLink::of(this);
    index.write(field!(link.0, LinkBlock.icon_index).read());
    copy_out_a(link.units(s::ICON), out, cap)
}

extern "system" fn a_set_icon(this: GuestPtr<IShellLinkA>, path: GuestPtr<u8>, index: i32) -> u32 {
    let link = ShellLink::of(this);
    field!(link.0, LinkBlock.icon_index).write(index);
    from_ansi(path, |path| link.put(s::ICON, path))
}

extern "system" fn w_set_relative(this: GuestPtr<IShellLinkW>, path: GuestPtr<u16>, _reserved: u32) -> u32 {
    ShellLink::of(this).put(s::RELATIVE, path)
}

extern "system" fn a_set_relative(this: GuestPtr<IShellLinkA>, path: GuestPtr<u8>, _reserved: u32) -> u32 {
    from_ansi(path, |path| ShellLink::of(this).put(s::RELATIVE, path))
}

extern "system" fn w_set_path(this: GuestPtr<IShellLinkW>, path: GuestPtr<u16>) -> u32 {
    ShellLink::of(this).set_path(path)
}

extern "system" fn a_set_path(this: GuestPtr<IShellLinkA>, path: GuestPtr<u8>) -> u32 {
    from_ansi(path, |path| ShellLink::of(this).set_path(path))
}

extern "system" fn p_get_class_id(_this: GuestPtr<IPersistFile>, out: GuestPtr<Guid>) -> u32 {
    out.write(lnk::CLSID);
    hr::S_OK
}

extern "system" fn p_is_dirty(this: GuestPtr<IPersistFile>) -> u32 {
    if field!(ShellLink::of(this).0, LinkBlock.dirty).read() != 0 { hr::S_OK } else { hr::S_FALSE }
}

extern "system" fn p_load(this: GuestPtr<IPersistFile>, file: GuestPtr<u16>, _mode: u32) -> u32 {
    if file.is_null() {
        return hr::E_INVALIDARG;
    }
    ShellLink::of(this).load(file).err().unwrap_or(hr::S_OK)
}

/// NULL saves to the object's own file. The name becomes the object's
/// with `remember`.
extern "system" fn p_save(this: GuestPtr<IPersistFile>, file: GuestPtr<u16>, remember: u32) -> u32 {
    let link = ShellLink::of(this);
    let own = file.is_null();
    let name = if own { link.string(s::FILE) } else { file };
    if name.is_null() {
        return hr::E_INVALIDARG;
    }
    let raw = link.units(s::RAW);
    let mut properties = [Property { format: lnk::CLSID, id: 0, value: Value::Bool(false) }; PROPERTIES];
    let mut n = 0;
    for (p, e) in properties.iter_mut().zip(link.entries()) {
        *p = to_save(e);
        n += 1;
    }
    let written = Link {
        properties: &properties[..n],
        target: None,
        environment: (!raw.is_empty()).then_some(Str { wide: raw, ansi: &[], exact: false }),
        name: link.units(s::NAME),
        relative_path: link.units(s::RELATIVE),
        working_dir: link.units(s::DIR),
        arguments: link.units(s::ARGS),
        icon_location: link.units(s::ICON),
        icon_index: field!(link.0, LinkBlock.icon_index).read(),
        show_command: field!(link.0, LinkBlock.show).read(),
        hot_key: field!(link.0, LinkBlock.hot_key).read() as u16,
    };
    if let Err(e) = save(link.units(s::PATH), written, name) {
        return e;
    }
    if own {
        link.set_dirty(false);
    } else if remember != 0 {
        return link.remember(name).err().unwrap_or(hr::S_OK);
    }
    hr::S_OK
}

extern "system" fn p_save_completed(_this: GuestPtr<IPersistFile>, _file: GuestPtr<u16>) -> u32 {
    hr::S_OK
}

/// The object's file, or without one S_FALSE and the prompt for one.
extern "system" fn p_get_cur_file(this: GuestPtr<IPersistFile>, out: GuestPtr<GuestPtr<u16>>) -> u32 {
    let file = ShellLink::of(this).units(s::FILE);
    let none = file.is_empty();
    let copy = if none { task_string("*.lnk".encode_utf16()) } else { task_string(file.iter().copied()) };
    match give(out, copy) {
        hr::S_OK if none => hr::S_FALSE,
        h => h,
    }
}

// ------------------------------------------------------------ the properties

/// Its properties.
impl ShellLink {
    fn property_slot(self, i: usize) -> GuestPtr<GuestPtr<Entry>> {
        field!(self.0, LinkBlock.properties).cast::<GuestPtr<Entry>>().add(i)
    }

    /// The properties in order.
    fn entries(self) -> impl Iterator<Item = GuestPtr<Entry>> {
        (0..PROPERTIES).map(move |i| self.property_slot(i).read()).take_while(|e| !e.is_null())
    }

    fn clear_properties(self) {
        for i in 0..PROPERTIES {
            drop(OwnedEntry::from_raw(self.property_slot(i).read()));
            self.property_slot(i).write(GuestPtr::null());
        }
    }

    /// Set property `key` to `value`; an empty one takes the property out. A
    /// BSTR is kept as the string these properties have, a signed number as an
    /// unsigned one; another type is E_INVALIDARG.
    fn set_property(self, key: PropertyKey, value: GuestPtr<PropVariant>) -> u32 {
        let mut same = value.read();
        match same.vt {
            VT_EMPTY | vt::LPWSTR | vt::BOOL | vt::UI4 | vt::CLSID => {}
            VT_BSTR => same.vt = vt::LPWSTR,
            VT_I4 => same.vt = vt::UI4,
            _ => return hr::E_INVALIDARG,
        }
        if matches!(same.vt, vt::LPWSTR | vt::CLSID) && same.value == 0 {
            return hr::E_INVALIDARG;
        }
        let used = self.entries().count();
        let at = self.entries().position(|e| field!(e, Entry.key).read() == key);
        let new = if same.vt == VT_EMPTY {
            None
        } else {
            match OwnedEntry::new(key, &mut same) {
                Ok(e) => Some(e),
                Err(h) => return h,
            }
        };
        match (at, new) {
            (Some(i), Some(new)) => {
                drop(OwnedEntry::from_raw(self.property_slot(i).read()));
                self.property_slot(i).write(new.into_raw());
            }
            (Some(i), None) => {
                drop(OwnedEntry::from_raw(self.property_slot(i).read()));
                for j in i..used {
                    let last = j + 1 == PROPERTIES;
                    let next = if last { GuestPtr::null() } else { self.property_slot(j + 1).read() };
                    self.property_slot(j).write(next);
                }
            }
            (None, Some(_)) if used == PROPERTIES => return hr::E_OUTOFMEMORY,
            (None, Some(new)) => self.property_slot(used).write(new.into_raw()),
            (None, None) => {}
        }
        self.set_dirty(true);
        hr::S_OK
    }

    /// A property of the file; one of a type [`set_property`](Self::set_property)
    /// does not take is left out.
    fn load_property(self, (format, id, ty, b): lnk::ReadProperty) -> Result<(), u32> {
        let word = || Some(u32::from_le_bytes(*b.first_chunk()?));
        let mut v = PropVariant { vt: ty, ..PropVariant::default() };
        // What the value points to until PropVariantCopy has copied it.
        let mut text = PathBuf::new();
        let mut guid;
        match ty {
            vt::LPWSTR => {
                if !lnk::wide_value(b).is_some_and(|t| append(t, &mut text)) {
                    return Err(hr::E_FAIL);
                }
                v.value = terminated(&mut text).arg();
            }
            vt::CLSID => {
                guid = Guid::read_from(b).ok_or(hr::E_FAIL)?;
                v.value = GuestPtr::of(&mut guid).arg();
            }
            vt::BOOL | vt::UI4 => v.value = word().ok_or(hr::E_FAIL)? as Ptr,
            _ => return Ok(()),
        }
        match self.set_property(PropertyKey { fmtid: format, pid: id }, GuestPtr::of(&mut v)) {
            hr::S_OK => Ok(()),
            e => Err(e),
        }
    }
}

/// The property as it is written to the file.
fn to_save<'a>(e: GuestPtr<Entry>) -> Property<'a> {
    let key = field!(e, Entry.key).read();
    let v = field!(e, Entry.value).read();
    let number = nt_types::wide(v.value);
    let value = match v.vt {
        vt::LPWSTR => Value::Wide(units_at(GuestPtr::new(number))),
        vt::CLSID => Value::Clsid(GuestPtr::<Guid>::new(number).read()),
        vt::BOOL => Value::Bool(number as u16 != 0),
        _ => Value::U32(number as u32),
    };
    Property { format: key.fmtid, id: key.pid, value }
}

extern "system" fn s_get_count(this: GuestPtr<IPropertyStore>, out: GuestPtr<u32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(ShellLink::of(this).entries().count() as u32);
    hr::S_OK
}

extern "system" fn s_get_at(this: GuestPtr<IPropertyStore>, i: u32, key: GuestPtr<PropertyKey>) -> u32 {
    let Some(e) = ShellLink::of(this).entries().nth(i as usize) else { return hr::E_INVALIDARG };
    key.write(field!(e, Entry.key).read());
    hr::S_OK
}

/// A property the link does not have is S_OK and VT_EMPTY.
extern "system" fn s_get_value(
    this: GuestPtr<IPropertyStore>,
    key: GuestPtr<PropertyKey>,
    out: GuestPtr<PropVariant>,
) -> u32 {
    if key.is_null() || out.is_null() {
        return hr::E_POINTER;
    }
    let key = key.read();
    out.write(PropVariant::default());
    match ShellLink::of(this).entries().find(|&e| field!(e, Entry.key).read() == key) {
        Some(e) => k::PropVariantCopy(out, field!(e, Entry.value)),
        None => hr::S_OK,
    }
}

extern "system" fn s_set_value(
    this: GuestPtr<IPropertyStore>,
    key: GuestPtr<PropertyKey>,
    value: GuestPtr<PropVariant>,
) -> u32 {
    if key.is_null() || value.is_null() {
        return hr::E_POINTER;
    }
    ShellLink::of(this).set_property(key.read(), value)
}

/// The properties reach the file with `IPersistFile::Save`.
extern "system" fn s_commit(_this: GuestPtr<IPropertyStore>) -> u32 {
    hr::S_OK
}

// ------------------------------------------------------------ the class

static LINK_W: Vtable<IShellLinkVtbl> = Vtable::new();
static LINK_A: Vtable<IShellLinkVtbl> = Vtable::new();
static PERSIST: Vtable<IPersistFileVtbl> = Vtable::new();
static STORE: Vtable<IPropertyStoreVtbl> = Vtable::new();
static FACTORY_VTBL: Vtable<IClassFactoryVtbl> = Vtable::new();
/// The class factory: one word, its vtable, never freed.
static FACTORY: Atomic<GuestPtr<IClassFactoryVtbl>> = Atomic::zero();

fn link_w_vtbl() -> IShellLinkVtbl {
    IShellLinkVtbl {
        unknown: unknown::<IShellLinkW>(),
        get_path: f!(w_get_path),
        get_id_list: f!(get_id_list::<IShellLinkW>),
        set_id_list: f!(set_id_list::<IShellLinkW>),
        get_description: f!(w_get_string::<{ s::NAME }>),
        set_description: f!(w_set_string::<{ s::NAME }>),
        get_working_directory: f!(w_get_string::<{ s::DIR }>),
        set_working_directory: f!(w_set_string::<{ s::DIR }>),
        get_arguments: f!(w_get_string::<{ s::ARGS }>),
        set_arguments: f!(w_set_string::<{ s::ARGS }>),
        get_hotkey: f!(get_hotkey::<IShellLinkW>),
        set_hotkey: f!(set_hotkey::<IShellLinkW>),
        get_show_cmd: f!(get_show::<IShellLinkW>),
        set_show_cmd: f!(set_show::<IShellLinkW>),
        get_icon_location: f!(w_get_icon),
        set_icon_location: f!(w_set_icon),
        set_relative_path: f!(w_set_relative),
        resolve: f!(resolve::<IShellLinkW>),
        set_path: f!(w_set_path),
    }
}

fn link_a_vtbl() -> IShellLinkVtbl {
    IShellLinkVtbl {
        unknown: unknown::<IShellLinkA>(),
        get_path: f!(a_get_path),
        get_id_list: f!(get_id_list::<IShellLinkA>),
        set_id_list: f!(set_id_list::<IShellLinkA>),
        get_description: f!(a_get_string::<{ s::NAME }>),
        set_description: f!(a_set_string::<{ s::NAME }>),
        get_working_directory: f!(a_get_string::<{ s::DIR }>),
        set_working_directory: f!(a_set_string::<{ s::DIR }>),
        get_arguments: f!(a_get_string::<{ s::ARGS }>),
        set_arguments: f!(a_set_string::<{ s::ARGS }>),
        get_hotkey: f!(get_hotkey::<IShellLinkA>),
        set_hotkey: f!(set_hotkey::<IShellLinkA>),
        get_show_cmd: f!(get_show::<IShellLinkA>),
        set_show_cmd: f!(set_show::<IShellLinkA>),
        get_icon_location: f!(a_get_icon),
        set_icon_location: f!(a_set_icon),
        set_relative_path: f!(a_set_relative),
        resolve: f!(resolve::<IShellLinkA>),
        set_path: f!(a_set_path),
    }
}

fn persist_vtbl() -> IPersistFileVtbl {
    IPersistFileVtbl {
        unknown: unknown::<IPersistFile>(),
        get_class_id: f!(p_get_class_id),
        is_dirty: f!(p_is_dirty),
        load: f!(p_load),
        save: f!(p_save),
        save_completed: f!(p_save_completed),
        get_cur_file: f!(p_get_cur_file),
    }
}

fn store_vtbl() -> IPropertyStoreVtbl {
    IPropertyStoreVtbl {
        unknown: unknown::<IPropertyStore>(),
        get_count: f!(s_get_count),
        get_at: f!(s_get_at),
        get_value: f!(s_get_value),
        set_value: f!(s_set_value),
        commit: f!(s_commit),
    }
}

/// A reference to a link, released when dropped.
pub(crate) struct LinkRef(ShellLink);

impl Drop for LinkRef {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl LinkRef {
    /// A new, empty link with this one reference; `None` without memory.
    fn new() -> Option<LinkRef> {
        let (link_w, link_a) = (LINK_W.get(link_w_vtbl)?, LINK_A.get(link_a_vtbl)?);
        let (persist, store) = (PERSIST.get(persist_vtbl)?, STORE.get(store_vtbl)?);
        let block = CoTaskBlock::new_zeroed(size_of::<LinkBlock>() as u64)?;
        // The rest of the zeroed block is a link with nothing set.
        let o = GuestPtr::<LinkBlock>::new(block.into_raw());
        field!(o, LinkBlock.link_w).write(link_w);
        field!(o, LinkBlock.link_a).write(link_a);
        field!(o, LinkBlock.persist).write(persist);
        field!(o, LinkBlock.store).write(store);
        field!(o, LinkBlock.refs).write(1);
        field!(o, LinkBlock.show).write(lnk::SW_SHOWNORMAL);
        Some(LinkRef(ShellLink(o)))
    }

    /// The link file at `path`, for ShellExecute.
    pub(crate) fn open(path: GuestPtr<u16>) -> Option<LinkRef> {
        let link = LinkRef::new()?;
        link.0.load(path).is_ok().then_some(link)
    }

    /// The target's path, NULL for none, until the link is dropped.
    pub(crate) fn target(&self) -> GuestPtr<u16> {
        self.0.string(s::PATH)
    }

    /// The arguments, NULL for none.
    pub(crate) fn arguments(&self) -> GuestPtr<u16> {
        self.0.string(s::ARGS)
    }

    /// The working directory, NULL for none.
    pub(crate) fn directory(&self) -> GuestPtr<u16> {
        self.0.string(s::DIR)
    }

    pub(crate) fn show(&self) -> i32 {
        field!(self.0.0, LinkBlock.show).read() as i32
    }
}

extern "system" fn cf_query_interface(
    this: GuestPtr<IClassFactory>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IClassFactory>>,
) -> u32 {
    if out.is_null() || iid.is_null() {
        return hr::E_POINTER;
    }
    let known = matches!(iid.read(), IID_IUNKNOWN | IID_ICLASSFACTORY);
    out.write(if known { this } else { GuestPtr::null() });
    if known { hr::S_OK } else { E_NOINTERFACE }
}

extern "system" fn cf_add_ref(_this: GuestPtr<IClassFactory>) -> u32 {
    2
}

extern "system" fn cf_release(_this: GuestPtr<IClassFactory>) -> u32 {
    1
}

extern "system" fn cf_create_instance(
    _this: GuestPtr<IClassFactory>,
    outer: GuestPtr<IUnknown>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    out.write(GuestPtr::null());
    if !outer.is_null() {
        return CLASS_E_NOAGGREGATION;
    }
    // The program's reference is `query`'s.
    LinkRef::new().map_or(hr::E_OUTOFMEMORY, |link| link.0.query(iid, out))
}

extern "system" fn cf_lock_server(_this: GuestPtr<IClassFactory>, _lock: u32) -> u32 {
    hr::S_OK
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: the factory of
/// `CLSID_ShellLink`, shell32's one class here.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(
    clsid: GuestPtr<Guid>,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IClassFactory>>,
) -> u32 {
    if out.is_null() || clsid.is_null() {
        return hr::E_INVALIDARG;
    }
    out.write(GuestPtr::null());
    if clsid.read() != lnk::CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let vtbl = FACTORY_VTBL.get(|| IClassFactoryVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(cf_query_interface),
            add_ref: f!(cf_add_ref),
            release: f!(cf_release),
        },
        create_instance: f!(cf_create_instance),
        lock_server: f!(cf_lock_server),
    });
    let Some(vtbl) = vtbl else { return hr::E_OUTOFMEMORY };
    FACTORY.store(vtbl);
    cf_query_interface(GuestPtr::new(&raw const FACTORY as u64), iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always (as comdlg32's, D760).
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    hr::S_FALSE
}
