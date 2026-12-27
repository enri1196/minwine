//! The event log functions (M11, D880, D1308, D1421): `ReportEvent` writes,
//! `ReadEventLog` and its companions read. minwine has no event log service:
//! the functions keep the logs themselves, as `.evt` files
//! (`rtl::eventlog`) in the prefix's `Windows\minwine\EventLog`. A log is
//! locked by opening a file beside it alone, so that the log itself can be
//! replaced at once. Every event is a line of minwine's own log too (D66).
//!
//! `limit eventlog-size`: a log holds 1 MB, Learn's default, and drops its
//! oldest events when it is full. `limit eventlog-notify`:
//! `NotifyChangeEventLog` is told of this process's events only.
//!
//! Here are the handles and what reads a log; `logs` knows which logs there
//! are, `file` their files, and `write` adds events.

use alloc::boxed::Box;
use alloc::vec::Vec;

use guest_common::handles::HandleTable;
use guest_common::sync::SpinLock;
use rtl::eventlog::{Header, Read, Record};

use crate::error::{RPC_S_SERVER_UNAVAILABLE, Win32, done, fail};
use crate::handle::{EventLogHandle, Handle, Id, Owned};
use crate::imports::{self as k, ProcessHeap};
use crate::ptr::{self, GuestPtr};
use crate::store::{self, Text};

mod file;
mod logs;
mod write;

use file::{File, Loaded, load};
use logs::{LogName, Name, cleared};

const HANDLE_EOF: Win32 = Win32(38);
const INVALID_LEVEL: Win32 = Win32(124);
const ALREADY_EXISTS: Win32 = Win32(183);
const NO_SYSTEM_RESOURCES: Win32 = Win32(1450);
const FILE_CORRUPT: Win32 = Win32(1500);
const LOG_FILE_FULL: Win32 = Win32(1502);
const FILE_CHANGED: Win32 = Win32(1503);
const RPC_S_INVALID_BOUND: Win32 = Win32(1734);

/// A source's name, or a backup file's path.
type Long = Name<512>;
/// The longest name or path taken, in units.
const MAX_LONG: usize = 511;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `RegisterEventSource`'s.
    Source,
    /// `OpenEventLog`'s.
    Log,
    /// `OpenBackupEventLog`'s.
    Backup,
}

/// What a handle names. It is copied as a value: nothing is allocated while the
/// table is locked.
#[derive(Clone, Copy)]
struct Open {
    id: Id,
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
static OPEN: HandleTable<Box<Open, ProcessHeap>, 64, EventLogHandle> = HandleTable::new();

impl EventLogHandle {
    fn open(o: Open) -> Result<EventLogHandle, Win32> {
        let b = guest_common::try_box!(o, ProcessHeap::new()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        OPEN.insert(b).map_err(|_| NO_SYSTEM_RESOURCES)
    }

    fn opened(self) -> Result<Open, Win32> {
        OPEN.lock().get(self).map(|o| **o).ok_or(Win32::INVALID_HANDLE)
    }

    /// The log a handle can read: not an event source's.
    fn readable(self) -> Result<Open, Win32> {
        self.opened().and_then(|o| if o.kind == Kind::Source { Err(Win32::INVALID_HANDLE) } else { Ok(o) })
    }
}

/// The handle, or NULL with the last error set.
fn handle(r: Result<EventLogHandle, Win32>) -> EventLogHandle {
    r.unwrap_or_else(|e| {
        fail(e);
        EventLogHandle::NULL
    })
}

/// `RPC_S_SERVER_UNAVAILABLE` for another computer (native run
/// 52146788941, D1421).
fn local(server: Text) -> Result<(), Win32> {
    if store::this_computer(server)? { Ok(()) } else { Err(RPC_S_SERVER_UNAVAILABLE) }
}

// ---------------------------------------------------------------------------
// Opening and closing.

fn register(server: Text, source: Text) -> Result<EventLogHandle, Win32> {
    local(server)?;
    let source = source.copy(MAX_LONG, Win32::INVALID_PARAMETER)?.filter(|s| !s.is_empty());
    let source = source.ok_or(Win32::INVALID_PARAMETER)?;
    let log = logs::log_of_source(&source)?;
    let name = Long::new(&source).ok_or(Win32::INVALID_PARAMETER)?;
    if LogName::new(&source).is_some_and(|n| n.is_security()) {
        return Err(Win32::ACCESS_DENIED);
    }
    EventLogHandle::open(Open { id: Id::next(), kind: Kind::Source, log, name, cleared: 0, at: None })
}

/// `HANDLE RegisterEventSourceW(LPCWSTR lpUNCServerName, LPCWSTR
/// lpSourceName)` (Learn): a handle for `ReportEvent`. This computer only. A
/// NULL or empty source is `ERROR_INVALID_PARAMETER` (native run 52144912557,
/// D1421). A source no log has writes to the Application log.
#[unsafe(no_mangle)]
pub extern "system" fn RegisterEventSourceW(server: GuestPtr<u16>, source: GuestPtr<u16>) -> EventLogHandle {
    handle(register(server.into(), source.into()))
}

/// `HANDLE RegisterEventSourceA(LPCSTR lpUNCServerName, LPCSTR
/// lpSourceName)`
#[unsafe(no_mangle)]
pub extern "system" fn RegisterEventSourceA(server: GuestPtr<u8>, source: GuestPtr<u8>) -> EventLogHandle {
    handle(register(server.into(), source.into()))
}

fn open_log(server: Text, name: Text) -> Result<EventLogHandle, Win32> {
    local(server)?;
    let name = name.copy(MAX_LONG, Win32::INVALID_PARAMETER)?.ok_or(Win32::INVALID_PARAMETER)?;
    let log = logs::log_named(&name)?.unwrap_or_else(LogName::application);
    EventLogHandle::open(Open {
        id: Id::next(),
        kind: Kind::Log,
        log,
        name: Name::EMPTY,
        cleared: cleared(&log)?,
        at: None,
    })
}

/// `HANDLE OpenEventLogW(LPCWSTR lpUNCServerName, LPCWSTR lpSourceName)`
/// (Learn): a log that is not found is the Application log.
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventLogW(server: GuestPtr<u16>, name: GuestPtr<u16>) -> EventLogHandle {
    handle(open_log(server.into(), name.into()))
}

/// `HANDLE OpenEventLogA(LPCSTR lpUNCServerName, LPCSTR lpSourceName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventLogA(server: GuestPtr<u8>, name: GuestPtr<u8>) -> EventLogHandle {
    handle(open_log(server.into(), name.into()))
}

/// A file's full path with a NUL: the program may change its folder.
fn full_path(path: Text) -> Result<Long, Win32> {
    const SIZE: usize = MAX_LONG + 1;
    let path = path.copy(MAX_LONG, Win32::INVALID_PARAMETER)?.filter(|s| !s.is_empty());
    let mut path = path.ok_or(Win32::INVALID_PARAMETER)?;
    path.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    path.push(0);
    let mut full = Long::EMPTY;
    let to = ptr::start_of_mut(&mut full.units);
    full.len = k::GetFullPathNameW(ptr::start_of(&path), SIZE as u32, to, GuestPtr::null()) as usize;
    match full.len {
        0 => Err(k::GetLastError()),
        1..SIZE => Ok(full),
        _ => Err(Win32::INVALID_PARAMETER),
    }
}

fn open_backup(server: Text, file: Text) -> Result<EventLogHandle, Win32> {
    local(server)?;
    let o =
        Open { id: Id::next(), kind: Kind::Backup, log: LogName::EMPTY, name: full_path(file)?, cleared: 0, at: None };
    load(&o)?;
    EventLogHandle::open(o)
}

/// `HANDLE OpenBackupEventLogW(LPCWSTR lpUNCServerName, LPCWSTR
/// lpFileName)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn OpenBackupEventLogW(server: GuestPtr<u16>, file: GuestPtr<u16>) -> EventLogHandle {
    handle(open_backup(server.into(), file.into()))
}

/// `HANDLE OpenBackupEventLogA(LPCSTR lpUNCServerName, LPCSTR lpFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenBackupEventLogA(server: GuestPtr<u8>, file: GuestPtr<u8>) -> EventLogHandle {
    handle(open_backup(server.into(), file.into()))
}

fn close(h: EventLogHandle) -> Result<(), Win32> {
    let gone = OPEN.remove(h).ok_or(Win32::INVALID_HANDLE)?;
    // Until `gone` is freed no other handle has this one's number.
    while let Some(w) = WATCHES.with(|w| w.iter_mut().find_map(|w| w.take_if(|w| w.owner == h))) {
        drop(w);
    }
    drop(gone);
    Ok(())
}

/// `BOOL CloseEventLog(HANDLE hEventLog)` (Learn): the handle closed and its
/// notification ended; one that is not open is `ERROR_INVALID_HANDLE`.
#[unsafe(no_mangle)]
pub extern "system" fn CloseEventLog(h: EventLogHandle) -> u32 {
    done(close(h))
}

/// `BOOL DeregisterEventSource(HANDLE hEventLog)` (Learn): the same.
#[unsafe(no_mangle)]
pub extern "system" fn DeregisterEventSource(h: EventLogHandle) -> u32 {
    done(close(h))
}

// ---------------------------------------------------------------------------
// Notification.

struct Watch {
    owner: EventLogHandle,
    /// The event by a handle of our own: the program may close its (native run
    /// 52144912557, D1421), and the number may be another object's then.
    event: Owned,
    log: LogName,
}

/// The events to signal (`limit eventlog-notify`). Locked after `OPEN`.
static WATCHES: SpinLock<[Option<Watch>; 32]> = SpinLock::new([const { None }; 32]);

/// Signal those who wait for a change of `log`. Learn says that it is a
/// pulse: only a thread that waits already sees it.
fn tell(log: &LogName) {
    // Pulsing allocates nothing and runs nothing of the program's.
    WATCHES.with(|w| {
        w.iter().flatten().filter(|w| w.log.is(log)).for_each(|w| {
            k::PulseEvent(w.event.handle());
        });
    });
}

fn watch(h: EventLogHandle, event: Handle) -> Result<(), Win32> {
    /// `NtCurrentProcess()`, `DUPLICATE_SAME_ACCESS`.
    const THIS_PROCESS: Handle = Handle::from_wide(u64::MAX);
    const SAME_ACCESS: u32 = 2;
    if event.is_null() {
        return Err(Win32::INVALID_HANDLE);
    }
    let mut own = Handle::NULL;
    if k::DuplicateHandle(THIS_PROCESS, event, THIS_PROCESS, GuestPtr::of(&mut own), 0, 0, SAME_ACCESS) == 0 {
        return Err(k::GetLastError());
    }
    let event = Owned::new(own)?;
    // The handle is open as long as the table is locked: a close comes after
    // this and finds the watch.
    let mut open = OPEN.lock();
    let log = open.get(h).filter(|o| o.kind != Kind::Backup).ok_or(Win32::INVALID_HANDLE)?.log;
    let mut watch = Some(Watch { owner: h, event, log });
    WATCHES.with(|w| {
        if let Some(free) = w.iter_mut().find(|w| w.is_none()) {
            *free = watch.take();
        }
    });
    drop(open);
    if watch.is_none() { Ok(()) } else { Err(NO_SYSTEM_RESOURCES) }
}

/// `BOOL NotifyChangeEventLog(HANDLE hEventLog, HANDLE hEvent)` (Learn),
/// until the log's handle is closed.
#[unsafe(no_mangle)]
pub extern "system" fn NotifyChangeEventLog(h: EventLogHandle, event: Handle) -> u32 {
    done(watch(h, event))
}

// ---------------------------------------------------------------------------
// Reading.

/// Where `ReadEventLog`'s answer goes.
struct Out {
    buf: GuestPtr<u8>,
    size: u32,
    got: GuestPtr<u32>,
    needed: GuestPtr<u32>,
    ansi: bool,
}

/// What a read found.
enum Found {
    /// The records, and where a sequential read goes on.
    Records(store::Bytes, Option<u32>),
    /// The first record needs a buffer of this size.
    TooSmall(u32),
    Nothing,
}

/// The records of the log that `o` reads.
fn find(o: &Open, how: &Read, number: u32, size: usize, ansi: bool) -> Result<Found, Win32> {
    let loaded = load(o)?;
    let log = loaded.log()?;
    let no_memory = |_| Win32::NOT_ENOUGH_MEMORY;
    let mut records = Vec::new_in(ProcessHeap::new());
    records.try_reserve_exact(log.count as usize).map_err(no_memory)?;
    records.extend(log.iter());
    let place = |n: u32| n.checked_sub(log.oldest).and_then(|i| records.get(i as usize)).copied();
    let mut n = if how.seek { number } else { how.first(log.oldest, log.count, o.at) };
    let mut at = o.at;
    let mut out = store::new_bytes();
    out.try_reserve_exact(size).map_err(no_memory)?;
    while let Some(b) = place(n).filter(|_| n != 0) {
        let r = Record::parse(b).ok_or(FILE_CORRUPT)?;
        let len = r.len(ansi);
        if out.len() + len > size {
            if out.is_empty() {
                return Ok(Found::TooSmall(len as u32));
            }
            break;
        }
        r.put(ansi, &mut |b| out.extend_from_slice(b));
        at = Some(how.after(n));
        n = if how.backwards { n - 1 } else { n + 1 };
    }
    Ok(if out.is_empty() { Found::Nothing } else { Found::Records(out, at) })
}

fn read(h: EventLogHandle, flags: u32, number: u32, to: &Out) -> Result<(), Win32> {
    /// Learn: the largest buffer.
    const MAX: u32 = 0x7_FFFF;
    /// `EVENTLOG_FORWARDS_READ | EVENTLOG_BACKWARDS_READ`: one must be there
    /// (native run 52144912557, D1421).
    const WAYS: u32 = 4 | 8;
    let mut o = h.readable()?;
    let how = Read::new(flags).filter(|_| flags & WAYS != 0).ok_or(Win32::INVALID_PARAMETER)?;
    if to.buf.is_null() || to.got.is_null() || to.needed.is_null() || to.size > MAX {
        return Err(Win32::INVALID_PARAMETER);
    }
    to.got.write(0);
    to.needed.write(0);
    loop {
        let (records, at) = match find(&o, &how, number, to.size as usize, to.ansi)? {
            Found::Records(records, at) => (records, at),
            Found::TooSmall(size) => {
                to.needed.write(size);
                return Err(Win32::INSUFFICIENT_BUFFER);
            }
            Found::Nothing => return Err(if how.seek { Win32::INVALID_PARAMETER } else { HANDLE_EOF }),
        };
        // The records are this call's when no other has read them meanwhile.
        let mut open = OPEN.lock();
        let now = open.get(h).filter(|now| now.id == o.id).ok_or(Win32::INVALID_HANDLE)?;
        if how.seek || now.at == o.at {
            now.at = at;
            drop(open);
            ptr::write_bytes(to.buf, &records);
            to.got.write(records.len() as u32);
            return Ok(());
        }
        o = **now;
    }
}

/// `BOOL ReadEventLogW(HANDLE hEventLog, DWORD dwReadFlags, DWORD
/// dwRecordOffset, LPVOID lpBuffer, DWORD nNumberOfBytesToRead, DWORD
/// *pnBytesRead, DWORD *pnMinNumberOfBytesNeeded)` (Learn): as many whole
/// `EVENTLOGRECORD`s as fit. The end is `ERROR_HANDLE_EOF`, a record to seek
/// that is not there `ERROR_INVALID_PARAMETER` (native run 52144912557, D1421).
#[unsafe(no_mangle)]
pub extern "system" fn ReadEventLogW(
    h: EventLogHandle,
    flags: u32,
    number: u32,
    buf: GuestPtr<u8>,
    size: u32,
    got: GuestPtr<u32>,
    needed: GuestPtr<u32>,
) -> u32 {
    done(read(h, flags, number, &Out { buf, size, got, needed, ansi: false }))
}

/// `BOOL ReadEventLogA(HANDLE hEventLog, DWORD dwReadFlags, DWORD
/// dwRecordOffset, LPVOID lpBuffer, DWORD nNumberOfBytesToRead, DWORD
/// *pnBytesRead, DWORD *pnMinNumberOfBytesNeeded)`: the records' strings in
/// code page 1252.
#[unsafe(no_mangle)]
pub extern "system" fn ReadEventLogA(
    h: EventLogHandle,
    flags: u32,
    number: u32,
    buf: GuestPtr<u8>,
    size: u32,
    got: GuestPtr<u32>,
    needed: GuestPtr<u32>,
) -> u32 {
    done(read(h, flags, number, &Out { buf, size, got, needed, ansi: true }))
}

/// Write the number that `f` takes from the log's header.
fn number(h: EventLogHandle, out: GuestPtr<u32>, f: impl FnOnce(&Header) -> u32) -> Result<(), Win32> {
    let o = h.readable()?;
    if out.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    out.write(f(&load(&o)?.header));
    Ok(())
}

/// `BOOL GetNumberOfEventLogRecords(HANDLE hEventLog, PDWORD
/// NumberOfRecords)` (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GetNumberOfEventLogRecords(h: EventLogHandle, out: GuestPtr<u32>) -> u32 {
    done(number(h, out, Header::count))
}

/// `BOOL GetOldestEventLogRecord(HANDLE hEventLog, PDWORD OldestRecord)`
/// (Learn): 0 for an empty log, as its file says.
#[unsafe(no_mangle)]
pub extern "system" fn GetOldestEventLogRecord(h: EventLogHandle, out: GuestPtr<u32>) -> u32 {
    done(number(h, out, |h| h.oldest))
}

/// `buf` is an `EVENTLOG_FULL_INFORMATION`: whether the log is full.
fn information(
    h: EventLogHandle,
    level: u32,
    buf: GuestPtr<u32>,
    size: u32,
    needed: GuestPtr<u32>,
) -> Result<(), Win32> {
    /// `EVENTLOG_FULL_INFO`.
    const FULL_INFO: u32 = 0;
    const SIZE: u32 = 4;
    h.opened()?;
    if level != FULL_INFO {
        return Err(INVALID_LEVEL);
    }
    if needed.is_null() {
        return Err(Win32::INVALID_PARAMETER);
    }
    needed.write(SIZE);
    if buf.is_null() || size < SIZE {
        return Err(Win32::INSUFFICIENT_BUFFER);
    }
    buf.write(0);
    Ok(())
}

/// `BOOL GetEventLogInformation(HANDLE hEventLog, DWORD dwInfoLevel, LPVOID
/// lpBuffer, DWORD cbBufSize, LPDWORD pcbBytesNeeded)` (Learn): a log is
/// never full, as it drops its oldest events.
#[unsafe(no_mangle)]
pub extern "system" fn GetEventLogInformation(
    h: EventLogHandle,
    level: u32,
    buf: GuestPtr<u32>,
    size: u32,
    needed: GuestPtr<u32>,
) -> u32 {
    done(information(h, level, buf, size, needed))
}

// ---------------------------------------------------------------------------
// Backing up and clearing.

/// Write a log to the new file at `path`; one that is there is
/// `ERROR_ALREADY_EXISTS` (native run 52144912557, D1421).
fn back_up(l: &Loaded, path: &Long) -> Result<(), Win32> {
    /// `ERROR_FILE_EXISTS`.
    const EXISTS: Win32 = Win32(80);
    let f = File::open(&path.units, file::GENERIC_WRITE, 0, file::CREATE_NEW)
        .map_err(|e| if e == EXISTS { ALREADY_EXISTS } else { e })?;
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

fn backup(h: EventLogHandle, file: Text) -> Result<(), Win32> {
    let loaded = load(&h.readable()?)?;
    back_up(&loaded, &full_path(file)?)
}

/// `BOOL BackupEventLogW(HANDLE hEventLog, LPCWSTR lpBackupFileName)`
/// (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn BackupEventLogW(h: EventLogHandle, file: GuestPtr<u16>) -> u32 {
    done(backup(h, file.into()))
}

/// `BOOL BackupEventLogA(HANDLE hEventLog, LPCSTR lpBackupFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn BackupEventLogA(h: EventLogHandle, file: GuestPtr<u8>) -> u32 {
    done(backup(h, file.into()))
}

fn clear(h: EventLogHandle, backup: Text) -> Result<(), Win32> {
    let o = h.readable()?;
    if o.kind == Kind::Backup {
        return Err(Win32::INVALID_HANDLE);
    }
    // The program's string is read before the log is locked.
    let backup = if backup.is_null() { None } else { Some(full_path(backup)) };
    // The lock is held from the copy to the end: no event is lost.
    let path = file::path_of(&o.log)?;
    let _lock = File::lock(&path)?;
    if cleared(&o.log)? != o.cleared {
        return Err(FILE_CHANGED);
    }
    if let Some(to) = backup {
        back_up(&Loaded::at(&path)?.unwrap_or_else(Loaded::empty), &to?)?;
    }
    file::rewrite(&path, &Header::EMPTY, &[])?;
    logs::count_cleared(&o.log)
}

/// `BOOL ClearEventLogW(HANDLE hEventLog, LPCWSTR lpBackupFileName)`
/// (Learn): no handle from before can read the log then.
#[unsafe(no_mangle)]
pub extern "system" fn ClearEventLogW(h: EventLogHandle, file: GuestPtr<u16>) -> u32 {
    done(clear(h, file.into()))
}

/// `BOOL ClearEventLogA(HANDLE hEventLog, LPCSTR lpBackupFileName)`
#[unsafe(no_mangle)]
pub extern "system" fn ClearEventLogA(h: EventLogHandle, file: GuestPtr<u8>) -> u32 {
    done(clear(h, file.into()))
}
