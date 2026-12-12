//! Per-thread CPU state: the GS base (the guest TEB) and the host thread id.
//!
//! On x86-64 Linux, glibc and Rust use FS for thread-local storage and leave
//! GS alone, so pointing GS at a TEB cannot disturb host code.

use std::io;
use std::num::NonZeroU64;

/// `arch_prctl` codes (`<asm/prctl.h>`). `rustix` 1.1.6 has no
/// `arch_prctl` for GS (only `runtime::set_fs`, for libc-free processes) and
/// `libc` 0.2.191 does not name these codes, so the two GS calls stay raw
/// `libc::syscall`s (D724).
const ARCH_SET_GS: libc::c_long = 0x1001;
const ARCH_GET_GS: libc::c_long = 0x1004;

/// Set this thread's GS base to `addr` (`arch_prctl(ARCH_SET_GS)`). Guest
/// code then reads its TEB at `gs:[0x30]`.
pub fn set_gs_base(addr: u64) -> io::Result<()> {
    // SAFETY: ARCH_SET_GS only changes this thread's GS base register, which
    // no host code uses.
    let r = unsafe { libc::syscall(libc::SYS_arch_prctl, ARCH_SET_GS, addr) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// This thread's GS base (`arch_prctl(ARCH_GET_GS)`).
pub fn gs_base() -> io::Result<u64> {
    let mut out = 0u64;
    let p: *mut u64 = &mut out;
    // SAFETY: ARCH_GET_GS writes 8 bytes to `p`, which points to `out`.
    let r = unsafe { libc::syscall(libc::SYS_arch_prctl, ARCH_GET_GS, p) };
    if r != 0 { Err(io::Error::last_os_error()) } else { Ok(out) }
}

/// The host thread id (`gettid`).
pub fn gettid() -> u32 {
    rustix::thread::gettid().as_raw_nonzero().get() as u32
}

/// The `comm` of host thread `tid` of this process, as `ps` and `/proc`
/// show it (D827): `name`'s first 15 bytes, cut at a character boundary,
/// with control characters as `?`. A diagnostic only: nothing in the guest
/// reads it. Errors are ignored (a thread that already ended).
pub fn set_host_name(tid: u32, name: &str) {
    let clean: String = name.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
    let mut end = clean.len().min(15);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    let _ = std::fs::write(format!("/proc/self/task/{tid}/comm"), &clean.as_bytes()[..end]);
}

/// [`gettid`], asked once per thread (D600): for a diagnostic that names a
/// lock's holder at every acquisition. A thread forked without an exec
/// would answer its parent's id, which only misnames such a holder.
pub fn gettid_cached() -> u32 {
    thread_local! {
        static TID: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    TID.with(|t| match t.get() {
        0 => {
            let tid = gettid();
            t.set(tid);
            tid
        }
        tid => tid,
    })
}

// ------------------------------------------------------------ write barrier

/// `FlushProcessWriteBuffers` (D832): every thread of the process passes a
/// full memory barrier before this returns. `membarrier`'s private
/// expedited command interrupts the CPUs running the process's threads
/// (registered at the first call); where the kernel lacks it, the global
/// command, which waits for every CPU to pass a scheduling point (slower,
/// as strong); with neither, a fence on the calling thread only.
pub fn flush_process_write_buffers() {
    use rustix::thread::{MembarrierCommand as Cmd, membarrier};
    static PRIVATE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let private = *PRIVATE.get_or_init(|| membarrier(Cmd::RegisterPrivateExpedited).is_ok());
    if private && membarrier(Cmd::PrivateExpedited).is_ok() {
        return;
    }
    if membarrier(Cmd::Global).is_err() {
        std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    }
}

// ------------------------------------------------------------ timer slack

/// The timer slack every guest thread should run with, in nanoseconds
/// (D391): 0 for the host's default (50 µs unless the host changed it,
/// see `HOST_SLACK_NS`), else that slack.
static TIMER_SLACK_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// The slack this thread last applied; `u64::MAX` until it applied one,
    /// so a thread that inherited another slack from its creator applies
    /// the process's on its first check.
    static APPLIED_SLACK: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
}

/// The host's default slack, read before the process first asked for
/// another; 0 until then. A thread's own default is its creator's slack
/// when it was created, so a thread created while 1 ns was wanted would
/// keep 1 ns after `prctl(PR_SET_TIMERSLACK, 0)`: going back to the
/// default sets this value instead (D391).
static HOST_SLACK_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Set the timer slack guest threads run with (D391); 0 restores the
/// host's default. Each thread applies it at its next
/// [`apply_timer_slack`].
pub fn set_process_timer_slack(ns: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    // Before the first request no thread's slack was changed, so the
    // caller's is the host's default.
    if ns != 0
        && HOST_SLACK_NS.load(Relaxed) == 0
        && let Ok(host) = timer_slack()
    {
        let _ = HOST_SLACK_NS.compare_exchange(0, host, Relaxed, Relaxed);
    }
    TIMER_SLACK_NS.store(ns, Relaxed);
}

/// The process's wanted timer slack (0: the host's default).
pub fn process_timer_slack() -> u64 {
    TIMER_SLACK_NS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Bring the calling thread's timer slack to the process's (D391): one
/// relaxed load and a thread-local compare, and a `prctl` only when the
/// wanted slack changed since this thread last applied it. Called where a
/// guest thread may block with a deadline.
#[inline]
pub fn apply_timer_slack() {
    let want = TIMER_SLACK_NS.load(std::sync::atomic::Ordering::Relaxed);
    APPLIED_SLACK.with(|applied| {
        if applied.get() == want {
            return;
        }
        // The default is the recorded host slack, not the thread's own
        // default, which it may have inherited from a 1 ns creator.
        let slack = if want == 0 { HOST_SLACK_NS.load(std::sync::atomic::Ordering::Relaxed) } else { want };
        if set_timer_slack(slack).is_ok() {
            applied.set(want);
        }
    });
}

/// `prctl(PR_SET_TIMERSLACK, ns)` for the calling thread; 0 resets it to
/// the thread's default slack.
fn set_timer_slack(ns: u64) -> io::Result<()> {
    Ok(rustix::thread::set_current_timer_slack(NonZeroU64::new(ns))?)
}

/// The calling thread's timer slack in nanoseconds
/// (`prctl(PR_GET_TIMERSLACK)`).
pub fn timer_slack() -> io::Result<u64> {
    Ok(rustix::thread::current_timer_slack()?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_host_name_is_cut_to_fifteen_bytes() {
        std::thread::spawn(|| {
            let tid = super::gettid();
            super::set_host_name(tid, "dxvk-submit\u{e9}\u{e9}\u{e9}xyz");
            let comm = std::fs::read_to_string(format!("/proc/self/task/{tid}/comm")).unwrap();
            assert_eq!(comm.trim_end(), "dxvk-submit\u{e9}\u{e9}");
        })
        .join()
        .unwrap();
    }

    use super::*;

    #[test]
    fn timer_slack_follows_the_process_setting_per_thread() {
        // A fresh thread: no other test sees its slack. The process-wide
        // value is restored before the thread ends.
        std::thread::spawn(|| {
            let default = timer_slack().unwrap();
            // A thread that inherited another slack applies the process's
            // (here: the default) on its first check.
            set_timer_slack(7).unwrap();
            apply_timer_slack();
            assert_eq!(timer_slack().unwrap(), default);
            set_process_timer_slack(1);
            apply_timer_slack();
            assert_eq!(timer_slack().unwrap(), 1);
            // Unchanged: no prctl, the slack stays.
            apply_timer_slack();
            assert_eq!(timer_slack().unwrap(), 1);
            // A thread created now inherits 1 ns as its own default; the
            // release still brings it back to the host's.
            std::thread::spawn(move || {
                assert_eq!(timer_slack().unwrap(), 1);
                set_process_timer_slack(0);
                apply_timer_slack();
                assert_eq!(timer_slack().unwrap(), default);
            })
            .join()
            .unwrap();
            set_process_timer_slack(0);
            apply_timer_slack();
            assert_eq!(timer_slack().unwrap(), default);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_process_write_barrier_returns_and_is_quick_after_the_first() {
        flush_process_write_buffers();
        let t = std::time::Instant::now();
        for _ in 0..10 {
            flush_process_write_buffers();
        }
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
    }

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
