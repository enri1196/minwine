//! Per-thread CPU state: the GS base (the guest TEB) and the host thread id.
//!
//! On x86-64 Linux, glibc and Rust use FS for thread-local storage and leave
//! GS alone, so pointing GS at a TEB cannot disturb host code.

use std::io;

const SYS_ARCH_PRCTL: i64 = 158;
const SYS_GETTID: i64 = 186;
const ARCH_SET_GS: i64 = 0x1001;
const ARCH_GET_GS: i64 = 0x1004;

unsafe extern "C" {
    fn syscall(nr: i64, ...) -> i64;
}

/// Set this thread's GS base to `addr` (`arch_prctl(ARCH_SET_GS)`). Guest
/// code then reads its TEB at `gs:[0x30]`.
pub fn set_gs_base(addr: u64) -> io::Result<()> {
    // SAFETY: ARCH_SET_GS only changes this thread's GS base register, which
    // no host code uses.
    let r = unsafe { syscall(SYS_ARCH_PRCTL, ARCH_SET_GS, addr) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// This thread's GS base (`arch_prctl(ARCH_GET_GS)`).
pub fn gs_base() -> io::Result<u64> {
    let mut out = 0u64;
    let p: *mut u64 = &mut out;
    // SAFETY: ARCH_GET_GS writes 8 bytes to `p`, which points to `out`.
    let r = unsafe { syscall(SYS_ARCH_PRCTL, ARCH_GET_GS, p) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(out) }
}

/// The host thread id (`gettid`).
pub fn gettid() -> u32 {
    // SAFETY: gettid takes no arguments and cannot fail.
    let tid = unsafe { syscall(SYS_GETTID) };
    tid as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gs_base_round_trips_per_thread() {
        // Run on a fresh thread so no other test sees the change.
        std::thread::spawn(|| {
            set_gs_base(0x1234_5000).unwrap();
            assert_eq!(gs_base().unwrap(), 0x1234_5000);
        })
        .join()
        .unwrap();
        assert_ne!(gettid(), 0);
    }
}
