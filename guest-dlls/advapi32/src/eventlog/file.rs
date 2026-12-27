//! The logs' files, in the format of `.evt` files (`rtl::eventlog`).

use rtl::eventlog::{self as format, Header, Log, Record};

use super::logs::{LogName, cleared, count_cleared};
use super::{FILE_CHANGED, FILE_CORRUPT, Kind, LOG_FILE_FULL, Open};
use crate::error::Win32;
use crate::exclusive::HeldHeap;
use crate::handle::{Handle, Owned};
use crate::imports as k;
use crate::ptr::{self, GuestPtr};
use crate::store::{self, Bytes, Units};

const SHARING_VIOLATION: Win32 = Win32(32);

pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const SHARE_READ: u32 = 1;
pub const CREATE_NEW: u32 = 1;
const CREATE_ALWAYS: u32 = 2;
pub const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
/// The longest backup file read.
const MAX_FILE: u64 = 1 << 26;

pub struct File(Owned);

/// The lock of a log: a file beside the log, open for this handle alone.
pub struct LogLock {
    _file: File,
    /// Given back after the file.
    _heap: HeldHeap,
}

impl File {
    /// `path` ends with a NUL.
    pub fn open(path: &[u16], access: u32, share: u32, how: u32) -> Result<File, Win32> {
        let name = ptr::start_of(path);
        Owned::new(k::CreateFileW(name, access, share, GuestPtr::null(), how, 0, Handle::NULL)).map(File)
    }

    /// The lock of the log at `path`, until it is dropped. Tried again while
    /// another has it, for a few seconds.
    pub fn lock(path: &[u16]) -> Result<LogLock, Win32> {
        let path = beside(path, "lock")?;
        for _ in 0..3000 {
            let heap = HeldHeap::hold();
            match File::open(&path, GENERIC_WRITE, 0, OPEN_ALWAYS) {
                Err(SHARING_VIOLATION) => drop(heap),
                r => return r.map(|file| LogLock { _file: file, _heap: heap }),
            }
            k::Sleep(1);
        }
        Err(SHARING_VIOLATION)
    }

    fn size(&self) -> Result<u64, Win32> {
        let mut n = 0u64;
        if k::GetFileSizeEx(self.0.handle(), GuestPtr::of(&mut n)) == 0 { Err(k::GetLastError()) } else { Ok(n) }
    }

    fn seek(&self, to: u32) -> Result<(), Win32> {
        if k::SetFilePointerEx(self.0.handle(), u64::from(to), GuestPtr::null(), 0) == 0 {
            Err(k::GetLastError())
        } else {
            Ok(())
        }
    }

    fn read(&self, at: u32, n: usize) -> Result<Bytes, Win32> {
        self.seek(at)?;
        let mut v = store::new_bytes();
        v.try_reserve_exact(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.resize(n, 0);
        let mut got = 0u32;
        if n != 0 && k::ReadFile(self.0.handle(), ptr::start_of_mut(&mut v), n as u32, GuestPtr::of(&mut got), 0) == 0 {
            return Err(k::GetLastError());
        }
        v.truncate(got as usize);
        Ok(v)
    }

    pub fn all(&self) -> Result<Bytes, Win32> {
        let n = self.size()?;
        if n > MAX_FILE { Err(FILE_CORRUPT) } else { self.read(0, n as usize) }
    }

    pub fn write(&self, at: u32, b: &[u8]) -> Result<(), Win32> {
        self.seek(at)?;
        let mut done = 0u32;
        if k::WriteFile(self.0.handle(), ptr::start_of(b), b.len() as u32, GuestPtr::of(&mut done), 0) == 0 {
            return Err(k::GetLastError());
        }
        if done as usize == b.len() { Ok(()) } else { Err(LOG_FILE_FULL) }
    }

    /// Make the new file a log of `records`.
    pub fn fill(&self, h: &Header, records: &[&[u8]]) -> Result<(), Win32> {
        let mut v = store::new_bytes();
        let n: usize = records.iter().map(|r| r.len()).sum();
        v.try_reserve_exact(format::HEADER + n + format::END).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.extend_from_slice(&h.bytes());
        records.iter().for_each(|r| v.extend_from_slice(r));
        v.extend_from_slice(&h.end_record());
        self.write(0, &v)?;
        if k::FlushFileBuffers(self.0.handle()) == 0 { Err(k::GetLastError()) } else { Ok(()) }
    }
}

/// The path of the file beside the log at `path` that has the extension
/// `ext`, with a NUL.
fn beside(path: &[u16], ext: &str) -> Result<Units, Win32> {
    let stem = &path[..path.len() - EXTENSION.len()];
    let mut p = store::new_units();
    p.try_reserve_exact(stem.len() + ext.len() + 1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    p.extend_from_slice(stem);
    p.extend(ext.bytes().chain([0]).map(u16::from));
    Ok(p)
}

/// Make the log at `path`, which the caller has locked, one of `records`: a
/// new file takes its place, so that a program that ends midway leaves the
/// old log or the new one.
pub fn rewrite(path: &[u16], h: &Header, records: &[&[u8]]) -> Result<(), Win32> {
    /// `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH`.
    const REPLACE: u32 = 1 | 8;
    let new = beside(path, "new")?;
    File::open(&new, GENERIC_WRITE, 0, CREATE_ALWAYS)?.fill(h, records)?;
    let moved = k::MoveFileExW(ptr::start_of(&new), ptr::start_of(path), REPLACE);
    if moved == 0 { Err(k::GetLastError()) } else { Ok(()) }
}

/// What the path of a log's file ends with.
const EXTENSION: &str = "evt\0";

/// The path of a log's file, with a NUL, its folders made. A name with other
/// than letters, digits, spaces, `-` and `_` becomes a hash.
pub fn path_of(log: &LogName) -> Result<Units, Win32> {
    let mut dir = [0u16; 260];
    let n = k::GetSystemWindowsDirectoryW(ptr::start_of_mut(&mut dir), dir.len() as u32) as usize;
    let dir = dir.get(..n).filter(|d| !d.is_empty()).ok_or(Win32::FILE_NOT_FOUND)?;
    let mut p = store::new_units();
    p.try_reserve_exact(n + 128).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    p.extend_from_slice(dir);
    for part in ["\\minwine", "\\EventLog"] {
        p.extend(part.bytes().map(u16::from));
        p.push(0);
        // One that is there already is no error; any other shows when the
        // file is opened.
        k::CreateDirectoryW(ptr::start_of(&p), GuestPtr::null());
        p.pop();
    }
    p.push(b'\\'.into());
    let plain = |&u: &u16| u8::try_from(u).is_ok_and(|b| b.is_ascii_alphanumeric() || b"-_ ".contains(&b));
    if log.get().iter().all(plain) {
        p.extend_from_slice(log.get());
    } else {
        p.extend_from_slice(&store::hashed(log.get()).ok_or(Win32::NOT_ENOUGH_MEMORY)?);
    }
    p.push(b'.'.into());
    p.extend(EXTENSION.bytes().map(u16::from));
    Ok(p)
}

/// The header and the records of a log file.
pub struct Loaded {
    pub header: Header,
    pub bytes: Bytes,
}

impl Loaded {
    pub fn new(file: &[u8]) -> Result<Loaded, Win32> {
        let corrupt = |_| FILE_CORRUPT;
        let header = Header::parse(file).map_err(corrupt)?;
        let [a, b] = format::parts(file, &header).map_err(corrupt)?;
        let mut bytes = store::new_bytes();
        bytes.try_reserve_exact(a.len() + b.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        bytes.extend_from_slice(a);
        bytes.extend_from_slice(b);
        Log::open(&bytes, &header).map_err(corrupt)?;
        Ok(Loaded { header, bytes })
    }

    /// The log at `path`, which the caller has locked; `None` for one that
    /// is not there yet, or has nothing in it.
    pub fn at(path: &[u16]) -> Result<Option<Loaded>, Win32> {
        let b = match File::open(path, GENERIC_READ, SHARE_READ, OPEN_EXISTING) {
            Ok(f) => f.all()?,
            Err(Win32::FILE_NOT_FOUND) => return Ok(None),
            Err(e) => return Err(e),
        };
        if b.is_empty() { Ok(None) } else { Loaded::new(&b).map(Some) }
    }

    pub fn empty() -> Loaded {
        Loaded { header: Header::EMPTY, bytes: store::new_bytes() }
    }

    pub fn log(&self) -> Result<Log<'_>, Win32> {
        Log::open(&self.bytes, &self.header).map_err(|_| FILE_CORRUPT)
    }
}

pub fn load(o: &Open) -> Result<Loaded, Win32> {
    if o.kind == Kind::Backup {
        let l = Loaded::new(&File::open(&o.name.units, GENERIC_READ, SHARE_READ, OPEN_EXISTING)?.all()?)?;
        return if l.header.is_dirty() { Err(FILE_CORRUPT) } else { Ok(l) };
    }
    let path = path_of(&o.log)?;
    let _lock = File::lock(&path)?;
    if cleared(&o.log)? != o.cleared {
        return Err(FILE_CHANGED);
    }
    Ok(Loaded::at(&path)?.unwrap_or_else(Loaded::empty))
}

/// The log an event is added to: `None` for a new one, and for one that is
/// damaged or has no record number left, which is started again. Any other
/// error leaves the log as it is.
fn to_append(log: &LogName, path: &[u16]) -> Result<Option<Loaded>, Win32> {
    let why: &[u8] = match Loaded::at(path) {
        Ok(Some(l)) if l.header.next == u32::MAX => b"event log: a log without a record number left is started again",
        Ok(Some(l)) if !l.log()?.is_sound() => b"event log: a log with a damaged record is started again",
        Err(FILE_CORRUPT) => b"event log: a damaged log is started again",
        r => return r,
    };
    guest_common::log::log(&[why]);
    count_cleared(log)?;
    Ok(None)
}

/// Add an event to a log.
pub fn append(log: &LogName, r: &Record) -> Result<(), Win32> {
    let path = path_of(log)?;
    let _lock = File::lock(&path)?;
    let (old, there) = match to_append(log, &path)? {
        Some(l) => (l, true),
        None => (Loaded::empty(), false),
    };
    let mut b = store::new_bytes();
    b.try_reserve_exact(r.len(false) + format::END).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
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
    let (n, gone) = log.drop_for(b.len()).ok_or(LOG_FILE_FULL)?;
    let kept = &old.bytes[gone..];
    let mut h = Header::EMPTY;
    h.next = old.header.next;
    if n < log.count {
        h.oldest = old.header.oldest + n;
        h.end += kept.len() as u32;
    }
    rewrite(&path, &h.with(b.len()).ok_or(LOG_FILE_FULL)?, &[kept, &b])
}
