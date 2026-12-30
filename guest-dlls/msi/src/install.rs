//! The install API (M11, installer slice 3d, D925, D926): `MsiInstallProduct`,
//! `MsiConfigureProduct`, the UI and log settings, and the product queries,
//! over the msi-install crate.
//!
//! msi-install runs the install; this module gives it the package (read on
//! the host through `MinwineMsi`, D921) and the machine (kernelbase's
//! registry and file calls), and the system properties and environment of
//! the calling process.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use nt_types::Ptr;

use guest_common::hwnd::Hwnd;
use guest_common::sync::SpinLock;
use msi_install::{Field, FileInfo, FileSource, Init, Key, Machine, Root, Table, Text, query};
use nt_types::abi::{
    OsVersionInfoExW, Plain, ProcessInformation, StartupInfoW, SystemInfo, SystemTime, VsFixedFileInfo,
    Win32FileAttributeData, Win32FindDataW,
};
use nt_types::msi::{FileRequest, RowsHeader, RowsRequest, ValueHeader, op, reason, value_tag};

use crate::handle::{Handle, Module, MsiHandle, Owned, RedirectionState, RegKey, Search};
use crate::host::{self, Bytes, Package, Summary};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::ptr::{GuestFn, GuestPtr, GuestSlice, start_of, start_of_mut};
use crate::session::Install;
use crate::text::{self, Char, TextOut, Wide, text_in, text_or_none};
use crate::{ERROR_INVALID_PARAMETER, ERROR_NOT_ENOUGH_MEMORY, code, result};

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
/// The log `MsiEnableLog` set. It is locked while an install opens the file.
static LOG: RwLock<Option<LogFile>> = RwLock::new(None);
/// An install is running in this process: [`Running`] is its owner.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The running install's log, lent by its machine while a custom action runs.
static ACTION_LOG: RwLock<Option<Owned>> = RwLock::new(None);

struct LogFile {
    /// Its path, NUL-terminated.
    path: Wide,
    /// Append to it: asked for, or this process has written to it since.
    append: bool,
}

/// The right to run an install: one at a time in a process.
struct Running;

impl Running {
    fn start() -> Result<Running, u32> {
        if RUNNING.swap(true, Ordering::Acquire) { Err(ERROR_INSTALL_ALREADY_RUNNING) } else { Ok(Running) }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.store(false, Ordering::Release);
    }
}

/// One line in the running install's log, from a custom action.
pub(crate) fn log_line(line: &str) {
    let log = ACTION_LOG.write();
    if let Some(log) = log.as_ref() {
        write_line(log, line);
    }
}

/// `line` and a line end, in UTF-16, at the end of `log`.
fn write_line(log: &Owned, line: &str) {
    let mut units = host::bytes();
    if units.try_reserve(line.len() * 2 + 4).is_err() {
        return;
    }
    for u in line.encode_utf16().chain([13, 10]) {
        units.extend_from_slice(&u.to_le_bytes());
    }
    let _ = write_all(log, &units);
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

/// The outcome of a function that answers with a `BOOL`.
fn done(ok: u32) -> Result<(), u32> {
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

// ---------------------------------------------------------------- package

/// The package, read on the host; uncompressed files and external
/// cabinets from its folder.
struct HostPackage {
    package: Package,
    /// The package's folder, with its trailing `\`.
    folder: Bytes,
    summary: Summary,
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

impl msi_install::Package<H> for HostPackage {
    fn table(&mut self, name: &str) -> Result<Option<Table<H>>, u32> {
        let Some(described) = self.package.columns(name.as_bytes()).map_err(host_error)? else { return Ok(None) };
        let mut columns = Vec::new_in(heap());
        let mut ok = true;
        described.each(|_, n| match bytes_of(n) {
            Some(b) => columns.push(b),
            None => ok = false,
        });
        if !ok || columns.len() != described.count as usize {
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
            let (outcome, rest) = self.package.call(op::ROWS, &input, 1 << 16).map_err(host_error)?;
            if outcome.reason != reason::OK {
                return Err(ERROR_INSTALL_FAILURE);
            }
            let header = RowsHeader::read_from(&rest).ok_or(ERROR_INSTALL_FAILURE)?;
            let mut at = RowsHeader::SIZE;
            for _ in 0..header.count {
                rows.push(HostPackage::row(&rest, &mut at, described.count).ok_or(ERROR_INSTALL_FAILURE)?);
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
            Some(stream) => (stream, None),
            None => {
                let mut full = bytes_of(&self.folder).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                full.extend_from_slice(cabinet.as_bytes());
                (cabinet, Some(open_read(as_str(&full))?))
            }
        };
        self.cabinet_file(name, file.as_ref(), key, out)
    }

    fn word_count(&mut self) -> i32 {
        // PID_WORDCOUNT.
        self.summary.property(15).ok().flatten().map_or(0, |(e, _)| e.value as i32)
    }

    fn package_code(&mut self, out: &mut Text<H>) {
        // PID_REVNUMBER.
        if let Ok(Some((_, code))) = self.summary.property(9) {
            out.extend_from_slice(code);
        }
    }

    fn stream(&mut self, name: &str, out: &mut Text<H>) -> Result<(), u32> {
        let size = self.package.stream_size(name.as_bytes()).ok_or(ERROR_FILE_NOT_FOUND)?;
        while (out.len() as u64) < size {
            let at = out.len() as u64;
            let room = (size - at).min(host::CHUNK) as usize;
            let (outcome, rest) = self.package.stream_chunk(name.as_bytes(), at, room).map_err(host_error)?;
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
    /// FILE: `key` of cabinet `name` (`file`, or a stream for none), chunk by
    /// chunk.
    fn cabinet_file(&self, name: &str, file: Option<&Owned>, key: &str, out: &mut Text<H>) -> Result<(), u32> {
        let file = file.map_or(0, |f| f.handle().wide());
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
            let (outcome, rest) = self.package.call(op::FILE, &input, room).map_err(host_error)?;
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
fn open_read(path: &str) -> Result<Owned, u32> {
    open_z(&wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)
}

/// Open `path`, without a NUL, for reading.
pub(crate) fn open_wide(path: &[u16]) -> Result<Owned, u32> {
    open_z(&wz_of(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)
}

/// Open `path`, NUL-terminated, for reading.
fn open_z(path: &[u16]) -> Result<Owned, u32> {
    Owned::file(k::CreateFileW(
        start_of(path),
        GENERIC_READ,
        FILE_SHARE_READ,
        GuestPtr::null(),
        OPEN_EXISTING,
        0,
        Handle::NULL,
    ))
}

/// File `path`'s bytes, appended to `out`.
fn read_file(path: &str, out: &mut Text<H>) -> Result<(), u32> {
    read_all(&open_read(path)?, out)
}

fn read_all(file: &Owned, out: &mut Text<H>) -> Result<(), u32> {
    let mut size = 0i64;
    done(k::GetFileSizeEx(file.handle(), GuestPtr::of(&mut size)))?;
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
        let read = k::ReadFile(file.handle(), start_of_mut(&mut out[at..]), want, GuestPtr::of(&mut got), 0);
        if let Err(e) = done(read) {
            out.truncate(start);
            return Err(e);
        }
        if got == 0 {
            break;
        }
        at += got as usize;
    }
    out.truncate(at);
    Ok(())
}

pub(crate) fn write_all(file: &Owned, data: &[u8]) -> Result<(), u32> {
    let mut at = 0usize;
    while at < data.len() {
        // In pieces below the NT layer's 64 MiB bound on one write
        // (`nt_abi::Limits::max_io_len`): a package's file can be larger.
        let want = (data.len() - at).min(16 << 20) as u32;
        let mut put = 0u32;
        if k::WriteFile(file.handle(), start_of(&data[at..]), want, GuestPtr::of(&mut put), 0) == 0 || put == 0 {
            return Err(last_error());
        }
        at += put as usize;
    }
    Ok(())
}

/// `WIN32_FILE_ATTRIBUTE_DATA` of `path`.
fn attributes(path: &[u16]) -> Option<Win32FileAttributeData> {
    let mut d = Win32FileAttributeData::default();
    (k::GetFileAttributesExW(start_of(path), 0, GuestPtr::of(&mut d)) != 0).then_some(d)
}

/// `sub` of a version block: its bytes.
fn ver_query<'b>(block: &'b [u8], sub: &str) -> Option<&'b [u8]> {
    let sub = wz(sub)?;
    let (mut at, mut len) = (GuestPtr::null(), 0u32);
    let base = start_of(block);
    if k::VerQueryValueW(base, start_of(&sub), GuestPtr::of(&mut at), GuestPtr::of(&mut len)) == 0 {
        return None;
    }
    let off = usize::try_from(at.addr().checked_sub(base.addr())?).ok()?;
    block.get(off..off + len as usize)
}

/// The file version (`dwFileVersionMS` high) and the first language of
/// `path`'s version resource.
fn version_of(path: &[u16]) -> (Option<u64>, Option<u16>) {
    let mut ignored = 0u32;
    let size = k::GetFileVersionInfoSizeExW(0, start_of(path), GuestPtr::of(&mut ignored));
    if size == 0 {
        return (None, None);
    }
    let mut block = host::bytes();
    if block.try_reserve_exact(size as usize).is_err() {
        return (None, None);
    }
    block.resize(size as usize, 0);
    if k::GetFileVersionInfoExW(0, start_of(path), 0, size, start_of_mut(&mut block)) == 0 {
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
pub(crate) struct NtMachine {
    /// The log file; `ACTION_LOG` has it while a custom action runs.
    log: Option<Owned>,
    /// The package that is installed, for the custom actions' sessions
    /// (D930).
    package: Option<Package>,
}

fn root(r: Root) -> Handle {
    Handle::from_wide(
        HKEY_CLASSES_ROOT
            + match r {
                Root::ClassesRoot => 0,
                Root::CurrentUser => 1,
                Root::LocalMachine => 2,
                Root::Users => 3,
            },
    )
}

fn view(key: Key<'_>) -> u32 {
    if key.wow64_32 { KEY_WOW64_32KEY } else { KEY_WOW64_64KEY }
}

fn open_key(key: Key<'_>, access: u32) -> Result<RegKey, u32> {
    let path = wz(key.path.trim_matches('\\')).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut h = Handle::NULL;
    result(k::RegOpenKeyExW(root(key.root), start_of(&path), 0, access | view(key), GuestPtr::of(&mut h)))?;
    Ok(RegKey(h))
}

/// Create `key` and its parents, and open it.
fn make_key(key: Key<'_>, access: u32) -> Result<RegKey, u32> {
    let path = wz(key.path.trim_matches('\\')).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut h = Handle::NULL;
    result(k::RegCreateKeyExW(
        root(key.root),
        start_of(&path),
        0,
        GuestPtr::null(),
        0,
        access | view(key),
        GuestPtr::null(),
        GuestPtr::of(&mut h),
        GuestPtr::null(),
    ))?;
    Ok(RegKey(h))
}

/// Value `name` of `key`, appended to `out`: its type.
fn query_value(key: &RegKey, name: &str, out: &mut Text<H>) -> Option<u32> {
    let name = wz(name)?;
    let query = |ty: &mut u32, data: GuestPtr<u8>, len: &mut u32| {
        k::RegQueryValueExW(key.0, start_of(&name), 0, GuestPtr::of(ty), data, GuestPtr::of(len))
    };
    loop {
        let (mut ty, mut len) = (0u32, 0u32);
        if query(&mut ty, GuestPtr::null(), &mut len) != 0 {
            return None;
        }
        let start = out.len();
        out.try_reserve_exact(len as usize).ok()?;
        out.resize(start + len as usize, 0);
        let mut got = len;
        match query(&mut ty, start_of_mut(&mut out[start..]), &mut got) {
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
        let log = LOG.write().as_mut().and_then(|file| {
            let h = k::CreateFileW(
                start_of(&file.path),
                GENERIC_WRITE,
                FILE_SHARE_READ,
                GuestPtr::null(),
                if file.append { OPEN_ALWAYS } else { CREATE_ALWAYS },
                FILE_ATTRIBUTE_NORMAL,
                Handle::NULL,
            );
            file.append = true;
            Owned::file(h).ok()
        });
        if let Some(log) = &log {
            let mut end = 0i64;
            k::SetFilePointerEx(log.handle(), 0, GuestPtr::of(&mut end), FILE_END);
            // The log is UTF-16, as Windows writes it (run 49606840429).
            if end == 0 {
                let _ = write_all(log, &[0xFF, 0xFE]);
            }
        }
        NtMachine { log, package: None }
    }

    /// A machine for the queries: no log.
    pub(crate) fn quiet() -> NtMachine {
        NtMachine { log: None, package: None }
    }
}

/// Load DLL `path`, call its export `entry` with the session `open` gives,
/// and unload it: the entry's return, or the Windows error that kept it
/// from running.
pub(crate) fn load_and_call(
    path: &str,
    entry: &str,
    open: impl FnOnce() -> Result<MsiHandle, u32>,
) -> Result<u32, u32> {
    let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let module = Module::load(start_of(&name), LOAD_WITH_ALTERED_SEARCH_PATH)?;
    let mut proc_name = bytes_of(entry.as_bytes()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    proc_name.push(0);
    let f = k::GetProcAddress(module.handle(), start_of(&proc_name));
    if f == 0 {
        return Err(last_error());
    }
    let h = open()?;
    Ok(GuestFn::<CustomAction>::new(f).call((h,)))
}

/// A DLL custom action's entry: `UINT __stdcall CustomAction(MSIHANDLE
/// hInstall)`.
type CustomAction = extern "system" fn(MsiHandle) -> u32;

/// Whether PE file `path` is for the other of the two widths minwine runs.
fn other_width(path: &str) -> bool {
    const I386: [u8; 2] = 0x14Cu16.to_le_bytes();
    const AMD64: [u8; 2] = 0x8664u16.to_le_bytes();
    let Ok(file) = open_read(path) else { return false };
    let read = |at: i64, out: &mut [u8]| {
        let mut got = 0u32;
        let len = out.len() as u32;
        k::SetFilePointerEx(file.handle(), at, GuestPtr::null(), 0) != 0
            && k::ReadFile(file.handle(), start_of_mut(out), len, GuestPtr::of(&mut got), 0) != 0
            && got == len
    };
    // `e_lfanew`, then the PE signature and `Machine`.
    let (mut offset, mut head) = ([0u8; 4], [0u8; 6]);
    let ok = read(0x3C, &mut offset) && read(i64::from(u32::from_le_bytes(offset)), &mut head);
    ok && head[..4] == *b"PE\0\0" && head[4..] == if WOW64 { AMD64 } else { I386 }
}

impl Machine<H> for NtMachine {
    fn read_value(&mut self, key: Key<'_>, name: &str, out: &mut Text<H>) -> Option<u32> {
        query_value(&open_key(key, KEY_QUERY_VALUE).ok()?, name, out)
    }

    fn write_value(&mut self, key: Key<'_>, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
        let key = make_key(key, KEY_SET_VALUE)?;
        let name = wz(name).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        result(k::RegSetValueExW(key.0, start_of(&name), 0, ty, start_of(data), data.len() as u32))
    }

    fn delete_value(&mut self, key: Key<'_>, name: &str) -> Result<(), u32> {
        let key = match open_key(key, KEY_SET_VALUE) {
            Ok(key) => key,
            Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
            Err(e) => return Err(e),
        };
        let name = wz(name).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        match k::RegDeleteValueW(key.0, start_of(&name)) {
            ERROR_FILE_NOT_FOUND => Ok(()),
            r => result(r),
        }
    }

    fn key_exists(&mut self, key: Key<'_>) -> bool {
        open_key(key, KEY_QUERY_VALUE).is_ok()
    }

    fn create_key(&mut self, key: Key<'_>) -> Result<(), u32> {
        make_key(key, KEY_QUERY_VALUE).map(drop)
    }

    fn delete_key(&mut self, key: Key<'_>) -> Result<(), u32> {
        let open = match open_key(key, KEY_ALL_ACCESS) {
            Ok(open) => open,
            Err(ERROR_FILE_NOT_FOUND) => return Ok(()),
            Err(e) => return Err(e),
        };
        // The subkeys and values, then the key itself in its view.
        result(k::RegDeleteTreeW(open.0, GuestPtr::null()))?;
        drop(open);
        let path = wz(key.path.trim_matches('\\')).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        match k::RegDeleteKeyExW(root(key.root), start_of(&path), view(key), 0) {
            ERROR_FILE_NOT_FOUND => Ok(()),
            r => result(r),
        }
    }

    fn names(&mut self, key: Key<'_>, subkeys: bool, out: &mut Vec<Text<H>, H>) -> bool {
        let Ok(key) = open_key(key, KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS) else { return false };
        // The longest value name, 16383 characters, and its NUL.
        const ROOM: u32 = 16384;
        let Some(mut buf) = text::room(ROOM as usize) else { return false };
        let none = GuestPtr::null();
        for i in 0.. {
            let mut len = ROOM;
            let (name, count) = (start_of_mut(&mut buf), GuestPtr::of(&mut len));
            let r = if subkeys {
                k::RegEnumKeyExW(key.0, i, name, count, 0, GuestPtr::null(), none, GuestPtr::null())
            } else {
                k::RegEnumValueW(key.0, i, name, count, 0, none, GuestPtr::null(), none)
            };
            if r != 0 {
                break;
            }
            match text::utf8_of(&buf[..(len.min(ROOM) as usize)]) {
                Some(name) => out.push(name),
                None => return false,
            }
        }
        true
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
        let file = Owned::file(k::CreateFileW(
            start_of(&name),
            GENERIC_WRITE,
            0,
            GuestPtr::null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            Handle::NULL,
        ))?;
        write_all(&file, data)
    }

    fn move_file(&mut self, from: &str, to: &str) -> Result<(), u32> {
        let (Some(f), Some(t)) = (wz(from), wz(to)) else { return Err(ERROR_NOT_ENOUGH_MEMORY) };
        done(k::MoveFileExW(start_of(&f), start_of(&t), 0))
    }

    fn delete_file(&mut self, path: &str) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        done(k::DeleteFileW(start_of(&name)))
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), u32> {
        let (Some(f), Some(t)) = (wz(from), wz(to)) else { return Err(ERROR_NOT_ENOUGH_MEMORY) };
        done(k::CopyFileW(start_of(&f), start_of(&t), 1))
    }

    fn dir_exists(&mut self, path: &str) -> bool {
        wz(path).and_then(|n| attributes(&n)).is_some_and(|d| d.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0)
    }

    fn create_dir(&mut self, path: &str) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        done(k::CreateDirectoryW(start_of(&name), GuestPtr::null()))
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), u32> {
        let name = wz(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        done(k::RemoveDirectoryW(start_of(&name)))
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
        let Some(find) = Search::first(start_of(&pattern), &mut d) else { return false };
        loop {
            let dots = matches!(d.file_name, [0x2E, 0, ..] | [0x2E, 0x2E, 0, ..]);
            if !dots {
                return false;
            }
            if !find.next(&mut d) {
                return true;
            }
        }
    }

    fn today(&mut self) -> u32 {
        let mut t = SystemTime::default();
        k::GetLocalTime(GuestPtr::of(&mut t));
        u32::from(t.year) * 10_000 + u32::from(t.month) * 100 + u32::from(t.day)
    }

    fn log(&mut self, line: &str) {
        if let Some(log) = &self.log {
            write_line(log, line);
        }
    }

    fn run_dll(&mut self, path: &str, entry: &str, state: &mut Install) -> Result<u32, u32> {
        *ACTION_LOG.write() = self.log.take();
        let mut session = None;
        let mut result = {
            // The DLL sees System32 as any code of this process does.
            let _own = Redirection::set(true);
            load_and_call(path, entry, || {
                let h = crate::session::open(state, self.package.clone())?;
                session = Some(h);
                Ok(h)
            })
        };
        if let Some(back) = session.and_then(crate::session::finish) {
            *state = back;
        }
        if result == Err(ERROR_BAD_EXE_FORMAT) && other_width(path) {
            result = crate::server::run(path, entry, state);
        }
        self.log = ACTION_LOG.write().take();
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
        done(k::CreateProcessW(
            GuestPtr::null(),
            start_of_mut(&mut command),
            GuestPtr::null(),
            GuestPtr::null(),
            0,
            0,
            GuestPtr::null(),
            directory.as_ref().map_or(GuestPtr::null(), |d| start_of(d)),
            GuestPtr::of(&mut startup),
            GuestPtr::of(&mut info),
        ))?;
        Ok(started(&info).into_raw().wide())
    }

    fn wait_process(&mut self, process: u64) -> Result<u32, u32> {
        let process = Owned::new(Handle::from_wide(process));
        let mut code = 0u32;
        if k::WaitForSingleObject(process.handle(), INFINITE) == WAIT_FAILED {
            return Err(last_error());
        }
        done(k::GetExitCodeProcess(process.handle(), GuestPtr::of(&mut code)))?;
        Ok(code)
    }

    fn release_process(&mut self, process: u64) {
        drop(Owned::new(Handle::from_wide(process)));
    }
}

/// The process that `CreateProcessW` started; its first thread's handle is
/// closed.
pub(crate) fn started(info: &ProcessInformation) -> Owned {
    drop(Owned::new(Handle::from_wide(nt_types::wide_s(info.thread))));
    Owned::new(Handle::from_wide(nt_types::wide_s(info.process)))
}

// ---------------------------------------------------------------- properties

/// What `GetEnvironmentStringsW` gave, freed when dropped.
struct EnvironmentBlock(GuestPtr<u16>);

impl Drop for EnvironmentBlock {
    fn drop(&mut self) {
        if !self.0.is_null() {
            k::FreeEnvironmentStringsW(self.0);
        }
    }
}

/// The process environment, as UTF-8 pairs.
struct Environment {
    pairs: Vec<(Bytes, Bytes), H>,
}

impl Environment {
    fn read() -> Result<Environment, u32> {
        let mut pairs = Vec::new_in(heap());
        let block = EnvironmentBlock(k::GetEnvironmentStringsW());
        if block.0.is_null() {
            return Ok(Environment { pairs });
        }
        let mut at = block.0;
        loop {
            let w = u16::read(at)?;
            if w.is_empty() {
                return Ok(Environment { pairs });
            }
            at = at.add(w.len() + 1);
            // `=C:` and the like are no variables.
            if let Some(eq) = w.iter().skip(1).position(|&c| c == u16::from(b'=')) {
                let name = text::utf8_of(&w[..eq + 1]).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                let value = text::utf8_of(&w[eq + 2..]).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
                pairs.push((name, value));
            }
        }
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
    old: Option<RedirectionState>,
}

impl Redirection {
    /// System32 redirected (`on`), or not.
    fn set(on: bool) -> Redirection {
        if !WOW64 {
            return Redirection { old: None };
        }
        let mut old = RedirectionState::NULL;
        if k::Wow64DisableWow64FsRedirection(GuestPtr::of(&mut old)) == 0 {
            return Redirection { old: None };
        }
        if on {
            k::Wow64RevertWow64FsRedirection(RedirectionState::NULL);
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
        let (version, build, sp_major, sp_minor, product_type) = if k::GetVersionExW(GuestPtr::of(&mut os)) != 0 {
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
        k::GetNativeSystemInfo(GuestPtr::of(&mut si));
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
const CURRENT_PROCESS: Handle = Handle::from_wide(u64::MAX);

/// The process's user as SID text (`S-1-5-21-…`), from the token's
/// `TOKEN_USER`, whose SID pointer points into the same buffer.
fn user_sid() -> Option<Bytes> {
    let mut token = Handle::NULL;
    done(k::OpenProcessToken(CURRENT_PROCESS, TOKEN_QUERY, GuestPtr::of(&mut token))).ok()?;
    let token = Owned::new(token);
    let mut buf = [0u8; 128];
    let mut len = 0u32;
    let (info, room) = (start_of_mut(&mut buf), buf.len() as u32);
    done(k::GetTokenInformation(token.handle(), TOKEN_USER, info, room, GuestPtr::of(&mut len))).ok()?;
    let sid = nt_types::wide(Ptr::from_le_bytes(buf.get(..size_of::<Ptr>())?.try_into().ok()?));
    let at = usize::try_from(sid.checked_sub(info.addr())?).ok()?;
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
    let need = k::GetFullPathNameW(start_of(&z), 0, GuestPtr::null(), GuestPtr::null());
    if need == 0 {
        return text::copy(path);
    }
    let mut out = text::room(need as usize)?;
    let got = k::GetFullPathNameW(start_of(&z), need, start_of_mut(&mut out), GuestPtr::null());
    if got == 0 || got >= need {
        return text::copy(path);
    }
    out.truncate(got as usize);
    Some(out)
}

/// Install the package at `path` with `command_line`.
fn install(path: &[u16], command_line: &[u16]) -> Result<(), u32> {
    let _running = Running::start()?;
    let level = UI_LEVEL.load(Ordering::Relaxed) & !INSTALLUILEVEL_FLAGS;
    let mut machine = NtMachine::new();
    if level != INSTALLUILEVEL_NONE && level != INSTALLUILEVEL_DEFAULT {
        machine.log("minwine: the installer UI is not shown; the install runs with no UI (D925)");
    }
    let command8 = text::utf8_of(command_line).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let (package, path8) = open_package(path, &mut machine)?;
    result(with_init(package, &path8, &command8, &mut machine, |package, machine, init| {
        msi_install::actions::install(heap(), package, machine, init)
    })?)
}

/// Open the package at `path` on the host: the package and its full path.
fn open_package(path: &[u16], machine: &mut NtMachine) -> Result<(Package, Bytes), u32> {
    let full = full_path(path).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let path8 = text::utf8_of(&full).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    if machine.file_info(as_str(&path8)).is_none() {
        return Err(ERROR_FILE_NOT_FOUND);
    }
    match Package::open(&full) {
        Ok(package) => Ok((package, path8)),
        Err(ERROR_NOT_ENOUGH_MEMORY) => Err(ERROR_NOT_ENOUGH_MEMORY),
        Err(_) => Err(ERROR_INSTALL_PACKAGE_INVALID),
    }
}

impl HostPackage {
    /// `package`, opened from `path`.
    fn new(package: Package, path: &[u8]) -> Result<HostPackage, u32> {
        let summary = package.summary().map_err(host_error)?.ok_or(ERROR_INSTALL_PACKAGE_INVALID)?;
        let folder_end = path.iter().rposition(|&c| c == b'\\').map_or(0, |i| i + 1);
        let folder = bytes_of(&path[..folder_end]).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        Ok(HostPackage { package, folder, summary })
    }
}

/// `f` over `package`, opened from `path`, with the properties and the
/// environment of a new session. System32 is not redirected meanwhile.
fn with_init<R>(
    package: Package,
    path: &[u8],
    command_line: &[u8],
    machine: &mut NtMachine,
    f: impl FnOnce(&mut HostPackage, &mut NtMachine, &Init<'_>) -> R,
) -> Result<R, u32> {
    machine.package = Some(package.clone());
    let mut package = HostPackage::new(package, path)?;
    let env = Environment::read()?;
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
    let _native = Redirection::set(false);
    Ok(f(&mut package, machine, &init))
}

/// A program's own session over the package at `path` (D1198): the package,
/// its full path and the state.
pub(crate) fn open_session(path: &[u16]) -> Result<(Package, Bytes, Install), u32> {
    let mut machine = NtMachine::new();
    let (package, path8) = open_package(path, &mut machine)?;
    let state = with_init(package.clone(), &path8, &[], &mut machine, |package, machine, init| {
        msi_install::driven::open(heap(), package, machine, init)
    })??;
    Ok((package, path8, state))
}

/// Run `what` in a program's own session over `package`: the state after it,
/// and what became of it.
pub(crate) fn in_session(
    package: Package,
    path: &[u8],
    state: Install,
    what: msi_install::driven::Run<'_>,
) -> (Install, Result<(), u32>) {
    let _running = match Running::start() {
        Ok(running) => running,
        Err(e) => return (state, Err(e)),
    };
    match HostPackage::new(package.clone(), path) {
        Ok(mut host) => {
            let mut machine = NtMachine { package: Some(package), ..NtMachine::new() };
            let _native = Redirection::set(false);
            let (state, r) = msi_install::driven::run(heap(), state, &mut host, &mut machine, what);
            (state, result(r))
        }
        Err(e) => (state, Err(e)),
    }
}

/// `UINT MsiInstallProductW(LPCWSTR szPackagePath, LPCWSTR
/// szCommandLine)`: install, or with `REMOVE=ALL` remove, the package
/// (Learn). A NULL path is `ERROR_INVALID_PARAMETER` and a missing file
/// `ERROR_FILE_NOT_FOUND` (run 49606840429).
pub extern "system" fn MsiInstallProductW(path: GuestPtr<u16>, command_line: GuestPtr<u16>) -> u32 {
    code(install_product(path, command_line))
}

/// `MsiInstallProductA`: [`MsiInstallProductW`] with ANSI strings.
pub extern "system" fn MsiInstallProductA(path: GuestPtr<u8>, command_line: GuestPtr<u8>) -> u32 {
    code(install_product(path, command_line))
}

fn install_product<C: Char>(path: GuestPtr<C>, line: GuestPtr<C>) -> Result<(), u32> {
    let (path, line) = (text_in(path), text_or_none(line));
    install(&path?, &line?.unwrap_or_else(text::wide))
}

/// Configure registered `product`: remove it, or run its install again.
fn configure<C: Char>(product: GuestPtr<C>, state: i32, command_line: GuestPtr<C>) -> Result<(), u32> {
    let extra = text_or_none(command_line)?.unwrap_or_else(text::wide);
    let product = text::utf8_of(&text_in(product)?).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut machine = NtMachine::quiet();
    match query::product_state(&heap(), &mut machine, as_str(&product)) {
        INSTALLSTATE_INVALIDARG => return Err(ERROR_INVALID_PARAMETER),
        INSTALLSTATE_UNKNOWN => return Err(ERROR_UNKNOWN_PRODUCT),
        _ => {}
    }
    let line: &str = match state {
        INSTALLSTATE_ABSENT => "REMOVE=ALL",
        INSTALLSTATE_DEFAULT => "",
        // Advertising and per-feature states are not done (D925).
        _ => return Err(ERROR_CALL_NOT_IMPLEMENTED),
    };
    let package = query::local_package(&heap(), &mut machine, as_str(&product))?;
    let package = text::wide_of_utf8(&package).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let mut command = text::wide_of_utf8(line.as_bytes()).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    if !extra.is_empty() {
        command.try_reserve(extra.len() + 1).map_err(|_| ERROR_NOT_ENOUGH_MEMORY)?;
        if !command.is_empty() {
            command.push(u16::from(b' '));
        }
        command.extend_from_slice(&extra);
    }
    install(&package, &command)
}

/// `UINT MsiConfigureProductW(LPCWSTR szProduct, int iInstallLevel,
/// INSTALLSTATE eInstallState)`: `INSTALLSTATE_ABSENT` removes the
/// product through its cached package, `INSTALLSTATE_DEFAULT` runs the
/// install again; the other states are `ERROR_CALL_NOT_IMPLEMENTED`
/// (D925). An unknown product is `ERROR_UNKNOWN_PRODUCT` (run 49606840429).
pub extern "system" fn MsiConfigureProductW(product: GuestPtr<u16>, _level: i32, state: i32) -> u32 {
    code(configure(product, state, GuestPtr::null()))
}

/// `MsiConfigureProductA`: [`MsiConfigureProductW`] with an ANSI product.
pub extern "system" fn MsiConfigureProductA(product: GuestPtr<u8>, _level: i32, state: i32) -> u32 {
    code(configure(product, state, GuestPtr::null()))
}

/// `UINT MsiConfigureProductExW(LPCWSTR szProduct, int iInstallLevel,
/// INSTALLSTATE eInstallState, LPCWSTR szCommandLine)`:
/// [`MsiConfigureProductW`] with more properties.
pub extern "system" fn MsiConfigureProductExW(
    product: GuestPtr<u16>,
    _level: i32,
    state: i32,
    command_line: GuestPtr<u16>,
) -> u32 {
    code(configure(product, state, command_line))
}

/// `MsiConfigureProductExA`: [`MsiConfigureProductExW`] with ANSI strings.
pub extern "system" fn MsiConfigureProductExA(
    product: GuestPtr<u8>,
    _level: i32,
    state: i32,
    command_line: GuestPtr<u8>,
) -> u32 {
    code(configure(product, state, command_line))
}

/// `INSTALLUILEVEL MsiSetInternalUI(INSTALLUILEVEL dwUILevel, HWND
/// *phWnd)`: the previous level; `INSTALLUILEVEL_NOCHANGE` for an invalid
/// one (Learn). The level is kept, but every install runs with no UI
/// (D925).
pub extern "system" fn MsiSetInternalUI(level: u32, _window: GuestPtr<Hwnd>) -> u32 {
    let base = level & !INSTALLUILEVEL_FLAGS;
    if base > INSTALLUILEVEL_FULL {
        return INSTALLUILEVEL_NOCHANGE;
    }
    if base == INSTALLUILEVEL_NOCHANGE {
        return UI_LEVEL.load(Ordering::Relaxed);
    }
    UI_LEVEL.swap(level, Ordering::Relaxed)
}

/// An `INSTALLUI_HANDLER` function of the program's.
pub struct UiHandler;

/// The handler `MsiSetExternalUI` set.
static UI_HANDLER: SpinLock<GuestPtr<UiHandler>> = SpinLock::new(GuestPtr::null());

fn set_external_ui(handler: GuestPtr<UiHandler>) -> GuestPtr<UiHandler> {
    if !handler.is_null() {
        guest_common::log::log(&[b"msi: an external UI handler was set; it gets no messages (D1198)"]);
    }
    core::mem::replace(&mut *UI_HANDLER.lock(), handler)
}

/// `INSTALLUI_HANDLERW MsiSetExternalUIW(INSTALLUI_HANDLERW puiHandler,
/// DWORD dwMessageFilter, LPVOID pvContext)`: the previous handler (Learn).
/// The handler is kept and never called: installs run with no UI (D925), so
/// a program that shows progress by it shows none.
pub extern "system" fn MsiSetExternalUIW(
    handler: GuestPtr<UiHandler>,
    _filter: u32,
    _context: Ptr,
) -> GuestPtr<UiHandler> {
    set_external_ui(handler)
}

/// `MsiSetExternalUIA`: [`MsiSetExternalUIW`], the one handler of both.
pub extern "system" fn MsiSetExternalUIA(
    handler: GuestPtr<UiHandler>,
    _filter: u32,
    _context: Ptr,
) -> GuestPtr<UiHandler> {
    set_external_ui(handler)
}

/// `UINT MsiSetExternalUIRecord(PINSTALLUI_HANDLER_RECORD puiHandler, DWORD
/// dwMessageFilter, LPVOID pvContext, PPINSTALLUI_HANDLER_RECORD
/// ppuiPrevHandler)`: a handler that takes records; like [`MsiSetExternalUIW`]'s
/// it is kept and never called.
pub extern "system" fn MsiSetExternalUIRecord(
    handler: GuestPtr<UiHandler>,
    _filter: u32,
    _context: Ptr, // raw-address: the program's own, not used
    previous: GuestPtr<GuestPtr<UiHandler>>,
) -> u32 {
    /// Learn has the two kinds of handler apart.
    static RECORD_HANDLER: SpinLock<GuestPtr<UiHandler>> = SpinLock::new(GuestPtr::null());
    if !handler.is_null() {
        guest_common::log::log(&[b"msi: an external UI handler was set; it gets no messages (D1198)"]);
    }
    let old = core::mem::replace(&mut *RECORD_HANDLER.lock(), handler);
    if !previous.is_null() {
        previous.write(old);
    }
    crate::ERROR_SUCCESS
}

fn enable_log<C: Char>(path: GuestPtr<C>, attributes: u32) -> Result<(), u32> {
    let file = match text_or_none(path)? {
        Some(p) => {
            let path = wz_of(&p).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
            Some(LogFile { path, append: attributes & LOG_APPEND != 0 })
        }
        None => None,
    };
    *LOG.write() = file;
    Ok(())
}

/// `UINT MsiEnableLogW(DWORD dwLogMode, LPCWSTR szLogFile, DWORD
/// dwLogAttributes)`: the installs' log file, or none for NULL (Learn).
/// Every mode logs the same lines: each action and what failed.
pub extern "system" fn MsiEnableLogW(_mode: u32, path: GuestPtr<u16>, attributes: u32) -> u32 {
    code(enable_log(path, attributes))
}

/// `MsiEnableLogA`: [`MsiEnableLogW`] with an ANSI path.
pub extern "system" fn MsiEnableLogA(_mode: u32, path: GuestPtr<u8>, attributes: u32) -> u32 {
    code(enable_log(path, attributes))
}

// ---------------------------------------------------------------- queries

fn product_state<C: Char>(product: GuestPtr<C>) -> i32 {
    let Some(code) = text_in(product).ok().and_then(|p| text::utf8_of(&p)) else { return INSTALLSTATE_INVALIDARG };
    query::product_state(&heap(), &mut NtMachine::quiet(), as_str(&code))
}

/// `INSTALLSTATE MsiQueryProductStateW(LPCWSTR szProduct)`:
/// `INSTALLSTATE_DEFAULT` for a registered product, `INSTALLSTATE_UNKNOWN`
/// for another GUID, `INSTALLSTATE_INVALIDARG` for no GUID (run
/// 49606840429).
pub extern "system" fn MsiQueryProductStateW(product: GuestPtr<u16>) -> i32 {
    product_state(product)
}

/// `MsiQueryProductStateA`: [`MsiQueryProductStateW`] with an ANSI product.
pub extern "system" fn MsiQueryProductStateA(product: GuestPtr<u8>) -> i32 {
    product_state(product)
}

/// The path of the package that installed `product` keeps.
pub(crate) fn cached_package<C: Char>(product: GuestPtr<C>) -> Result<Wide, u32> {
    let product = text::utf8_of(&text_in(product)?).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let path = query::local_package(&heap(), &mut NtMachine::quiet(), as_str(&product))?;
    text::wide_of_utf8(&path).ok_or(ERROR_NOT_ENOUGH_MEMORY)
}

fn feature_state<C: Char>(product: GuestPtr<C>, feature: GuestPtr<C>) -> i32 {
    if feature.is_null() {
        return INSTALLSTATE_INVALIDARG;
    }
    let state = product_state(product);
    if state < 0 {
        return state;
    }
    // Which features an install chose is not recorded.
    guest_common::log::log(&[
        b"msi: limit msi-feature-state: the state of an installed product's feature is not known",
    ]);
    INSTALLSTATE_UNKNOWN
}

/// `INSTALLSTATE MsiQueryFeatureStateW(LPCWSTR szProduct, LPCWSTR szFeature)`:
/// `INSTALLSTATE_UNKNOWN` for a product that is not installed (Learn; D1633).
/// The features of one that is are not known here, which is logged.
pub extern "system" fn MsiQueryFeatureStateW(product: GuestPtr<u16>, feature: GuestPtr<u16>) -> i32 {
    feature_state(product, feature)
}

/// `MsiQueryFeatureStateA`: [`MsiQueryFeatureStateW`] with ANSI strings.
pub extern "system" fn MsiQueryFeatureStateA(product: GuestPtr<u8>, feature: GuestPtr<u8>) -> i32 {
    feature_state(product, feature)
}

fn product_info<C: Char>(product: GuestPtr<C>, property: GuestPtr<C>, out: TextOut<C>) -> Result<(), u32> {
    let (product, property) = (text_in(product), text_in(property));
    let (product, property) = (product?, property?);
    let product = text::utf8_of(&product).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let property = text::utf8_of(&property).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    out.check()?;
    let value = query::product_info(&heap(), &mut NtMachine::quiet(), as_str(&product), as_str(&property))?;
    out.write(&text::wide_of_utf8(&value).ok_or(ERROR_NOT_ENOUGH_MEMORY)?)
}

/// `UINT MsiGetProductInfoW(LPCWSTR szProduct, LPCWSTR szAttribute,
/// LPWSTR lpValueBuf, LPDWORD pcchValueBuf)`: a registered product's
/// property (Learn; the layout of D926).
pub extern "system" fn MsiGetProductInfoW(
    product: GuestPtr<u16>,
    property: GuestPtr<u16>,
    buf: GuestPtr<u16>,
    count: GuestPtr<u32>,
) -> u32 {
    code(product_info(product, property, TextOut { buf, count }))
}

/// `MsiGetProductInfoA`: [`MsiGetProductInfoW`] with ANSI strings.
pub extern "system" fn MsiGetProductInfoA(
    product: GuestPtr<u8>,
    property: GuestPtr<u8>,
    buf: GuestPtr<u8>,
    count: GuestPtr<u32>,
) -> u32 {
    code(product_info(product, property, TextOut { buf, count }))
}

/// A GUID and its NUL into the caller's 39-character buffer.
fn write_guid<C: Char>(guid: &[u8], buf: GuestPtr<C>) {
    let n = guid.len().min(38);
    let mut z = [C::of(0); 39];
    for (d, s) in z.iter_mut().zip(&guid[..n]) {
        *d = C::of(*s);
    }
    GuestSlice::new(buf, n + 1).copy_from(&z[..=n]);
}

fn enum_products<C: Char>(index: u32, buf: GuestPtr<C>) -> Result<(), u32> {
    if buf.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    write_guid(&query::enum_products(&heap(), &mut NtMachine::quiet(), index)?, buf);
    Ok(())
}

/// `UINT MsiEnumProductsW(DWORD iProductIndex, LPWSTR lpProductBuf)`: the
/// `iProductIndex`th registered product; `ERROR_NO_MORE_ITEMS` after the
/// last (Learn).
pub extern "system" fn MsiEnumProductsW(index: u32, buf: GuestPtr<u16>) -> u32 {
    code(enum_products(index, buf))
}

/// `MsiEnumProductsA`: [`MsiEnumProductsW`] into an ANSI buffer.
pub extern "system" fn MsiEnumProductsA(index: u32, buf: GuestPtr<u8>) -> u32 {
    code(enum_products(index, buf))
}

fn enum_related<C: Char>(upgrade: GuestPtr<C>, reserved: u32, index: u32, buf: GuestPtr<C>) -> Result<(), u32> {
    let upgrade = text_in(upgrade)?;
    if reserved != 0 || buf.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let code = text::utf8_of(&upgrade).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    write_guid(&query::enum_related(&heap(), &mut NtMachine::quiet(), as_str(&code), index)?, buf);
    Ok(())
}

/// `UINT MsiEnumRelatedProductsW(LPCWSTR lpUpgradeCode, DWORD dwReserved,
/// DWORD iProductIndex, LPWSTR lpProductBuf)`: the `iProductIndex`th
/// registered product of the upgrade code (Learn).
pub extern "system" fn MsiEnumRelatedProductsW(
    upgrade: GuestPtr<u16>,
    reserved: u32,
    index: u32,
    buf: GuestPtr<u16>,
) -> u32 {
    code(enum_related(upgrade, reserved, index, buf))
}

/// `MsiEnumRelatedProductsA`: [`MsiEnumRelatedProductsW`] with ANSI
/// strings.
pub extern "system" fn MsiEnumRelatedProductsA(
    upgrade: GuestPtr<u8>,
    reserved: u32,
    index: u32,
    buf: GuestPtr<u8>,
) -> u32 {
    code(enum_related(upgrade, reserved, index, buf))
}
