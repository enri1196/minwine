//! The C:/Z: drives (D97), with the existing virtual volume information (D58):
//! the logical drives, volume information and volume paths. What an export tells is
//! made first and written when nothing is held any more (D1444).

use nt_types::NtStatus;
use nt_types::abi::{IoStatusBlock, Overlapped};
use nt_types::file::{device, fs_class, fsctl};
use nt_types::volume::MAX_LABEL;
use rtl::volume as vol;

use crate::answer::*;
use crate::dosdev;
use crate::fileops::volume_handle;
use crate::handle::FileHandle;
use crate::io::{self, Control};
use crate::nt::{NtPath, imports as ntdll};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod};
use crate::text::*;
use crate::touch;

const COLON: u16 = b':' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const QUESTION: u16 = b'?' as u16;

/// `FILE_FS_FULL_SIZE_INFORMATION`: how many allocation units there are, how many the
/// caller may use and how many are free, then the sectors in one and the bytes in a
/// sector.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct FullSize {
    pub total: u64,
    pub available: u64,
    pub free: u64,
    pub sectors: u32,
    pub sector_bytes: u32,
}

/// `FILE_FS_SIZE_INFORMATION`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Size {
    total: u64,
    available: u64,
    sectors: u32,
    sector_bytes: u32,
}

/// `FILE_FS_VOLUME_INFORMATION` with room for the longest label (D1304).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Volume {
    created: u64,
    serial: u32,
    label_bytes: u32,
    supports_objects: [u8; 2],
    label: [u16; MAX_LABEL],
    _rest: [u16; 3],
}

/// `FILE_FS_ATTRIBUTE_INFORMATION` with room for the names there are.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct System {
    flags: u32,
    longest: u32,
    name_bytes: u32,
    name: [u16; 26],
}

/// Where the label and the system's name are in their structures, and the least size
/// of these.
const LABEL_AT: (usize, usize) = (core::mem::offset_of!(Volume, label), 24);
const NAME_AT: (usize, usize) = (core::mem::offset_of!(System, name), 16);

const _: () = assert!(size_of::<FullSize>() == 32 && size_of::<Size>() == 24);
const _: () = assert!(LABEL_AT.0 == 18 && size_of::<Volume>() == 88 && NAME_AT.0 == 12 && size_of::<System>() == 64);

/// The first `length` bytes of the information `class` of `file`'s volume, which is
/// a `T`; the rest of it is 0.
fn volume<T: Pod + Default>(file: FileHandle, class: u32, length: usize) -> N<T> {
    let (mut info, mut iosb) = (T::default(), IoStatusBlock::default());
    let at = GuestPtr::of(&mut info).cast();
    match ntdll::NtQueryVolumeInformationFile(file, GuestPtr::of(&mut iosb), at, length as u32, class) {
        NtStatus::SUCCESS | NtStatus::BUFFER_OVERFLOW => Ok(info),
        status => Err(status),
    }
}

/// The information `class` of the volume of the directory at `root`, NULL for the
/// current one.
fn of_volume<T: Pod + Default>(root: GuestPtr<impl Char>, class: u32) -> N<T> {
    let root = Text::optional(root).map_err(|_| NtStatus::NO_MEMORY)?;
    let file = volume_handle(ptr_of(&root))?;
    volume(file.handle(), class, size_of::<T>())
}

/// `FileFsFullSizeInformation` of `root`'s volume.
pub(crate) fn full_size(root: GuestPtr<impl Char>) -> N<FullSize> {
    of_volume(root, fs_class::FULL_SIZE)
}

/// Write each value where the program wants it; NULL is nowhere.
fn tell<T: Pod>(values: impl IntoIterator<Item = (GuestPtr<T>, T)>) {
    for (to, value) in values {
        if !to.is_null() {
            to.write(value);
        }
    }
}

fn free_bytes(
    directory: GuestPtr<impl Char>,
    available: GuestPtr<u64>,
    total: GuestPtr<u64>,
    free: GuestPtr<u64>,
) -> R<()> {
    let size = full_size(directory).map_err(|e| match of_status(e) {
        // `GetDiskFreeSpace` says that there is no such file (run B26).
        Win32::FILE_NOT_FOUND => Win32::PATH_NOT_FOUND,
        e => e,
    })?;
    let bytes = |units: u64| units * u64::from(size.sectors) * u64::from(size.sector_bytes);
    tell([(available, bytes(size.available)), (total, bytes(size.total)), (free, bytes(size.free))]);
    Ok(())
}

/// `BOOL GetDiskFreeSpaceExW(LPCWSTR lpDirectoryName, PULARGE_INTEGER lpFreeBytesAvailableToCaller,
/// PULARGE_INTEGER lpTotalNumberOfBytes, PULARGE_INTEGER lpTotalNumberOfFreeBytes)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceExW(
    directory: GuestPtr<u16>,
    available: GuestPtr<u64>,
    total: GuestPtr<u64>,
    free: GuestPtr<u64>,
) -> u32 {
    boolean(free_bytes(directory, available, total, free))
}

/// `BOOL GetDiskFreeSpaceExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceExA(
    directory: GuestPtr<u8>,
    available: GuestPtr<u64>,
    total: GuestPtr<u64>,
    free: GuestPtr<u64>,
) -> u32 {
    boolean(free_bytes(directory, available, total, free))
}

fn free_units(
    root: GuestPtr<impl Char>,
    sectors: GuestPtr<u32>,
    sector_bytes: GuestPtr<u32>,
    free: GuestPtr<u32>,
    total: GuestPtr<u32>,
) -> R<()> {
    let size: Size = of_volume(root, fs_class::SIZE).map_err(of_status)?;
    // As many as a DWORD holds, where there are more.
    let capped = |units: u64| u32::try_from(units).unwrap_or(u32::MAX);
    tell([
        (sectors, size.sectors),
        (sector_bytes, size.sector_bytes),
        (free, capped(size.available)),
        (total, capped(size.total)),
    ]);
    Ok(())
}

/// `BOOL GetDiskFreeSpaceW(LPCWSTR lpRootPathName, LPDWORD lpSectorsPerCluster,
/// LPDWORD lpBytesPerSector, LPDWORD lpNumberOfFreeClusters, LPDWORD lpTotalNumberOfClusters)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceW(
    root: GuestPtr<u16>,
    sectors: GuestPtr<u32>,
    sector_bytes: GuestPtr<u32>,
    free: GuestPtr<u32>,
    total: GuestPtr<u32>,
) -> u32 {
    boolean(free_units(root, sectors, sector_bytes, free, total))
}

/// `BOOL GetDiskFreeSpaceA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceA(
    root: GuestPtr<u8>,
    sectors: GuestPtr<u32>,
    sector_bytes: GuestPtr<u32>,
    free: GuestPtr<u32>,
    total: GuestPtr<u32>,
) -> u32 {
    boolean(free_units(root, sectors, sector_bytes, free, total))
}

/// `UINT GetDriveType`'s answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum DriveType {
    NoRoot = 1,
    Fixed = 3,
}

/// Does the path end with a separator? In one that begins with `\\?\` a `/`
/// is none.
fn ends_with_separator(path: &[u16]) -> bool {
    let extended = path.starts_with(&[BACKSLASH, BACKSLASH, QUESTION, BACKSLASH]);
    path.last().is_some_and(|&c| c == BACKSLASH || c == SLASH && !extended)
}

fn drive_type(root: GuestPtr<impl Char>) -> DriveType {
    let Ok(root) = Text::optional(root) else { return DriveType::NoRoot };
    let Some(root) = root else { return DriveType::Fixed };
    let opened = match *root.units() {
        [drive, COLON] => volume_handle(ptr::start_of(&[drive, COLON, BACKSLASH, 0])),
        ref path if ends_with_separator(path) => volume_handle(root.ptr()),
        _ => return DriveType::NoRoot,
    };
    if opened.is_ok() { DriveType::Fixed } else { DriveType::NoRoot }
}

/// `UINT GetDriveTypeW(LPCWSTR lpRootPathName)`: every volume here is a fixed
/// one. As native run 52106714478 has it (D1416), a folder of any depth with a
/// separator at its end has the type of its volume, `X:` is the root of the
/// drive, and what is no folder, or ends otherwise, has no root, also the empty
/// path; no path is the current directory's.
#[unsafe(no_mangle)]
pub extern "system" fn GetDriveTypeW(root: GuestPtr<u16>) -> DriveType {
    drive_type(root)
}

/// `UINT GetDriveTypeA(LPCSTR lpRootPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDriveTypeA(root: GuestPtr<u8>) -> DriveType {
    drive_type(root)
}

/// `DWORD GetLogicalDrives(void)`: C: and Z:, and the letters programs
/// defined (D1304).
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDrives() -> u32 {
    (1 << 2) | (1 << 25) | dosdev::defined_letters()
}

/// The roots of the drives, each with its NUL, and one more at the end: the
/// characters without that last one, or the room needed with it.
fn drive_strings<T: Char + From<u8>>(room: GuestSlice<T>) -> u32 {
    let drives = GetLogicalDrives();
    let n = 4 * drives.count_ones();
    if room.len() <= n as usize {
        return n + 1;
    }
    let letters = (b'A'..=b'Z').filter(|d| drives >> (d - b'A') & 1 != 0);
    let characters = letters.flat_map(|d| [d, b':', b'\\', 0]).chain([0]);
    characters.enumerate().for_each(|(i, c)| room.set(i, c.into()));
    n
}

/// `DWORD GetLogicalDriveStringsW(DWORD nBufferLength, LPWSTR lpBuffer)`:
/// the roots of [`GetLogicalDrives`]' drives.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDriveStringsW(size: u32, buffer: GuestPtr<u16>) -> u32 {
    drive_strings(GuestSlice::new(buffer, size as usize))
}

/// `DWORD GetLogicalDriveStringsA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDriveStringsA(size: u32, buffer: GuestPtr<u8>) -> u32 {
    drive_strings(GuestSlice::new(buffer, size as usize))
}

/// What there is to tell of a volume.
struct Facts {
    volume: Volume,
    system: System,
}

impl Facts {
    /// Those of an open file's volume. The `label` is looked for when asked only.
    fn of(file: FileHandle, label: bool) -> R<Facts> {
        let length = if label { size_of::<Volume>() } else { LABEL_AT.1 };
        let volume = volume(file, fs_class::VOLUME, length).map_err(of_status)?;
        let system = self::volume(file, fs_class::ATTRIBUTE, size_of::<System>()).map_err(of_status)?;
        Ok(Facts { volume, system })
    }

    fn label(&self) -> &[u16] {
        start(&self.volume.label, self.volume.label_bytes)
    }

    fn name(&self) -> &[u16] {
        start(&self.system.name, self.system.name_bytes)
    }
}

/// The first `bytes` bytes of `name`.
fn start(name: &[u16], bytes: u32) -> &[u16] {
    &name[..name.len().min(bytes as usize / 2)]
}

/// Does `name` fit `room`? This is behind `at` bytes of a structure of `whole` ones
/// at least: one that does not hold those is ERROR_MORE_DATA, any other that is too
/// short ERROR_BAD_LENGTH, W and A alike. Native run 52106714478 has it so for the
/// file system's name at each size, and for the label at 0 and one less than it
/// takes (D1416).
fn fits<T: Char>(name: &[u16], room: GuestSlice<T>, (at, whole): (usize, usize)) -> R<()> {
    match T::count(name) < room.len() {
        _ if room.ptr().is_null() => Ok(()),
        true => Ok(()),
        false if at + 2 * room.len() < whole => Err(Win32::MORE_DATA),
        false => Err(BAD_LENGTH),
    }
}

/// Where a program wants a volume's information; each may be NULL.
struct Wanted<T> {
    label: GuestSlice<T>,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: GuestSlice<T>,
}

impl<T: Char> Wanted<T> {
    fn label(&self) -> bool {
        !self.label.ptr().is_null() && !self.label.is_empty()
    }

    /// Write the facts, or leave everything as it was.
    fn store(&self, facts: &Facts) -> R<()> {
        fits(facts.label(), self.label, LABEL_AT)?;
        fits(facts.name(), self.system, NAME_AT)?;
        let names = [(self.label, facts.label()), (self.system, facts.name())];
        let names = names.into_iter().filter(|(room, _)| !room.ptr().is_null());
        names.clone().for_each(|(room, _)| touch_room(room));
        tell([
            (self.serial, facts.volume.serial),
            (self.longest, facts.system.longest),
            (self.flags, facts.system.flags),
        ]);
        for (room, name) in names {
            answer(name, room)?;
        }
        Ok(())
    }

    /// The information of the volume whose root is `root`, NULL for the current
    /// directory's. As native run 52106714478 has it (D1416): a path without a
    /// separator at its end is ERROR_INVALID_NAME, the empty one
    /// ERROR_PATH_NOT_FOUND, and a folder that is no volume's root
    /// ERROR_DIR_NOT_ROOT.
    fn of_root(&self, root: GuestPtr<T>) -> R<()> {
        self.store(&facts_of_root(root, self.label())?)
    }
}

fn facts_of_root(root: GuestPtr<impl Char>, label: bool) -> R<Facts> {
    let root = Text::optional(root)?;
    if let Some(path) = root.as_ref().filter(|path| !ends_with_separator(path.units())) {
        // `C:` is one where the drive's current directory is its root (run B27):
        // `\??\C:\`.
        let full = copy_in(u16::path(path.ptr())?.text(), 0)?;
        if !matches!(full.get(4..), Some([_, COLON, BACKSLASH])) {
            return Err(Win32::INVALID_NAME);
        }
    }
    let file = volume_handle(ptr_of(&root)).map_err(of_status)?;
    if !root.as_ref().is_none_or(is_root) {
        return Err(DIR_NOT_ROOT);
    }
    Facts::of(file.handle(), label)
}

/// Is the path, which ends with a separator, a whole device's or a folder's
/// with a volume mounted in it?
fn is_root(path: &Text) -> bool {
    let Ok(path) = NtPath::new(path.ptr()) else { return false };
    let Ok(path) = copy_in(path.text(), 0) else { return false };
    // `\??\C:\...`
    let name = path.get(4..).unwrap_or(&[]);
    let device = name.iter().position(|&c| c == BACKSLASH).is_none_or(|at| at + 1 == name.len());
    device || dosdev::volume_path(name).is_ok_and(|p| p.len() == name.len())
}

/// `BOOL GetVolumeInformationW(LPCWSTR lpRootPathName, LPWSTR lpVolumeNameBuffer,
/// DWORD nVolumeNameSize, LPDWORD lpVolumeSerialNumber, LPDWORD lpMaximumComponentLength,
/// LPDWORD lpFileSystemFlags, LPWSTR lpFileSystemNameBuffer, DWORD nFileSystemNameSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationW(
    root: GuestPtr<u16>,
    label: GuestPtr<u16>,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: GuestPtr<u16>,
    system_size: u32,
) -> u32 {
    let (label, system) = (GuestSlice::new(label, label_size as usize), GuestSlice::new(system, system_size as usize));
    boolean(Wanted { label, serial, longest, flags, system }.of_root(root))
}

/// `BOOL GetVolumeInformationByHandleW(HANDLE hFile, ...)`: as
/// [`GetVolumeInformationW`] (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationByHandleW(
    file: FileHandle,
    label: GuestPtr<u16>,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: GuestPtr<u16>,
    system_size: u32,
) -> u32 {
    let (label, system) = (GuestSlice::new(label, label_size as usize), GuestSlice::new(system, system_size as usize));
    let to = Wanted { label, serial, longest, flags, system };
    boolean(Facts::of(file, to.label()).and_then(|facts| to.store(&facts)))
}

/// `BOOL GetVolumeInformationA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationA(
    root: GuestPtr<u8>,
    label: GuestPtr<u8>,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: GuestPtr<u8>,
    system_size: u32,
) -> u32 {
    let (label, system) = (GuestSlice::new(label, label_size as usize), GuestSlice::new(system, system_size as usize));
    boolean(Wanted { label, serial, longest, flags, system }.of_root(root))
}

/// The volume path of `name` to `room`. Room for all but the last backslash is
/// enough; that this is then left out is inferred.
fn path_name<T: Char>(name: GuestPtr<T>, room: GuestSlice<T>) -> R<()> {
    touch!(name);
    touch_room(room);
    let name = Text::optional(name)?.ok_or(Win32::INVALID_NAME)?;
    let mut path = volume_path(name.units())?;
    if T::count(&path) == room.len() {
        path.pop();
    }
    if T::count(&path) >= room.len() {
        return Err(FILENAME_EXCED_RANGE);
    }
    answer(&path, room).map(drop)
}

/// `BOOL GetVolumePathNameW(LPCWSTR lpszFileName, LPWSTR lpszVolumePathName, DWORD cchBufferLength)`:
/// the root of a path's drive, or the folder a volume is mounted in that
/// holds it (D1304). As native run 52106714478 has it (D1416): no room is
/// ERROR_INVALID_PARAMETER, no path ERROR_INVALID_NAME, too little room
/// ERROR_FILENAME_EXCED_RANGE, and the last two leave an empty string.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNameW(name: GuestPtr<u16>, out: GuestPtr<u16>, size: u32) -> u32 {
    if size == 0 || out.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let done = path_name(name, GuestSlice::new(out, size as usize));
    if done.is_err() {
        out.write(0);
    }
    boolean(done)
}

/// `BOOL GetVolumePathNameA(...)`: as [`GetVolumePathNameW`], but a failure
/// leaves the buffer alone (the same run).
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNameA(name: GuestPtr<u8>, out: GuestPtr<u8>, size: u32) -> u32 {
    if size == 0 || out.is_null() {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(path_name(name, GuestSlice::new(out, size as usize)))
}

/// Windows reports the boot volume for an unqualified path. A qualified path
/// follows its drive, C:, Z: or one a program defined, including extended DOS
/// spellings, and a volume's GUID path is its own. A letter defined for a
/// folder has no volume path (native run 52106714478, D1416).
fn volume_path(name: &[u16]) -> R<Units> {
    match *name {
        [] => return Err(Win32::INVALID_NAME),
        [_, COLON, ..] | [BACKSLASH, BACKSLASH | QUESTION, ..] => {}
        _ => return units_of(&[b'C'.into(), COLON, BACKSLASH]),
    }
    if let Some(guid) = name.get(..vol::GUID_PATH_LEN)
        && vol::drive_of_guid_path(guid.iter().copied()).is_some()
    {
        return units_of(guid);
    }
    // `\\?\` and `\\.\` stay in front of the answer (run B27).
    let device: &[u16] = match name {
        [BACKSLASH, BACKSLASH, QUESTION | 0x2E, BACKSLASH, ..] => &name[..4],
        [BACKSLASH, BACKSLASH, ..] => return Err(Win32::INVALID_NAME),
        _ => &[],
    };
    let path = NtPath::new(Text::ended(units_with(name, 1)?).ptr()).map_err(of_status)?;
    let path = copy_in(path.text(), 0)?;
    // `\??\X:\...`
    let Some(path @ [drive, colon, rest @ ..]) = path.get(4..) else { return Err(Win32::PATH_NOT_FOUND) };
    let letter = u8::try_from(*drive).unwrap_or(0).to_ascii_uppercase();
    let root = letter.is_ascii_uppercase() && *colon == COLON && matches!(rest, [] | [BACKSLASH, ..]);
    if !root || GetLogicalDrives() >> (letter - b'A') & 1 == 0 {
        return Err(Win32::FILE_NOT_FOUND);
    }
    if dosdev::is_defined(*drive) && dosdev::volume_of_letter(*drive).is_none() {
        return Err(Win32::INVALID_PARAMETER);
    }
    let volume = dosdev::volume_path(path)?;
    let mut answer = units_with(device, volume.len())?;
    answer.extend_from_slice(&volume);
    // The drive's letter as the name has it.
    if let [letter, COLON, BACKSLASH] = &mut answer[device.len()..] {
        *letter = *drive;
    }
    Ok(answer)
}

/// `BOOL GetVolumeNameForVolumeMountPointW(LPCWSTR lpszVolumeMountPoint, LPWSTR lpszVolumeName,
/// DWORD cchBufferLength)` (D882, D1304): the volume GUID path of the volume
/// (`rtl::volume`) whose root is `X:\` or `\\?\X:\`, which is mounted in the
/// folder, or whose GUID path it is itself. Another folder fails
/// with `ERROR_NOT_A_REPARSE_POINT`, and a missing one with its open error.
/// Learn requires the trailing backslash and gives no error codes; each
/// code here is inferred: NULL `ERROR_INVALID_PARAMETER`, no trailing
/// backslash `ERROR_INVALID_NAME`, under 50 units `ERROR_FILENAME_EXCED_RANGE`
/// (as `GetVolumePathNameW`).
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeNameForVolumeMountPointW(mount: GuestPtr<u16>, out: GuestPtr<u16>, size: u32) -> u32 {
    let room = GuestSlice::new(out, size as usize);
    let put = |drive| {
        given(out)?;
        if room.is_empty() {
            return Err(Win32::INVALID_PARAMETER);
        }
        // One that does not fit leaves an empty text (run B27).
        room.set(0, 0);
        dosdev::put_volume(drive, room)
    };
    boolean(dosdev::volume_at(mount).and_then(put))
}

/// `BOOL GetVolumePathNamesForVolumeNameW(LPCWSTR lpszVolumeName, LPWCH lpszVolumePathNames,
/// DWORD cchBufferLength, PDWORD lpcchReturnLength)` (D882, D1304): the C: or
/// Z: volume's path, `X:\`, and the folders it is mounted in, as a double-NUL-terminated list. Learn: a short buffer fails with `ERROR_MORE_DATA` and the
/// required size in `*lpcchReturnLength`; on success it receives the units
/// copied. A short buffer keeps the whole strings that fit (Learn's "as
/// much of the list as possible"; the cut is inferred). Inferred: NULL name
/// `ERROR_INVALID_PARAMETER`, a GUID path of no volume `ERROR_FILE_NOT_FOUND`,
/// any other name `ERROR_INVALID_PARAMETER` with a backslash at its end and
/// `ERROR_INVALID_NAME` without (run B26); a NULL buffer counts as no room
/// and a NULL length pointer is not written.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNamesForVolumeNameW(
    name: GuestPtr<u16>,
    out: GuestPtr<u16>,
    size: u32,
    length: GuestPtr<u32>,
) -> u32 {
    boolean(path_names(name, room_at(out, size), length))
}

fn path_names(name: GuestPtr<u16>, room: GuestSlice<u16>, length: GuestPtr<u32>) -> R<()> {
    touch!(given(name)?);
    touch_room(room);
    touch_out(length);
    let name = Text::new(name)?;
    let name = name.units().iter().copied();
    let ended = name.clone().last() == Some(BACKSLASH);
    let drive = vol::drive_of_guid_path(name.clone()).ok_or(match vol::is_guid_path_form(name) {
        true => Win32::FILE_NOT_FOUND,
        false if ended => Win32::INVALID_PARAMETER,
        false => Win32::INVALID_NAME,
    })?;
    let list = dosdev::path_names(drive)?;
    let fits = room.len() >= list.len();
    // Whole strings only: each path and its NUL, then the closing NUL.
    let whole = |&i: &usize| i > 0 && list[i - 1] == 0;
    let copied = if fits { list.len() } else { (0..=room.len()).rev().find(whole).unwrap_or(0) };
    put(room.ptr(), &list[..copied]);
    tell([(length, list.len() as u32)]);
    if fits { Ok(()) } else { Err(Win32::MORE_DATA) }
}

/// `BOOL DeviceIoControl(HANDLE hDevice, DWORD dwIoControlCode, LPVOID
/// lpInBuffer, DWORD nInBufferSize, LPVOID lpOutBuffer, DWORD nOutBufferSize,
/// LPDWORD lpBytesReturned, LPOVERLAPPED lpOverlapped)` (D302): a file system
/// code goes to `NtFsControlFile`, with an `OVERLAPPED`'s request as
/// `ReadFile`'s (D260); `*lpBytesReturned` gets `Information` unless the
/// status is an error (r1: `ERROR_MORE_DATA` reports 16). A serial port's
/// code goes to `NtDeviceIoControlFile` (D1305). Other device types have no
/// device here: `ERROR_INVALID_PARAMETER`, as Windows answers them on a disk
/// file (r1).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DeviceIoControl(
    device: FileHandle,
    code: u32,
    input: GuestPtr<u8>,
    input_len: u32,
    output: GuestPtr<u8>,
    output_len: u32,
    returned: GuestPtr<u32>,
    ov: GuestPtr<Overlapped>,
) -> u32 {
    if !matches!(code >> 16, fsctl::DEVICE_FILE_SYSTEM | device::SERIAL_PORT) {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    let (input, output) = (GuestSlice::new(input, input_len as usize), GuestSlice::new(output, output_len as usize));
    let control = Control { file: device, code, input, output };
    let (status, bytes) = if ov.is_null() { control.wait() } else { (control.begin(ov), 0) };
    if status == NtStatus::PENDING {
        return boolean(Err(IO_PENDING));
    }
    if !returned.is_null() && !status.is_error() {
        returned.write(if ov.is_null() { bytes } else { io::count(ov) });
    }
    boolean(check(status))
}
