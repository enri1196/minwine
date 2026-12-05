//! Kernel facts for the host report (M9 Task 02, D216), on `rustix` (D724).
//!
//! The release string comes from procfs; it identifies the kernel but does not
//! prove a feature (D218). Features are probed separately.

use std::fs;
use std::io;

use rustix::io::Errno;
use rustix::mm::{MapFlags, ProtFlags};

/// Check that the kernel honours `MAP_FIXED_NOREPLACE` (R11): a second mapping
/// over a live page must fail with `EEXIST`. Both mappings are removed again.
/// The guest range is not involved: this probe maps only its own pages.
/// Kernels that predate the flag (Linux 4.17) ignore unknown flags, so a
/// success there proves nothing.
pub fn mmap_fixed_noreplace_probe() -> io::Result<()> {
    const LEN: usize = 4096;
    // SAFETY: an anonymous private mapping with no address hint; the kernel picks
    // the address and nothing existing is replaced.
    let first = unsafe { rustix::mm::mmap_anonymous(std::ptr::null_mut(), LEN, ProtFlags::READ, MapFlags::PRIVATE) }?;
    // SAFETY: the same range as `first`, with MAP_FIXED_NOREPLACE. A conforming
    // kernel refuses it, so nothing mapped by `first` is replaced.
    let second = unsafe {
        rustix::mm::mmap_anonymous(first, LEN, ProtFlags::READ, MapFlags::PRIVATE | MapFlags::FIXED_NOREPLACE)
    };
    let outcome = match second {
        Err(Errno::EXIST) => Ok(()),
        Err(e) => Err(e.into()),
        Ok(second) => {
            // SAFETY: `second` is a new mapping this probe created; unmapping it
            // leaves `first` alone.
            let _ = unsafe { rustix::mm::munmap(second, LEN) };
            Err(io::Error::other("kernel accepted MAP_FIXED_NOREPLACE over a live mapping"))
        }
    };
    // SAFETY: `first` is the page this probe mapped above and has not been unmapped.
    let _ = unsafe { rustix::mm::munmap(first, LEN) };
    outcome
}

/// The running kernel's release string, for example `7.3.1-1-cachyos`.
pub fn release() -> io::Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/osrelease")?.trim().to_owned())
}

/// `Ok` if the kernel implements `futex_waitv`. The probe passes zero
/// waiters, which the kernel rejects with `EINVAL` once it recognises the
/// call; only `ENOSYS` means the call is absent.
pub fn futex_waitv_present() -> io::Result<()> {
    use rustix::thread::futex::{WaitvFlags, waitv};
    match waitv(&[], WaitvFlags::empty(), None, rustix::time::ClockId::Monotonic) {
        Err(Errno::NOSYS) => Err(Errno::NOSYS.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_string_starts_with_a_version() {
        let release = release().expect("procfs exposes the kernel release");
        assert!(release.chars().next().is_some_and(|c| c.is_ascii_digit()), "release {release:?}");
    }

    #[test]
    fn futex_waitv_probe_does_not_block_or_fail_on_a_supported_kernel() {
        // A kernel without futex_waitv reports ENOSYS; either answer is valid
        // here, and `platform` classifies the result.
        if let Err(e) = futex_waitv_present() {
            assert_eq!(e.raw_os_error(), Some(Errno::NOSYS.raw_os_error()));
        }
    }
}

#[cfg(test)]
mod mmap_tests {
    use super::*;

    #[test]
    fn map_fixed_noreplace_refuses_to_replace_a_live_mapping() {
        mmap_fixed_noreplace_probe().expect("MAP_FIXED_NOREPLACE returns EEXIST on Linux 4.17+");
    }
}
