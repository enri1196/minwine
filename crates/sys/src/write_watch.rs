//! Write watches (M9 Task 52, D729, D730): which guest pages were written
//! since a range was last reset, for `MEM_WRITE_WATCH` regions.
//!
//! One userfaultfd per process, opened `UFFD_USER_MODE_ONLY | O_CLOEXEC`
//! (an unprivileged process may open it while `vm.unprivileged_userfaultfd`
//! is 0) with `UFFD_FEATURE_WP_ASYNC | UFFD_FEATURE_WP_UNPOPULATED`. A
//! watched range is registered in write-protect mode and write-protected
//! whole; in async mode the kernel resolves each first write itself, by
//! guest code or by the kernel on the process's behalf, and the page then
//! reads as written. `PAGEMAP_SCAN` on `/proc/self/pagemap` lists the
//! written pages (`PAGE_IS_WRITTEN`) and, with `PM_SCAN_WP_MATCHING`,
//! write-protects them again in the same call. No fault reaches this
//! process: there is no handler and no signal.
//!
//! The host facts this relies on are `docs/m9-evidence/task52-host-probe/`'s:
//! a range must be write-protected before it reads as unwritten; decommit's
//! `MADV_DONTNEED` drops the markers, so a decommitted range is
//! write-protected again ([`WriteWatch::protect`]); a scan returning more
//! than 512 regions may report a `walk_end` before the end of its last
//! region, so a scan resumes at the larger of the two; `max_pages` limits
//! what a scan returns and what it resets.
//!
//! Every operation is confined to owned guest mappings (the ranges
//! [`crate::mm`] mapped), under the same ownership lease as `mprotect`, so a
//! range cannot be unmapped or reused by the host while it is registered,
//! protected or scanned.
//!
//! The kernel interfaces: <https://docs.kernel.org/admin-guide/mm/userfaultfd.html>
//! and <https://docs.kernel.org/admin-guide/mm/pagemap.html>; the structure
//! layouts are `linux/userfaultfd.h`'s and `linux/fs.h`'s, size-checked
//! below.

use std::fmt;
use std::io;
use std::os::fd::{AsFd, OwnedFd};

use rustix::fs::{Mode, OFlags};
use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, opcode};
use rustix::mm::UserfaultfdFlags;

use crate::mm;

const PAGE: u64 = 0x1000;

/// `UFFD_USER_MODE_ONLY`: faults from kernel mode are not delivered to the
/// descriptor. In async write-protect mode the kernel resolves them itself,
/// so kernel writes are still recorded (host probe `kio-*`).
const UFFD_USER_MODE_ONLY: u32 = 1;
const UFFD_API: u64 = 0xAA;
const UFFD_FEATURE_WP_UNPOPULATED: u64 = 1 << 13;
const UFFD_FEATURE_WP_ASYNC: u64 = 1 << 15;
const UFFDIO_REGISTER_MODE_WP: u64 = 1 << 1;
const UFFDIO_WRITEPROTECT_MODE_WP: u64 = 1 << 0;
/// The bit of `uffdio_register.ioctls` for `UFFDIO_WRITEPROTECT`.
const UFFDIO_WRITEPROTECT_BIT: u64 = 1 << 0x06;

const PM_SCAN_WP_MATCHING: u64 = 1 << 0;
const PM_SCAN_CHECK_WPASYNC: u64 = 1 << 1;
const PAGE_IS_WRITTEN: u64 = 1 << 1;

/// `struct uffdio_range`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct UffdioRange {
    start: u64,
    len: u64,
}

/// `struct uffdio_api`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct UffdioApi {
    api: u64,
    features: u64,
    ioctls: u64,
}

/// `struct uffdio_register`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct UffdioRegister {
    range: UffdioRange,
    mode: u64,
    ioctls: u64,
}

/// `struct uffdio_writeprotect`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct UffdioWriteprotect {
    range: UffdioRange,
    mode: u64,
}

/// `struct page_region`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct PageRegion {
    start: u64,
    end: u64,
    categories: u64,
}

/// `struct pm_scan_arg`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct PmScanArg {
    size: u64,
    flags: u64,
    start: u64,
    end: u64,
    walk_end: u64,
    vec: u64,
    vec_len: u64,
    max_pages: u64,
    category_inverted: u64,
    category_mask: u64,
    category_anyof_mask: u64,
    return_mask: u64,
}

// The UAPI sizes (checked against linux-api-headers 7.1 on the probe host).
const _: () = assert!(size_of::<UffdioRange>() == 16);
const _: () = assert!(size_of::<UffdioApi>() == 24);
const _: () = assert!(size_of::<UffdioRegister>() == 32);
const _: () = assert!(size_of::<UffdioWriteprotect>() == 24);
const _: () = assert!(size_of::<PageRegion>() == 24);
const _: () = assert!(size_of::<PmScanArg>() == 96);

/// `UFFDIO` and `PAGEMAP_IOCTL_MAGIC` (`'f'`).
const UFFDIO: u8 = 0xAA;
const PAGEMAP_MAGIC: u8 = b'f';
const UFFDIO_API_OP: Opcode = opcode::read_write::<UffdioApi>(UFFDIO, 0x3F);
const UFFDIO_REGISTER_OP: Opcode = opcode::read_write::<UffdioRegister>(UFFDIO, 0x00);
const UFFDIO_UNREGISTER_OP: Opcode = opcode::read::<UffdioRange>(UFFDIO, 0x01);
const UFFDIO_WRITEPROTECT_OP: Opcode = opcode::read_write::<UffdioWriteprotect>(UFFDIO, 0x06);
const PAGEMAP_SCAN_OP: Opcode = opcode::read_write::<PmScanArg>(PAGEMAP_MAGIC, 16);

// The request numbers `linux/userfaultfd.h` and `linux/fs.h` give.
const _: () = assert!(UFFDIO_API_OP as u64 == 0xC018_AA3F);
const _: () = assert!(UFFDIO_REGISTER_OP as u64 == 0xC020_AA00);
const _: () = assert!(UFFDIO_UNREGISTER_OP as u64 == 0x8010_AA01);
const _: () = assert!(UFFDIO_WRITEPROTECT_OP as u64 == 0xC018_AA06);
const _: () = assert!(PAGEMAP_SCAN_OP as u64 == 0xC060_6610);

/// The regions one `PAGEMAP_SCAN` call may return: the kernel's bounce
/// buffer holds 512, so a larger vector saves no calls.
const SCAN_REGIONS: usize = 512;

/// An ioctl whose argument is one `T` the kernel reads and may update, and
/// whose result is the call's return value.
struct Call<'a, T, const OP: Opcode>(&'a mut T);

// SAFETY: `as_ptr` points at one live, exclusively borrowed `T`, the
// argument type of `OP` (each use pairs an opcode with its UAPI structure,
// size-checked above); the result is the raw return value.
unsafe impl<T, const OP: Opcode> Ioctl for Call<'_, T, OP> {
    type Output = IoctlOutput;
    const IS_MUTATING: bool = true;

    fn opcode(&self) -> Opcode {
        OP
    }

    fn as_ptr(&mut self) -> *mut core::ffi::c_void {
        std::ptr::from_mut::<T>(self.0).cast()
    }

    unsafe fn output_from_ptr(out: IoctlOutput, _: *mut core::ffi::c_void) -> rustix::io::Result<IoctlOutput> {
        Ok(out)
    }
}

/// The process's write-watch descriptors: the userfaultfd and
/// `/proc/self/pagemap`. Dropping it closes both; registered ranges then
/// stop being watched (their pages are left write-protected, which costs a
/// minor fault on the next write and nothing else).
pub struct WriteWatch {
    uffd: OwnedFd,
    pagemap: OwnedFd,
}

impl fmt::Debug for WriteWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WriteWatch").finish_non_exhaustive()
    }
}

/// What [`WriteWatch::open`] needs that this host does not give.
fn missing(what: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{what}: {e}"))
}

impl WriteWatch {
    /// Open the userfaultfd with the async write-protect features and
    /// `/proc/self/pagemap`. Fails with the host's error when either is
    /// refused or a feature is not granted (`EINVAL` from `UFFDIO_API`).
    pub fn open() -> io::Result<WriteWatch> {
        let flags = UserfaultfdFlags::CLOEXEC | UserfaultfdFlags::from_bits_retain(UFFD_USER_MODE_ONLY);
        // SAFETY: creating the descriptor changes nothing. What it can do
        // to memory is limited to what this module asks: write-protect
        // registration in async mode on owned guest ranges, which never
        // blocks a fault and never changes contents.
        let uffd = unsafe { rustix::mm::userfaultfd(flags) }
            .map_err(|e| missing("userfaultfd(UFFD_USER_MODE_ONLY | O_CLOEXEC)", e.into()))?;
        let wanted = UFFD_FEATURE_WP_ASYNC | UFFD_FEATURE_WP_UNPOPULATED;
        let mut api = UffdioApi { api: UFFD_API, features: wanted, ioctls: 0 };
        ioctl::<_, UFFDIO_API_OP>(&uffd, &mut api)
            .map_err(|e| missing("UFFDIO_API with WP_ASYNC and WP_UNPOPULATED", e))?;
        if api.features & wanted != wanted {
            return Err(missing("UFFDIO_API", io::Error::from_raw_os_error(rustix::io::Errno::INVAL.raw_os_error())));
        }
        let pagemap = rustix::fs::open("/proc/self/pagemap", OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())
            .map_err(|e| missing("/proc/self/pagemap", e.into()))?;
        Ok(WriteWatch { uffd, pagemap })
    }

    /// Register `addr..addr + len` (owned guest pages) in write-protect
    /// mode. The pages read as written until [`WriteWatch::protect`].
    pub fn register(&self, addr: u64, len: u64) -> io::Result<()> {
        let _owned = mm::owned_guest(addr, len)?;
        let mut r =
            UffdioRegister { range: UffdioRange { start: addr, len }, mode: UFFDIO_REGISTER_MODE_WP, ioctls: 0 };
        ioctl::<_, UFFDIO_REGISTER_OP>(&self.uffd, &mut r)?;
        if r.ioctls & UFFDIO_WRITEPROTECT_BIT == 0 {
            let _ = self.unregister_owned(addr, len);
            return Err(io::Error::other("UFFDIO_REGISTER did not offer UFFDIO_WRITEPROTECT"));
        }
        Ok(())
    }

    /// Unregister `addr..addr + len`.
    pub fn unregister(&self, addr: u64, len: u64) -> io::Result<()> {
        let _owned = mm::owned_guest(addr, len)?;
        self.unregister_owned(addr, len)
    }

    fn unregister_owned(&self, addr: u64, len: u64) -> io::Result<()> {
        let mut r = UffdioRange { start: addr, len };
        ioctl::<_, UFFDIO_UNREGISTER_OP>(&self.uffd, &mut r).map(drop)
    }

    /// Write-protect `addr..addr + len`, a registered range, whole: every
    /// page reads as unwritten, populated or not (`WP_UNPOPULATED` installs
    /// markers in empty page tables).
    pub fn protect(&self, addr: u64, len: u64) -> io::Result<()> {
        let _owned = mm::owned_guest(addr, len)?;
        let mut w = UffdioWriteprotect { range: UffdioRange { start: addr, len }, mode: UFFDIO_WRITEPROTECT_MODE_WP };
        ioctl::<_, UFFDIO_WRITEPROTECT_OP>(&self.uffd, &mut w).map(drop)
    }

    /// Append to `pages` the address of each written page of
    /// `addr..addr + len` (a registered range), ascending, at most
    /// `max_pages` of them (0: no limit). With `reset`, exactly the pages
    /// returned are write-protected again, in the same walk: a write racing
    /// the scan is either returned or left written, never lost.
    pub fn scan(&self, addr: u64, len: u64, max_pages: u64, reset: bool, pages: &mut Vec<u64>) -> io::Result<()> {
        let _owned = mm::owned_guest(addr, len)?;
        let end = addr + len;
        let mut regions = vec![PageRegion::default(); SCAN_REGIONS];
        let mut arg = PmScanArg {
            size: size_of::<PmScanArg>() as u64,
            flags: PM_SCAN_CHECK_WPASYNC | if reset { PM_SCAN_WP_MATCHING } else { 0 },
            start: addr,
            end,
            vec: regions.as_mut_ptr() as u64,
            vec_len: SCAN_REGIONS as u64,
            max_pages,
            category_mask: PAGE_IS_WRITTEN,
            return_mask: PAGE_IS_WRITTEN,
            ..PmScanArg::default()
        };
        let mut found = 0u64;
        loop {
            let n = ioctl::<_, PAGEMAP_SCAN_OP>(&self.pagemap, &mut arg)? as usize;
            let returned = &regions[..n.min(SCAN_REGIONS)];
            for r in returned {
                pages.extend((r.start..r.end).step_by(PAGE as usize));
                found += (r.end - r.start) / PAGE;
            }
            if arg.walk_end >= end || (max_pages != 0 && found >= max_pages) {
                return Ok(());
            }
            // `walk_end` can lie before the end of the last region returned
            // (more than 512 regions, host probe `walkend-*`): resume after
            // both, or pages would be returned twice.
            let next = returned.last().map_or(arg.walk_end, |r| r.end.max(arg.walk_end));
            if next <= arg.start {
                return Err(io::Error::other("PAGEMAP_SCAN made no progress"));
            }
            arg.start = next;
            if max_pages != 0 {
                arg.max_pages = max_pages - found;
            }
        }
    }

    /// Write-protect the written pages of `addr..addr + len` again, without
    /// listing them: [`WriteWatch::scan`] with reset, the result dropped.
    pub fn reset(&self, addr: u64, len: u64) -> io::Result<()> {
        self.scan(addr, len, 0, true, &mut Vec::new())
    }
}

/// `ioctl(fd, OP, arg)` with `arg` one `T`; the call's return value.
fn ioctl<T, const OP: Opcode>(fd: &impl AsFd, arg: &mut T) -> io::Result<IoctlOutput> {
    // SAFETY: `Call` passes a pointer to the live `T` that is `OP`'s
    // argument; the kernel writes at most that structure (and, for
    // `PAGEMAP_SCAN`, at most `vec_len` regions into the vector the caller
    // owns, which outlives the call).
    Ok(unsafe { rustix::ioctl::ioctl(fd, Call::<T, OP>(arg)) }?)
}

/// Whether this host gives write watches: the descriptors open with the
/// features granted, then close. For `minwine doctor`.
pub fn probe() -> io::Result<()> {
    WriteWatch::open().map(drop)
}

#[cfg(test)]
mod tests;
