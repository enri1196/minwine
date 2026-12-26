//! `FindFirstFile` and friends over `NtQueryDirectoryFile`, and
//! `FindFirstStreamW` and `FindNextStreamW` over `FileStreamInformation`, and
//! `FindFirstFileNameW` and `FindNextFileNameW` over minwine's list of a file's
//! names (D1304).
//!
//! The expression is translated as Windows does: `*.*` is `*`; `?` is
//! `DOS_QM`; `*` before a `.` is `DOS_STAR`; a `.` before `?`, `*` or the
//! end is `DOS_DOT`. A find handle is a process-heap block holding the
//! directory handle and a buffer of entries. A stream find handle is a
//! process-heap block holding every stream entry; `FindClose` closes them all.

use core::mem::{offset_of, size_of};

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, GuestSlice, addr_of, write_u16};
use nt_types::NtStatus;
use nt_types::abi::{
    FileBothDirInformation, FileDirectoryInformation, FileFullDirInformation, FileStreamInformation, FileTime,
    Win32FindDataW, Win32FindStreamData,
};
use nt_types::file::{access as acc, attribute, fsctl, info_class as ic, options as opt, share};

use crate::base::{
    self, BuffPtr, FALSE, INVALID_HANDLE_VALUE, IoStatusBlock, NtPath, TRUE, UnicodeString, Wide, err, fail,
};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// Marks a live find handle.
const MAGIC: u64 = 0x4846_4E49_4D57_0001;
const BUFFER: u32 = 64 * 1024;

nt_types::abi_struct! {
    #[layout(size = 48, no_padding)]
    /// The find handle: a 48-byte process-heap block a program can see in a
    /// heap walk, whose address is the handle (D688 rules 3 and 4). `magic`
    /// is first: `valid` reads it from any value a program passes. Reached
    /// through `GuestPtr` field projections only; `HeapBlock` owns it.
    #[repr(C)]
    struct FindState {
        /// [`MAGIC`] while the handle is live; cleared first by `close_state`.
        magic: u64 = 0,
        /// The directory handle.
        dir: u64 = 8,
        /// The entry buffer, a [`BUFFER`]-byte `HeapBlock`.
        buffer: u64 = 16,
        /// The next entry's offset in the buffer.
        next: u64 = 24,
        /// The bytes the buffer holds.
        valid: u64 = 32,
        /// The directory information class.
        class: u64 = 40,
    }
}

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

/// Fill a `WIN32_FIND_DATAW` from a directory entry of `class`: field by
/// field, as the bytes after the name's NUL are left as they are.
fn fill(data: u64, entry: u64, class: u32) {
    let d = GuestPtr::<Win32FindDataW>::new(data);
    // Both classes start with `FILE_DIRECTORY_INFORMATION`'s fields; the
    // name follows the class's fixed part.
    let e = GuestPtr::<FileDirectoryInformation>::new(entry);
    let name_at = if class == ic::FILE_BOTH_DIRECTORY_INFORMATION {
        size_of::<FileBothDirInformation>()
    } else {
        size_of::<FileFullDirInformation>()
    };
    field!(d, Win32FindDataW.file_attributes).write(field!(e, FileDirectoryInformation.file_attributes).read());
    let time = |t: GuestPtr<i64>| FileTime::from_ticks(t.read() as u64);
    field!(d, Win32FindDataW.creation_time).write(time(field!(e, FileDirectoryInformation.creation_time)));
    field!(d, Win32FindDataW.last_access_time).write(time(field!(e, FileDirectoryInformation.last_access_time)));
    field!(d, Win32FindDataW.last_write_time).write(time(field!(e, FileDirectoryInformation.last_write_time)));
    let eof = field!(e, FileDirectoryInformation.end_of_file).read() as u64;
    field!(d, Win32FindDataW.file_size_high).write((eof >> 32) as u32);
    field!(d, Win32FindDataW.file_size_low).write(eof as u32);
    // A reparse point's tag, which both classes carry in `EaSize` (run
    // 48995863837 `find reserved0=0xa000000c`, D833).
    let attributes = field!(e, FileDirectoryInformation.file_attributes).read();
    let tag = if attributes & attribute::REPARSE_POINT != 0 {
        field!(GuestPtr::<FileFullDirInformation>::new(entry), FileFullDirInformation.ea_size).read()
    } else {
        0
    };
    field!(d, Win32FindDataW.reserved0).write(tag);
    field!(d, Win32FindDataW.reserved1).write(0);
    let name = GuestSlice::from(field!(d, Win32FindDataW.file_name));
    let n = (field!(e, FileDirectoryInformation.file_name_length).read() as usize / 2).min(name.len() - 1);
    ptr::copy(name.ptr().addr(), entry + name_at as u64, 2 * n as u64);
    name.set(n, 0);
    // No 8.3 names (cAlternateFileName is empty).
    GuestSlice::from(field!(d, Win32FindDataW.alternate_file_name)).fill(0);
}

/// Query the next batch; Err is the NTSTATUS.
fn refill(state: GuestPtr<FindState>, name: u64, restart: bool) -> Result<(), u32> {
    let mut iosb = IoStatusBlock::default();
    let s = imports::NtQueryDirectoryFile(
        field!(state, FindState.dir).read(),
        0,
        0,
        0,
        addr_of(&mut iosb),
        field!(state, FindState.buffer).read(),
        BUFFER,
        field!(state, FindState.class).read() as u32,
        0,
        name,
        restart as u8,
    );
    if s != 0 {
        return Err(s);
    }
    field!(state, FindState.next).write(0);
    field!(state, FindState.valid).write(nt_types::wide(iosb.information));
    Ok(())
}

/// The next entry, filled into `data`.
fn next(state: GuestPtr<FindState>, data: u64) -> Result<(), u32> {
    let (next, valid) = (field!(state, FindState.next), field!(state, FindState.valid));
    if next.read() >= valid.read() {
        refill(state, 0, false)?;
    }
    let buf = field!(state, FindState.buffer).read();
    let at = buf + next.read();
    fill(data, at, field!(state, FindState.class).read() as u32);
    let step = field!(GuestPtr::<FileDirectoryInformation>::new(at), FileDirectoryInformation.next_entry_offset).read();
    let step = u64::from(step);
    next.write(if step == 0 { valid.read() } else { next.read() + step });
    Ok(())
}

/// Close the find handle `state` and free it and its buffer, which
/// `FindFirstFileExW` handed out.
fn close_state(state: GuestPtr<FindState>) {
    field!(state, FindState.magic).write(0);
    base::close(field!(state, FindState.dir).read());
    drop(HeapBlock::from_raw(field!(state, FindState.buffer).read()));
    drop(HeapBlock::from_raw(state.addr()));
}

/// `HANDLE FindFirstFileExW(LPCWSTR lpFileName, FINDEX_INFO_LEVELS fInfoLevelId,
/// LPVOID lpFindFileData, FINDEX_SEARCH_OPS fSearchOp, LPVOID lpSearchFilter,
/// DWORD dwAdditionalFlags)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExW(name: Ptr, level: u32, data: Ptr, op: u32, filter: Ptr, _flags: u32) -> u64 {
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    let filter = nt_types::wide(filter);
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
    let split = (0..n).rev().find(|&i| matches!(GuestPtr::<u16>::new(name).add(i).read(), 0x5C | 0x2F | 0x3A));
    let (dir_len, pat_start) = match split {
        Some(i) => (i + 1, i + 1),
        None => (0, 0),
    };
    if pat_start >= n {
        return invalid(err::FILE_NOT_FOUND);
    }
    let Some(dir) = HeapBlock::new(2 * (dir_len as u64 + 2)) else { return invalid(err::NOT_ENOUGH_MEMORY) };
    if dir_len == 0 {
        write_u16(dir.addr(), b'.' as u16);
        GuestPtr::<u16>::new(dir.addr()).add(1).write(0);
    } else {
        ptr::copy(dir.addr(), name, 2 * dir_len as u64);
        GuestPtr::<u16>::new(dir.addr()).add(dir_len).write(0);
    }
    let mut path = match NtPath::new(dir.addr()) {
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
    let (Some(state), Some(buffer), Some(pat)) =
        (HeapBlock::new(size_of::<FindState>() as u64), HeapBlock::new(BUFFER as u64), HeapBlock::new(2 * plen as u64))
    else {
        base::close(handle);
        return invalid(err::NOT_ENOUGH_MEMORY);
    };
    let src: [u16; 260] =
        core::array::from_fn(|i| if i < plen { GuestPtr::<u16>::new(name).add(pat_start + i).read() } else { 0 });
    let mut out = [0u16; 260];
    let tlen = if plen <= 260 { translate(&src[..plen], &mut out) } else { 0 };
    for (i, &c) in out[..tlen].iter().enumerate() {
        GuestPtr::<u16>::new(pat.addr()).add(i).write(c);
    }
    let mut expr = UnicodeString::counted(BuffPtr::new(pat.addr()), tlen);
    // The state outlives this call (it is the handle, its buffer with it):
    // `close_state` frees them.
    let st = GuestPtr::<FindState>::new(state.into_raw());
    field!(st, FindState.magic).write(MAGIC);
    field!(st, FindState.dir).write(handle);
    field!(st, FindState.buffer).write(buffer.into_raw());
    field!(st, FindState.class).write(class as u64);
    let first = refill(st, addr_of(&mut expr), true).and_then(|()| next(st, data));
    if let Err(s) = first {
        close_state(st);
        if s == NtStatus::NO_SUCH_FILE.to_raw() || s == NtStatus::NO_MORE_FILES.to_raw() {
            return invalid(err::FILE_NOT_FOUND);
        }
        base::nt_error(s);
        return INVALID_HANDLE_VALUE;
    }
    st.addr()
}

/// `HANDLE FindFirstFileW(LPCWSTR lpFileName, LPWIN32_FIND_DATAW lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileW(name: Ptr, data: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    FindFirstFileExW(nt_types::narrow(name), 0, nt_types::narrow(data), 0, 0, 0)
}

fn valid(h: u64) -> bool {
    h != 0
        && h != INVALID_HANDLE_VALUE
        && h.is_multiple_of(8)
        && field!(GuestPtr::<FindState>::new(h), FindState.magic).read() == MAGIC
}

/// `BOOL FindNextFileW(HANDLE hFindFile, LPWIN32_FIND_DATAW lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileW(h: SPtr, data: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let data = nt_types::wide(data);
    if !valid(h) {
        return fail(err::INVALID_HANDLE);
    }
    match next(GuestPtr::new(h), data) {
        Ok(()) => TRUE,
        Err(s) if s == NtStatus::NO_MORE_FILES.to_raw() => fail(err::NO_MORE_FILES),
        Err(s) => base::bool_of(s),
    }
}

/// `BOOL FindClose(HANDLE hFindFile)`: a file, a stream or a file name find
/// handle.
#[unsafe(no_mangle)]
pub extern "system" fn FindClose(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if valid(h) {
        close_state(GuestPtr::new(h));
    } else if let Some(names) = names_of(h) {
        field!(names, NameFind.magic).write(0);
        drop(HeapBlock::from_raw(h));
    } else if valid_stream(h) {
        field!(GuestPtr::<StreamFind>::new(h), StreamFind.magic).write(0);
        drop(HeapBlock::from_raw(h));
    } else {
        return fail(err::INVALID_HANDLE);
    }
    TRUE
}

// ------------------------------------------------------------ streams

/// Marks a live stream find handle.
const STREAM_MAGIC: u64 = 0x4846_4E49_4D57_0002;

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// The stream find handle: a process-heap block whose address is the
    /// handle (D688 rules 3 and 4), this 24-byte header followed by every
    /// `FILE_STREAM_INFORMATION` entry. `magic` is first: `valid_stream`
    /// reads it from any value a program passes. Reached through `GuestPtr`
    /// field projections only; `HeapBlock` owns it.
    #[repr(C)]
    struct StreamFind {
        /// [`STREAM_MAGIC`] while the handle is live; cleared first by
        /// `FindClose`.
        magic: u64 = 0,
        /// The next entry's offset after the header.
        next: u64 = 8,
        /// The entries' bytes.
        end: u64 = 16,
    }
}

/// The largest `FileStreamInformation` answer asked for.
const STREAM_BUFFER_MAX: u64 = 1 << 20;

fn valid_stream(h: u64) -> bool {
    h != 0
        && h != INVALID_HANDLE_VALUE
        && h.is_multiple_of(8)
        && field!(GuestPtr::<StreamFind>::new(h), StreamFind.magic).read() == STREAM_MAGIC
}

/// The next stream entry, filled into a `WIN32_FIND_STREAM_DATA` field by
/// field (the bytes after the name's NUL are left as they are); false at
/// the end.
fn next_stream(state: GuestPtr<StreamFind>, data: u64) -> bool {
    let (at, end) = (field!(state, StreamFind.next).read(), field!(state, StreamFind.end).read());
    if at >= end {
        return false;
    }
    // The entries follow the header.
    let entry = GuestPtr::<FileStreamInformation>::new(state.add(1).addr() + at);
    let d = GuestPtr::<Win32FindStreamData>::new(data);
    field!(d, Win32FindStreamData.stream_size).write(field!(entry, FileStreamInformation.stream_size).read());
    let name = GuestSlice::from(field!(d, Win32FindStreamData.stream_name));
    let n = (field!(entry, FileStreamInformation.stream_name_length).read() as usize / 2).min(name.len() - 1);
    // The name follows the fixed part.
    ptr::copy(name.ptr().addr(), entry.add(1).addr(), 2 * n as u64);
    name.set(n, 0);
    let step = u64::from(field!(entry, FileStreamInformation.next_entry_offset).read());
    field!(state, StreamFind.next).write(if step == 0 { end } else { at + step });
    true
}

/// `FileStreamInformation` of an open file, grown until it fits: the
/// buffer and the bytes it holds, or the NTSTATUS.
fn query_streams(file: u64) -> Result<(HeapBlock, u64), u32> {
    let mut size = 4096;
    loop {
        let b = HeapBlock::new(size).ok_or(NtStatus::NO_MEMORY.to_raw())?;
        let mut iosb = IoStatusBlock::default();
        let s = imports::NtQueryInformationFile(
            file,
            addr_of(&mut iosb),
            b.addr(),
            size as u32,
            ic::FILE_STREAM_INFORMATION,
        );
        match NtStatus(s) {
            NtStatus::SUCCESS => return Ok((b, nt_types::wide(iosb.information))),
            NtStatus::BUFFER_OVERFLOW if size < STREAM_BUFFER_MAX => size *= 2,
            _ => return Err(s),
        }
    }
}

/// `HANDLE FindFirstStreamW(LPCWSTR lpFileName, STREAM_INFO_LEVELS InfoLevel,
/// LPVOID lpFindStreamData, DWORD dwFlags)`. A file's streams, the unnamed
/// `::$DATA` first; a file system with no alternate data streams (ours)
/// has only that one. A directory has none: `ERROR_HANDLE_EOF`.
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstStreamW(name: Ptr, level: u32, data: Ptr, flags: u32) -> u64 {
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    let invalid = |e: u32| {
        base::set_error(e);
        INVALID_HANDLE_VALUE
    };
    // FindStreamInfoStandard is the only level; the flags are reserved.
    if level != 0 || flags != 0 {
        return invalid(err::INVALID_PARAMETER);
    }
    let file = match base::open_dos(name, acc::FILE_READ_ATTRIBUTES, opt::FILE_OPEN_FOR_BACKUP_INTENT) {
        Ok(h) => h,
        Err(s) => {
            base::nt_error(s);
            return INVALID_HANDLE_VALUE;
        }
    };
    let streams = query_streams(file);
    base::close(file);
    let (buf, n) = match streams {
        Ok(r) => r,
        Err(s) => {
            base::nt_error(s);
            return INVALID_HANDLE_VALUE;
        }
    };
    if n == 0 {
        return invalid(err::HANDLE_EOF);
    }
    let Some(state) = HeapBlock::new(size_of::<StreamFind>() as u64 + n) else {
        return invalid(err::NOT_ENOUGH_MEMORY);
    };
    // The handle, until `FindClose`.
    let st = GuestPtr::<StreamFind>::new(state.into_raw());
    field!(st, StreamFind.magic).write(STREAM_MAGIC);
    field!(st, StreamFind.next).write(0);
    field!(st, StreamFind.end).write(n);
    ptr::copy(st.add(1).addr(), buf.addr(), n);
    next_stream(st, data);
    st.addr()
}

/// `BOOL FindNextStreamW(HANDLE hFindStream, LPVOID lpFindStreamData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextStreamW(h: SPtr, data: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let data = nt_types::wide(data);
    if !valid_stream(h) {
        return fail(err::INVALID_HANDLE);
    }
    if next_stream(GuestPtr::new(h), data) { TRUE } else { fail(err::HANDLE_EOF) }
}

// ------------------------------------------------------------ hard links

/// Marks a live file name find handle.
const NAMES_MAGIC: u64 = 0x4846_4E49_4D57_0003;

nt_types::abi_struct! {
    #[layout(size = 24, no_padding)]
    /// A file name find handle (D1304), a process-heap block as
    /// [`StreamFind`]: this header, then the names as units, each with a NUL.
    #[repr(C)]
    struct NameFind {
        /// [`NAMES_MAGIC`] while the handle is live.
        magic: u64 = 0,
        /// Where the next name begins, and where they end, in units.
        next: u64 = 8,
        end: u64 = 16,
    }
}

fn names_of(h: u64) -> Option<GuestPtr<NameFind>> {
    let find = GuestPtr::<NameFind>::new(h);
    let live = h != 0 && h != INVALID_HANDLE_VALUE && h.is_multiple_of(8);
    (live && field!(find, NameFind.magic).read() == NAMES_MAGIC).then_some(find)
}

/// Store the next name in the `*size` units at `out`; `*size` becomes the
/// units it takes with its NUL (Learn, when they are too few; on success it is
/// inferred).
fn next_name(find: GuestPtr<NameFind>, size: u64, out: u64) -> Result<(), u32> {
    let next = field!(find, NameFind.next);
    let (at, end) = (next.read(), field!(find, NameFind.end).read());
    if at >= end {
        return Err(err::HANDLE_EOF);
    }
    let name = find.add(1).cast::<u16>().add(at as usize).addr();
    let n = ptr::wcslen(name) + 1;
    let room = ptr::read_u32(size) as usize;
    ptr::write_u32(size, n as u32);
    if n > room {
        return Err(err::MORE_DATA);
    }
    ptr::copy(out, name, 2 * n as u64);
    next.write(at + n as u64);
    Ok(())
}

/// A new find handle over the names of the open file `file`.
fn file_names(file: u64) -> Result<HeapBlock, u32> {
    let head = size_of::<NameFind>() as u64;
    let mut size = 4096;
    let (block, n) = loop {
        let b = HeapBlock::new(head + size).ok_or(NtStatus::NO_MEMORY.to_raw())?;
        let mut iosb = IoStatusBlock::default();
        let code = fsctl::MINWINE_LINK_NAMES;
        let at = b.addr() + head;
        match NtStatus(imports::NtFsControlFile(file, 0, 0, 0, addr_of(&mut iosb), code, 0, 0, at, size as u32)) {
            NtStatus::SUCCESS => break (b, nt_types::wide(iosb.information) / 2),
            NtStatus::BUFFER_OVERFLOW if size < STREAM_BUFFER_MAX => size *= 2,
            s => return Err(s.to_raw()),
        }
    };
    let find = GuestPtr::<NameFind>::new(block.addr());
    field!(find, NameFind.magic).write(NAMES_MAGIC);
    field!(find, NameFind.next).write(0);
    field!(find, NameFind.end).write(n);
    let names = GuestSlice::new(find.add(1).cast::<u16>(), n as usize).iter().filter(|&c| c == 0).count();
    // FILE_STANDARD_INFORMATION: the number of links at byte 16, a directory
    // at 21.
    if let Ok(s) = crate::file::query::<3>(file, ic::FILE_STANDARD_INFORMATION)
        && (s[2] >> 40) & 0xFF == 0
        && (s[2] & 0xFFFF_FFFF) as usize > names
    {
        guest_common::log::log(&[b"FindFirstFileName: the file has more names than were found"]);
    }
    Ok(block)
}

/// `HANDLE FindFirstFileNameW(LPCWSTR lpFileName, DWORD dwFlags, LPDWORD
/// StringLength, PWSTR LinkName)` (D1304): the names of a file, each from the
/// root of its volume (`\dir\file`), the one it is opened by first. The names
/// are looked for in the prefix's drive; of a file of Z: only those in its
/// directory are found. Flags are `ERROR_INVALID_PARAMETER`, as NULL pointers
/// (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileNameW(name: Ptr, flags: u32, size: Ptr, out: Ptr) -> u64 {
    let (name, size, out) = (nt_types::wide(name), nt_types::wide(size), nt_types::wide(out));
    let invalid = |e: u32| {
        base::set_error(e);
        INVALID_HANDLE_VALUE
    };
    if name == 0 || flags != 0 || size == 0 || out == 0 && ptr::read_u32(size) != 0 {
        return invalid(err::INVALID_PARAMETER);
    }
    let options = opt::FILE_OPEN_FOR_BACKUP_INTENT | opt::FILE_OPEN_REPARSE_POINT;
    let names = base::open_dos(name, acc::FILE_READ_ATTRIBUTES, options).and_then(|h| {
        let names = file_names(h);
        base::close(h);
        names
    });
    match names {
        Ok(block) => match next_name(GuestPtr::new(block.addr()), size, out) {
            // The handle, until `FindClose`.
            Ok(()) => block.into_raw(),
            Err(e) => invalid(e),
        },
        Err(s) => {
            base::nt_error(s);
            INVALID_HANDLE_VALUE
        }
    }
}

/// `BOOL FindNextFileNameW(HANDLE hFindStream, LPDWORD StringLength, PWSTR
/// LinkName)`: `ERROR_HANDLE_EOF` after the last (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileNameW(h: SPtr, size: Ptr, out: Ptr) -> u32 {
    let Some(find) = names_of(nt_types::wide_s(h)) else { return fail(err::INVALID_HANDLE) };
    let (size, out) = (nt_types::wide(size), nt_types::wide(out));
    if size == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    match next_name(find, size, out) {
        Ok(()) => TRUE,
        Err(e) => fail(e),
    }
}

/// Convert a `WIN32_FIND_DATAW` to a `WIN32_FIND_DATAA`: the fields
/// before the name as they are, then the two names (`cFileName` at 44 and
/// `cAlternateFileName` at 304 in the ANSI struct).
fn to_ansi(w: u64, a: u64) {
    let wd = GuestPtr::<Win32FindDataW>::new(w);
    let (name, alt) =
        (field!(wd, Win32FindDataW.file_name).addr(), field!(wd, Win32FindDataW.alternate_file_name).addr());
    ptr::copy(a, w, offset_of!(Win32FindDataW, file_name) as u64);
    base::to_ansi(name, ptr::wcslen(name), a + 44, 260);
    base::to_ansi(alt, ptr::wcslen(alt).min(13), a + 304, 14);
}

/// `HANDLE FindFirstFileExA(...)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileExA(name: Ptr, level: u32, data: Ptr, op: u32, filter: Ptr, flags: u32) -> u64 {
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    let filter = nt_types::wide(filter);
    let (Some(w), Some(d)) = (Wide::from_ansi(name), HeapBlock::new(size_of::<Win32FindDataW>() as u64)) else {
        base::set_error(err::NOT_ENOUGH_MEMORY);
        return INVALID_HANDLE_VALUE;
    };
    let h = FindFirstFileExW(
        nt_types::narrow(w.ptr()),
        level,
        nt_types::narrow(d.addr()),
        op,
        nt_types::narrow(filter),
        flags,
    );
    if h != INVALID_HANDLE_VALUE {
        to_ansi(d.addr(), data);
    }
    h
}

/// `HANDLE FindFirstFileA(LPCSTR lpFileName, LPWIN32_FIND_DATAA lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindFirstFileA(name: Ptr, data: Ptr) -> u64 {
    let name = nt_types::wide(name);
    let data = nt_types::wide(data);
    FindFirstFileExA(nt_types::narrow(name), 0, nt_types::narrow(data), 0, 0, 0)
}

/// `BOOL FindNextFileA(HANDLE hFindFile, LPWIN32_FIND_DATAA lpFindFileData)`
#[unsafe(no_mangle)]
pub extern "system" fn FindNextFileA(h: SPtr, data: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let data = nt_types::wide(data);
    let Some(d) = HeapBlock::new(size_of::<Win32FindDataW>() as u64) else { return fail(err::NOT_ENOUGH_MEMORY) };
    let r = FindNextFileW(nt_types::narrow(h), nt_types::narrow(d.addr()));
    if r != FALSE {
        to_ansi(d.addr(), data);
    }
    r
}
