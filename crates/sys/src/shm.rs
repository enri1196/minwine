//! Memory shared between the processes of a family (M9 Task 13, D272): a
//! memfd mapped `MAP_SHARED`, read and written only through atomics, with a
//! process-shared robust mutex inside it, process-shared futex words, and
//! open-file-description locks that tell a live member from a dead one.
//!
//! The mapping lives as long as its [`SharedMap`]. Offsets are checked: an
//! out-of-range or misaligned offset is a host bug and panics (plan §8,
//! invariant 6), never undefined behaviour.

use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::time::Duration;

use rustix::io::Errno;
use rustix::mm::{MapFlags, ProtFlags};

// The robust process-shared mutex is glibc's (`pthread_mutex_*`), and the
// byte-range OFD locks need `fcntl(F_OFD_*)` with a `struct flock`, which
// `rustix` 1.1.6 does not offer (its `fcntl_lock` is a whole-file,
// process-associated lock): both stay on `libc` (D724). Everything else here
// reaches the kernel through `rustix`.

/// The size of a `pthread_mutex_t` on x86-64 glibc.
pub const MUTEX_SIZE: usize = std::mem::size_of::<libc::pthread_mutex_t>();

/// A memfd mapped read-write and shared.
#[derive(Debug)]
pub struct SharedMap {
    ptr: NonNull<u8>,
    len: usize,
}

// SAFETY: the mapping is plain memory that every access reaches through
// atomics or the pthread mutex functions, which are thread-safe; the pointer
// stays valid until drop.
unsafe impl Send for SharedMap {}
// SAFETY: as above: shared references only hand out atomics and call
// thread-safe mutex functions.
unsafe impl Sync for SharedMap {}

impl SharedMap {
    /// A new zero-filled memfd of `len` bytes (close-on-exec), and its mapping.
    pub fn create(name: &str, len: usize) -> io::Result<(OwnedFd, SharedMap)> {
        let fd = rustix::fs::memfd_create(name, rustix::fs::MemfdFlags::CLOEXEC)?;
        rustix::fs::ftruncate(&fd, len as u64)?;
        let map = SharedMap::map(fd.as_fd(), len)?;
        Ok((fd, map))
    }

    /// Map `len` bytes of `fd` shared. The file must be at least that long.
    pub fn map(fd: BorrowedFd<'_>, len: usize) -> io::Result<SharedMap> {
        if len == 0 {
            return Err(Errno::INVAL.into());
        }
        let st = rustix::fs::fstat(fd)?;
        if (st.st_size as u64) < len as u64 {
            return Err(Errno::INVAL.into());
        }
        let rw = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a fresh mapping chosen by the kernel (no MAP_FIXED), so no
        // existing memory is replaced.
        let p = unsafe { rustix::mm::mmap(std::ptr::null_mut(), len, rw, MapFlags::SHARED, fd, 0) }?;
        let ptr = NonNull::new(p.cast::<u8>()).ok_or(Errno::NOMEM)?;
        Ok(SharedMap { ptr, len })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn at(&self, off: usize, size: usize) -> *mut u8 {
        assert!(off.checked_add(size).is_some_and(|end| end <= self.len), "shared offset {off:#x} out of range");
        assert!(off.is_multiple_of(size.min(8)), "shared offset {off:#x} misaligned");
        self.ptr.as_ptr().wrapping_add(off)
    }

    /// The 32-bit word at `off` (4-byte aligned).
    pub fn u32_at(&self, off: usize) -> &AtomicU32 {
        let p = self.at(off, 4).cast::<AtomicU32>();
        // SAFETY: `p` is inside the live mapping and 4-byte aligned (checked);
        // the memory is only ever accessed atomically, by this process and the
        // others that map it, and outlives the returned borrow of `self`.
        unsafe { &*p }
    }

    /// The 64-bit word at `off` (8-byte aligned).
    pub fn u64_at(&self, off: usize) -> &AtomicU64 {
        let p = self.at(off, 8).cast::<AtomicU64>();
        // SAFETY: as for `u32_at`, with 8-byte alignment checked.
        unsafe { &*p }
    }

    fn mutex(&self, off: usize) -> *mut libc::pthread_mutex_t {
        self.at(off, MUTEX_SIZE).cast::<libc::pthread_mutex_t>()
    }

    /// Initialise a process-shared robust mutex at `off` (8-byte aligned,
    /// [`MUTEX_SIZE`] bytes). Only the creator calls this, before any other
    /// process maps the memory.
    pub fn mutex_init(&self, off: usize) -> io::Result<()> {
        let m = self.mutex(off);
        let mut attr = std::mem::MaybeUninit::<libc::pthread_mutexattr_t>::uninit();
        // SAFETY: `attr` is writable storage for one attribute object.
        let r = unsafe { libc::pthread_mutexattr_init(attr.as_mut_ptr()) };
        if r != 0 {
            return Err(io::Error::from_raw_os_error(r));
        }
        // SAFETY: `attr` was initialised just above.
        let r = unsafe { libc::pthread_mutexattr_setpshared(attr.as_mut_ptr(), libc::PTHREAD_PROCESS_SHARED) };
        let r = if r == 0 {
            // SAFETY: `attr` is initialised.
            unsafe { libc::pthread_mutexattr_setrobust(attr.as_mut_ptr(), libc::PTHREAD_MUTEX_ROBUST) }
        } else {
            r
        };
        let r = if r == 0 {
            // SAFETY: `m` is inside the mapping, aligned and sized for a mutex
            // (checked); `attr` is initialised; nobody uses the mutex yet.
            unsafe { libc::pthread_mutex_init(m, attr.as_ptr()) }
        } else {
            r
        };
        // SAFETY: `attr` is initialised and no longer needed.
        unsafe { libc::pthread_mutexattr_destroy(attr.as_mut_ptr()) };
        if r != 0 { Err(io::Error::from_raw_os_error(r)) } else { Ok(()) }
    }

    /// Lock the mutex at `off`. `Ok(true)` if its previous owner died holding
    /// it: the caller repairs the state, then calls
    /// [`mutex_consistent`](Self::mutex_consistent) before unlocking.
    pub fn mutex_lock(&self, off: usize) -> io::Result<bool> {
        // SAFETY: the mutex at `off` was initialised by the arena's creator
        // (`mutex_init`) and lives as long as the mapping.
        match unsafe { libc::pthread_mutex_lock(self.mutex(off)) } {
            0 => Ok(false),
            libc::EOWNERDEAD => Ok(true),
            e => Err(io::Error::from_raw_os_error(e)),
        }
    }

    /// As [`mutex_lock`](Self::mutex_lock), giving up after `timeout`:
    /// `Ok(None)` if the mutex is still held by then (D537's diagnostic).
    pub fn mutex_lock_for(&self, off: usize, timeout: std::time::Duration) -> io::Result<Option<bool>> {
        // A robust mutex's deadline is on CLOCK_REALTIME.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let due = now + timeout;
        let ts = libc::timespec { tv_sec: due.as_secs() as libc::time_t, tv_nsec: due.subsec_nanos() as libc::c_long };
        // SAFETY: as in `mutex_lock`; `ts` is a live timespec.
        match unsafe { libc::pthread_mutex_timedlock(self.mutex(off), &ts) } {
            0 => Ok(Some(false)),
            libc::EOWNERDEAD => Ok(Some(true)),
            libc::ETIMEDOUT => Ok(None),
            e => Err(io::Error::from_raw_os_error(e)),
        }
    }

    /// Mark the mutex at `off`, which the caller holds after an owner died,
    /// consistent again.
    pub fn mutex_consistent(&self, off: usize) -> io::Result<()> {
        // SAFETY: as in `mutex_lock`; the caller holds the mutex.
        match unsafe { libc::pthread_mutex_consistent(self.mutex(off)) } {
            0 => Ok(()),
            e => Err(io::Error::from_raw_os_error(e)),
        }
    }

    /// Unlock the mutex at `off`, which the caller holds.
    pub fn mutex_unlock(&self, off: usize) {
        // SAFETY: as in `mutex_lock`; the caller holds the mutex.
        let r = unsafe { libc::pthread_mutex_unlock(self.mutex(off)) };
        debug_assert_eq!(r, 0, "unlocking a family mutex this thread does not hold");
    }
}

impl Drop for SharedMap {
    fn drop(&mut self) {
        // SAFETY: the mapping was made by `map` with this length, and no
        // borrow of it outlives `self`.
        let _ = unsafe { rustix::mm::munmap(self.ptr.as_ptr().cast(), self.len) };
    }
}

/// Sleep while the shared word `word` holds `expected`, at most `timeout`.
/// False only if the timeout passed. Not a private futex: the word may be
/// in memory another process maps.
pub fn futex_wait(word: &AtomicU32, expected: u32, timeout: Duration) -> bool {
    crate::futex::wait_shared(word, expected, Some(timeout))
}

/// Wake up to `n` threads, of any process, sleeping on the shared word.
pub fn futex_wake(word: &AtomicU32, n: u32) -> u32 {
    crate::futex::wake_shared(word, n)
}

/// `CLOCK_MONOTONIC` in nanoseconds: one clock for every process of the host.
pub fn monotonic_ns() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    (t.tv_sec as u64).saturating_mul(1_000_000_000).saturating_add(t.tv_nsec as u64)
}

/// The host process id.
pub fn host_pid() -> u32 {
    std::process::id()
}

/// [`host_pid`], asked once per process image (D600): for what asks at
/// every lock or write (the region lock's holder, a message pipe's writer).
/// A process forked without an exec would answer its parent's id; every
/// minwine child is started through an exec (D278).
pub fn host_pid_cached() -> u32 {
    static PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    match PID.load(std::sync::atomic::Ordering::Relaxed) {
        0 => {
            let pid = host_pid();
            PID.store(pid, std::sync::atomic::Ordering::Relaxed);
            pid
        }
        pid => pid,
    }
}

/// A new open file description of the file behind `fd` (through
/// `/proc/self/fd`), close-on-exec, read-write. OFD locks taken on it are its
/// own: no descriptor another process received shares them.
pub fn reopen(fd: BorrowedFd<'_>) -> io::Result<OwnedFd> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(rustix::fs::OFlags::CLOEXEC.bits() as i32)
        .open(format!("/proc/self/fd/{}", fd.as_raw_fd()))?;
    Ok(OwnedFd::from(f))
}

fn flock(kind: i32, offset: u64) -> libc::flock {
    // SAFETY: `flock` is a plain C struct for which all-zero bytes are valid.
    let mut l: libc::flock = unsafe { std::mem::zeroed() };
    l.l_type = kind as i16;
    l.l_whence = libc::SEEK_SET as i16;
    l.l_start = offset as i64;
    l.l_len = 1;
    l
}

/// Take (`true`) or release (`false`) the open-file-description write lock on
/// byte `offset` of `fd`'s description, without waiting. `Ok(false)` if
/// another description holds it.
pub fn ofd_lock(fd: BorrowedFd<'_>, offset: u64, take: bool) -> io::Result<bool> {
    let l = flock(if take { libc::F_WRLCK } else { libc::F_UNLCK }, offset);
    // SAFETY: `l` is a valid `struct flock` the kernel only reads.
    let r = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_OFD_SETLK, &l as *const libc::flock) };
    if r == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EAGAIN | libc::EACCES) => Ok(false),
        _ => Err(e),
    }
}

/// Does a description other than `fd`'s hold a lock on byte `offset`?
pub fn ofd_locked_elsewhere(fd: BorrowedFd<'_>, offset: u64) -> io::Result<bool> {
    let mut l = flock(libc::F_WRLCK, offset);
    // SAFETY: `l` is a valid `struct flock` the kernel reads and overwrites.
    let r = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_OFD_GETLK, &mut l as *mut libc::flock) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(l.l_type != libc::F_UNLCK as i16)
}

/// The kind of an open-file-description range lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeKind {
    Read,
    Write,
    Unlock,
}

/// The largest offset a Linux lock range can reach, plus one (`OFFSET_MAX`
/// + 1): ranges are `[start, end)` with `end` at most this.
pub const RANGE_END: u64 = 1 << 63;

/// A `struct flock` for `[start, end)`; `end` [`RANGE_END`] means "to the
/// end of the offsets" (`l_len` 0).
fn range(kind: RangeKind, start: u64, end: u64) -> io::Result<libc::flock> {
    if start >= end || end > RANGE_END {
        return Err(Errno::INVAL.into());
    }
    let mut l = flock(
        match kind {
            RangeKind::Read => libc::F_RDLCK,
            RangeKind::Write => libc::F_WRLCK,
            RangeKind::Unlock => libc::F_UNLCK,
        },
        start,
    );
    l.l_len = if end == RANGE_END { 0 } else { (end - start) as i64 };
    Ok(l)
}

/// Set the open-file-description lock of `kind` on `[start, end)` of `fd`'s
/// description (or clear it, [`RangeKind::Unlock`]), without waiting. The
/// range's previous kinds on this description are replaced, as `fcntl` does.
/// `Ok(false)` if another description holds a conflicting lock (nothing
/// changed).
pub fn ofd_set(fd: BorrowedFd<'_>, kind: RangeKind, start: u64, end: u64) -> io::Result<bool> {
    let l = range(kind, start, end)?;
    // SAFETY: `l` is a valid `struct flock` the kernel only reads.
    let r = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_OFD_SETLK, &l as *const libc::flock) };
    if r == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EAGAIN | libc::EACCES) => Ok(false),
        _ => Err(e),
    }
}

/// Set the open-file-description lock of `kind` on `[start, end)` of `fd`'s
/// description, waiting while another description holds a conflicting one
/// (`F_OFD_SETLKW`; an interrupted wait is retried). OFD locks have no
/// deadlock detection: a caller takes one such lock at a time.
pub fn ofd_wait(fd: BorrowedFd<'_>, kind: RangeKind, start: u64, end: u64) -> io::Result<()> {
    let l = range(kind, start, end)?;
    loop {
        // SAFETY: `l` is a valid `struct flock` the kernel only reads.
        let r = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_OFD_SETLKW, &l as *const libc::flock) };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::EINTR) {
            return Err(e);
        }
    }
}

/// Does a description other than `fd`'s hold a lock on `[start, end)` that
/// conflicts with one of `kind` (a write lock for [`RangeKind::Read`], any
/// lock for [`RangeKind::Write`])?
pub fn ofd_conflict(fd: BorrowedFd<'_>, kind: RangeKind, start: u64, end: u64) -> io::Result<bool> {
    if kind == RangeKind::Unlock {
        return Err(Errno::INVAL.into());
    }
    let mut l = range(kind, start, end)?;
    // SAFETY: `l` is a valid `struct flock` the kernel reads and overwrites.
    let r = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_OFD_GETLK, &mut l as *mut libc::flock) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(l.l_type != libc::F_UNLCK as i16)
}

/// How a description from [`reopen_any`] was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    pub read: bool,
    pub write: bool,
}

/// A new open file description of the file behind `fd` (through
/// `/proc/self/fd`), close-on-exec: read-write if the file allows it, else
/// read-only, else write-only. Its OFD locks are its own.
pub fn reopen_any(fd: BorrowedFd<'_>) -> io::Result<(OwnedFd, Opened)> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = format!("/proc/self/fd/{}", fd.as_raw_fd());
    let mut last = io::Error::from(Errno::ACCESS);
    for (read, write) in [(true, true), (true, false), (false, true)] {
        match std::fs::OpenOptions::new()
            .read(read)
            .write(write)
            .custom_flags(rustix::fs::OFlags::CLOEXEC.bits() as i32)
            .open(&path)
        {
            Ok(f) => return Ok((OwnedFd::from(f), Opened { read, write })),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// An owned descriptor from a raw number this process owns (for tests that
/// hand a descriptor to a child through its environment).
///
/// Returns `None` unless `raw` is an open descriptor.
pub fn adopt_fd(raw: i32) -> Option<OwnedFd> {
    if raw < 0 {
        return None;
    }
    // SAFETY: the caller states `raw` is a descriptor this process owns, so
    // it stays open while borrowed here; F_GETFD only reads its flags, and a
    // number that is not open after all only fails with EBADF.
    let borrowed = unsafe { BorrowedFd::borrow_raw(raw) };
    rustix::io::fcntl_getfd(borrowed).ok()?;
    // SAFETY: the caller states `raw` is a descriptor it owns and nothing
    // else will close; it is open (checked).
    Some(unsafe { OwnedFd::from_raw_fd(raw) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn a_map_shares_its_words_between_two_mappings() {
        let (fd, a) = SharedMap::create("minwine-test", 8192).unwrap();
        let b = SharedMap::map(fd.as_fd(), 8192).unwrap();
        a.u64_at(8).store(0x1122_3344_5566_7788, Ordering::SeqCst);
        assert_eq!(b.u64_at(8).load(Ordering::SeqCst), 0x1122_3344_5566_7788);
        b.u32_at(4096).store(7, Ordering::SeqCst);
        assert_eq!(a.u32_at(4096).load(Ordering::SeqCst), 7);
        assert!(SharedMap::map(fd.as_fd(), 16384).is_err(), "longer than the file");
    }

    #[test]
    #[should_panic(expected = "out of range")]
    fn an_offset_past_the_end_panics() {
        let (_fd, a) = SharedMap::create("minwine-test", 4096).unwrap();
        a.u32_at(4096);
    }

    #[test]
    fn the_robust_mutex_locks_and_unlocks() {
        let (_fd, a) = SharedMap::create("minwine-test", 4096).unwrap();
        a.mutex_init(64).unwrap();
        assert!(!a.mutex_lock(64).unwrap());
        a.mutex_unlock(64);
        assert!(!a.mutex_lock(64).unwrap());
        a.mutex_unlock(64);
    }

    #[test]
    fn a_dead_owner_is_reported_once() {
        let (_fd, a) = SharedMap::create("minwine-test", 4096).unwrap();
        a.mutex_init(64).unwrap();
        let a = std::sync::Arc::new(a);
        let b = a.clone();
        // A thread that exits holding a robust mutex is a dead owner too.
        std::thread::spawn(move || assert!(!b.mutex_lock(64).unwrap())).join().unwrap();
        assert!(a.mutex_lock(64).unwrap(), "EOWNERDEAD");
        a.mutex_consistent(64).unwrap();
        a.mutex_unlock(64);
        assert!(!a.mutex_lock(64).unwrap(), "consistent again");
        a.mutex_unlock(64);
    }

    /// Two mutexes and a word of the map [`a_process_killed_holding_the_mutex_is_a_dead_owner`]
    /// and its child share.
    const LOCK_A: usize = 0;
    const LOCK_B: usize = 64;
    const WORD: usize = 128;

    /// The child of the test below, in its own process (`MINWINE_SHM_TEST`
    /// set): the map arrives as descriptor 3, a pipe to the parent as 4. It
    /// takes both mutexes, writes the word, says so, and waits to be killed.
    #[test]
    fn locker_child() {
        use std::io::Write;
        if std::env::var_os("MINWINE_SHM_TEST").is_none() {
            return;
        }
        let fd = adopt_fd(3).expect("the map on descriptor 3");
        let map = SharedMap::map(fd.as_fd(), 4096).unwrap();
        assert!(!map.mutex_lock(LOCK_A).unwrap());
        assert!(!map.mutex_lock(LOCK_B).unwrap());
        map.u64_at(WORD).store(0x5EED, Ordering::Release);
        let mut parent = std::fs::File::from(adopt_fd(4).expect("the pipe on descriptor 4"));
        parent.write_all(b"holding").unwrap();
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// D272's owner-death case on the primitive itself: another process
    /// holds both mutexes and is killed with `SIGKILL`. A timed lock gives up
    /// while it lives; once it is dead the next locker gets each mutex with
    /// `EOWNERDEAD`, sees what the dead owner wrote, and either makes the
    /// mutex consistent (usable again) or unlocks it as it is (then no
    /// process can take it: `ENOTRECOVERABLE`).
    #[test]
    fn a_process_killed_holding_the_mutex_is_a_dead_owner() {
        use crate::process::{ExecPlan, Exit, pidfd_kill, spawn, wait_exit};
        use std::ffi::OsStr;
        use std::io::Read;
        let (fd, a) = SharedMap::create("minwine-test", 4096).unwrap();
        a.mutex_init(LOCK_A).unwrap();
        a.mutex_init(LOCK_B).unwrap();
        let (mut from_child, to_parent) = std::io::pipe().unwrap();
        let exe = std::env::current_exe().unwrap();
        let argv: [&OsStr; 5] = [
            exe.as_os_str(),
            "--exact".as_ref(),
            "shm::tests::locker_child".as_ref(),
            "--quiet".as_ref(),
            "--test-threads=1".as_ref(),
        ];
        let env = [(OsStr::new("MINWINE_SHM_TEST"), OsStr::new("1"))];
        let plan = ExecPlan::new(exe.as_os_str(), &argv, env, fd.as_fd(), to_parent.as_fd()).unwrap();
        let child = {
            let _forks = crate::test_forks::spawning();
            spawn(&plan).unwrap()
        };
        // Only the child holds the pipe's write end now: if it dies before
        // saying "holding", the read below ends instead of waiting.
        drop((plan, to_parent));
        let mut said = [0u8; 7];
        from_child.read_exact(&mut said).expect("the child took both mutexes");
        assert_eq!(&said, b"holding");

        assert_eq!(a.mutex_lock_for(LOCK_A, Duration::from_millis(50)).unwrap(), None, "held by a live process");
        pidfd_kill(child.pidfd.as_fd()).unwrap();
        assert_eq!(wait_exit(child.pidfd.as_fd(), false, false).unwrap(), Some(Exit::Signal(9)));

        assert_eq!(a.mutex_lock_for(LOCK_A, Duration::from_secs(10)).unwrap(), Some(true), "EOWNERDEAD");
        assert_eq!(a.u64_at(WORD).load(Ordering::Acquire), 0x5EED, "the dead owner's write is there to repair");
        a.mutex_consistent(LOCK_A).unwrap();
        a.mutex_unlock(LOCK_A);
        assert!(!a.mutex_lock(LOCK_A).unwrap(), "consistent again");
        a.mutex_unlock(LOCK_A);

        assert!(a.mutex_lock(LOCK_B).unwrap(), "EOWNERDEAD");
        a.mutex_unlock(LOCK_B);
        assert_eq!(a.mutex_lock(LOCK_B).unwrap_err().raw_os_error(), Some(libc::ENOTRECOVERABLE));
    }

    #[test]
    fn ofd_locks_belong_to_their_description() {
        let _forks = crate::test_forks::closing();
        let (fd, _a) = SharedMap::create("minwine-test", 4096).unwrap();
        let mine = reopen(fd.as_fd()).unwrap();
        let other = reopen(fd.as_fd()).unwrap();
        let byte = 1 << 40;
        assert!(!ofd_locked_elsewhere(other.as_fd(), byte).unwrap());
        assert!(ofd_lock(mine.as_fd(), byte, true).unwrap());
        assert!(ofd_locked_elsewhere(other.as_fd(), byte).unwrap());
        assert!(!ofd_lock(other.as_fd(), byte, true).unwrap(), "held by another description");
        assert!(!ofd_locked_elsewhere(mine.as_fd(), byte).unwrap(), "not elsewhere for its holder");
        drop(mine);
        assert!(!ofd_locked_elsewhere(other.as_fd(), byte).unwrap(), "released with the description");
    }

    #[test]
    fn range_locks_conflict_by_kind_and_release_with_the_description() {
        let _forks = crate::test_forks::closing();
        let (fd, _a) = SharedMap::create("minwine-test", 4096).unwrap();
        let (mine, how) = reopen_any(fd.as_fd()).unwrap();
        assert_eq!(how, Opened { read: true, write: true });
        let (other, _) = reopen_any(fd.as_fd()).unwrap();
        use RangeKind::*;
        assert!(ofd_set(mine.as_fd(), Read, 10, 20).unwrap());
        assert!(!ofd_conflict(other.as_fd(), Read, 0, 100).unwrap(), "reads share");
        assert!(ofd_conflict(other.as_fd(), Write, 15, 16).unwrap(), "a write meets the read lock");
        assert!(!ofd_conflict(other.as_fd(), Write, 20, 30).unwrap(), "adjacent");
        assert!(ofd_set(other.as_fd(), Read, 15, 25).unwrap(), "shared");
        assert!(!ofd_set(other.as_fd(), Write, 5, 12).unwrap(), "refused");
        assert!(!ofd_conflict(other.as_fd(), Write, 5, 10).unwrap(), "a refused set changes nothing");
        // Upgrade on its own description, then lower it again.
        assert!(!ofd_set(mine.as_fd(), Write, 10, 20).unwrap(), "the other's read lock is in the way");
        assert!(ofd_set(mine.as_fd(), Unlock, 10, 20).unwrap());
        assert!(ofd_set(mine.as_fd(), Write, 0, 15).unwrap());
        assert!(ofd_conflict(other.as_fd(), Read, 14, 15).unwrap());
        assert!(ofd_set(mine.as_fd(), Read, 0, 15).unwrap(), "a write lock lowered to a read lock");
        assert!(!ofd_conflict(other.as_fd(), Read, 0, 15).unwrap());
        // To the end of the offsets.
        assert!(ofd_set(mine.as_fd(), Write, RANGE_END - 1, RANGE_END).unwrap());
        assert!(ofd_conflict(other.as_fd(), Read, 1 << 62, RANGE_END).unwrap());
        assert!(ofd_set(mine.as_fd(), Unlock, 0, RANGE_END).unwrap());
        assert!(!ofd_conflict(other.as_fd(), Write, 0, 15).unwrap());
        // Bad ranges.
        assert!(ofd_set(mine.as_fd(), Read, 5, 5).is_err());
        assert!(ofd_set(mine.as_fd(), Read, 0, RANGE_END + 1).is_err());
        assert!(ofd_conflict(mine.as_fd(), Unlock, 0, 1).is_err());
        assert!(ofd_set(mine.as_fd(), Write, 100, 200).unwrap());
        drop(mine);
        assert!(!ofd_conflict(other.as_fd(), Write, 100, 200).unwrap(), "released with the description");
    }

    #[test]
    fn a_waiting_lock_waits_for_the_holder() {
        use std::sync::atomic::AtomicBool;
        let (fd, _a) = SharedMap::create("minwine-test", 4096).unwrap();
        let (holder, _) = reopen_any(fd.as_fd()).unwrap();
        let (waiter, _) = reopen_any(fd.as_fd()).unwrap();
        ofd_wait(holder.as_fd(), RangeKind::Write, 1, 2).unwrap();
        ofd_wait(waiter.as_fd(), RangeKind::Read, 2, 3).unwrap();
        let got = std::sync::Arc::new(AtomicBool::new(false));
        let g = got.clone();
        let t = std::thread::spawn(move || {
            ofd_wait(waiter.as_fd(), RangeKind::Read, 1, 2).unwrap();
            g.store(true, Ordering::SeqCst);
            waiter
        });
        std::thread::sleep(Duration::from_millis(50));
        assert!(!got.load(Ordering::SeqCst), "the write lock holds the reader back");
        ofd_wait(holder.as_fd(), RangeKind::Unlock, 1, 2).unwrap();
        let waiter = t.join().unwrap();
        assert!(got.load(Ordering::SeqCst));
        assert!(ofd_conflict(holder.as_fd(), RangeKind::Write, 1, 2).unwrap());
        assert!(!ofd_conflict(holder.as_fd(), RangeKind::Read, 1, 2).unwrap());
        assert!(ofd_wait(waiter.as_fd(), RangeKind::Read, 3, 3).is_err());
    }

    #[test]
    fn reopen_falls_back_to_the_access_the_file_allows() {
        let dir = std::env::temp_dir().join(format!("minwine-reopen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("ro");
        std::fs::write(&p, b"x").unwrap();
        let f = std::fs::File::open(&p).unwrap();
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        use std::os::unix::fs::PermissionsExt;
        perm.set_mode(0o400);
        std::fs::set_permissions(&p, perm).unwrap();
        let (fd, how) = reopen_any(f.as_fd()).unwrap();
        // root may open it read-write anyway.
        if rustix::process::geteuid().as_raw() != 0 {
            assert_eq!(how, Opened { read: true, write: false });
            assert!(ofd_set(fd.as_fd(), RangeKind::Write, 0, 1).is_err(), "no write lock on a read-only description");
        }
        assert!(ofd_set(fd.as_fd(), RangeKind::Read, 0, 1).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shared_futex_wakes_across_mappings() {
        let (fd, a) = SharedMap::create("minwine-test", 4096).unwrap();
        let b = SharedMap::map(fd.as_fd(), 4096).unwrap();
        assert!(!futex_wait(a.u32_at(0), 0, Duration::from_millis(10)), "times out");
        let b = std::sync::Arc::new(b);
        let b2 = b.clone();
        let t = std::thread::spawn(move || {
            while b2.u32_at(0).load(Ordering::Acquire) == 0 {
                futex_wait(b2.u32_at(0), 0, Duration::from_secs(5));
            }
        });
        std::thread::sleep(Duration::from_millis(10));
        a.u32_at(0).store(1, Ordering::Release);
        futex_wake(a.u32_at(0), 1);
        t.join().unwrap();
    }
}
