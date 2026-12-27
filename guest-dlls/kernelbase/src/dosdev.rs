//! The DOS device names programs define, and the folders where a volume is
//! mounted (M11, D1304): `DefineDosDeviceW`, `QueryDosDevice`, the volumes'
//! find functions, `DeleteVolumeMountPointW` and what the drive functions
//! need of them. The definitions and the list of folders are the prefix's,
//! kept by the NT layer (`minwine_dos_devices`); the host's are not touched.

use alloc::vec::Vec;

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::file::{access as acc, fsctl, options as opt, reparse, share};
use nt_types::volume::op;
use nt_types::{NtStatus, Ptr, SPtr, narrow, wide, wide_s};
use rtl::volume::{self as vol, MountPoint};

use crate::base::{
    self, BuffPtr, INVALID_HANDLE_VALUE, IoStatusBlock, NtPath, TRUE, UnicodeString, bool_of, err, fail,
};
use crate::imports::{self, HeapBlock, ProcessHeap};

/// `DDD_*` (`fileapi.h`).
const RAW_TARGET_PATH: u32 = 1;
const REMOVE_DEFINITION: u32 = 2;
const EXACT_MATCH_ON_REMOVE: u32 = 4;
const NO_BROADCAST_SYSTEM: u32 = 8;

/// `ERROR_NOT_A_REPARSE_POINT`.
pub(crate) const NOT_A_REPARSE_POINT: u32 = 4390;

type Units = Vec<u16, ProcessHeap>;

/// The list the operation `op` gives for `name`, or its status.
fn list(op: u32, name: Option<&[u16]>) -> Result<Units, u32> {
    let mut name = name.map(|n| UnicodeString::counted(BuffPtr::new(n.as_ptr() as u64), n.len()));
    let name = name.as_mut().map_or(0, addr_of);
    let mut n = 256usize;
    loop {
        let mut b = base::zeros::<u16>(n).ok_or(NtStatus::NO_MEMORY.to_raw())?;
        let mut needed = 0u32;
        let s = imports::minwine_dos_devices(op, name, 0, b.as_mut_ptr() as u64, 2 * n as u32, addr_of(&mut needed));
        let units = needed as usize / 2;
        if s == NtStatus::BUFFER_TOO_SMALL.to_raw() && units > n {
            n = units;
            continue;
        }
        if s != 0 {
            return Err(s);
        }
        b.truncate(units);
        return Ok(b);
    }
}

/// The strings of a list.
fn strings(list: &[u16]) -> impl Iterator<Item = &[u16]> + Clone {
    list.split(|&c| c == 0).take_while(|s| !s.is_empty())
}

/// The volume the letter `drive` leads to when a program defined it for a
/// whole one.
pub(crate) fn volume_of_letter(drive: u16) -> Option<u8> {
    let mappings = list(op::QUERY, Some(&[drive, b':'.into()])).ok()?;
    vol::drive_of_target(strings(&mappings).next()?)
}

/// The letters programs defined, as `GetLogicalDrives`' bits.
pub(crate) fn defined_letters() -> u32 {
    let Ok(names) = list(op::NAMES, None) else { return 0 };
    let letter = |n: &[u16]| match *n {
        [d, c] if c == u16::from(b':') => u8::try_from(d).ok().filter(u8::is_ascii_alphabetic),
        _ => None,
    };
    strings(&names).filter_map(letter).fold(0, |m, d| m | 1 << (d.to_ascii_uppercase() - b'A'))
}

/// Did a program define the letter `drive`?
pub(crate) fn is_defined(drive: u16) -> bool {
    let index = u8::try_from(drive).ok().filter(u8::is_ascii_alphabetic).map(|d| d.to_ascii_uppercase() - b'A');
    index.is_some_and(|i| defined_letters() >> i & 1 != 0)
}

/// The mounted folders (`C:\mnt\`), each followed by the letter of the volume
/// mounted there.
fn folders() -> Units {
    list(op::MOUNTS, None).unwrap_or(Vec::new_in(ProcessHeap::new()))
}

fn pairs(list: &[u16]) -> impl Iterator<Item = (&[u16], u8)> {
    strings(list).step_by(2).zip(strings(list).skip(1).step_by(2)).map(|(f, d)| (f, d[0] as u8))
}

fn extend(out: &mut Units, parts: &[&[u16]]) -> Option<()> {
    out.try_reserve(parts.iter().map(|p| p.len()).sum()).ok()?;
    parts.iter().for_each(|p| out.extend_from_slice(p));
    Some(())
}

/// The volume path name of the path (no NUL) `path`, `C:\work\x`: the folder
/// a volume is mounted in that holds it, or the root of its drive.
pub(crate) fn volume_path(path: &[u16]) -> Option<Units> {
    let mut out = Vec::new_in(ProcessHeap::new());
    let folders = folders();
    match vol::mounted_folder(path, pairs(&folders).map(|(f, _)| f)) {
        Some(f) => extend(&mut out, &[f])?,
        None => extend(&mut out, &[&[*path.first()? & !0x20, b':'.into(), b'\\'.into()]])?,
    }
    Some(out)
}

/// The path names of `drive`'s volume, as a list: its letter and the folders
/// where it is mounted. A letter defined for the volume is none of them (native
/// run 52106714478, D1416).
pub(crate) fn path_names(drive: u8) -> Option<Units> {
    let mut out = Vec::new_in(ProcessHeap::new());
    let own = vol::path_names(drive);
    extend(&mut out, &[&own[..own.len() - 1]])?;
    for (folder, _) in pairs(&folders()).filter(|&(_, d)| d == drive) {
        extend(&mut out, &[folder, &[0]])?;
    }
    extend(&mut out, &[&[0]])?;
    Some(out)
}

/// Open the folder at the path `folder` itself, not what it leads to.
fn open_folder(folder: u64, access: u32) -> Result<u64, u32> {
    let mut path = NtPath::new(folder)?;
    let options = opt::FILE_DIRECTORY_FILE
        | opt::FILE_OPEN_REPARSE_POINT
        | opt::FILE_OPEN_FOR_BACKUP_INTENT
        | opt::FILE_SYNCHRONOUS_IO_NONALERT;
    base::open_nt(&mut path.us, access | acc::SYNCHRONIZE, share::VALID, options)
}

/// The volume mounted in the open folder `h`; `None` when none is.
fn mounted_in(h: u64) -> Option<u8> {
    let mut b = base::zeros::<u16>(reparse::MAX_BUFFER / 2)?;
    let mut iosb = IoStatusBlock::default();
    let (at, n) = (b.as_mut_ptr() as u64, reparse::MAX_BUFFER as u32);
    let s = imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), fsctl::GET_REPARSE_POINT, 0, 0, at, n);
    if s != 0 || u32::from(b[0]) | u32::from(b[1]) << 16 != reparse::TAG_MOUNT_POINT {
        return None;
    }
    // MountPointReparseBuffer: the substitute name's offset and length, in
    // bytes, then the names.
    let from = reparse::MOUNT_POINT_PATHS / 2 + usize::from(b[4]) / 2;
    let end = from + usize::from(b[5]) / 2;
    let name = b.get_mut(from..end)?;
    // `\??\Volume{...}\`, as the path `\\?\Volume{...}\`.
    *name.get_mut(1)? = b'\\'.into();
    vol::drive_of_guid_path(name.iter().copied())
}

/// The volume at the mount point `mount`, a drive's root, a volume's own
/// path or a mounted folder, or the Win32 error (inferred, as Learn gives
/// none, but for the root of a letter defined for a folder, native run
/// 52106714478's, D1416).
pub(crate) fn volume_at(mount: u64) -> Result<u8, u32> {
    if mount == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    let units = ptr::units(mount, ptr::wcslen(mount));
    match vol::mount_point(units.iter().copied()) {
        MountPoint::Volume(d) => return Ok(d),
        MountPoint::NoTrailingBackslash => return Err(err::INVALID_NAME),
        MountPoint::Other => {}
    }
    if let [d, c, _] = *units
        && c == u16::from(b':')
        && is_defined(d)
    {
        return volume_of_letter(d).ok_or(err::INVALID_PARAMETER);
    }
    let h = open_folder(mount, acc::FILE_READ_ATTRIBUTES).map_err(imports::RtlNtStatusToDosError)?;
    let found = mounted_in(h);
    base::close(h);
    found.ok_or(NOT_A_REPARSE_POINT)
}

/// `BOOL DefineDosDeviceW(DWORD dwFlags, LPCWSTR lpDeviceName, LPCWSTR
/// lpTargetPath)`. A new definition is on top of those there are; one is
/// taken away by its target's beginning, or with
/// `DDD_EXACT_MATCH_ON_REMOVE` by the whole of it, or the newest (Learn). The
/// names minwine has itself are refused, for an administrator too
/// (`ERROR_ACCESS_DENIED`), and no `WM_SETTINGCHANGE` is sent.
///
/// Native run 52106714478 (D1416): flags or arguments that make no sense are
/// `ERROR_INVALID_PARAMETER`; a target that is none of the name's is
/// `ERROR_FILE_NOT_FOUND`, but without a target there need be nothing to take
/// away; a name may end with a colon; one with a backslash is
/// `ERROR_INVALID_HANDLE` below a name there is, else `ERROR_PATH_NOT_FOUND`.
/// Windows took no name too; what it then defined is not known, so that is
/// refused here.
#[unsafe(no_mangle)]
pub extern "system" fn DefineDosDeviceW(flags: u32, name: Ptr, target: Ptr) -> u32 {
    let (name, target) = (wide(name), wide(target));
    let known = RAW_TARGET_PATH | REMOVE_DEFINITION | EXACT_MATCH_ON_REMOVE | NO_BROADCAST_SYSTEM;
    let remove = flags & REMOVE_DEFINITION != 0;
    let exact = flags & EXACT_MATCH_ON_REMOVE != 0;
    let target = Some(target).filter(|&t| t != 0 && ptr::read_u16(t) != 0);
    if flags & !known != 0 || name == 0 || !remove && (exact || target.is_none()) {
        return fail(err::INVALID_PARAMETER);
    }
    let units = ptr::units(name, ptr::wcslen(name));
    if let Some(at) = units.iter().position(|&c| c == u16::from(b'\\')) {
        let first = &units[..at];
        let there = vol::own_device(first).is_some() || list(op::QUERY, Some(first)).is_ok();
        return fail(if there { err::INVALID_HANDLE } else { err::PATH_NOT_FOUND });
    }
    let mut path = match target {
        Some(t) if flags & RAW_TARGET_PATH == 0 => match NtPath::new(t) {
            Ok(p) => Some(p),
            Err(s) => return bool_of(s),
        },
        _ => None,
    };
    let mut raw = base::unicode_string(target.unwrap_or(0));
    let to = addr_of(path.as_mut().map_or(&mut raw, |p| &mut p.us));
    let op = match (remove, exact && target.is_some()) {
        (false, _) => op::DEFINE,
        (true, false) => op::REMOVE,
        (true, true) => op::REMOVE_EXACT,
    };
    let mut name = base::unicode_string(name);
    let s = imports::minwine_dos_devices(op, addr_of(&mut name), to, 0, 0, 0);
    if s == NtStatus::ACCESS_DENIED.to_raw() {
        guest_common::log::log(&[b"DefineDosDevice: a DOS device name of minwine's own stays as it is"]);
    }
    bool_of(s)
}

/// What `QueryDosDevice` gives for a name (0: all names), or the error.
fn devices(name: Option<&[u16]>) -> Result<Units, u32> {
    let mut out = Vec::new_in(ProcessHeap::new());
    let ascii = |out: &mut Units, s: &str| {
        out.try_reserve(s.len() + 1).ok()?;
        out.extend(s.bytes().map(u16::from).chain([0]));
        Some(())
    };
    let done = match name {
        Some(n) => match vol::own_device(n) {
            Some(target) => ascii(&mut out, target).and_then(|()| extend(&mut out, &[&[0]])),
            None => {
                let missing = |s| match NtStatus(s) {
                    NtStatus::NO_MEMORY => err::NOT_ENOUGH_MEMORY,
                    _ => err::FILE_NOT_FOUND,
                };
                return list(op::QUERY, Some(n)).map_err(missing);
            }
        },
        None => (|| {
            for d in vol::DRIVES {
                let guid = vol::guid_path(d);
                extend(&mut out, &[&[d.into(), b':'.into(), 0], &guid[4..guid.len() - 1], &[0]])?;
            }
            vol::DEVICES.iter().try_for_each(|(n, _)| ascii(&mut out, n))?;
            for n in strings(&list(op::NAMES, None).ok()?) {
                extend(&mut out, &[n, &[0]])?;
            }
            extend(&mut out, &[&[0]])
        })(),
    };
    done.map(|()| out).ok_or(err::NOT_ENOUGH_MEMORY)
}

/// `DWORD QueryDosDeviceW(LPCWSTR lpDeviceName, LPWSTR lpTargetPath, DWORD
/// ucchMax)`: the mappings of a name, the newest first, or with no name the
/// names there are. The units stored, both closing NULs included, are
/// returned. Learn: a short buffer is `ERROR_INSUFFICIENT_BUFFER`; that an
/// unknown name is `ERROR_FILE_NOT_FOUND` and the second closing NUL is
/// counted is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn QueryDosDeviceW(name: Ptr, out: Ptr, size: u32) -> u32 {
    let (name, out) = (wide(name), wide(out));
    match devices((name != 0).then(|| ptr::units(name, ptr::wcslen(name)))) {
        Ok(all) if out == 0 || (size as usize) < all.len() => fail(err::INSUFFICIENT_BUFFER),
        Ok(all) => {
            ptr::copy(out, all.as_ptr() as u64, 2 * all.len() as u64);
            all.len() as u32
        }
        Err(e) => fail(e),
    }
}

/// `DWORD QueryDosDeviceA(LPCSTR lpDeviceName, LPSTR lpTargetPath, DWORD
/// ucchMax)`: as [`QueryDosDeviceW`], through the ANSI code page (D314).
#[unsafe(no_mangle)]
pub extern "system" fn QueryDosDeviceA(name: Ptr, out: Ptr, size: u32) -> u32 {
    let (name, out) = (wide(name), wide(out));
    let Some(w) = base::Wide::from_ansi(name) else { return fail(err::NOT_ENOUGH_MEMORY) };
    match devices((name != 0).then(|| ptr::units(w.ptr(), ptr::wcslen(w.ptr())))) {
        Ok(all) => {
            let n = crate::ansi::encode_len(all.iter().copied());
            if out == 0 || (size as usize) < n {
                return fail(err::INSUFFICIENT_BUFFER);
            }
            let mut at = GuestPtr::<u8>::new(out);
            crate::ansi::encode(all.iter().copied(), |b| {
                at.write(b);
                at = at.add(1);
            });
            n as u32
        }
        Err(e) => fail(e),
    }
}

// ------------------------------------------------------------ the volumes

/// Marks a live volume find handle.
const MAGIC: u64 = 0x5646_4E49_4D57_0001;

nt_types::abi_struct! {
    #[layout(size = 16, no_padding)]
    /// A volume find handle: a process-heap block whose address is the handle,
    /// as a file's (`find.rs`).
    #[repr(C)]
    struct VolumeFind {
        /// [`MAGIC`] while the handle is live.
        magic: u64 = 0,
        /// The next of the volumes.
        next: u64 = 8,
    }
}

/// Write the next volume's path, or return the error: a short buffer is
/// `ERROR_FILENAME_EXCED_RANGE` (inferred, as
/// `GetVolumeNameForVolumeMountPoint`'s) and leaves the search where it is.
fn next_volume(find: GuestPtr<VolumeFind>, out: u64, size: u32) -> Result<(), u32> {
    let next = field!(find, VolumeFind.next);
    let drive = *vol::DRIVES.get(next.read() as usize).ok_or(err::NO_MORE_FILES)?;
    put_path(&vol::guid_path(drive), out, size)?;
    next.write(next.read() + 1);
    Ok(())
}

/// Store the path `path` with a NUL in the `size` units at `out`.
pub(crate) fn put_path(path: &[u16], out: u64, size: u32) -> Result<(), u32> {
    if (size as usize) < path.len() + 1 {
        return Err(err::FILENAME_EXCED_RANGE);
    }
    if out == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    base::copy_wide(path.as_ptr() as u64, path.len(), out, size as usize);
    Ok(())
}

fn find_of(h: u64) -> Option<GuestPtr<VolumeFind>> {
    let find = GuestPtr::<VolumeFind>::new(h);
    let live = h != 0 && h != INVALID_HANDLE_VALUE && h.is_multiple_of(8);
    (live && field!(find, VolumeFind.magic).read() == MAGIC).then_some(find)
}

/// `HANDLE FindFirstVolumeW(LPWSTR lpszVolumeName, DWORD cchBufferLength)`:
/// the volumes of C: and Z:, by their GUID paths.
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeW(out: Ptr, size: u32) -> u64 {
    let Some(block) = HeapBlock::new(size_of::<VolumeFind>() as u64) else {
        fail(err::NOT_ENOUGH_MEMORY);
        return INVALID_HANDLE_VALUE;
    };
    let find = GuestPtr::<VolumeFind>::new(block.addr());
    field!(find, VolumeFind.magic).write(MAGIC);
    field!(find, VolumeFind.next).write(0);
    match next_volume(find, wide(out), size) {
        // The handle, until `FindVolumeClose`.
        Ok(()) => block.into_raw(),
        Err(e) => {
            fail(e);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL FindNextVolumeW(HANDLE hFindVolume, LPWSTR lpszVolumeName, DWORD
/// cchBufferLength)`: `ERROR_NO_MORE_FILES` after the last (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeW(h: SPtr, out: Ptr, size: u32) -> u32 {
    match find_of(wide_s(h)).ok_or(err::INVALID_HANDLE).and_then(|f| next_volume(f, wide(out), size)) {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
}

/// `BOOL FindVolumeClose(HANDLE hFindVolume)`
#[unsafe(no_mangle)]
pub extern "system" fn FindVolumeClose(h: SPtr) -> u32 {
    let Some(find) = find_of(wide_s(h)) else { return fail(err::INVALID_HANDLE) };
    field!(find, VolumeFind.magic).write(0);
    drop(HeapBlock::from_raw(find.addr()));
    TRUE
}

/// Is the process's token elevated (`TokenElevation`)?
fn elevated() -> bool {
    const TOKEN_QUERY: u32 = 8;
    const TOKEN_ELEVATION: u32 = 20;
    let (mut token, mut elevated, mut n) = (0u64, 0u32, 0u32);
    if imports::NtOpenProcessToken(base::CURRENT_PROCESS, TOKEN_QUERY, addr_of(&mut token)) != 0 {
        return false;
    }
    let s = imports::NtQueryInformationToken(token, TOKEN_ELEVATION, addr_of(&mut elevated), 4, addr_of(&mut n));
    base::close(token);
    s == 0 && elevated != 0
}

/// `BOOL DeleteVolumeMountPointW(LPCWSTR lpszVolumeMountPoint)`: the folder
/// stays and is empty; one that is no mounted folder is left alone (Learn),
/// with `ERROR_NOT_A_REPARSE_POINT` (inferred). It takes an administrator
/// (Learn, "Assign a mount point folder path to a drive"), else
/// `ERROR_ACCESS_DENIED` (inferred). C: and Z: keep their letters:
/// `ERROR_ACCESS_DENIED`, minwine's.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteVolumeMountPointW(mount: Ptr) -> u32 {
    let mount = wide(mount);
    if mount == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let kind = vol::mount_point(ptr::units(mount, ptr::wcslen(mount)).iter().copied());
    if kind == MountPoint::NoTrailingBackslash {
        return fail(err::INVALID_NAME);
    }
    if !elevated() {
        return fail(err::ACCESS_DENIED);
    }
    if let MountPoint::Volume(_) = kind {
        guest_common::log::log(&[b"DeleteVolumeMountPoint: the drives C: and Z: keep their letters"]);
        return fail(err::ACCESS_DENIED);
    }
    let h = match open_folder(mount, acc::FILE_READ_ATTRIBUTES | acc::FILE_WRITE_ATTRIBUTES) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    if mounted_in(h).is_none() {
        base::close(h);
        return fail(NOT_A_REPARSE_POINT);
    }
    // The tag, no data, nothing reserved.
    let mut header = [reparse::TAG_MOUNT_POINT, 0];
    let mut iosb = IoStatusBlock::default();
    let code = fsctl::DELETE_REPARSE_POINT;
    let s = imports::NtFsControlFile(h, 0, 0, 0, addr_of(&mut iosb), code, addr_of(&mut header), 8, 0, 0);
    base::close(h);
    bool_of(s)
}

/// `HRESULT GetDiskSpaceInformationW(LPCWSTR rootPath,
/// DISK_SPACE_INFORMATION* diskSpaceInfo)`: the three counts the file system
/// gives, in allocation units, and what follows from them. minwine's volumes
/// are in no storage pool and reserve nothing, so those counts are 0. A path
/// that is not the root of a volume is refused (Learn) with
/// `ERROR_DIR_NOT_ROOT` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskSpaceInformationW(root: Ptr, info: Ptr) -> u32 {
    let (root, info) = (wide(root), wide(info));
    let hresult = |e: u32| {
        fail(e);
        0x8007_0000 | e
    };
    if info == 0 {
        return hresult(err::INVALID_PARAMETER);
    }
    match (root != 0).then(|| volume_at(root)) {
        Some(Err(NOT_A_REPARSE_POINT | err::INVALID_PARAMETER)) => return hresult(err::DIR_NOT_ROOT),
        Some(Err(e)) => return hresult(e),
        _ => {}
    }
    match crate::volume::full_size(root) {
        Ok(s) => {
            let [total, caller, free] = [s[0], s[1], s[2]];
            let info = GuestPtr::<DiskSpaceInformation>::new(info);
            let units = [total, free, 0, total, caller, 0, total.saturating_sub(free), 0, 0, 0, 0];
            field!(info, DiskSpaceInformation.units).write(units);
            field!(info, DiskSpaceInformation.sectors_per_unit).write(s[3] as u32);
            field!(info, DiskSpaceInformation.bytes_per_sector).write((s[3] >> 32) as u32);
            0
        }
        Err(s) => hresult(imports::RtlNtStatusToDosError(s)),
    }
}

nt_types::abi_struct! {
    #[layout(size = 96, no_padding)]
    /// `DISK_SPACE_INFORMATION`. The units, in the structure's order: actual
    /// total, available and pool-unavailable; the caller's three; used,
    /// reserved, storage reserve, available committed, pool available.
    #[repr(C)]
    struct DiskSpaceInformation {
        units: [u64; 11] = 0,
        sectors_per_unit: u32 = 88,
        bytes_per_sector: u32 = 92,
    }
}

/// `HRESULT GetDiskSpaceInformationA(LPCSTR rootPath, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskSpaceInformationA(root: Ptr, info: Ptr) -> u32 {
    match base::Wide::from_ansi(wide(root)) {
        Some(w) => GetDiskSpaceInformationW(narrow(w.ptr()), info),
        None => 0x8007_000E,
    }
}
