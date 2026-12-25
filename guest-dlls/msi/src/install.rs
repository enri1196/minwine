//! The install API (M11, installer slice 3d, D925, D926): `MsiInstallProduct`,
//! `MsiConfigureProduct`, the UI and log settings, and the product queries,
//! over the msi-install crate.
//!
//! msi-install runs the install; this module gives it the package (read on
//! the host through `MinwineMsi`, D921) and the machine (kernelbase's
//! registry and file calls), and the system properties and environment of
//! the calling process.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use nt_types::{Ptr, SPtr};

use guest_common::ptr::{GuestPtr, GuestSlice, addr_of};
use guest_common::sync::SpinLock;
use msi_install::{Field, FileInfo, FileSource, Init, Key, Machine, Package, Root, Table, Text, query};
use nt_types::abi::{
    OsVersionInfoExW, Plain, ProcessInformation, StartupInfoW, SystemInfo, VsFixedFileInfo, Win32FileAttributeData,
    Win32FindDataW,
};
use nt_types::msi::{
    FileRequest, RowsHeader, RowsRequest, SummaryEntry, SummaryHeader, ValueHeader, op, reason, value_tag, vt,
};

use crate::host::{self, Bytes};
use crate::imports::{self as k, ProcessHeap};
use crate::text::{self, Wide};
use crate::{ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS};

type H = ProcessHeap;

fn heap() -> H {
    ProcessHeap::new()
}

// Win32 and Windows Installer errors (Learn, "System Error Codes").
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_BAD_EXE_FORMAT: u32 = 193;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_INSTALL_FAILURE: u32 = 1603;
const ERROR_UNKNOWN_PRODUCT: u32 = 1605;
const ERROR_INSTALL_ALREADY_RUNNING: u32 = 1618;
const ERROR_INSTALL_PACKAGE_INVALID: u32 = 1620;

// `INSTALLSTATE`.
const INSTALLSTATE_INVALIDARG: i32 = -2;
const INSTALLSTATE_UNKNOWN: i32 = -1;
const INSTALLSTATE_ABSENT: i32 = 2;
const INSTALLSTATE_DEFAULT: i32 = 5;

// `INSTALLUILEVEL`.
const INSTALLUILEVEL_NOCHANGE: u32 = 0;
const INSTALLUILEVEL_DEFAULT: u32 = 1;
const INSTALLUILEVEL_NONE: u32 = 2;
const INSTALLUILEVEL_FULL: u32 = 5;
/// The flags that may join a level (`msi.h`).
const INSTALLUILEVEL_FLAGS: u32 = 0x40 | 0x80 | 0x100 | 0x200 | 0x400;

/// `INSTALLLOGATTRIBUTES_APPEND`.
const LOG_APPEND: u32 = 1;

// Files.
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const FILE_END: u32 = 2;
/// `LOAD_WITH_ALTERED_SEARCH_PATH`: the DLL's own folder first for its
/// dependencies.
const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x8;
/// `WaitForSingleObject`'s `INFINITE` and `WAIT_FAILED`.
const INFINITE: u32 = 0xFFFF_FFFF;
const WAIT_FAILED: u32 = 0xFFFF_FFFF;
const INVALID_HANDLE_VALUE: u64 = u64::MAX;

// Registry.
const HKEY_CLASSES_ROOT: u64 = 0xFFFF_FFFF_8000_0000;
const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;
const KEY_ENUMERATE_SUB_KEYS: u32 = 0x8;
const KEY_ALL_ACCESS: u32 = 0xF003F;
const KEY_WOW64_64KEY: u32 = 0x100;
const KEY_WOW64_32KEY: u32 = 0x200;

/// The UI level `MsiSetInternalUI` set. minwine shows no installer UI:
/// every level runs as `INSTALLUILEVEL_NONE` (D925).
static UI_LEVEL: AtomicU32 = AtomicU32::new(INSTALLUILEVEL_DEFAULT);
/// The log `MsiEnableLog` set: the file, and whether to append: asked for,
/// or because this process has written to it since.
static LOG: SpinLock<Option<(Wide, bool)>> = SpinLock::new(None);
/// An install is running in this process.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The running install's host package, 0 when none: a custom action's
/// session reads it (D930).
static PACKAGE: AtomicU64 = AtomicU64::new(0);
/// The running install's log file handle while a custom action runs, 0
/// otherwise.
static ACTION_LOG: AtomicU64 = AtomicU64::new(0);

/// The running install's host package, for a custom action's session.
pub(crate) fn package_of_install() -> u64 {
    PACKAGE.load(Ordering::Relaxed)
}

/// One line in the running install's log, from a custom action.
pub(crate) fn log_line(line: &str) {
    let log = ACTION_LOG.load(Ordering::Relaxed);
    if log != 0 {
        let mut m = NtMachine { log };
        m.log(line);
        // The handle belongs to the install's machine: dropping this copy
        // would close it.
        core::mem::forget(m);
    }
}

// ---------------------------------------------------------------- strings

pub(crate) fn as_str(t: &[u8]) -> &str {
    core::str::from_utf8(t).unwrap_or("")
}

/// `s` as NUL-terminated UTF-16.
pub(crate) fn wz(s: &str) -> Option<Wide> {
    let mut w = text::wide_of_utf8(s.as_bytes())?;
    w.try_reserve_exact(1).ok()?;
    w.push(0);
    Some(w)
}

/// `w` with a NUL.
fn wz_of(w: &[u16]) -> Option<Wide> {
    let mut z = text::wide();
    z.try_reserve_exact(w.len() + 1).ok()?;
    z.extend_from_slice(w);
    z.push(0);
    Some(z)
}

fn bytes_of(s: &[u8]) -> Option<Bytes> {
    let mut b = host::bytes();
    b.try_reserve_exact(s.len()).ok()?;
    b.extend_from_slice(s);
    Some(b)
}

pub(crate) fn last_error() -> u32 {
    match k::GetLastError() {
        0 => ERROR_INSTALL_FAILURE,
        e => e,
    }
}

// ---------------------------------------------------------------- package

/// The package, read on the host; uncompressed files and external
/// cabinets from its folder.
struct HostPackage {
    id: u64,
    /// The package's folder, with its trailing `\`.
    folder: Bytes,
    /// The host's SUMMARY answer.
    summary: Bytes,
}

/// A summary property: its entry and, for a string, its bytes.
fn summary_find(answer: &[u8], pid: u32) -> Option<(SummaryEntry, &[u8])> {
    let header = SummaryHeader::read_from(answer)?;
    let mut at = SummaryHeader::SIZE;
    for _ in 0..header.count {
        let e = SummaryEntry::read_from(answer.get(at..)?)?;
        at += SummaryEntry::SIZE;
        let text: &[u8] = if e.vt == vt::LPSTR {
            let s = answer.get(at..at + e.value as usize)?;
            at += e.value as usize;
            s
        } else {
            &[]
        };
        if e.pid == pid {
            return Some((e, text));
        }
    }
    None
}

/// A host error as the install's: memory, or a failed install.
fn host_error(e: u32) -> u32 {
    if e == ERROR_NOT_ENOUGH_MEMORY { e } else { ERROR_INSTALL_FAILURE }
}

impl HostPackage {
    /// One row of `count` values at `at` in `rest`.
    fn row(rest: &[u8], at: &mut usize, count: u32) -> Option<Vec<Field<H>, H>> {
        let mut row = Vec::new_in(heap());
        row.try_reserve_exact(count as usize).ok()?;
        for _ in 0..count {
            let v = ValueHeader::read_from(rest.get(*at..)?)?;
            *at += ValueHeader::SIZE;
            row.push(match v.tag {
                value_tag::NULL => Field::Null,
                value_tag::INT => Field::Int(v.value as i32),
                value_tag::STRING | value_tag::STREAM => {
                    let s = rest.get(*at..*at + v.value as usize)?;
                    *at += v.value as usize;
                    // A stream column: the install reads none.
                    if v.tag == value_tag::STRING { Field::Str(bytes_of(s)?) } else { Field::Null }
                }
                _ => return None,
            });
        }
        Some(row)
    }

    /// The file `path` of the package's folder, appended to `out`.
    fn folder_file(&self, path: &str, out: &mut Text<H>) -> Result<(), u32> {
        let mut full = bytes_of(&self.folder).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        full.extend_from_slice(path.as_bytes());
        read_file(as_str(&full), out)
    }
}

impl Package<H> for HostPackage {
    fn table(&mut self, name: &str) -> Result<Option<Table<H>>, u32> {
        let Some((count, described)) = crate::table_columns(self.id, name.as_bytes()).map_err(host_error)? else {
            return Ok(None);
        };
        let mut columns = Vec::new_in(heap());
        let mut ok = true;
        crate::each_column(&described, count, |_, n| match bytes_of(n) {
            Some(b) => columns.push(b),
            None => ok = false,
        });
        if !ok || columns.len() != count as usize {
            return Err(ERROR_INSTALL_FAILURE);
        }
        let mut rows = Vec::new_in(heap());
        let mut first = 0u32;
        loop {
            let mut input = host::bytes();
            if input.try_reserve(RowsRequest::SIZE).is_err() {
                return Err(ERROR_NOT_ENOUGH_MEMORY);
            }
            input.resize(RowsRequest::SIZE, 0);
            RowsRequest { first, max: 0 }.write_to(&mut input);
            if !host::push_str(&mut input, name.as_bytes()) {
                return Err(ERROR_NOT_ENOUGH_MEMORY);
            }
            let (outcome, rest) = host::call(self.id, op::ROWS, &input, 1 << 16).map_err(host_error)?;
            if outcome.reason != reason::OK {
                return Err(ERROR_INSTALL_FAILURE);
            }
            let header = RowsHeader::read_from(&rest).ok_or(ERROR_INSTALL_FAILURE)?;
            let mut at = RowsHeader::SIZE;
            for _ in 0..header.count {
                rows.push(HostPackage::row(&rest, &mut at, count).ok_or(ERROR_INSTALL_FAILURE)?);
            }
            first += header.count;
            if first >= header.total || header.count == 0 {
                break;
            }
        }
        Ok(Some(Table { columns, rows }))
    }

    fn file(&mut self, source: FileSource<'_>, out: &mut Text<H>) -> Result<(), u32> {
        let (cabinet, key) = match source {
            FileSource::Uncompressed { path } => return self.folder_file(path, out),
            FileSource::Cabinet { cabinet, key } => (cabinet, key),
        };
        // `#name` is a stream of the package; another name, a file in the
        // package's folder, which the host reads through a handle.
        let (name, file) = match cabinet.strip_prefix('#') {
            Some(stream) => (stream, 0),
            None => {
                let mut full = bytes_of(&self.folder).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                full.extend_from_slice(cabinet.as_bytes());
                (cabinet, open_read(as_str(&full))?)
            }
        };
        let r = self.cabinet_file(name, file, key, out);
        if file != 0 {
            k::CloseHandle(file);
        }
        r
    }

    fn word_count(&mut self) -> i32 {
        // PID_WORDCOUNT.
        summary_find(&self.summary, 15).map_or(0, |(e, _)| e.value as i32)
    }

    fn package_code(&mut self, out: &mut Text<H>) {
        // PID_REVNUMBER.
        if let Some((_, code)) = summary_find(&self.summary, 9) {
            out.extend_from_slice(code);
        }
    }

    fn stream(&mut self, name: &str, out: &mut Text<H>) -> Result<(), u32> {
        let size = crate::stream_size(self.id, name.as_bytes()).ok_or(ERROR_FILE_NOT_FOUND)?;
        while (out.len() as u64) < size {
            let at = out.len() as u64;
            let room = (size - at).min(host::CHUNK) as usize;
            let (outcome, rest) = host::stream_chunk(self.id, name.as_bytes(), at, room).map_err(host_error)?;
            let data = rest.get(8..).unwrap_or(&[]);
            if outcome.reason != reason::OK || data.is_empty() {
                return Err(ERROR_INSTALL_FAILURE);
            }
            out.try_reserve(data.len()).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
            out.extend_from_slice(data);
        }
        Ok(())
    }
}

impl HostPackage {
    /// FILE: `key` of cabinet `name` (`file` its handle, or 0 for a
    /// stream), chunk by chunk.
    fn cabinet_file(&self, name: &str, file: u64, key: &str, out: &mut Text<H>) -> Result<(), u32> {
        let mut offset = 0u64;
        loop {
            let mut input = host::bytes();
            let size = FileRequest::SIZE + name.len() + key.len();
            if input.try_reserve_exact(size).is_err() {
                return Err(ERROR_NOT_ENOUGH_MEMORY);
            }
            input.resize(FileRequest::SIZE, 0);
            FileRequest { offset, cabinet_file: file, cabinet_len: name.len() as u32, key_len: key.len() as u32 }
                .write_to(&mut input);
            input.extend_from_slice(name.as_bytes());
            input.extend_from_slice(key.as_bytes());
            let room = nt_types::msi::MAX_TRANSFER as usize;
            let (outcome, rest) = host::call(self.id, op::FILE, &input, room).map_err(host_error)?;
            match outcome.reason {
                reason::OK => {}
                // The file is not in the cabinet (the install's message 1334).
                reason::NO_FILE => return Err(1334),
                _ => return Err(ERROR_INSTALL_FAILURE),
            }
            let total = u64::read_from(&rest).ok_or(ERROR_INSTALL_FAILURE)?;
            let data = &rest[8..];
            out.extend_from_slice(data);
            offset += data.len() as u64;
            if offset >= total {
                return Ok(());
            }
            if data.is_empty() {
                return Err(ERROR_INSTALL_FAILURE);
            }
        }
    }
}

// ---------------------------------------------------------------- files

/// Open `path` for reading.
fn open_read(path: &str) -> Result<u64, u32> {
    let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let h = k::CreateFileW(name.as_ptr() as u64, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if h == INVALID_HANDLE_VALUE || h == 0 {
        return Err(last_error());
    }
    Ok(h)
}

/// File `path`'s bytes, appended to `out`.
fn read_file(path: &str, out: &mut Text<H>) -> Result<(), u32> {
    let h = open_read(path)?;
    let r = read_all(h, out);
    k::CloseHandle(h);
    r
}

fn read_all(h: u64, out: &mut Text<H>) -> Result<(), u32> {
    let mut size = 0i64;
    if k::GetFileSizeEx(h, addr_of(&mut size)) == 0 {
        return Err(last_error());
    }
    let size = usize::try_from(size).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
    let start = out.len();
    if out.try_reserve_exact(size).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    out.resize(start + size, 0);
    let mut at = start;
    while at < out.len() {
        let want = (out.len() - at).min(1 << 30) as u32;
        let mut got = 0u32;
        if k::ReadFile(h, out[at..].as_mut_ptr() as u64, want, addr_of(&mut got), 0) == 0 {
            out.truncate(start);
            return Err(last_error());
        }
        if got == 0 {
            break;
        }
        at += got as usize;
    }
    out.truncate(at);
    Ok(())
}

pub(crate) fn write_all(h: u64, data: &[u8]) -> Result<(), u32> {
    let mut at = 0usize;
    while at < data.len() {
        // In pieces below the NT layer's 64 MiB bound on one write
        // (`nt_abi::Limits::max_io_len`): a package's file can be larger.
        let want = (data.len() - at).min(16 << 20) as u32;
        let mut put = 0u32;
        if k::WriteFile(h, data[at..].as_ptr() as u64, want, addr_of(&mut put), 0) == 0 || put == 0 {
            return Err(last_error());
        }
        at += put as usize;
    }
    Ok(())
}

/// `WIN32_FILE_ATTRIBUTE_DATA` of `path`.
fn attributes(path: &[u16]) -> Option<Win32FileAttributeData> {
    let mut d = Win32FileAttributeData::default();
    (k::GetFileAttributesExW(path.as_ptr() as u64, 0, addr_of(&mut d)) != 0).then_some(d)
}

/// `sub` of a version block: its bytes.
fn ver_query<'b>(block: &'b [u8], sub: &str) -> Option<&'b [u8]> {
    let sub = wz(sub)?;
    let (mut at, mut len) = (0u64, 0u32);
    let base = block.as_ptr() as u64;
    if k::VerQueryValueW(base, sub.as_ptr() as u64, addr_of(&mut at), addr_of(&mut len)) == 0 {
        return None;
    }
    let off = usize::try_from(at.checked_sub(base)?).ok()?;
    block.get(off..off + len as usize)
}

/// The file version (`dwFileVersionMS` high) and the first language of
/// `path`'s version resource.
fn version_of(path: &[u16]) -> (Option<u64>, Option<u16>) {
    let mut ignored = 0u32;
    let size = k::GetFileVersionInfoSizeExW(0, path.as_ptr() as u64, addr_of(&mut ignored));
    if size == 0 {
        return (None, None);
    }
    let mut block = host::bytes();
    if block.try_reserve_exact(size as usize).is_err() {
        return (None, None);
    }
    block.resize(size as usize, 0);
    if k::GetFileVersionInfoExW(0, path.as_ptr() as u64, 0, size, block.as_mut_ptr() as u64) == 0 {
        return (None, None);
    }
    let version = ver_query(&block, "\\")
        .and_then(VsFixedFileInfo::read_from)
        .map(|f| (u64::from(f.file_version_ms) << 32) | u64::from(f.file_version_ls));
    if version.is_none() {
        return (None, None);
    }
    let language = ver_query(&block, "\\VarFileInfo\\Translation").and_then(u16::read_from);
    (version, language)
}

// ---------------------------------------------------------------- machine

/// The machine: kernelbase's registry and files, and the log file.
struct NtMachine {
    /// The log file's handle, or 0.
    log: u64,
}

fn root(r: Root) -> u64 {
    HKEY_CLASSES_ROOT
        + match r {
            Root::ClassesRoot => 0,
            Root::CurrentUser => 1,
            Root::LocalMachine => 2,
            Root::Users => 3,
        }
}

fn view(key: Key<'_>) -> u32 {
    if key.wow64_32 { KEY_WOW64_32KEY } else { KEY_WOW64_64KEY }
}

fn open_key(key: Key<'_>, access: u32) -> Result<u64, u32> {
    let path = wz(key.path.trim_matches('\\')).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut h = 0u64;
    match k::RegOpenKeyExW(root(key.root), path.as_ptr() as u64, 0, access | view(key), addr_of(&mut h)) {
        0 => Ok(h),
        e => Err(e),
    }
}

/// Create `key` and its parents; its handle.
fn make_key(key: Key<'_>, access: u32) -> Result<u64, u32> {
    let path = wz(key.path.trim_matches('\\')).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut h = 0u64;
    match k::RegCreateKeyExW(root(key.root), path.as_ptr() as u64, 0, 0, 0, access | view(key), 0, addr_of(&mut h), 0) {
        0 => Ok(h),
        e => Err(e),
    }
}

/// Value `name` of open key `h`, appended to `out`: its type.
fn query_value(h: u64, name: &str, out: &mut Text<H>) -> Option<u32> {
    let name = wz(name)?;
    let n = name.as_ptr() as u64;
    loop {
        let (mut ty, mut len) = (0u32, 0u32);
        if k::RegQueryValueExW(h, n, 0, addr_of(&mut ty), 0, addr_of(&mut len)) != 0 {
            return None;
        }
        let start = out.len();
        out.try_reserve_exact(len as usize).ok()?;
        out.resize(start + len as usize, 0);
        let mut got = len;
        match k::RegQueryValueExW(h, n, 0, addr_of(&mut ty), out[start..].as_mut_ptr() as u64, addr_of(&mut got)) {
            0 => {
                out.truncate(start + (got.min(len) as usize));
                return Some(ty);
            }
            // The value grew between the two calls.
            ERROR_MORE_DATA => out.truncate(start),
            _ => {
                out.truncate(start);
                return None;
            }
        }
    }
}

impl NtMachine {
    /// The machine, with the log `MsiEnableLog` set opened.
    fn new() -> NtMachine {
        let log = match &mut *LOG.lock() {
            Some((path, append)) => {
                let h = k::CreateFileW(
                    path.as_ptr() as u64,
                    GENERIC_WRITE,
                    FILE_SHARE_READ,
                    0,
                    if *append { OPEN_ALWAYS } else { CREATE_ALWAYS },
                    FILE_ATTRIBUTE_NORMAL,
                    0,
                );
                *append = true;
                if h == INVALID_HANDLE_VALUE { 0 } else { h }
            }
            None => 0,
        };
        if log != 0 {
            let mut end = 0i64;
            k::SetFilePointerEx(log, 0, addr_of(&mut end), FILE_END);
            // The log is UTF-16, as Windows writes it (run 49606840429).
            if end == 0 {
                let _ = write_all(log, &[0xFF, 0xFE]);
            }
        }
        NtMachine { log }
    }

    /// A machine for the queries: no log.
    fn quiet() -> NtMachine {
        NtMachine { log: 0 }
    }
}

impl Drop for NtMachine {
    fn drop(&mut self) {
        if self.log != 0 {
            k::CloseHandle(self.log);
        }
    }
}

/// Load DLL `path`, call its export `entry` with the session `open` gives,
/// and unload it: the entry's return, or the Windows error that kept it
/// from running.
pub(crate) fn load_and_call(path: &str, entry: &str, open: impl FnOnce() -> Option<u32>) -> Result<u32, u32> {
    let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let module = k::LoadLibraryExW(name.as_ptr() as u64, 0, LOAD_WITH_ALTERED_SEARCH_PATH);
    if module == 0 {
        return Err(last_error());
    }
    let call = || {
        let mut proc_name = bytes_of(entry.as_bytes()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        proc_name.push(0);
        let f = k::GetProcAddress(module, proc_name.as_ptr() as u64);
        if f == 0 {
            return Err(last_error());
        }
        let h = open().ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        // `UINT __stdcall CustomAction(MSIHANDLE hInstall)`.
        Ok(guest_common::ptr::call1(f, u64::from(h)) as u32)
    };
    let result = call();
    k::FreeLibrary(module);
    result
}

/// Whether PE file `path` is for the other of the two widths minwine runs.
fn other_width(path: &str) -> bool {
    const I386: [u8; 2] = 0x14Cu16.to_le_bytes();
    const AMD64: [u8; 2] = 0x8664u16.to_le_bytes();
    let Some(h) = wz(path).and_then(|name| crate::open_file(&name[..name.len() - 1])) else { return false };
    let read = |at: i64, out: &mut [u8]| {
        let mut got = 0u32;
        k::SetFilePointerEx(h, at, 0, 0) != 0
            && k::ReadFile(h, out.as_mut_ptr() as u64, out.len() as u32, addr_of(&mut got), 0) != 0
            && got as usize == out.len()
    };
    // `e_lfanew`, then the PE signature and `Machine`.
    let (mut offset, mut head) = ([0u8; 4], [0u8; 6]);
    let ok = read(0x3C, &mut offset) && read(i64::from(u32::from_le_bytes(offset)), &mut head);
    k::CloseHandle(h);
    ok && head[..4] == *b"PE\0\0" && head[4..] == if WOW64 { AMD64 } else { I386 }
}

impl Machine<H> for NtMachine {
    fn read_value(&mut self, key: Key<'_>, name: &str, out: &mut Text<H>) -> Option<u32> {
        let h = open_key(key, KEY_QUERY_VALUE).ok()?;
        let r = query_value(h, name, out);
        k::RegCloseKey(h);
        r
    }

    fn write_value(&mut self, key: Key<'_>, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
        let h = make_key(key, KEY_SET_VALUE)?;
        let r = match wz(name) {
            Some(n) => k::RegSetValueExW(h, n.as_ptr() as u64, 0, ty, data.as_ptr() as u64, data.len() as u32),
            None => ERROR_NOT_ENOUGH_MEMORY,
        };
        k::RegCloseKey(h);
        if r == 0 { Ok(()) } else { Err(r) }
    }

    fn delete_value(&mut self, key: Key<'_>, name: &str) -> Result<(), u32> {
        let h = match open_key(key, KEY_SET_VALUE) {
            Ok(h) => h,
            Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
            Err(e) => return Err(e),
        };
        let r = match wz(name) {
            Some(n) => k::RegDeleteValueW(h, n.as_ptr() as u64),
            None => ERROR_NOT_ENOUGH_MEMORY,
        };
        k::RegCloseKey(h);
        if r == 0 || r == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(r) }
    }

    fn key_exists(&mut self, key: Key<'_>) -> bool {
        open_key(key, KEY_QUERY_VALUE).map(k::RegCloseKey).is_ok()
    }

    fn create_key(&mut self, key: Key<'_>) -> Result<(), u32> {
        make_key(key, KEY_QUERY_VALUE).map(|h| {
            k::RegCloseKey(h);
        })
    }

    fn delete_key(&mut self, key: Key<'_>) -> Result<(), u32> {
        let h = match open_key(key, KEY_ALL_ACCESS) {
            Ok(h) => h,
            Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
            Err(e) => return Err(e),
        };
        // The subkeys and values, then the key itself in its view.
        let r = k::RegDeleteTreeW(h, 0);
        k::RegCloseKey(h);
        if r != 0 {
            return Err(r);
        }
        let path = wz(key.path.trim_matches('\\')).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        match k::RegDeleteKeyExW(root(key.root), path.as_ptr() as u64, view(key), 0) {
            0 | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(e),
        }
    }

    fn names(&mut self, key: Key<'_>, subkeys: bool, out: &mut Vec<Text<H>, H>) -> bool {
        let Ok(h) = open_key(key, KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS) else { return false };
        // The longest value name, 16383 characters, and its NUL.
        const ROOM: u32 = 16384;
        let mut buf = text::wide();
        let mut ok = buf.try_reserve_exact(ROOM as usize).is_ok();
        if ok {
            buf.resize(ROOM as usize, 0);
        }
        let mut i = 0;
        while ok {
            let mut len = ROOM;
            let b = buf.as_mut_ptr() as u64;
            let r = if subkeys {
                k::RegEnumKeyExW(h, i, b, addr_of(&mut len), 0, 0, 0, 0)
            } else {
                k::RegEnumValueW(h, i, b, addr_of(&mut len), 0, 0, 0, 0)
            };
            if r != 0 {
                break;
            }
            match text::utf8_of(&buf[..(len.min(ROOM) as usize)]) {
                Some(name) => out.push(name),
                None => ok = false,
            }
            i += 1;
        }
        k::RegCloseKey(h);
        ok
    }

    fn file_info(&mut self, path: &str) -> Option<FileInfo> {
        let name = wz(path)?;
        let d = attributes(&name)?;
        if d.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return None;
        }
        let (version, language) = version_of(&name);
        Some(FileInfo {
            size: (u64::from(d.file_size_high) << 32) | u64::from(d.file_size_low),
            version,
            language,
            created: d.creation_time.ticks(),
            modified: d.last_write_time.ticks(),
        })
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let h = k::CreateFileW(name.as_ptr() as u64, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, 0);
        if h == INVALID_HANDLE_VALUE || h == 0 {
            return Err(last_error());
        }
        let r = write_all(h, data);
        k::CloseHandle(h);
        r
    }

    fn move_file(&mut self, from: &str, to: &str) -> Result<(), u32> {
        let (Some(f), Some(t)) = (wz(from), wz(to)) else { return Err(ERROR_NOT_ENOUGH_MEMORY) };
        if k::MoveFileExW(f.as_ptr() as u64, t.as_ptr() as u64, 0) == 0 { Err(last_error()) } else { Ok(()) }
    }

    fn delete_file(&mut self, path: &str) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        if k::DeleteFileW(name.as_ptr() as u64) == 0 { Err(last_error()) } else { Ok(()) }
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), u32> {
        let (Some(f), Some(t)) = (wz(from), wz(to)) else { return Err(ERROR_NOT_ENOUGH_MEMORY) };
        if k::CopyFileW(f.as_ptr() as u64, t.as_ptr() as u64, 1) == 0 { Err(last_error()) } else { Ok(()) }
    }

    fn dir_exists(&mut self, path: &str) -> bool {
        wz(path).and_then(|n| attributes(&n)).is_some_and(|d| d.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        if k::CreateDirectoryW(name.as_ptr() as u64, 0) == 0 { Err(last_error()) } else { Ok(()) }
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        if k::RemoveDirectoryW(name.as_ptr() as u64) == 0 { Err(last_error()) } else { Ok(()) }
    }

    fn dir_is_empty(&mut self, path: &str) -> bool {
        let mut pattern = host::bytes();
        if pattern.try_reserve_exact(path.len() + 2).is_err() {
            return false;
        }
        pattern.extend_from_slice(path.as_bytes());
        pattern.extend_from_slice(b"\\*");
        let Some(pattern) = wz(as_str(&pattern)) else { return false };
        let mut d = Win32FindDataW::default();
        let find = k::FindFirstFileW(pattern.as_ptr() as u64, addr_of(&mut d));
        if find == INVALID_HANDLE_VALUE || find == 0 {
            return false;
        }
        let mut empty = true;
        loop {
            let dots = matches!(d.file_name, [0x2E, 0, ..] | [0x2E, 0x2E, 0, ..]);
            if !dots {
                empty = false;
                break;
            }
            if k::FindNextFileW(find, addr_of(&mut d)) == 0 {
                break;
            }
        }
        k::FindClose(find);
        empty
    }

    fn today(&mut self) -> u32 {
        // SYSTEMTIME: year, month, day of week, day.
        let mut t = [0u16; 8];
        k::GetLocalTime(t.as_mut_ptr() as u64);
        u32::from(t[0]) * 10_000 + u32::from(t[1]) * 100 + u32::from(t[3])
    }

    fn log(&mut self, line: &str) {
        if self.log == 0 {
            return;
        }
        let mut units = host::bytes();
        if units.try_reserve(line.len() * 2 + 4).is_err() {
            return;
        }
        for u in line.encode_utf16().chain([13, 10]) {
            units.extend_from_slice(&u.to_le_bytes());
        }
        let _ = write_all(self.log, &units);
    }

    fn run_dll(&mut self, path: &str, entry: &str, state: &mut crate::session::Install) -> Result<u32, u32> {
        ACTION_LOG.store(self.log, Ordering::Relaxed);
        let mut session = None;
        let mut result = {
            // The DLL sees System32 as any code of this process does.
            let _own = Redirection::set(true);
            load_and_call(path, entry, || {
                session = crate::session::open(state);
                session
            })
        };
        if let Some(back) = session.and_then(crate::session::finish) {
            *state = back;
        }
        if result == Err(ERROR_BAD_EXE_FORMAT) && other_width(path) {
            result = crate::server::run(path, entry, state);
        }
        ACTION_LOG.store(0, Ordering::Relaxed);
        result
    }

    fn start_process(&mut self, command_line: &str, directory: Option<&str>) -> Result<u64, u32> {
        // CreateProcessW may write to the command line: a buffer of our own.
        let mut command = wz(command_line).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let directory = match directory {
            Some(d) => Some(wz(d).ok_or(ERROR_NOT_ENOUGH_MEMORY)?),
            None => None,
        };
        let mut startup = StartupInfoW { cb: StartupInfoW::SIZE as u32, ..StartupInfoW::default() };
        let mut info = ProcessInformation::default();
        let ok = k::CreateProcessW(
            0,
            command.as_mut_ptr() as u64,
            0,
            0,
            0,
            0,
            0,
            directory.as_ref().map_or(0, |d| d.as_ptr() as u64),
            addr_of(&mut startup),
            addr_of(&mut info),
        );
        if ok == 0 {
            return Err(last_error());
        }
        k::CloseHandle(nt_types::wide_s(info.thread));
        Ok(nt_types::wide_s(info.process))
    }

    fn wait_process(&mut self, process: u64) -> Result<u32, u32> {
        let mut code = 0u32;
        let result = if k::WaitForSingleObject(process, INFINITE) == WAIT_FAILED
            || k::GetExitCodeProcess(process, &raw mut code as u64) == 0
        {
            Err(last_error())
        } else {
            Ok(code)
        };
        k::CloseHandle(process);
        result
    }

    fn release_process(&mut self, process: u64) {
        k::CloseHandle(process);
    }
}

// ---------------------------------------------------------------- properties

/// The process environment, as UTF-8 pairs.
struct Environment {
    pairs: Vec<(Bytes, Bytes), H>,
}

impl Environment {
    fn read() -> Option<Environment> {
        let mut pairs = Vec::new_in(heap());
        let block = k::GetEnvironmentStringsW();
        if block == 0 {
            return Some(Environment { pairs });
        }
        let mut at = block;
        let mut ok = true;
        loop {
            let s = guest_common::ptr::wide_str(GuestPtr::new(at));
            let n = s.len();
            if n == 0 {
                break;
            }
            let mut w = text::wide();
            if w.try_reserve_exact(n).is_err() {
                ok = false;
                break;
            }
            w.resize(n, 0);
            s.read_into(&mut w);
            at += (n as u64 + 1) * 2;
            // `=C:` and the like are no variables.
            if let Some(eq) = w.iter().skip(1).position(|&c| c == u16::from(b'=')) {
                let (Some(name), Some(value)) = (text::utf8_of(&w[..eq + 1]), text::utf8_of(&w[eq + 2..])) else {
                    ok = false;
                    break;
                };
                pairs.push((name, value));
            }
        }
        k::FreeEnvironmentStringsW(block);
        ok.then_some(Environment { pairs })
    }

    fn get(&self, name: &str) -> Option<&[u8]> {
        self.pairs.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.as_bytes())).map(|(_, v)| v.as_slice())
    }
}

/// Whether this is the msi.dll of 32-bit programs, whose `%ProgramFiles%`
/// is the one of 32-bit programs.
pub(crate) const WOW64: bool = cfg!(target_pointer_width = "32");

/// The thread's System32 as another code sees it, until dropped (D1151).
/// The install works on the 64-bit machine, as Windows Installer's service
/// does whoever asks, while a 32-bit process has SysWOW64 for System32. In
/// a 64-bit process nothing changes.
struct Redirection {
    /// The setting to give back, if this changed it.
    old: Option<u64>,
}

impl Redirection {
    /// System32 redirected (`on`), or not.
    fn set(on: bool) -> Redirection {
        if !WOW64 {
            return Redirection { old: None };
        }
        let mut old = 0u64;
        if k::Wow64DisableWow64FsRedirection(addr_of(&mut old)) == 0 {
            return Redirection { old: None };
        }
        if on {
            k::Wow64RevertWow64FsRedirection(0);
        }
        Redirection { old: Some(old) }
    }
}

impl Drop for Redirection {
    fn drop(&mut self) {
        if let Some(old) = self.old {
            k::Wow64RevertWow64FsRedirection(old);
        }
    }
}

/// A folder property: its environment variable and what follows it.
const FOLDERS: &[(&str, &str, &str)] = &[
    ("ProgramFiles64Folder", if WOW64 { "ProgramW6432" } else { "ProgramFiles" }, ""),
    ("ProgramFilesFolder", "ProgramFiles(x86)", ""),
    ("CommonFiles64Folder", if WOW64 { "CommonProgramW6432" } else { "CommonProgramFiles" }, ""),
    ("CommonFilesFolder", "CommonProgramFiles(x86)", ""),
    ("WindowsFolder", "SystemRoot", ""),
    ("System64Folder", "SystemRoot", "System32\\"),
    ("SystemFolder", "SystemRoot", "SysWOW64\\"),
    ("FontsFolder", "SystemRoot", "Fonts\\"),
    ("TempFolder", "TEMP", ""),
    ("AppDataFolder", "APPDATA", ""),
    ("LocalAppDataFolder", "LOCALAPPDATA", ""),
    ("CommonAppDataFolder", "ALLUSERSPROFILE", ""),
    ("PersonalFolder", "USERPROFILE", "Documents\\"),
    ("FavoritesFolder", "USERPROFILE", "Favorites\\"),
    ("MyPicturesFolder", "USERPROFILE", "Pictures\\"),
    ("DesktopFolder", "PUBLIC", "Desktop\\"),
    ("StartMenuFolder", "ALLUSERSPROFILE", "Microsoft\\Windows\\Start Menu\\"),
    ("ProgramMenuFolder", "ALLUSERSPROFILE", "Microsoft\\Windows\\Start Menu\\Programs\\"),
    ("StartupFolder", "ALLUSERSPROFILE", "Microsoft\\Windows\\Start Menu\\Programs\\Startup\\"),
    ("AdminToolsFolder", "ALLUSERSPROFILE", "Microsoft\\Windows\\Start Menu\\Programs\\Administrative Tools\\"),
    ("TemplateFolder", "ALLUSERSPROFILE", "Microsoft\\Windows\\Templates\\"),
    ("SendToFolder", "APPDATA", "Microsoft\\Windows\\SendTo\\"),
    ("NetHoodFolder", "APPDATA", "Microsoft\\Windows\\Network Shortcuts\\"),
    ("PrintHoodFolder", "APPDATA", "Microsoft\\Windows\\Printer Shortcuts\\"),
    ("RecentFolder", "APPDATA", "Microsoft\\Windows\\Recent\\"),
    ("WindowsVolume", "SystemDrive", ""),
    ("ROOTDRIVE", "SystemDrive", ""),
];

/// The system properties (Learn, "Property Reference"), as run
/// 49606840429 shows them for a per-machine install (D926).
struct Properties {
    items: Vec<(&'static str, Bytes), H>,
}

impl Properties {
    fn add(&mut self, name: &'static str, value: &[u8]) -> Option<()> {
        self.items.push((name, bytes_of(value)?));
        Some(())
    }

    fn number(&mut self, name: &'static str, n: u32) -> Option<()> {
        let mut digits = [0u8; 10];
        let mut i = digits.len();
        let mut v = n;
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.add(name, &digits[i..])
    }

    fn read(env: &Environment) -> Option<Properties> {
        let mut p = Properties { items: Vec::new_in(heap()) };
        for (name, var, rest) in FOLDERS {
            let Some(base) = env.get(var) else { continue };
            let mut v = bytes_of(base)?;
            while v.last() == Some(&b'\\') {
                v.pop();
            }
            v.try_reserve(1 + rest.len()).ok()?;
            v.push(b'\\');
            v.extend_from_slice(rest.as_bytes());
            p.items.push((name, v));
        }
        // OSVERSIONINFOEXW. Windows Installer reports at most 6.3 build
        // 9600 (the msiexec log of run 49606840429).
        let mut os = OsVersionInfoExW {
            os_version_info_size: size_of::<OsVersionInfoExW>() as u32,
            major_version: 0,
            minor_version: 0,
            build_number: 0,
            platform_id: 0,
            csd_version: [0; 128],
            service_pack_major: 0,
            service_pack_minor: 0,
            suite_mask: 0,
            product_type: 0,
            reserved: 0,
        };
        let (version, build, sp_major, sp_minor, product_type) = if k::GetVersionExW(addr_of(&mut os)) != 0 {
            let v = os.major_version * 100 + os.minor_version;
            let (v, b) = if v >= 603 { (603, 9600) } else { (v, os.build_number) };
            (v, b, os.service_pack_major, os.service_pack_minor, u32::from(os.product_type))
        } else {
            (603, 9600, 0, 0, 1)
        };
        p.number("VersionNT", version)?;
        p.number("VersionNT64", version)?;
        p.number("WindowsBuild", build)?;
        p.number("ServicePackLevel", u32::from(sp_major))?;
        p.number("ServicePackLevelMinor", u32::from(sp_minor))?;
        p.number("MsiNTProductType", product_type)?;
        let mut si = SystemInfo::default();
        k::GetNativeSystemInfo(addr_of(&mut si));
        let level = u32::from(si.processor_level);
        p.number("Msix64", level)?;
        p.number("MsiAMD64", level)?;
        p.number("Intel", level)?;
        p.add("Privileged", b"1")?;
        p.add("AdminUser", b"1")?;
        p.add("MsiRunningElevated", b"1")?;
        p.add("VersionMsi", b"5.00")?;
        p.number("UILevel", INSTALLUILEVEL_NONE)?;
        p.number("SystemLanguageID", u32::from(k::GetSystemDefaultUILanguage()))?;
        p.number("UserLanguageID", k::GetUserDefaultLCID() & 0xFFFF)?;
        // Every session has it, in-script ones too (run 49816191734, D935).
        if let Some(sid) = user_sid() {
            p.items.push(("UserSID", sid));
        }
        Some(p)
    }
}

/// `TOKEN_QUERY`, `TokenUser` and `GetCurrentProcess()`'s pseudo-handle.
const TOKEN_QUERY: u32 = 0x8;
const TOKEN_USER: u32 = 1;
const CURRENT_PROCESS: u64 = u64::MAX;

/// The process's user as SID text (`S-1-5-21-…`), from the token's
/// `TOKEN_USER`, whose SID pointer points into the same buffer.
fn user_sid() -> Option<Bytes> {
    let mut token = 0u64;
    if k::OpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, addr_of(&mut token)) == 0 {
        return None;
    }
    let mut buf = [0u8; 128];
    let mut len = 0u32;
    let ok = k::GetTokenInformation(token, TOKEN_USER, buf.as_mut_ptr() as u64, buf.len() as u32, addr_of(&mut len));
    k::CloseHandle(token);
    if ok == 0 {
        return None;
    }
    let sid = nt_types::wide(Ptr::from_le_bytes(buf.get(..size_of::<Ptr>())?.try_into().ok()?));
    let at = usize::try_from(sid.checked_sub(buf.as_ptr() as u64)?).ok()?;
    sid_text(buf.get(at..)?)
}

/// A binary SID as text: `S-<revision>-<authority>-<sub>…`.
fn sid_text(sid: &[u8]) -> Option<Bytes> {
    let (revision, count) = (*sid.first()?, usize::from(*sid.get(1)?));
    let authority = sid.get(2..8)?.iter().fold(0u64, |a, &b| a << 8 | u64::from(b));
    let mut out = bytes_of(b"S-")?;
    push_decimal(&mut out, u64::from(revision))?;
    out.try_reserve(1).ok()?;
    out.push(b'-');
    push_decimal(&mut out, authority)?;
    for i in 0..count {
        let sub = u32::from_le_bytes(sid.get(8 + 4 * i..12 + 4 * i)?.try_into().ok()?);
        out.try_reserve(1).ok()?;
        out.push(b'-');
        push_decimal(&mut out, u64::from(sub))?;
    }
    Some(out)
}

fn push_decimal(out: &mut Bytes, mut n: u64) -> Option<()> {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.try_reserve(digits.len() - i).ok()?;
    out.extend_from_slice(&digits[i..]);
    Some(())
}

// ---------------------------------------------------------------- install

/// `path` as a full path, without a NUL.
fn full_path(path: &[u16]) -> Option<Wide> {
    let z = wz_of(path)?;
    let need = k::GetFullPathNameW(z.as_ptr() as u64, 0, 0, 0);
    if need == 0 {
        return text::copy(path);
    }
    let mut out = text::wide();
    out.try_reserve_exact(need as usize).ok()?;
    out.resize(need as usize, 0);
    let got = k::GetFullPathNameW(z.as_ptr() as u64, need, out.as_mut_ptr() as u64, 0);
    if got == 0 || got >= need {
        return text::copy(path);
    }
    out.truncate(got as usize);
    Some(out)
}

/// Install the package at `path` with `command_line`; the Windows error.
fn install(path: &[u16], command_line: &[u16]) -> u32 {
    if RUNNING.swap(true, Ordering::Acquire) {
        return ERROR_INSTALL_ALREADY_RUNNING;
    }
    let r = install_once(path, command_line);
    RUNNING.store(false, Ordering::Release);
    r
}

fn install_once(path: &[u16], command_line: &[u16]) -> u32 {
    let level = UI_LEVEL.load(Ordering::Relaxed) & !INSTALLUILEVEL_FLAGS;
    let mut machine = NtMachine::new();
    if level != INSTALLUILEVEL_NONE && level != INSTALLUILEVEL_DEFAULT {
        machine.log("minwine: the installer UI is not shown; the install runs with no UI (D925)");
    }
    let Some(command8) = text::utf8_of(command_line) else { return ERROR_NOT_ENOUGH_MEMORY };
    let (id, path8) = match open_package(path, &mut machine) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let r = with_init(id, &path8, &command8, &mut machine, |package, machine, init| {
        msi_install::actions::install(heap(), package, machine, init)
    });
    let _ = host::call(id, op::CLOSE, &[], host::OUTCOME_ONLY);
    r.unwrap_or_else(|e| e)
}

/// Open the package at `path` on the host: its id and full path.
fn open_package(path: &[u16], machine: &mut NtMachine) -> Result<(u64, Bytes), u32> {
    let full = full_path(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let path8 = text::utf8_of(&full).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    if machine.file_info(as_str(&path8)).is_none() {
        return Err(ERROR_FILE_NOT_FOUND);
    }
    match host::open(&full) {
        Ok(id) => Ok((id, path8)),
        Err(ERROR_NOT_ENOUGH_MEMORY) => Err(ERROR_NOT_ENOUGH_MEMORY),
        Err(_) => Err(ERROR_INSTALL_PACKAGE_INVALID),
    }
}

impl HostPackage {
    /// Host package `id`, opened from `path`.
    fn new(id: u64, path: &[u8]) -> Result<HostPackage, u32> {
        let summary = match host::call(id, op::SUMMARY, &[], 4096) {
            Ok((o, rest)) if o.reason == reason::OK => rest,
            Ok(_) => return Err(ERROR_INSTALL_PACKAGE_INVALID),
            Err(e) => return Err(host_error(e)),
        };
        let folder_end = path.iter().rposition(|&c| c == b'\\').map_or(0, |i| i + 1);
        let folder = bytes_of(&path[..folder_end]).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        Ok(HostPackage { id, folder, summary })
    }
}

/// `f` over host package `id`, with the properties and the environment of a
/// new session.
fn with_init<R>(
    id: u64,
    path: &[u8],
    command_line: &[u8],
    machine: &mut NtMachine,
    f: impl FnOnce(&mut HostPackage, &mut NtMachine, &Init<'_>) -> R,
) -> Result<R, u32> {
    let mut package = HostPackage::new(id, path)?;
    let env = Environment::read().ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let props = Properties::read(&env).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut system = Vec::new_in(heap());
    let mut environment = Vec::new_in(heap());
    if system.try_reserve_exact(props.items.len()).is_err() || environment.try_reserve_exact(env.pairs.len()).is_err() {
        return Err(ERROR_NOT_ENOUGH_MEMORY);
    }
    for (name, value) in &props.items {
        system.push((*name, as_str(value)));
    }
    for (name, value) in &env.pairs {
        environment.push((as_str(name), as_str(value)));
    }
    let init = Init {
        system: &system,
        environment: &environment,
        command_line: as_str(command_line),
        package_path: as_str(path),
    };
    Ok(native(id, || f(&mut package, machine, &init)))
}

/// `f` as host package `id`'s install runs: the package named to its custom
/// actions, System32 not redirected.
fn native<R>(id: u64, f: impl FnOnce() -> R) -> R {
    PACKAGE.store(id, Ordering::Relaxed);
    let _native = Redirection::set(false);
    let r = f();
    PACKAGE.store(0, Ordering::Relaxed);
    r
}

/// A program's own session over the package at `path` (D1198): the host
/// package, its full path and the state.
pub(crate) fn open_session(path: &[u16]) -> Result<(u64, Bytes, crate::session::Install), u32> {
    let mut machine = NtMachine::new();
    let (id, path8) = open_package(path, &mut machine)?;
    let state = with_init(id, &path8, &[], &mut machine, |package, machine, init| {
        msi_install::driven::open(heap(), package, machine, init)
    });
    match state.flatten() {
        Ok(state) => Ok((id, path8, state)),
        Err(e) => {
            let _ = host::call(id, op::CLOSE, &[], host::OUTCOME_ONLY);
            Err(e)
        }
    }
}

/// Run `what` in a program's own session: the state after it and the
/// Windows error.
pub(crate) fn in_session(
    id: u64,
    path: &[u8],
    state: crate::session::Install,
    what: msi_install::driven::Run<'_>,
) -> (crate::session::Install, u32) {
    if RUNNING.swap(true, Ordering::Acquire) {
        return (state, ERROR_INSTALL_ALREADY_RUNNING);
    }
    let r = match HostPackage::new(id, path) {
        Ok(mut package) => {
            let mut machine = NtMachine::new();
            native(id, || msi_install::driven::run(heap(), state, &mut package, &mut machine, what))
        }
        Err(e) => (state, e),
    };
    RUNNING.store(false, Ordering::Release);
    r
}

/// `UINT MsiInstallProductW(LPCWSTR szPackagePath, LPCWSTR
/// szCommandLine)`: install, or with `REMOVE=ALL` remove, the package
/// (Learn). A NULL path is `ERROR_INVALID_PARAMETER` and a missing file
/// `ERROR_FILE_NOT_FOUND` (run 49606840429).
pub extern "system" fn MsiInstallProductW(path: Ptr, command_line: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let command_line = nt_types::wide(command_line);
    install_product(path, text::wide_in(path), command_line, text::wide_in(command_line))
}

/// `MsiInstallProductA`: [`MsiInstallProductW`] with ANSI strings.
pub extern "system" fn MsiInstallProductA(path: Ptr, command_line: Ptr) -> u32 {
    let path = nt_types::wide(path);
    let command_line = nt_types::wide(command_line);
    install_product(path, text::ansi_in(path), command_line, text::ansi_in(command_line))
}

fn install_product(path_addr: u64, path: Option<Wide>, line_addr: u64, line: Option<Wide>) -> u32 {
    if path_addr == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(path) = path else { return ERROR_NOT_ENOUGH_MEMORY };
    let line = match (line_addr, line) {
        (0, _) => text::wide(),
        (_, Some(l)) => l,
        (_, None) => return ERROR_NOT_ENOUGH_MEMORY,
    };
    install(&path, &line)
}

/// Configure registered `product`: remove it, or run its install again.
fn configure(product: Option<Wide>, state: i32, extra: &[u16]) -> u32 {
    let Some(product) = product else { return ERROR_INVALID_PARAMETER };
    let Some(code) = text::utf8_of(&product) else { return ERROR_NOT_ENOUGH_MEMORY };
    let mut machine = NtMachine::quiet();
    match query::product_state(&heap(), &mut machine, as_str(&code)) {
        INSTALLSTATE_INVALIDARG => return ERROR_INVALID_PARAMETER,
        INSTALLSTATE_UNKNOWN => return ERROR_UNKNOWN_PRODUCT,
        _ => {}
    }
    let line: &str = match state {
        INSTALLSTATE_ABSENT => "REMOVE=ALL",
        INSTALLSTATE_DEFAULT => "",
        // Advertising and per-feature states are not done (D925).
        _ => return ERROR_CALL_NOT_IMPLEMENTED,
    };
    let package = match query::local_package(&heap(), &mut machine, as_str(&code)) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let (Some(package), Some(mut command)) = (text::wide_of_utf8(&package), text::wide_of_utf8(line.as_bytes())) else {
        return ERROR_NOT_ENOUGH_MEMORY;
    };
    if !extra.is_empty() {
        if command.try_reserve(extra.len() + 1).is_err() {
            return ERROR_NOT_ENOUGH_MEMORY;
        }
        if !command.is_empty() {
            command.push(u16::from(b' '));
        }
        command.extend_from_slice(extra);
    }
    install(&package, &command)
}

/// `UINT MsiConfigureProductW(LPCWSTR szProduct, int iInstallLevel,
/// INSTALLSTATE eInstallState)`: `INSTALLSTATE_ABSENT` removes the
/// product through its cached package, `INSTALLSTATE_DEFAULT` runs the
/// install again; the other states are `ERROR_CALL_NOT_IMPLEMENTED`
/// (D925). An unknown product is `ERROR_UNKNOWN_PRODUCT` (run 49606840429).
pub extern "system" fn MsiConfigureProductW(product: Ptr, _level: i32, state: i32) -> u32 {
    let product = nt_types::wide(product);
    configure(text::wide_in(product), state, &[])
}

/// `MsiConfigureProductA`: [`MsiConfigureProductW`] with an ANSI product.
pub extern "system" fn MsiConfigureProductA(product: Ptr, _level: i32, state: i32) -> u32 {
    let product = nt_types::wide(product);
    configure(text::ansi_in(product), state, &[])
}

/// `UINT MsiConfigureProductExW(LPCWSTR szProduct, int iInstallLevel,
/// INSTALLSTATE eInstallState, LPCWSTR szCommandLine)`:
/// [`MsiConfigureProductW`] with more properties.
pub extern "system" fn MsiConfigureProductExW(product: Ptr, _level: i32, state: i32, command_line: Ptr) -> u32 {
    let product = nt_types::wide(product);
    let command_line = nt_types::wide(command_line);
    let extra = if command_line == 0 { Some(text::wide()) } else { text::wide_in(command_line) };
    let Some(extra) = extra else { return ERROR_NOT_ENOUGH_MEMORY };
    configure(text::wide_in(product), state, &extra)
}

/// `MsiConfigureProductExA`: [`MsiConfigureProductExW`] with ANSI strings.
pub extern "system" fn MsiConfigureProductExA(product: Ptr, _level: i32, state: i32, command_line: Ptr) -> u32 {
    let product = nt_types::wide(product);
    let command_line = nt_types::wide(command_line);
    let extra = if command_line == 0 { Some(text::wide()) } else { text::ansi_in(command_line) };
    let Some(extra) = extra else { return ERROR_NOT_ENOUGH_MEMORY };
    configure(text::ansi_in(product), state, &extra)
}

/// `INSTALLUILEVEL MsiSetInternalUI(INSTALLUILEVEL dwUILevel, HWND
/// *phWnd)`: the previous level; `INSTALLUILEVEL_NOCHANGE` for an invalid
/// one (Learn). The level is kept, but every install runs with no UI
/// (D925).
pub extern "system" fn MsiSetInternalUI(level: u32, _window: SPtr) -> u32 {
    let base = level & !INSTALLUILEVEL_FLAGS;
    if base > INSTALLUILEVEL_FULL {
        return INSTALLUILEVEL_NOCHANGE;
    }
    if base == INSTALLUILEVEL_NOCHANGE {
        return UI_LEVEL.load(Ordering::Relaxed);
    }
    UI_LEVEL.swap(level, Ordering::Relaxed)
}

/// The handler `MsiSetExternalUI` set: its address.
static UI_HANDLER: AtomicU64 = AtomicU64::new(0);

fn set_external_ui(handler: Ptr) -> Ptr {
    let handler = nt_types::wide(handler);
    if handler != 0 {
        guest_common::log::log(&[b"msi: an external UI handler was set; it gets no messages (D1198)"]);
    }
    nt_types::narrow(UI_HANDLER.swap(handler, Ordering::Relaxed))
}

/// `INSTALLUI_HANDLERW MsiSetExternalUIW(INSTALLUI_HANDLERW puiHandler,
/// DWORD dwMessageFilter, LPVOID pvContext)`: the previous handler (Learn).
/// The handler is kept and never called: installs run with no UI (D925), so
/// a program that shows progress by it shows none.
pub extern "system" fn MsiSetExternalUIW(handler: Ptr, _filter: u32, _context: Ptr) -> Ptr {
    set_external_ui(handler)
}

/// `MsiSetExternalUIA`: [`MsiSetExternalUIW`], the one handler of both.
pub extern "system" fn MsiSetExternalUIA(handler: Ptr, _filter: u32, _context: Ptr) -> Ptr {
    set_external_ui(handler)
}

fn enable_log(path: Option<Option<Wide>>, attributes: u32) -> u32 {
    let entry = match path {
        None => None,
        Some(None) => return ERROR_NOT_ENOUGH_MEMORY,
        Some(Some(p)) => match wz_of(&p) {
            Some(z) => Some((z, attributes & LOG_APPEND != 0)),
            None => return ERROR_NOT_ENOUGH_MEMORY,
        },
    };
    *LOG.lock() = entry;
    ERROR_SUCCESS
}

/// `UINT MsiEnableLogW(DWORD dwLogMode, LPCWSTR szLogFile, DWORD
/// dwLogAttributes)`: the installs' log file, or none for NULL (Learn).
/// Every mode logs the same lines: each action and what failed.
pub extern "system" fn MsiEnableLogW(_mode: u32, path: Ptr, attributes: u32) -> u32 {
    let path = nt_types::wide(path);
    enable_log((path != 0).then(|| text::wide_in(path)), attributes)
}

/// `MsiEnableLogA`: [`MsiEnableLogW`] with an ANSI path.
pub extern "system" fn MsiEnableLogA(_mode: u32, path: Ptr, attributes: u32) -> u32 {
    let path = nt_types::wide(path);
    enable_log((path != 0).then(|| text::ansi_in(path)), attributes)
}

// ---------------------------------------------------------------- queries

fn product_state(product: Option<Wide>) -> i32 {
    let Some(code) = product.as_deref().and_then(text::utf8_of) else { return INSTALLSTATE_INVALIDARG };
    query::product_state(&heap(), &mut NtMachine::quiet(), as_str(&code))
}

/// `INSTALLSTATE MsiQueryProductStateW(LPCWSTR szProduct)`:
/// `INSTALLSTATE_DEFAULT` for a registered product, `INSTALLSTATE_UNKNOWN`
/// for another GUID, `INSTALLSTATE_INVALIDARG` for no GUID (run
/// 49606840429).
pub extern "system" fn MsiQueryProductStateW(product: Ptr) -> i32 {
    let product = nt_types::wide(product);
    product_state(text::wide_in(product))
}

/// `MsiQueryProductStateA`: [`MsiQueryProductStateW`] with an ANSI product.
pub extern "system" fn MsiQueryProductStateA(product: Ptr) -> i32 {
    let product = nt_types::wide(product);
    product_state(text::ansi_in(product))
}

/// A query's text, copied out with Learn's `ERROR_MORE_DATA` protocol.
fn answer(found: Result<Text<H>, u32>, buf: u64, count: u64, ansi: bool) -> u32 {
    let value = match found {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(w) = text::wide_of_utf8(&value) else { return ERROR_NOT_ENOUGH_MEMORY };
    if ansi { text::out_a(&w, buf, count) } else { text::out_w(&w, buf, count) }
}

fn product_info(product: Option<Wide>, property: Option<Wide>, buf: u64, count: u64, ansi: bool) -> u32 {
    let (Some(product), Some(property)) = (product, property) else { return ERROR_INVALID_PARAMETER };
    let (Some(p), Some(name)) = (text::utf8_of(&product), text::utf8_of(&property)) else {
        return ERROR_NOT_ENOUGH_MEMORY;
    };
    if buf != 0 && count == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let found = query::product_info(&heap(), &mut NtMachine::quiet(), as_str(&p), as_str(&name));
    answer(found, buf, count, ansi)
}

/// `UINT MsiGetProductInfoW(LPCWSTR szProduct, LPCWSTR szAttribute,
/// LPWSTR lpValueBuf, LPDWORD pcchValueBuf)`: a registered product's
/// property (Learn; the layout of D926).
pub extern "system" fn MsiGetProductInfoW(product: Ptr, property: Ptr, buf: Ptr, count: Ptr) -> u32 {
    let product = nt_types::wide(product);
    let property = nt_types::wide(property);
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    product_info(text::wide_in(product), text::wide_in(property), buf, count, false)
}

/// `MsiGetProductInfoA`: [`MsiGetProductInfoW`] with ANSI strings.
pub extern "system" fn MsiGetProductInfoA(product: Ptr, property: Ptr, buf: Ptr, count: Ptr) -> u32 {
    let product = nt_types::wide(product);
    let property = nt_types::wide(property);
    let buf = nt_types::wide(buf);
    let count = nt_types::wide(count);
    product_info(text::ansi_in(product), text::ansi_in(property), buf, count, true)
}

/// A GUID and its NUL into the caller's 39-character buffer.
fn write_guid(found: Result<Text<H>, u32>, buf: u64, ansi: bool) -> u32 {
    let guid = match found {
        Ok(g) => g,
        Err(e) => return e,
    };
    let n = guid.len().min(38);
    if ansi {
        let mut z = [0u8; 39];
        z[..n].copy_from_slice(&guid[..n]);
        guest_common::ptr::write_bytes(GuestPtr::new(buf), &z[..=n]);
    } else {
        let mut z = [0u16; 39];
        for (d, s) in z.iter_mut().zip(&guid[..n]) {
            *d = u16::from(*s);
        }
        GuestSlice::new(GuestPtr::new(buf), n + 1).copy_from(&z[..=n]);
    }
    ERROR_SUCCESS
}

/// `UINT MsiEnumProductsW(DWORD iProductIndex, LPWSTR lpProductBuf)`: the
/// `iProductIndex`th registered product; `ERROR_NO_MORE_ITEMS` after the
/// last (Learn).
pub extern "system" fn MsiEnumProductsW(index: u32, buf: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    if buf == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    write_guid(query::enum_products(&heap(), &mut NtMachine::quiet(), index), buf, false)
}

/// `MsiEnumProductsA`: [`MsiEnumProductsW`] into an ANSI buffer.
pub extern "system" fn MsiEnumProductsA(index: u32, buf: Ptr) -> u32 {
    let buf = nt_types::wide(buf);
    if buf == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    write_guid(query::enum_products(&heap(), &mut NtMachine::quiet(), index), buf, true)
}

fn enum_related(upgrade: Option<Wide>, reserved: u32, index: u32, buf: u64, ansi: bool) -> u32 {
    let Some(upgrade) = upgrade else { return ERROR_INVALID_PARAMETER };
    if reserved != 0 || buf == 0 {
        return ERROR_INVALID_PARAMETER;
    }
    let Some(code) = text::utf8_of(&upgrade) else { return ERROR_NOT_ENOUGH_MEMORY };
    write_guid(query::enum_related(&heap(), &mut NtMachine::quiet(), as_str(&code), index), buf, ansi)
}

/// `UINT MsiEnumRelatedProductsW(LPCWSTR lpUpgradeCode, DWORD dwReserved,
/// DWORD iProductIndex, LPWSTR lpProductBuf)`: the `iProductIndex`th
/// registered product of the upgrade code (Learn).
pub extern "system" fn MsiEnumRelatedProductsW(upgrade: Ptr, reserved: u32, index: u32, buf: Ptr) -> u32 {
    let upgrade = nt_types::wide(upgrade);
    let buf = nt_types::wide(buf);
    enum_related(text::wide_in(upgrade), reserved, index, buf, false)
}

/// `MsiEnumRelatedProductsA`: [`MsiEnumRelatedProductsW`] with ANSI
/// strings.
pub extern "system" fn MsiEnumRelatedProductsA(upgrade: Ptr, reserved: u32, index: u32, buf: Ptr) -> u32 {
    let upgrade = nt_types::wide(upgrade);
    let buf = nt_types::wide(buf);
    enum_related(text::ansi_in(upgrade), reserved, index, buf, true)
}
