//! The C:/Z: drives (D97), with the existing virtual volume information (D58):
//! the logical drives, volume information and volume paths.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, read_u16, write_u32, write_u64};
use nt_types::abi::Overlapped;
use nt_types::file::fs_class;

use crate::base::{self, FALSE, IoStatusBlock, NtPath, TRUE, Wide, bool_of, err, fail};
use crate::fileops::volume_handle;
use crate::imports;
use crate::imports::HeapBlock;

/// Query a volume class into a stack buffer.
fn volume<const N: usize>(h: u64, class: u32) -> Result<[u64; N], u32> {
    let mut b = [0u64; N];
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryVolumeInformationFile(h, addr_of(&mut iosb), addr_of(&mut b), (8 * N) as u32, class);
    if s != 0 && s != nt_types::NtStatus::BUFFER_OVERFLOW.to_raw() { Err(s) } else { Ok(b) }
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
pub extern "system" fn GetDiskFreeSpaceExW(dir: u64, avail: u64, total: u64, free: u64) -> u32 {
    match with_volume(dir, |h| volume::<4>(h, fs_class::FULL_SIZE)) {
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
pub extern "system" fn GetDiskFreeSpaceExA(dir: u64, avail: u64, total: u64, free: u64) -> u32 {
    match Wide::from_ansi(dir) {
        Some(w) => GetDiskFreeSpaceExW(w.ptr(), avail, total, free),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL GetDiskFreeSpaceW(LPCWSTR lpRootPathName, LPDWORD lpSectorsPerCluster,
/// LPDWORD lpBytesPerSector, LPDWORD lpNumberOfFreeClusters, LPDWORD lpTotalNumberOfClusters)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDiskFreeSpaceW(root: u64, spc: u64, bps: u64, free: u64, total: u64) -> u32 {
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
pub extern "system" fn GetDiskFreeSpaceA(root: u64, spc: u64, bps: u64, free: u64, total: u64) -> u32 {
    match Wide::from_ansi(root) {
        Some(w) => GetDiskFreeSpaceW(w.ptr(), spc, bps, free, total),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `DRIVE_NO_ROOT_DIR`, `DRIVE_FIXED`.
const DRIVE_NO_ROOT_DIR: u32 = 1;
const DRIVE_FIXED: u32 = 3;

/// `UINT GetDriveTypeW(LPCWSTR lpRootPathName)`: C: (or the current
/// drive) and Z: are fixed; no other drive is mapped.
#[unsafe(no_mangle)]
pub extern "system" fn GetDriveTypeW(root: u64) -> u32 {
    if root == 0 || read_u16(root) == 0 {
        return DRIVE_FIXED;
    }
    let c = read_u16(root) | 0x20;
    if matches!(c, 0x63 | 0x7a) && GuestPtr::<u16>::new(root).add(1).read() == b':' as u16 {
        DRIVE_FIXED
    } else {
        DRIVE_NO_ROOT_DIR
    }
}

/// `UINT GetDriveTypeA(LPCSTR lpRootPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetDriveTypeA(root: u64) -> u32 {
    match Wide::from_ansi(root) {
        Some(w) => GetDriveTypeW(w.ptr()),
        None => DRIVE_NO_ROOT_DIR,
    }
}

/// `DWORD GetLogicalDrives(void)`: C: and Z:.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDrives() -> u32 {
    (1 << 2) | (1 << 25)
}

/// `DWORD GetLogicalDriveStringsW(DWORD nBufferLength, LPWSTR lpBuffer)`: C: and Z:.
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDriveStringsW(size: u32, buffer: u64) -> u32 {
    if size < 9 {
        return 9;
    }
    for (i, c) in [b'C', b':', b'\\', 0, b'Z', b':', b'\\', 0, 0].iter().enumerate() {
        GuestPtr::<u16>::new(buffer).add(i).write(*c as u16);
    }
    8
}

/// `DWORD GetLogicalDriveStringsA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLogicalDriveStringsA(size: u32, buffer: u64) -> u32 {
    if size < 9 {
        return 9;
    }
    for (i, c) in [b'C', b':', b'\\', 0, b'Z', b':', b'\\', 0, 0].iter().enumerate() {
        GuestPtr::<u8>::new(buffer).add(i).write(*c);
    }
    8
}

/// Volume information of an open handle.
#[allow(clippy::too_many_arguments)]
fn info_of(
    h: u64,
    name: u64,
    name_size: u32,
    serial: u64,
    max_comp: u64,
    flags: u64,
    fs: u64,
    fs_size: u32,
) -> Result<(), u32> {
    let v = volume::<4>(h, fs_class::VOLUME)?;
    // FILE_FS_ATTRIBUTE_INFORMATION: attributes, maximum component length,
    // name length, then the name at byte 12.
    let mut a = volume::<8>(h, fs_class::ATTRIBUTE)?;
    if serial != 0 {
        write_u32(serial, (v[1] & 0xFFFF_FFFF) as u32);
    }
    if max_comp != 0 {
        write_u32(max_comp, (a[0] >> 32) as u32);
    }
    if flags != 0 {
        write_u32(flags, a[0] as u32);
    }
    if name != 0 && name_size > 0 {
        // The volume has no label.
        ptr::write_u16(name, 0);
    }
    if fs != 0 {
        let len = (a[1] & 0xFFFF_FFFF) as usize / 2;
        if len + 1 > fs_size as usize {
            return Err(nt_types::NtStatus::BUFFER_TOO_SMALL.to_raw());
        }
        ptr::copy(fs, addr_of(&mut a) + 12, 2 * len as u64);
        GuestPtr::<u16>::new(fs).add(len).write(0);
    }
    Ok(())
}

/// `BOOL GetVolumeInformationW(LPCWSTR lpRootPathName, LPWSTR lpVolumeNameBuffer,
/// DWORD nVolumeNameSize, LPDWORD lpVolumeSerialNumber, LPDWORD lpMaximumComponentLength,
/// LPDWORD lpFileSystemFlags, LPWSTR lpFileSystemNameBuffer, DWORD nFileSystemNameSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationW(
    root: u64,
    name: u64,
    name_size: u32,
    serial: u64,
    max_comp: u64,
    flags: u64,
    fs: u64,
    fs_size: u32,
) -> u32 {
    match with_volume(root, |h| info_of(h, name, name_size, serial, max_comp, flags, fs, fs_size)) {
        Ok(()) => TRUE,
        Err(s) => bool_of(s),
    }
}

/// `BOOL GetVolumeInformationByHandleW(HANDLE hFile, ...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationByHandleW(
    h: u64,
    name: u64,
    name_size: u32,
    serial: u64,
    max_comp: u64,
    flags: u64,
    fs: u64,
    fs_size: u32,
) -> u32 {
    match info_of(h, name, name_size, serial, max_comp, flags, fs, fs_size) {
        Ok(()) => TRUE,
        Err(s) => bool_of(s),
    }
}

/// `BOOL GetVolumeInformationA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeInformationA(
    root: u64,
    name: u64,
    name_size: u32,
    serial: u64,
    max_comp: u64,
    flags: u64,
    fs: u64,
    fs_size: u32,
) -> u32 {
    let (Some(r), Some(n), Some(f)) = (Wide::from_ansi(root), HeapBlock::new(2 * 64), HeapBlock::new(2 * 64)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    if GetVolumeInformationW(r.ptr(), n.addr(), 64, serial, max_comp, flags, f.addr(), 64) == FALSE {
        return FALSE;
    }
    if name != 0 && name_size > 0 {
        base::to_ansi(n.addr(), ptr::wcslen(n.addr()), name, name_size as usize);
    }
    if fs != 0 && base::to_ansi(f.addr(), ptr::wcslen(f.addr()), fs, fs_size as usize) > ptr::wcslen(f.addr()) {
        return fail(err::INSUFFICIENT_BUFFER);
    }
    TRUE
}

/// `BOOL GetVolumePathNameW(LPCWSTR lpszFileName, LPWSTR lpszVolumePathName, DWORD cchBufferLength)`:
/// Return the root of a normalized C:/Z: path.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNameW(name: u64, out: u64, size: u32) -> u32 {
    if size < 4 {
        return fail(err::FILENAME_EXCED_RANGE);
    }
    let drive = match path_drive(name) {
        Ok(d) => d,
        Err(s) => {
            base::nt_error(s);
            return FALSE;
        }
    };
    for (i, c) in [drive, b':' as u16, b'\\' as u16, 0].iter().enumerate() {
        GuestPtr::<u16>::new(out).add(i).write(*c);
    }
    TRUE
}

/// `BOOL GetVolumePathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNameA(name: u64, out: u64, size: u32) -> u32 {
    if size < 4 {
        return fail(err::FILENAME_EXCED_RANGE);
    }
    let Some(wide) = Wide::from_ansi(name) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let drive = match path_drive(wide.ptr()) {
        Ok(d) => d,
        Err(s) => {
            base::nt_error(s);
            return FALSE;
        }
    };
    for (i, c) in [drive as u8, b':', b'\\', 0].iter().enumerate() {
        GuestPtr::<u8>::new(out).add(i).write(*c);
    }
    TRUE
}

/// Windows reports the boot volume for an unqualified path. Qualified
/// C:/Z: paths follow their drive, including extended DOS spellings.
fn path_drive(name: u64) -> Result<u16, u32> {
    if name == 0 {
        return Err(nt_types::NtStatus::OBJECT_NAME_INVALID.to_raw());
    }
    if read_u16(name) == 0 {
        return Err(0);
    } // empty path: FALSE, ERROR_SUCCESS
    let second = GuestPtr::<u16>::new(name).add(1);
    let qualified =
        second.read() == b':' as u16 || (read_u16(name) == b'\\' as u16 && matches!(second.read(), 0x5c | 0x3f));
    if !qualified {
        return Ok(b'C' as u16);
    }
    let path = NtPath::new(name)?;
    if path.us.length < 12 {
        return Err(nt_types::NtStatus::OBJECT_PATH_NOT_FOUND.to_raw());
    }
    let drive = read_u16(path.us.buffer.add(4).addr()) & !0x20;
    if path.us.length >= 12 && matches!(drive, 0x43 | 0x5a) && read_u16(path.us.buffer.add(5).addr()) == b':' as u16 {
        Ok(drive)
    } else {
        Err(nt_types::NtStatus::OBJECT_PATH_NOT_FOUND.to_raw())
    }
}

/// `ERROR_NOT_A_REPARSE_POINT`.
const ERROR_NOT_A_REPARSE_POINT: u32 = 4390;

/// The UTF-16 units of the NUL-terminated string at `s`, without the NUL.
fn units(s: u64) -> impl Iterator<Item = u16> + Clone {
    (0..ptr::wcslen(s)).map(move |i| GuestPtr::<u16>::new(s).add(i).read())
}

/// `BOOL GetVolumeNameForVolumeMountPointW(LPCWSTR lpszVolumeMountPoint, LPWSTR lpszVolumeName,
/// DWORD cchBufferLength)` (D882): the volume GUID path of the C: or Z:
/// volume (`rtl::volume`) for its root, `X:\` or `\\?\X:\`, or for the GUID
/// path itself. minwine has no mounted folders, so an existing folder fails
/// with `ERROR_NOT_A_REPARSE_POINT`, and a missing one with its open error.
/// Learn requires the trailing backslash and gives no error codes; each
/// code here is inferred: NULL `ERROR_INVALID_PARAMETER`, no trailing
/// backslash `ERROR_INVALID_NAME`, under 50 units `ERROR_FILENAME_EXCED_RANGE`
/// (as `GetVolumePathNameW`).
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumeNameForVolumeMountPointW(mount: u64, out: u64, size: u32) -> u32 {
    use rtl::volume::MountPoint;
    if mount == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let drive = match rtl::volume::mount_point(units(mount)) {
        MountPoint::Volume(d) => d,
        MountPoint::NoTrailingBackslash => return fail(err::INVALID_NAME),
        MountPoint::Other => {
            return match volume_handle(mount) {
                Ok(h) => {
                    base::close(h);
                    fail(ERROR_NOT_A_REPARSE_POINT)
                }
                Err(s) => bool_of(s),
            };
        }
    };
    let path = rtl::volume::guid_path(drive);
    if (size as usize) < path.len() + 1 {
        return fail(err::FILENAME_EXCED_RANGE);
    }
    if out == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    for (i, &c) in path.iter().chain(&[0]).enumerate() {
        GuestPtr::<u16>::new(out).add(i).write(c);
    }
    TRUE
}

/// `BOOL GetVolumePathNamesForVolumeNameW(LPCWSTR lpszVolumeName, LPWCH lpszVolumePathNames,
/// DWORD cchBufferLength, PDWORD lpcchReturnLength)` (D882): the C: or Z:
/// volume's one drive path, `X:\`, as a double-NUL-terminated list of 5
/// units. Learn: a short buffer fails with `ERROR_MORE_DATA` and the
/// required size in `*lpcchReturnLength`; on success it receives the units
/// copied. A short buffer keeps the whole strings that fit (Learn's "as
/// much of the list as possible"; the cut is inferred). Inferred: NULL name
/// `ERROR_INVALID_PARAMETER`, a GUID path of no volume `ERROR_FILE_NOT_FOUND`,
/// any other string `ERROR_INVALID_NAME`; a NULL buffer counts as no room
/// and a NULL length pointer is not written.
#[unsafe(no_mangle)]
pub extern "system" fn GetVolumePathNamesForVolumeNameW(name: u64, out: u64, size: u32, ret: u64) -> u32 {
    if name == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let Some(drive) = rtl::volume::drive_of_guid_path(units(name)) else {
        let form = rtl::volume::is_guid_path_form(units(name));
        return fail(if form { err::FILE_NOT_FOUND } else { err::INVALID_NAME });
    };
    let list = rtl::volume::path_names(drive);
    let room = if out == 0 { 0 } else { size as usize };
    let fits = room >= list.len();
    // Whole strings only: the path and its NUL, then the closing NUL.
    let copied = if fits {
        list.len()
    } else if room >= list.len() - 1 {
        list.len() - 1
    } else {
        0
    };
    for (i, &c) in list[..copied].iter().enumerate() {
        GuestPtr::<u16>::new(out).add(i).write(c);
    }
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
/// status is an error (r1: `ERROR_MORE_DATA` reports 16). Other device
/// types need `NtDeviceIoControlFile` (`later`): `ERROR_INVALID_PARAMETER`,
/// as Windows answers them on a disk file (r1).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn DeviceIoControl(
    device: u64,
    code: u32,
    input: u64,
    in_len: u32,
    output: u64,
    out_len: u32,
    returned: u64,
    overlapped: u64,
) -> u32 {
    const STATUS_PENDING: u32 = 0x103;
    const ERROR_IO_PENDING: u32 = 997;
    if code >> 16 != nt_types::file::fsctl::DEVICE_FILE_SYSTEM {
        return fail(err::INVALID_PARAMETER);
    }
    let not_error = |s: u32| s >> 30 != 3;
    if overlapped != 0 {
        let o = GuestPtr::<Overlapped>::new(overlapped);
        let event = field!(o, Overlapped.event).read();
        let ctx = if event & 1 != 0 { 0 } else { overlapped };
        field!(o, Overlapped.internal).write(STATUS_PENDING as u64);
        let s = imports::NtFsControlFile(device, event, 0, ctx, overlapped, code, input, in_len, output, out_len);
        if s == STATUS_PENDING {
            return fail(ERROR_IO_PENDING);
        }
        if returned != 0 && not_error(s) {
            write_u32(returned, field!(o, Overlapped.internal_high).read() as u32);
        }
        return bool_of(s);
    }
    let mut iosb = IoStatusBlock { status: STATUS_PENDING as u64, information: 0 };
    let mut s = imports::NtFsControlFile(device, 0, 0, 0, addr_of(&mut iosb), code, input, in_len, output, out_len);
    if s == STATUS_PENDING {
        // An asynchronous handle with no OVERLAPPED: wait on the file.
        imports::NtWaitForSingleObject(device, 0, 0);
        s = iosb.status as u32;
    }
    if returned != 0 && not_error(s) {
        write_u32(returned, iosb.information as u32);
    }
    bool_of(s)
}
