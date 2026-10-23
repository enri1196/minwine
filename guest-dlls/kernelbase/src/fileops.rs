//! Files by path: attributes, delete, directories, move, copy, full and
//! temporary paths, search, the current and the system directories.
//!
//! The `*A` forms convert through code page 1252 (D48; the OEM code page
//! of `SetFileApisToOEM` is M8).

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::ptr::{self, addr_of, read_u16, read_u32, read_u64, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::file::{access as acc, attribute, disposition as d, disposition_ex, info_class as ic, options as opt};

use crate::base::{
    self, Block, FALSE, IoStatus, NtPath, OBJ_CASE_INSENSITIVE, ObjectAttributes, TRUE, Wide, bool_of, err, fail,
};
use crate::file;
use crate::imports;

/// `INVALID_FILE_ATTRIBUTES`.
const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

/// `NtQueryFullAttributesFile` of a DOS path: FILE_NETWORK_OPEN_INFORMATION.
fn full_attributes(name: u64) -> Result<[u64; 7], u32> {
    let mut p = NtPath::new(name)?;
    let mut oa = ObjectAttributes::new(&mut p.us, OBJ_CASE_INSENSITIVE);
    let mut info = [0u64; 7];
    let s = imports::NtQueryFullAttributesFile(addr_of(&mut oa), addr_of(&mut info));
    if s != 0 { Err(s) } else { Ok(info) }
}

/// `DWORD GetFileAttributesW(LPCWSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesW(name: u64) -> u32 {
    match full_attributes(name) {
        Ok(info) => info[6] as u32,
        Err(s) => {
            base::nt_error(s);
            INVALID_FILE_ATTRIBUTES
        }
    }
}

/// `DWORD GetFileAttributesA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesA(name: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => GetFileAttributesW(w.ptr()),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            INVALID_FILE_ATTRIBUTES
        }
    }
}

/// `BOOL GetFileAttributesExW(LPCWSTR lpFileName, GET_FILEEX_INFO_LEVELS fInfoLevelId,
/// LPVOID lpFileInformation)`: `WIN32_FILE_ATTRIBUTE_DATA`.
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesExW(name: u64, level: u32, info: u64) -> u32 {
    if level != 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match full_attributes(name) {
        Ok(n) => {
            write_u32(info, n[6] as u32);
            write_u64(info + 4, n[0]);
            write_u64(info + 12, n[1]);
            write_u64(info + 20, n[2]);
            write_u32(info + 28, (n[5] >> 32) as u32);
            write_u32(info + 32, n[5] as u32);
            TRUE
        }
        Err(s) => bool_of(s),
    }
}

/// `BOOL GetFileAttributesExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFileAttributesExA(name: u64, level: u32, info: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => GetFileAttributesExW(w.ptr(), level, info),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL SetFileAttributesW(LPCWSTR lpFileName, DWORD dwFileAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileAttributesW(name: u64, attributes: u32) -> u32 {
    let h = match base::open_dos(name, acc::FILE_WRITE_ATTRIBUTES, opt::FILE_OPEN_FOR_BACKUP_INTENT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let mut basic = [0u64; 5];
    basic[4] = if attributes == 0 { attribute::NORMAL } else { attributes } as u64;
    let r = bool_of(file::set_info(h, ic::FILE_BASIC_INFORMATION, addr_of(&mut basic), 40));
    base::close(h);
    r
}

/// `BOOL SetFileAttributesA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileAttributesA(name: u64, attributes: u32) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => SetFileAttributesW(w.ptr(), attributes),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// Open for delete and mark the file: POSIX semantics first, then the
/// classic disposition, as Windows 10's `DeleteFileW` does.
fn delete(name: u64, directory: bool) -> u32 {
    let kind = if directory { opt::FILE_DIRECTORY_FILE } else { opt::FILE_NON_DIRECTORY_FILE };
    let h = match base::open_dos(
        name,
        acc::DELETE | acc::FILE_READ_ATTRIBUTES,
        kind | opt::FILE_OPEN_REPARSE_POINT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
    ) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let mut flags = disposition_ex::DELETE | disposition_ex::POSIX_SEMANTICS;
    let mut s = file::set_info(h, ic::FILE_DISPOSITION_INFORMATION_EX, addr_of(&mut flags), 4);
    if s == NtStatus::NOT_IMPLEMENTED.to_raw() || s == NtStatus::INVALID_PARAMETER.to_raw() {
        let mut yes = 1u8;
        s = file::set_info(h, ic::FILE_DISPOSITION_INFORMATION, addr_of(&mut yes), 1);
    }
    base::close(h);
    bool_of(s)
}

/// `BOOL DeleteFileW(LPCWSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFileW(name: u64) -> u32 {
    delete(name, false)
}

/// `BOOL DeleteFileA(LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteFileA(name: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => DeleteFileW(w.ptr()),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL RemoveDirectoryW(LPCWSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectoryW(name: u64) -> u32 {
    delete(name, true)
}

/// `BOOL RemoveDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn RemoveDirectoryA(name: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => RemoveDirectoryW(w.ptr()),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL CreateDirectoryW(LPCWSTR lpPathName, LPSECURITY_ATTRIBUTES lpSecurityAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryW(name: u64, _sa: u64) -> u32 {
    let mut p = match NtPath::new(name) {
        Ok(p) => p,
        Err(s) => return bool_of(s),
    };
    let mut oa = ObjectAttributes::new(&mut p.us, OBJ_CASE_INSENSITIVE);
    let (mut h, mut iosb) = (0u64, IoStatus::default());
    let s = imports::NtCreateFile(
        addr_of(&mut h),
        acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE,
        addr_of(&mut oa),
        addr_of(&mut iosb),
        0,
        attribute::NORMAL,
        nt_types::file::share::READ | nt_types::file::share::WRITE,
        d::FILE_CREATE,
        opt::FILE_DIRECTORY_FILE | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
        0,
        0,
    );
    if s != 0 {
        return bool_of(s);
    }
    base::close(h);
    TRUE
}

/// `BOOL CreateDirectoryA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryA(name: u64, sa: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => CreateDirectoryW(w.ptr(), sa),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL CreateDirectoryExW(LPCWSTR lpTemplateDirectory, LPCWSTR lpNewDirectory,
/// LPSECURITY_ATTRIBUTES lpSecurityAttributes)`: the template's attributes
/// are not copied.
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryExW(_template: u64, name: u64, sa: u64) -> u32 {
    CreateDirectoryW(name, sa)
}

/// `BOOL CreateDirectoryExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateDirectoryExA(_template: u64, name: u64, sa: u64) -> u32 {
    CreateDirectoryA(name, sa)
}

/// `MOVEFILE_*`.
const MOVEFILE_REPLACE_EXISTING: u32 = 1;
const MOVEFILE_COPY_ALLOWED: u32 = 2;
const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 4;

/// `BOOL MoveFileWithProgressW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName,
/// LPPROGRESS_ROUTINE lpProgressRoutine, LPVOID lpData, DWORD dwFlags)`: the
/// progress routine is not called.
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileWithProgressW(from: u64, to: u64, _progress: u64, _data: u64, flags: u32) -> u32 {
    if flags & MOVEFILE_DELAY_UNTIL_REBOOT != 0 || to == 0 {
        // There is no reboot to wait for.
        return fail(err::ACCESS_DENIED);
    }
    let h = match base::open_dos(from, acc::DELETE, opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_OPEN_REPARSE_POINT) {
        Ok(h) => h,
        Err(s) => return bool_of(s),
    };
    let target = match NtPath::new(to) {
        Ok(p) => p,
        Err(s) => {
            base::close(h);
            return bool_of(s);
        }
    };
    let n = target.us.len as u64;
    let Some(info) = Block::new(20 + n) else {
        base::close(h);
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    ptr::fill(info.0, 20, 0);
    ptr::write_u8(info.0, (flags & MOVEFILE_REPLACE_EXISTING != 0) as u8);
    write_u32(info.0 + 16, n as u32);
    ptr::copy(info.0 + 20, target.us.buf, n);
    let s = file::set_info(h, ic::FILE_RENAME_INFORMATION, info.0, (20 + n) as u32);
    base::close(h);
    if s == NtStatus::NOT_SAME_DEVICE.to_raw() && flags & MOVEFILE_COPY_ALLOWED != 0 {
        if CopyFileW(from, to, (flags & MOVEFILE_REPLACE_EXISTING == 0) as u32) == FALSE {
            return FALSE;
        }
        return DeleteFileW(from);
    }
    if s == NtStatus::OBJECT_NAME_COLLISION.to_raw() {
        return fail(err::ALREADY_EXISTS);
    }
    bool_of(s)
}

/// `BOOL MoveFileExW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName, DWORD dwFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileExW(from: u64, to: u64, flags: u32) -> u32 {
    MoveFileWithProgressW(from, to, 0, 0, flags)
}

/// `BOOL MoveFileW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileW(from: u64, to: u64) -> u32 {
    MoveFileWithProgressW(from, to, 0, 0, MOVEFILE_COPY_ALLOWED)
}

fn with_two(a: u64, b: u64, f: impl FnOnce(u64, u64) -> u32) -> u32 {
    match (Wide::from_ansi(a), Wide::from_ansi(b)) {
        (Some(x), Some(y)) => f(x.ptr(), y.ptr()),
        _ => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// `BOOL MoveFileWithProgressA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileWithProgressA(from: u64, to: u64, progress: u64, data: u64, flags: u32) -> u32 {
    with_two(from, to, |a, b| MoveFileWithProgressW(a, b, progress, data, flags))
}

/// `BOOL MoveFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileExA(from: u64, to: u64, flags: u32) -> u32 {
    with_two(from, to, |a, b| MoveFileExW(a, b, flags))
}

/// `BOOL MoveFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn MoveFileA(from: u64, to: u64) -> u32 {
    with_two(from, to, |a, b| MoveFileW(a, b))
}

/// `COPY_FILE_FAIL_IF_EXISTS`.
const COPY_FILE_FAIL_IF_EXISTS: u32 = 1;

/// `BOOL CopyFileExW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName,
/// LPPROGRESS_ROUTINE lpProgressRoutine, LPVOID lpData, LPBOOL pbCancel, DWORD dwCopyFlags)`:
/// the data, the attributes and the last-write time; the progress routine
/// is not called.
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileExW(from: u64, to: u64, _progress: u64, _data: u64, _cancel: u64, flags: u32) -> u32 {
    let src = file::CreateFileW(from, acc::GENERIC_READ, 1, 0, 3, 0x0800_0000, 0);
    if src == base::INVALID_HANDLE_VALUE {
        return FALSE;
    }
    let basic = file::query::<5>(src, ic::FILE_BASIC_INFORMATION).unwrap_or([0; 5]);
    let creation = if flags & COPY_FILE_FAIL_IF_EXISTS != 0 { 1 } else { 2 };
    let attrs = (basic[4] as u32) & !attribute::DIRECTORY;
    let dst = file::CreateFileW(to, acc::GENERIC_WRITE | acc::DELETE, 0, 0, creation, attrs & !attribute::READONLY, 0);
    if dst == base::INVALID_HANDLE_VALUE {
        base::close(src);
        return FALSE;
    }
    const CHUNK: u32 = 64 * 1024;
    let r = match Block::new(CHUNK as u64) {
        None => fail(err::NOT_ENOUGH_MEMORY),
        Some(buf) => loop {
            let (mut n, mut w) = (0u32, 0u32);
            if file::ReadFile(src, buf.0, CHUNK, addr_of(&mut n), 0) == FALSE {
                break FALSE;
            }
            if n == 0 {
                break TRUE;
            }
            if file::WriteFile(dst, buf.0, n, addr_of(&mut w), 0) == FALSE {
                break FALSE;
            }
        },
    };
    if r == TRUE {
        let mut times = basic;
        times[0] = 0;
        times[3] = 0;
        times[4] = attrs as u64;
        file::set_info(dst, ic::FILE_BASIC_INFORMATION, addr_of(&mut times), 40);
    }
    base::close(src);
    base::close(dst);
    r
}

/// `BOOL CopyFileW(LPCWSTR lpExistingFileName, LPCWSTR lpNewFileName, BOOL bFailIfExists)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileW(from: u64, to: u64, fail_if_exists: u32) -> u32 {
    CopyFileExW(from, to, 0, 0, 0, (fail_if_exists != 0) as u32 * COPY_FILE_FAIL_IF_EXISTS)
}

/// `BOOL CopyFileA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileA(from: u64, to: u64, fail_if_exists: u32) -> u32 {
    with_two(from, to, |a, b| CopyFileW(a, b, fail_if_exists))
}

/// `BOOL CopyFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFileExA(from: u64, to: u64, progress: u64, data: u64, cancel: u64, flags: u32) -> u32 {
    with_two(from, to, |a, b| CopyFileExW(a, b, progress, data, cancel, flags))
}

/// `HRESULT CopyFile2(PCWSTR pwszExistingFileName, PCWSTR pwszNewFileName,
/// COPYFILE2_EXTENDED_PARAMETERS *pExtendedParameters)`
#[unsafe(no_mangle)]
pub extern "system" fn CopyFile2(from: u64, to: u64, ex: u64) -> u32 {
    let flags = if ex == 0 { 0 } else { read_u32(ex + 4) };
    if CopyFileExW(from, to, 0, 0, 0, flags) == TRUE {
        0
    } else {
        // HRESULT_FROM_WIN32(GetLastError())
        0x8007_0000 | (ptr::last_error() & 0xFFFF)
    }
}

// ------------------------------------------------------------ paths

/// `DWORD GetFullPathNameW(LPCWSTR lpFileName, DWORD nBufferLength, LPWSTR lpBuffer,
/// LPWSTR *lpFilePart)`
#[unsafe(no_mangle)]
pub extern "system" fn GetFullPathNameW(name: u64, size: u32, buffer: u64, file_part: u64) -> u32 {
    let bytes = imports::RtlGetFullPathName_U(name, size.saturating_mul(2), buffer, file_part);
    if bytes == 0 {
        base::set_error(err::INVALID_NAME);
    }
    bytes / 2
}

/// `DWORD GetFullPathNameA(...)`: the file part points into the ANSI buffer.
#[unsafe(no_mangle)]
pub extern "system" fn GetFullPathNameA(name: u64, size: u32, buffer: u64, file_part: u64) -> u32 {
    let Some(w) = Wide::from_ansi(name) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let Some(out) = Block::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let mut fp = 0u64;
    let n = GetFullPathNameW(w.ptr(), 32800, out.0, addr_of(&mut fp));
    if n == 0 || n >= 32800 {
        return n;
    }
    let r = base::to_ansi(out.0, n as usize, buffer, size as usize) as u32;
    if file_part != 0 {
        write_u64(file_part, if fp != 0 && r == n { buffer + (fp - out.0) / 2 } else { 0 });
    }
    r
}

/// `DWORD GetLongPathNameW(LPCWSTR lpszShortPath, LPWSTR lpszLongPath, DWORD cchBuffer)`:
/// there are no 8.3 names, so an existing path is already long.
#[unsafe(no_mangle)]
pub extern "system" fn GetLongPathNameW(short: u64, long: u64, size: u32) -> u32 {
    if short == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    if GetFileAttributesW(short) == INVALID_FILE_ATTRIBUTES {
        return 0;
    }
    base::copy_wide(short, ptr::wcslen(short), long, size as usize) as u32
}

/// `DWORD GetShortPathNameW(LPCWSTR lpszLongPath, LPWSTR lpszShortPath, DWORD cchBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetShortPathNameW(long: u64, short: u64, size: u32) -> u32 {
    GetLongPathNameW(long, short, size)
}

fn path_a(input: u64, out: u64, size: u32, f: extern "system" fn(u64, u64, u32) -> u32) -> u32 {
    let Some(w) = Wide::from_ansi(input) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let Some(o) = Block::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = f(w.ptr(), o.0, 32800);
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(o.0, n as usize, out, size as usize) as u32
}

/// `DWORD GetLongPathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetLongPathNameA(short: u64, long: u64, size: u32) -> u32 {
    path_a(short, long, size, GetLongPathNameW)
}

/// `DWORD GetShortPathNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetShortPathNameA(long: u64, short: u64, size: u32) -> u32 {
    path_a(long, short, size, GetShortPathNameW)
}

/// The value of an environment variable, into a heap buffer.
/// A variable named by one of our constants (shorter than 64 units).
fn env_var(name: &str) -> Option<(Block, usize)> {
    let mut n = [0u16; 64];
    for (i, c) in name.encode_utf16().enumerate() {
        n[i] = c;
    }
    let b = Block::new(2 * 32768)?;
    let len = crate::env::GetEnvironmentVariableW(addr_of(&mut n), b.0, 32768);
    (len > 0 && len < 32768).then_some((b, len as usize))
}

/// `DWORD GetTempPathW(DWORD nBufferLength, LPWSTR lpBuffer)`: `TMP`,
/// `TEMP`, `USERPROFILE`, then the Windows directory, as a full path with
/// a trailing `\`.
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPathW(size: u32, buffer: u64) -> u32 {
    let found = ["TMP", "TEMP", "USERPROFILE"].iter().find_map(|v| env_var(v));
    let Some(full) = Block::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = match found {
        Some((b, _)) => GetFullPathNameW(b.0, 32799, full.0, 0),
        None => GetWindowsDirectoryW(full.0, 32799),
    } as usize;
    if n == 0 || n >= 32799 {
        return 0;
    }
    let mut n = n;
    if read_u16(full.0 + 2 * (n as u64 - 1)) != b'\\' as u16 {
        ptr::write_u16(full.0 + 2 * n as u64, b'\\' as u16);
        n += 1;
    }
    base::copy_wide(full.0, n, buffer, size as usize) as u32
}

/// `DWORD GetTempPathA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPathA(size: u32, buffer: u64) -> u32 {
    let Some(w) = Block::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = GetTempPathW(32800, w.0);
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(w.0, n as usize, buffer, size as usize) as u32
}

/// `DWORD GetTempPath2W(DWORD BufferLength, LPWSTR Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPath2W(size: u32, buffer: u64) -> u32 {
    GetTempPathW(size, buffer)
}

/// `DWORD GetTempPath2A(DWORD BufferLength, LPSTR Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempPath2A(size: u32, buffer: u64) -> u32 {
    GetTempPathA(size, buffer)
}

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// `UINT GetTempFileNameW(LPCWSTR lpPathName, LPCWSTR lpPrefixString, UINT uUnique,
/// LPWSTR lpTempFileName)`: `<path>\<prefix><hex>.tmp` (up to three prefix
/// characters, the low 16 bits of the number in upper-case hex without
/// leading zeros, a lower-case extension, as Windows writes them; the
/// documentation's `.TMP` is not what it does); with `uUnique` 0 the file
/// is created.
#[unsafe(no_mangle)]
pub extern "system" fn GetTempFileNameW(path: u64, prefix: u64, unique: u32, out: u64) -> u32 {
    let plen = ptr::wcslen(path);
    if plen > 260 - 14 {
        base::set_error(err::BUFFER_OVERFLOW);
        return 0;
    }
    let write_name = |u: u32| {
        let mut at = out;
        ptr::copy(at, path, 2 * plen as u64);
        at += 2 * plen as u64;
        if plen > 0 && read_u16(path + 2 * (plen as u64 - 1)) != b'\\' as u16 {
            ptr::write_u16(at, b'\\' as u16);
            at += 2;
        }
        let pre = if prefix == 0 { 0 } else { ptr::wcslen(prefix).min(3) };
        ptr::copy(at, prefix, 2 * pre as u64);
        at += 2 * pre as u64;
        for shift in [12u32, 8, 4, 0] {
            if u >> shift != 0 || shift == 0 {
                ptr::write_u16(at, b"0123456789ABCDEF"[((u >> shift) & 0xF) as usize] as u16);
                at += 2;
            }
        }
        for c in ".tmp".encode_utf16() {
            ptr::write_u16(at, c);
            at += 2;
        }
        ptr::write_u16(at, 0);
    };
    if unique != 0 {
        write_name(unique & 0xFFFF);
        return unique & 0xFFFF;
    }
    let start = (imports::NtGetTickCount() ^ TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)) & 0xFFFF;
    for i in 0..0x1_0000u32 {
        let u = ((start + i) & 0xFFFF).max(1);
        write_name(u);
        let h = file::CreateFileW(out, acc::GENERIC_WRITE, 0, 0, 1, attribute::NORMAL, 0);
        if h != base::INVALID_HANDLE_VALUE {
            base::close(h);
            return u;
        }
        let e = ptr::last_error();
        if e != err::FILE_EXISTS && e != err::ALREADY_EXISTS {
            return 0;
        }
    }
    0
}

/// `UINT GetTempFileNameA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetTempFileNameA(path: u64, prefix: u64, unique: u32, out: u64) -> u32 {
    let (Some(p), Some(x), Some(o)) = (Wide::from_ansi(path), Wide::from_ansi(prefix), Block::new(2 * 270)) else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let r = GetTempFileNameW(p.ptr(), x.ptr(), unique, o.0);
    if r != 0 {
        base::to_ansi(o.0, ptr::wcslen(o.0), out, 260);
    }
    r
}

/// `DWORD GetCurrentDirectoryW(DWORD nBufferLength, LPWSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentDirectoryW(size: u32, buffer: u64) -> u32 {
    imports::RtlGetCurrentDirectory_U(size.saturating_mul(2), buffer) / 2
}

/// `DWORD GetCurrentDirectoryA(DWORD nBufferLength, LPSTR lpBuffer)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCurrentDirectoryA(size: u32, buffer: u64) -> u32 {
    let Some(w) = Block::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = GetCurrentDirectoryW(32800, w.0);
    if n == 0 || n >= 32800 {
        return n;
    }
    base::to_ansi(w.0, n as usize, buffer, size as usize) as u32
}

/// `BOOL SetCurrentDirectoryW(LPCWSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentDirectoryW(name: u64) -> u32 {
    let mut us = base::UnicodeString::of(name);
    bool_of(imports::RtlSetCurrentDirectory_U(us.addr()))
}

/// `BOOL SetCurrentDirectoryA(LPCSTR lpPathName)`
#[unsafe(no_mangle)]
pub extern "system" fn SetCurrentDirectoryA(name: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => SetCurrentDirectoryW(w.ptr()),
        None => fail(err::NOT_ENOUGH_MEMORY),
    }
}

/// The Windows directory from `KUSER_SHARED_DATA.NtSystemRoot`.
fn system_root() -> (u64, usize) {
    let at = nt_types::layout::KUSER_SHARED_DATA + nt_types::layout::kuser_shared_data::NT_SYSTEM_ROOT as u64;
    (at, ptr::wcslen(at))
}

/// `UINT GetWindowsDirectoryW(LPWSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsDirectoryW(buffer: u64, size: u32) -> u32 {
    let (at, n) = system_root();
    base::copy_wide(at, n, buffer, size as usize) as u32
}

/// `UINT GetSystemWindowsDirectoryW(LPWSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWindowsDirectoryW(buffer: u64, size: u32) -> u32 {
    GetWindowsDirectoryW(buffer, size)
}

/// `UINT GetSystemDirectoryW(LPWSTR lpBuffer, UINT uSize)`: `<root>\System32`.
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDirectoryW(buffer: u64, size: u32) -> u32 {
    let (at, n) = system_root();
    let tail: [u16; 9] = [b'\\' as u16, 83, 121, 115, 116, 101, 109, 51, 50]; // \System32
    let total = n + tail.len();
    if total + 1 > size as usize {
        return (total + 1) as u32;
    }
    ptr::copy(buffer, at, 2 * n as u64);
    for (i, &c) in tail.iter().enumerate() {
        ptr::write_u16(buffer + 2 * (n + i) as u64, c);
    }
    ptr::write_u16(buffer + 2 * total as u64, 0);
    total as u32
}

fn dir_a(buffer: u64, size: u32, f: extern "system" fn(u64, u32) -> u32) -> u32 {
    let Some(w) = Block::new(2 * 300) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let n = f(w.0, 300);
    if n == 0 || n >= 300 {
        return n;
    }
    base::to_ansi(w.0, n as usize, buffer, size as usize) as u32
}

/// `UINT GetWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetWindowsDirectoryA(buffer: u64, size: u32) -> u32 {
    dir_a(buffer, size, GetWindowsDirectoryW)
}

/// `UINT GetSystemWindowsDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemWindowsDirectoryA(buffer: u64, size: u32) -> u32 {
    dir_a(buffer, size, GetWindowsDirectoryW)
}

/// `UINT GetSystemDirectoryA(LPSTR lpBuffer, UINT uSize)`
#[unsafe(no_mangle)]
pub extern "system" fn GetSystemDirectoryA(buffer: u64, size: u32) -> u32 {
    dir_a(buffer, size, GetSystemDirectoryW)
}

/// `DWORD SearchPathW(LPCWSTR lpPath, LPCWSTR lpFileName, LPCWSTR lpExtension,
/// DWORD nBufferLength, LPWSTR lpBuffer, LPWSTR *lpFilePart)`: with no path,
/// the exe's directory, the current directory, System32, the Windows
/// directory, then `PATH`.
#[unsafe(no_mangle)]
pub extern "system" fn SearchPathW(path: u64, name: u64, ext: u64, size: u32, buffer: u64, file_part: u64) -> u32 {
    if name == 0 || read_u16(name) == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let nlen = ptr::wcslen(name);
    let has_ext = (0..nlen)
        .rev()
        .map(|i| read_u16(name + 2 * i as u64))
        .take_while(|&c| c != b'\\' as u16 && c != b'/' as u16)
        .any(|c| c == b'.' as u16);
    let elen = if ext == 0 || has_ext { 0 } else { ptr::wcslen(ext) };
    let Some(cand) = Block::new(2 * 32800) else { return fail(err::NOT_ENOUGH_MEMORY) };
    // Try one directory (`dir`, `dlen` units) and return the result length.
    let try_dir = |dir: u64, dlen: usize| -> Option<u32> {
        if dlen + nlen + elen + 2 >= 32800 {
            return None;
        }
        let mut at = cand.0;
        ptr::copy(at, dir, 2 * dlen as u64);
        at += 2 * dlen as u64;
        if dlen > 0 && read_u16(dir + 2 * (dlen as u64 - 1)) != b'\\' as u16 {
            ptr::write_u16(at, b'\\' as u16);
            at += 2;
        }
        ptr::copy(at, name, 2 * nlen as u64);
        at += 2 * nlen as u64;
        ptr::copy(at, ext, 2 * elen as u64);
        at += 2 * elen as u64;
        ptr::write_u16(at, 0);
        let a = GetFileAttributesW(cand.0);
        if a == INVALID_FILE_ATTRIBUTES || a & attribute::DIRECTORY != 0 {
            return None;
        }
        Some(GetFullPathNameW(cand.0, size, buffer, file_part))
    };
    // A name with a path part is looked up as it is.
    let has_path = (0..nlen).any(|i| matches!(read_u16(name + 2 * i as u64), 0x5C | 0x2F | 0x3A));
    let r = if has_path {
        try_dir(name, 0)
    } else if path != 0 {
        search_list(path, &try_dir)
    } else {
        let Some(dirs) = Block::new(2 * 1024) else { return fail(err::NOT_ENOUGH_MEMORY) };
        let mut found = None;
        // C:\app (the exe's directory), the current directory, System32,
        // the Windows directory.
        for which in 0..4 {
            let n = match which {
                0 => {
                    let img =
                        read_u64(base::params() + nt_types::layout::process_parameters::IMAGE_PATH_NAME as u64 + 8);
                    let l = ptr::wcslen(img);
                    let cut = (0..l).rev().find(|&i| read_u16(img + 2 * i as u64) == b'\\' as u16).unwrap_or(0);
                    ptr::copy(dirs.0, img, 2 * cut as u64);
                    cut as u32
                }
                1 => GetCurrentDirectoryW(1024, dirs.0),
                2 => GetSystemDirectoryW(dirs.0, 1024),
                _ => GetWindowsDirectoryW(dirs.0, 1024),
            };
            if n > 0 && n < 1024 {
                found = try_dir(dirs.0, n as usize);
                if found.is_some() {
                    break;
                }
            }
        }
        found.or_else(|| env_var("PATH").and_then(|(b, _)| search_list(b.0, &try_dir)))
    };
    match r {
        Some(n) => n,
        None => {
            base::set_error(err::FILE_NOT_FOUND);
            0
        }
    }
}

/// Try each `;`-separated directory of the list at `list`.
fn search_list(list: u64, try_dir: &dyn Fn(u64, usize) -> Option<u32>) -> Option<u32> {
    let n = ptr::wcslen(list);
    let mut start = 0;
    for i in 0..=n {
        if i == n || read_u16(list + 2 * i as u64) == b';' as u16 {
            if i > start
                && let Some(r) = try_dir(list + 2 * start as u64, i - start)
            {
                return Some(r);
            }
            start = i + 1;
        }
    }
    None
}

/// `DWORD SearchPathA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn SearchPathA(path: u64, name: u64, ext: u64, size: u32, buffer: u64, file_part: u64) -> u32 {
    let (Some(p), Some(n), Some(e), Some(o)) =
        (Wide::from_ansi(path), Wide::from_ansi(name), Wide::from_ansi(ext), Block::new(2 * 32800))
    else {
        return fail(err::NOT_ENOUGH_MEMORY);
    };
    let mut fp = 0u64;
    let r = SearchPathW(p.ptr(), n.ptr(), e.ptr(), 32800, o.0, addr_of(&mut fp));
    if r == 0 || r >= 32800 {
        return r;
    }
    let a = base::to_ansi(o.0, r as usize, buffer, size as usize) as u32;
    if file_part != 0 {
        write_u64(file_part, if fp != 0 && a == r { buffer + (fp - o.0) / 2 } else { 0 });
    }
    a
}

/// `DWORD GetCompressedFileSizeW(LPCWSTR lpFileName, LPDWORD lpFileSizeHigh)`: nothing
/// is compressed.
#[unsafe(no_mangle)]
pub extern "system" fn GetCompressedFileSizeW(name: u64, high: u64) -> u32 {
    match full_attributes(name) {
        Ok(n) => {
            if high != 0 {
                write_u32(high, (n[5] >> 32) as u32);
            }
            n[5] as u32
        }
        Err(s) => {
            base::nt_error(s);
            u32::MAX
        }
    }
}

/// `DWORD GetCompressedFileSizeA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn GetCompressedFileSizeA(name: u64, high: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => GetCompressedFileSizeW(w.ptr(), high),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            u32::MAX
        }
    }
}

/// `BOOL NeedCurrentDirectoryForExePathW(LPCWSTR ExeName)`: TRUE unless the
/// name has a path or `NoDefaultCurrentDirectoryInExePath` is set.
#[unsafe(no_mangle)]
pub extern "system" fn NeedCurrentDirectoryForExePathW(name: u64) -> u32 {
    if (0..ptr::wcslen(name)).any(|i| read_u16(name + 2 * i as u64) == b'\\' as u16) {
        return TRUE;
    }
    (env_var("NoDefaultCurrentDirectoryInExePath").is_none()) as u32
}

/// `BOOL NeedCurrentDirectoryForExePathA(LPCSTR ExeName)`
#[unsafe(no_mangle)]
pub extern "system" fn NeedCurrentDirectoryForExePathA(name: u64) -> u32 {
    match Wide::from_ansi(name) {
        Some(w) => NeedCurrentDirectoryForExePathW(w.ptr()),
        None => TRUE,
    }
}

/// `BOOL AreFileApisANSI(void)`
#[unsafe(no_mangle)]
pub extern "system" fn AreFileApisANSI() -> u32 {
    base::FILE_APIS_ANSI.load(Ordering::Relaxed) as u32
}

/// `void SetFileApisToANSI(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileApisToANSI() {
    base::FILE_APIS_ANSI.store(true, Ordering::Relaxed)
}

/// `void SetFileApisToOEM(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SetFileApisToOEM() {
    base::FILE_APIS_ANSI.store(false, Ordering::Relaxed)
}

/// For the volume functions: a handle on the volume of `root` (a drive
/// root such as `C:\`, or any directory), or the current directory.
pub(crate) fn volume_handle(root: u64) -> Result<u64, u32> {
    let opts = opt::FILE_DIRECTORY_FILE | opt::FILE_OPEN_FOR_BACKUP_INTENT;
    if root != 0 && read_u16(root) != 0 {
        // `C:\` itself is not in the namespace (D44): any directory of C:
        // stands for the volume.
        let drive = read_u16(root) | 0x20;
        let is_root = read_u16(root + 2) == b':' as u16
            && matches!(read_u16(root + 4), 0 | 0x5C)
            && (read_u16(root + 4) == 0 || read_u16(root + 6) == 0);
        if !is_root {
            return base::open_dos(root, acc::FILE_READ_ATTRIBUTES, opts);
        }
        if drive != b'c' as u16 {
            return Err(NtStatus::OBJECT_PATH_NOT_FOUND.to_raw());
        }
    }
    let cwd = read_u64(base::params() + nt_types::layout::process_parameters::CURRENT_DIRECTORY_DOS_PATH as u64 + 8);
    base::open_dos(cwd, acc::FILE_READ_ATTRIBUTES, opts)
}
