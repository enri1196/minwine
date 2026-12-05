//! Futexes: process-private ones (M6, D73), the word each guest thread parks
//! on in `NtWaitForAlertByThreadId`, kept in host memory; and shared ones on
//! family memory (M9 Task 13, D272).

use std::sync::atomic::AtomicU32;
use std::time::Duration;

use rustix::io::Errno;
use rustix::thread::futex::{self, Flags, Timespec};

fn timespec(d: Duration) -> Timespec {
    Timespec { tv_sec: d.as_secs().min(i64::MAX as u64) as i64, tv_nsec: d.subsec_nanos() as i64 }
}

/// Sleep while `word` holds `expected`, at most `timeout` (relative).
/// Returns false only if the timeout passed; true on a wake, a changed
/// value or a signal, after which the caller re-reads the word.
pub fn wait(word: &AtomicU32, expected: u32, timeout: Option<Duration>) -> bool {
    let ts = timeout.map(timespec);
    futex::wait(word, Flags::PRIVATE, expected, ts.as_ref()) != Err(Errno::TIMEDOUT)
}

/// As [`wait`], on a word that may be in memory shared with other processes
/// (D272): the futex is keyed by the page, not by this process.
pub fn wait_shared(word: &AtomicU32, expected: u32, timeout: Option<Duration>) -> bool {
    let ts = timeout.map(timespec);
    futex::wait(word, Flags::empty(), expected, ts.as_ref()) != Err(Errno::TIMEDOUT)
}

/// Wake up to `n` threads of any process sleeping on the shared `word`.
pub fn wake_shared(word: &AtomicU32, n: u32) -> u32 {
    futex::wake(word, Flags::empty(), n.min(i32::MAX as u32)).map_or(0, |woke| woke as u32)
}

/// Wake up to `n` threads sleeping on `word`. Returns how many woke.
pub fn wake(word: &AtomicU32, n: u32) -> u32 {
    futex::wake(word, Flags::PRIVATE, n.min(i32::MAX as u32)).map_or(0, |woke| woke as u32)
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
