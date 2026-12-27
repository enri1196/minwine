//! The event log functions (M11, D880, D1308): `ReportEvent` writes,
//! `ReadEventLog` and its companions read. minwine has no event log service:
//! the functions keep the logs themselves, as `.evt` files
//! (`rtl::eventlog`) in the prefix's `Windows\minwine\EventLog`. A log is
//! locked by opening a file beside it alone, so that the log itself can be
//! replaced at once. Every event is a line of minwine's own log too (D66).
//!
//! `limit eventlog-size`: a log holds 1 MB, Learn's default, and drops its
//! oldest events when it is full. `limit eventlog-notify`:
//! `NotifyChangeEventLog` is told of this process's events only.

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::handles::Table;
use guest_common::ptr::{self, GuestPtr, addr_of};
use guest_common::sync::SpinLock;
use nt_types::{Ptr, SPtr, wide, wide_s};
use rtl::eventlog::{self as format, Header, Log, Read, Record, Text};

use crate::old::security;
use crate::old::store::Part;
use crate::old::store::{self, Bytes, HKLM, Key, NO_MEMORY, Units, done, fail};
use crate::old::{self as k, ProcessHeap};

type R<T> = Result<T, u32>;

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_SHARING_VIOLATION: u32 = 32;
const ERROR_HANDLE_EOF: u32 = 38;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_INVALID_LEVEL: u32 = 124;
const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_INVALID_SID: u32 = 1337;
const ERROR_NO_SYSTEM_RESOURCES: u32 = 1450;
const ERROR_EVENTLOG_FILE_CORRUPT: u32 = 1500;
const ERROR_LOG_FILE_FULL: u32 = 1502;
const ERROR_EVENTLOG_FILE_CHANGED: u32 = 1503;
/// `RPC_S_SERVER_UNAVAILABLE`: another computer's event log (inferred).
const RPC_S_SERVER_UNAVAILABLE: u32 = 1722;
const RPC_S_INVALID_BOUND: u32 = 1734;

// ---------------------------------------------------------------------------
// Handles.

/// A short string held in place.
#[derive(Clone, Copy)]
struct Name<const N: usize>([u16; N], usize);

impl<const N: usize> Name<N> {
    /// `None` when it does not fit with a NUL.
    fn new(s: &[u16]) -> Option<Name<N>> {
        let mut n = Name([0; N], s.len());
        n.0.get_mut(..N - 1)?.get_mut(..s.len())?.copy_from_slice(s);
        Some(n)
    }

    fn ascii(s: &str) -> Name<N> {
        let mut n = Name([0; N], s.len().min(N - 1));
        n.0[..N - 1].iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = b.into());
        n
    }

    fn get(&self) -> &[u16] {
        &self.0[..self.1]
    }
}

/// A log's name; a longer one is not found.
type LogName = Name<64>;
/// A source's name, or a backup file's path.
type Long = Name<512>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `RegisterEventSource`'s.
    Source,
    /// `OpenEventLog`'s.
    Log,
    /// `OpenBackupEventLog`'s.
    Backup,
}

#[derive(Clone, Copy)]
struct Open {
    kind: Kind,
    log: LogName,
    /// The source, or a backup's path.
    name: Long,
    /// How often the log had been cleared when it was opened.
    cleared: u32,
    /// Where the next sequential read goes on.
    at: Option<u32>,
}

/// The handles open at once (`limit eventlog-handles`).
static OPEN: Table<Box<Open, ProcessHeap>, 64> = Table::new();

fn add(o: Open) -> R<u64> {
    let b = guest_common::try_box!(o, ProcessHeap::new()).map_err(|_| NO_MEMORY)?;
    OPEN.insert(b).map_err(|_| ERROR_NO_SYSTEM_RESOURCES)
}

fn handle(r: R<u64>) -> u64 {
    r.unwrap_or_else(|e| fail(e).into())
}

fn opened(h: SPtr) -> R<Open> {
    OPEN.with(wide_s(h), |o| **o).ok_or(ERROR_INVALID_HANDLE)
}

/// The log a handle can read: not an event source's.
fn readable(h: SPtr) -> R<Open> {
    opened(h).and_then(|o| if o.kind == Kind::Source { Err(ERROR_INVALID_HANDLE) } else { Ok(o) })
}

fn text(p: Ptr, ansi: bool, max: usize) -> R<Option<Units>> {
    store::text(wide(p), ansi, max, ERROR_INVALID_PARAMETER)
}

/// Is the server this computer?
fn local(server: Ptr, ansi: bool) -> R<()> {
    let Some(mut s) = text(server, ansi, 256)? else { return Ok(()) };
    s.try_reserve(1).map_err(|_| NO_MEMORY)?;
    s.push(0);
    if crate::old::local(s.as_ptr() as u64) { Ok(()) } else { Err(RPC_S_SERVER_UNAVAILABLE) }
}

// ---------------------------------------------------------------------------
// Which log.

/// Learn's `Eventlog` key.
const LOGS: &str = "SYSTEM\\CurrentControlSet\\Services\\EventLog";
const STATE: &str = "SOFTWARE\\minwine\\EventLog\\";
const APPLICATION: &str = "Application";
const SECURITY: &str = "Security";
/// The logs every installation has.
const STANDARD: [&str; 3] = [APPLICATION, "System", SECURITY];

fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| rtl::case::upcase(a) == rtl::case::upcase(b))
}

fn has_key(path: &[Part]) -> bool {
    Key::open(HKLM, path, false).is_ok()
}

/// A name that is one registry key's and no path.
fn is_plain(s: &[u16]) -> bool {
    !s.is_empty() && !s.contains(&u16::from(b'\\'))
}

/// The log of that name: a standard one or a custom log of the registry.
fn log_named(name: &[u16]) -> Option<LogName> {
    let standard = STANDARD.iter().map(|s| LogName::ascii(s)).find(|s| same(s.get(), name));
    standard.or_else(|| {
        let known = is_plain(name) && has_key(&[Part::Text(LOGS), Part::Text("\\"), Part::Units(name)]);
        LogName::new(name).filter(|_| known)
    })
}

/// The log a source writes to: the one that has it as a subkey, the log of
/// that very name, or the Application log (Learn).
fn log_of_source(source: &[u16]) -> LogName {
    if let Some(log) = log_named(source) {
        return log;
    }
    let root = Key::open(HKLM, &[Part::Text(LOGS)], false).ok().filter(|_| is_plain(source));
    let mut logs = (0..).map_while(|i| root.as_ref()?.child(i));
    let slash = || Part::Text("\\");
    logs.find(|log| has_key(&[Part::Text(LOGS), slash(), Part::Units(log), slash(), Part::Units(source)]))
        .and_then(|log| log_named(&log))
        .unwrap_or(LogName::ascii(APPLICATION))
}

/// How often a log was cleared or started again: a handle from before cannot
/// read it.
fn cleared(log: &LogName) -> u32 {
    let k = Key::open(HKLM, &[Part::Text(STATE), Part::Units(log.get())], false);
    k.ok().and_then(|k| k.dword("Cleared")).unwrap_or(0)
}

/// End the reading of a log, which the caller has locked, by the handles
/// there are.
fn count_cleared(log: &LogName) -> R<()> {
    let n = cleared(log).wrapping_add(1);
    Key::create(HKLM, &[Part::Text(STATE), Part::Units(log.get())])?.0.set_dword("Cleared", n)
}

// ---------------------------------------------------------------------------
// Files.

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const SHARE_READ: u32 = 1;
const CREATE_NEW: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
/// The longest backup file read.
const MAX_FILE: u64 = 1 << 26;

struct File(u64);

impl Drop for File {
    fn drop(&mut self) {
        k::CloseHandle(self.0);
    }
}

impl File {
    /// `path` ends with a NUL.
    fn open(path: &[u16], access: u32, share: u32, how: u32) -> R<File> {
        match k::CreateFileW(path.as_ptr() as u64, access, share, 0, how, 0, 0) {
            u64::MAX => Err(k::GetLastError()),
            h => Ok(File(h)),
        }
    }

    /// The lock of the log at `path`, until it is dropped: a file beside the
    /// log, open for this handle alone. Tried again while another has it,
    /// for a few seconds.
    fn lock(path: &[u16]) -> R<File> {
        let path = beside(path, "lock")?;
        for _ in 0..3000 {
            match File::open(&path, GENERIC_WRITE, 0, OPEN_ALWAYS) {
                Err(ERROR_SHARING_VIOLATION) => k::Sleep(1),
                r => return r,
            }
        }
        Err(ERROR_SHARING_VIOLATION)
    }

    fn size(&self) -> R<u64> {
        let mut n = 0u64;
        if k::GetFileSizeEx(self.0, addr_of(&mut n)) == 0 { Err(k::GetLastError()) } else { Ok(n) }
    }

    fn seek(&self, to: u32) -> R<()> {
        if k::SetFilePointerEx(self.0, u64::from(to), 0, 0) == 0 { Err(k::GetLastError()) } else { Ok(()) }
    }

    fn read(&self, at: u32, n: usize) -> R<Bytes> {
        self.seek(at)?;
        let mut v = store::new_bytes();
        v.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
        v.resize(n, 0);
        let mut got = 0u32;
        if n != 0 && k::ReadFile(self.0, v.as_mut_ptr() as u64, n as u32, addr_of(&mut got), 0) == 0 {
            return Err(k::GetLastError());
        }
        v.truncate(got as usize);
        Ok(v)
    }

    fn all(&self) -> R<Bytes> {
        let n = self.size()?;
        if n > MAX_FILE { Err(ERROR_EVENTLOG_FILE_CORRUPT) } else { self.read(0, n as usize) }
    }

    fn write(&self, at: u32, b: &[u8]) -> R<()> {
        self.seek(at)?;
        let mut done = 0u32;
        if k::WriteFile(self.0, b.as_ptr() as u64, b.len() as u32, addr_of(&mut done), 0) == 0 {
            return Err(k::GetLastError());
        }
        if done as usize == b.len() { Ok(()) } else { Err(ERROR_LOG_FILE_FULL) }
    }

    /// Make the new file a log of `records`.
    fn fill(&self, h: &Header, records: &[&[u8]]) -> R<()> {
        let mut v = store::new_bytes();
        let n: usize = records.iter().map(|r| r.len()).sum();
        v.try_reserve_exact(format::HEADER + n + format::END).map_err(|_| NO_MEMORY)?;
        v.extend_from_slice(&h.bytes());
        records.iter().for_each(|r| v.extend_from_slice(r));
        v.extend_from_slice(&h.end_record());
        self.write(0, &v)?;
        if k::FlushFileBuffers(self.0) == 0 { Err(k::GetLastError()) } else { Ok(()) }
    }
}

/// The path of the file beside the log at `path` that has the extension
/// `ext`, with a NUL.
fn beside(path: &[u16], ext: &str) -> R<Units> {
    let stem = &path[..path.len() - EXTENSION.len()];
    let mut p = store::new_units();
    p.try_reserve_exact(stem.len() + ext.len() + 1).map_err(|_| NO_MEMORY)?;
    p.extend_from_slice(stem);
    p.extend(ext.bytes().chain([0]).map(u16::from));
    Ok(p)
}

/// Make the log at `path`, which the caller has locked, one of `records`: a
/// new file takes its place, so that a program that ends midway leaves the
/// old log or the new one.
fn rewrite(path: &[u16], h: &Header, records: &[&[u8]]) -> R<()> {
    /// `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.
    const REPLACE: u32 = 1 | 8;
    let new = beside(path, "new")?;
    File::open(&new, GENERIC_WRITE, 0, CREATE_ALWAYS)?.fill(h, records)?;
    let moved = k::MoveFileExW(new.as_ptr() as u64, path.as_ptr() as u64, REPLACE);
    if moved == 0 { Err(k::GetLastError()) } else { Ok(()) }
}

/// What the path of a log's file ends with.
const EXTENSION: &str = "evt\0";

/// The path of a log's file, with a NUL, its folders made. A name with other
/// than letters, digits, spaces, `-` and `_` becomes a hash.
fn path_of(log: &LogName) -> R<Units> {
    let mut dir = [0u16; 260];
    let n = k::GetSystemWindowsDirectoryW(dir.as_mut_ptr() as u64, dir.len() as u32) as usize;
    let dir = dir.get(..n).filter(|d| !d.is_empty()).ok_or(ERROR_FILE_NOT_FOUND)?;
    let mut p = store::new_units();
    p.try_reserve_exact(n + 128).map_err(|_| NO_MEMORY)?;
    p.extend_from_slice(dir);
    for part in ["\\minwine", "\\EventLog"] {
        p.extend(part.bytes().map(u16::from));
        p.push(0);
        // One that is there already is no error; any other shows when the
        // file is opened.
        k::CreateDirectoryW(p.as_ptr() as u64, 0);
        p.pop();
    }
    p.push(b'\\'.into());
    let plain = |&u: &u16| u8::try_from(u).is_ok_and(|b| b.is_ascii_alphanumeric() || b"-_ ".contains(&b));
    if log.get().iter().all(plain) {
        p.extend_from_slice(log.get());
    } else {
        p.extend_from_slice(&store::hashed(log.get()).ok_or(NO_MEMORY)?);
    }
    p.push(b'.'.into());
    p.extend(EXTENSION.bytes().map(u16::from));
    Ok(p)
}

/// The header and the records of a log file.
struct Loaded {
    header: Header,
    bytes: Bytes,
}

impl Loaded {
    fn new(file: &[u8]) -> R<Loaded> {
        let corrupt = |_| ERROR_EVENTLOG_FILE_CORRUPT;
        let header = Header::parse(file).map_err(corrupt)?;
        let [a, b] = format::parts(file, &header).map_err(corrupt)?;
        let mut bytes = store::new_bytes();
        bytes.try_reserve_exact(a.len() + b.len()).map_err(|_| NO_MEMORY)?;
        bytes.extend_from_slice(a);
        bytes.extend_from_slice(b);
        Log::open(&bytes, &header).map_err(corrupt)?;
        Ok(Loaded { header, bytes })
    }

    /// The log at `path`, which the caller has locked; `None` for one that
    /// is not there yet, or has nothing in it.
    fn at(path: &[u16]) -> R<Option<Loaded>> {
        let b = match File::open(path, GENERIC_READ, SHARE_READ, OPEN_EXISTING) {
            Ok(f) => f.all()?,
            Err(ERROR_FILE_NOT_FOUND) => return Ok(None),
            Err(e) => return Err(e),
        };
        if b.is_empty() { Ok(None) } else { Loaded::new(&b).map(Some) }
    }

    fn empty() -> Loaded {
        Loaded { header: Header::EMPTY, bytes: store::new_bytes() }
    }

    fn log(&self) -> R<Log<'_>> {
        Log::open(&self.bytes, &self.header).map_err(|_| ERROR_EVENTLOG_FILE_CORRUPT)
    }
}

fn load(o: &Open) -> R<Loaded> {
    if o.kind == Kind::Backup {
        let l = Loaded::new(&File::open(&o.name.0, GENERIC_READ, SHARE_READ, OPEN_EXISTING)?.all()?)?;
        return if l.header.is_dirty() { Err(ERROR_EVENTLOG_FILE_CORRUPT) } else { Ok(l) };
    }
    let path = path_of(&o.log)?;
    let _lock = File::lock(&path)?;
    if cleared(&o.log) != o.cleared {
        return Err(ERROR_EVENTLOG_FILE_CHANGED);
    }
    Ok(Loaded::at(&path)?.unwrap_or_else(Loaded::empty))
}

/// The log an event is added to: `None` for a new one, and for one that is
/// damaged or has no record number left, which is started again. Any other
/// error leaves the log as it is.
fn to_append(log: &LogName, path: &[u16]) -> R<Option<Loaded>> {
    let why: &[u8] = match Loaded::at(path) {
        Ok(Some(l)) if l.header.next == u32::MAX => b"event log: a log without a record number left is started again",
        Ok(Some(l)) if !l.log()?.is_sound() => b"event log: a log with a damaged record is started again",
        Err(ERROR_EVENTLOG_FILE_CORRUPT) => b"event log: a damaged log is started again",
        r => return r,
    };
    guest_common::log::log(&[why]);
    count_cleared(log)?;
    Ok(None)
}

/// Add an event to a log.
fn append(log: &LogName, r: &Record) -> R<()> {
    let path = path_of(log)?;
    let _lock = File::lock(&path)?;
    let (old, there) = match to_append(log, &path)? {
        Some(l) => (l, true),
        None => (Loaded::empty(), false),
    };
    let mut b = store::new_bytes();
    b.try_reserve_exact(r.len(false) + format::END).map_err(|_| NO_MEMORY)?;
    Record { number: old.header.next, ..*r }.put(false, &mut |part| b.extend_from_slice(part));
    let more = old.header.with(b.len()).filter(|_| there && !old.header.wraps());
    if let Some(h) = more {
        // The header last: until then the file is the log it was.
        b.extend_from_slice(&h.end_record());
        let f = File::open(&path, GENERIC_WRITE, SHARE_READ, OPEN_EXISTING)?;
        f.write(old.header.end, &b)?;
        return f.write(0, &h.bytes());
    }
    let log = old.log()?;
    let (n, gone) = log.drop_for(b.len()).ok_or(ERROR_LOG_FILE_FULL)?;
    let kept = &old.bytes[gone..];
    let mut h = Header::EMPTY;
    h.next = old.header.next;
    if n < log.count {
        h.oldest = old.header.oldest + n;
        h.end += kept.len() as u32;
    }
    rewrite(&path, &h.with(b.len()).ok_or(ERROR_LOG_FILE_FULL)?, &[kept, &b])
}

// ---------------------------------------------------------------------------
// Opening and closing.

/// `EVENTLOG_FULL_INFO`.
const FULL_INFO: u32 = 0;

fn register(server: Ptr, source: Ptr, ansi: bool) -> R<u64> {
    local(server, ansi)?;
    let source = text(source, ansi, 511)?.ok_or(ERROR_INVALID_PARAMETER)?;
    let log = log_of_source(&source);
    if same(&source, LogName::ascii(SECURITY).get()) {
        return Err(ERROR_ACCESS_DENIED);
    }
    let name = Long::new(&source).ok_or(ERROR_INVALID_PARAMETER)?;
    add(Open { kind: Kind::Source, log, name, cleared: 0, at: None })
}

/// `HANDLE RegisterEventSourceW(LPCWSTR lpUNCServerName, LPCWSTR
/// lpSourceName)` (Learn): a handle for `ReportEvent`. This computer only:
/// another server's name is `RPC_S_SERVER_UNAVAILABLE`; a NULL source is
/// `ERROR_INVALID_PARAMETER` (both inferred). A source no log has writes to
/// the Application log.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterEventSourceW(server: Ptr, source: Ptr) -> u64 {
    handle(register(server, source, false))
}

/// `HANDLE RegisterEventSourceA(LPCSTR lpUNCServerName, LPCSTR
/// lpSourceName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegisterEventSourceA(server: Ptr, source: Ptr) -> u64 {
    handle(register(server, source, true))
}

fn open_log(server: Ptr, name: Ptr, ansi: bool) -> R<u64> {
    local(server, ansi)?;
    let name = text(name, ansi, 511)?.ok_or(ERROR_INVALID_PARAMETER)?;
    let log = log_named(&name).unwrap_or(LogName::ascii(APPLICATION));
    add(Open { kind: Kind::Log, log, name: Name([0; 512], 0), cleared: cleared(&log), at: None })
}

/// `HANDLE OpenEventLogW(LPCWSTR lpUNCServerName, LPCWSTR lpSourceName)`
/// (Learn): a log that is not found is the Application log.
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventLogW(server: Ptr, name: Ptr) -> u64 {
    handle(open_log(server, name, false))
}

/// `HANDLE OpenEventLogA(LPCSTR lpUNCServerName, LPCSTR lpSourceName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventLogA(server: Ptr, name: Ptr) -> u64 {
    handle(open_log(server, name, true))
}

/// A file's full path with a NUL: the program may change its folder.
fn full_path(p: Ptr, ansi: bool) -> R<Long> {
    let mut s = text(p, ansi, 511)?.filter(|s| !s.is_empty()).ok_or(ERROR_INVALID_PARAMETER)?;
    s.try_reserve(1).map_err(|_| NO_MEMORY)?;
    s.push(0);
    let mut full = Name([0; 512], 0);
    full.1 = k::GetFullPathNameW(s.as_ptr() as u64, 512, full.0.as_mut_ptr() as u64, 0) as usize;
    if full.1 == 0 {
        return Err(k::GetLastError());
    }
    if full.1 < 512 { Ok(full) } else { Err(ERROR_INVALID_PARAMETER) }
}

fn open_backup(server: Ptr, file: Ptr, ansi: bool) -> R<u64> {
    local(server, ansi)?;
    let name = full_path(file, ansi)?;
    let o = Open { kind: Kind::Backup, log: LogName::ascii(""), name, cleared: 0, at: None };
    load(&o)?;
    add(o)
}

/// `HANDLE OpenBackupEventLogW(LPCWSTR lpUNCServerName, LPCWSTR
/// lpFileName)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn OpenBackupEventLogW(server: Ptr, file: Ptr) -> u64 {
    handle(open_backup(server, file, false))
}

/// `HANDLE OpenBackupEventLogA(LPCSTR lpUNCServerName, LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenBackupEventLogA(server: Ptr, file: Ptr) -> u64 {
    handle(open_backup(server, file, true))
}

/// `BOOL CloseEventLog(HANDLE hEventLog)` (Learn): the handle closed and its
/// notification ended; one that is not open is `ERROR_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseEventLog(h: SPtr) -> u32 {
    done(OPEN.remove(wide_s(h)).map(drop).ok_or(ERROR_INVALID_HANDLE).inspect(|()| {
        WATCHES.with(|w| w.iter_mut().filter(|w| w.is_some_and(|w| w.owner == wide_s(h))).for_each(|w| *w = None));
    }))
}

/// `BOOL DeregisterEventSource(HANDLE hEventLog)` (Learn): the same.
#[unsafe(no_mangle)]
pub extern "system" fn DeregisterEventSource(h: SPtr) -> u32 {
    CloseEventLog(h)
}

// ---------------------------------------------------------------------------
// Writing.

/// The word for an event type (`EVENTLOG_*_TYPE`, Learn), or `None`.
fn type_name(ty: u16) -> Option<&'static [u8]> {
    Some(match ty {
        0x0000 => b"success",
        0x0001 => b"error",
        0x0002 => b"warning",
        0x0004 => b"information",
        0x0008 => b"audit-success",
        0x0010 => b"audit-failure",
        _ => return None,
    })
}

/// A line of minwine's own log, cut when it is full.
struct Line([u8; 200], usize);

impl Line {
    fn add(&mut self, units: impl Iterator<Item = u16>) {
        for c in char::decode_utf16(units) {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            // Line breaks would split the line.
            let mut b = [0u8; 4];
            let s = if c.is_control() { ' ' } else { c }.encode_utf8(&mut b).as_bytes();
            let Some(to) = self.0.get_mut(self.1..self.1 + s.len()) else { break };
            to.copy_from_slice(s);
            self.1 += s.len();
        }
    }
}

/// The identifier's code (its low word), in decimal.
fn decimal(mut v: u32, digits: &mut [u8; 5]) -> &[u8] {
    let mut d = digits.len();
    loop {
        d -= 1;
        digits[d] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 || d == 0 {
            return &digits[d..];
        }
    }
}

fn log_line(source: &[u16], kind: &[u8], r: &Record) {
    let mut name = Line([0; 200], 0);
    name.add(source.iter().copied().take(48));
    let mut text = Line([0; 200], 0);
    // The strings' NULs are what separates them.
    text.add(Text(r.strings).units());
    let mut digits = [0; 5];
    let id = decimal(r.id & 0xFFFF, &mut digits);
    guest_common::log::log(&[b"event log: ", &name.0[..name.1], b": ", kind, b" ", id, b": ", &text.0[..text.1]]);
}

struct Event {
    ty: u32,
    category: u32,
    id: u32,
    sid: Ptr,
    count: u32,
    size: u32,
    strings: Ptr,
    data: Ptr,
}

fn report(h: SPtr, e: &Event, ansi: bool) -> R<()> {
    /// Learn: a string's characters and the data's bytes.
    const MAX_STRING: usize = 31839;
    const MAX_DATA: u32 = 0xF000;
    /// The strings of one event together (inferred: Learn has no number).
    const MAX_STRINGS: usize = 1 << 17;
    let o = opened(h)?;
    // WORD arguments arrive with undefined upper bits.
    let (ty, category, count) = (e.ty as u16, e.category as u16, e.count as u16);
    let kind = type_name(ty).ok_or(ERROR_INVALID_PARAMETER)?;
    if o.kind == Kind::Backup || same(o.log.get(), LogName::ascii(SECURITY).get()) {
        return Err(ERROR_ACCESS_DENIED);
    }
    if (count != 0 && e.strings == 0) || (e.size != 0 && e.data == 0) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if e.size > MAX_DATA {
        return Err(RPC_S_INVALID_BOUND);
    }
    let sid = match e.sid {
        0 => None,
        p => Some(security::read_sid(wide(p)).ok_or(ERROR_INVALID_SID)?),
    };
    let mut strings = store::new_bytes();
    for i in 0..usize::from(count) {
        let p = GuestPtr::<Ptr>::new(wide(e.strings)).add(i).read();
        let s = store::text(wide(p), ansi, MAX_STRING, RPC_S_INVALID_BOUND)?;
        let s = s.as_deref().unwrap_or(&[]);
        if strings.len() + 2 * s.len() + 2 > MAX_STRINGS {
            return Err(RPC_S_INVALID_BOUND);
        }
        strings.try_reserve(2 * s.len() + 2).map_err(|_| NO_MEMORY)?;
        strings.extend(s.iter().chain(&[0]).flat_map(|u| u.to_le_bytes()));
    }
    let data = store::bytes(wide(e.data), e.size as usize)?;
    let stored = |s: &[u16]| -> R<Bytes> {
        let mut v = store::new_bytes();
        v.try_reserve_exact(2 * s.len()).map_err(|_| NO_MEMORY)?;
        v.extend(s.iter().flat_map(|u| u.to_le_bytes()));
        Ok(v)
    };
    let mut computer = [0u16; 64];
    let mut n = computer.len() as u32;
    if k::GetComputerNameW(computer.as_mut_ptr() as u64, addr_of(&mut n)) == 0 {
        return Err(k::GetLastError());
    }
    // An event written with a log's own handle has the log for its source
    // (inferred).
    let source = stored(if o.kind == Kind::Source { o.name.get() } else { o.log.get() })?;
    let computer = stored(computer.get(..n as usize).unwrap_or(&[]))?;
    let mut now = 0u64;
    k::GetSystemTimeAsFileTime(addr_of(&mut now));
    let r = Record {
        number: 0,
        times: [format::unix_seconds(now); 2],
        id: e.id,
        ty,
        category,
        source: Text(&source),
        computer: Text(&computer),
        sid: sid.as_ref().map_or(&[], |s| &s.0[..s.1]),
        count,
        strings: &strings,
        data: &data,
    };
    log_line(o.name.get(), kind, &r);
    append(&o.log, &r)?;
    tell(&o.log);
    Ok(())
}

/// `BOOL ReportEventW(HANDLE hEventLog, WORD wType, WORD wCategory, DWORD
/// dwEventID, PSID lpUserSid, WORD wNumStrings, DWORD dwDataSize, LPCWSTR
/// *lpStrings, LPVOID lpRawData)` (Learn): an event at the end of the
/// source's log, and a line of minwine's own. An unknown type, and strings
/// or data promised with a NULL pointer, are `ERROR_INVALID_PARAMETER`; a
/// NULL string is an empty one (inferred).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReportEventW(
    h: SPtr,
    ty: u32,
    category: u32,
    id: u32,
    sid: Ptr,
    count: u32,
    size: u32,
    strings: Ptr,
    data: Ptr,
) -> u32 {
    done(report(h, &Event { ty, category, id, sid, count, size, strings, data }, false))
}

/// `BOOL ReportEventA(HANDLE hEventLog, WORD wType, WORD wCategory, DWORD
/// dwEventID, PSID lpUserSid, WORD wNumStrings, DWORD dwDataSize, LPCSTR
/// *lpStrings, LPVOID lpRawData)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ReportEventA(
    h: SPtr,
    ty: u32,
    category: u32,
    id: u32,
    sid: Ptr,
    count: u32,
    size: u32,
    strings: Ptr,
    data: Ptr,
) -> u32 {
    done(report(h, &Event { ty, category, id, sid, count, size, strings, data }, true))
}

// ---------------------------------------------------------------------------
// Notification.

#[derive(Clone, Copy)]
struct Watch {
    owner: u64,
    event: u64,
    log: LogName,
}

/// The events to signal (`limit eventlog-notify`).
static WATCHES: SpinLock<[Option<Watch>; 32]> = SpinLock::new([None; 32]);

/// Signal those who wait for a change of `log`. Learn says that it is a
/// pulse: only a thread that waits already sees it.
fn tell(log: &LogName) {
    for i in 0.. {
        // The handle is copied out: no call is made under the lock.
        let Some(w) = WATCHES.with(|w| w.get(i).copied()) else { break };
        if let Some(w) = w.filter(|w| same(w.log.get(), log.get())) {
            k::PulseEvent(w.event);
        }
    }
}

/// `BOOL NotifyChangeEventLog(HANDLE hEventLog, HANDLE hEvent)` (Learn),
/// until the log's handle is closed.
#[unsafe(no_mangle)]
pub extern "system" fn NotifyChangeEventLog(h: SPtr, event: SPtr) -> u32 {
    done((|| {
        let o = opened(h)?;
        if event == 0 || o.kind == Kind::Backup {
            return Err(ERROR_INVALID_HANDLE);
        }
        let watch = Watch { owner: wide_s(h), event: wide_s(event), log: o.log };
        let free = WATCHES.with(|w| w.iter_mut().find(|w| w.is_none()).map(|w| *w = Some(watch)));
        free.ok_or(ERROR_NO_SYSTEM_RESOURCES)
    })())
}

// ---------------------------------------------------------------------------
// Reading.

#[allow(clippy::too_many_arguments)]
fn read(h: SPtr, flags: u32, number: u32, buf: Ptr, size: u32, got: Ptr, needed: Ptr, ansi: bool) -> R<()> {
    /// Learn: the largest buffer.
    const MAX: u32 = 0x7_FFFF;
    let mut o = readable(h)?;
    let how = Read::new(flags).ok_or(ERROR_INVALID_PARAMETER)?;
    if [buf, got, needed].contains(&0) || size > MAX {
        return Err(ERROR_INVALID_PARAMETER);
    }
    ptr::write_u32(wide(got), 0);
    ptr::write_u32(wide(needed), 0);
    let loaded = load(&o)?;
    let log = loaded.log()?;
    let mut records = Vec::new_in(ProcessHeap::new());
    records.try_reserve_exact(log.count as usize).map_err(|_| NO_MEMORY)?;
    records.extend(log.iter());
    let place = |n: u32| n.checked_sub(log.oldest).and_then(|i| records.get(i as usize)).copied();
    let mut n = if how.seek { number } else { how.first(log.oldest, log.count, o.at) };
    let mut out = store::new_bytes();
    out.try_reserve_exact(size as usize).map_err(|_| NO_MEMORY)?;
    while let Some(b) = place(n).filter(|_| n != 0) {
        let r = Record::parse(b).ok_or(ERROR_EVENTLOG_FILE_CORRUPT)?;
        let len = r.len(ansi);
        if out.len() + len > size as usize {
            if out.is_empty() {
                ptr::write_u32(wide(needed), len as u32);
                return Err(ERROR_INSUFFICIENT_BUFFER);
            }
            break;
        }
        r.put(ansi, &mut |b| out.extend_from_slice(b));
        o.at = Some(how.after(n));
        n = if how.backwards { n - 1 } else { n + 1 };
    }
    if out.is_empty() {
        return Err(if how.seek { ERROR_INVALID_PARAMETER } else { ERROR_HANDLE_EOF });
    }
    ptr::write_bytes(GuestPtr::new(wide(buf)), &out);
    ptr::write_u32(wide(got), out.len() as u32);
    OPEN.with(wide_s(h), |open| open.at = o.at).ok_or(ERROR_INVALID_HANDLE)
}

/// `BOOL ReadEventLogW(HANDLE hEventLog, DWORD dwReadFlags, DWORD
/// dwRecordOffset, LPVOID lpBuffer, DWORD nNumberOfBytesToRead, DWORD
/// *pnBytesRead, DWORD *pnMinNumberOfBytesNeeded)` (Learn): as many whole
/// `EVENTLOGRECORD`s as fit. The end is `ERROR_HANDLE_EOF`, a record to seek
/// that is not there `ERROR_INVALID_PARAMETER` (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ReadEventLogW(
    h: SPtr,
    flags: u32,
    number: u32,
    buf: Ptr,
    size: u32,
    got: Ptr,
    needed: Ptr,
) -> u32 {
    done(read(h, flags, number, buf, size, got, needed, false))
}

/// `BOOL ReadEventLogA(HANDLE hEventLog, DWORD dwReadFlags, DWORD
/// dwRecordOffset, LPVOID lpBuffer, DWORD nNumberOfBytesToRead, DWORD
/// *pnBytesRead, DWORD *pnMinNumberOfBytesNeeded)`: the records' strings in
/// code page 1252.
#[unsafe(no_mangle)]
pub extern "system" fn ReadEventLogA(
    h: SPtr,
    flags: u32,
    number: u32,
    buf: Ptr,
    size: u32,
    got: Ptr,
    needed: Ptr,
) -> u32 {
    done(read(h, flags, number, buf, size, got, needed, true))
}

fn number(h: SPtr, out: Ptr, f: impl FnOnce(&Header) -> u32) -> u32 {
    done((|| {
        let o = readable(h)?;
        if out == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        ptr::write_u32(wide(out), f(&load(&o)?.header));
        Ok(())
    })())
}

/// `BOOL GetNumberOfEventLogRecords(HANDLE hEventLog, PDWORD
/// NumberOfRecords)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberOfEventLogRecords(h: SPtr, out: Ptr) -> u32 {
    number(h, out, Header::count)
}

/// `BOOL GetOldestEventLogRecord(HANDLE hEventLog, PDWORD OldestRecord)`
/// (Learn): 0 for an empty log, as its file says.
#[unsafe(no_mangle)]
pub extern "system" fn GetOldestEventLogRecord(h: SPtr, out: Ptr) -> u32 {
    number(h, out, |h| h.oldest)
}

/// `BOOL GetEventLogInformation(HANDLE hEventLog, DWORD dwInfoLevel, LPVOID
/// lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn): a log is
/// never full, as it drops its oldest events.
#[unsafe(no_mangle)]
pub extern "system" fn GetEventLogInformation(h: SPtr, level: u32, buf: Ptr, size: u32, needed: Ptr) -> u32 {
    /// `EVENTLOG_FULL_INFORMATION`.
    const SIZE: u32 = 4;
    done((|| {
        opened(h)?;
        if level != FULL_INFO {
            return Err(ERROR_INVALID_LEVEL);
        }
        if needed == 0 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        ptr::write_u32(wide(needed), SIZE);
        if buf == 0 || size < SIZE {
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        ptr::write_u32(wide(buf), 0);
        Ok(())
    })())
}

// ---------------------------------------------------------------------------
// Backing up and clearing.

/// Write a log to a new file; one that is there is `ERROR_ALREADY_EXISTS`
/// (inferred: which error).
fn back_up(l: &Loaded, file: Ptr, ansi: bool) -> R<()> {
    let path = full_path(file, ansi)?;
    let f = File::open(&path.0, GENERIC_WRITE, 0, CREATE_NEW).map_err(|e| {
        /// `ERROR_FILE_EXISTS`.
        const EXISTS: u32 = 80;
        if e == EXISTS { ERROR_ALREADY_EXISTS } else { e }
    })?;
    let start = Header::EMPTY.start;
    let h = Header {
        start,
        end: start + l.bytes.len() as u32,
        next: l.header.next,
        oldest: l.header.oldest,
        ..Header::EMPTY
    };
    f.fill(&h, &[&l.bytes])
}

/// `BOOL BackupEventLogW(HANDLE hEventLog, LPCWSTR lpBackupFileName)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn BackupEventLogW(h: SPtr, file: Ptr) -> u32 {
    done(readable(h).and_then(|o| load(&o)).and_then(|l| back_up(&l, file, false)))
}

/// `BOOL BackupEventLogA(HANDLE hEventLog, LPCSTR lpBackupFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn BackupEventLogA(h: SPtr, file: Ptr) -> u32 {
    done(readable(h).and_then(|o| load(&o)).and_then(|l| back_up(&l, file, true)))
}

fn clear(h: SPtr, file: Ptr, ansi: bool) -> R<()> {
    let o = readable(h)?;
    if o.kind == Kind::Backup {
        return Err(ERROR_INVALID_HANDLE);
    }
    // The lock is held from the copy to the end: no event is lost.
    let path = path_of(&o.log)?;
    let _lock = File::lock(&path)?;
    if cleared(&o.log) != o.cleared {
        return Err(ERROR_EVENTLOG_FILE_CHANGED);
    }
    if file != 0 {
        back_up(&Loaded::at(&path)?.unwrap_or_else(Loaded::empty), file, ansi)?;
    }
    rewrite(&path, &Header::EMPTY, &[])?;
    count_cleared(&o.log)
}

/// `BOOL ClearEventLogW(HANDLE hEventLog, LPCWSTR lpBackupFileName)`
/// (Learn): no handle from before can read the log then.
#[unsafe(no_mangle)]
pub extern "system" fn ClearEventLogW(h: SPtr, file: Ptr) -> u32 {
    done(clear(h, file, false))
}

/// `BOOL ClearEventLogA(HANDLE hEventLog, LPCSTR lpBackupFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn ClearEventLogA(h: SPtr, file: Ptr) -> u32 {
    done(clear(h, file, true))
}
