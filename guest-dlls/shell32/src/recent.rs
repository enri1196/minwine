//! `SHAddToRecentDocs` (D748): a shell link ([MS-SHLLINK]) to the item in
//! the user's Recent folder, or, for a NULL `pv`, the folder's links
//! deleted. The link's bytes are `shell::lnk`'s; this module finds the
//! path, the target's attributes and volume, the folder and the name, and
//! writes the file. The Jump List Windows also updates is not kept
//! (`limit jump-list`).

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of};
use nt_types::abi::{Plain, ShardAppIdInfo, ShellLinkHeader, Win32FileAttributeData, Win32FindDataW};
use shell::known::{self, PathBuf, kf};
use shell::lnk::{self, Str, Target, Volume};
use shell::text::BACKSLASH;

use crate::imports::{self as k, VirtualRegion};
use crate::{User, Z, idl, read_wide, resolve, terminated, z};
use nt_types::Ptr;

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
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;
const HKCR: u64 = 0xFFFF_FFFF_8000_0000;
const RRF_RT_REG_SZ: u32 = 0x02;
const RRF_RT_REG_BINARY: u32 = 0x08;
const RRF_RT_REG_DWORD: u32 = 0x10;
/// `FTA_NoRecentDocs` (`FILETYPEATTRIBUTEFLAGS`, shlwapi.h).
const FTA_NO_RECENT_DOCS: u32 = 0x0010_0000;
/// `FOLDERID_Recent` {AE50C081-EBD2-438A-8655-8A092E34987A}.
const FOLDERID_RECENT: known::Guid =
    known::guid(0xAE50_C081, 0xEBD2, 0x438A, [0x86, 0x55, 0x8A, 0x09, 0x2E, 0x34, 0x98, 0x7A]);
/// Room for a volume label (`MAX_PATH + 1`, Learn's `GetVolumeInformationW`).
const LABEL_UNITS: usize = 261;

/// `void SHAddToRecentDocs(UINT uFlags, LPCVOID pv)` (D748).
#[unsafe(no_mangle)]
pub extern "system" fn SHAddToRecentDocs(flags: u32, pv: Ptr) {
    let pv = nt_types::wide(pv);
    // The function reports nothing: the caller's last error is kept.
    let saved = k::GetLastError();
    if pv == 0 {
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
fn path_of(flags: u32, pv: u64, out: &mut PathBuf) -> bool {
    match flags {
        SHARD_PATHW => read_wide(pv, out),
        SHARD_PATHA => {
            let cap = (known::PATH_UNITS - 1) as i32;
            let n = k::MultiByteToWideChar(CP_ACP, 0, pv, -1, addr_of(&mut out.u), cap);
            out.len = (n as usize).saturating_sub(1);
            n > 0
        }
        SHARD_PIDL => idl::path_of(pv, out),
        SHARD_APPIDINFOIDLIST => {
            let pidl = field!(GuestPtr::<ShardAppIdInfo>::new(pv), ShardAppIdInfo.item).read();
            pidl != 0 && idl::path_of(nt_types::wide(pidl), out)
        }
        SHARD_SHELLITEM => idl::item_path(pv, out),
        SHARD_APPIDINFO => {
            idl::item_path(nt_types::wide(field!(GuestPtr::<ShardAppIdInfo>::new(pv), ShardAppIdInfo.item).read()), out)
        }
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
    let n = k::GetFullPathNameW(terminated(path), cap, addr_of(&mut full.u), 0) as usize;
    if n == 0 || n >= cap as usize {
        return;
    }
    full.len = n;
    let Some(t) = lnk::target_path(full.units()) else { return };
    full.len = t.len();
    let mut data = Win32FileAttributeData::default();
    if k::GetFileAttributesExW(terminated(&mut full), GET_FILE_EX_INFO_STANDARD, addr_of(&mut data)) == 0 {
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
    // The volume: the drive root's type, serial and label.
    let mut root = Z::of(&[&full.units()[..3]]);
    let mut label = [0u16; LABEL_UNITS];
    let mut serial = 0u32;
    if k::GetVolumeInformationW(root.ptr(), addr_of(&mut label), LABEL_UNITS as u32, addr_of(&mut serial), 0, 0, 0, 0)
        == 0
    {
        label[0] = 0;
    }
    let drive_type = k::GetDriveTypeW(root.ptr());
    let label_len = label.iter().position(|&c| c == 0).unwrap_or(0);
    // The path and the label in the code page, in one scratch region.
    let path_ansi_max = 3 * full.len + 1;
    let Ok(mut scratch) = VirtualRegion::commit((path_ansi_max + 3 * label_len + 1) as u64) else { return };
    let base = scratch.addr();
    let Some((path_n, path_exact)) = to_ansi(addr_of(&mut full.u), full.len, base, path_ansi_max) else { return };
    let label_at = base + path_ansi_max as u64;
    let Some((label_n, label_exact)) = to_ansi(addr_of(&mut label), label_len, label_at, 3 * label_len + 1) else {
        return;
    };
    let bytes = scratch.as_mut_bytes();
    let (path_ansi, rest) = bytes.split_at(path_ansi_max);
    let target = Target {
        path: Str { wide: full.units(), ansi: &path_ansi[..path_n], exact: path_exact },
        attributes: data.file_attributes,
        creation: data.creation_time.ticks(),
        access: data.last_access_time.ticks(),
        write: data.last_write_time.ticks(),
        size: (u64::from(data.file_size_high) << 32) | u64::from(data.file_size_low),
        volume: Volume {
            drive_type,
            serial,
            label: Str { wide: &label[..label_len], ansi: &rest[..label_n], exact: label_exact },
        },
    };
    let Some(size) = lnk::size_of(&target) else { return };
    let Ok(mut out) = VirtualRegion::commit(size as u64) else { return };
    if lnk::write(&target, out.as_mut_bytes()) != Some(size) {
        return;
    }
    write_file(&mut link, out.addr(), size as u32);
}

/// The `n` UTF-16 units at `src` in the process code page at `dst` (room
/// for `cap` bytes): the bytes written and whether every character was
/// representable (`None` if the conversion failed).
fn to_ansi(src: u64, n: usize, dst: u64, cap: usize) -> Option<(usize, bool)> {
    if n == 0 {
        return Some((0, true));
    }
    // UTF-8 takes no used-default flag; it represents every character.
    let utf8 = k::GetACP() == CP_UTF8;
    let mut used = 0u32;
    let used_at = if utf8 { 0 } else { addr_of(&mut used) };
    let r = k::WideCharToMultiByte(CP_ACP, 0, src, n as i32, dst, cap as i32, 0, used_at);
    (r > 0).then_some((r as usize, used == 0))
}

/// Write `len` bytes at `data` to the file `path`, replacing it; a file
/// left partly written is deleted (D748 §5).
fn write_file(path: &mut PathBuf, data: u64, len: u32) {
    let name = terminated(path);
    let h = k::CreateFileW(name, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
    if h == INVALID_HANDLE_VALUE {
        return;
    }
    let mut done = 0u32;
    let ok = k::WriteFile(h, data, len, addr_of(&mut done), 0) != 0 && done == len;
    k::CloseHandle(h);
    if !ok {
        k::DeleteFileW(name);
    }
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
    let r = k::RegGetValueW(HKCR, key.ptr(), 0, RRF_RT_REG_SZ, 0, addr_of(&mut progid), addr_of(&mut size));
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
        HKCR,
        key.ptr(),
        name.ptr(),
        RRF_RT_REG_DWORD | RRF_RT_REG_BINARY,
        0,
        addr_of(&mut v),
        addr_of(&mut size),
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
    let h = k::FindFirstFileW(terminated(&mut pattern), addr_of(&mut found));
    if h == INVALID_HANDLE_VALUE {
        return;
    }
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
        if k::FindNextFileW(h, addr_of(&mut found)) == 0 {
            break;
        }
    }
    k::FindClose(h);
}

/// Does the file at `path` start with a `ShellLinkHeader`?
fn is_link_file(path: &mut PathBuf) -> bool {
    let h = k::CreateFileW(terminated(path), GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut head = [0u8; ShellLinkHeader::SIZE];
    let mut done = 0u32;
    let ok = k::ReadFile(h, addr_of(&mut head), head.len() as u32, addr_of(&mut done), 0) != 0
        && done as usize == head.len();
    k::CloseHandle(h);
    ok && lnk::is_shell_link(&head)
}
