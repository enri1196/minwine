//! `sys::supervise` (D841), in a process of its own (`harness = false`):
//! the supervisor becomes a child subreaper and reaps any child, which
//! would take other tests' children.

use std::os::unix::process::CommandExt;
use std::time::{Duration, Instant};

use sys::supervise::{Ending, Role, fork_root};

/// Supervise `/bin/sh -c script`, counting a child as a guest when `guest`
/// says so; how the root ended and how long the wait took.
fn supervise(script: &str, guest: impl Fn(i32) -> bool) -> (Ending, Duration) {
    let start = Instant::now();
    match fork_root().expect("fork") {
        Role::Root => {
            let e = std::process::Command::new("/bin/sh").args(["-c", script]).exec();
            eprintln!("exec: {e}");
            std::process::exit(127)
        }
        Role::Supervisor(s) => (s.wait(guest), start.elapsed()),
    }
}

fn main() {
    // The root's exit code.
    let (e, _) = supervise("exit 7", |_| false);
    assert_eq!(e, Ending::Code(7));

    // A descendant left behind by the root is waited for when it counts as
    // a guest: it was reparented to the supervisor. (Every child counts:
    // until its `execve` the shell's child is a copy of the shell.)
    let (e, t) = supervise("sleep 0.6 & exit 3", |_| true);
    assert_eq!(e, Ending::Code(3));
    assert!(t >= Duration::from_millis(500), "waited for the orphan: {t:?}");

    // One that does not count is not waited for.
    let (e, t) = supervise("sleep 2 & exit 4", |_| false);
    assert_eq!(e, Ending::Code(4));
    assert!(t < Duration::from_millis(1500), "did not wait: {t:?}");

    // A signal that ends the root is how the run ended.
    let (e, _) = supervise("kill -TERM $$", |_| false);
    assert_eq!(e, Ending::Signal(libc::SIGTERM));

    // A signal sent to the supervisor alone is passed to the root. (Its
    // `sleep`, a non-guest here, is left to end on its own.)
    let (e, t) = supervise("kill -TERM $PPID; sleep 5", |_| false);
    assert_eq!(e, Ending::Signal(libc::SIGTERM));
    assert!(t < Duration::from_secs(4), "the root got the signal: {t:?}");

    println!("supervise: ok");
}
