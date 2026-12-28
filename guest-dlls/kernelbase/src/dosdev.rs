//! The DOS device names programs define, and the folders where a volume is
//! mounted (M11, D1304): `DefineDosDeviceW`, `QueryDosDevice`, the volumes'
//! find functions, `DeleteVolumeMountPointW` and what the drive functions
//! need of them. The definitions and the list of folders are the prefix's,
//! kept by the NT layer (`minwine_dos_devices`); the host's are not touched.

use nt_types::NtStatus;
use nt_types::abi::UnicodeString;
use nt_types::file::{access as acc, fsctl, options as opt, reparse};
use nt_types::volume::op;
use rtl::volume::{self as vol, MountPoint};

use guest_slots::Slots;

use crate::answer::*;
use crate::handle::Handle;
use crate::imports::HeapImports;
use crate::io::Control;
use crate::nt::{self, CURRENT_PROCESS, NtPath, imports as ntdll};
use crate::owned::{File, Owned};
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::*;
use crate::touch;

/// `DDD_*` (`fileapi.h`).
const RAW_TARGET_PATH: u32 = 1;
const REMOVE_DEFINITION: u32 = 2;
const EXACT_MATCH_ON_REMOVE: u32 = 4;
const NO_BROADCAST_SYSTEM: u32 = 8;

const COLON: u16 = b':' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// The list the operation `op` gives for `name`.
fn list(op: u32, name: Option<&[u16]>) -> N<Units> {
    let mut name = name.map(nt::string).transpose()?;
    let name = name.as_mut().map_or(GuestPtr::null(), GuestPtr::of);
    let mut n = 256;
    loop {
        let mut list = zeroed::<u16>(n).map_err(|_| NtStatus::NO_MEMORY)?;
        let (at, bytes, mut needed) = (ptr::start_of_mut(&mut list), 2 * n as u32, 0);
        let status = ntdll::minwine_dos_devices(op, name, GuestPtr::null(), at, bytes, GuestPtr::of(&mut needed));
        let units = needed as usize / 2;
        match status {
            NtStatus::BUFFER_TOO_SMALL if units > n => n = units,
            NtStatus::SUCCESS => {
                list.truncate(units);
                return Ok(list);
            }
            status => return Err(status),
        }
    }
}

/// The strings of a list.
fn strings(list: &[u16]) -> impl Iterator<Item = &[u16]> + Clone {
    list.split(|&c| c == 0).take_while(|s| !s.is_empty())
}

/// The volume the letter `drive` leads to when a program defined it for a
/// whole one.
pub(crate) fn volume_of_letter(drive: u16) -> Option<u8> {
    let mappings = list(op::QUERY, Some(&[drive, COLON])).ok()?;
    vol::drive_of_target(strings(&mappings).next()?)
}

/// The letters programs defined, as `GetLogicalDrives`' bits.
pub(crate) fn defined_letters() -> u32 {
    let Ok(names) = list(op::NAMES, None) else { return 0 };
    let letter = |n: &[u16]| match *n {
        [d, COLON] => u8::try_from(d).ok().filter(u8::is_ascii_alphabetic),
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
fn folders() -> R<Units> {
    list(op::MOUNTS, None).map_err(of_status)
}

fn pairs(list: &[u16]) -> impl Iterator<Item = (&[u16], u8)> {
    strings(list).step_by(2).zip(strings(list).skip(1).step_by(2)).map(|(f, d)| (f, d[0] as u8))
}

fn extend(out: &mut Units, parts: &[&[u16]]) -> R<()> {
    out.try_reserve(parts.iter().map(|p| p.len()).sum()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    parts.iter().for_each(|p| out.extend_from_slice(p));
    Ok(())
}

/// The volume path name of the path (no NUL) `path`, `C:\work\x`: the folder
/// a volume is mounted in that holds it, or the root of its drive.
pub(crate) fn volume_path(path: &[u16]) -> R<Units> {
    let folders = folders()?;
    match (vol::mounted_folder(path, pairs(&folders).map(|(f, _)| f)), path.first()) {
        (Some(folder), _) => units_of(folder),
        (None, Some(letter)) => units_of(&[letter & !0x20, COLON, BACKSLASH]),
        (None, None) => Err(Win32::PATH_NOT_FOUND),
    }
}

/// The path names of `drive`'s volume, as a list: its letter and the folders
/// where it is mounted. A letter defined for the volume is none of them (native
/// run 52106714478, D1416).
pub(crate) fn path_names(drive: u8) -> R<Units> {
    let own = vol::path_names(drive);
    let mut out = units_of(&own[..own.len() - 1])?;
    for (folder, _) in pairs(&folders()?).filter(|&(_, d)| d == drive) {
        extend(&mut out, &[folder, &[0]])?;
    }
    extend(&mut out, &[&[0]])?;
    Ok(out)
}

/// Open the folder at the path `folder` itself, not what it leads to.
fn open_folder(folder: &Text, access: u32) -> N<File> {
    let options = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    nt::open(folder.ptr(), access, options)
}

/// A `REPARSE_DATA_BUFFER` of a mounted folder, before the names: the offsets and
/// lengths are in bytes, from where the names start.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct MountPointHeader {
    tag: u32,
    data_length: u16,
    _reserved: u16,
    substitute_name_offset: u16,
    substitute_name_length: u16,
    print_name_offset: u16,
    print_name_length: u16,
}

const _: () = assert!(size_of::<MountPointHeader>() == reparse::MOUNT_POINT_PATHS);

/// The volume mounted in the open folder; `None` when none is.
fn mounted_in(folder: &File) -> Option<u8> {
    let mut buffer = zeroed::<u16>(reparse::MAX_BUFFER / 2).ok()?;
    let at = ptr::start_of_mut(&mut buffer);
    let output = GuestSlice::new(at.cast(), reparse::MAX_BUFFER);
    let (status, _) = Control { output, ..Control::new(folder.handle(), fsctl::GET_REPARSE_POINT) }.wait();
    let header = at.cast::<MountPointHeader>().read();
    if status != NtStatus::SUCCESS || header.tag != reparse::TAG_MOUNT_POINT {
        return None;
    }
    let from = (reparse::MOUNT_POINT_PATHS + usize::from(header.substitute_name_offset)) / 2;
    let name = buffer.get_mut(from..from + usize::from(header.substitute_name_length) / 2)?;
    // `\??\Volume{...}\`, as the path `\\?\Volume{...}\`.
    *name.get_mut(1)? = BACKSLASH;
    vol::drive_of_guid_path(name.iter().copied())
}

/// The volume at the mount point `mount`, a drive's root, a volume's own
/// path or a mounted folder, or the Win32 error (inferred, as Learn gives
/// none, but for the root of a letter defined for a folder, native run
/// 52106714478's, D1416).
pub(crate) fn volume_at(mount: GuestPtr<impl Char>) -> R<u8> {
    let mount = Text::new(given(mount)?)?;
    match vol::mount_point(mount.units().iter().copied()) {
        MountPoint::Volume(d) => return Ok(d),
        MountPoint::NoTrailingBackslash => return Err(Win32::INVALID_NAME),
        MountPoint::Other => {}
    }
    // The whole path, `\??\C:\...`, of one below the current directory or drive.
    let full = u16::path(mount.ptr())?;
    let full = copy_in(full.text(), 0)?;
    if let Some(&[letter, COLON, BACKSLASH]) = full.get(4..) {
        if is_defined(letter) {
            return volume_of_letter(letter).ok_or(Win32::INVALID_PARAMETER);
        }
        // A letter that is no drive's is a file that is not there (run B26).
        return match vol::mount_point([letter, COLON, BACKSLASH].into_iter()) {
            MountPoint::Volume(drive) => Ok(drive),
            _ => Err(Win32::FILE_NOT_FOUND),
        };
    }
    let folder = open_folder(&mount, acc::FILE_READ_ATTRIBUTES).map_err(of_status)?;
    mounted_in(&folder).ok_or(NOT_A_REPARSE_POINT)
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
pub extern "system" fn DefineDosDeviceW(flags: u32, name: GuestPtr<u16>, target: GuestPtr<u16>) -> u32 {
    boolean(define(flags, name, target))
}

fn define(flags: u32, name: GuestPtr<u16>, target: GuestPtr<u16>) -> R<()> {
    let known = RAW_TARGET_PATH | REMOVE_DEFINITION | EXACT_MATCH_ON_REMOVE | NO_BROADCAST_SYSTEM;
    let remove = flags & REMOVE_DEFINITION != 0;
    let exact = flags & EXACT_MATCH_ON_REMOVE != 0;
    touch!(name, target);
    let target = Text::optional(target)?;
    if flags & !known != 0 || name.is_null() || !remove && (exact || target.is_none()) {
        return Err(Win32::INVALID_PARAMETER);
    }
    let target = target.filter(|target| !target.units().is_empty());
    if !remove && target.is_none() {
        // Run B26.
        return Err(Win32::INVALID_NAME);
    }
    let name = Text::new(name)?;
    if let Some(at) = name.units().iter().position(|&c| c == BACKSLASH) {
        let first = &name.units()[..at];
        let there = vol::own_device(first).is_some() || list(op::QUERY, Some(first)).is_ok();
        return Err(if there { Win32::INVALID_HANDLE } else { Win32::PATH_NOT_FOUND });
    }
    let op = match (remove, exact && target.is_some()) {
        (false, _) => op::DEFINE,
        (true, false) => op::REMOVE,
        (true, true) => op::REMOVE_EXACT,
    };
    let path = match &target {
        Some(target) if flags & RAW_TARGET_PATH == 0 => Some(NtPath::new(target.ptr()).map_err(of_status)?),
        _ => None,
    };
    let mut to = match (&path, &target) {
        (Some(path), _) => path.counted(),
        (None, Some(target)) => nt::string(target.units()).map_err(of_status)?,
        (None, None) => UnicodeString::default(),
    };
    let mut name = nt::string(name.units()).map_err(of_status)?;
    let (name, to) = (GuestPtr::of(&mut name), GuestPtr::of(&mut to));
    let status = ntdll::minwine_dos_devices(op, name, to, GuestPtr::null(), 0, GuestPtr::null());
    if status == NtStatus::ACCESS_DENIED {
        guest_common::log::log(&[b"DefineDosDevice: a DOS device name of minwine's own stays as it is"]);
    }
    check(status)
}

/// What `QueryDosDevice` gives for a name (`None`: all names), or the error.
fn devices(name: Option<&[u16]>) -> R<Units> {
    let mut out = with_room(0)?;
    let ascii = |out: &mut Units, s: &str| -> R<()> {
        out.try_reserve(s.len() + 1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        out.extend(s.bytes().map(u16::from).chain([0]));
        Ok(())
    };
    let Some(name) = name else {
        for drive in vol::DRIVES {
            let guid = vol::guid_path(drive);
            extend(&mut out, &[&[drive.into(), COLON, 0], &guid[4..guid.len() - 1], &[0]])?;
        }
        vol::DEVICES.iter().try_for_each(|(n, _)| ascii(&mut out, n))?;
        for name in strings(&list(op::NAMES, None).map_err(of_status)?) {
            extend(&mut out, &[name, &[0]])?;
        }
        extend(&mut out, &[&[0]])?;
        return Ok(out);
    };
    // Run B26.
    if name.first() == Some(&BACKSLASH) {
        return Err(BAD_PATHNAME);
    }
    if name.is_empty() || name.contains(&BACKSLASH) {
        return Err(Win32::INVALID_HANDLE);
    }
    if let Some(target) = vol::own_device(name) {
        ascii(&mut out, target)?;
        extend(&mut out, &[&[0]])?;
        return Ok(out);
    }
    list(op::QUERY, Some(name)).map_err(|status| match status {
        NtStatus::NO_MEMORY => Win32::NOT_ENOUGH_MEMORY,
        _ => Win32::FILE_NOT_FOUND,
    })
}

fn query<T: Char>(name: GuestPtr<T>, room: GuestSlice<T>) -> R<u32> {
    touch!(name);
    touch_room(room);
    let name = Text::optional(name)?;
    let all = devices(name.as_ref().map(Text::units))?;
    let n = T::count(&all);
    if room.len() < n {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    T::put(&all, room.ptr())?;
    Ok(n as u32)
}

/// `DWORD QueryDosDeviceW(LPCWSTR lpDeviceName, LPWSTR lpTargetPath, DWORD
/// ucchMax)`: the mappings of a name, the newest first, or with no name the
/// names there are. The units stored, both closing NULs included, are
/// returned. Learn: a short buffer is `ERROR_INSUFFICIENT_BUFFER`; that an
/// unknown name is `ERROR_FILE_NOT_FOUND` and the second closing NUL is
/// counted is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn QueryDosDeviceW(name: GuestPtr<u16>, out: GuestPtr<u16>, size: u32) -> u32 {
    or_zero(query(name, room_at(out, size)))
}

/// `DWORD QueryDosDeviceA(LPCSTR lpDeviceName, LPSTR lpTargetPath, DWORD
/// ucchMax)`: as [`QueryDosDeviceW`], through the ANSI code page (D314).
#[unsafe(no_mangle)]
pub extern "system" fn QueryDosDeviceA(name: GuestPtr<u8>, out: GuestPtr<u8>, size: u32) -> u32 {
    or_zero(query(name, room_at(out, size)))
}

// ------------------------------------------------------------ the volumes

guest_common::handle_types! {
    /// What `FindVolumeClose` ends.
    VolumeSearch;
}

impl VolumeSearch {
    /// `INVALID_HANDLE_VALUE`.
    pub const INVALID: VolumeSearch = VolumeSearch::from_wide(u64::MAX);
}

/// The searches for volumes: how many of [`vol::DRIVES`] each has told.
type VolumeSearches = Slots<usize, VolumeSearch, HeapImports>;
static VOLUMES: VolumeSearches = Slots::new(VolumeSearches::MANY);

/// Is there room for `length` units and a NUL? A short one is
/// `ERROR_FILENAME_EXCED_RANGE` (inferred, as `GetVolumeNameForVolumeMountPoint`'s).
fn room_for(length: usize, room: GuestSlice<u16>) -> R<()> {
    if room.len() <= length {
        return Err(FILENAME_EXCED_RANGE);
    }
    given(room.ptr()).map(drop)
}

/// The GUID path of `drive`'s volume to `room`.
pub(crate) fn put_volume(drive: u8, room: GuestSlice<u16>) -> R<()> {
    room_for(vol::GUID_PATH_LEN, room)?;
    answer(&vol::guid_path(drive), room).map(drop)
}

/// `HANDLE FindFirstVolumeW(LPWSTR lpszVolumeName, DWORD cchBufferLength)`:
/// the volumes of C: and Z:, by their GUID paths.
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstVolumeW(out: GuestPtr<u16>, size: u32) -> VolumeSearch {
    let first = put_volume(vol::DRIVES[0], GuestSlice::new(out, size as usize));
    let search = first.and_then(|()| VOLUMES.insert(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY));
    or(search, VolumeSearch::INVALID)
}

/// `BOOL FindNextVolumeW(HANDLE hFindVolume, LPWSTR lpszVolumeName, DWORD
/// cchBufferLength)`: `ERROR_NO_MORE_FILES` after the last (Learn). A short buffer
/// leaves the search where it is.
#[unsafe(no_mangle)]
pub extern "system" fn FindNextVolumeW(search: VolumeSearch, out: GuestPtr<u16>, size: u32) -> u32 {
    let room = GuestSlice::new(out, size as usize);
    // Counted while the table is locked, written when it is not.
    let next = VOLUMES.with(search, |told| {
        let drive = *vol::DRIVES.get(*told).ok_or(NO_MORE_FILES)?;
        room_for(vol::GUID_PATH_LEN, room)?;
        *told += 1;
        Ok(drive)
    });
    boolean(next.map_err(Win32::from).flatten().and_then(|drive| put_volume(drive, room)))
}

/// `BOOL FindVolumeClose(HANDLE hFindVolume)`
#[unsafe(no_mangle)]
pub extern "system" fn FindVolumeClose(search: VolumeSearch) -> u32 {
    boolean(VOLUMES.close(search).map(drop).map_err(Win32::from))
}

/// Is the process's token elevated (`TokenElevation`)?
fn elevated() -> bool {
    const TOKEN_QUERY: u32 = 8;
    const TOKEN_ELEVATION: u32 = 20;
    let (mut token, mut elevated, mut n) = (Handle::NULL, 0u32, 0);
    if !ntdll::NtOpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token)).is_success() {
        return false;
    }
    let token = Owned::new(token);
    let (at, size) = (GuestPtr::of(&mut elevated).cast(), size_of::<u32>() as u32);
    let status = ntdll::NtQueryInformationToken(token.handle(), TOKEN_ELEVATION, at, size, GuestPtr::of(&mut n));
    status == NtStatus::SUCCESS && elevated != 0
}

/// `BOOL DeleteVolumeMountPointW(LPCWSTR lpszVolumeMountPoint)`: the folder
/// stays and is empty; one that is no mounted folder is left alone (Learn),
/// with `ERROR_NOT_A_REPARSE_POINT` (inferred). It takes an administrator
/// (Learn, "Assign a mount point folder path to a drive"), else
/// `ERROR_ACCESS_DENIED` (inferred). C: and Z: keep their letters:
/// `ERROR_ACCESS_DENIED`, minwine's.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteVolumeMountPointW(mount: GuestPtr<u16>) -> u32 {
    boolean(unmount(mount))
}

fn unmount(mount: GuestPtr<u16>) -> R<()> {
    let mount = Text::new(given(mount)?)?;
    let kind = vol::mount_point(mount.units().iter().copied());
    if kind == MountPoint::NoTrailingBackslash {
        return Err(Win32::INVALID_NAME);
    }
    if !elevated() {
        return Err(Win32::ACCESS_DENIED);
    }
    if let MountPoint::Volume(_) = kind {
        guest_common::log::log(&[b"DeleteVolumeMountPoint: the drives C: and Z: keep their letters"]);
        return Err(Win32::ACCESS_DENIED);
    }
    let folder = open_folder(&mount, acc::FILE_READ_ATTRIBUTES | acc::FILE_WRITE_ATTRIBUTES).map_err(of_status)?;
    mounted_in(&folder).ok_or(NOT_A_REPARSE_POINT)?;
    // The tag, no data, nothing reserved.
    let mut header = [reparse::TAG_MOUNT_POINT, 0];
    let input = GuestSlice::new(GuestPtr::of(&mut header).cast(), size_of_val(&header));
    check(Control { input, ..Control::new(folder.handle(), fsctl::DELETE_REPARSE_POINT) }.wait().0)
}

/// `DISK_SPACE_INFORMATION`: counts of allocation units, then the two sizes.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct DiskSpace {
    actual_total: u64,
    actual_available: u64,
    actual_unavailable: u64,
    caller_total: u64,
    caller_available: u64,
    caller_unavailable: u64,
    used: u64,
    reserved: u64,
    storage_reserve: u64,
    available_committed: u64,
    pool_available: u64,
    sectors: u32,
    sector_bytes: u32,
}

const _: () = assert!(size_of::<DiskSpace>() == 96);

/// The space of the volume whose root is `root`, NULL for the current directory's.
/// minwine's volumes are in no storage pool and reserve nothing, so those counts
/// are 0. Any directory will do, and what fails is told as ntdll has it (run B26).
fn disk_space(root: GuestPtr<impl Char>, info: GuestPtr<DiskSpace>) -> HResult {
    let failed = |e: Win32, result: HResult| {
        set_last(e);
        result
    };
    if info.is_null() {
        return failed(Win32::INVALID_PARAMETER, HResult::INVALID_ARG);
    }
    touch!(root);
    touch_out(info);
    if !root.is_null() && root.read() == Default::default() {
        return failed(Win32::PATH_NOT_FOUND, Win32::PATH_NOT_FOUND.into());
    }
    let size = match crate::volume::full_size(root) {
        Ok(size) => size,
        Err(status) => return failed(of_status(status), status.into()),
    };
    info.write(DiskSpace {
        actual_total: size.total,
        actual_available: size.free,
        caller_total: size.total,
        caller_available: size.available,
        used: size.total.saturating_sub(size.free),
        sectors: size.sectors,
        sector_bytes: size.sector_bytes,
        ..Default::default()
    });
    HResult::OK
}

/// `HRESULT GetDiskSpaceInformationW(LPCWSTR rootPath,
/// DISK_SPACE_INFORMATION* diskSpaceInfo)`: the counts the file system gives, and
/// what follows from them.
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskSpaceInformationW(root: GuestPtr<u16>, info: GuestPtr<DiskSpace>) -> HResult {
    disk_space(root, info)
}

/// `HRESULT GetDiskSpaceInformationA(LPCSTR rootPath, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskSpaceInformationA(root: GuestPtr<u8>, info: GuestPtr<DiskSpace>) -> HResult {
    disk_space(root, info)
}
