//! `SHGetFileInfoW` and `SHGetFileInfoA` (D1136): a file's display name,
//! type name and shell attributes. minwine has no system image list and
//! gives no icon: the forms that ask for one (`SHGFI_ICON`,
//! `SHGFI_SYSICONINDEX`, `SHGFI_ICONLOCATION`) and `SHGFI_EXETYPE` return 0,
//! as Windows' do when they fail.

use core::mem::size_of;

use guest_common::field;
use shell::known::{self, PathBuf};
use shell::text::{BACKSLASH, DOT};

use crate::handle::{HIcon, HKEY_CLASSES_ROOT};
use crate::idl::Pidl;
use crate::imports as k;
use crate::ptr::{GuestPtr, GuestSlice, start_of_mut};
use crate::{ansi_out, read_wide, terminated};

nt_types::abi_struct! {
    #[layout(size = 696, x86 = 692, no_padding)]
    /// `SHFILEINFOW`.
    #[repr(C)]
    pub struct FileInfoW {
        icon: HIcon = 0 | 0,
        icon_index: i32 = 8 | 4,
        attributes: u32 = 12 | 8,
        display_name: [u16; 260] = 16 | 12,
        type_name: [u16; 80] = 536 | 532,
    }
}

nt_types::abi_struct! {
    #[layout(size = 360, x86 = 352, no_padding)]
    /// `SHFILEINFOA`.
    #[repr(C)]
    pub struct FileInfoA {
        icon: HIcon = 0 | 0,
        icon_index: i32 = 8 | 4,
        attributes: u32 = 12 | 8,
        display_name: [u8; 260] = 16 | 12,
        type_name: [u8; 80] = 276 | 272,
        pad: [u8; nt_types::pick(4, 0)] = 356 | 352,
    }
}

const SHGFI_ICON: u32 = 0x100;
const SHGFI_DISPLAYNAME: u32 = 0x200;
const SHGFI_TYPENAME: u32 = 0x400;
const SHGFI_ATTRIBUTES: u32 = 0x800;
const SHGFI_ICONLOCATION: u32 = 0x1000;
const SHGFI_EXETYPE: u32 = 0x2000;
const SHGFI_SYSICONINDEX: u32 = 0x4000;
const SHGFI_PIDL: u32 = 0x8;
const SHGFI_USEFILEATTRIBUTES: u32 = 0x10;
const SHGFI_ATTR_SPECIFIED: u32 = 0x2_0000;

const FILE_ATTRIBUTE_READONLY: u32 = 1;
pub(crate) const FILE_ATTRIBUTE_HIDDEN: u32 = 2;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const RRF_RT_REG_SZ: u32 = 2;

/// `SFGAO_CANCOPY`, `CANMOVE`, `CANLINK`, `CANRENAME`, `CANDELETE` and
/// `FILESYSTEM`: what every file-system item has; then a folder's
/// `FILESYSANCESTOR`, `FOLDER`, `STORAGE` and `STORAGEANCESTOR`, and a
/// file's `STREAM`.
const SFGAO_ITEM: u32 = 0x4000_0037;
const SFGAO_DIRECTORY: u32 = 0x3080_0008;
const SFGAO_STREAM: u32 = 0x0040_0000;
const SFGAO_READONLY: u32 = 0x0004_0000;
const SFGAO_HIDDEN: u32 = 0x0008_0000;

fn shell_attributes(a: u32) -> u32 {
    let mut s = SFGAO_ITEM | if a & FILE_ATTRIBUTE_DIRECTORY != 0 { SFGAO_DIRECTORY } else { SFGAO_STREAM };
    if a & FILE_ATTRIBUTE_READONLY != 0 {
        s |= SFGAO_READONLY;
    }
    if a & FILE_ATTRIBUTE_HIDDEN != 0 {
        s |= SFGAO_HIDDEN;
    }
    s
}

/// The default value of `HKEY_CLASSES_ROOT\key`, into `out`.
fn class_default(key: &mut PathBuf, out: &mut PathBuf) -> bool {
    let mut size = (2 * (known::PATH_UNITS - 1)) as u32;
    let to = GuestPtr::of(&mut out.u).cast();
    let (name, ty) = (GuestPtr::null(), GuestPtr::null());
    let r = k::RegGetValueW(HKEY_CLASSES_ROOT, terminated(key), name, RRF_RT_REG_SZ, ty, to, GuestPtr::of(&mut size));
    out.len = 0;
    if r == 0 {
        out.len = out.u.iter().position(|&c| c == 0).unwrap_or(0);
    }
    out.len > 0
}

/// The type name: the registry's description of the extension's class, else
/// [`shell::fileop::type_name`].
fn type_name(name: &[u16], directory: bool, out: &mut PathBuf) {
    if let Some(dot) = name.iter().rposition(|&c| c == DOT).filter(|_| !directory) {
        let (mut ext, mut class) = (PathBuf::new(), PathBuf::new());
        if name[dot..].iter().all(|&c| ext.push(c))
            && class_default(&mut ext, &mut class)
            && class_default(&mut class, out)
        {
            return;
        }
    }
    shell::fileop::type_name(name, directory, out);
}

/// `src` cut to a field of `n` units with its NUL.
fn cut(src: &mut PathBuf, n: usize) -> &[u16] {
    let n = src.len.min(n - 1);
    src.u[n] = 0;
    &src.u[..=n]
}

/// What `flags` asks about `path`: the item's attributes, display name and
/// type name; `None` when there is nothing to say.
struct Info {
    attributes: u32,
    display: PathBuf,
    kind: PathBuf,
}

/// What the caller names the item by.
enum Named {
    Wide(GuestPtr<u16>),
    Ansi(GuestPtr<u8>),
    /// `SHGFI_PIDL`.
    List(Pidl),
}

fn info(item: Named, attributes: u32, flags: u32, sized: bool) -> Option<Info> {
    if flags & (SHGFI_ICON | SHGFI_ICONLOCATION | SHGFI_EXETYPE | SHGFI_SYSICONINDEX) != 0 || !sized {
        return None;
    }
    let mut name = PathBuf::new();
    let read = match item {
        Named::List(list) => list.path(&mut name),
        Named::Wide(path) => !path.is_null() && read_wide(path, &mut name),
        Named::Ansi(path) if path.is_null() => false,
        Named::Ansi(path) => {
            let n = k::MultiByteToWideChar(0, 0, path, -1, start_of_mut(&mut name.u), (known::PATH_UNITS - 1) as i32);
            name.len = (n.max(1) - 1) as usize;
            true
        }
    };
    if !read {
        return None;
    }
    // Attributes the caller vouches for are not checked on the disk.
    let given = flags & SHGFI_USEFILEATTRIBUTES != 0 && flags & SHGFI_PIDL == 0;
    let a = if given { attributes } else { k::GetFileAttributesW(terminated(&mut name)) };
    if name.len == 0 || (!given && a == INVALID_FILE_ATTRIBUTES) {
        return None;
    }
    while name.len > 3 && name.u[name.len - 1] == BACKSLASH {
        name.len -= 1;
    }
    let at = name.units()[..name.len - 1].iter().rposition(|&c| c == BACKSLASH).map_or(0, |i| i + 1);
    let mut r = Info { attributes: shell_attributes(a), display: PathBuf::new(), kind: PathBuf::new() };
    let _ = name.units()[at..].iter().all(|&c| r.display.push(c));
    type_name(&name.units()[at..], a & FILE_ATTRIBUTE_DIRECTORY != 0, &mut r.kind);
    Some(r)
}

/// `s` with its NUL into the field `to`, cut to fit.
fn put(to: GuestSlice<u16>, s: &mut PathBuf) {
    let s = cut(s, to.len());
    GuestSlice::new(to.ptr(), s.len()).copy_from(s);
}

/// [`put`] in the process code page.
fn put_ansi(to: GuestSlice<u8>, s: &mut PathBuf) {
    cut(s, to.len());
    if !ansi_out(start_of_mut(&mut s.u), to.ptr(), to.len()) {
        to.set(0, 0);
    }
}

/// `DWORD_PTR SHGetFileInfoW(LPCWSTR pszPath, DWORD dwFileAttributes,
/// SHFILEINFOW *psfi, UINT cbFileInfo, UINT uFlags)`: nonzero on success.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetFileInfoW(
    path: GuestPtr<u16>,
    attributes: u32,
    out: GuestPtr<FileInfoW>,
    size: u32,
    flags: u32,
) -> u64 {
    let sized = size as usize >= size_of::<FileInfoW>() && !out.is_null();
    let item = if flags & SHGFI_PIDL != 0 { Named::List(Pidl::of(path)) } else { Named::Wide(path) };
    let Some(mut i) = info(item, attributes, flags, sized) else { return 0 };
    if flags & SHGFI_ATTRIBUTES != 0 {
        let f = field!(out, FileInfoW.attributes);
        let mask = if flags & SHGFI_ATTR_SPECIFIED != 0 { f.read() } else { u32::MAX };
        f.write(i.attributes & mask);
    }
    if flags & SHGFI_DISPLAYNAME != 0 {
        put(field!(out, FileInfoW.display_name).into(), &mut i.display);
    }
    if flags & SHGFI_TYPENAME != 0 {
        put(field!(out, FileInfoW.type_name).into(), &mut i.kind);
    }
    1
}

/// `DWORD_PTR SHGetFileInfoA(...)`: as `W`, in the process code page.
#[unsafe(no_mangle)]
pub extern "system" fn SHGetFileInfoA(
    path: GuestPtr<u8>,
    attributes: u32,
    out: GuestPtr<FileInfoA>,
    size: u32,
    flags: u32,
) -> u64 {
    let sized = size as usize >= size_of::<FileInfoA>() && !out.is_null();
    let item = if flags & SHGFI_PIDL != 0 { Named::List(Pidl::of(path)) } else { Named::Ansi(path) };
    let Some(mut i) = info(item, attributes, flags, sized) else { return 0 };
    if flags & SHGFI_ATTRIBUTES != 0 {
        let f = field!(out, FileInfoA.attributes);
        let mask = if flags & SHGFI_ATTR_SPECIFIED != 0 { f.read() } else { u32::MAX };
        f.write(i.attributes & mask);
    }
    if flags & SHGFI_DISPLAYNAME != 0 {
        put_ansi(field!(out, FileInfoA.display_name).into(), &mut i.display);
    }
    if flags & SHGFI_TYPENAME != 0 {
        put_ansi(field!(out, FileInfoA.type_name).into(), &mut i.kind);
    }
    1
}
