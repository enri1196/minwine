//! Kernel facts for the host report (M9 Task 02, D216). `futex_waitv` has no
//! `rustix` wrapper, so its probe uses `libc`.
//!
//! The release string comes from procfs; it identifies the kernel but does not
//! prove a feature (D218). Features are probed separately.

use std::fs;
use std::io;

const ENOSYS: i32 = 38;

/// The running kernel's release string, for example `7.3.1-1-cachyos`.
pub fn release() -> io::Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/osrelease")?.trim().to_owned())
}

/// `Ok` if the kernel implements `futex_waitv`. The probe passes zero
/// waiters, which the kernel rejects with `EINVAL` once it recognises the
/// call; only `ENOSYS` means the call is absent.
pub fn futex_waitv_present() -> io::Result<()> {
    // SAFETY: with zero waiters the kernel returns before it reads any
    // pointer argument, so the null pointers are never dereferenced.
    let r = unsafe { libc::syscall(libc::SYS_futex_waitv, 0usize, 0u32, 0u32, 0usize, 0i32) };
    let err = io::Error::last_os_error();
    if r < 0 && err.raw_os_error() == Some(ENOSYS) {
        return Err(err);
    }
    Ok(())
}

/// Open `/dev/ntsync` read-write (close-on-exec) and close it again. This is
/// the optional differential-test reference of D219, never a runtime need.
pub fn ntsync_device() -> io::Result<()> {
    fs::OpenOptions::new().read(true).write(true).open("/dev/ntsync").map(drop)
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
            assert_eq!(e.raw_os_error(), Some(ENOSYS));
        }
    }
}
