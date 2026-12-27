//! `SHAddToRecentDocs` (D748): a shell link ([MS-SHLLINK]) to the item in
//! the user's Recent folder, or, for a NULL `pv`, the folder's links
//! deleted. The link's bytes are `shell::lnk`'s and [`crate::link`] writes
//! the file; this module finds the path, the folder and the name. The Jump List Windows also updates is not kept
//! (`limit jump-list`).

use guest_common::field;
use nt_types::abi::{Plain, ShardAppIdInfo, ShellLinkHeader, Win32FileAttributeData, Win32FindDataW};
use shell::known::{self, PathBuf, kf};
use shell::lnk::{self, Link};
use shell::text::BACKSLASH;

use crate::com::IShellItem;
use crate::handle::{HKEY_CLASSES_ROOT, Handle, Owned, Search};
use crate::idl::{Pidl, ShellItem};
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::{User, Z, read_wide, resolve, terminated, z};

const SHARD_PIDL: u32 = 1;
const SHARD_PATHA: u32 = 2;
const SHARD_PATHW: u32 = 3;
const SHARD_APPIDINFO: u32 = 4;
const SHARD_APPIDINFOIDLIST: u32 = 5;
const SHARD_SHELLITEM: u32 = 8;

const CP_ACP: u32 = 0;
const CP_UTF8: u32 = 65001;
const GET_FILE_EX_INFO_STANDARD: u32 = 0;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const GENERIC_READ: u32 = 0x8000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const RRF_RT_REG_SZ: u32 = 0x02;
const RRF_RT_REG_BINARY: u32 = 0x08;
const RRF_RT_REG_DWORD: u32 = 0x10;
/// `FTA_NoRecentDocs` (`FILETYPEATTRIBUTEFLAGS`, shlwapi.h).
const FTA_NO_RECENT_DOCS: u32 = 0x0010_0000;
/// `FOLDERID_Recent` {AE50C081-EBD2-438A-8655-8A092E34987A}.
const FOLDERID_RECENT: known::Guid =
    known::guid(0xAE50_C081, 0xEBD2, 0x438A, [0x86, 0x55, 0x8A, 0x09, 0x2E, 0x34, 0x98, 0x7A]);

/// What `SHAddToRecentDocs`' `pv` points to: one of several things, as the
/// flags say.
pub enum RecentItem {}

/// `void SHAddToRecentDocs(UINT uFlags, LPCVOID pv)` (D748).
#[unsafe(no_mangle)]
pub extern "system" fn SHAddToRecentDocs(flags: u32, pv: GuestPtr<RecentItem>) {
    // The function reports nothing: the caller's last error is kept.
    let saved = k::GetLastError();
    if pv.is_null() {
        clear();
    } else {
        let mut path = PathBuf::new();
        if path_of(flags, pv, &mut path) {
            add(&mut path);
        }
    }
    k::SetLastError(saved);
}

/// The file-system path `pv` names in form `flags` (D748 §1); false for
/// the forms that add nothing to the Recent folder.
fn path_of(flags: u32, pv: GuestPtr<RecentItem>, out: &mut PathBuf) -> bool {
    // A program's own item is not read.
    let item_path =
        |item: GuestPtr<IShellItem>, out: &mut PathBuf| ShellItem::of(item).is_some_and(|item| item.list().path(out));
    let app = pv.cast::<ShardAppIdInfo>();
    let app_item = || GuestPtr::<IShellItem>::new(nt_types::wide(field!(app, ShardAppIdInfo.item).read()));
    match flags {
        SHARD_PATHW => read_wide(pv.cast(), out),
        SHARD_PATHA => {
            let cap = (known::PATH_UNITS - 1) as i32;
            let n = k::MultiByteToWideChar(CP_ACP, 0, pv.cast(), -1, start_of_mut(&mut out.u), cap);
            out.len = (n as usize).saturating_sub(1);
            n > 0
        }
        SHARD_PIDL => Pidl::of(pv).path(out),
        SHARD_APPIDINFOIDLIST => {
            let pidl = Pidl::of(app_item());
            !pidl.is_null() && pidl.path(out)
        }
        SHARD_SHELLITEM => item_path(pv.cast(), out),
        SHARD_APPIDINFO => item_path(app_item(), out),
        // SHARD_LINK and SHARD_APPIDINFOLINK: "not added to the Recent
        // folder" (Learn); anything else: nothing.
        _ => false,
    }
}

/// The Recent folder, created if missing (`create`), into `out`.
fn recent_folder(create: bool, out: &mut PathBuf) -> bool {
    let Some(i) = known::by_id(&FOLDERID_RECENT) else { return false };
    let flags = if create { kf::CREATE } else { 0 };
    resolve(i, flags, User::Current, out).is_ok()
}

/// `folder\name` into `out`.
fn join(folder: &PathBuf, name: &[u16], out: &mut PathBuf) -> bool {
    out.clear();
    folder.units().iter().all(|&c| out.push(c)) && out.push(BACKSLASH) && name.iter().all(|&c| out.push(c))
}

/// Add the link for `path` (D748 §2 to §5).
fn add(path: &mut PathBuf) {
    let mut full = PathBuf::new();
    let cap = (known::PATH_UNITS - 1) as u32;
    let n = k::GetFullPathNameW(terminated(path), cap, start_of_mut(&mut full.u), GuestPtr::null()) as usize;
    if n == 0 || n >= cap as usize {
        return;
    }
    full.len = n;
    let Some(t) = lnk::target_path(full.units()) else { return };
    full.len = t.len();
    let mut data = Win32FileAttributeData::default();
    if k::GetFileAttributesExW(terminated(&mut full), GET_FILE_EX_INFO_STANDARD, GuestPtr::of(&mut data)) == 0 {
        return;
    }
    let dir = data.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
    if !dir && (lnk::is_exe(full.units()) || no_recent_docs(full.units())) {
        return;
    }
    let mut name = PathBuf::new();
    let mut folder = PathBuf::new();
    let mut link = PathBuf::new();
    if !lnk::link_name(full.units(), &mut name)
        || !recent_folder(true, &mut folder)
        || !join(&folder, name.units(), &mut link)
    {
        return;
    }
    let dir = lnk::working_dir(full.units()).filter(|w| w.len() <= lnk::MAX_STRING).unwrap_or(&[]);
    // The function reports nothing, a file not written included.
    let _ = crate::link::save(full.units(), Link { working_dir: dir, ..Link::EMPTY }, terminated(&mut link));
}

/// The UTF-16 units `src` in the process code page at `dst` (room for `cap`
/// bytes): the bytes written and whether every character was representable
/// (`None` if the conversion failed).
pub(crate) fn to_ansi(src: &[u16], dst: GuestPtr<u8>, cap: usize) -> Option<(usize, bool)> {
    if src.is_empty() {
        return Some((0, true));
    }
    // UTF-8 takes no used-default flag; it represents every character.
    let utf8 = k::GetACP() == CP_UTF8;
    let mut used = 0u32;
    let used_at = if utf8 { GuestPtr::null() } else { GuestPtr::of(&mut used) };
    let (from, n) = (start_of(src), src.len() as i32);
    let r = k::WideCharToMultiByte(CP_ACP, 0, from, n, dst, cap as i32, GuestPtr::null(), used_at);
    (r > 0).then_some((r as usize, used == 0))
}

/// Does the target's file type set `FTA_NoRecentDocs` in its `EditFlags`
/// (the extension's key, then its ProgID's; D748 §2)?
fn no_recent_docs(path: &[u16]) -> bool {
    let ext = lnk::extension(path);
    if ext.len() < 2 {
        return false;
    }
    let mut key = Z::of(&[ext]);
    if edit_flags(&mut key) & FTA_NO_RECENT_DOCS != 0 {
        return true;
    }
    // The extension's default value names its ProgID.
    let mut progid = [0u16; 256];
    let mut size = (2 * progid.len()) as u32;
    let r = k::RegGetValueW(
        HKEY_CLASSES_ROOT,
        key.ptr(),
        GuestPtr::null(),
        RRF_RT_REG_SZ,
        GuestPtr::null(),
        GuestPtr::of(&mut progid).cast(),
        GuestPtr::of(&mut size),
    );
    let n = progid.iter().position(|&c| c == 0).unwrap_or(0);
    if r != 0 || n == 0 {
        return false;
    }
    edit_flags(&mut Z::of(&[&progid[..n]])) & FTA_NO_RECENT_DOCS != 0
}

/// `HKCR\<key>`'s `EditFlags`: a `REG_DWORD`, or the first four bytes of
/// a `REG_BINARY`; 0 when absent.
fn edit_flags(key: &mut Z) -> u32 {
    let mut name = z("EditFlags");
    let mut v = [0u32; 4];
    let mut size = size_of::<[u32; 4]>() as u32;
    let r = k::RegGetValueW(
        HKEY_CLASSES_ROOT,
        key.ptr(),
        name.ptr(),
        RRF_RT_REG_DWORD | RRF_RT_REG_BINARY,
        GuestPtr::null(),
        GuestPtr::of(&mut v).cast(),
        GuestPtr::of(&mut size),
    );
    if r == 0 && size >= 4 { v[0] } else { 0 }
}

/// Delete the shell links directly in the Recent folder (D748 §6).
fn clear() {
    let mut folder = PathBuf::new();
    if !recent_folder(false, &mut folder) {
        return;
    }
    let mut pattern = PathBuf::new();
    if !join(&folder, &[u16::from(b'*')], &mut pattern) {
        return;
    }
    let mut found = Win32FindDataW::default();
    let Some(search) = Search::first(terminated(&mut pattern), &mut found) else { return };
    loop {
        let n = found.file_name.iter().position(|&c| c == 0).unwrap_or(0);
        let name = &found.file_name[..n];
        let mut file = PathBuf::new();
        if found.file_attributes & FILE_ATTRIBUTE_DIRECTORY == 0
            && lnk::has_lnk_suffix(name)
            && join(&folder, name, &mut file)
            && is_link_file(&mut file)
        {
            k::DeleteFileW(terminated(&mut file));
        }
        if !search.next(&mut found) {
            break;
        }
    }
}

/// Does the file at `path` start with a `ShellLinkHeader`?
fn is_link_file(path: &mut PathBuf) -> bool {
    let (security, template) = (GuestPtr::null(), Handle::NULL);
    let h = k::CreateFileW(terminated(path), GENERIC_READ, FILE_SHARE_READ, security, OPEN_EXISTING, 0, template);
    let Some(file) = Owned::file(h) else { return false };
    let mut head = [0u8; ShellLinkHeader::SIZE];
    let mut done = 0u32;
    let (to, size) = (start_of_mut(&mut head), head.len() as u32);
    let read = k::ReadFile(file.handle(), to, size, GuestPtr::of(&mut done), 0) != 0 && done == size;
    read && lnk::is_shell_link(&head)
}
