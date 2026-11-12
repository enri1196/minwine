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

/// `PTHREAD_PROCESS_SHARED` and `PTHREAD_MUTEX_ROBUST` (`<pthread.h>`; the
/// `libc` crate does not name them for this target).
const PTHREAD_PROCESS_SHARED: i32 = 1;
const PTHREAD_MUTEX_ROBUST: i32 = 1;
const EOWNERDEAD: i32 = 130;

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
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        let st = rustix::fs::fstat(fd)?;
        if (st.st_size as u64) < len as u64 {
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        // SAFETY: a fresh mapping chosen by the kernel (no MAP_FIXED), so no
        // existing memory is replaced; the result is checked below.
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let ptr = NonNull::new(p.cast::<u8>()).ok_or_else(|| io::Error::from_raw_os_error(libc::ENOMEM))?;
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
        let r = unsafe { libc::pthread_mutexattr_setpshared(attr.as_mut_ptr(), PTHREAD_PROCESS_SHARED) };
        let r = if r == 0 {
            // SAFETY: `attr` is initialised.
            unsafe { libc::pthread_mutexattr_setrobust(attr.as_mut_ptr(), PTHREAD_MUTEX_ROBUST) }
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
            EOWNERDEAD => Ok(true),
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
        unsafe { libc::munmap(self.ptr.as_ptr().cast(), self.len) };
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

/// A new open file description of the file behind `fd` (through
/// `/proc/self/fd`), close-on-exec, read-write. OFD locks taken on it are its
/// own: no descriptor another process received shares them.
pub fn reopen(fd: BorrowedFd<'_>) -> io::Result<OwnedFd> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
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

/// An owned descriptor from a raw number this process owns (for tests that
/// hand a descriptor to a child through its environment).
///
/// Returns `None` unless `raw` is an open descriptor.
pub fn adopt_fd(raw: i32) -> Option<OwnedFd> {
    if raw < 0 {
        return None;
    }
    // SAFETY: F_GETFD only reads the descriptor flags.
    if unsafe { libc::fcntl(raw, libc::F_GETFD) } < 0 {
        return None;
    }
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

    #[test]
    fn ofd_locks_belong_to_their_description() {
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
