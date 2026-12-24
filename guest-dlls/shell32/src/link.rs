//! `CLSID_ShellLink` (D1139): the object behind shortcuts, with
//! `IShellLinkW`, `IShellLinkA`, `IPersistFile` and `IPropertyStore` (what
//! the taskbar identifies a program by, such as its
//! `System.AppUserModel.ID`, is a property of its shortcut), over `shell::lnk`'s
//! reader and writer, and shell32's `DllGetClassObject`.
//!
//! The object lives in COM task memory: its interfaces are its first
//! words, then the reference count and what the link holds, each string a
//! COM task block of its own. The class is apartment-threaded, so nothing
//! but the count is atomic. A link has no `IShellLinkDataList`
//! here (`E_NOINTERFACE`), and a saved file has no ID
//! list (D748); what a loaded file's ID list alone names is not read.

use core::mem::{offset_of, size_of};
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, Pod, addr_of, fetch_add_u64, write_ptr};
use nt_types::abi::{
    Guid, IClassFactoryVtbl, IPersistFileVtbl, IPropertyStoreVtbl, IShellLinkVtbl, IUnknownVtbl, Plain, PropVariant,
    PropertyKey, Win32FileAttributeData, Win32FindDataW,
};
use nt_types::{Ptr, SPtr, wide};
use shell::hr;
use shell::known::{self, PathBuf};
use shell::lnk::{self, Link, Property, Str, Target, Text, Value, Volume, vt};
use shell::text::QUOTE;

use crate::execute::widened;
use crate::imports::{self as k, CoTaskBlock, LocalBlock, VirtualRegion};
use crate::recent::to_ansi;
use crate::{Z, idl, read_wide, terminated};

const E_NOINTERFACE: u32 = 0x8000_4002;
const CLASS_E_NOAGGREGATION: u32 = 0x8004_0110;
const CLASS_E_CLASSNOTAVAILABLE: u32 = 0x8004_0111;

const fn guid(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Guid {
    Guid { data1, data2, data3, data4 }
}

const OLE: [u8; 8] = [0xC0, 0, 0, 0, 0, 0, 0, 0x46];
const IID_IUNKNOWN: Guid = guid(0, 0, 0, OLE);
const IID_ICLASSFACTORY: Guid = guid(1, 0, 0, OLE);
const IID_IPERSIST: Guid = guid(0x10C, 0, 0, OLE);
const IID_IPERSISTFILE: Guid = guid(0x10B, 0, 0, OLE);
const IID_IPROPERTYSTORE: Guid = guid(0x886D_8EEB, 0x8CF2, 0x4446, [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99]);
const IID_ISHELLLINKA: Guid = guid(0x2_14EE, 0, 0, OLE);
const IID_ISHELLLINKW: Guid = guid(0x2_14F9, 0, 0, OLE);

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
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
/// `sizeof(WIN32_FIND_DATAA)`: the W form with its two names in bytes.
const FIND_DATA_A: u64 = 320;

/// `HRESULT_FROM_WIN32(GetLastError())`.
fn last_hr() -> u32 {
    match k::GetLastError() {
        0 => hr::E_FAIL,
        e => 0x8007_0000 | (e & 0xFFFF),
    }
}

// ------------------------------------------------------------ the object

/// The strings of a link, as indices of [`ShellLink::strings`].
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
    #[layout(size = 248, no_padding)]
    /// The object: four interfaces (the vtables), the references, the
    /// strings and the properties (COM task blocks, or 0; the properties'
    /// are the first ones) and the numbers.
    #[repr(C)]
    struct ShellLink {
        link_w: u64 = 0,
        link_a: u64 = 8,
        persist: u64 = 16,
        store: u64 = 24,
        refs: u64 = 32,
        strings: [u64; s::COUNT] = 40,
        properties: [u64; PROPERTIES] = 104,
        icon_index: i32 = 232,
        show: u32 = 236,
        hot_key: u32 = 240,
        dirty: u32 = 244,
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

fn link(o: u64) -> GuestPtr<ShellLink> {
    GuestPtr::new(o)
}

fn slot(o: u64, i: usize) -> GuestPtr<u64> {
    field!(link(o), ShellLink.strings).cast::<u64>().add(i)
}

/// The address of string `i`, 0 without one.
fn string(o: u64, i: usize) -> u64 {
    slot(o, i).read()
}

/// The units of string `i`.
fn units<'a>(o: u64, i: usize) -> &'a [u16] {
    let at = string(o, i);
    if at == 0 { &[] } else { ptr::units(at, ptr::wcslen(at)) }
}

/// Make string `i` the units `u`, none for no units; false without memory.
fn set(o: u64, i: usize, u: impl Iterator<Item = u16> + Clone) -> bool {
    let new = if u.clone().next().is_none() {
        0
    } else {
        match CoTaskBlock::from_units(u) {
            Some(b) => b.into_raw(),
            None => return false,
        }
    };
    drop(CoTaskBlock::from_raw(slot(o, i).read()));
    slot(o, i).write(new);
    true
}

/// [`set`] with the caller's NUL-terminated string (NULL clears), as a
/// property's setter: the link is then dirty.
fn put(o: u64, i: usize, at: u64) -> u32 {
    let n = if at == 0 { 0 } else { ptr::wcslen(at) };
    let given = GuestSlice::<u16>::new(GuestPtr::new(at), n);
    if !set(o, i, (0..n).map(|j| given.get(j))) {
        return hr::E_OUTOFMEMORY;
    }
    dirty(o, true);
    hr::S_OK
}

fn dirty(o: u64, yes: bool) {
    field!(link(o), ShellLink.dirty).write(u32::from(yes));
}

/// Copy `from` to the caller's buffer of `cap` units, cut to fit, with a
/// NUL.
fn copy_out(from: &[u16], out: u64, cap: i32) -> u32 {
    if out == 0 || cap <= 0 {
        return hr::E_INVALIDARG;
    }
    let to = GuestPtr::<u16>::new(out);
    let n = from.len().min(cap as usize - 1);
    for (i, &c) in from[..n].iter().enumerate() {
        to.add(i).write(c);
    }
    to.add(n).write(0);
    hr::S_OK
}

/// [`copy_out`] in the ANSI code page.
fn copy_out_a(from: &[u16], out: u64, cap: i32) -> u32 {
    if out == 0 || cap <= 0 {
        return hr::E_INVALIDARG;
    }
    GuestPtr::<u8>::new(out).write(0);
    if from.is_empty() {
        return hr::S_OK;
    }
    let room = 3 * from.len() + 1;
    let Some(b) = LocalBlock::new(room as u64) else { return hr::E_OUTOFMEMORY };
    let Some((n, _)) = to_ansi(from.as_ptr() as u64, from.len(), b.addr(), room) else { return hr::E_FAIL };
    let n = n.min(cap as usize - 1);
    ptr::copy(out, b.addr(), n as u64);
    GuestPtr::<u8>::new(out).add(n).write(0);
    hr::S_OK
}

/// Set the target from the path at `at`: without quotes around it, its
/// environment variables expanded (the raw form is kept for the file), and
/// made a full path. A path to nothing is kept too.
fn set_path(o: u64, at: u64) -> u32 {
    let mut given = PathBuf::new();
    if at != 0 && !read_wide(at, &mut given) {
        return hr::E_INVALIDARG;
    }
    if let [QUOTE, inner @ .., QUOTE] = given.units() {
        let n = inner.len();
        given.u.copy_within(1..=n, 0);
        given.len = n;
    }
    if given.len == 0 {
        set(o, s::PATH, core::iter::empty());
        set(o, s::RAW, core::iter::empty());
        dirty(o, true);
        return hr::S_OK;
    }
    let cap = known::PATH_UNITS as u32;
    let mut expanded = PathBuf::new();
    let n = k::ExpandEnvironmentStringsW(terminated(&mut given), addr_of(&mut expanded.u), cap) as usize;
    if n == 0 || n > cap as usize {
        return hr::E_INVALIDARG;
    }
    expanded.len = n - 1;
    let varies = expanded.units() != given.units();
    let mut full = PathBuf::new();
    let n = k::GetFullPathNameW(terminated(&mut expanded), cap, addr_of(&mut full.u), 0) as usize;
    if n == 0 || n >= cap as usize {
        return last_hr();
    }
    full.len = n;
    let raw = if varies { given.units() } else { &[] };
    if !set(o, s::PATH, full.units().iter().copied()) || !set(o, s::RAW, raw.iter().copied()) {
        return hr::E_OUTOFMEMORY;
    }
    dirty(o, true);
    hr::S_OK
}

// ------------------------------------------------------------ the file

/// Read the file at `path`: its bytes and their number.
fn read_file(path: u64) -> Result<(VirtualRegion, usize), u32> {
    let h = k::CreateFileW(path, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if h == INVALID_HANDLE_VALUE {
        return Err(last_hr());
    }
    let r = (|| {
        let mut data = Win32FileAttributeData::default();
        if k::GetFileAttributesExW(path, 0, addr_of(&mut data)) == 0 {
            return Err(last_hr());
        }
        let size = data.file_size_low;
        if data.file_size_high != 0 || !(lnk::HEADER_SIZE..=MAX_FILE).contains(&size) {
            return Err(hr::E_FAIL);
        }
        let region = VirtualRegion::commit(u64::from(size)).map_err(|_| hr::E_OUTOFMEMORY)?;
        let mut done = 0u32;
        if k::ReadFile(h, region.addr(), size, addr_of(&mut done), 0) == 0 {
            return Err(last_hr());
        }
        Ok((region, done as usize))
    })();
    k::CloseHandle(h);
    r
}

/// Append `t`'s characters to `out`.
fn append(t: Text, out: &mut PathBuf) -> bool {
    match t {
        Text::Wide(b) => b.as_chunks().0.iter().all(|&c| out.push(u16::from_le_bytes(c))),
        Text::Ansi([]) => true,
        Text::Ansi(b) => {
            let room = known::PATH_UNITS - 1 - out.len;
            let at = addr_of(&mut out.u) + 2 * out.len as u64;
            let n = k::MultiByteToWideChar(0, 0, b.as_ptr() as u64, b.len() as i32, at, room as i32);
            out.len += n.max(0) as usize;
            n > 0
        }
    }
}

fn set_text(o: u64, i: usize, t: Text) -> bool {
    let mut p = PathBuf::new();
    append(t, &mut p) && set(o, i, p.units().iter().copied())
}

/// Fill the object from the link file at `path`.
fn load(o: u64, path: u64) -> Result<(), u32> {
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
    match set_path(o, terminated(from)) {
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
    if !strings.into_iter().all(|(i, t)| set_text(o, i, t)) {
        return Err(hr::E_OUTOFMEMORY);
    }
    clear_properties(o);
    for p in lnk::properties(r.property_store) {
        load_property(o, p)?;
    }
    field!(link(o), ShellLink.icon_index).write(r.header.icon_index);
    field!(link(o), ShellLink.show).write(r.header.show_command);
    field!(link(o), ShellLink.hot_key).write(u32::from(r.header.hot_key));
    remember(o, path)
}

/// `path` is the object's file, and the object is as the file has it.
fn remember(o: u64, path: u64) -> Result<(), u32> {
    let mut given = PathBuf::new();
    let mut full = PathBuf::new();
    if !read_wide(path, &mut given) {
        return Err(hr::E_INVALIDARG);
    }
    let cap = known::PATH_UNITS as u32;
    let n = k::GetFullPathNameW(terminated(&mut given), cap, addr_of(&mut full.u), 0) as usize;
    full.len = if n < cap as usize { n } else { 0 };
    if !set(o, s::FILE, full.units().iter().copied()) {
        return Err(hr::E_OUTOFMEMORY);
    }
    dirty(o, false);
    Ok(())
}

/// Write `link` to the file at `name`, with the target `path` when it is a
/// drive path below the root ([`lnk::target_path`]) and what the disk says
/// of it, if anything. A file left partly written is deleted (D748 §5).
pub(crate) fn save(path: &[u16], link: Link, name: u64) -> Result<(), u32> {
    let mut z = PathBuf::new();
    let local = lnk::target_path(path).is_some_and(|t| t.iter().all(|&c| z.push(c)));
    let mut data = Win32FileAttributeData::default();
    if local && k::GetFileAttributesExW(terminated(&mut z), 0, addr_of(&mut data)) == 0 {
        data = Win32FileAttributeData::default();
    }
    // The volume: the drive root's type, serial and label.
    let mut label = [0u16; LABEL_UNITS];
    let mut serial = 0u32;
    let mut drive_type = 0;
    if local {
        let mut root = Z::of(&[&z.units()[..3]]);
        drive_type = k::GetDriveTypeW(root.ptr());
        let cap = LABEL_UNITS as u32;
        if k::GetVolumeInformationW(root.ptr(), addr_of(&mut label), cap, addr_of(&mut serial), 0, 0, 0, 0) == 0 {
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
    let base = scratch.addr();
    let (label_at, env_at) = (base + room[0] as u64, base + (room[0] + room[1]) as u64);
    let path_a = to_ansi(addr_of(&mut z.u), z.len, base, room[0]).ok_or(hr::E_FAIL)?;
    let label_a = to_ansi(addr_of(&mut label), label_len, label_at, room[1]).ok_or(hr::E_FAIL)?;
    let env_a = to_ansi(env.as_ptr() as u64, env.len(), env_at, room[2]).ok_or(hr::E_FAIL)?;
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
    let h = k::CreateFileW(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if h == INVALID_HANDLE_VALUE {
        return Err(last_hr());
    }
    let mut done = 0u32;
    let ok = k::WriteFile(h, out.addr(), size as u32, addr_of(&mut done), 0) != 0 && done as usize == size;
    let e = last_hr();
    k::CloseHandle(h);
    if !ok {
        k::DeleteFileW(name);
        return Err(e);
    }
    Ok(())
}

// ------------------------------------------------------------ the methods

/// One interface's entries of `IUnknown`: `$at` is where it stands in the
/// object.
macro_rules! unknown {
    ($field:ident, $qi:ident, $add_ref:ident, $release:ident) => {
        extern "system" fn $qi(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
            query(wide(this) - offset_of!(ShellLink, $field) as u64, wide(iid), wide(out))
        }
        extern "system" fn $add_ref(this: Ptr) -> u32 {
            add_ref(wide(this) - offset_of!(ShellLink, $field) as u64)
        }
        extern "system" fn $release(this: Ptr) -> u32 {
            release(wide(this) - offset_of!(ShellLink, $field) as u64)
        }
    };
}

unknown!(link_w, w_query_interface, w_add_ref, w_release);
unknown!(link_a, a_query_interface, a_add_ref, a_release);
unknown!(persist, p_query_interface, p_add_ref, p_release);
unknown!(store, s_query_interface, s_add_ref, s_release);

fn query(o: u64, iid: u64, out: u64) -> u32 {
    if out == 0 || iid == 0 {
        return hr::E_POINTER;
    }
    let at = match GuestPtr::<Guid>::new(iid).read() {
        IID_IUNKNOWN | IID_ISHELLLINKW => offset_of!(ShellLink, link_w),
        IID_ISHELLLINKA => offset_of!(ShellLink, link_a),
        IID_IPERSIST | IID_IPERSISTFILE => offset_of!(ShellLink, persist),
        IID_IPROPERTYSTORE => offset_of!(ShellLink, store),
        _ => {
            write_ptr(out, 0);
            return E_NOINTERFACE;
        }
    };
    add_ref(o);
    write_ptr(out, o + at as u64);
    hr::S_OK
}

fn add_ref(o: u64) -> u32 {
    (fetch_add_u64(field!(link(o), ShellLink.refs).addr(), 1) + 1) as u32
}

fn release(o: u64) -> u32 {
    let left = fetch_add_u64(field!(link(o), ShellLink.refs).addr(), u64::MAX) - 1;
    if left == 0 {
        clear_properties(o);
        for i in 0..s::COUNT {
            drop(CoTaskBlock::from_raw(slot(o, i).read()));
        }
        drop(CoTaskBlock::from_raw(o));
    }
    left as u32
}

/// The object of an `IShellLinkW` pointer, and of an `IShellLinkA` one.
fn of_w(this: Ptr) -> u64 {
    wide(this) - offset_of!(ShellLink, link_w) as u64
}
fn of_a(this: Ptr) -> u64 {
    wide(this) - offset_of!(ShellLink, link_a) as u64
}
fn of_p(this: Ptr) -> u64 {
    wide(this) - offset_of!(ShellLink, persist) as u64
}

fn of_s(this: Ptr) -> u64 {
    wide(this) - offset_of!(ShellLink, store) as u64
}

/// GetPath's string: S_FALSE's empty one when the link has no path.
fn path_out<'a>(o: u64, flags: u32) -> (&'a [u16], u32) {
    let raw = units(o, s::RAW);
    let path = if flags & SLGP_RAWPATH != 0 && !raw.is_empty() { raw } else { units(o, s::PATH) };
    (path, if path.is_empty() { hr::S_FALSE } else { hr::S_OK })
}

extern "system" fn w_get_path(this: Ptr, out: Ptr, cap: i32, data: Ptr, flags: u32) -> u32 {
    let (path, r) = path_out(of_w(this), flags);
    if wide(data) != 0 {
        // The target's find data; zeros when it is not there.
        ptr::fill(wide(data), size_of::<Win32FindDataW>() as u64, 0);
        let at = string(of_w(this), s::PATH);
        if at != 0 {
            k::FindClose(k::FindFirstFileW(at, wide(data)));
        }
    }
    match copy_out(path, wide(out), cap) {
        hr::S_OK => r,
        e => e,
    }
}

extern "system" fn a_get_path(this: Ptr, out: Ptr, cap: i32, data: Ptr, flags: u32) -> u32 {
    let (path, r) = path_out(of_a(this), flags);
    if wide(data) != 0 {
        ptr::fill(wide(data), FIND_DATA_A, 0);
        let target = units(of_a(this), s::PATH);
        let room = 3 * target.len() + 1;
        let Some(b) = LocalBlock::new(room as u64) else { return hr::E_OUTOFMEMORY };
        if copy_out_a(target, b.addr(), room as i32) == hr::S_OK && !target.is_empty() {
            k::FindClose(k::FindFirstFileA(b.addr(), wide(data)));
        }
    }
    match copy_out_a(path, wide(out), cap) {
        hr::S_OK => r,
        e => e,
    }
}

/// The parts of a string property: the W and A getter and setter of
/// string `$i`.
macro_rules! property {
    ($i:expr, $w_get:ident, $w_set:ident, $a_get:ident, $a_set:ident) => {
        extern "system" fn $w_get(this: Ptr, out: Ptr, cap: i32) -> u32 {
            copy_out(units(of_w(this), $i), wide(out), cap)
        }
        extern "system" fn $w_set(this: Ptr, text: Ptr) -> u32 {
            put(of_w(this), $i, wide(text))
        }
        extern "system" fn $a_get(this: Ptr, out: Ptr, cap: i32) -> u32 {
            copy_out_a(units(of_a(this), $i), wide(out), cap)
        }
        extern "system" fn $a_set(this: Ptr, text: Ptr) -> u32 {
            from_ansi(text, |t| put(of_a(this), $i, t))
        }
    };
}

/// `f` with the ANSI string at `text` in UTF-16 (NULL stays NULL).
fn from_ansi(text: Ptr, f: impl FnOnce(u64) -> u32) -> u32 {
    match widened(wide(text)) {
        Ok(b) => f(b.as_ref().map_or(0, LocalBlock::addr)),
        Err(e) => 0x8007_0000 | (e & 0xFFFF),
    }
}

property!(s::NAME, w_get_description, w_set_description, a_get_description, a_set_description);
property!(s::DIR, w_get_directory, w_set_directory, a_get_directory, a_set_directory);
property!(s::ARGS, w_get_arguments, w_set_arguments, a_get_arguments, a_set_arguments);

/// The methods without a string, once for each interface.
macro_rules! plain {
    ($of:ident; $($name:ident($($arg:ident: $ty:ty),*) => $f:ident;)*) => {
        $(extern "system" fn $name(this: Ptr $(, $arg: $ty)*) -> u32 {
            $f($of(this) $(, $arg)*)
        })*
    };
}

plain! { of_w;
    w_get_id_list(out: Ptr) => get_id_list;
    w_set_id_list(pidl: Ptr) => set_id_list;
    w_get_hotkey(out: Ptr) => get_hotkey;
    w_set_hotkey(key: u16) => set_hotkey;
    w_get_show(out: Ptr) => get_show;
    w_set_show(show: i32) => set_show;
    w_resolve(hwnd: SPtr, flags: u32) => resolve;
}

plain! { of_a;
    a_get_id_list(out: Ptr) => get_id_list;
    a_set_id_list(pidl: Ptr) => set_id_list;
    a_get_hotkey(out: Ptr) => get_hotkey;
    a_set_hotkey(key: u16) => set_hotkey;
    a_get_show(out: Ptr) => get_show;
    a_set_show(show: i32) => set_show;
    a_resolve(hwnd: SPtr, flags: u32) => resolve;
}

fn get_id_list(o: u64, out: Ptr) -> u32 {
    if wide(out) == 0 {
        return hr::E_POINTER;
    }
    write_ptr(wide(out), 0);
    let mut p = PathBuf::new();
    if units(o, s::PATH).is_empty() || !units(o, s::PATH).iter().all(|&c| p.push(c)) {
        return hr::S_FALSE;
    }
    match idl::of_path(p) {
        Ok(list) => {
            // The caller's, for `ILFree`/`CoTaskMemFree`.
            write_ptr(wide(out), list.into_raw());
            hr::S_OK
        }
        Err(e) => e,
    }
}

fn set_id_list(o: u64, pidl: Ptr) -> u32 {
    let mut p = PathBuf::new();
    if wide(pidl) == 0 || !idl::path_of(wide(pidl), &mut p) {
        return hr::E_INVALIDARG;
    }
    set_path(o, terminated(&mut p))
}

fn get_hotkey(o: u64, out: Ptr) -> u32 {
    GuestPtr::<u16>::new(wide(out)).write(field!(link(o), ShellLink.hot_key).read() as u16);
    hr::S_OK
}

fn set_hotkey(o: u64, key: u16) -> u32 {
    field!(link(o), ShellLink.hot_key).write(u32::from(key));
    dirty(o, true);
    hr::S_OK
}

fn get_show(o: u64, out: Ptr) -> u32 {
    GuestPtr::<u32>::new(wide(out)).write(field!(link(o), ShellLink.show).read());
    hr::S_OK
}

fn set_show(o: u64, show: i32) -> u32 {
    field!(link(o), ShellLink.show).write(show as u32);
    dirty(o, true);
    hr::S_OK
}

/// The target is there or it is not: a moved one is not looked for.
fn resolve(o: u64, _hwnd: SPtr, _flags: u32) -> u32 {
    let path = string(o, s::PATH);
    if path == 0 || k::GetFileAttributesW(path) != crate::INVALID_FILE_ATTRIBUTES { hr::S_OK } else { last_hr() }
}

extern "system" fn w_get_icon(this: Ptr, out: Ptr, cap: i32, index: Ptr) -> u32 {
    GuestPtr::<i32>::new(wide(index)).write(field!(link(of_w(this)), ShellLink.icon_index).read());
    copy_out(units(of_w(this), s::ICON), wide(out), cap)
}

extern "system" fn w_set_icon(this: Ptr, path: Ptr, index: i32) -> u32 {
    field!(link(of_w(this)), ShellLink.icon_index).write(index);
    put(of_w(this), s::ICON, wide(path))
}

extern "system" fn a_get_icon(this: Ptr, out: Ptr, cap: i32, index: Ptr) -> u32 {
    GuestPtr::<i32>::new(wide(index)).write(field!(link(of_a(this)), ShellLink.icon_index).read());
    copy_out_a(units(of_a(this), s::ICON), wide(out), cap)
}

extern "system" fn a_set_icon(this: Ptr, path: Ptr, index: i32) -> u32 {
    field!(link(of_a(this)), ShellLink.icon_index).write(index);
    from_ansi(path, |t| put(of_a(this), s::ICON, t))
}

extern "system" fn w_set_relative(this: Ptr, path: Ptr, _reserved: u32) -> u32 {
    put(of_w(this), s::RELATIVE, wide(path))
}

extern "system" fn a_set_relative(this: Ptr, path: Ptr, _reserved: u32) -> u32 {
    from_ansi(path, |t| put(of_a(this), s::RELATIVE, t))
}

extern "system" fn w_set_path(this: Ptr, path: Ptr) -> u32 {
    set_path(of_w(this), wide(path))
}

extern "system" fn a_set_path(this: Ptr, path: Ptr) -> u32 {
    from_ansi(path, |t| set_path(of_a(this), t))
}

extern "system" fn p_get_class_id(_this: Ptr, out: Ptr) -> u32 {
    GuestPtr::new(wide(out)).write(lnk::CLSID);
    hr::S_OK
}

extern "system" fn p_is_dirty(this: Ptr) -> u32 {
    if field!(link(of_p(this)), ShellLink.dirty).read() != 0 { hr::S_OK } else { hr::S_FALSE }
}

extern "system" fn p_load(this: Ptr, file: Ptr, _mode: u32) -> u32 {
    if wide(file) == 0 {
        return hr::E_INVALIDARG;
    }
    load(of_p(this), wide(file)).err().unwrap_or(hr::S_OK)
}

/// NULL saves to the object's own file. The name becomes the object's
/// with `remember`.
extern "system" fn p_save(this: Ptr, file: Ptr, keep: u32) -> u32 {
    let o = of_p(this);
    let own = wide(file) == 0;
    let name = if own { string(o, s::FILE) } else { wide(file) };
    if name == 0 {
        return hr::E_INVALIDARG;
    }
    let raw = units(o, s::RAW);
    let mut properties = [Property { format: lnk::CLSID, id: 0, value: Value::Bool(false) }; PROPERTIES];
    let mut n = 0;
    for (p, e) in properties.iter_mut().zip(entries(o)) {
        *p = to_save(e);
        n += 1;
    }
    let link = Link {
        properties: &properties[..n],
        target: None,
        environment: (!raw.is_empty()).then_some(Str { wide: raw, ansi: &[], exact: false }),
        name: units(o, s::NAME),
        relative_path: units(o, s::RELATIVE),
        working_dir: units(o, s::DIR),
        arguments: units(o, s::ARGS),
        icon_location: units(o, s::ICON),
        icon_index: field!(link(o), ShellLink.icon_index).read(),
        show_command: field!(link(o), ShellLink.show).read(),
        hot_key: field!(link(o), ShellLink.hot_key).read() as u16,
    };
    if let Err(e) = save(units(o, s::PATH), link, name) {
        return e;
    }
    if own {
        dirty(o, false);
    } else if keep != 0 {
        return remember(o, name).err().unwrap_or(hr::S_OK);
    }
    hr::S_OK
}

extern "system" fn p_save_completed(_this: Ptr, _file: Ptr) -> u32 {
    hr::S_OK
}

/// The object's file, or without one S_FALSE and the prompt for one.
extern "system" fn p_get_cur_file(this: Ptr, out: Ptr) -> u32 {
    let file = units(of_p(this), s::FILE);
    let copy = if file.is_empty() {
        CoTaskBlock::from_units("*.lnk".bytes().map(u16::from))
    } else {
        CoTaskBlock::from_units(file.iter().copied())
    };
    let Some(b) = copy else { return hr::E_OUTOFMEMORY };
    // The caller's, for `CoTaskMemFree`.
    write_ptr(wide(out), b.into_raw());
    if file.is_empty() { hr::S_FALSE } else { hr::S_OK }
}

// ------------------------------------------------------------ the properties

fn entry(at: u64) -> GuestPtr<Entry> {
    GuestPtr::new(at)
}

fn property_slot(o: u64, i: usize) -> GuestPtr<u64> {
    field!(link(o), ShellLink.properties).cast::<u64>().add(i)
}

/// The properties' blocks.
fn entries(o: u64) -> impl Iterator<Item = u64> {
    (0..PROPERTIES).map(move |i| property_slot(o, i).read()).take_while(|&e| e != 0)
}

fn free_entry(e: u64) {
    if e != 0 {
        k::PropVariantClear(field!(entry(e), Entry.value).addr());
        drop(CoTaskBlock::from_raw(e));
    }
}

fn clear_properties(o: u64) {
    for i in 0..PROPERTIES {
        free_entry(property_slot(o, i).read());
        property_slot(o, i).write(0);
    }
}

/// The property as it is written to the file.
fn to_save<'a>(e: u64) -> Property<'a> {
    let key = field!(entry(e), Entry.key).read();
    let v = field!(entry(e), Entry.value).read();
    let at = wide(v.value);
    let value = match v.vt {
        vt::LPWSTR => Value::Wide(ptr::units(at, ptr::wcslen(at))),
        vt::CLSID => Value::Clsid(GuestPtr::<Guid>::new(at).read()),
        vt::BOOL => Value::Bool(wide(v.value) as u16 != 0),
        _ => Value::U32(wide(v.value) as u32),
    };
    Property { format: key.fmtid, id: key.pid, value }
}

/// Set property `key` to the `PROPVARIANT` at `value`; an empty one takes
/// the property out. A BSTR is kept as the string these properties have,
/// a signed number as an unsigned one; another type is E_INVALIDARG.
fn set_property(o: u64, key: PropertyKey, value: u64) -> u32 {
    let given = GuestPtr::<PropVariant>::new(value).read();
    let mut same = given;
    match given.vt {
        VT_EMPTY | vt::LPWSTR | vt::BOOL | vt::UI4 | vt::CLSID => {}
        VT_BSTR => same.vt = vt::LPWSTR,
        VT_I4 => same.vt = vt::UI4,
        _ => return hr::E_INVALIDARG,
    }
    if matches!(same.vt, vt::LPWSTR | vt::CLSID) && same.value == 0 {
        return hr::E_INVALIDARG;
    }
    let used = entries(o).count();
    let at = entries(o).position(|e| field!(entry(e), Entry.key).read() == key);
    let new = if same.vt == VT_EMPTY {
        0
    } else {
        let Some(b) = CoTaskBlock::new_zeroed(size_of::<Entry>() as u64) else { return hr::E_OUTOFMEMORY };
        let e = entry(b.addr());
        field!(e, Entry.key).write(key);
        let r = k::PropVariantCopy(field!(e, Entry.value).addr(), addr_of(&mut same));
        if r != hr::S_OK {
            return r;
        }
        b.into_raw()
    };
    match at {
        Some(i) if new != 0 => {
            free_entry(property_slot(o, i).read());
            property_slot(o, i).write(new);
        }
        Some(i) => {
            free_entry(property_slot(o, i).read());
            for j in i..used {
                let next = if j + 1 < PROPERTIES { property_slot(o, j + 1).read() } else { 0 };
                property_slot(o, j).write(next);
            }
        }
        None if new != 0 && used == PROPERTIES => {
            free_entry(new);
            return hr::E_OUTOFMEMORY;
        }
        None => {
            if new != 0 {
                property_slot(o, used).write(new);
            }
        }
    }
    dirty(o, true);
    hr::S_OK
}

/// A property of the file; one of a type [`set_property`] does not take is
/// left out.
fn load_property(o: u64, (format, id, ty, b): lnk::ReadProperty) -> Result<(), u32> {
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
            v.value = terminated(&mut text) as Ptr;
        }
        vt::CLSID => {
            guid = Guid::read_from(b).ok_or(hr::E_FAIL)?;
            v.value = addr_of(&mut guid) as Ptr;
        }
        vt::BOOL | vt::UI4 => v.value = word().ok_or(hr::E_FAIL)? as Ptr,
        _ => return Ok(()),
    }
    match set_property(o, PropertyKey { fmtid: format, pid: id }, addr_of(&mut v)) {
        hr::S_OK => Ok(()),
        e => Err(e),
    }
}

extern "system" fn s_get_count(this: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 {
        return hr::E_POINTER;
    }
    GuestPtr::<u32>::new(wide(out)).write(entries(of_s(this)).count() as u32);
    hr::S_OK
}

extern "system" fn s_get_at(this: Ptr, i: u32, key: Ptr) -> u32 {
    let Some(e) = entries(of_s(this)).nth(i as usize) else { return hr::E_INVALIDARG };
    GuestPtr::new(wide(key)).write(field!(entry(e), Entry.key).read());
    hr::S_OK
}

/// A property the link does not have is S_OK and VT_EMPTY.
extern "system" fn s_get_value(this: Ptr, key: Ptr, out: Ptr) -> u32 {
    if wide(key) == 0 || wide(out) == 0 {
        return hr::E_POINTER;
    }
    let key = GuestPtr::<PropertyKey>::new(wide(key)).read();
    GuestPtr::new(wide(out)).write(PropVariant::default());
    match entries(of_s(this)).find(|&e| field!(entry(e), Entry.key).read() == key) {
        Some(e) => k::PropVariantCopy(wide(out), field!(entry(e), Entry.value).addr()),
        None => hr::S_OK,
    }
}

extern "system" fn s_set_value(this: Ptr, key: Ptr, value: Ptr) -> u32 {
    if wide(key) == 0 || wide(value) == 0 {
        return hr::E_POINTER;
    }
    set_property(of_s(this), GuestPtr::new(wide(key)).read(), wide(value))
}

/// The properties reach the file with `IPersistFile::Save`.
extern "system" fn s_commit(_this: Ptr) -> u32 {
    hr::S_OK
}

// ------------------------------------------------------------ the class

/// A method's address, for a vtable.
macro_rules! f {
    ($f:expr) => {
        $f as *const () as Ptr
    };
}

/// A vtable in COM task memory for the rest of the process, made once; 0
/// without memory.
fn vtable<V: Pod>(slot: &AtomicU64, make: impl FnOnce() -> V) -> u64 {
    let v = slot.load(Ordering::Acquire);
    if v != 0 {
        return v;
    }
    let Some(t) = CoTaskBlock::new(size_of::<V>() as u64) else { return 0 };
    GuestPtr::new(t.addr()).write(make());
    match slot.compare_exchange(0, t.addr(), Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => t.into_raw(),
        Err(other) => other,
    }
}

static LINK_W: AtomicU64 = AtomicU64::new(0);
static LINK_A: AtomicU64 = AtomicU64::new(0);
static PERSIST: AtomicU64 = AtomicU64::new(0);
static STORE: AtomicU64 = AtomicU64::new(0);
static FACTORY_VTBL: AtomicU64 = AtomicU64::new(0);
/// The class factory: one word, its vtable, never freed.
static FACTORY: AtomicU64 = AtomicU64::new(0);

fn link_w_vtbl() -> IShellLinkVtbl {
    IShellLinkVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(w_query_interface),
            add_ref: f!(w_add_ref),
            release: f!(w_release),
        },
        get_path: f!(w_get_path),
        get_id_list: f!(w_get_id_list),
        set_id_list: f!(w_set_id_list),
        get_description: f!(w_get_description),
        set_description: f!(w_set_description),
        get_working_directory: f!(w_get_directory),
        set_working_directory: f!(w_set_directory),
        get_arguments: f!(w_get_arguments),
        set_arguments: f!(w_set_arguments),
        get_hotkey: f!(w_get_hotkey),
        set_hotkey: f!(w_set_hotkey),
        get_show_cmd: f!(w_get_show),
        set_show_cmd: f!(w_set_show),
        get_icon_location: f!(w_get_icon),
        set_icon_location: f!(w_set_icon),
        set_relative_path: f!(w_set_relative),
        resolve: f!(w_resolve),
        set_path: f!(w_set_path),
    }
}

fn link_a_vtbl() -> IShellLinkVtbl {
    IShellLinkVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(a_query_interface),
            add_ref: f!(a_add_ref),
            release: f!(a_release),
        },
        get_path: f!(a_get_path),
        get_id_list: f!(a_get_id_list),
        set_id_list: f!(a_set_id_list),
        get_description: f!(a_get_description),
        set_description: f!(a_set_description),
        get_working_directory: f!(a_get_directory),
        set_working_directory: f!(a_set_directory),
        get_arguments: f!(a_get_arguments),
        set_arguments: f!(a_set_arguments),
        get_hotkey: f!(a_get_hotkey),
        set_hotkey: f!(a_set_hotkey),
        get_show_cmd: f!(a_get_show),
        set_show_cmd: f!(a_set_show),
        get_icon_location: f!(a_get_icon),
        set_icon_location: f!(a_set_icon),
        set_relative_path: f!(a_set_relative),
        resolve: f!(a_resolve),
        set_path: f!(a_set_path),
    }
}

fn persist_vtbl() -> IPersistFileVtbl {
    IPersistFileVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(p_query_interface),
            add_ref: f!(p_add_ref),
            release: f!(p_release),
        },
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
        unknown: IUnknownVtbl {
            query_interface: f!(s_query_interface),
            add_ref: f!(s_add_ref),
            release: f!(s_release),
        },
        get_count: f!(s_get_count),
        get_at: f!(s_get_at),
        get_value: f!(s_get_value),
        set_value: f!(s_set_value),
        commit: f!(s_commit),
    }
}

/// A new, empty link with one reference, the caller's; 0 without memory.
fn new_link() -> u64 {
    let (w, a, p) = (vtable(&LINK_W, link_w_vtbl), vtable(&LINK_A, link_a_vtbl), vtable(&PERSIST, persist_vtbl));
    let store = vtable(&STORE, store_vtbl);
    let Some(b) = CoTaskBlock::new_zeroed(size_of::<ShellLink>() as u64) else { return 0 };
    if w == 0 || a == 0 || p == 0 || store == 0 {
        return 0;
    }
    // The rest of the zeroed block is a link with nothing set.
    let o = link(b.addr());
    field!(o, ShellLink.link_w).write(w);
    field!(o, ShellLink.link_a).write(a);
    field!(o, ShellLink.persist).write(p);
    field!(o, ShellLink.store).write(store);
    field!(o, ShellLink.refs).write(1);
    field!(o, ShellLink.show).write(lnk::SW_SHOWNORMAL);
    b.into_raw()
}

extern "system" fn cf_query_interface(this: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 || wide(iid) == 0 {
        return hr::E_POINTER;
    }
    let known = matches!(GuestPtr::<Guid>::new(wide(iid)).read(), IID_IUNKNOWN | IID_ICLASSFACTORY);
    write_ptr(wide(out), if known { wide(this) } else { 0 });
    if known { hr::S_OK } else { E_NOINTERFACE }
}

extern "system" fn cf_add_ref(_this: Ptr) -> u32 {
    2
}

extern "system" fn cf_release(_this: Ptr) -> u32 {
    1
}

extern "system" fn cf_create_instance(_this: Ptr, outer: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 {
        return hr::E_POINTER;
    }
    write_ptr(wide(out), 0);
    if wide(outer) != 0 {
        return CLASS_E_NOAGGREGATION;
    }
    let o = new_link();
    if o == 0 {
        return hr::E_OUTOFMEMORY;
    }
    let r = query(o, wide(iid), wide(out));
    release(o);
    r
}

extern "system" fn cf_lock_server(_this: Ptr, _lock: u32) -> u32 {
    hr::S_OK
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: the factory of
/// `CLSID_ShellLink`, shell32's one class here.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    if wide(out) == 0 || wide(clsid) == 0 {
        return hr::E_INVALIDARG;
    }
    write_ptr(wide(out), 0);
    if GuestPtr::<Guid>::new(wide(clsid)).read() != lnk::CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let v = vtable(&FACTORY_VTBL, || IClassFactoryVtbl {
        unknown: IUnknownVtbl {
            query_interface: f!(cf_query_interface),
            add_ref: f!(cf_add_ref),
            release: f!(cf_release),
        },
        create_instance: f!(cf_create_instance),
        lock_server: f!(cf_lock_server),
    });
    if v == 0 {
        return hr::E_OUTOFMEMORY;
    }
    FACTORY.store(v, Ordering::Release);
    cf_query_interface(FACTORY.as_ptr() as Ptr, iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`: S_FALSE, always (as comdlg32's, D760).
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    hr::S_FALSE
}

/// A link file loaded for ShellExecute, released when dropped.
pub(crate) struct Loaded(u64);

impl Drop for Loaded {
    fn drop(&mut self) {
        release(self.0);
    }
}

impl Loaded {
    pub(crate) fn open(path: u64) -> Option<Loaded> {
        let o = new_link();
        if o == 0 {
            return None;
        }
        let l = Loaded(o);
        load(o, path).is_ok().then_some(l)
    }

    /// The target, the arguments and the working directory, 0 for none.
    pub(crate) fn strings(&self) -> [u64; 3] {
        [s::PATH, s::ARGS, s::DIR].map(|i| string(self.0, i))
    }

    pub(crate) fn show(&self) -> i32 {
        field!(link(self.0), ShellLink.show).read() as i32
    }
}
