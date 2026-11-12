//! Futexes: process-private ones (M6, D73), the word each guest thread parks
//! on in `NtWaitForAlertByThreadId`, kept in host memory; and shared ones on
//! family memory (M9 Task 13, D272).

use std::sync::atomic::AtomicU32;
use std::time::Duration;

const SYS_FUTEX: i64 = 202;
const FUTEX_WAIT_PRIVATE: i64 = 128;
const FUTEX_WAKE_PRIVATE: i64 = 129;
const FUTEX_WAIT: i64 = 0;
const FUTEX_WAKE: i64 = 1;
const ETIMEDOUT: i32 = 110;

unsafe extern "C" {
    fn syscall(nr: i64, ...) -> i64;
}

#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}

/// Sleep while `word` holds `expected`, at most `timeout` (relative).
/// Returns false only if the timeout passed; true on a wake, a changed
/// value or a signal, after which the caller re-reads the word.
pub fn wait(word: &AtomicU32, expected: u32, timeout: Option<Duration>) -> bool {
    let ts = timeout.map(|d| Timespec { sec: d.as_secs().min(i64::MAX as u64) as i64, nsec: d.subsec_nanos() as i64 });
    let tp = ts.as_ref().map_or(core::ptr::null(), |t| t as *const Timespec);
    // SAFETY: `word` is a live, aligned 32-bit word of this process;
    // FUTEX_WAIT only reads it and sleeps, and `tp` is NULL or points to a
    // timespec that outlives the call.
    let r = unsafe { syscall(SYS_FUTEX, word.as_ptr(), FUTEX_WAIT_PRIVATE, expected as i64, tp, 0u64, 0u32) };
    !(r != 0 && std::io::Error::last_os_error().raw_os_error() == Some(ETIMEDOUT))
}

/// As [`wait`], on a word that may be in memory shared with other processes
/// (D272): the futex is keyed by the page, not by this process.
pub fn wait_shared(word: &AtomicU32, expected: u32, timeout: Option<Duration>) -> bool {
    let ts = timeout.map(|d| Timespec { sec: d.as_secs().min(i64::MAX as u64) as i64, nsec: d.subsec_nanos() as i64 });
    let tp = ts.as_ref().map_or(core::ptr::null(), |t| t as *const Timespec);
    // SAFETY: as in `wait`; FUTEX_WAIT without the private flag only reads
    // the word and sleeps.
    let r = unsafe { syscall(SYS_FUTEX, word.as_ptr(), FUTEX_WAIT, expected as i64, tp, 0u64, 0u32) };
    !(r != 0 && std::io::Error::last_os_error().raw_os_error() == Some(ETIMEDOUT))
}

/// Wake up to `n` threads of any process sleeping on the shared `word`.
pub fn wake_shared(word: &AtomicU32, n: u32) -> u32 {
    // SAFETY: `word` is a live, aligned 32-bit word; FUTEX_WAKE only wakes
    // waiters and touches no memory.
    let r = unsafe { syscall(SYS_FUTEX, word.as_ptr(), FUTEX_WAKE, n.min(i32::MAX as u32) as i64) };
    r.max(0) as u32
}

/// Wake up to `n` threads sleeping on `word`. Returns how many woke.
pub fn wake(word: &AtomicU32, n: u32) -> u32 {
    // SAFETY: `word` is a live, aligned 32-bit word; FUTEX_WAKE only wakes
    // waiters and touches no memory.
    let r = unsafe { syscall(SYS_FUTEX, word.as_ptr(), FUTEX_WAKE_PRIVATE, n.min(i32::MAX as u32) as i64) };
    r.max(0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    #[test]
    fn waits_time_out_and_wake() {
        let w = Arc::new(AtomicU32::new(0));
        let t = Instant::now();
        assert!(!wait(&w, 0, Some(Duration::from_millis(20))));
        assert!(t.elapsed() >= Duration::from_millis(20));
        assert!(wait(&w, 1, None), "a value that differs returns at once");
        let w2 = w.clone();
        let sleeper = std::thread::spawn(move || {
            while w2.load(Ordering::Acquire) == 0 {
                wait(&w2, 0, Some(Duration::from_secs(5)));
            }
        });
        std::thread::sleep(Duration::from_millis(10));
        w.store(1, Ordering::Release);
        wake(&w, 1);
        sleeper.join().unwrap();
    }
}
