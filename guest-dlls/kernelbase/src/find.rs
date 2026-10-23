//! `FindFirstFile` and friends over `NtQueryDirectoryFile`.
//!
//! The expression is translated as Windows does: `*.*` is `*`; `?` is
//! `DOS_QM`; `*` before a `.` is `DOS_STAR`; a `.` before `?`, `*` or the
//! end is `DOS_DOT`. A find handle is a process-heap block holding the
//! directory handle and a buffer of entries.

use guest_common::ptr::{self, addr_of, read_u16, read_u32, read_u64, write_u16, write_u32, write_u64};
use nt_types::NtStatus;
use nt_types::file::{access as acc, info_class as ic, options as opt, share};
use nt_types::layout::file_directory_information as fdi;

use crate::base::{self, Block, FALSE, INVALID_HANDLE_VALUE, IoStatus, NtPath, TRUE, UnicodeString, Wide, err, fail};
use crate::imports;

/// Marks a live find handle.
const MAGIC: u64 = 0x4846_4E49_4D57_0001;
const BUFFER: u32 = 64 * 1024;

/// The find handle: `[magic, directory, buffer, next offset, valid bytes,
/// class]`.
const STATE: u64 = 6 * 8;

/// Translate a Win32 expression into the NT one, into `out` (units).
fn translate(p: &[u16], out: &mut [u16]) -> usize {
    const STAR: u16 = b'*' as u16;
    const QM: u16 = b'?' as u16;
    const DOT: u16 = b'.' as u16;
    if p == [STAR, DOT, STAR] {
        out[0] = STAR;
        return 1;
    }
    for (i, &c) in p.iter().enumerate() {
        let next = p.get(i + 1).copied();
        out[i] = match c {
            QM => rtl::wildcard::DOS_QM,
            STAR if next == Some(DOT) => rtl::wildcard::DOS_STAR,
            DOT if matches!(next, Some(QM) | Some(STAR) | None) => rtl::wildcard::DOS_DOT,
            c => c,
        };
    }
    p.len()
}

/// Fill a `WIN32_FIND_DATAW` from a directory entry of `class`.
fn fill(data: u64, entry: u64, class: u32) {
    let name_at = if class == ic::FILE_BOTH_DIRECTORY_INFORMATION { fdi::NAME_BOTH } else { fdi::NAME_FULL };
    write_u32(data, read_u32(entry + fdi::FILE_ATTRIBUTES as u64));
    write_u64(data + 4, read_u64(entry + fdi::CREATION_TIME as u64));
    write_u64(data + 12, read_u64(entry + fdi::LAST_ACCESS_TIME as u64));
    write_u64(data + 20, read_u64(entry + fdi::LAST_WRITE_TIME as u64));
    let eof = read_u64(entry + fdi::END_OF_FILE as u64);
    write_u32(data + 28, (eof >> 32) as u32);
    write_u32(data + 32, eof as u32);
    write_u32(data + 36, 0);
    write_u32(data + 40, 0);
    let n = (read_u32(entry + fdi::FILE_NAME_LENGTH as u64) as usize / 2).min(259);
    ptr::copy(data + 44, entry + name_at as u64, 2 * n as u64);
    write_u16(data + 44 + 2 * n as u64, 0);
    // No 8.3 names (cAlternateFileName is empty).
    ptr::fill(data + 564, 28, 0);
}

/// Query the next batch; Err is the NTSTATUS.
fn refill(state: u64, name: u64, restart: bool) -> Result<(), u32> {
    let mut iosb = IoStatus::default();
    let s = imports::NtQueryDirectoryFile(
        read_u64(state + 8),
        0,
        0,
        0,
        addr_of(&mut iosb),
        read_u64(state + 16),
        BUFFER,
        read_u64(state + 40) as u32,
        0,
        name,
        restart as u8,
    );
    if s != 0 {
        return Err(s);
    }
    write_u64(state + 24, 0);
    write_u64(state + 32, iosb.information);
    Ok(())
}

/// The next entry, filled into `data`.
fn next(state: u64, data: u64) -> Result<(), u32> {
    if read_u64(state + 24) >= read_u64(state + 32) {
        refill(state, 0, false)?;
    }
    let buf = read_u64(state + 16);
    let at = buf + read_u64(state + 24);
    fill(data, at, read_u64(state + 40) as u32);
    let step = read_u32(at + fdi::NEXT_ENTRY_OFFSET as u64) as u64;
    write_u64(state + 24, if step == 0 { read_u64(state + 32) } else { read_u64(state + 24) + step });
    Ok(())
}

fn close_state(state: u64) {
    write_u64(state, 0);
    base::close(read_u64(state + 8));
    base::free(read_u64(state + 16));
    base::free(state);
}

/// `HANDLE FindFirstFileExW(LPCWSTR lpFileName, FINDEX_INFO_LEVELS fInfoLevelId,
/// LPVOID lpFindFileData, FINDEX_SEARCH_OPS fSearchOp, LPVOID lpSearchFilter,
/// DWORD dwAdditionalFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExW(name: u64, level: u32, data: u64, op: u32, filter: u64, _flags: u32) -> u64 {
    let invalid = |e: u32| {
        base::set_error(e);
        INVALID_HANDLE_VALUE
    };
    if level > 1 || op > 1 || filter != 0 || name == 0 {
        return invalid(err::INVALID_PARAMETER);
    }
    let class = if level == 1 { ic::FILE_FULL_DIRECTORY_INFORMATION } else { ic::FILE_BOTH_DIRECTORY_INFORMATION };
    let n = ptr::wcslen(name);
    // Split at the last separator: the directory, then the expression.
    let split = (0..n).rev().find(|&i| matches!(read_u16(name + 2 * i as u64), 0x5C | 0x2F | 0x3A));
    let (dir_len, pat_start) = match split {
        Some(i) => (i + 1, i + 1),
        None => (0, 0),
    };
    if pat_start >= n {
        return invalid(err::FILE_NOT_FOUND);
    }
    let Some(dir) = Block::new(2 * (dir_len as u64 + 2)) else { return invalid(err::NOT_ENOUGH_MEMORY) };
    if dir_len == 0 {
        write_u16(dir.0, b'.' as u16);
        write_u16(dir.0 + 2, 0);
    } else {
        ptr::copy(dir.0, name, 2 * dir_len as u64);
        write_u16(dir.0 + 2 * dir_len as u64, 0);
    }
    let mut path = match NtPath::new(dir.0) {
        Ok(p) => p,
        Err(s) => {
            base::nt_error(s);
            return INVALID_HANDLE_VALUE;
        }
    };
    let handle = match base::open_nt(
        &mut path.us,
        acc::FILE_LIST_DIRECTORY | acc::SYNCHRONIZE,
        share::VALID,
        opt::FILE_DIRECTORY_FILE | opt::FILE_SYNCHRONOUS_IO_NONALERT | opt::FILE_OPEN_FOR_BACKUP_INTENT,
    ) {
        Ok(h) => h,
        // The directory is part of the path: a missing one is a missing
        // path, as on Windows.
        Err(s) if s == NtStatus::OBJECT_NAME_NOT_FOUND.to_raw() => return invalid(err::PATH_NOT_FOUND),
        Err(s) => {
            base::nt_error(s);
            return INVALID_HANDLE_VALUE;
        }
    };
    let plen = n - pat_start;
    // The state outlives this call (it is the handle): a plain allocation
    // that `close_state` frees.
    let (st, buf) = (base::alloc(STATE), base::alloc(BUFFER as u64));
    let Some(pat) = Block::new(2 * plen as u64).filter(|_| st != 0 && buf != 0) else {
        base::close(handle);
        base::free(st);
        base::free(buf);
        return invalid(err::NOT_ENOUGH_MEMORY);
    };
    let src: [u16; 260] =
        core::array::from_fn(|i| if i < plen { read_u16(name + 2 * (pat_start + i) as u64) } else { 0 });
    let mut out = [0u16; 260];
    let tlen = if plen <= 260 { translate(&src[..plen], &mut out) } else { 0 };
    for (i, &c) in out[..tlen].iter().enumerate() {
        write_u16(pat.0 + 2 * i as u64, c);
    }
    let mut expr = UnicodeString::counted(pat.0, tlen);
    write_u64(st, MAGIC);
    write_u64(st + 8, handle);
    write_u64(st + 16, buf);
    write_u64(st + 40, class as u64);
    let first = refill(st, expr.addr(), true).and_then(|()| next(st, data));
    if let Err(s) = first {
        close_state(st);
        if s == NtStatus::NO_SUCH_FILE.to_raw() || s == NtStatus::NO_MORE_FILES.to_raw() {
            return invalid(err::FILE_NOT_FOUND);
        }
        base::nt_error(s);
        return INVALID_HANDLE_VALUE;
    }
    st
}

/// `HANDLE FindFirstFileW(LPCWSTR lpFileName, LPWIN32_FIND_DATAW lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileW(name: u64, data: u64) -> u64 {
    FindFirstFileExW(name, 0, data, 0, 0, 0)
}

fn valid(h: u64) -> bool {
    h != 0 && h != INVALID_HANDLE_VALUE && h.is_multiple_of(8) && read_u64(h) == MAGIC
}

/// `BOOL FindNextFileW(HANDLE hFindFile, LPWIN32_FIND_DATAW lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileW(h: u64, data: u64) -> u32 {
    if !valid(h) {
        return fail(err::INVALID_HANDLE);
    }
    match next(h, data) {
        Ok(()) => TRUE,
        Err(s) if s == NtStatus::NO_MORE_FILES.to_raw() => fail(err::NO_MORE_FILES),
        Err(s) => base::bool_of(s),
    }
}

/// `BOOL FindClose(HANDLE hFindFile)`
#[unsafe(no_mangle)]
pub extern "system" fn FindClose(h: u64) -> u32 {
    if !valid(h) {
        return fail(err::INVALID_HANDLE);
    }
    close_state(h);
    TRUE
}

/// Convert a `WIN32_FIND_DATAW` to a `WIN32_FIND_DATAA`.
fn to_ansi(w: u64, a: u64) {
    ptr::copy(a, w, 44);
    base::to_ansi(w + 44, ptr::wcslen(w + 44), a + 44, 260);
    base::to_ansi(w + 564, ptr::wcslen(w + 564).min(13), a + 304, 14);
}

/// `HANDLE FindFirstFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExA(name: u64, level: u32, data: u64, op: u32, filter: u64, flags: u32) -> u64 {
    let (Some(w), Some(d)) = (Wide::from_ansi(name), Block::new(592)) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return INVALID_HANDLE_VALUE;
    };
    let h = FindFirstFileExW(w.ptr(), level, d.0, op, filter, flags);
    if h != INVALID_HANDLE_VALUE {
        to_ansi(d.0, data);
    }
    h
}

/// `HANDLE FindFirstFileA(LPCSTR lpFileName, LPWIN32_FIND_DATAA lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileA(name: u64, data: u64) -> u64 {
    FindFirstFileExA(name, 0, data, 0, 0, 0)
}

/// `BOOL FindNextFileA(HANDLE hFindFile, LPWIN32_FIND_DATAA lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileA(h: u64, data: u64) -> u32 {
    let Some(d) = Block::new(592) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let r = FindNextFileW(h, d.0);
    if r != FALSE {
        to_ansi(d.0, data);
    }
    r
}
