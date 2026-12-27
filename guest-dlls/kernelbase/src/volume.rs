//! The C:/Z: drives (D97), with the existing virtual volume information (D58):
//! the logical drives, volume information and volume paths.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u16, write_u32, write_u64};
use nt_types::abi::Overlapped;
use nt_types::file::fs_class;

use crate::base::{self, IoStatusBlock, NtPath, TRUE, Wide, bool_of, err, fail};
use crate::dosdev;
use crate::fileops::volume_handle;
use crate::imports;
use crate::imports::ProcessHeap;
use alloc::vec::Vec;
use nt_types::{Ptr, SPtr};

/// Query a volume class into a stack buffer.
fn volume<const N: usize>(h: u64, class: u32) -> Result<[u64; N], u32> {
    let mut b = [0u64; N];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryVolumeInformationFile(h, addr_of(&mut iosb), addr_of(&mut b), (8 * N) as u32, class);
    if s != 0 && s != nt_types::NtStatus::BUFFER_OVERFLOW.to_raw() { Err(s) } else { Ok(b) }
}

/// `FileFsFullSizeInformation` of `root`'s volume: the units there are,
/// those the caller may use and those free, then the sectors in one and the
/// bytes in a sector.
pub(crate) fn full_size(root: u64) -> Result<[u64; 4], u32> {
    with_volume(root, |h| volume::<4>(h, fs_class::FULL_SIZE))
}

fn with_volume<R>(root: u64, f: impl FnOnce(u64) -> Result<R, u32>) -> Result<R, u32> {
    let h = volume_handle(root)?;
    let r = f(h);
    base::close(h);
    r
}

/// `BOOL GetDiskFreeSpaceExW(LPCWSTR lpDirectoryName, PULARGE_INTEGER lpFreeBytesAvailableToCaller,
/// PULARGE_INTEGER lpTotalNumberOfBytes, PULARGE_INTEGER lpTotalNumberOfFreeBytes)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceExW(dir: Ptr, avail: Ptr, total: Ptr, free: Ptr) -> u32 {
    let dir = nt_types::wide(dir);
    let avail = nt_types::wide(avail);
    let total = nt_types::wide(total);
    let free = nt_types::wide(free);
    match full_size(dir) {
        Ok(b) => {
            let unit = (b[3] & 0xFFFF_FFFF) * (b[3] >> 32);
            for (p, v) in [(avail, b[1]), (total, b[0]), (free, b[2])] {
                if p != 0 {
                    write_u64(p, v * unit);
                }
            }
            TRUE
        }
        Err(s) => bool_of(s),
    }
}

/// `BOOL GetDiskFreeSpaceExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceExA(dir: Ptr, avail: Ptr, total: Ptr, free: Ptr) -> u32 {
    let dir = nt_types::wide(dir);
    let avail = nt_types::wide(avail);
    let total = nt_types::wide(total);
    let free = nt_types::wide(free);
    match Wide::from_ansi(dir) {
        Some(w) => GetDiskFreeSpaceExW(
            nt_types::narrow(w.ptr()),
            nt_types::narrow(avail),
            nt_types::narrow(total),
            nt_types::narrow(free),
        ),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL GetDiskFreeSpaceW(LPCWSTR lpRootPathName, LPDWORD lpSectorsPerCluster,
/// LPDWORD lpBytesPerSector, LPDWORD lpNumberOfFreeClusters, LPDWORD lpTotalNumberOfClusters)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceW(root: Ptr, spc: Ptr, bps: Ptr, free: Ptr, total: Ptr) -> u32 {
    let root = nt_types::wide(root);
    let spc = nt_types::wide(spc);
    let bps = nt_types::wide(bps);
    let free = nt_types::wide(free);
    let total = nt_types::wide(total);
    match with_volume(root, |h| volume::<3>(h, fs_class::SIZE)) {
        Ok(b) => {
            let cap = |v: u64| v.min(u32::MAX as u64) as u32;
            for (p, v) in [(spc, b[2] as u32), (bps, (b[2] >> 32) as u32), (free, cap(b[1])), (total, cap(b[0]))] {
                if p != 0 {
                    write_u32(p, v);
                }
            }
            TRUE
        }
        Err(s) => bool_of(s),
    }
}

/// `BOOL GetDiskFreeSpaceA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceA(root: Ptr, spc: Ptr, bps: Ptr, free: Ptr, total: Ptr) -> u32 {
    let root = nt_types::wide(root);
    let spc = nt_types::wide(spc);
    let bps = nt_types::wide(bps);
    let free = nt_types::wide(free);
    let total = nt_types::wide(total);
    match Wide::from_ansi(root) {
        Some(w) => GetDiskFreeSpaceW(
            nt_types::narrow(w.ptr()),
            nt_types::narrow(spc),
            nt_types::narrow(bps),
            nt_types::narrow(free),
            nt_types::narrow(total),
        ),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `DRIVE_NO_ROOT_DIR`, `DRIVE_FIXED`.
const DRIVE_NO_ROOT_DIR: u32 = 1;
const DRIVE_FIXED: u32 = 3;

/// Does the path end with a separator? In one that begins with `\\?\` a `/`
/// is none.
fn ends_with_separator(path: &[u16]) -> bool {
    let extended = path.starts_with(&[0x5C, 0x5C, 0x3F, 0x5C]);
    path.last().is_some_and(|&c| c == u16::from(b'\\') || c == u16::from(b'/') && !extended)
}

/// `UINT GetDriveTypeW(LPCWSTR lpRootPathName)`: every volume here is a fixed
/// one. As native run 52106714478 has it (D1416), a folder of any depth with a
/// separator at its end has the type of its volume, `X:` is the root of the
/// drive, and what is no folder, or ends otherwise, has no root, also the empty
/// path; no path is the current directory's.
#[unsafe(no_mangle)]
pub extern "system" fn GetDriveTypeW(root: Ptr) -> u32 {
    let mut root = nt_types::wide(root);
    if root == 0 {
        return DRIVE_FIXED;
    }
    let path = ptr::units(root, ptr::wcslen(root));
    let mut drive;
    if let [d, c] = *path
        && c == u16::from(b':')
    {
        drive = [d, c, b'\\'.into(), 0];
        root = addr_of(&mut drive);
    } else if !ends_with_separator(path) {
        return DRIVE_NO_ROOT_DIR;
    }
    if volume_handle(root).map(base::close).is_ok() { DRIVE_FIXED } else { DRIVE_NO_ROOT_DIR }
}

/// `UINT GetDriveTypeA(LPCSTR lpRootPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDriveTypeA(root: Ptr) -> u32 {
    let root = nt_types::wide(root);
    match Wide::from_ansi(root) {
        Some(w) => GetDriveTypeW(nt_types::narrow(w.ptr())),
        None => DRIVE_NO_ROOT_DIR,
    }
}

/// `DWORD GetLogicalDrives(void)`: C: and Z:, and the letters programs
/// defined (D1304).
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDrives() -> u32 {
    (1 << 2) | (1 << 25) | dosdev::defined_letters()
}

/// The answer of `GetLogicalDriveStrings`, written with `put(index, byte)`:
/// the characters without the list's closing NUL, or the room needed with it.
fn drive_strings(size: u32, put: impl Fn(usize, u8)) -> u32 {
    let drives = GetLogicalDrives();
    let n = 4 * drives.count_ones();
    if size <= n {
        return n + 1;
    }
    let letters = (b'A'..=b'Z').filter(|d| drives >> (d - b'A') & 1 != 0);
    for (i, c) in letters.flat_map(|d| [d, b':', b'\\', 0]).chain([0]).enumerate() {
        put(i, c);
    }
    n
}

/// `DWORD GetLogicalDriveStringsW(DWORD nBufferLength, LPWSTR lpBuffer)`:
/// the roots of [`GetLogicalDrives`]' drives.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDriveStringsW(size: u32, buffer: Ptr) -> u32 {
    let buffer = GuestPtr::<u16>::new(nt_types::wide(buffer));
    drive_strings(size, |i, c| buffer.add(i).write(c.into()))
}

/// `DWORD GetLogicalDriveStringsA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDriveStringsA(size: u32, buffer: Ptr) -> u32 {
    let buffer = GuestPtr::<u8>::new(nt_types::wide(buffer));
    drive_strings(size, |i, c| buffer.add(i).write(c))
}

/// A name of a volume's.
struct Name {
    units: [u16; nt_types::volume::MAX_LABEL],
    len: usize,
}

impl Name {
    /// The name of `bytes` bytes at the byte `at` of the structure `b`.
    fn new(b: &[u64], at: usize, bytes: u32) -> Name {
        let units = core::array::from_fn(|i| {
            let i = at + 2 * i;
            b.get(i / 8).map_or(0, |w| (w >> (i % 8 * 8)) as u16)
        });
        Name { units, len: (bytes as usize / 2).min(nt_types::volume::MAX_LABEL) }
    }

    /// Does the name fit a buffer of `size` characters? The buffer is behind
    /// `fixed` bytes of a structure of `whole` ones at least: one that does not
    /// hold those is ERROR_MORE_DATA, any other that is too short
    /// ERROR_BAD_LENGTH, W and A alike. Native run 52106714478 has it so for
    /// the file system's name at each size, and for the label at 0 and one less
    /// than it takes (D1416).
    fn room(&self, ansi: bool, size: u32, fixed: usize, whole: usize) -> Result<(), u32> {
        let size = size as usize;
        let units = self.units[..self.len].iter().copied();
        let len = if ansi { crate::ansi::encode_len(units) } else { self.len };
        match len < size {
            true => Ok(()),
            false => Err(if fixed + 2 * size < whole { err::MORE_DATA } else { err::BAD_LENGTH }),
        }
    }

    fn put(&self, ansi: bool, out: u64, size: u32) {
        let from = self.units.as_ptr() as u64;
        if ansi {
            base::to_ansi(from, self.len, out, size as usize);
        } else {
            base::copy_wide(from, self.len, out, size as usize);
        }
    }
}

/// Where a program wants a volume's information; each may be NULL.
struct Wanted {
    label: u64,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: u64,
    system_size: u32,
}

/// The volume information of an open handle, or a Win32 error, which leaves
/// everything as it was.
fn information(h: u64, to: &Wanted, ansi: bool) -> Result<(), u32> {
    let dos = imports::RtlNtStatusToDosError;
    // FILE_FS_VOLUME_INFORMATION: the serial number at byte 8, the label's
    // length at 12, the label at 18 (32 units at most, D1304), which is only
    // looked for when there is room for it.
    let mut v = [0u64; 11];
    if to.label != 0 && to.label_size > 0 {
        v = volume::<11>(h, fs_class::VOLUME).map_err(dos)?;
    } else {
        v[..3].copy_from_slice(&volume::<3>(h, fs_class::VOLUME).map_err(dos)?);
    }
    // FILE_FS_ATTRIBUTE_INFORMATION: attributes, maximum component length,
    // name length, then the name at byte 12.
    let a = volume::<8>(h, fs_class::ATTRIBUTE).map_err(dos)?;
    let label = Name::new(&v, 18, (v[1] >> 32) as u32);
    let system = Name::new(&a, 12, a[1] as u32);
    if to.label != 0 {
        label.room(ansi, to.label_size, 18, 24)?;
    }
    if to.system != 0 {
        system.room(ansi, to.system_size, 12, 16)?;
    }
    for (p, value) in [(to.serial, v[1] as u32), (to.longest, (a[0] >> 32) as u32), (to.flags, a[0] as u32)] {
        if !p.is_null() {
            p.write(value);
        }
    }
    if to.label != 0 {
        label.put(ansi, to.label, to.label_size);
    }
    if to.system != 0 {
        system.put(ansi, to.system, to.system_size);
    }
    Ok(())
}

/// [`information`] of the volume whose root is `root`, NULL for the current
/// directory's. As native run 52106714478 has it (D1416): a path without a
/// separator at its end is ERROR_INVALID_NAME, the empty one
/// ERROR_PATH_NOT_FOUND, and a folder that is no volume's root
/// ERROR_DIR_NOT_ROOT.
fn information_of_root(root: u64, to: &Wanted, ansi: bool) -> Result<(), u32> {
    let dos = imports::RtlNtStatusToDosError;
    let given = if root == 0 { &[][..] } else { ptr::units(root, ptr::wcslen(root)) };
    if root != 0 && !ends_with_separator(given) {
        return Err(if given.is_empty() { err::PATH_NOT_FOUND } else { err::INVALID_NAME });
    }
    let h = volume_handle(root).map_err(dos)?;
    let r = if root == 0 || is_root(root) { information(h, to, ansi) } else { Err(err::DIR_NOT_ROOT) };
    base::close(h);
    r
}

/// Is the path, which ends with a separator, a whole device's or a folder's
/// with a volume mounted in it?
fn is_root(path: u64) -> bool {
    let Ok(nt) = NtPath::new(path) else { return false };
    let nt = ptr::units(nt.us.buffer.addr(), usize::from(nt.us.length) / 2);
    // `\??\C:\...`
    let name = nt.get(4..).unwrap_or(&[]);
    let device = name.iter().position(|&c| c == u16::from(b'\\')).is_none_or(|at| at + 1 == name.len());
    device || dosdev::volume_path(name).is_some_and(|p| p.len() == name.len())
}

/// `BOOL GetVolumeInformationW(LPCWSTR lpRootPathName, LPWSTR lpVolumeNameBuffer,
/// DWORD nVolumeNameSize, LPDWORD lpVolumeSerialNumber, LPDWORD lpMaximumComponentLength,
/// LPDWORD lpFileSystemFlags, LPWSTR lpFileSystemNameBuffer, DWORD nFileSystemNameSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationW(
    root: Ptr,
    label: Ptr,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: Ptr,
    system_size: u32,
) -> u32 {
    let (label, system) = (nt_types::wide(label), nt_types::wide(system));
    let to = Wanted { label, label_size, serial, longest, flags, system, system_size };
    information_of_root(nt_types::wide(root), &to, false).map_or_else(fail, |()| TRUE)
}

/// `BOOL GetVolumeInformationByHandleW(HANDLE hFile, ...)`: as
/// [`GetVolumeInformationW`] (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationByHandleW(
    h: SPtr,
    label: Ptr,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: Ptr,
    system_size: u32,
) -> u32 {
    let (label, system) = (nt_types::wide(label), nt_types::wide(system));
    let to = Wanted { label, label_size, serial, longest, flags, system, system_size };
    information(nt_types::wide_s(h), &to, false).map_or_else(fail, |()| TRUE)
}

/// `BOOL GetVolumeInformationA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationA(
    root: Ptr,
    label: Ptr,
    label_size: u32,
    serial: GuestPtr<u32>,
    longest: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    system: Ptr,
    system_size: u32,
) -> u32 {
    let Some(root) = Wide::from_ansi(nt_types::wide(root)) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let (label, system) = (nt_types::wide(label), nt_types::wide(system));
    let to = Wanted { label, label_size, serial, longest, flags, system, system_size };
    information_of_root(root.ptr(), &to, true).map_or_else(fail, |()| TRUE)
}

/// `BOOL GetVolumePathNameW(LPCWSTR lpszFileName, LPWSTR lpszVolumePathName, DWORD cchBufferLength)`:
/// the root of a path's drive, or the folder a volume is mounted in that
/// holds it (D1304). As native run 52106714478 has it (D1416): no room is
/// ERROR_INVALID_PARAMETER, no path ERROR_INVALID_NAME, too little room
/// ERROR_FILENAME_EXCED_RANGE, and the last two leave an empty string. Room for
/// all but the last backslash is enough; that this is then left out is inferred.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNameW(name: Ptr, out: Ptr, size: u32) -> u32 {
    let (name, out) = (nt_types::wide(name), nt_types::wide(out));
    if size == 0 || out == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let stored = volume_path(name).map_err(imports::RtlNtStatusToDosError).and_then(|mut p| {
        drop_last(&mut p, size);
        dosdev::put_path(&p, out, size)
    });
    stored.map_or_else(
        |e| {
            GuestPtr::<u16>::new(out).write(0);
            fail(e)
        },
        |()| TRUE,
    )
}

/// `BOOL GetVolumePathNameA(...)`: as [`GetVolumePathNameW`], but a failure
/// leaves the buffer alone (the same run).
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNameA(name: Ptr, out: Ptr, size: u32) -> u32 {
    let (name, out) = (nt_types::wide(name), nt_types::wide(out));
    if size == 0 || out == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let Some(wide) = Wide::from_ansi(name) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let mut path = match volume_path(wide.ptr()) {
        Ok(p) => p,
        Err(s) => return bool_of(s),
    };
    drop_last(&mut path, size);
    if base::to_ansi(path.as_ptr() as u64, path.len(), out, size as usize) >= size as usize {
        return fail(err::FILENAME_EXCED_RANGE);
    }
    TRUE
}

/// Leave the last backslash of `path` out where there is room for the rest.
fn drop_last(path: &mut Vec<u16, ProcessHeap>, size: u32) {
    if path.len() == size as usize {
        path.pop();
    }
}

/// Windows reports the boot volume for an unqualified path. A qualified path
/// follows its drive, C:, Z: or one a program defined, including extended DOS
/// spellings, and a volume's GUID path is its own. A letter defined for a
/// folder has no volume path (native run 52106714478, D1416).
fn volume_path(name: u64) -> Result<Vec<u16, ProcessHeap>, u32> {
    const NOT_FOUND: u32 = nt_types::NtStatus::OBJECT_PATH_NOT_FOUND.to_raw();
    if name == 0 || read_u16(name) == 0 {
        return Err(nt_types::NtStatus::OBJECT_NAME_INVALID.to_raw());
    }
    let copy = |p: &[u16]| {
        let mut v = base::zeros::<u16>(p.len()).ok_or(nt_types::NtStatus::NO_MEMORY.to_raw())?;
        v.copy_from_slice(p);
        Ok(v)
    };
    let second = GuestPtr::<u16>::new(name).add(1);
    let qualified =
        second.read() == b':' as u16 || (read_u16(name) == b'\\' as u16 && matches!(second.read(), 0x5c | 0x3f));
    if !qualified {
        return copy(&[b'C'.into(), b':'.into(), b'\\'.into()]);
    }
    let given = ptr::units(name, ptr::wcslen(name));
    if let Some(guid) = given.get(..rtl::volume::GUID_PATH_LEN)
        && rtl::volume::drive_of_guid_path(guid.iter().copied()).is_some()
    {
        return copy(guid);
    }
    let path = NtPath::new(name)?;
    // `\??\X:\...`
    let nt = ptr::units(path.us.buffer.addr(), usize::from(path.us.length) / 2);
    let Some([d, c, rest @ ..]) = nt.get(4..) else { return Err(NOT_FOUND) };
    let letter = u8::try_from(*d).unwrap_or(0).to_ascii_uppercase();
    let root = letter.is_ascii_uppercase() && *c == u16::from(b':') && matches!(rest, [] | [0x5c, ..]);
    if !root || GetLogicalDrives() >> (letter - b'A') & 1 == 0 {
        return Err(NOT_FOUND);
    }
    if dosdev::is_defined(*d) && dosdev::volume_of_letter(*d).is_none() {
        return Err(nt_types::NtStatus::INVALID_PARAMETER.to_raw());
    }
    dosdev::volume_path(&nt[4..]).ok_or(nt_types::NtStatus::NO_MEMORY.to_raw())
}

/// The UTF-16 units of the NUL-terminated string at `s`, without the NUL.
fn units(s: u64) -> impl Iterator<Item = u16> + Clone {
    (0..ptr::wcslen(s)).map(move |i| GuestPtr::<u16>::new(s).add(i).read())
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
pub extern "system" fn GetVolumeNameForVolumeMountPointW(mount: Ptr, out: Ptr, size: u32) -> u32 {
    let drive = dosdev::volume_at(nt_types::wide(mount));
    let path = drive.map(rtl::volume::guid_path);
    path.and_then(|p| dosdev::put_path(&p, nt_types::wide(out), size)).map_or_else(fail, |()| TRUE)
}

/// `BOOL GetVolumePathNamesForVolumeNameW(LPCWSTR lpszVolumeName, LPWCH lpszVolumePathNames,
/// DWORD cchBufferLength, PDWORD lpcchReturnLength)` (D882, D1304): the C: or
/// Z: volume's path, `X:\`, and the folders it is mounted in, as a double-NUL-terminated list. Learn: a short buffer fails with `ERROR_MORE_DATA` and the
/// required size in `*lpcchReturnLength`; on success it receives the units
/// copied. A short buffer keeps the whole strings that fit (Learn's "as
/// much of the list as possible"; the cut is inferred). Inferred: NULL name
/// `ERROR_INVALID_PARAMETER`, a GUID path of no volume `ERROR_FILE_NOT_FOUND`,
/// any other string `ERROR_INVALID_NAME`; a NULL buffer counts as no room
/// and a NULL length pointer is not written.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNamesForVolumeNameW(name: Ptr, out: Ptr, size: u32, ret: Ptr) -> u32 {
    let name = nt_types::wide(name);
    let out = nt_types::wide(out);
    let ret = nt_types::wide(ret);
    if name == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let Some(drive) = rtl::volume::drive_of_guid_path(units(name)) else {
        let form = rtl::volume::is_guid_path_form(units(name));
        return fail(if form { err::FILE_NOT_FOUND } else { err::INVALID_NAME });
    };
    let Some(list) = dosdev::path_names(drive) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let room = if out == 0 { 0 } else { size as usize };
    let fits = room >= list.len();
    // Whole strings only: each path and its NUL, then the closing NUL.
    let whole = |&i: &usize| i > 0 && list[i - 1] == 0;
    let copied = if fits { list.len() } else { (0..=room).rev().find(whole).unwrap_or(0) };
    ptr::copy(out, list.as_ptr() as u64, 2 * copied as u64);
    if ret != 0 {
        write_u32(ret, list.len() as u32);
    }
    if fits { TRUE } else { fail(err::MORE_DATA) }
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
    device: SPtr,
    code: u32,
    input: Ptr,
    in_len: u32,
    output: Ptr,
    out_len: u32,
    returned: Ptr,
    overlapped: Ptr,
) -> u32 {
    let device = nt_types::wide_s(device);
    let input = nt_types::wide(input);
    let output = nt_types::wide(output);
    let returned = nt_types::wide(returned);
    let overlapped = nt_types::wide(overlapped);
    use crate::file::{STATUS_PENDING, settle, unwritten};
    const ERROR_IO_PENDING: u32 = 997;
    let control = match code >> 16 {
        nt_types::file::fsctl::DEVICE_FILE_SYSTEM => imports::NtFsControlFile,
        nt_types::file::device::SERIAL_PORT => imports::NtDeviceIoControlFile,
        _ => return fail(err::INVALID_PARAMETER),
    };
    let not_error = |s: u32| s >> 30 != 3;
    if overlapped != 0 {
        let o = GuestPtr::<Overlapped>::new(overlapped);
        let event = field!(o, Overlapped.event).read();
        let ctx = if event & 1 != 0 { 0 } else { overlapped };
        field!(o, Overlapped.internal).write(nt_types::narrow(STATUS_PENDING as u64));
        let s = control(device, nt_types::wide(event), 0, ctx, overlapped, code, input, in_len, output, out_len);
        if s == STATUS_PENDING {
            return fail(ERROR_IO_PENDING);
        }
        if returned != 0 && not_error(s) {
            write_u32(returned, field!(o, Overlapped.internal_high).read() as u32);
        }
        return bool_of(s);
    }
    let mut iosb = unwritten();
    let mut s = control(device, 0, 0, 0, addr_of(&mut iosb), code, input, in_len, output, out_len);
    if s == STATUS_PENDING {
        // An asynchronous handle with no OVERLAPPED.
        s = settle(device, &mut iosb);
    }
    if returned != 0 && not_error(s) {
        write_u32(returned, nt_types::wide(iosb.information) as u32);
    }
    bool_of(s)
}
