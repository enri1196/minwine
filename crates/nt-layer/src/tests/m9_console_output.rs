//! M9 Task 40 slice 4 (D653, D658 items 3 and 4): the console's output and
//! its shadow screen buffer over an owned PTY, never the user's terminal.
//! Each case makes the calls native runs r1 and r2's `m9_console_probe`
//! made (`tests/guest-progs/m9_console_probe.c`, its `at_row`,
//! `clear_screen`, `screen_row` and `screen_cursor` helpers included) and
//! checks the `-screen-` lines they printed
//! (`docs/m9-evidence/task40-console-r1-windows/`,
//! `.../task40-console-r2-windows/`). Calls go through the real decoder
//! over mock memory; a thread drains the PTY's master into a buffer the
//! cases read the terminal's bytes from.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nt_types::console::{self as con, input_op as iop, op, output_op as oo, read_flag as rf, read_header as rh};

use super::*;

const IN: u64 = 0x40_0000; // 0x2_0000 bytes of input
const OUTB: u64 = 0x43_0000; // 0x1_0000 bytes of output
const RET: u64 = OUT + 8;
const W: i16 = 80;
const H: i16 = 25;

/// The PTY's master, drained by a thread into `got`.
struct Master {
    got: Arc<Mutex<Vec<u8>>>,
    writer: std::fs::File,
}

impl Master {
    fn new(master: std::os::fd::OwnedFd) -> Master {
        let writer = std::fs::File::from(master.try_clone().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = got.clone();
        let mut reader = std::fs::File::from(master);
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock().unwrap().extend_from_slice(&buf[..n]);
            }
        });
        Master { got, writer }
    }

    /// The bytes that came, once `pred` holds for them (at most 5 s); they
    /// are taken.
    fn take_when(&self, pred: impl Fn(&[u8]) -> bool) -> Vec<u8> {
        let t0 = Instant::now();
        loop {
            {
                let mut g = self.got.lock().unwrap();
                if pred(&g) {
                    return std::mem::take(&mut *g);
                }
            }
            assert!(t0.elapsed() < Duration::from_secs(5), "the terminal's bytes never came: {:?}", self.peek());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// What came within `ms`, taken.
    fn take_after(&self, ms: u64) -> Vec<u8> {
        std::thread::sleep(Duration::from_millis(ms));
        std::mem::take(&mut *self.got.lock().unwrap())
    }

    fn peek(&self) -> Vec<u8> {
        self.got.lock().unwrap().clone()
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// A test process with a console on an owned PTY of `cols`×`rows` started
/// as a pseudoconsole (as r1 and r2's ran, D653 item 3), and its master.
fn with_console(name: &str, cols: u16, rows: u16) -> (T, Master) {
    let pty = sys::tty::open_pty().unwrap();
    sys::tty::set_window_size(pty.master.as_fd(), sys::tty::WinSize { cols, rows }).unwrap();
    let mut t = T::new(name);
    t.m.map(IN, 0x2_0000).map(OUTB, 0x1_0000);
    t.b.create_console(pty.slave, &[], [true; 3]).unwrap();
    t.b.console().unwrap().start_pseudoconsole();
    let master = Master::new(pty.master);
    assert_eq!(master.take_when(|b| b.len() >= 10), b"\x1b[2J\x1b[m\x1b[H");
    (t, master)
}

fn units(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn coord(x: i16, y: i16) -> Vec<u8> {
    [x.to_le_bytes(), y.to_le_bytes()].concat()
}

fn rect(l: i16, t: i16, r: i16, b: i16) -> Vec<u8> {
    [l, t, r, b].iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn text(units: &[u8]) -> String {
    let u: Vec<u16> = units.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u)
}

impl T {
    /// `MinwineConsole(h, op, input, output of `out_len` at OUTB, RET)`:
    /// the status and the return length (`None` if untouched).
    fn oc(&mut self, h: Handle, op: u32, input: &[u8], out_len: u64) -> (NtStatus, Option<u32>) {
        self.m.write(IN, input).unwrap();
        self.m.write_u32(RET, 0xEEEE_EEEE).unwrap();
        let ip = if input.is_empty() { 0 } else { IN };
        let s = self.call(RawCall::new(
            Sysno::MinwineConsole,
            &[h.0, op as u64, ip, input.len() as u64, if out_len == 0 { 0 } else { OUTB }, out_len, RET],
        ));
        let r = self.m.read_u32(RET).unwrap();
        (s, (r != 0xEEEE_EEEE).then_some(r))
    }

    fn o_ok(&mut self, h: Handle, op: u32, input: &[u8], out_len: u64) -> Option<u32> {
        let (s, n) = self.oc(h, op, input, out_len);
        assert_eq!(s, NtStatus::SUCCESS, "op {op} {input:?}");
        n
    }

    /// `WriteConsoleW`: the count.
    fn wr(&mut self, s: &str) -> u32 {
        self.o_ok(STD_OUTPUT, oo::WRITE, &units(s), 0).unwrap()
    }

    fn o_mode(&mut self, h: Handle, m: u32) -> NtStatus {
        self.oc(h, op::SET_MODE, &m.to_le_bytes(), 0).0
    }

    fn o_cp(&mut self, cp: u32) {
        assert_eq!(self.oc(Handle::NULL, op::SET_CP, &u32s(&[1, cp]), 0).0, NtStatus::SUCCESS);
    }

    fn fill_char(&mut self, h: Handle, ch: u16, n: u32, x: i16, y: i16) -> (NtStatus, Option<u32>) {
        let mut v = coord(x, y);
        v.extend(u32s(&[n, oo::fill::CHAR_W, u32::from(ch)]));
        self.oc(h, oo::FILL, &v, 0)
    }

    fn fill_attr(&mut self, a: u16, n: u32, x: i16, y: i16) -> (NtStatus, Option<u32>) {
        let mut v = coord(x, y);
        v.extend(u32s(&[n, oo::fill::ATTRIBUTE, u32::from(a)]));
        self.oc(STD_OUTPUT, oo::FILL, &v, 0)
    }

    fn set_cursor(&mut self, h: Handle, x: i16, y: i16) -> NtStatus {
        self.oc(h, op::SET_CURSOR_POSITION, &coord(x, y), 0).0
    }

    /// The probe's `at_row`: the row blanked, the cursor at its start.
    fn at_row(&mut self, row: i16) {
        self.fill_char(STD_OUTPUT, 0x20, W as u32, 0, row);
        assert_eq!(self.set_cursor(STD_OUTPUT, 0, row), NtStatus::SUCCESS);
    }

    /// The probe's `clear_screen`.
    fn clear_screen(&mut self) {
        self.fill_char(STD_OUTPUT, 0x20, (W * H) as u32, 0, 0);
        assert_eq!(self.set_cursor(STD_OUTPUT, 0, 0), NtStatus::SUCCESS);
    }

    /// `ReadConsoleOutputCharacterW` of `n` cells at `x, y` through `h`.
    fn chars_at(&mut self, h: Handle, x: i16, y: i16, n: u32) -> (NtStatus, String) {
        let mut v = coord(x, y);
        v.extend(u32s(&[n, 0]));
        let (s, got) = self.oc(h, oo::READ_CHARS, &v, 2 * u64::from(n));
        let k = got.unwrap_or(0) as usize;
        (s, text(&self.m.read_vec(OUTB, 2 * k).unwrap()))
    }

    /// The probe's `screen_row`: the row, trailing spaces trimmed.
    fn screen_row(&mut self, row: i16) -> String {
        let (s, t) = self.chars_at(STD_OUTPUT, 0, row, W as u32);
        assert_eq!(s, NtStatus::SUCCESS);
        t.trim_end_matches(' ').to_string()
    }

    /// `GetConsoleScreenBufferInfoEx` of `h`.
    fn info_of(&mut self, h: Handle) -> Vec<u8> {
        let (s, _) = self.oc(h, op::GET_SCREEN_INFO, &[], con::SCREEN_INFO_SIZE as u64);
        assert_eq!(s, NtStatus::SUCCESS);
        self.m.read_vec(OUTB, con::SCREEN_INFO_SIZE).unwrap()
    }

    /// The probe's `screen_cursor`.
    fn cursor(&mut self, h: Handle) -> (i16, i16) {
        let v = self.info_of(h);
        let at = con::screen_info::CURSOR;
        (i16::from_le_bytes([v[at], v[at + 1]]), i16::from_le_bytes([v[at + 2], v[at + 3]]))
    }

    /// `ReadConsoleOutputAttribute` of `n` cells.
    fn attrs_at(&mut self, x: i16, y: i16, n: u32) -> Vec<u16> {
        let mut v = coord(x, y);
        v.extend(n.to_le_bytes());
        let k = self.o_ok(STD_OUTPUT, oo::READ_ATTRS, &v, 2 * u64::from(n)).unwrap() as usize;
        self.m.read_vec(OUTB, 2 * k).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
    }

    /// `WriteConsoleOutputCharacterW`: the status and the count.
    fn woc(&mut self, s: &str, x: i16, y: i16) -> (NtStatus, Option<u32>) {
        let mut v = coord(x, y);
        v.extend(0u32.to_le_bytes());
        v.extend(units(s));
        self.oc(STD_OUTPUT, oo::WRITE_CHARS, &v, 0)
    }

    fn o_open(&mut self, name: &str) -> Handle {
        let (s, h) = self.create(
            0,
            name,
            acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE | acc::SYNCHRONIZE,
            disp::FILE_OPEN,
            opt::FILE_SYNCHRONOUS_IO_NONALERT,
        );
        assert_eq!(s, NtStatus::SUCCESS, "{name}");
        h
    }
}

// ------------------------------------------------------------ r1 write

#[test]
fn the_write_family_follows_r1() {
    let (mut t, master) = with_console("cout-write", 80, 25);
    // `write-mode-default out=0x7`, `write-text n=5`, `write-zero n=0`,
    // `write-input-handle 0 6 n=77` (the count untouched).
    let (s, m) = t.oc(STD_OUTPUT, op::GET_MODE, &[], 4);
    assert_eq!((s, t.m.read_u32(OUTB).unwrap(), m), (NtStatus::SUCCESS, 0x7, None));
    t.clear_screen();
    t.at_row(1);
    assert_eq!(t.wr("hello"), 5);
    assert_eq!(t.oc(STD_OUTPUT, oo::WRITE, &[], 0), (NtStatus::SUCCESS, Some(0)));
    assert_eq!(t.oc(STD_INPUT, oo::WRITE, &units("x"), 0), (NtStatus::INVALID_HANDLE, None));
    // `write-screen-<seq>-<mode>`: (cursor, row, next row for lf).
    for m in [0x3u32, 0xb, 0x7, 0xf] {
        t.o_mode(STD_OUTPUT, 0x7);
        t.clear_screen();
        assert_eq!(t.o_mode(STD_OUTPUT, m), NtStatus::SUCCESS);
        let dnar = m & 0x8 != 0;
        let cases: [(&str, (i16, i16), &str); 5] = [
            ("a\nb", if dnar { (7, 2) } else { (1, 2) }, "12345a"),
            ("\t", (8, 3), "12345"),
            ("\x08", (4, 5), "12345"),
            ("\r", (0, 7), "12345"),
            ("\x07", (5, 9), "12345"),
        ];
        let mut row = 1;
        for (j, (seq, cur, line)) in cases.iter().enumerate() {
            t.at_row(row);
            t.wr("12345");
            t.wr(seq);
            assert_eq!(t.cursor(STD_OUTPUT), *cur, "mode {m:#x} case {j}");
            assert_eq!(t.screen_row(row), *line, "mode {m:#x} case {j}");
            if j == 0 {
                assert_eq!(t.screen_row(row + 1), if dnar { "      b" } else { "b" }, "mode {m:#x}");
            }
            row += 2;
        }
    }
    // `write-screen-vt-on` and `-vt-off`.
    t.o_mode(STD_OUTPUT, 0x7);
    t.clear_screen();
    t.at_row(2);
    t.wr("A\x1b[1mB\x1b[0mC");
    assert_eq!((t.cursor(STD_OUTPUT), t.screen_row(2)), ((3, 2), "ABC".into()));
    assert_eq!(t.attrs_at(0, 2, 3), [0x7, 0xF, 0x7]);
    t.o_mode(STD_OUTPUT, 0x3);
    t.at_row(4);
    t.wr("A\x1b[1mB\x1b[0mC");
    assert_eq!((t.cursor(STD_OUTPUT), t.screen_row(4)), ((11, 4), "A\u{2190}[1mB\u{2190}[0mC".into()));
    assert_eq!(t.attrs_at(0, 4, 3), [0x7, 0x7, 0x7]);
    // `write-wrap-85-*` and `write-screen-wrap-*`.
    let w85 = "w".repeat(85);
    for (m, cur, next) in [(0x3, (5, 6), "wwwww"), (0x1, (5, 5), ""), (0x7, (5, 6), "wwwww"), (0x5, (79, 5), "")] {
        t.o_mode(STD_OUTPUT, 0x7);
        t.clear_screen();
        t.o_mode(STD_OUTPUT, m);
        t.at_row(5);
        assert_eq!(t.wr(&w85), 85);
        assert_eq!((t.cursor(STD_OUTPUT), t.screen_row(5), t.screen_row(6)), (cur, "w".repeat(80), next.into()));
    }
    // `write-big-a n=65536`, `-big-w n=32768`, `-big-file n=65536`.
    t.o_mode(STD_OUTPUT, 0x7);
    assert_eq!(t.o_ok(STD_OUTPUT, oo::WRITE_A, &[b'x'; 65536], 0), Some(65536));
    assert_eq!(t.o_ok(STD_OUTPUT, oo::WRITE, &units(&"y".repeat(32768)), 0), Some(32768));
    assert_eq!(t.write(STD_OUTPUT, &[b'x'; 65536], None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 65536);
    let got = master.take_when(|b| b.iter().filter(|&&c| c == b'x').count() >= 131072);
    assert_eq!(got.iter().filter(|&&c| c == b'y').count(), 32768, "every write reached the terminal");
    // `write-null-count 1 0`: no ReturnLength.
    t.clear_screen();
    t.m.write(IN, &units("z")).unwrap();
    let c = RawCall::new(Sysno::MinwineConsole, &[STD_OUTPUT.0, oo::WRITE as u64, IN, 2, 0, 0, 0]);
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(t.screen_row(0), "z");
}

#[test]
fn the_terminal_gets_utf8_wraps_and_mode_sequences() {
    let (mut t, master) = with_console("cout-bytes", 80, 25);
    // Text and a new line: `\r\n` (the output side is minwine's once the
    // mode is set, D653 item 2); BEL passes.
    t.o_mode(STD_OUTPUT, 0x7);
    t.wr("h\u{e9}\n\x07");
    assert_eq!(master.take_when(|b| b.ends_with(b"\x07")), "h\u{e9}\r\n\x07".as_bytes());
    // DECAWM when the wrap bit changes (D653 item 2); nothing when not.
    t.o_mode(STD_OUTPUT, 0x5);
    assert_eq!(master.take_when(|b| b.ends_with(b"l")), b"\x1b[?7l");
    t.o_mode(STD_OUTPUT, 0x4);
    t.o_mode(STD_OUTPUT, 0x7);
    assert_eq!(master.take_when(|b| b.ends_with(b"h")), b"\x1b[?7h");
    // CUP (D653 item 3: `SetConsoleCursorPosition`), DECTCEM
    // (`SetConsoleCursorInfo`).
    t.set_cursor(STD_OUTPUT, 4, 2);
    assert_eq!(master.take_when(|b| b.ends_with(b"H")), b"\x1b[3;5H");
    assert_eq!(t.oc(STD_OUTPUT, op::SET_CURSOR_INFO, &u32s(&[25, 0]), 0).0, NtStatus::SUCCESS);
    assert_eq!(master.take_when(|b| b.ends_with(b"l")), b"\x1b[?25l");
    assert_eq!(t.oc(STD_OUTPUT, op::SET_CURSOR_INFO, &u32s(&[25, 1]), 0).0, NtStatus::SUCCESS);
    assert_eq!(master.take_when(|b| b.ends_with(b"h")), b"\x1b[?25h");
    // VT off: ESC is "←" on the terminal too.
    t.o_mode(STD_OUTPUT, 0x3);
    t.wr("\x1b[1m");
    assert_eq!(master.take_when(|b| b.ends_with(b"m")), "\u{2190}[1m".as_bytes());
    // Unprocessed (and no wrap: DECAWM off): the glyph (D658 item 3).
    t.o_mode(STD_OUTPUT, 0x0);
    t.wr("a\u{1}\nb");
    assert_eq!(master.take_when(|b| b.ends_with(b"b")), "\x1b[?7la\u{263a}\u{25d9}b".as_bytes());
    // SetConsoleTextAttribute: the next character's SGR.
    t.o_mode(STD_OUTPUT, 0x7);
    assert_eq!(t.oc(STD_OUTPUT, oo::SET_TEXT_ATTRIBUTE, &0x1Eu32.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    t.wr("Y");
    assert_eq!(master.take_when(|b| b.ends_with(b"Y")), b"\x1b[?7h\x1b[0;93;44mY");
}

// ------------------------------------------------------------ r1 cp

#[test]
fn the_cp_family_follows_r1() {
    let (mut t, _master) = with_console("cout-cp", 80, 25);
    t.clear_screen();
    let mut row = 1;
    // (code page, the C3 A9 row, the 82 row, the split row)
    for (cp, c3a9, x82, split) in [
        (437, ("\u{251c}\u{2310}", 2), ("\u{e9}", 1), ("\u{251c}\u{2310}", 2)),
        (65001, ("\u{e9}", 1), ("\u{fffd}", 1), ("\u{e9}", 1)),
    ] {
        t.o_cp(cp);
        for (bytes, want) in [(&b"\xc3\xa9"[..], c3a9), (&b"\x82"[..], x82)] {
            for file in [false, true] {
                t.at_row(row);
                if file {
                    assert_eq!(t.write(STD_OUTPUT, bytes, None), NtStatus::SUCCESS);
                    assert_eq!(t.info(), bytes.len() as u64, "`cp-wf-*` n");
                } else {
                    assert_eq!(t.o_ok(STD_OUTPUT, oo::WRITE_A, bytes, 0), Some(bytes.len() as u32), "`cp-wca-*` n");
                }
                assert_eq!((t.screen_row(row), t.cursor(STD_OUTPUT)), (want.0.into(), (want.1, row)), "{cp} {bytes:?}");
                row += 1;
            }
        }
        // `cp-wca-split-*`, `cp-wf-split-*`: each write n=1.
        for file in [false, true] {
            t.at_row(row);
            for b in [b"\xc3", b"\xa9"] {
                if file {
                    assert_eq!(t.write(STD_OUTPUT, b, None), NtStatus::SUCCESS);
                    assert_eq!(t.info(), 1);
                } else {
                    assert_eq!(t.o_ok(STD_OUTPUT, oo::WRITE_A, b, 0), Some(1));
                }
            }
            assert_eq!((t.screen_row(row), t.cursor(STD_OUTPUT)), (split.0.into(), (split.1, row)), "{cp} split");
            row += 1;
        }
    }
    assert_eq!(row, 13, "`cp-screen-wf-split-65001-cursor 1,12`");
}

// ------------------------------------------------------------ r1 size, read, conio, modes

#[test]
fn the_size_screen_lines_follow_r1() {
    let (mut t, master) = with_console("cout-size", 80, 25);
    // `size-screen-csbi-cursor 0,0`.
    assert_eq!(t.cursor(STD_OUTPUT), (0, 0));
    // `size-set-cursor-*` and their `-screen-` cursors.
    for (k, (x, y), ok) in
        [((5, 5), true), ((79, 24), true), ((80, 0), false), ((0, 25), false), ((-1, 0), false), ((0, 1000), false)]
            .into_iter()
            .enumerate()
            .map(|(k, (p, o))| (k, p, o))
    {
        let s = t.set_cursor(STD_OUTPUT, x, y);
        assert_eq!(s, if ok { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER }, "set-cursor-{k}");
        assert_eq!(t.cursor(STD_OUTPUT), if k == 0 { (5, 5) } else { (79, 24) }, "set-cursor-{k}");
    }
    assert_eq!(master.take_when(|b| b.ends_with(b"\x1b[25;80H")), b"\x1b[6;6H\x1b[25;80H");
    // The resize to 100×30: `size-screen-csbi-after-resize-cursor 79,24`,
    // the cells kept by coordinate.
    t.woc("keep", 0, 0);
    sys::tty::set_window_size(t.b.console().unwrap().tty().unwrap(), sys::tty::WinSize { cols: 100, rows: 30 })
        .unwrap();
    let v = t.info_of(STD_OUTPUT);
    assert_eq!((v[4], v[6]), (100, 30));
    assert_eq!(t.cursor(STD_OUTPUT), (79, 24));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 4).1, "keep");
    assert_eq!(t.chars_at(STD_OUTPUT, 96, 29, 4).1, "    ");
    // A smaller terminal: the cursor moved inside.
    sys::tty::set_window_size(t.b.console().unwrap().tty().unwrap(), sys::tty::WinSize { cols: 40, rows: 10 }).unwrap();
    assert_eq!(t.cursor(STD_OUTPUT), (39, 9));
    // SetConsoleScreenBufferSize: the shadow follows, bounded.
    assert_eq!(t.oc(STD_OUTPUT, op::SET_BUFFER_SIZE, &coord(120, 40), 0).0, NtStatus::SUCCESS);
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 4).1, "keep");
    assert_eq!(t.woc("far", 117, 39), (NtStatus::SUCCESS, Some(3)));
    assert_eq!(t.oc(STD_OUTPUT, op::SET_BUFFER_SIZE, &coord(0x7FFF, 0x7FFF), 0).0, NtStatus::NO_MEMORY);
}

#[test]
fn the_read_screen_echo_lines_follow_r1() {
    let (mut t, master) = with_console("cout-echo", 80, 25);
    let c = t.b.console().unwrap().clone();
    let typed = |t: &mut T, bytes: &[u8]| {
        c.take_input();
        let before = sys::tty::pending_bytes(c.tty().unwrap()).unwrap();
        (&master.writer).write_all(bytes).unwrap();
        let t0 = Instant::now();
        while sys::tty::pending_bytes(c.tty().unwrap()).unwrap() < before + bytes.len() {
            assert!(t0.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut hdr = vec![0u8; rh::SIZE];
        hdr[rh::IO_STATUS..rh::IO_STATUS + 8].copy_from_slice(&IOSB.to_le_bytes());
        let (s, _) = t.oc(STD_INPUT, iop::READ, &hdr, 128);
        assert_eq!(s, NtStatus::SUCCESS);
        text(&t.m.read_vec(OUTB, t.info() as usize).unwrap())
    };
    // `read-screen-echo-on e1`: the echo went through the output path.
    t.clear_screen();
    assert_eq!(t.oc(STD_INPUT, op::SET_MODE, &0x7u32.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    t.at_row(20);
    assert_eq!(typed(&mut t, b"e1\r"), "e1\r\n");
    assert_eq!(t.screen_row(20), "e1");
    assert_eq!(t.cursor(STD_OUTPUT), (0, 21));
    // No second carriage return reaches the terminal (OPOST is off).
    assert!(contains(&master.take_after(50), b"e1\r\n"));
    // `read-screen-echo-off (empty)`.
    assert_eq!(t.oc(STD_INPUT, op::SET_MODE, &0x3u32.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    t.at_row(21);
    assert_eq!(typed(&mut t, b"e2\r"), "e2\r\n");
    assert_eq!(t.screen_row(21), "");
    assert_eq!(t.cursor(STD_OUTPUT), (0, 21));
}

#[test]
fn the_conio_screen_lines_follow_r1_through_the_console_writes() {
    // r1 `conio-screen-getch (empty)`, `-getche m`, `-putters ...`: UCRT's
    // conio writes through WriteConsoleW (slice 7's entries); the shadow
    // shows what those writes leave.
    let (mut t, _master) = with_console("cout-conio", 80, 25);
    t.clear_screen();
    t.at_row(2);
    assert_eq!(t.screen_row(2), "");
    t.at_row(4);
    t.wr("m");
    assert_eq!(t.screen_row(4), "m");
    t.at_row(6);
    for s in ["P", "P", "P", "\u{e9}", "\u{e9}", "\u{e9}", "cs", "cs", "cw", "cw", "42-ab", "42-ab"] {
        t.wr(s);
    }
    assert_eq!(t.screen_row(6), "PPP\u{e9}\u{e9}\u{e9}cscscwcw42-ab42-ab");
    assert_eq!(t.screen_row(7), "");
}

#[test]
fn a_new_screen_buffer_has_its_own_mode() {
    // r1 `modes-new-buffer mode=1,0,0x7`, `-set now=0x1 std-out=0x7`.
    let (mut t, _master) = with_console("cout-newmode", 80, 25);
    let sb = new_buffer(&mut t);
    assert_eq!(t.oc(sb, op::GET_MODE, &[], 4).0, NtStatus::SUCCESS);
    assert_eq!(t.m.read_u32(OUTB).unwrap(), 0x7);
    assert_eq!(t.o_mode(sb, 0x1), NtStatus::SUCCESS);
    t.oc(sb, op::GET_MODE, &[], 4);
    assert_eq!(t.m.read_u32(OUTB).unwrap(), 0x1);
    t.oc(STD_OUTPUT, op::GET_MODE, &[], 4);
    assert_eq!(t.m.read_u32(OUTB).unwrap(), 0x7);
}

fn new_buffer(t: &mut T) -> Handle {
    let access = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;
    let (s, _) = t.oc(Handle::NULL, oo::CREATE_SCREEN_BUFFER, &u32s(&[access, 0, 1]), 8);
    assert_eq!(s, NtStatus::SUCCESS);
    Handle(t.m.read_u64(OUTB).unwrap())
}

// ------------------------------------------------------------ r2

#[test]
fn the_write_unprocessed_family_follows_r2() {
    let (mut t, master) = with_console("cout-unproc", 80, 25);
    t.clear_screen();
    for m in [0x0, 0x2] {
        assert_eq!(t.o_mode(STD_OUTPUT, m), NtStatus::SUCCESS);
        for c in (0u16..0x20).chain([0x7F]) {
            t.at_row(2);
            let s: Vec<u8> = [u16::from(b'a'), c, u16::from(b'b')].iter().flat_map(|u| u.to_le_bytes()).collect();
            assert_eq!(t.o_ok(STD_OUTPUT, oo::WRITE, &s, 0), Some(3));
            // `write-unprocessed-screen-<c>-<m> a<c>b `, cursor 3,2.
            let (_, got) = t.chars_at(STD_OUTPUT, 0, 2, 4);
            assert_eq!(got.encode_utf16().collect::<Vec<_>>(), [0x61, c, 0x62, 0x20], "{c:#x} {m:#x}");
            assert_eq!(t.cursor(STD_OUTPUT), (3, 2), "{c:#x} {m:#x}");
        }
    }
    let bytes = master.take_after(50);
    assert!(contains(&bytes, "a\u{2302}b".as_bytes()), "0x7F's glyph: {bytes:?}");
    assert!(contains(&bytes, "a\u{2190}b".as_bytes()), "ESC's glyph");
}

#[test]
fn the_screen_family_follows_r2() {
    let (mut t, master) = with_console("cout-screen", 80, 25);
    // `screen-csbi size=80,25 attr=0x7 window=0,0,79,24 max=80,25`, cursor 0,0.
    let v = t.info_of(STD_OUTPUT);
    let w = |at: usize| i16::from_le_bytes([v[at], v[at + 1]]);
    use con::screen_info as si;
    assert_eq!((w(si::SIZE), w(si::SIZE + 2), w(si::ATTRIBUTES)), (80, 25, 0x7));
    assert_eq!((w(si::WINDOW), w(si::WINDOW + 2), w(si::WINDOW + 4), w(si::WINDOW + 6)), (0, 0, 79, 24));
    assert_eq!((w(si::MAXIMUM_WINDOW), w(si::MAXIMUM_WINDOW + 2)), (80, 25));
    assert_eq!(t.cursor(STD_OUTPUT), (0, 0));
    // WriteConsoleOutputCharacterW: `woc-across n=5`, the top untouched,
    // the cursor not moved; `woc-row-end n=6` on the next row; outside 87.
    t.clear_screen();
    assert_eq!(t.woc("0123456789", W - 5, H - 1), (NtStatus::SUCCESS, Some(5)));
    assert_eq!(t.chars_at(STD_OUTPUT, W - 5, H - 1, 5).1, "01234");
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 5).1, "     ");
    assert_eq!(t.cursor(STD_OUTPUT), (0, 0));
    assert_eq!(t.woc("abcdef", W - 3, 1), (NtStatus::SUCCESS, Some(6)));
    assert_eq!(t.chars_at(STD_OUTPUT, W - 3, 1, 3).1, "abc");
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 2, 3).1, "def");
    for (x, y) in [(W, 0), (0, H), (-1, 0)] {
        assert_eq!(t.woc("zz", x, y), (NtStatus::INVALID_PARAMETER, None), "woc-outside {x},{y}");
    }
    // The terminal got CUP + text + the cursor back (D653 item 4).
    let bytes = master.take_when(|b| contains(b, b"\x1b[2;78Habc\x1b[3;1Hdef\x1b[1;1H"));
    assert!(contains(&bytes, b"\x1b[25;76H01234\x1b[1;1H"), "{bytes:?}");
    // Fills: `fill-char-past count=20 n=5`, `-all count=2100 n=2000`,
    // `-outside n=0`; the same for attributes.
    t.clear_screen();
    assert_eq!(t.fill_char(STD_OUTPUT, u16::from(b'F'), 20, W - 5, H - 1), (NtStatus::SUCCESS, Some(5)));
    assert_eq!(t.chars_at(STD_OUTPUT, W - 5, H - 1, 5).1, "FFFFF");
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 5).1, "     ");
    assert_eq!(t.fill_char(STD_OUTPUT, u16::from(b'G'), 2100, 0, 0), (NtStatus::SUCCESS, Some(2000)));
    assert_eq!(t.chars_at(STD_OUTPUT, W - 5, H - 1, 5).1, "GGGGG");
    t.clear_screen();
    assert_eq!(t.fill_char(STD_OUTPUT, u16::from(b'H'), 5, 0, H), (NtStatus::SUCCESS, Some(0)));
    assert_eq!(t.fill_attr(0x1E, 20, W - 5, H - 1), (NtStatus::SUCCESS, Some(5)));
    assert_eq!(t.attrs_at(W - 5, H - 1, 5), [0x1E; 5]);
    assert_eq!(t.attrs_at(0, 0, 5), [0x7; 5]);
    assert_eq!(t.fill_attr(0x1E, 2100, 0, 0), (NtStatus::SUCCESS, Some(2000)));
    assert_eq!(t.attrs_at(W - 5, H - 1, 5), [0x1E; 5]);
    assert_eq!(t.fill_attr(0x1E, 5, 0, H), (NtStatus::SUCCESS, Some(0)));
    t.fill_attr(0x7, 2000, 0, 0);
    // ReadConsoleOutputCharacterW: `roc-past n=3 xyz`, `roc-outside n=0`.
    t.clear_screen();
    t.woc("xyz", W - 3, H - 1);
    assert_eq!(t.chars_at(STD_OUTPUT, W - 3, H - 1, 10), (NtStatus::SUCCESS, "xyz".into()));
    let mut v = coord(0, H);
    v.extend(u32s(&[5, 0]));
    assert_eq!(t.oc(STD_OUTPUT, oo::READ_CHARS, &v, 10), (NtStatus::SUCCESS, Some(0)));
    // ReadConsoleOutputW (NT side: the clipped region and its cells; the
    // caller's grid is kernelbase's): `rco-far region=78,23,79,24
    // cells=AB../CD..`, `rco-near region=0,0,1,1`.
    t.clear_screen();
    t.woc("AB", W - 2, H - 2);
    t.woc("CD", W - 2, H - 1);
    t.woc("ab", 0, 0);
    t.woc("cd", 0, 1);
    let read_rect = |t: &mut T, r: Vec<u8>| -> (Vec<i16>, String) {
        let mut i = r;
        i.extend(0u32.to_le_bytes());
        assert_eq!(t.oc(STD_OUTPUT, oo::READ_RECT, &i, 0x1000).0, NtStatus::SUCCESS);
        let out = t.m.read_vec(OUTB, 8).unwrap();
        let c: Vec<i16> = out.chunks(2).map(|p| i16::from_le_bytes([p[0], p[1]])).collect();
        let n = ((c[2] - c[0] + 1) * (c[3] - c[1] + 1)) as usize;
        let cells = t.m.read_vec(OUTB + 8, 4 * n).unwrap();
        (c, cells.chunks(4).map(|p| char::from(p[0])).collect())
    };
    assert_eq!(read_rect(&mut t, rect(W - 2, H - 2, W + 1, H + 1)), (vec![78, 23, 79, 24], "ABCD".into()));
    assert_eq!(read_rect(&mut t, rect(-2, -2, 1, 1)), (vec![0, 0, 1, 1], "abcd".into()));
    // WriteConsoleOutputW: `wco-far` 78,23 "ab", 78,24 "ef" (the clipped
    // part of a 4×4 'a'..'p' grid kernelbase gives); `wco-near`.
    t.clear_screen();
    let write_rect = |t: &mut T, r: Vec<u8>, cells: &str| -> Vec<i16> {
        let mut i = r;
        i.extend(0u32.to_le_bytes());
        for ch in cells.chars() {
            i.extend((ch as u16).to_le_bytes());
            i.extend(7u16.to_le_bytes());
        }
        assert_eq!(t.oc(STD_OUTPUT, oo::WRITE_RECT, &i, 8).0, NtStatus::SUCCESS);
        t.m.read_vec(OUTB, 8).unwrap().chunks(2).map(|p| i16::from_le_bytes([p[0], p[1]])).collect()
    };
    assert_eq!(write_rect(&mut t, rect(W - 2, H - 2, W + 1, H + 1), "abcdefghijklmnop"), [78, 23, 79, 24]);
    assert_eq!(
        (t.chars_at(STD_OUTPUT, W - 2, H - 2, 2).1, t.chars_at(STD_OUTPUT, W - 2, H - 1, 2).1),
        ("ab".into(), "ef".into())
    );
    assert_eq!(write_rect(&mut t, rect(-2, -2, 1, 1), "abcdefghijklmnop"), [0, 0, 1, 1]);
    assert_eq!((t.chars_at(STD_OUTPUT, 0, 0, 2).1, t.chars_at(STD_OUTPUT, 0, 1, 2).1), ("kl".into(), "op".into()));
    // ScrollConsoleScreenBufferW: `screen-scroll-0..6`, `-scroll-clip-0..6`
    // and their fill attributes.
    let scroll_setup = |t: &mut T| {
        t.clear_screen();
        for r in 0..6 {
            t.woc(&char::from(b'A' + r as u8).to_string().repeat(8), 0, r);
        }
    };
    let scroll = |t: &mut T, clip: Option<Vec<u8>>| {
        let mut i = rect(0, 1, 7, 3);
        i.extend(u32::from(clip.is_some()).to_le_bytes());
        i.extend(clip.unwrap_or(rect(0, 0, 0, 0)));
        i.extend(coord(2, 3));
        i.extend(u16::from(b'*').to_le_bytes());
        i.extend(0x1Eu16.to_le_bytes());
        i.extend(0u32.to_le_bytes());
        assert_eq!(t.oc(STD_OUTPUT, oo::SCROLL, &i, 0).0, NtStatus::SUCCESS);
    };
    let rows = |t: &mut T| (0..7).map(|r| t.chars_at(STD_OUTPUT, 0, r, 10).1).collect::<Vec<_>>();
    scroll_setup(&mut t);
    scroll(&mut t, None);
    assert_eq!(
        rows(&mut t),
        ["AAAAAAAA  ", "********  ", "********  ", "**BBBBBBBB", "EECCCCCCCC", "FFDDDDDDDD", "          "]
    );
    assert_eq!(t.attrs_at(0, 1, 4), [0x1E; 4]);
    scroll_setup(&mut t);
    scroll(&mut t, Some(rect(0, 0, W - 1, 3)));
    assert_eq!(
        rows(&mut t),
        ["AAAAAAAA  ", "********  ", "********  ", "**BBBBBBBB", "EEEEEEEE  ", "FFFFFFFF  ", "          "]
    );
    assert_eq!(t.attrs_at(0, 1, 4), [0x1E; 4]);
    t.fill_attr(0x7, 2000, 0, 0);
    // `screen-text-attr now=0x1e`, `-text-attr-attr 0x1e 0x1e 0x1e 0x7`.
    t.clear_screen();
    assert_eq!(t.oc(STD_OUTPUT, oo::SET_TEXT_ATTRIBUTE, &0x1Eu32.to_le_bytes(), 0).0, NtStatus::SUCCESS);
    let v = t.info_of(STD_OUTPUT);
    assert_eq!(u16::from_le_bytes([v[si::ATTRIBUTES], v[si::ATTRIBUTES + 1]]), 0x1E);
    t.at_row(10);
    t.wr("xyz");
    assert_eq!(t.attrs_at(0, 10, 4), [0x1E, 0x1E, 0x1E, 0x7]);
    t.oc(STD_OUTPUT, oo::SET_TEXT_ATTRIBUTE, &0x7u32.to_le_bytes(), 0);
    // A second buffer: `new-buffer`, `csbi-old`, `csbi-new` (80,25, 0x7,
    // cursor 0,0), CONOUT$ before, active, back.
    t.clear_screen();
    let sb = new_buffer(&mut t);
    t.woc("OLD", 0, 0);
    let mut v = coord(0, 0);
    v.extend(0u32.to_le_bytes());
    v.extend(units("NEW"));
    assert_eq!(t.oc(sb, oo::WRITE_CHARS, &v, 0), (NtStatus::SUCCESS, Some(3)));
    for h in [STD_OUTPUT, sb] {
        let v = t.info_of(h);
        let w = |at: usize| i16::from_le_bytes([v[at], v[at + 1]]);
        assert_eq!((w(si::SIZE), w(si::SIZE + 2), w(si::ATTRIBUTES), w(si::WINDOW + 4)), (80, 25, 0x7, 79));
        assert_eq!(t.cursor(h), (0, 0));
    }
    let conout = |t: &mut T| {
        let h = t.o_open(r"\??\CONOUT$");
        t.oc(h, op::GET_MODE, &[], 4);
        let m = t.m.read_u32(OUTB).unwrap();
        let s = t.chars_at(h, 0, 0, 3).1;
        assert_eq!(t.close(h), NtStatus::SUCCESS);
        (m, s)
    };
    assert_eq!(conout(&mut t), (0x7, "OLD".into()));
    let _ = master.take_after(20);
    assert_eq!(t.oc(sb, oo::SET_ACTIVE, &[], 0).0, NtStatus::SUCCESS);
    let alt = master.take_when(|b| b.ends_with(b"\x1b[?25h"));
    assert!(alt.starts_with(b"\x1b[?1049h\x1b[0m\x1b[2J"), "{alt:?}");
    assert!(contains(&alt, b"\x1b[1;1HNEW"), "the new buffer rendered");
    assert_eq!(t.cursor(STD_OUTPUT), (0, 0), "`csbi-old-inactive-cursor 0,0`");
    assert_eq!(t.cursor(sb), (0, 0));
    assert_eq!(conout(&mut t), (0x7, "NEW".into()), "`conout-new-active NEW`");
    // Writes to the inactive first buffer reach only its shadow.
    t.wr("Z");
    assert_eq!(master.take_after(30), b"");
    assert_eq!(t.oc(STD_OUTPUT, oo::SET_ACTIVE, &[], 0).0, NtStatus::SUCCESS);
    let back = master.take_when(|b| b.ends_with(b"\x1b[?25h"));
    assert!(back.starts_with(b"\x1b[?1049l"), "{back:?}");
    assert!(contains(&back, b"ZLD"), "its changed cells shown again: {back:?}");
    assert_eq!(conout(&mut t), (0x7, "ZLD".into()), "`conout-back OLD` (then this case's Z)");
    // The buffer goes with its last handle once inactive; its slot is
    // free for another.
    assert_eq!(t.close(sb), NtStatus::SUCCESS);
    let again = new_buffer(&mut t);
    assert_eq!(t.chars_at(again, 0, 0, 3).1, "   ");
}

// ------------------------------------------------------------ the terminal's state

#[test]
fn the_output_side_is_taken_at_the_first_output_mode_and_restored() {
    let pty = sys::tty::open_pty().unwrap();
    let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    assert!(cooked.output_returns());
    let mut t = T::new("cout-termios");
    t.m.map(IN, 0x2_0000).map(OUTB, 0x1_0000);
    t.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    t.b.console().unwrap().start_pseudoconsole();
    let master = Master::new(pty.master);
    let _ = master.take_when(|b| b.len() >= 10);
    // Before: the terminal's ONLCR does a new line's return (D653 item 2):
    // minwine sends `\n`, the master reads the line discipline's `\r\n`.
    t.wr("a\nb");
    assert_eq!(master.take_when(|b| b.ends_with(b"b")), b"a\r\nb");
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked);
    // An output SetConsoleMode takes the output side: OPOST off, input
    // untouched; minwine writes the return itself.
    assert_eq!(t.o_mode(STD_OUTPUT, 0x7), NtStatus::SUCCESS);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked.raw_output());
    t.wr("c\nd");
    assert_eq!(master.take_when(|b| b.ends_with(b"d")), b"c\r\nd");
    // DISABLE_NEWLINE_AUTO_RETURN: a line feed alone.
    assert_eq!(t.o_mode(STD_OUTPUT, 0xF), NtStatus::SUCCESS);
    t.wr("e\nf");
    assert_eq!(master.take_when(|b| b.ends_with(b"f")), b"e\nf");
    // The last process to leave restores the saved state, both sides.
    drop(t);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked);
}

/// A console on an owned PTY, not started as a pseudoconsole (a user's
/// terminal, D653 item 3), its master and the PTY's cooked state.
fn user_terminal(name: &str) -> (T, Master, std::os::fd::OwnedFd, sys::tty::Termios) {
    let pty = sys::tty::open_pty().unwrap();
    sys::tty::set_window_size(pty.master.as_fd(), sys::tty::WinSize { cols: 80, rows: 25 }).unwrap();
    let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    let mut t = T::new(name);
    t.m.map(IN, 0x2_0000).map(OUTB, 0x1_0000);
    t.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    (t, Master::new(pty.master), pty.slave, cooked)
}

fn queries(b: &[u8]) -> usize {
    b.windows(4).filter(|w| w == b"\x1b[6n").count()
}

#[test]
fn a_session_that_only_writes_never_asks_for_the_cursor() {
    // D653 item 3: writes go to the terminal at once, the shadow assuming
    // column 0 of the last row; no query, no wait, no termios change.
    let (mut t, master, slave, cooked) = user_terminal("cout-pure");
    let t0 = Instant::now();
    t.wr("ab\ncd");
    assert_eq!(t.o_ok(STD_OUTPUT, oo::WRITE_A, b"ef", 0), Some(2));
    assert_eq!(t.write(STD_OUTPUT, b"gh", None), NtStatus::SUCCESS);
    assert!(t0.elapsed() < crate::console::output::CURSOR_QUERY, "{:?}", t0.elapsed());
    assert_eq!(sys::tty::tcgetattr(slave.as_fd()).unwrap(), cooked);
    let got = master.take_when(|b| b.ends_with(b"gh"));
    assert_eq!((queries(&got), &got[..]), (0, &b"ab\r\ncdefgh"[..]), "the PTY's ONLCR returns");
    drop(t);
    assert_eq!(master.take_after(50), b"", "nothing at exit either");
    assert_eq!(sys::tty::tcgetattr(slave.as_fd()).unwrap(), cooked);
}

#[test]
fn a_call_that_needs_the_cursor_asks_once_and_rebases() {
    // D653 item 3: GetConsoleScreenBufferInfo asks (`ESC [ 6 n`), the
    // report re-bases the cursor, the cells stay; it asks only once.
    let (mut t, master, slave, cooked) = user_terminal("cout-cpr");
    t.wr("x");
    let answer = {
        let mut w = master.writer.try_clone().unwrap();
        let got = master.got.clone();
        std::thread::spawn(move || {
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(5) {
                if contains(&got.lock().unwrap(), b"\x1b[6n") {
                    w.write_all(b"\x1b[7;12R").unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };
    assert_eq!(t.cursor(STD_OUTPUT), (11, 6));
    answer.join().unwrap();
    // The write's cell at the assumed start is kept (the approximation).
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 24, 1).1, "x");
    assert_eq!(master.take_when(|b| b.len() >= 5), b"x\x1b[6n", "no clear, one query");
    // The terminal's modes are back as they were (it was cooked).
    assert_eq!(sys::tty::tcgetattr(slave.as_fd()).unwrap(), cooked);
    // Output goes on from there; no second query.
    t.wr("y");
    assert_eq!(t.cursor(STD_OUTPUT), (12, 6));
    assert_eq!(t.chars_at(STD_OUTPUT, 11, 6, 1).1, "y");
    assert_eq!(queries(&master.take_after(30)), 0);
}

#[test]
fn without_a_report_the_assumed_cursor_stays() {
    // ReadConsoleOutputCharacterW asks too; no reply within 200 ms: the
    // cursor stays where the writes put it from column 0 of the last row.
    let (mut t, master, _slave, _cooked) = user_terminal("cout-nocpr");
    t.wr("ab");
    let t0 = Instant::now();
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 24, 2), (NtStatus::SUCCESS, "ab".into()));
    let spent = t0.elapsed();
    assert!(spent >= crate::console::output::CURSOR_QUERY && spent < Duration::from_secs(3), "{spent:?}");
    assert_eq!(t.cursor(STD_OUTPUT), (2, 24));
    let got = master.take_when(|b| b.ends_with(b"\x1b[6n"));
    assert_eq!((queries(&got), &got[..]), (1, &b"ab\x1b[6n"[..]));
    assert_eq!(queries(&master.take_after(30)), 0);
}

#[test]
fn a_pseudoconsole_never_asks() {
    let (mut t, master) = with_console("cout-pseudo-noask", 80, 25);
    t.wr("z");
    assert_eq!(t.cursor(STD_OUTPUT), (1, 0));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 1).1, "z");
    assert_eq!(queries(&master.take_after(30)), 0);
}

#[test]
fn every_attached_process_sees_the_shadow() {
    let (mut t, _master) = with_console("cout-shared", 80, 25);
    t.clear_screen();
    t.woc("shared", 3, 4);
    let mut other = T::new("cout-shared-2");
    other.m.map(IN, 0x2_0000).map(OUTB, 0x1_0000);
    other.b.attach_existing_console(t.b.console().unwrap()).unwrap();
    let h = other.o_open(r"\??\CONOUT$");
    assert_eq!(other.chars_at(h, 3, 4, 6).1, "shared");
    let mut v = coord(0, 0);
    v.extend(0u32.to_le_bytes());
    v.extend(units("from-2"));
    assert_eq!(other.oc(h, oo::WRITE_CHARS, &v, 0).1, Some(6));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 6).1, "from-2");
}

// ------------------------------------------------------------ arguments

#[test]
fn output_call_malicious_arguments() {
    let (mut t, _master) = with_console("cout-args", 80, 25);
    let read_only = {
        let (s, h) = t.create(0, r"\??\CONOUT$", acc::FILE_GENERIC_READ | acc::SYNCHRONIZE, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    };
    let write_only = {
        let (s, h) = t.create(0, r"\??\CONOUT$", acc::FILE_GENERIC_WRITE | acc::SYNCHRONIZE, disp::FILE_OPEN, 0);
        assert_eq!(s, NtStatus::SUCCESS);
        h
    };
    let ok = (NtStatus::SUCCESS, None);
    let fill = [coord(0, 0), u32s(&[1, 0, 0x20])].concat();
    let rc = [coord(0, 0), u32s(&[1, 0])].concat();
    let ra = [coord(0, 0), u32s(&[1])].concat();
    let rr = [rect(0, 0, 0, 0), u32s(&[0])].concat();
    let wr = [rect(0, 0, 0, 0), u32s(&[0, 0x0007_0041])].concat();
    let sc = [rect(0, 0, 0, 0), u32s(&[0]), rect(0, 0, 0, 0), coord(1, 1), u32s(&[0x0007_0020, 0])].concat();
    let cases: Vec<(u32, Vec<u8>, u64)> = vec![
        (oo::WRITE, units("a"), 0),
        (oo::WRITE_A, b"a".to_vec(), 0),
        (oo::READ_CHARS, rc.clone(), 2),
        (oo::READ_ATTRS, ra.clone(), 2),
        (oo::WRITE_CHARS, [coord(0, 0), u32s(&[0]), units("a")].concat(), 0),
        (oo::WRITE_ATTRS, [coord(0, 0), 7u16.to_le_bytes().to_vec()].concat(), 0),
        (oo::FILL, fill.clone(), 0),
        (oo::READ_RECT, rr.clone(), 12),
        (oo::WRITE_RECT, wr.clone(), 8),
        (oo::SCROLL, sc.clone(), 0),
        (oo::SET_TEXT_ATTRIBUTE, 7u32.to_le_bytes().to_vec(), 0),
    ];
    for (o, input, out) in &cases {
        // Each works on an output handle ...
        assert_eq!(t.oc(STD_OUTPUT, *o, input, *out).0, NtStatus::SUCCESS, "op {o}");
        // ... and is 6 on an input handle, a file, a stale or pseudo handle.
        for h in [STD_INPUT, Handle(0x1234), Handle::CURRENT_PROCESS] {
            assert_eq!(t.oc(h, *o, input, *out).0, NtStatus::INVALID_HANDLE, "op {o} {h:?}");
        }
        // Too short an input (or a wrong length) is 87.
        if !matches!(*o, oo::WRITE_A | oo::WRITE_ATTRS) {
            assert_eq!(t.oc(STD_OUTPUT, *o, &input[..input.len() - 1], *out).0, NtStatus::INVALID_PARAMETER, "op {o}");
        }
        // The access the call needs (GENERIC_WRITE for writes and fills).
        let other = if oo::needs_write(*o) { read_only } else { write_only };
        assert_eq!(t.oc(other, *o, input, *out).0, NtStatus::ACCESS_DENIED, "op {o}");
    }
    // NULL input with a length: an access violation.
    let c = RawCall::new(Sysno::MinwineConsole, &[STD_OUTPUT.0, oo::WRITE as u64, 0, 4, 0, 0, RET]);
    assert_eq!(t.call(c), NtStatus::ACCESS_VIOLATION);
    // Bad flags and kinds.
    assert_eq!(
        t.oc(STD_OUTPUT, oo::READ_CHARS, &[coord(0, 0), u32s(&[1, 4])].concat(), 2).0,
        NtStatus::INVALID_PARAMETER
    );
    assert_eq!(t.oc(STD_OUTPUT, oo::FILL, &[coord(0, 0), u32s(&[1, 3, 0])].concat(), 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(
        t.oc(STD_OUTPUT, oo::WRITE_RECT, &[rect(1, 0, 0, 0), u32s(&[0])].concat(), 8).0,
        NtStatus::INVALID_PARAMETER
    );
    // Output too small for the region's cells.
    assert_eq!(
        t.oc(STD_OUTPUT, oo::READ_RECT, &[rect(0, 0, 9, 9), u32s(&[0])].concat(), 64).0,
        NtStatus::BUFFER_TOO_SMALL
    );
    // A source outside the buffer.
    let far = [rect(100, 100, 101, 101), u32s(&[0]), rect(0, 0, 0, 0), coord(0, 0), u32s(&[0x20, 0])].concat();
    assert_eq!(t.oc(STD_OUTPUT, oo::SCROLL, &far, 0).0, NtStatus::INVALID_PARAMETER);
    // CreateConsoleScreenBuffer: flags other than CONSOLE_TEXTMODE_BUFFER,
    // a short input, no room for the handle; past MAX_SCREENS no memory.
    let a = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;
    assert_eq!(t.oc(Handle::NULL, oo::CREATE_SCREEN_BUFFER, &u32s(&[a, 0, 2]), 8).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.oc(Handle::NULL, oo::CREATE_SCREEN_BUFFER, &u32s(&[a, 0]), 8).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.oc(Handle::NULL, oo::CREATE_SCREEN_BUFFER, &u32s(&[a, 0, 1]), 4).0, NtStatus::BUFFER_TOO_SMALL);
    let made: Vec<Handle> = (1..crate::console::MAX_SCREENS).map(|_| new_buffer(&mut t)).collect();
    assert_eq!(t.oc(Handle::NULL, oo::CREATE_SCREEN_BUFFER, &u32s(&[a, 0, 1]), 8).0, NtStatus::NO_MEMORY);
    for h in made {
        assert_eq!(t.close(h), NtStatus::SUCCESS);
    }
    let h = new_buffer(&mut t);
    assert_eq!(t.oc(h, oo::SET_ACTIVE, &[], 0), ok);
    assert_eq!(t.oc(STD_OUTPUT, oo::SET_ACTIVE, &[], 0), ok);
    assert_eq!(t.oc(STD_INPUT, oo::SET_ACTIVE, &[], 0).0, NtStatus::INVALID_HANDLE);
    // Without a console, every operation is 6.
    let mut none = T::new("cout-args-none");
    none.m.map(IN, 0x2_0000).map(OUTB, 0x1_0000);
    for (o, input, out) in &cases {
        assert_eq!(none.oc(STD_OUTPUT, *o, input, *out).0, NtStatus::INVALID_HANDLE, "op {o}");
    }
    assert_eq!(none.oc(Handle::NULL, oo::CREATE_SCREEN_BUFFER, &u32s(&[a, 0, 1]), 8).0, NtStatus::INVALID_HANDLE);
}

#[test]
fn ansi_forms_go_through_the_output_code_page() {
    let (mut t, _master) = with_console("cout-ansi", 80, 25);
    t.clear_screen();
    // WriteConsoleOutputCharacterA of 82 under 437: "é"; read back as A.
    let mut v = coord(0, 0);
    v.extend(rf::ANSI.to_le_bytes());
    v.push(0x82);
    assert_eq!(t.oc(STD_OUTPUT, oo::WRITE_CHARS, &v, 0), (NtStatus::SUCCESS, Some(1)));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 0, 1).1, "\u{e9}");
    let mut r = coord(0, 0);
    r.extend(u32s(&[1, rf::ANSI]));
    assert_eq!(t.oc(STD_OUTPUT, oo::READ_CHARS, &r, 1), (NtStatus::SUCCESS, Some(1)));
    assert_eq!(t.m.read_vec(OUTB, 1).unwrap(), [0x82]);
    // FillConsoleOutputCharacterA, under 65001 a lone byte ≥ 0x80 is U+FFFD.
    let fill = [coord(0, 1), u32s(&[2, oo::fill::CHAR_A, 0x82])].concat();
    assert_eq!(t.oc(STD_OUTPUT, oo::FILL, &fill, 0), (NtStatus::SUCCESS, Some(2)));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 1, 2).1, "\u{e9}\u{e9}");
    t.o_cp(65001);
    assert_eq!(t.oc(STD_OUTPUT, oo::FILL, &fill, 0), (NtStatus::SUCCESS, Some(2)));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 1, 2).1, "\u{fffd}\u{fffd}");
    // WriteConsoleOutputCharacterA under 65001 counts bytes.
    let mut v = coord(0, 2);
    v.extend(rf::ANSI.to_le_bytes());
    v.extend("a\u{e9}".as_bytes());
    assert_eq!(t.oc(STD_OUTPUT, oo::WRITE_CHARS, &v, 0), (NtStatus::SUCCESS, Some(3)));
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 2, 2).1, "a\u{e9}");
    // WriteConsoleOutputA's cells.
    let mut w = rect(0, 3, 0, 3);
    w.extend(rf::ANSI.to_le_bytes());
    w.extend(u32s(&[0x0007_0041]));
    assert_eq!(t.oc(STD_OUTPUT, oo::WRITE_RECT, &w, 8).0, NtStatus::SUCCESS);
    assert_eq!(t.chars_at(STD_OUTPUT, 0, 3, 1).1, "A");
}
