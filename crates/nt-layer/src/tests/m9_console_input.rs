//! M9 Task 40 slice 3 (D652): the console's input over an owned PTY, never
//! the user's terminal. Each case writes the bytes native run r1's
//! `m9_console_probe` sent (`tests/guest-progs/m9_console_probe.c`,
//! `read_script_`) to the PTY's master and makes the call r1 made, and
//! names the line of `docs/m9-evidence/task40-console-r1-windows/` it
//! follows. Calls go through the real decoder over mock memory.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::thread::sleep;
use std::time::{Duration, Instant};

use nt_types::abi::{InputRecord, Plain};
use nt_types::console::{
    InputHeader, KeyEvent, ReadHeader, STATUS_READ_ABORTED, WriteInputHeader, input_op as iop, op, read_flag as rf,
};

use super::*;

const IN: u64 = BUF + 0x8000;
const OUTB: u64 = BUF + 0x9000; // up to 0x7000 bytes
const RET: u64 = OUT + 8;
const TIMEOUT: u64 = BUF + 0xB000;
const READ: u32 = acc::FILE_GENERIC_READ;
const WRITE: u32 = acc::FILE_GENERIC_WRITE;
const LIMITS: Limits = Limits { max_io_len: 0x1_0000, max_info_len: 64 };

/// A test process with a console on an owned PTY of 80×25, and the master.
fn with_console(name: &str) -> (T, std::fs::File) {
    let pty = sys::tty::open_pty().unwrap();
    sys::tty::set_window_size(pty.master.as_fd(), sys::tty::WinSize { cols: 80, rows: 25 }).unwrap();
    let mut t = T::new(name);
    t.b.create_console(pty.slave, &[], [true; 3]).unwrap();
    // As a pseudoconsole starts (D653 item 3), as r1's ran.
    t.b.console().unwrap().start_pseudoconsole();
    let mut master = std::fs::File::from(pty.master);
    let mut start = [0u8; 10];
    master.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"\x1b[2J\x1b[m\x1b[H");
    (t, master)
}

fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn ctx(tid: u32) -> CallCtx {
    CallCtx { pid: CTX.pid, tid }
}

impl T {
    fn ci(&mut self, h: Handle, op: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.m.write(IN, input).unwrap();
        self.m.write_u32(RET, 0xEEEE_EEEE).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { IN };
        let out_ptr = if out_len == 0 { 0 } else { OUTB };
        self.call(RawCall::new(
            Sysno::MinwineConsole,
            &[h.0, op as u64, input_ptr, input.len() as u64, out_ptr, out_len, RET],
        ))
    }

    fn set_in_mode(&mut self, h: Handle, m: u32) {
        assert_eq!(self.ci(h, op::SET_MODE, &m.to_le_bytes(), 0), NtStatus::SUCCESS);
    }

    fn set_input_cp(&mut self, cp: u32) {
        let v = [0u32.to_le_bytes(), cp.to_le_bytes()].concat();
        assert_eq!(self.ci(Handle::NULL, op::SET_CP, &v, 0), NtStatus::SUCCESS);
    }

    /// The bytes `T` gives the terminal reach it: the console takes the
    /// terminal's input side first (raw mode), then the bytes are written
    /// and waited for: unread on the terminal, or queued by a console
    /// watcher that read them (D654 item 3).
    fn type_in(&mut self, master: &mut std::fs::File, bytes: &[u8]) {
        let c = self.b.console().unwrap().clone();
        c.take_input();
        let before = sys::tty::pending_bytes(c.tty().unwrap()).unwrap();
        let queued = || {
            let g = c.record.lock();
            c.record.queue_len(&g)
        };
        let q0 = queued();
        master.write_all(bytes).unwrap();
        let t0 = Instant::now();
        while sys::tty::pending_bytes(c.tty().unwrap()).unwrap() < before + bytes.len() && queued() == q0 {
            assert!(t0.elapsed() < Duration::from_secs(5), "the bytes never came");
            sleep(Duration::from_millis(1));
        }
    }

    fn read_header(flags: u32, initial: &[u16], wakeup: u32) -> Vec<u8> {
        let h = ReadHeader { flags, initial: initial.len() as u32, wakeup_mask: wakeup, reserved: 0, io_status: IOSB };
        let mut v = guest_mem::to_bytes(&h);
        v.extend(initial.iter().flat_map(|u| u.to_le_bytes()));
        v
    }

    /// `READ_INPUT`'s header.
    fn input_header(flags: u32, io_status: u64) -> Vec<u8> {
        guest_mem::to_bytes(&InputHeader { flags, reserved: 0, io_status })
    }

    /// `ReadConsoleW` (`ansi` false) or `A` of `cap` units into OUTB: the
    /// status and what came.
    fn read_console(&mut self, h: Handle, cap: u64, ansi: bool, initial: &[u16], wakeup: u32) -> (NtStatus, Vec<u8>) {
        let flags = if ansi { rf::ANSI } else { 0 };
        let unit = if ansi { 1 } else { 2 };
        let hdr = Self::read_header(flags, initial, wakeup);
        self.m.write(IOSB, &[0xEE; 16]).unwrap();
        let s = self.ci(h, iop::READ, &hdr, cap * unit);
        let n = self.info() as usize;
        let data = if s.is_success() { self.m.read_vec(OUTB, n).unwrap() } else { Vec::new() };
        (s, data)
    }

    fn read_w(&mut self, cap: u64) -> (NtStatus, String) {
        let (s, d) = self.read_console(STD_INPUT, cap, false, &[], 0);
        let u: Vec<u16> = d.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        (s, String::from_utf16(&u).unwrap())
    }

    /// `PeekConsoleInputW` (`flags` NOREMOVE) or `ReadConsoleInputW` of
    /// at most `max` records.
    fn input_records(&mut self, h: Handle, flags: u32, max: u64) -> (NtStatus, Vec<InputRecord>) {
        let hdr = Self::input_header(flags, IOSB);
        let s = self.ci(h, iop::READ_INPUT, &hdr, max * InputRecord::SIZE as u64);
        let n = if s.is_success() { self.info() as usize } else { 0 };
        let recs = self
            .m
            .read_vec(OUTB, n)
            .unwrap()
            .chunks(InputRecord::SIZE)
            .map(|c| InputRecord::read_from(c).unwrap())
            .collect();
        (s, recs)
    }

    fn count(&mut self, h: Handle) -> Result<u32, NtStatus> {
        match self.ci(h, iop::GET_EVENT_COUNT, &[], 4) {
            NtStatus::SUCCESS => Ok(self.m.read_u32(OUTB).unwrap()),
            s => Err(s),
        }
    }

    fn flush_input(&mut self, h: Handle) -> NtStatus {
        self.ci(h, iop::FLUSH_INPUT, &[], 0)
    }

    fn write_input(&mut self, h: Handle, ansi: bool, recs: &[InputRecord]) -> (NtStatus, u32) {
        let mut v = guest_mem::to_bytes(&WriteInputHeader { flags: if ansi { rf::ANSI } else { 0 } });
        for r in recs {
            v.extend(r.bytes());
        }
        let s = self.ci(h, iop::WRITE_INPUT, &v, 0);
        (s, self.m.read_u32(RET).unwrap())
    }

    /// `NtWaitForSingleObject(h, alertable, timeout ms)`.
    fn wait_ms(&mut self, h: Handle, ms: u64) -> NtStatus {
        self.m.write_u64(TIMEOUT, (-(ms as i64 * 10_000)) as u64).unwrap();
        self.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, TIMEOUT]))
    }

    fn dispatch_on(&mut self, c: &CallCtx, call: RawCall) -> Handled {
        let req = nt_abi::decode(&call, &self.m, &LIMITS).unwrap();
        self.b.dispatch(c, req)
    }

    fn open_conin(&mut self, access: u32) -> Handle {
        let (s, h) = self.create(0, r"\??\CONIN$", access | acc::SYNCHRONIZE, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    }
}

fn key(down: bool, vk: u16, ch: u16) -> InputRecord {
    InputRecord::key(KeyEvent { down, repeat: 1, vk, scan: 0, ch, state: 0 })
}

/// r1's `inject`: a down and an up record per character.
fn injected(s: &str) -> Vec<InputRecord> {
    let mut v = Vec::new();
    for c in s.bytes() {
        let vk = match c {
            b'\r' => 0x0D,
            b'a'..=b'z' => u16::from(c) - 32,
            b'0'..=b'9' => u16::from(c),
            _ => 0,
        };
        v.push(key(true, vk, u16::from(c)));
        v.push(key(false, vk, u16::from(c)));
    }
    v
}

/// What the console echoed to the terminal, read for up to `ms`.
fn echoed(master: &mut std::fs::File, ms: u64) -> Vec<u8> {
    let mut got = Vec::new();
    let t0 = Instant::now();
    let fd = master.as_fd().try_clone_to_owned().unwrap();
    let wake = sys::notify::wake_eventfd().unwrap();
    while t0.elapsed() < Duration::from_millis(ms) {
        let (ready, _) = sys::tty::poll_input(fd.as_fd(), wake.as_fd(), Duration::from_millis(10)).unwrap();
        if ready {
            let mut buf = [0u8; 256];
            let n = master.read(&mut buf).unwrap();
            got.extend(&buf[..n]);
        }
    }
    got
}

// ------------------------------------------------------------ r1's read family

#[test]
fn line_reads_follow_r1() {
    let (mut t, mut master) = with_console("cin-line");
    // `read-mode-default in=0x1f7 cp=437`.
    assert_eq!(t.ci(STD_INPUT, op::GET_MODE, &[], 4), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUTB).unwrap(), 0x1F7);
    // `read-line-64 1 0 n=5 text=abc\r\n`.
    t.type_in(&mut master, b"abc\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "abc\r\n".into()));
    // `read-short-3 n=3 abc`, `read-short-rest n=5 def\r\n`: the rest
    // before any new input.
    assert_eq!(t.flush_input(STD_INPUT), NtStatus::SUCCESS);
    t.type_in(&mut master, b"abcdef\r");
    assert_eq!(t.read_w(3), (NtStatus::SUCCESS, "abc".into()));
    t.type_in(&mut master, b"zz\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "def\r\n".into()));
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "zz\r\n".into()));
    // `read-readfile 1 0 n=5 bytes=xyz\r\n`: NtReadFile is the cooked read.
    t.flush_input(STD_INPUT);
    t.type_in(&mut master, b"xyz\r");
    let (s, data) = t.read(STD_INPUT, 64, None);
    assert_eq!((s, data.as_slice()), (NtStatus::SUCCESS, &b"xyz\r\n"[..]));
    // `read-a-437 n=3 bytes=\x82\r\n`, `read-a-65001 n=4 bytes=\xc3\xa9\r\n`.
    t.set_input_cp(437);
    t.type_in(&mut master, b"\xc3\xa9\r");
    assert_eq!(t.read_console(STD_INPUT, 64, true, &[], 0), (NtStatus::SUCCESS, b"\x82\r\n".to_vec()));
    t.set_input_cp(65001);
    t.type_in(&mut master, b"\xc3\xa9\r");
    assert_eq!(t.read_console(STD_INPUT, 64, true, &[], 0), (NtStatus::SUCCESS, b"\xc3\xa9\r\n".to_vec()));
    // A short A read keeps the character that does not fit.
    t.type_in(&mut master, b"a\xc3\xa9\r");
    assert_eq!(t.read_console(STD_INPUT, 2, true, &[], 0), (NtStatus::SUCCESS, b"a".to_vec()));
    assert_eq!(t.read_console(STD_INPUT, 1, true, &[], 0), (NtStatus::SUCCESS, b"\xc3".to_vec()));
    assert_eq!(t.read_console(STD_INPUT, 64, true, &[], 0), (NtStatus::SUCCESS, b"\xa9\r\n".to_vec()));
    t.set_input_cp(437);
    // `read-backspace n=4 text=ac\r\n`.
    t.type_in(&mut master, b"ab\x7fc\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "ac\r\n".into()));
    // `read-ctrlz-readfile n=0`, `read-ctrlz-readconsole n=3 \x1a\r\n`.
    t.type_in(&mut master, b"\x1a\r");
    let (s, data) = t.read(STD_INPUT, 64, None);
    assert_eq!((s, data.len()), (NtStatus::SUCCESS, 0));
    assert_eq!(t.info(), 0);
    t.type_in(&mut master, b"\x1a\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "\x1a\r\n".into()));
    assert_eq!(t.count(STD_INPUT), Ok(1), "Return's key-up stays queued");
}

#[test]
fn character_mode_and_echo_follow_r1() {
    let (mut t, mut master) = with_console("cin-char");
    // `read-char-mode 1 0 now=0x1`, `read-char-q n=1 q`, then no more
    // characters (`read-char-q-more no-input`).
    t.set_in_mode(STD_INPUT, 0x1);
    t.type_in(&mut master, b"q");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "q".into()));
    let (_, recs) = t.input_records(STD_INPUT, rf::NOREMOVE, 64);
    assert!(recs.iter().all(|r| r.as_key().is_none_or(|k| !k.down || k.ch == 0)));
    // `read-char-rs n=2 rs`.
    t.type_in(&mut master, b"rs");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "rs".into()));
    // A buffer of one takes one character; the next read the other.
    t.type_in(&mut master, b"uv");
    assert_eq!(t.read_w(1), (NtStatus::SUCCESS, "u".into()));
    assert_eq!(t.read_w(1), (NtStatus::SUCCESS, "v".into()));
    // `read-echo-on n=4 e1\r\n` echoes it (`read-screen-echo-on e1`)...
    let _ = echoed(&mut master, 20);
    t.set_in_mode(STD_INPUT, 0x7);
    t.type_in(&mut master, b"e1\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "e1\r\n".into()));
    let out = echoed(&mut master, 100);
    assert!(out.starts_with(b"e1\r"), "{out:?}");
    // ... `read-echo-off` does not (`read-screen-echo-off (empty)`).
    t.set_in_mode(STD_INPUT, 0x3);
    t.type_in(&mut master, b"e2\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "e2\r\n".into()));
    assert_eq!(echoed(&mut master, 100), b"");
    // Backspace echoes a rub-out.
    t.set_in_mode(STD_INPUT, 0x7);
    t.type_in(&mut master, b"ab\x7f\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "a\r\n".into()));
    let out = echoed(&mut master, 100);
    assert!(out.starts_with(b"ab\x08 \x08\r"), "{out:?}");
}

#[test]
fn typeahead_arrows_and_vt_input_are_r1s_records() {
    let (mut t, mut master) = with_console("cin-records");
    // `read-typeahead-count n=6`, `-peek got=6`, `-rec-0..5`.
    t.type_in(&mut master, b"t1\r");
    assert_eq!(t.count(STD_INPUT), Ok(6));
    let (s, recs) = t.input_records(STD_INPUT, rf::NOREMOVE, 8);
    assert_eq!(s, NtStatus::SUCCESS);
    let k = |down, vk, scan, ch| KeyEvent { down, repeat: 1, vk, scan, ch, state: 0 };
    let want = [
        k(true, 0x54, 0x14, 0x74),
        k(false, 0x54, 0x14, 0x74),
        k(true, 0x31, 0x2, 0x31),
        k(false, 0x31, 0x2, 0x31),
        k(true, 0xD, 0x1C, 0xD),
        k(false, 0xD, 0x1C, 0xD),
    ];
    assert_eq!(recs.iter().map(|r| r.as_key().unwrap()).collect::<Vec<_>>(), want);
    // `read-typeahead-read n=4 t1\r\n`.
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "t1\r\n".into()));
    // `read-arrow-count n=2`, `read-arrow-read got=2`, `-rec-0/1`.
    t.flush_input(STD_INPUT);
    t.type_in(&mut master, b"\x1b[A");
    assert_eq!(t.count(STD_INPUT), Ok(2));
    let (s, recs) = t.input_records(STD_INPUT, 0, 8);
    assert_eq!(s, NtStatus::SUCCESS);
    let arrow = |down| KeyEvent { down, repeat: 1, vk: 0x26, scan: 0x48, ch: 0, state: 0x100 };
    assert_eq!(recs.iter().map(|r| r.as_key().unwrap()).collect::<Vec<_>>(), [arrow(true), arrow(false)]);
    assert_eq!(t.count(STD_INPUT), Ok(0));
    // `read-vt-mode now=0x201`, `read-vt-peek got=3`, `-rec-0..2`,
    // `read-vt-read-0 n=3 \x1b[A`.
    t.set_in_mode(STD_INPUT, 0x201);
    t.type_in(&mut master, b"\x1b[A");
    let (_, recs) = t.input_records(STD_INPUT, rf::NOREMOVE, 16);
    let raw = |ch| KeyEvent { down: true, repeat: 1, vk: 0, scan: 0, ch, state: 0 };
    assert_eq!(recs.iter().map(|r| r.as_key().unwrap()).collect::<Vec<_>>(), [raw(0x1B), raw(0x5B), raw(0x41)]);
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "\x1b[A".into()));
    // The A form converts each character; Peek leaves the records.
    t.set_in_mode(STD_INPUT, 0x1F7);
    t.set_input_cp(437);
    t.type_in(&mut master, "\u{e9}".as_bytes());
    let hdr = T::input_header(rf::ANSI | rf::NOREMOVE, IOSB);
    assert_eq!(t.ci(STD_INPUT, iop::READ_INPUT, &hdr, 40), NtStatus::SUCCESS);
    assert_eq!(t.info(), 40);
    assert_eq!(t.m.read_pod::<InputRecord>(GuestPtr::new(OUTB)).unwrap().as_key().unwrap().ch, 0x82);
    t.set_input_cp(65001);
    assert_eq!(t.ci(STD_INPUT, iop::READ_INPUT, &hdr, 80), NtStatus::SUCCESS);
    assert_eq!(t.info(), 80, "a UTF-8 character is a record per byte");
    assert_eq!(t.count(STD_INPUT), Ok(2));
    // CONSOLE_READ_NOWAIT with nothing queued returns none at once.
    t.flush_input(STD_INPUT);
    let (s, recs) = t.input_records(STD_INPUT, rf::NOWAIT, 8);
    assert_eq!((s, recs.len()), (NtStatus::SUCCESS, 0));
}

#[test]
fn a_wakeup_character_ends_the_line_and_initial_characters_start_it() {
    let (mut t, mut master) = with_console("cin-wakeup");
    // `read-wakeup-tab n=3 ab\t`, `read-wakeup-rest n=4 cd\r\n`.
    t.type_in(&mut master, b"ab\tcd\r");
    let (s, d) = t.read_console(STD_INPUT, 64, false, &[], 1 << 9);
    assert_eq!((s, d), (NtStatus::SUCCESS, units("ab\t").iter().flat_map(|u| u.to_le_bytes()).collect()));
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "cd\r\n".into()));
    // nInitialChars: the line starts with them; they come back.
    t.type_in(&mut master, b"z\r");
    let (s, d) = t.read_console(STD_INPUT, 64, false, &units("xy"), 0);
    assert_eq!((s, d), (NtStatus::SUCCESS, units("xyz\r\n").iter().flat_map(|u| u.to_le_bytes()).collect()));
}

#[test]
fn waits_flush_and_written_records_follow_r1() {
    let (mut t, mut master) = with_console("cin-wait");
    // `read-wait-before 258`, `-after 0`, `read-flush 1`,
    // `read-count-after-flush n=0`, `read-wait-after-flush 258`.
    assert_eq!(t.flush_input(STD_INPUT), NtStatus::SUCCESS);
    assert_eq!(t.wait_ms(STD_INPUT, 0), NtStatus::TIMEOUT);
    let mut m2 = master.try_clone().unwrap();
    let typist = std::thread::spawn(move || {
        sleep(Duration::from_millis(50));
        m2.write_all(b"w").unwrap();
    });
    assert_eq!(t.wait_ms(STD_INPUT, 2000), NtStatus::SUCCESS);
    typist.join().unwrap();
    assert_eq!(t.flush_input(STD_INPUT), NtStatus::SUCCESS);
    assert_eq!(t.count(STD_INPUT), Ok(0));
    assert_eq!(t.wait_ms(STD_INPUT, 0), NtStatus::TIMEOUT);
    // Unread terminal bytes satisfy a wait before they are parsed.
    t.type_in(&mut master, b"k");
    assert_eq!(t.wait_ms(STD_INPUT, 0), NtStatus::SUCCESS);
    t.flush_input(STD_INPUT);
    // `read-write-input 6`, `read-write-input-read n=4 hi\r\n`; a queued
    // record satisfies a wait.
    assert_eq!(t.write_input(STD_INPUT, false, &injected("hi\r")), (NtStatus::SUCCESS, 6));
    assert_eq!(t.wait_ms(STD_INPUT, 0), NtStatus::SUCCESS);
    assert_eq!(t.count(STD_INPUT), Ok(6));
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "hi\r\n".into()));
    // The A form's characters through the input code page.
    t.set_input_cp(437);
    assert_eq!(t.write_input(STD_INPUT, true, &[key(true, 0, 0x82), key(true, 0x0D, 0x0D)]), (NtStatus::SUCCESS, 2));
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "\u{e9}\r\n".into()));
    // An output handle's wait stays signalled.
    assert_eq!(t.wait_ms(STD_OUTPUT, 0), NtStatus::SUCCESS);
}

#[test]
fn ctrl_c_ends_a_line_read_with_processed_input() {
    let (mut t, mut master) = with_console("cin-ctrl-c");
    t.b.console().unwrap().take_input();
    // `ctrl-read-c 1 995 n=0`: typed during a line read.
    let mut m2 = master.try_clone().unwrap();
    let typist = std::thread::spawn(move || {
        sleep(Duration::from_millis(150));
        // In one chunk: the characters before the Ctrl-C are the line it
        // ends, never the next read's.
        m2.write_all(b"ab\x03").unwrap();
    });
    let (s, d) = t.read_console(STD_INPUT, 64, false, &[], 0);
    typist.join().unwrap();
    assert_eq!((s, d.len()), (NtStatus(STATUS_READ_ABORTED), 0));
    assert_eq!(t.info(), 0);
    assert_eq!(t.count(STD_INPUT), Ok(0), "Ctrl-C never enters the queue");
    // `ctrl-proc-off n=1 \x03`: with processed input off, a character.
    t.set_in_mode(STD_INPUT, 0);
    t.type_in(&mut master, b"\x03");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "\x03".into()));
}

#[test]
fn a_resize_queues_a_window_buffer_size_event_with_window_input() {
    let (mut t, master) = with_console("cin-resize");
    // Without ENABLE_WINDOW_INPUT, nothing queued.
    sys::tty::set_window_size(master.as_fd(), sys::tty::WinSize { cols: 90, rows: 20 }).unwrap();
    assert_eq!(t.count(STD_INPUT), Ok(0));
    // `size-resize-events n=1`, `size-resize-rec-0 type=0x4 size=100,30`.
    t.set_in_mode(STD_INPUT, 0x1F7 | 0x8);
    sys::tty::set_window_size(master.as_fd(), sys::tty::WinSize { cols: 100, rows: 30 }).unwrap();
    assert_eq!(t.count(STD_INPUT), Ok(1));
    let (_, recs) = t.input_records(STD_INPUT, 0, 16);
    assert_eq!(recs, [InputRecord::window_size(100, 30)]);
    // The watcher sees the next one (SIGWINCH's work) without a query.
    let c = t.b.start_console_watcher().unwrap();
    assert_eq!(t.wait_ms(STD_INPUT, 0), NtStatus::TIMEOUT);
    sys::tty::set_window_size(master.as_fd(), sys::tty::WinSize { cols: 120, rows: 40 }).unwrap();
    c.wake_local();
    // A wait does not look at the size itself: the watcher queued it.
    let t0 = Instant::now();
    while t.wait_ms(STD_INPUT, 0) != NtStatus::SUCCESS {
        assert!(t0.elapsed() < Duration::from_secs(5), "the watcher never queued the resize");
        sleep(Duration::from_millis(5));
    }
    let (_, recs) = t.input_records(STD_INPUT, 0, 16);
    assert_eq!(recs, [InputRecord::window_size(120, 40)]);
}

// ------------------------------------------------------------ remainders

#[test]
fn the_remainder_belongs_to_the_handle_object() {
    // r3 `pending-*` (D660): a duplicate shares it, a fresh CONIN$ does not.
    let (mut t, mut master) = with_console("cin-remainder");
    let conin = t.open_conin(READ | WRITE);
    t.type_in(&mut master, b"abcdef\r");
    assert_eq!(t.read_w(3), (NtStatus::SUCCESS, "abc".into()));
    let c = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, STD_INPUT.0, u64::MAX, OUT, 0, 0, 2]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    let dup = Handle(t.m.read_u64(OUT).unwrap());
    // The fresh open reads new input; the duplicate the rest.
    t.type_in(&mut master, b"#\r");
    let (s, d) = t.read_console(conin, 64, false, &[], 0);
    assert_eq!((s, d), (NtStatus::SUCCESS, units("#\r\n").iter().flat_map(|u| u.to_le_bytes()).collect()));
    let (s, d) = t.read_console(dup, 64, false, &[], 0);
    assert_eq!((s, d), (NtStatus::SUCCESS, units("def\r\n").iter().flat_map(|u| u.to_le_bytes()).collect()));
    // A flush drops the handle's remainder.
    t.type_in(&mut master, b"uvw\r");
    assert_eq!(t.read_w(1), (NtStatus::SUCCESS, "u".into()));
    t.flush_input(STD_INPUT);
    t.type_in(&mut master, b"x\r");
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "x\r\n".into()));
}

// ------------------------------------------------------------ cancellation

/// A read on another registered thread, blocked; the join gives its
/// completion's reply.
fn blocked_read(t: &mut T, h: Handle) -> (u32, Handle, std::thread::JoinHandle<Unblocked>) {
    let reg = t.b.register_thread(0x1F_FFFF, 0, 0, 0).unwrap();
    let hdr = T::read_header(0, &[], 0);
    t.m.write(IN, &hdr).unwrap();
    let call = RawCall::new(Sysno::MinwineConsole, &[h.0, iop::READ as u64, IN, hdr.len() as u64, OUTB, 128, 0]);
    let Handled::Block(op) = t.dispatch_on(&ctx(reg.tid), call) else { panic!("a console read blocks") };
    let j = std::thread::spawn(move || op.run());
    sleep(Duration::from_millis(50));
    assert!(!j.is_finished(), "still blocked");
    (reg.tid, reg.handle, j)
}

fn finished(t: &mut T, tid: u32, j: std::thread::JoinHandle<Unblocked>) -> NtStatus {
    match j.join().unwrap() {
        Unblocked::Io(c) => match t.b.complete_io_recorded(&ctx(tid), c) {
            NtReply::Out { status, outputs } => {
                for o in outputs {
                    t.m.write(o.addr, &o.data).unwrap();
                }
                status
            }
            NtReply::Status(s) => s,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_blocked_read_is_cancelled_and_waits_are_alertable() {
    let (mut t, mut master) = with_console("cin-cancel");
    // CancelSynchronousIo: STATUS_CANCELLED (ERROR_OPERATION_ABORTED).
    let (tid, thread, j) = blocked_read(&mut t, STD_INPUT);
    let c = RawCall::new(Sysno::NtCancelSynchronousIoFile, &[thread.0, 0, OUT]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(finished(&mut t, tid, j), NtStatus::CANCELLED);
    assert!(t.b.requests().is_empty());
    // Nothing to cancel now.
    assert_eq!(t.call(c), NtStatus::NOT_FOUND);
    // CancelIoEx on the handle from another thread; another handle object
    // is not reached.
    let conin = t.open_conin(READ);
    let (tid, _, j) = blocked_read(&mut t, STD_INPUT);
    let c = RawCall::new(Sysno::NtCancelIoFileEx, &[conin.0, 0, OUT]);
    assert_eq!(t.call(c), NtStatus::NOT_FOUND);
    let c = RawCall::new(Sysno::NtCancelIoFileEx, &[STD_INPUT.0, 0, OUT]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(finished(&mut t, tid, j), NtStatus::CANCELLED);
    // A read that is not cancelled completes with its line.
    let (tid, _, j) = blocked_read(&mut t, STD_INPUT);
    master.write_all(b"ok\r").unwrap();
    assert_eq!(finished(&mut t, tid, j), NtStatus::SUCCESS);
    assert_eq!(
        t.m.read_vec(OUTB, 8).unwrap(),
        units("ok\r\n").iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>()
    );
    // The process's other threads end (NtTerminateProcess(NULL)): their
    // reads end without a reply.
    let (tid, _, j) = blocked_read(&mut t, STD_INPUT);
    // An alertable wait on the input handle ends for a queued user APC.
    let apc = crate::threads::UserApc { routine: 0x1000, context: 0, argument1: 1, argument2: 2 };
    let reg = t.b.register_thread(0x1F_FFFF, 0, 0, 0).unwrap();
    assert_eq!(t.b.handle(&ctx(reg.tid), NtRequest::ThreadStart { teb: 0x7000 }), NtReply::Status(NtStatus::SUCCESS));
    assert_eq!(t.b.queue_user_apc(&CTX, reg.handle, apc), Ok(()));
    t.m.write_u64(TIMEOUT, (-10_000_000i64) as u64).unwrap();
    let wait = RawCall::new(Sysno::NtWaitForSingleObject, &[STD_INPUT.0, 1, TIMEOUT]);
    assert_eq!(t.call_as(&ctx(reg.tid), wait), NtStatus::ALERTED);
    let end = RawCall::new(Sysno::NtTerminateProcess, &[0, 0]);
    assert_eq!(t.call(end), NtStatus::SUCCESS);
    assert_eq!(finished(&mut t, tid, j), NtStatus::THREAD_IS_TERMINATING);
}

// ------------------------------------------------------------ arguments

#[test]
fn input_call_malicious_arguments() {
    let (mut t, _m) = with_console("cin-args");
    let hdr = T::read_header(0, &[], 0);
    // A short or malformed header; unknown flags; a reserved word; initial
    // characters past the buffer or not all there.
    assert_eq!(t.ci(STD_INPUT, iop::READ, &hdr[..20], 128), NtStatus::INVALID_PARAMETER);
    let base = ReadHeader { io_status: IOSB, ..Default::default() };
    for bad in
        [ReadHeader { flags: 0x4, ..base }, ReadHeader { flags: rf::FILE, ..base }, ReadHeader { reserved: 1, ..base }]
    {
        let h = guest_mem::to_bytes(&bad);
        assert_eq!(t.ci(STD_INPUT, iop::READ, &h, 128), NtStatus::INVALID_PARAMETER, "{bad:?}");
    }
    let long = T::read_header(0, &units("abcd"), 0);
    assert_eq!(t.ci(STD_INPUT, iop::READ, &long, 6), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ci(STD_INPUT, iop::READ, &long[..ReadHeader::SIZE + 4], 128), NtStatus::INVALID_PARAMETER);
    // The IO_STATUS_BLOCK: NULL, misaligned.
    for (iosb, want) in [(0u64, NtStatus::ACCESS_VIOLATION), (IOSB + 4, NtStatus::DATATYPE_MISALIGNMENT)] {
        let h = guest_mem::to_bytes(&ReadHeader { io_status: iosb, ..base });
        assert_eq!(t.ci(STD_INPUT, iop::READ, &h, 128), want);
        assert_eq!(t.ci(STD_INPUT, iop::READ_INPUT, &T::input_header(0, iosb), 20), want);
    }
    let ih = T::input_header(0, IOSB);
    assert_eq!(t.ci(STD_INPUT, iop::READ_INPUT, &ih[..8], 20), NtStatus::INVALID_PARAMETER);
    let bad = T::input_header(0x4, IOSB);
    assert_eq!(t.ci(STD_INPUT, iop::READ_INPUT, &bad, 20), NtStatus::INVALID_PARAMETER);
    // The reserved word at 4 must be 0 (D692).
    let reserved = guest_mem::to_bytes(&InputHeader { flags: 0, reserved: 1, io_status: IOSB });
    assert_eq!(t.ci(STD_INPUT, iop::READ_INPUT, &reserved, 20), NtStatus::INVALID_PARAMETER);
    // A zero-length read returns at once; an unmapped output faults.
    t.m.write(IOSB, &[0xEE; 16]).unwrap();
    assert_eq!(t.ci(STD_INPUT, iop::READ, &hdr, 0), NtStatus::SUCCESS);
    assert_eq!(t.info(), 0);
    assert_eq!(t.write_input(STD_INPUT, false, &injected("a")).0, NtStatus::SUCCESS);
    let call = RawCall::new(Sysno::MinwineConsole, &[STD_INPUT.0, iop::READ_INPUT as u64, IN, 16, RO, 40, 0]);
    t.m.write(IN, &ih).unwrap();
    assert_eq!(t.call(call), NtStatus::ACCESS_VIOLATION);
    // WRITE_INPUT: whole records after the flags; known flags.
    assert_eq!(t.ci(STD_INPUT, iop::WRITE_INPUT, &[0; 3], 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ci(STD_INPUT, iop::WRITE_INPUT, &[0; 25], 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ci(STD_INPUT, iop::WRITE_INPUT, &[2, 0, 0, 0], 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ci(STD_INPUT, iop::GET_EVENT_COUNT, &[], 3), NtStatus::BUFFER_TOO_SMALL);
    // Every input operation: an output handle, a stale handle, a file, a
    // pseudo handle are STATUS_INVALID_HANDLE.
    let conin = t.open_conin(READ);
    assert_eq!(t.close(conin), NtStatus::SUCCESS);
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    let rec = [0u8; 24];
    for h in [STD_OUTPUT, conin, f, Handle::CURRENT_PROCESS, Handle::NULL] {
        assert_eq!(t.ci(h, iop::READ, &hdr, 128), NtStatus::INVALID_HANDLE, "{h:?}");
        assert_eq!(t.ci(h, iop::READ_INPUT, &ih, 20), NtStatus::INVALID_HANDLE, "{h:?}");
        assert_eq!(t.count(h), Err(NtStatus::INVALID_HANDLE), "{h:?}");
        assert_eq!(t.flush_input(h), NtStatus::INVALID_HANDLE, "{h:?}");
        assert_eq!(t.ci(h, iop::WRITE_INPUT, &rec, 0), NtStatus::INVALID_HANDLE, "{h:?}");
    }
    // Access: reads and the count need read access; flush and writes need
    // write access (GENERIC_WRITE, as Windows documents).
    let ro = t.open_conin(READ);
    let wo = t.open_conin(WRITE);
    assert!(t.count(ro).is_ok());
    assert_eq!(t.flush_input(ro), NtStatus::ACCESS_DENIED);
    assert_eq!(t.ci(ro, iop::WRITE_INPUT, &rec, 0), NtStatus::ACCESS_DENIED);
    assert_eq!(t.count(wo), Err(NtStatus::ACCESS_DENIED));
    assert_eq!(t.ci(wo, iop::READ, &hdr, 128), NtStatus::ACCESS_DENIED);
    assert_eq!(t.ci(wo, iop::READ_INPUT, &ih, 20), NtStatus::ACCESS_DENIED);
    assert_eq!(t.flush_input(wo), NtStatus::SUCCESS);
    // Without a console: STATUS_INVALID_HANDLE.
    let mut none = T::new("cin-args-none");
    assert_eq!(none.ci(STD_INPUT, iop::READ, &hdr, 128), NtStatus::INVALID_HANDLE);
    assert_eq!(none.count(STD_INPUT), Err(NtStatus::INVALID_HANDLE));
}

/// D662 item 4: a line feed from the terminal is Ctrl+Enter (r4
/// `lf-line-rec-*`), and a cooked line drops it without ending (r4
/// `lf-line-read-1` "abcd\r\n", `-read-2` waits).
#[test]
fn a_line_feed_is_ctrl_enter_and_does_not_end_a_line() {
    let (mut t, mut master) = with_console("cin-lf-line");
    t.set_in_mode(STD_INPUT, 0x1F7);
    t.type_in(&mut master, b"ab\ncd\r");
    // `lf-line-peek 1 0 n=14`.
    let (s, recs) = t.input_records(STD_INPUT, rf::NOREMOVE, 64);
    assert_eq!(s, NtStatus::SUCCESS);
    let k = |down, vk, scan, ch, state| KeyEvent { down, repeat: 1, vk, scan, ch, state };
    let want = [
        k(true, 0x41, 0x1E, 0x61, 0),
        k(false, 0x41, 0x1E, 0x61, 0),
        k(true, 0x42, 0x30, 0x62, 0),
        k(false, 0x42, 0x30, 0x62, 0),
        // `lf-line-rec-4..7`.
        k(true, 0x11, 0x1D, 0, 0x8),
        k(true, 0xD, 0x1C, 0xA, 0x8),
        k(false, 0xD, 0x1C, 0xA, 0x8),
        k(false, 0x11, 0x1D, 0, 0),
        k(true, 0x43, 0x2E, 0x63, 0),
        k(false, 0x43, 0x2E, 0x63, 0),
        k(true, 0x44, 0x20, 0x64, 0),
        k(false, 0x44, 0x20, 0x64, 0),
        k(true, 0xD, 0x1C, 0xD, 0),
        k(false, 0xD, 0x1C, 0xD, 0),
    ];
    assert_eq!(recs.iter().map(|r| r.as_key().unwrap()).collect::<Vec<_>>(), want);
    // `lf-line-read-1 1 0 n=6 text=abcd\r\n`; no line is left, only the
    // Return's key-up record.
    assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "abcd\r\n".into()));
    let (_, recs) = t.input_records(STD_INPUT, rf::NOREMOVE, 64);
    assert!(recs.iter().all(|r| r.as_key().is_some_and(|k| !k.down)), "{recs:?}");
}

/// D662 item 4: typeahead the cooked terminal held when minwine took its
/// input side went through `ICRNL`, so its line feeds are Return again;
/// with `ICRNL` clear in the saved state they stay Ctrl+Enter.
#[test]
fn typeahead_from_before_the_take_is_translated_by_the_saved_icrnl() {
    for icrnl in [true, false] {
        let pty = sys::tty::open_pty().unwrap();
        let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
        assert!(cooked.maps_cr_to_nl(), "a fresh PTY maps CR to NL");
        let saved = cooked.with_cr_to_nl(icrnl);
        sys::tty::tcsetattr(pty.slave.as_fd(), &saved).unwrap();
        let mut t = T::new("cin-typeahead-icrnl");
        t.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
        let mut master = std::fs::File::from(pty.master);
        // Typed while cooked: with ICRNL the line discipline queues "xy\n"
        // for "xy\r"; without it "xy\n" is what was typed.
        master.write_all(if icrnl { b"xy\r" } else { b"xy\n" }).unwrap();
        let t0 = Instant::now();
        while sys::tty::pending_bytes(pty.slave.as_fd()).unwrap() < 3 {
            assert!(t0.elapsed() < Duration::from_secs(5), "the line never came");
            sleep(Duration::from_millis(1));
        }
        // The first input use takes the terminal: the typeahead is parsed.
        if icrnl {
            assert_eq!(t.count(STD_INPUT), Ok(6), "x, y, Return");
            assert_eq!(t.read_w(64), (NtStatus::SUCCESS, "xy\r\n".into()));
        } else {
            assert_eq!(t.count(STD_INPUT), Ok(8), "x, y, Ctrl+Enter");
            let (_, recs) = t.input_records(STD_INPUT, rf::NOREMOVE, 16);
            let k = recs[5].as_key().unwrap();
            assert_eq!((k.vk, k.ch, k.state), (0xD, 0xA, 0x8));
        }
        // Later bytes are raw: a line feed is Ctrl+Enter.
        t.flush_input(STD_INPUT);
        t.type_in(&mut master, b"\n");
        assert_eq!(t.count(STD_INPUT), Ok(4));
        drop(t);
        assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), saved, "restored");
    }
}

// ------------------------------------------------------------ the terminal's state

#[test]
fn the_terminal_is_taken_at_the_first_input_use_and_restored_by_the_last_to_leave() {
    let pty = sys::tty::open_pty().unwrap();
    let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    let mut t = T::new("cin-termios");
    t.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    // Output and queries leave it alone (D650 item 1); a write never asks
    // for the cursor (D653 item 3).
    assert_eq!(t.write(STD_OUTPUT, b"x", None), NtStatus::SUCCESS);
    assert_eq!(t.ci(STD_INPUT, op::GET_MODE, &[], 4), NtStatus::SUCCESS);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked);
    // An input mode change takes it (raw input, and the output side with
    // it: D653 item 2).
    t.set_in_mode(STD_INPUT, 0x1F7);
    let raw = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    assert_eq!(raw, cooked.raw_input().raw_output());
    // Another process attached; the first to leave restores nothing.
    let mut other = T::new("cin-termios-2");
    other.b.attach_existing_console(t.b.console().unwrap()).unwrap();
    assert_eq!(other.count(STD_INPUT).ok(), None, "its std handles are not console handles");
    drop(t);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), raw);
    // A cooked terminal is made raw again at the next input call.
    sys::tty::tcsetattr(pty.slave.as_fd(), &cooked).unwrap();
    other.b.console().unwrap().take_input();
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), raw);
    // The process that exits last restores it (NtTerminateProcess).
    let end = RawCall::new(Sysno::NtTerminateProcess, &[Handle::CURRENT_PROCESS.0, 0]);
    let _ = other.call(end);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked);
    assert_eq!(other.b.console().unwrap().processes().0, 0);
}

#[test]
fn a_process_that_died_attached_is_pruned() {
    let pty = sys::tty::open_pty().unwrap();
    let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    let mut t = T::new("cin-prune");
    t.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    t.b.console().unwrap().take_input();
    // A process that attached and died without detaching (its id is no
    // live process).
    let mut dead = std::process::Command::new("true").spawn().unwrap();
    let pid = dead.id();
    dead.wait().unwrap();
    t.b.console().unwrap().list_for_test(77, pid, 1, 0);
    drop(t);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked, "the last live process restored it");
}

/// Run only in a subprocess by the test below: a console over its stdin
/// (a PTY's slave) takes the input side, then the process panics through
/// the panic hook the CLI installs.
#[test]
fn console_crash_child() {
    let Ok(_) = std::env::var("MINWINE_CONSOLE_CRASH_TEST") else { return };
    let mut t = T::new("cin-crash-child");
    let tty = sys::tty::reopen(std::io::stdin().as_fd()).unwrap();
    t.b.create_console(tty, &[], [true; 3]).unwrap();
    t.set_in_mode(STD_INPUT, 0x1F7);
    assert!(!sys::tty::tcgetattr(std::io::stdin().as_fd()).unwrap().canonical());
    sys::terminal::initialize(None).unwrap();
    panic!("a host panic while the console owns the terminal");
}

#[test]
fn a_crashed_owner_puts_the_terminal_back() {
    let pty = sys::tty::open_pty().unwrap();
    let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "tests::m9_console_input::console_crash_child", "--nocapture"])
        .env("MINWINE_CONSOLE_CRASH_TEST", "1")
        .stdin(std::process::Stdio::from(pty.slave.try_clone().unwrap()))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let t0 = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if t0.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("the crash child stalled");
        }
        sleep(Duration::from_millis(5));
    };
    assert!(!status.success(), "the child died");
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked, "the saved state is back");
}

mod ctrl;
