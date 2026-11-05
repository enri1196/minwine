//! The C:/Z: drives (D97), with the existing virtual volume information (D58):
//! the logical drives, volume information and volume paths.

use guest_common::ptr::{self, addr_of, read_u16, write_u32, write_u64};
use nt_types::file::fs_class;

use crate::base::{self, Block, FALSE, IoStatus, NtPath, TRUE, Wide, bool_of, err, fail};
use crate::fileops::volume_handle;
use crate::imports;

/// Query a volume class into a stack buffer.
fn volume<const N: usize>(h: u64, class: u32) -> Result<[u64; N], u32> {
    let mut b = [0u64; N];
    let mut iosb = IoStatus::default();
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
    if matches!(c, 0x63 | 0x7a) && read_u16(root + 2) == b':' as u16 { DRIVE_FIXED } else { DRIVE_NO_ROOT_DIR }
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
        ptr::write_u16(buffer + 2 * i as u64, *c as u16);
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
        ptr::write_u8(buffer + i as u64, *c);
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
        ptr::write_u16(fs + 2 * len as u64, 0);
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
    let (Some(r), Some(n), Some(f)) = (Wide::from_ansi(root), Block::new(2 * 64), Block::new(2 * 64)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    if GetVolumeInformationW(r.ptr(), n.0, 64, serial, max_comp, flags, f.0, 64) == FALSE {
        return FALSE;
    }
    if name != 0 && name_size > 0 {
        base::to_ansi(n.0, ptr::wcslen(n.0), name, name_size as usize);
    }
    if fs != 0 && base::to_ansi(f.0, ptr::wcslen(f.0), fs, fs_size as usize) > ptr::wcslen(f.0) {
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
        ptr::write_u16(out + 2 * i as u64, *c);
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
        ptr::write_u8(out + i as u64, *c);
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
    let qualified = read_u16(name + 2) == b':' as u16
        || (read_u16(name) == b'\\' as u16 && matches!(read_u16(name + 2), 0x5c | 0x3f));
    if !qualified {
        return Ok(b'C' as u16);
    }
    let path = NtPath::new(name)?;
    if path.us.len < 12 {
        return Err(nt_types::NtStatus::OBJECT_PATH_NOT_FOUND.to_raw());
    }
    let drive = read_u16(path.us.buf + 8) & !0x20;
    if path.us.len >= 12 && matches!(drive, 0x43 | 0x5a) && read_u16(path.us.buf + 10) == b':' as u16 {
        Ok(drive)
    } else {
        Err(nt_types::NtStatus::OBJECT_PATH_NOT_FOUND.to_raw())
    }
}

/// `BOOL DeviceIoControl(HANDLE hDevice, DWORD dwIoControlCode, LPVOID
/// lpInBuffer, DWORD nInBufferSize, LPVOID lpOutBuffer, DWORD nOutBufferSize,
/// LPDWORD lpBytesReturned, LPOVERLAPPED lpOverlapped)`. The runtime does not
/// implement control codes, so every one fails with `ERROR_NOT_SUPPORTED`,
/// including `FSCTL_SET_SPARSE` (0x900C4). That fails visibly: a host file
/// cannot take the sparse attribute here, and the documentation names no
/// error for a filesystem without sparse support (D179).
#[unsafe(no_mangle)]
pub extern "system" fn DeviceIoControl(
    _device: u64,
    _code: u32,
    _in: u64,
    _in_len: u32,
    _out: u64,
    _out_len: u32,
    _returned: u64,
    _overlapped: u64,
) -> u32 {
    fail(err::NOT_SUPPORTED)
}
