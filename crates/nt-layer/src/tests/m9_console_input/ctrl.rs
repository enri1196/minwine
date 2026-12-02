//! M9 Task 40 slice 5 (D654): console control events over an owned PTY,
//! never the user's terminal: `GenerateConsoleCtrlEvent`'s groups and
//! errors, the Ctrl-C byte, the pending-events words, the registration of
//! `CtrlRoutine`, and `SIGINT`/`SIGHUP` in a subprocess. Each case names
//! the line of native run r1 (`docs/m9-evidence/task40-console-r1-windows/`)
//! it follows. The handler chain and the ignore flag are kernelbase's
//! (guest code); the runtime's thread per event is the runtime's tests'.

use std::process::{Command, Stdio};

use nt_types::console::{ctrl_event as ev, ctrl_op};

use super::*;
use crate::console::{Console, events};

const C: u32 = 1 << ev::C;
const BREAK: u32 = 1 << ev::BREAK;
const CLOSE: u32 = 1 << ev::CLOSE;

impl T {
    /// `GenerateConsoleCtrlEvent(event, group)`.
    fn generate(&mut self, event: u32, group: u32) -> NtStatus {
        let v = [event.to_le_bytes(), group.to_le_bytes()].concat();
        self.ci(Handle::NULL, ctrl_op::GENERATE, &v, 0)
    }

    /// The events pending for this process now, taken.
    fn pending(&self) -> u32 {
        self.b.console().unwrap().take_events(Duration::ZERO) & events::MASK
    }
}

/// Collect `c`'s events until all of `want` came, at most 10 s.
fn wait_events(c: &Console, want: u32) -> u32 {
    let mut got = 0;
    let t0 = Instant::now();
    while got & want != want && t0.elapsed() < Duration::from_secs(10) {
        got |= c.take_events(Duration::from_millis(100)) & events::MASK;
    }
    got
}

#[test]
fn generate_follows_r1() {
    let (mut t, _m) = with_console("ctrl-gen");
    // `gen-c-0`, `gen-break-0`: the caller's own chain runs.
    assert_eq!(t.generate(ev::C, 0), NtStatus::SUCCESS);
    assert_eq!(t.pending(), C);
    assert_eq!(t.generate(ev::BREAK, 0), NtStatus::SUCCESS);
    assert_eq!(t.pending(), BREAK);
    // `gen-c-self`, `gen-break-self`: the caller's id leads no group.
    let me = t.b.process_id() as u32;
    assert_eq!(t.generate(ev::C, me), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.generate(ev::BREAK, me), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.pending(), 0, "gen-c-self-calls n=0");
    // `gen-undefined`: 7; and the events no program generates.
    for e in [7, ev::CLOSE, ev::LOGOFF, ev::SHUTDOWN, u32::MAX] {
        assert_eq!(t.generate(e, 0), NtStatus::INVALID_PARAMETER, "{e}");
    }
    assert_eq!(t.pending(), 0, "gen-undefined-calls n=0");
    // Malformed input.
    for v in [&[0u8; 4][..], &[0u8; 12][..], &[][..]] {
        assert_eq!(t.ci(Handle::NULL, ctrl_op::GENERATE, v, 0), NtStatus::INVALID_PARAMETER);
    }
    // Without a console: 6 (r1 `nocons-gen-*`, D651 item 6).
    let mut n = T::new("ctrl-gen-none");
    assert_eq!(n.generate(ev::C, 0), NtStatus::INVALID_HANDLE);
}

#[test]
fn groups_reach_their_processes_only() {
    let (mut t, _m) = with_console("ctrl-groups");
    let console = t.b.console().unwrap().clone();
    assert_eq!(console.group(), 0, "the console's first process leads no group");
    let mut inherits = T::new("ctrl-groups-inherits");
    inherits.b.attach_existing_console(&console).unwrap();
    assert_eq!(inherits.b.console().unwrap().group(), 0, "its creator's group");
    // A CREATE_NEW_PROCESS_GROUP child: its own id names its group.
    let mut leader = T::new("ctrl-groups-leader");
    leader.b.attach_existing_console_in(&console, 0x2C).unwrap();
    assert_eq!(console.processes().0, 3);
    // Group 0: every attached process (`grand-nohandler-calls`).
    assert_eq!(t.generate(ev::C, 0), NtStatus::SUCCESS);
    assert_eq!((t.pending(), inherits.pending(), leader.pending()), (C, C, C));
    // `grand-group-gen-break`: only the group; the caller's chain does
    // not run (`grand-group-calls-break n=0`).
    assert_eq!(t.generate(ev::BREAK, 0x2C), NtStatus::SUCCESS);
    assert_eq!((t.pending(), inherits.pending(), leader.pending()), (0, 0, BREAK));
    // The leader to its own group: itself.
    assert_eq!(leader.generate(ev::C, 0x2C), NtStatus::SUCCESS);
    assert_eq!((t.pending(), leader.pending()), (0, C));
    // A group no attached process is in.
    assert_eq!(t.generate(ev::BREAK, 0x30), NtStatus::INVALID_PARAMETER);
    // A dead slot drops its events: raised, never taken, then the process
    // goes; its group is gone, and the slot's next holder starts clean.
    assert_eq!(t.generate(ev::BREAK, 0x2C), NtStatus::SUCCESS);
    drop(leader);
    assert_eq!(t.generate(ev::BREAK, 0x2C), NtStatus::INVALID_PARAMETER);
    let mut next = T::new("ctrl-groups-next");
    next.b.attach_existing_console_in(&console, 0x2C).unwrap();
    assert_eq!(next.pending(), 0);
    drop(next);
    // A process that died attached is pruned before an event is raised.
    let mut dead = std::process::Command::new("true").spawn().unwrap();
    let pid = dead.id();
    dead.wait().unwrap();
    console.list_for_test(0x40, pid, 1, 0x40);
    assert_eq!(t.generate(ev::BREAK, 0x40), NtStatus::INVALID_PARAMETER);
    assert_eq!(console.processes().0, 2);
}

#[test]
fn a_ctrl_c_byte_raises_the_event_in_every_attached_process() {
    let (mut t, mut master) = with_console("ctrl-byte");
    let mut other = T::new("ctrl-byte-other");
    other.b.attach_existing_console(t.b.console().unwrap()).unwrap();
    // `ctrl-term-c n=2`: with processed input, the byte is an event and
    // never a record.
    t.type_in(&mut master, b"x\x03");
    assert_eq!(t.count(STD_INPUT), Ok(2), "x's down and up");
    assert_eq!((t.pending(), other.pending()), (C, C));
    // `ctrl-proc-off n=1 \x03`, `proc-off-calls n=0`: a character, no event.
    t.set_in_mode(STD_INPUT, 0);
    t.type_in(&mut master, b"\x03");
    assert_eq!(t.count(STD_INPUT), Ok(4));
    assert_eq!((t.pending(), other.pending()), (0, 0));
}

#[test]
fn a_line_read_ctrl_c_ends_and_raises() {
    let (mut t, mut master) = with_console("ctrl-read-c");
    t.b.console().unwrap().take_input();
    let mut m2 = master.try_clone().unwrap();
    let typist = std::thread::spawn(move || {
        sleep(Duration::from_millis(150));
        m2.write_all(b"ab\x03").unwrap();
    });
    // `ctrl-read-c 1 995 n=0` and `read-c-calls n=2`: the read ends, and
    // the chain runs.
    let (s, d) = t.read_console(STD_INPUT, 64, false, &[], 0);
    typist.join().unwrap();
    assert_eq!((s, d.len()), (NtStatus(STATUS_READ_ABORTED), 0));
    assert_eq!(t.pending(), C);
    let _ = master.flush();
}

#[test]
fn the_watcher_reads_a_ctrl_c_while_nothing_reads() {
    // `ctrl-term-c`: the family child typed ^C while it read nothing.
    let (t, mut master) = with_console("ctrl-watch");
    let c = t.b.console().unwrap().clone();
    c.take_input();
    t.b.start_console_watcher().unwrap();
    master.write_all(b"\x03").unwrap();
    assert_eq!(wait_events(&c, C), C);
}

#[test]
fn the_routine_registers_and_wakes_the_watcher() {
    let (mut t, _m) = with_console("ctrl-register");
    let c = t.b.console().unwrap().clone();
    assert_eq!(c.routine(), 0);
    let entry = 0x7FF0_1234u64;
    assert_eq!(t.ci(Handle::NULL, ctrl_op::REGISTER_ROUTINE, &entry.to_le_bytes(), 0), NtStatus::SUCCESS);
    assert_eq!(c.routine(), entry);
    assert_eq!(c.take_events(Duration::ZERO), events::WAKE, "woken, no event");
    for v in [&0u64.to_le_bytes()[..], &[1u8, 2, 3, 4][..], &[][..]] {
        assert_eq!(t.ci(Handle::NULL, ctrl_op::REGISTER_ROUTINE, v, 0), NtStatus::INVALID_PARAMETER);
    }
    assert_eq!(c.routine(), entry);
    let mut n = T::new("ctrl-register-none");
    assert_eq!(n.ci(Handle::NULL, ctrl_op::REGISTER_ROUTINE, &entry.to_le_bytes(), 0), NtStatus::INVALID_HANDLE);
}

#[test]
fn a_waiting_watcher_wakes_for_an_event_and_at_the_detach() {
    let (mut t, _m) = with_console("ctrl-wake");
    let c = t.b.console().unwrap().clone();
    let waiter = {
        let c = c.clone();
        std::thread::spawn(move || {
            let t0 = Instant::now();
            (c.take_events(Duration::from_secs(20)), t0.elapsed())
        })
    };
    sleep(Duration::from_millis(100));
    assert_eq!(t.generate(ev::BREAK, 0), NtStatus::SUCCESS);
    let (v, took) = waiter.join().unwrap();
    assert_eq!(v, BREAK);
    assert!(took < Duration::from_secs(5), "{took:?}");
    let waiter = {
        let c = c.clone();
        std::thread::spawn(move || {
            let t0 = Instant::now();
            (c.take_events(Duration::from_secs(20)), t0.elapsed())
        })
    };
    sleep(Duration::from_millis(100));
    c.detach();
    let (v, took) = waiter.join().unwrap();
    assert_eq!(v & events::MASK, 0);
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert!(c.is_detached());
}

/// Run only in a subprocess by the test below: a console over its stdin
/// (a PTY's slave) whose input side minwine has not taken (`ISIG` on), the
/// watcher running and the control signals caught, as the runtime sets
/// up an attached process. It says "ready", then waits for the events
/// the parent's `SIGINT` and `SIGHUP` raise: exit 42 when both came.
#[test]
fn console_ctrl_signal_child() {
    let Ok(_) = std::env::var("MINWINE_CONSOLE_SIGNAL_TEST") else { return };
    let mut t = T::new("ctrl-signal-child");
    let tty = sys::tty::reopen(std::io::stdin().as_fd()).unwrap();
    t.b.create_console(tty, &[], [true; 3]).unwrap();
    let c = t.b.start_console_watcher().unwrap();
    sys::signals::watch_control(c.watch_fd()).unwrap();
    assert!(sys::tty::tcgetattr(std::io::stdin().as_fd()).unwrap().signals(), "ISIG is on");
    let mut out = std::io::stdout();
    out.write_all(b"ready\n").unwrap();
    out.flush().unwrap();
    let got = wait_events(&c, C | CLOSE);
    std::process::exit(if got == C | CLOSE { 42 } else { 1 });
}

#[test]
fn sigint_and_sighup_become_control_events_in_an_attached_process() {
    let pty = sys::tty::open_pty().unwrap();
    let before = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "tests::m9_console_input::ctrl::console_ctrl_signal_child", "--nocapture"])
        .env("MINWINE_CONSOLE_SIGNAL_TEST", "1")
        .stdin(Stdio::from(pty.slave.try_clone().unwrap()))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id().to_string();
    // Its "ready" line: the handlers are in.
    let mut stdout = child.stdout.take().unwrap();
    let mut seen = Vec::new();
    let t0 = Instant::now();
    while !seen.ends_with(b"ready\n") {
        let mut b = [0u8; 64];
        let n = stdout.read(&mut b).unwrap();
        assert!(n > 0 && t0.elapsed() < Duration::from_secs(60), "the child never got ready: {seen:?}");
        seen.extend(&b[..n]);
    }
    // To the child's own pid only, never a process group.
    for sig in ["-INT", "-HUP"] {
        let s = Command::new("kill").args([sig, &pid]).status().unwrap();
        assert!(s.success(), "kill {sig}");
        sleep(Duration::from_millis(50));
    }
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if t0.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("the signal child stalled");
        }
        sleep(Duration::from_millis(5));
    };
    assert_eq!(status.code(), Some(42), "both signals became events and it lived");
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), before, "the terminal untouched");
}
