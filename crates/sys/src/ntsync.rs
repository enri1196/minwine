//! `/dev/ntsync` (Linux 6.14): the kernel's NT synchronization driver.
//!
//! minwine does not run guests on it (D69): the broker has its own sync
//! engine. This module exists so the engine can be checked against the
//! kernel's implementation of the same object model (the differential test
//! in `broker`), and so an ntsync backend can be added later behind the
//! engine's trait. Every object is a descriptor the driver hands out;
//! nothing here touches guest memory.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Duration;

const MAGIC: u64 = b'N' as u64;
const IOC_WRITE: u64 = 1;
const IOC_READ: u64 = 2;

const fn ioc(dir: u64, nr: u64, size: u64) -> u64 {
    dir << 30 | size << 16 | MAGIC << 8 | nr
}

const SEM_ARGS: u64 = 8;
const MUTEX_ARGS: u64 = 8;
const EVENT_ARGS: u64 = 8;
const WAIT_ARGS: u64 = 40;

const CREATE_SEM: u64 = ioc(IOC_WRITE, 0x80, SEM_ARGS);
const SEM_RELEASE: u64 = ioc(IOC_READ | IOC_WRITE, 0x81, 4);
const WAIT_ANY: u64 = ioc(IOC_READ | IOC_WRITE, 0x82, WAIT_ARGS);
const WAIT_ALL: u64 = ioc(IOC_READ | IOC_WRITE, 0x83, WAIT_ARGS);
const CREATE_MUTEX: u64 = ioc(IOC_WRITE, 0x84, MUTEX_ARGS);
const MUTEX_UNLOCK: u64 = ioc(IOC_READ | IOC_WRITE, 0x85, MUTEX_ARGS);
const MUTEX_KILL: u64 = ioc(IOC_WRITE, 0x86, 4);
const CREATE_EVENT: u64 = ioc(IOC_WRITE, 0x87, EVENT_ARGS);
const EVENT_SET: u64 = ioc(IOC_READ, 0x88, 4);
const EVENT_RESET: u64 = ioc(IOC_READ, 0x89, 4);
const EVENT_PULSE: u64 = ioc(IOC_READ, 0x8a, 4);
const SEM_READ: u64 = ioc(IOC_READ, 0x8b, SEM_ARGS);
const MUTEX_READ: u64 = ioc(IOC_READ, 0x8c, MUTEX_ARGS);
const EVENT_READ: u64 = ioc(IOC_READ, 0x8d, EVENT_ARGS);

/// `NTSYNC_WAIT_REALTIME`.
const WAIT_REALTIME: u32 = 1;
/// `NTSYNC_MAX_WAIT_COUNT`.
pub const MAX_WAIT_COUNT: usize = 64;

const CLOCK_REALTIME: i32 = 0;
const CLOCK_MONOTONIC: i32 = 1;

/// The errors the driver reports, by name.
pub const EPERM: i32 = 1;
pub const EINVAL: i32 = 22;
pub const EOVERFLOW: i32 = 75;
pub const ETIMEDOUT: i32 = 110;
pub const EOWNERDEAD: i32 = 130;

unsafe extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
    fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
}

#[repr(C)]
#[derive(Default)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

#[repr(C)]
#[derive(Default)]
struct WaitArgs {
    timeout: u64,
    objs: u64,
    count: u32,
    index: u32,
    flags: u32,
    owner: u32,
    alert: u32,
    pad: u32,
}

/// `clock` now, in nanoseconds.
fn now_ns(clock: i32) -> u64 {
    let mut ts = Timespec::default();
    // SAFETY: `ts` is a valid, writable timespec; clock_gettime only writes it.
    unsafe { clock_gettime(clock, &mut ts) };
    ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
}

/// Issue `request` on `fd` with a pointer argument; `Err` carries errno.
fn ioctl_ptr<T>(fd: i32, request: u64, arg: &mut T) -> io::Result<i32> {
    // SAFETY: `request` is one of the driver's ioctls whose argument is a
    // pointer to `T` (the layouts above match <linux/ntsync.h>); `arg` is a
    // valid, writable `T` for the duration of the call.
    let r = unsafe { ioctl(fd, request, arg as *mut T) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

/// The device.
#[derive(Debug)]
pub struct NtSync {
    dev: File,
}

/// One driver object (semaphore, mutex or event).
#[derive(Debug)]
pub struct NtSyncObj {
    fd: OwnedFd,
}

/// When a wait gives up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitTimeout {
    Infinite,
    /// From now, on the monotonic clock.
    Relative(Duration),
    /// System time, in nanoseconds since the Unix epoch.
    AbsoluteRealtime(u64),
}

impl NtSync {
    /// Open `/dev/ntsync`; `None` if the device is missing or unusable.
    pub fn open() -> Option<NtSync> {
        File::options().read(true).write(true).open("/dev/ntsync").ok().map(|dev| NtSync { dev })
    }

    fn create<T>(&self, request: u64, mut args: T) -> io::Result<NtSyncObj> {
        let fd = ioctl_ptr(self.dev.as_raw_fd(), request, &mut args)?;
        // SAFETY: the create ioctls return a new descriptor that nothing
        // else owns.
        Ok(NtSyncObj { fd: unsafe { OwnedFd::from_raw_fd(fd) } })
    }

    pub fn create_sem(&self, count: u32, max: u32) -> io::Result<NtSyncObj> {
        self.create(CREATE_SEM, [count, max])
    }

    pub fn create_mutex(&self, owner: u32, count: u32) -> io::Result<NtSyncObj> {
        self.create(CREATE_MUTEX, [owner, count])
    }

    pub fn create_event(&self, manual: bool, signaled: bool) -> io::Result<NtSyncObj> {
        self.create(CREATE_EVENT, [manual as u32, signaled as u32])
    }

    /// Wait for one (`all` false) or all of `objs` on behalf of `owner`.
    /// Returns the index; an abandoned mutex is `Err(EOWNERDEAD)` with the
    /// index in the `Ok` of the pair.
    pub fn wait(&self, objs: &[&NtSyncObj], all: bool, owner: u32, timeout: WaitTimeout) -> (io::Result<()>, u32) {
        let fds: Vec<u32> = objs.iter().map(|o| o.fd.as_raw_fd() as u32).collect();
        let (timeout, flags) = match timeout {
            WaitTimeout::Infinite => (u64::MAX, 0),
            WaitTimeout::Relative(d) => {
                (now_ns(CLOCK_MONOTONIC).saturating_add(d.as_nanos().min(u64::MAX as u128) as u64), 0)
            }
            WaitTimeout::AbsoluteRealtime(ns) => (ns, WAIT_REALTIME),
        };
        let mut args = WaitArgs {
            timeout,
            objs: fds.as_ptr() as u64,
            count: fds.len() as u32,
            flags,
            owner,
            ..WaitArgs::default()
        };
        let r = ioctl_ptr(self.dev.as_raw_fd(), if all { WAIT_ALL } else { WAIT_ANY }, &mut args);
        (r.map(|_| ()), args.index)
    }
}

/// The system time in nanoseconds since the Unix epoch, as
/// [`WaitTimeout::AbsoluteRealtime`] measures it.
pub fn realtime_now_ns() -> u64 {
    now_ns(CLOCK_REALTIME)
}

impl NtSyncObj {
    fn op<T>(&self, request: u64, mut arg: T) -> io::Result<T> {
        ioctl_ptr(self.fd.as_raw_fd(), request, &mut arg).map(|_| arg)
    }

    /// Returns the previous count.
    pub fn sem_release(&self, count: u32) -> io::Result<u32> {
        self.op(SEM_RELEASE, count)
    }

    /// Returns the previous recursion count.
    pub fn mutex_unlock(&self, owner: u32) -> io::Result<u32> {
        self.op(MUTEX_UNLOCK, [owner, 0]).map(|a| a[1])
    }

    pub fn mutex_kill(&self, owner: u32) -> io::Result<()> {
        self.op(MUTEX_KILL, owner).map(|_| ())
    }

    /// Return the previous state.
    pub fn event_set(&self) -> io::Result<bool> {
        self.op(EVENT_SET, 0u32).map(|p| p != 0)
    }

    pub fn event_reset(&self) -> io::Result<bool> {
        self.op(EVENT_RESET, 0u32).map(|p| p != 0)
    }

    pub fn event_pulse(&self) -> io::Result<bool> {
        self.op(EVENT_PULSE, 0u32).map(|p| p != 0)
    }

    /// `(count, max)`.
    pub fn sem_read(&self) -> io::Result<(u32, u32)> {
        self.op(SEM_READ, [0u32; 2]).map(|a| (a[0], a[1]))
    }

    /// `(owner, count, abandoned)`: the driver reports an abandoned mutex
    /// as `EOWNERDEAD`, with the fields filled in.
    pub fn mutex_read(&self) -> io::Result<(u32, u32, bool)> {
        let mut a = [0u32; 2];
        match ioctl_ptr(self.fd.as_raw_fd(), MUTEX_READ, &mut a) {
            Ok(_) => Ok((a[0], a[1], false)),
            Err(e) if e.raw_os_error() == Some(EOWNERDEAD) => Ok((a[0], a[1], true)),
            Err(e) => Err(e),
        }
    }

    /// `(manual, signaled)`.
    pub fn event_read(&self) -> io::Result<(bool, bool)> {
        self.op(EVENT_READ, [0u32; 2]).map(|a| (a[0] != 0, a[1] != 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_behave_when_the_device_exists() {
        let Some(nt) = NtSync::open() else { return };
        let s = nt.create_sem(1, 2).unwrap();
        assert_eq!(s.sem_release(1).unwrap(), 1);
        assert_eq!(s.sem_release(1).unwrap_err().raw_os_error(), Some(EOVERFLOW));
        assert_eq!(s.sem_read().unwrap(), (2, 2));
        let m = nt.create_mutex(5, 1).unwrap();
        assert_eq!(m.mutex_unlock(6).unwrap_err().raw_os_error(), Some(EPERM));
        m.mutex_kill(5).unwrap();
        assert_eq!(m.mutex_read().unwrap(), (0, 0, true));
        let (r, i) = nt.wait(&[&s, &m], false, 7, WaitTimeout::Relative(Duration::ZERO));
        assert_eq!((r.is_ok(), i), (true, 0));
        let (r, i) = nt.wait(&[&m], false, 7, WaitTimeout::Relative(Duration::ZERO));
        assert_eq!((r.unwrap_err().raw_os_error(), i), (Some(EOWNERDEAD), 0));
        let e = nt.create_event(false, false).unwrap();
        let (r, _) = nt.wait(&[&e], false, 7, WaitTimeout::Relative(Duration::from_millis(1)));
        assert_eq!(r.unwrap_err().raw_os_error(), Some(ETIMEDOUT));
        assert!(!e.event_set().unwrap());
        assert_eq!(e.event_read().unwrap(), (false, true));
    }
}
