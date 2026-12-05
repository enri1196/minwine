//! Byte-range locks (`NtLockFile`, `NtUnlockFile`) and the lock checks of
//! reads and writes (D288), within a process and across processes (D289).
//!
//! - Each process keeps the exact list of its locks ([`Locks`]): D288's
//!   rules among its own file objects are decided there.
//! - A file object that takes a lock gets a *lock description*: a private
//!   open file description of its file, which never leaves the process. It
//!   mirrors the union of the file object's nonzero locks as Linux OFD locks
//!   (a write lock under an exclusive lock, a read lock under shared ones),
//!   so other processes see them through the kernel, by inode, and the
//!   kernel drops them with the description at exit or crash.
//! - The prefix's hint file holds one word per (device, inode) bucket: how
//!   many processes mirror a lock in it. A read or write of a file whose word
//!   is 0 asks the kernel nothing.
//!
//! Lock acquisition and waiting run outside the NT-layer lock (D95, D289),
//! under the process's lock-operation mutex, which is held across
//! non-blocking `fcntl` calls only; the table's own mutex never is.

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use guest_mem::GuestPtr;
use nt_abi::{IoStatusBlock, NtReply, NtRequest};
use nt_types::file::access as acc;
use nt_types::{Handle, NtStatus};
use sys::shm::{RANGE_END, RangeKind};

use crate::handles::FileObject;
use crate::{CallCtx, NtLayer, Unblocked};

/// Most byte-range locks a process holds at once (plan §8, invariant 5).
pub const MAX_LOCKS: usize = 4096;

/// How long a waiting lock sleeps before it tries again: a release in this
/// process wakes it at once, one in another process within this (D289).
pub const WAIT_POLL: Duration = Duration::from_millis(5);

/// Hash buckets of the prefix's hint file, one 32-bit word each.
const BUCKETS: u32 = 16_384;
/// The hint file (D289, D704): one word per bucket, mapped shared by every
/// process of the prefix and reached through `SharedMap`'s atomic words.
type HintTable = [u32; BUCKETS as usize];
const HINT_LEN: u64 = size_of::<HintTable>() as u64;

/// A byte-range lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// The locked file, as (device, inode): opens of the same file
    /// conflict.
    file: (u64, u64),
    /// The file object holding it.
    owner: usize,
    key: u32,
    offset: u64,
    len: u64,
    exclusive: bool,
}

/// Do `[a, a + al)` and `[b, b + bl)` overlap? A zero-length range at `o`
/// overlaps a range only strictly inside it; two zero-length ranges never
/// overlap (D288 rule 6).
fn overlap(a: u64, al: u64, b: u64, bl: u64) -> bool {
    let (a, al, b, bl) = (a as u128, al as u128, b as u128, bl as u128);
    match (al, bl) {
        (0, 0) => false,
        (0, _) => b < a && a < b + bl,
        (_, 0) => a < b && b < a + al,
        _ => a < b + bl && b < a + al,
    }
}

/// Does `held` stop request `new` (D288 rules 1, 2, 6)? An exclusive request
/// meets every overlapping lock, its owner's too; a shared one meets other
/// owners' exclusive locks.
fn conflicts(held: &Lock, new: &Lock) -> bool {
    held.file == new.file
        && overlap(held.offset, held.len, new.offset, new.len)
        && (new.exclusive || (held.exclusive && held.owner != new.owner))
}

/// A file object's lock state across processes (D289).
#[derive(Debug, Default)]
pub struct Ranges {
    /// Its file's (device, inode), at the first check.
    ident: OnceLock<(u64, u64)>,
    /// Its lock description, made at its first lock; `None` if the file
    /// could not be reopened (its locks then stay within the process).
    desc: OnceLock<Option<Desc>>,
    /// Its last handle closed: it takes no more locks.
    closed: AtomicBool,
    /// Its description holds a lock, and its bucket is raised. Changed under
    /// the lock-operation mutex only.
    mirrored: AtomicBool,
}

impl Ranges {
    /// Its file's (device, inode), when the open already has them.
    pub(crate) fn know(&self, dev: u64, ino: u64) {
        let _ = self.ident.set((dev, ino));
    }
}

#[derive(Debug)]
struct Desc {
    fd: OwnedFd,
    read: bool,
    write: bool,
}

/// The mirrored strength of a byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    None,
    Read,
    Write,
}

impl Desc {
    /// A lock's mirror on this description: a read-only description holds
    /// read locks only, a write-only one write locks only (D289).
    fn level(&self, exclusive: bool) -> Level {
        match (exclusive, self.read, self.write) {
            (true, _, true) | (false, false, _) => Level::Write,
            _ => Level::Read,
        }
    }

    fn set(&self, l: Level, start: u64, end: u64) -> std::io::Result<bool> {
        let kind = match l {
            Level::None => RangeKind::Unlock,
            Level::Read => RangeKind::Read,
            Level::Write => RangeKind::Write,
        };
        sys::shm::ofd_set(self.fd.as_fd(), kind, start, end)
    }
}

/// The part of a Windows range that is mirrored in Linux lock offsets: up
/// to 2^63 − 1, which no read or write reaches (D290). `None` for zero
/// length (not mirrored, D289) and for a range entirely past it.
fn linux(offset: u64, len: u64) -> Option<(u64, u64)> {
    let top = (RANGE_END - 1) as u128;
    let end = (offset as u128 + len as u128).min(top) as u64;
    (len > 0 && offset < end).then_some((offset, end))
}

/// The mirrored level of each piece of `[lo, hi)` for `spans` (an owner's
/// locks in Linux offsets), adjacent equal pieces merged.
fn coverage(spans: &[(u64, u64, Level)], lo: u64, hi: u64) -> Vec<(u64, u64, Level)> {
    let inside: Vec<_> = spans.iter().filter(|&&(s, e, _)| s < hi && lo < e).collect();
    let mut cuts = vec![lo, hi];
    for &&(s, e, _) in &inside {
        cuts.extend([s, e].into_iter().filter(|&c| lo < c && c < hi));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<(u64, u64, Level)> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let l = inside.iter().filter(|&&&(s, e, _)| s <= a && b <= e).map(|&&(_, _, l)| l).max().unwrap_or(Level::None);
        match out.last_mut() {
            Some(last) if last.2 == l && last.1 == a => last.1 = b,
            _ => out.push((a, b, l)),
        }
    }
    out
}

/// Raise the description to `want` on `[s, e)` where it is lower. `Ok(false)`
/// if another process holds a conflicting lock; nothing is left changed then.
fn mirror_take(d: &Desc, spans: &[(u64, u64, Level)], s: u64, e: u64, want: Level) -> std::io::Result<bool> {
    if want == Level::Write {
        // One call: it upgrades every piece at once or none.
        return d.set(Level::Write, s, e);
    }
    let ups: Vec<_> = coverage(spans, s, e).into_iter().filter(|p| p.2 < want).collect();
    let mut done = Vec::new();
    for &(a, b, before) in &ups {
        match d.set(want, a, b) {
            Ok(true) => done.push((a, b, before)),
            other => {
                for &(a, b, before) in &done {
                    let _ = d.set(before, a, b);
                }
                return other;
            }
        }
    }
    Ok(true)
}

fn bucket((dev, ino): (u64, u64)) -> u32 {
    let h = (dev.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ino).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (h >> 50) as u32 % BUCKETS
}

/// The prefix's hint file (D289), mapped.
#[derive(Debug)]
struct Hints {
    map: sys::shm::SharedMap,
    /// The file's own description: it holds no lock, so it sees everyone's.
    file: File,
    /// This process's description of it: a read lock on byte `b` while the
    /// process raises bucket `b`.
    mine: OwnedFd,
    /// How many of this process's file objects raise each bucket.
    held: Mutex<HashMap<u32, u32>>,
}

impl Hints {
    fn open(file: File) -> Option<Hints> {
        if file.metadata().ok()?.len() < HINT_LEN {
            // Concurrent openers set the same length; nothing is truncated.
            file.set_len(HINT_LEN).ok()?;
        }
        let map = sys::shm::SharedMap::map(file.as_fd(), HINT_LEN as usize).ok()?;
        let mine = sys::shm::reopen(file.as_fd()).ok()?;
        Some(Hints { map, file, mine, held: Mutex::new(HashMap::new()) })
    }

    fn word(&self, b: u32) -> &AtomicU32 {
        self.map.u32_at(b as usize * size_of::<u32>())
    }

    fn held(&self) -> MutexGuard<'_, HashMap<u32, u32>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Before the first mirrored lock of a file object in bucket `b`: hold
    /// the bucket's byte, then raise its word.
    fn raise(&self, b: u32) {
        let mut held = self.held();
        let n = held.entry(b).or_insert(0);
        *n += 1;
        if *n == 1 {
            let _ = sys::shm::ofd_set(self.mine.as_fd(), RangeKind::Read, b as u64, b as u64 + 1);
            self.word(b).fetch_add(1, Ordering::SeqCst);
        }
    }

    /// After the last mirrored lock of a file object in bucket `b` went.
    fn lower(&self, b: u32) {
        let mut held = self.held();
        let Some(n) = held.get_mut(&b) else { return };
        *n -= 1;
        if *n == 0 {
            held.remove(&b);
            let _ = self.word(b).try_update(Ordering::SeqCst, Ordering::SeqCst, |v| Some(v.saturating_sub(1)));
            let _ = sys::shm::ofd_set(self.mine.as_fd(), RangeKind::Unlock, b as u64, b as u64 + 1);
        }
    }

    /// A raised word whose file showed no lock: if no process holds the
    /// bucket's byte, its raise was left by a process that died; put it back
    /// to 0 unless someone raised it since `seen` was read (D289).
    fn repair(&self, b: u32, seen: u32) {
        if self.held().contains_key(&b) {
            return;
        }
        if matches!(sys::shm::ofd_conflict(self.file.as_fd(), RangeKind::Write, b as u64, b as u64 + 1), Ok(false)) {
            let _ = self.word(b).compare_exchange(seen, 0, Ordering::SeqCst, Ordering::SeqCst);
        }
    }
}

/// A process's byte-range locks.
#[derive(Debug)]
pub struct Locks {
    table: Mutex<Vec<Lock>>,
    /// The table's length, kept under its lock: a check reads it without
    /// the lock while the process holds no lock (D312).
    held: std::sync::atomic::AtomicUsize,
    /// Serializes taking and releasing (the table check and the mirror).
    ops: Mutex<()>,
    hints: Option<Hints>,
}

impl Locks {
    /// `hints`: the prefix's hint file (`Vfs::lock_hints`); without it every
    /// check asks the kernel.
    pub fn new(hints: Option<File>) -> Locks {
        Locks {
            table: Mutex::new(Vec::new()),
            held: std::sync::atomic::AtomicUsize::new(0),
            ops: Mutex::new(()),
            hints: hints.and_then(Hints::open),
        }
    }

    fn table(&self) -> MutexGuard<'_, Vec<Lock>> {
        self.table.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn ops(&self) -> MutexGuard<'_, ()> {
        self.ops.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Does the process hold no lock?
    pub fn is_empty(&self) -> bool {
        self.table().is_empty()
    }

    /// How many locks the process holds.
    pub fn len(&self) -> usize {
        self.table().len()
    }

    /// Does the prefix's hint file serve this process?
    pub fn has_hints(&self) -> bool {
        self.hints.is_some()
    }

    /// Take a lock for `f`: `Ok(false)` if a lock of this process or of
    /// another stops it.
    fn take(&self, f: &Arc<FileObject>, offset: u64, len: u64, key: u32, exclusive: bool) -> Result<bool, NtStatus> {
        let _ops = self.ops();
        // The last handle closed after the call resolved it (D289).
        if f.ranges.closed.load(Ordering::Acquire) {
            return Err(NtStatus::CANCELLED);
        }
        let id = ident(f)?;
        let owner = Arc::as_ptr(f) as usize;
        let new = Lock { file: id, owner, key, offset, len, exclusive };
        let spans: Vec<(u64, u64, bool)> = {
            let t = self.table();
            if t.iter().any(|l| conflicts(l, &new)) {
                return Ok(false);
            }
            if t.len() >= MAX_LOCKS {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            t.iter()
                .filter(|l| l.owner == owner)
                .filter_map(|l| linux(l.offset, l.len).map(|(s, e)| (s, e, l.exclusive)))
                .collect()
        };
        if let Some((s, e)) = linux(offset, len)
            && let Some(d) = desc(f)
        {
            let spans: Vec<_> = spans.into_iter().map(|(a, b, x)| (a, b, d.level(x))).collect();
            let first = !f.ranges.mirrored.load(Ordering::Relaxed);
            if first && let Some(h) = &self.hints {
                h.raise(bucket(id));
            }
            match mirror_take(d, &spans, s, e, d.level(exclusive)) {
                Ok(true) => f.ranges.mirrored.store(true, Ordering::Relaxed),
                taken => {
                    if first && let Some(h) = &self.hints {
                        h.lower(bucket(id));
                    }
                    if matches!(taken, Ok(false)) {
                        return Ok(false);
                    }
                    // A file system without OFD locks: the lock holds
                    // within the process only.
                }
            }
        }
        let mut t = self.table();
        t.push(new);
        self.held.store(t.len(), Ordering::Release);
        Ok(true)
    }

    /// `NtUnlockFile` for `f`: exactly one of its locks (D288 rule 8).
    fn unlock(&self, f: &Arc<FileObject>, offset: u64, len: u64, key: u32) -> Result<(), NtStatus> {
        let _ops = self.ops();
        let owner = Arc::as_ptr(f) as usize;
        let spans = {
            let mut t = self.table();
            let i = t
                .iter()
                .position(|l| l.owner == owner && l.key == key && l.offset == offset && l.len == len)
                .ok_or(NtStatus::RANGE_NOT_LOCKED)?;
            t.remove(i);
            self.held.store(t.len(), Ordering::Release);
            owner_spans(&t, owner)
        };
        self.lower_mirror(f, linux(offset, len), spans);
        Ok(())
    }

    /// Lower `f`'s mirror on `range` to what its remaining locks need.
    /// Lowering never fails.
    fn lower_mirror(&self, f: &FileObject, range: Option<(u64, u64)>, spans: Vec<(u64, u64, bool)>) {
        let (Some((s, e)), Some(Some(d))) = (range, f.ranges.desc.get()) else { return };
        if !f.ranges.mirrored.load(Ordering::Relaxed) {
            return;
        }
        if spans.is_empty() {
            self.unmirror(f, d);
            return;
        }
        let spans: Vec<_> = spans.into_iter().map(|(a, b, x)| (a, b, d.level(x))).collect();
        for (a, b, l) in coverage(&spans, s, e) {
            let _ = d.set(l, a, b);
        }
    }

    fn unmirror(&self, f: &FileObject, d: &Desc) {
        let _ = d.set(Level::None, 0, RANGE_END);
        f.ranges.mirrored.store(false, Ordering::Relaxed);
        if let (Some(h), Some(id)) = (&self.hints, f.ranges.ident.get()) {
            h.lower(bucket(*id));
        }
    }

    /// The last handle of `f` closed (D288 rule 9): its locks go, here and
    /// across processes, and it takes no more. `true` if it held any.
    pub(crate) fn release(&self, f: &Arc<FileObject>) -> bool {
        let _ops = self.ops();
        f.ranges.closed.store(true, Ordering::Release);
        let owner = Arc::as_ptr(f) as usize;
        let changed = {
            let mut t = self.table();
            let before = t.len();
            t.retain(|l| l.owner != owner);
            self.held.store(t.len(), Ordering::Release);
            t.len() != before
        };
        if f.ranges.mirrored.load(Ordering::Relaxed)
            && let Some(Some(d)) = f.ranges.desc.get()
        {
            self.unmirror(f, d);
        }
        changed
    }

    /// Can `f` read (`write` false) or write `len` bytes at `offset` (D288
    /// rule 7)? This process's locks first, then the other processes' through
    /// the kernel, unless the prefix's hint says nobody locked the file.
    pub(crate) fn check(&self, f: &FileObject, offset: u64, len: u64, write: bool) -> Result<(), NtStatus> {
        if len == 0 {
            return Ok(());
        }
        let id = ident(f)?;
        let owner = f as *const FileObject as usize;
        if self.held.load(Ordering::Acquire) != 0 {
            let t = self.table();
            let stops = |l: &Lock| {
                l.file == id
                    && l.len > 0
                    && overlap(l.offset, l.len, offset, len)
                    && if l.exclusive { l.owner != owner } else { write }
            };
            if t.iter().any(stops) {
                return Err(NtStatus::FILE_LOCK_CONFLICT);
            }
        }
        let b = bucket(id);
        let seen = match &self.hints {
            Some(h) => match h.word(b).load(Ordering::SeqCst) {
                0 => return Ok(()),
                v => Some(v),
            },
            None => None,
        };
        // Past the Linux offsets nothing is mirrored (D290).
        let Some((s, e)) = linux(offset, len) else { return Ok(()) };
        // The file object's own description does not report its own locks;
        // the data description holds none.
        let fd: BorrowedFd<'_> = match f.ranges.desc.get() {
            Some(Some(d)) => d.fd.as_fd(),
            _ => f.file.as_fd(),
        };
        let kind = if write { RangeKind::Write } else { RangeKind::Read };
        match sys::shm::ofd_conflict(fd, kind, s, e) {
            Ok(true) => Err(NtStatus::FILE_LOCK_CONFLICT),
            Ok(false) => {
                if let (Some(h), Some(v)) = (&self.hints, seen) {
                    h.repair(b, v);
                }
                Ok(())
            }
            // A file system without OFD locks: no other process's lock.
            Err(_) => Ok(()),
        }
    }
}

fn owner_spans(t: &[Lock], owner: usize) -> Vec<(u64, u64, bool)> {
    t.iter()
        .filter(|l| l.owner == owner)
        .filter_map(|l| linux(l.offset, l.len).map(|(s, e)| (s, e, l.exclusive)))
        .collect()
}

/// `f`'s (device, inode), cached.
fn ident(f: &FileObject) -> Result<(u64, u64), NtStatus> {
    if let Some(id) = f.ranges.ident.get() {
        return Ok(*id);
    }
    let m = f.file.metadata().map_err(|e| crate::files::io_status(&e))?;
    Ok(*f.ranges.ident.get_or_init(|| (m.dev(), m.ino())))
}

/// `f`'s lock description, made at the first need.
fn desc(f: &FileObject) -> Option<&Desc> {
    f.ranges
        .desc
        .get_or_init(|| {
            sys::shm::reopen_any(f.file.as_fd()).ok().map(|(fd, how)| Desc { fd, read: how.read, write: how.write })
        })
        .as_ref()
}

/// `NtLockFile`'s attempt, run without the NT-layer lock (D95, D289).
#[derive(Debug)]
pub struct LockOp {
    locks: Arc<Locks>,
    file: Arc<FileObject>,
    offset: u64,
    len: u64,
    key: u32,
    exclusive: bool,
    fail_immediately: bool,
    io_status: GuestPtr<IoStatusBlock>,
    /// The wait of a conflicting lock: the process's lock event, at most
    /// [`WAIT_POLL`].
    wait: crate::waits::WaitOp,
    retry: NtRequest,
}

impl LockOp {
    /// Try once. A conflict without `FailImmediately` waits, then the call
    /// is dispatched again.
    pub fn run(self) -> Unblocked {
        match self.locks.take(&self.file, self.offset, self.len, self.key, self.exclusive) {
            Ok(true) => Unblocked::Reply(NtReply::io(NtStatus::SUCCESS, 0, self.io_status)),
            Ok(false) if self.fail_immediately => Unblocked::Reply(NtReply::Status(NtStatus::LOCK_NOT_GRANTED)),
            Ok(false) => self.wait.run().map_or(Unblocked::Cancelled, |_| Unblocked::Retry(self.retry)),
            Err(s) => Unblocked::Reply(NtReply::Status(s)),
        }
    }
}

/// `NtLockFile`, under the NT-layer lock: the handle, its object and access,
/// the range (D288 rules 5, 12). The attempt runs later, without that lock.
pub(crate) fn prepare(b: &mut NtLayer, ctx: &CallCtx, req: NtRequest) -> Result<LockOp, NtStatus> {
    let NtRequest::LockFile { file, io_status, offset, length, key, fail_immediately, exclusive } = &req else {
        unreachable!("only NtLockFile");
    };
    let (f, granted) = crate::files::file_of(b, *file)?;
    if f.is_dir {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // A pipe has no byte ranges (observed, D288 rule 12).
    if f.pipe.is_some() {
        return Err(NtStatus::INVALID_DEVICE_REQUEST);
    }
    if granted.0 & (acc::FILE_READ_DATA | acc::FILE_WRITE_DATA) == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let (offset, len) = (*offset as u64, *length as u64);
    // A range may end at 2^64, not past it (D288 rule 5).
    if offset as u128 + len as u128 > 1u128 << 64 {
        return Err(NtStatus::INVALID_LOCK_RANGE);
    }
    if !fail_immediately {
        // Before the attempt, so a release between the attempt and the wait
        // is not lost.
        let _ = crate::sync::SyncBackend::reset_event(&b.engine, &b.lock_event);
    }
    let wait = crate::waits::WaitOp::new(
        b.engine.clone(),
        vec![b.lock_event.clone()],
        false,
        ctx.tid,
        crate::sync::Timeout::Relative(WAIT_POLL),
    );
    Ok(LockOp {
        locks: b.locks.clone(),
        file: f,
        offset,
        len,
        key: *key,
        exclusive: *exclusive,
        fail_immediately: *fail_immediately,
        io_status: *io_status,
        wait,
        retry: req,
    })
}

/// `NtUnlockFile` (D288 rule 8): a release, run under the NT-layer lock.
pub(crate) fn unlock(b: &mut NtLayer, h: Handle, offset: i64, length: i64, key: u32) -> Result<(), NtStatus> {
    let (f, _) = crate::files::file_of(b, h)?;
    // A range past 2^64 is refused as by NtLockFile (observed, D291).
    if offset as u64 as u128 + length as u64 as u128 > 1u128 << 64 {
        return Err(NtStatus::INVALID_LOCK_RANGE);
    }
    b.locks.unlock(&f, offset as u64, length as u64, key)?;
    b.locks_released();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_length_ranges_overlap_only_strictly_inside() {
        assert!(overlap(10, 10, 15, 0));
        assert!(!overlap(10, 10, 10, 0), "at the start");
        assert!(!overlap(10, 10, 20, 0), "at the end");
        assert!(!overlap(70, 0, 70, 0), "two zero-length locks");
        assert!(overlap(70, 0, 65, 10), "a range over a zero-length lock");
        assert!(overlap(u64::MAX - 15, 16, u64::MAX, 0), "up to 2^64");
        assert!(!overlap(0, u64::MAX, u64::MAX, 1), "the whole-file idiom leaves the last byte");
    }

    #[test]
    fn ranges_past_linux_offsets_are_not_mirrored() {
        assert_eq!(linux(5, 0), None);
        assert_eq!(linux(10, 10), Some((10, 20)));
        assert_eq!(linux(0, u64::MAX), Some((0, RANGE_END - 1)));
        assert_eq!(linux(1 << 63, 1), None);
        assert_eq!(linux(u64::MAX, 1), None);
        assert_eq!(linux(RANGE_END - 1, 1), None);
        assert_eq!(linux(RANGE_END - 2, 10), Some((RANGE_END - 2, RANGE_END - 1)));
    }

    #[test]
    fn coverage_takes_the_strongest_lock_per_piece() {
        use Level::*;
        let spans = [(10, 20, Write), (15, 30, Read), (40, 50, Read)];
        assert_eq!(
            coverage(&spans, 0, 60),
            vec![(0, 10, None), (10, 20, Write), (20, 30, Read), (30, 40, None), (40, 50, Read), (50, 60, None)]
        );
        assert_eq!(coverage(&spans, 12, 18), vec![(12, 18, Write)]);
        assert_eq!(coverage(&[], 5, 9), vec![(5, 9, None)]);
    }

    #[test]
    fn buckets_stay_in_the_hint_file() {
        for i in 0..10_000u64 {
            assert!(bucket((i * 7919, i.wrapping_mul(0x1234_5678_9abc))) < BUCKETS);
        }
    }
}
