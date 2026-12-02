//! M9 Task 40 slice 2 (D651): the console object over an owned PTY, never
//! the user's terminal. Each case names the line of native run r1
//! (`docs/m9-evidence/task40-console-r1-windows/`) it follows. Calls go
//! through the real decoder over mock memory.

use std::io::{Read, Write};
use std::os::fd::AsFd;

use nt_types::console::{self as con, op, screen_info as si};
use nt_types::file::{device, fs_class, info_class as ic};

use super::*;
use crate::console::defaults;

const IN: u64 = BUF + 0x8000;
const OUTB: u64 = BUF + 0x9000; // up to 0x7000 bytes
const RET: u64 = OUT + 8;
const READ: u32 = acc::FILE_GENERIC_READ;
const WRITE: u32 = acc::FILE_GENERIC_WRITE;
const BOTH: u32 = acc::FILE_GENERIC_READ | acc::FILE_GENERIC_WRITE;

/// A test process with a console on an owned PTY of `cols`×`rows`, its
/// three std handles console handles, and the PTY's master.
fn with_console(name: &str, cols: u16, rows: u16) -> (T, std::fs::File) {
    let pty = sys::tty::open_pty().unwrap();
    sys::tty::set_window_size(pty.master.as_fd(), sys::tty::WinSize { cols, rows }).unwrap();
    let mut t = T::new(name);
    let title: Vec<u16> = r"C:\app\Prog.exe".encode_utf16().collect();
    t.b.create_console(pty.slave, &title, [true; 3]).unwrap();
    // As a pseudoconsole starts (D653 item 3), as r1's ran.
    t.b.console().unwrap().start_pseudoconsole();
    let mut master = std::fs::File::from(pty.master);
    assert_eq!(drain(&mut master, 10), b"\x1b[2J\x1b[m\x1b[H");
    (t, master)
}

/// Read what the console wrote to its terminal, until `want` bytes came.
fn drain(master: &mut std::fs::File, want: usize) -> Vec<u8> {
    let mut got = Vec::new();
    let mut buf = [0u8; 256];
    while got.len() < want {
        let n = master.read(&mut buf).unwrap();
        assert!(n > 0, "the terminal closed");
        got.extend(&buf[..n]);
    }
    got
}

impl T {
    /// `MinwineConsole(h, op, input at IN, output of `out_len` at OUTB,
    /// return length at RET)`; the output is patterned with 0xEE first.
    fn con(&mut self, h: Handle, op: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.m.write(IN, input).unwrap();
        self.m.write(OUTB, &[0xEE; 256]).unwrap();
        self.m.write_u32(RET, 0xEEEE_EEEE).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { IN };
        let out_ptr = if out_len == 0 { 0 } else { OUTB };
        self.call(RawCall::new(
            Sysno::MinwineConsole,
            &[h.0, op as u64, input_ptr, input.len() as u64, out_ptr, out_len, RET],
        ))
    }

    fn con_u32(&mut self, h: Handle, op: u32, input: &[u8]) -> Result<u32, NtStatus> {
        match self.con(h, op, input, 4) {
            NtStatus::SUCCESS => Ok(self.m.read_u32(OUTB).unwrap()),
            s => Err(s),
        }
    }

    fn mode(&mut self, h: Handle) -> Result<u32, NtStatus> {
        self.con_u32(h, op::GET_MODE, &[])
    }

    fn set_mode(&mut self, h: Handle, m: u32) -> NtStatus {
        self.con(h, op::SET_MODE, &m.to_le_bytes(), 0)
    }

    fn cp(&mut self, output: bool) -> u32 {
        self.con_u32(Handle::NULL, op::GET_CP, &(output as u32).to_le_bytes()).unwrap()
    }

    fn set_cp(&mut self, output: bool, cp: u32) -> NtStatus {
        let mut v = (output as u32).to_le_bytes().to_vec();
        v.extend(cp.to_le_bytes());
        self.con(Handle::NULL, op::SET_CP, &v, 0)
    }

    fn set_title(&mut self, s: &str) -> NtStatus {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.con(Handle::NULL, op::SET_TITLE, &units, 0)
    }

    /// The title (or the original title) with `cap` bytes of output, and
    /// the whole title's length.
    fn title(&mut self, original: bool, cap: u64) -> (String, u32) {
        assert_eq!(self.con(Handle::NULL, op::GET_TITLE, &(original as u32).to_le_bytes(), cap), NtStatus::SUCCESS);
        let len = self.m.read_u32(RET).unwrap();
        let n = (len as u64 * 2).min(cap & !1) as usize;
        let units: Vec<u16> =
            self.m.read_vec(OUTB, n).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        (String::from_utf16(&units).unwrap(), len)
    }

    /// `CONSOLE_SCREEN_BUFFER_INFOEX`.
    fn screen(&mut self, h: Handle) -> Result<Vec<u8>, NtStatus> {
        match self.con(h, op::GET_SCREEN_INFO, &[], con::SCREEN_INFO_SIZE as u64) {
            NtStatus::SUCCESS => Ok(self.m.read_vec(OUTB, con::SCREEN_INFO_SIZE).unwrap()),
            s => Err(s),
        }
    }

    fn open_console(&mut self, name: &str, access: u32, disposition: u32) -> (NtStatus, Handle) {
        self.create(0, name, access | acc::SYNCHRONIZE | acc::FILE_READ_ATTRIBUTES, disposition, SYNC)
    }

    /// Is `h` an input handle (`Some(false)`), an output handle
    /// (`Some(true)`), or not a console handle?
    fn console_kind(&self, h: Handle) -> Option<bool> {
        match &self.b.handles().get(h).ok()?.object {
            Object::Console(c) => Some(c.output),
            _ => None,
        }
    }
}

fn i16_at(v: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([v[off], v[off + 1]])
}

fn coord(x: i16, y: i16) -> Vec<u8> {
    [x.to_le_bytes(), y.to_le_bytes()].concat()
}

// ------------------------------------------------------------ no console

#[test]
fn without_a_console_every_name_and_call_is_an_invalid_handle() {
    // r1 `nocons-open`, `-ntopen`, `-mode-*`, `-cp-*`, `-title-*` (D57, D651
    // item 6): STATUS_INVALID_HANDLE, kernelbase's error 6.
    let mut t = T::new("con-none");
    assert!(t.b.console().is_none() && !t.b.startup_info().console);
    for name in [
        r"\??\CON",
        r"\??\CONIN$",
        r"\??\conout$",
        r"\Device\ConDrv\CurrentIn",
        r"\Device\ConDrv\CurrentOut",
        r"\Device\ConDrv\Console",
    ] {
        for access in [0, READ, WRITE, BOTH] {
            assert_eq!(t.open_console(name, access, disp::FILE_OPEN).0, NtStatus::INVALID_HANDLE, "{name}");
        }
    }
    for (h, o) in [
        (STD_INPUT, op::GET_MODE),
        (STD_OUTPUT, op::GET_SCREEN_INFO),
        (Handle::NULL, op::GET_CP),
        (Handle::NULL, op::GET_TITLE),
        (Handle::NULL, op::SET_TITLE),
        (Handle::NULL, 99),
    ] {
        assert_eq!(t.con(h, o, &[0; 4], 128), NtStatus::INVALID_HANDLE, "op {o}");
    }
    // The std handles stay the std streams.
    assert!(matches!(t.b.handles().get(STD_OUTPUT).unwrap().object, Object::StdStream(StdStream::Stdout)));
}

// ------------------------------------------------------------ startup

#[test]
fn startup_makes_each_terminal_std_descriptor_a_console_handle() {
    // D650 item 1: a terminal fd becomes a console handle (input for 0,
    // output for 1 and 2); a pipe stays the std stream. Here stdin is a
    // pipe and stdout and stderr the PTY's slave.
    let pty = sys::tty::open_pty().unwrap();
    let (r, _w) = sys::pipe::create(0).unwrap();
    let mut t = T::new("con-startup");
    t.b.streams.files = [
        Some(std::fs::File::from(r)),
        Some(std::fs::File::from(pty.slave.try_clone().unwrap())),
        Some(std::fs::File::from(pty.slave.try_clone().unwrap())),
    ];
    assert!(t.b.attach_host_console(&[]).unwrap());
    assert!(t.b.startup_info().console);
    assert_eq!(t.b.startup_info().std_handles, [STD_INPUT, STD_OUTPUT, STD_ERROR], "`std-rel other`");
    assert!(matches!(t.b.handles().get(STD_INPUT).unwrap().object, Object::StdStream(StdStream::Stdin)));
    assert_eq!((t.console_kind(STD_OUTPUT), t.console_kind(STD_ERROR)), (Some(true), Some(true)));
    for h in [STD_OUTPUT, STD_ERROR] {
        let e = t.b.handles().get(h).unwrap();
        assert!(e.inherit, "`handles-std-* hflags=0x1`");
        assert_eq!(e.access.0, crate::console::STD_ACCESS);
    }
    // The input of a console without a console stdin opens as CONIN$.
    let (s, h) = t.open_console(r"\??\CONIN$", READ, disp::FILE_OPEN);
    assert_eq!((s, t.console_kind(h)), (NtStatus::SUCCESS, Some(false)));

    // A terminal that is another console's is not this one's.
    let other = sys::tty::open_pty().unwrap();
    let mut t = T::new("con-startup-2");
    t.b.streams.files = [
        Some(std::fs::File::from(pty.slave.try_clone().unwrap())),
        Some(std::fs::File::from(other.slave.try_clone().unwrap())),
        None,
    ];
    assert!(t.b.attach_host_console(&[]).unwrap());
    assert_eq!(t.console_kind(STD_INPUT), Some(false));
    assert!(matches!(t.b.handles().get(STD_OUTPUT).unwrap().object, Object::StdStream(StdStream::Stdout)));
    assert!(matches!(t.b.handles().get(STD_ERROR).unwrap().object, Object::StdStream(StdStream::Stderr)));

    // No terminal: no console, D57's process byte for byte.
    let (r, w) = sys::pipe::create(0).unwrap();
    let mut t = T::new("con-startup-3");
    t.b.streams.files = [Some(std::fs::File::from(r)), Some(std::fs::File::from(w)), None];
    assert!(!t.b.attach_host_console(&[]).unwrap());
    assert!(t.b.console().is_none());
    assert!(matches!(t.b.handles().get(STD_OUTPUT).unwrap().object, Object::StdStream(StdStream::Stdout)));
}

// ------------------------------------------------------------ names

#[test]
fn the_console_names_open_by_access() {
    let (mut t, _m) = with_console("con-names", 80, 25);
    // `handles-open CONIN$|CONOUT$`: any access, share and disposition.
    for (name, output) in [(r"\??\CONIN$", false), (r"\??\conin$", false), (r"\??\CONOUT$", true)] {
        for access in [0, READ, WRITE, BOTH] {
            for d in [disp::FILE_OPEN, disp::FILE_OVERWRITE_IF, disp::FILE_CREATE, disp::FILE_SUPERSEDE] {
                let (s, h) = t.open_console(name, access, d);
                assert_eq!(s, NtStatus::SUCCESS, "{name} {access:#x} {d}");
                assert_eq!(t.info(), 0, "Information 0: CREATE_ALWAYS leaves error 0");
                assert_eq!(t.console_kind(h), Some(output));
                assert_eq!(t.close(h), NtStatus::SUCCESS);
            }
        }
    }
    // `handles-open CON`, `-ntopen \??\CON`: read is the input, write the
    // screen buffer, neither or both STATUS_INVALID_PARAMETER (87).
    for name in [r"\??\CON", r"\??\con", r"\Device\ConDrv\Console"] {
        let (s, h) = t.open_console(name, READ, disp::FILE_OPEN);
        assert_eq!((s, t.console_kind(h)), (NtStatus::SUCCESS, Some(false)), "{name}");
        let (s, h) = t.open_console(name, WRITE, disp::FILE_OVERWRITE_IF);
        assert_eq!((s, t.console_kind(h)), (NtStatus::SUCCESS, Some(true)), "{name}");
        assert_eq!(t.open_console(name, BOTH, disp::FILE_OPEN).0, NtStatus::INVALID_PARAMETER, "{name}");
        assert_eq!(t.open_console(name, 0, disp::FILE_OPEN).0, NtStatus::INVALID_PARAMETER, "{name}");
    }
    // `handles-ntopen \Device\ConDrv\CurrentIn|CurrentOut`.
    let (s, h) = t.open_console(r"\Device\ConDrv\CurrentIn", BOTH, disp::FILE_OPEN);
    assert_eq!((s, t.console_kind(h)), (NtStatus::SUCCESS, Some(false)));
    let (s, h) = t.open_console(r"\Device\ConDrv\CurrentOut", READ, disp::FILE_OPEN);
    assert_eq!((s, t.console_kind(h)), (NtStatus::SUCCESS, Some(true)));
    // An access without read data makes a handle the console calls refuse
    // (`handles-open ... kind=none`).
    let (_, h) = t.open_console(r"\??\CONOUT$", WRITE, disp::FILE_OPEN);
    assert_eq!(t.screen(h), Err(NtStatus::ACCESS_DENIED));
    let (_, h) = t.open_console(r"\??\CONIN$", 0, disp::FILE_OPEN);
    assert_eq!(t.mode(h), Err(NtStatus::ACCESS_DENIED));
    // Which buffer a handle is needs no access (`WriteConsoleW`'s check).
    assert_eq!(t.con_u32(h, op::HANDLE_KIND, &[]), Ok(0));
    let (_, h) = t.open_console(r"\??\CONOUT$", WRITE, disp::FILE_OPEN);
    assert_eq!(t.con_u32(h, op::HANDLE_KIND, &[]), Ok(1));
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    assert_eq!(t.con_u32(f, op::HANDLE_KIND, &[]), Err(NtStatus::INVALID_HANDLE));
}

// ------------------------------------------------------------ object queries

#[test]
fn a_console_handle_answers_the_file_queries_as_r1() {
    let (mut t, _m) = with_console("con-object", 80, 25);
    for h in [STD_INPUT, STD_OUTPUT] {
        // `handles-fs-device-*`: FILE_DEVICE_CONSOLE, characteristics 0x20000.
        let s =
            t.call(RawCall::new(Sysno::NtQueryVolumeInformationFile, &[h.0, IOSB, BUF, 8, fs_class::DEVICE as u64]));
        assert_eq!(s, NtStatus::SUCCESS);
        assert_eq!((t.m.read_u32(BUF).unwrap(), t.m.read_u32(BUF + 4).unwrap()), (device::CONSOLE, 0x2_0000));
        let s =
            t.call(RawCall::new(Sysno::NtQueryVolumeInformationFile, &[h.0, IOSB, BUF, 64, fs_class::VOLUME as u64]));
        assert_eq!(s, NtStatus::INVALID_DEVICE_REQUEST);
        // `handles-object-type-*`, `-object-name-*`.
        let mut obj = |class: u64| {
            assert_eq!(t.call(RawCall::new(Sysno::NtQueryObject, &[h.0, class, BUF, 0x200, OUT])), NtStatus::SUCCESS);
            let len = t.m.read_u32(BUF).unwrap() as usize & 0xFFFF;
            let at = t.m.read_u64(BUF + 8).unwrap();
            let units: Vec<u16> =
                t.m.read_vec(at, len).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16(&units).unwrap()
        };
        assert_eq!(obj(1), r"\Device\ConDrv");
        assert_eq!(obj(2), "File");
        // `-file-size-*`, `-file-info-*`, `-final-path-*`: 1 (INVALID_FUNCTION).
        for class in [ic::FILE_STANDARD_INFORMATION, ic::FILE_ALL_INFORMATION, ic::FILE_NAME_INFORMATION] {
            assert_eq!(t.query_file(h, class, 0x400), NtStatus::INVALID_DEVICE_REQUEST, "{class}");
        }
        // `-set-pointer-* 0 0`: the position is 0 and can be set.
        assert_eq!(t.query_file(h, ic::FILE_POSITION_INFORMATION, 8), NtStatus::SUCCESS);
        assert_eq!(t.m.read_u64(BUF).unwrap(), 0);
        assert_eq!(t.set_position(h, 0), NtStatus::SUCCESS);
        // Waits: an output handle is signalled; an input handle only while
        // input is there (D652 item 4, r1 `read-wait-before 258`).
        t.m.write_u64(BUF + 0xB000, 0).unwrap();
        let want = if h == STD_INPUT { NtStatus::TIMEOUT } else { NtStatus::SUCCESS };
        assert_eq!(t.call(RawCall::new(Sysno::NtWaitForSingleObject, &[h.0, 0, BUF + 0xB000])), want);
    }
    // `handles-flush-in 1 0`, `-flush-out 0 6`.
    let flush = |t: &mut T, h: Handle| t.call(RawCall::new(Sysno::NtFlushBuffersFile, &[h.0, IOSB]));
    assert_eq!(flush(&mut t, STD_INPUT), NtStatus::SUCCESS);
    assert_eq!(flush(&mut t, STD_OUTPUT), NtStatus::INVALID_HANDLE);
    // `handles-dup-*`: a duplicate works; the closed original is 6.
    for (h, mode) in [(STD_INPUT, defaults::INPUT_MODE), (STD_OUTPUT, defaults::OUTPUT_MODE)] {
        let c = RawCall::new(Sysno::NtDuplicateObject, &[u64::MAX, h.0, u64::MAX, OUT, 0, 0, 2]);
        assert_eq!(t.call(c), NtStatus::SUCCESS);
        let dup = Handle(t.m.read_u64(OUT).unwrap());
        assert_eq!(t.mode(dup), Ok(mode));
        assert_eq!(t.close(dup), NtStatus::SUCCESS);
        assert_eq!(t.mode(dup), Err(NtStatus::INVALID_HANDLE));
    }
}

#[test]
fn console_handles_read_and_write_the_terminal() {
    let (mut t, mut master) = with_console("con-io", 80, 25);
    // D651 item 1: the raw bytes until slice 3's conversion.
    assert_eq!(t.write(STD_OUTPUT, b"out", None), NtStatus::SUCCESS);
    assert_eq!(t.info(), 3);
    assert_eq!(t.write(STD_ERROR, b"err", None), NtStatus::SUCCESS);
    assert_eq!(drain(&mut master, 6), b"outerr");
    // The input is the console's cooked read (D652 item 3).
    master.write_all(b"typed\r").unwrap();
    let (s, data) = t.read(STD_INPUT, 64, None);
    assert_eq!((s, data.as_slice()), (NtStatus::SUCCESS, &b"typed\r\n"[..]));
    // The wrong direction.
    assert_eq!(t.write(STD_INPUT, b"x", None), NtStatus::ACCESS_DENIED);
    assert_eq!(t.read(STD_OUTPUT, 4, None).0, NtStatus::ACCESS_DENIED);
}

// ------------------------------------------------------------ modes

#[test]
fn modes_follow_r1() {
    let (mut t, _m) = with_console("con-modes", 80, 25);
    // `modes-default-*`.
    assert_eq!(t.mode(STD_INPUT), Ok(0x1F7));
    assert_eq!((t.mode(STD_OUTPUT), t.mode(STD_ERROR)), (Ok(0x7), Ok(0x7)));
    // `modes-set-in-*`: stored first, then checked; 0x20, 0x40 and 0x100
    // bring 0x80.
    for (v, ok, now) in [
        (0x1, true, 0x1),
        (0x4, false, 0x4),
        (0x20, true, 0xA0),
        (0x40, true, 0xC0),
        (0x100, true, 0x180),
        (0x200, true, 0x200),
        (0x0, true, 0x0),
        (0x3FF, true, 0x3FF),
        (0x400, false, 0x400),
        (0x1000, false, 0x1000),
        (0x8000_0000, false, 0x8000_0000),
        (0x5, false, 0x5),
        (0x84, false, 0x84),
        // `modes-set-outbits-on-in-*`: just input bits.
        (0x10, true, 0x10),
        (0x1F, true, 0x1F),
    ] {
        let want = if ok { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER };
        assert_eq!(t.set_mode(STD_INPUT, v), want, "in {v:#x}");
        assert_eq!(t.mode(STD_INPUT), Ok(now), "in {v:#x}");
    }
    // `modes-set-out-*`, `-inbits-on-out-*`: an undefined bit fails, the
    // mode unchanged.
    assert_eq!(t.set_mode(STD_OUTPUT, 0x7), NtStatus::SUCCESS);
    for (v, ok) in [(0x1, true), (0x10, true), (0x1F, true), (0xC, true), (0x0, true), (0x20, false), (0x1F7, false)] {
        let before = t.mode(STD_OUTPUT).unwrap();
        let want = if ok { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER };
        assert_eq!(t.set_mode(STD_OUTPUT, v), want, "out {v:#x}");
        assert_eq!(t.mode(STD_OUTPUT), Ok(if ok { v } else { before }), "out {v:#x}");
    }
    // `modes-shared-*`: every handle of a buffer shares its mode.
    let (_, conin) = t.open_console(r"\??\CONIN$", READ, disp::FILE_OPEN);
    let (_, conout) = t.open_console(r"\??\CONOUT$", BOTH, disp::FILE_OPEN);
    assert_eq!(t.set_mode(conin, 0x3), NtStatus::SUCCESS);
    assert_eq!(t.mode(STD_INPUT), Ok(0x3));
    assert_eq!(t.set_mode(STD_ERROR, 0x1), NtStatus::SUCCESS);
    assert_eq!((t.mode(STD_OUTPUT), t.mode(conout)), (Ok(0x1), Ok(0x1)));
    // `modes-file`, `-pipe-*`, `-nul`: 6.
    let f = t.open(r"\??\C:\app\Prog.exe", acc::GENERIC_READ);
    let (_, nul) = t.create(0, r"\??\NUL", RW, disp::FILE_OPEN, SYNC);
    for h in [f, nul, Handle::CURRENT_PROCESS, Handle(0x400), Handle::NULL] {
        assert_eq!(t.mode(h), Err(NtStatus::INVALID_HANDLE), "{h:?}");
        assert_eq!(t.set_mode(h, 0x1), NtStatus::INVALID_HANDLE, "{h:?}");
    }
    // A malformed mode.
    assert_eq!(t.con(STD_INPUT, op::SET_MODE, &[1, 0], 0), NtStatus::INVALID_PARAMETER);
}

// ------------------------------------------------------------ code pages

#[test]
fn code_pages_default_to_the_oem_code_page_and_take_the_valid_ones() {
    let (mut t, _m) = with_console("con-cp", 80, 25);
    // `cp-default in=437 out=437` (minwine's OEM code page, D314).
    assert_eq!((t.cp(false), t.cp(true)), (437, 437));
    for output in [false, true] {
        for cp in [65001, 437, 1252, 20127] {
            assert_eq!(t.set_cp(output, cp), NtStatus::SUCCESS, "{cp}");
            assert_eq!(t.cp(output), cp);
        }
        // `cp-set-*-1200`, `-0`, `-12345`: 87, unchanged; 932 is not a code
        // page minwine's IsValidCodePage accepts.
        for cp in [1200, 0, 12345, 932] {
            assert_eq!(t.set_cp(output, cp), NtStatus::INVALID_PARAMETER, "{cp}");
            assert_eq!(t.cp(output), 20127);
        }
    }
    assert_eq!(t.con(Handle::NULL, op::GET_CP, &2u32.to_le_bytes(), 4), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(Handle::NULL, op::SET_CP, &[0; 4], 0), NtStatus::INVALID_PARAMETER);
}

// ------------------------------------------------------------ title

#[test]
fn the_title_is_kept_reported_and_sent_to_the_terminal() {
    let (mut t, mut master) = with_console("con-title", 80, 25);
    assert_eq!(t.title(false, 256), (r"C:\app\Prog.exe".into(), 15), "the original title at first");
    // `title-set`: OSC 0 with the title in UTF-8.
    assert_eq!(t.set_title("m9 title \u{e9}"), NtStatus::SUCCESS);
    let want = "\x1b]0;m9 title \u{e9}\x07".as_bytes();
    assert_eq!(drain(&mut master, want.len()), want);
    // `title-get-w-*`: the whole length whatever fits.
    assert_eq!(t.title(false, 256), ("m9 title \u{e9}".into(), 10));
    assert_eq!(t.title(false, 8), ("m9 t".into(), 10));
    assert_eq!(t.title(false, 0), ("".into(), 10));
    assert_eq!(t.m.read_vec(OUTB, 1).unwrap()[0], 0xEE, "nothing written");
    // `title-original`: kept across SetConsoleTitle.
    assert_eq!(t.title(true, 256), (r"C:\app\Prog.exe".into(), 15));
    // `title-set-empty`, `-get-empty`.
    assert_eq!(t.set_title(""), NtStatus::SUCCESS);
    assert_eq!(drain(&mut master, 5), b"\x1b]0;\x07");
    assert_eq!(t.title(false, 256), ("".into(), 0));
    // `title-set-1000`, `-get-1000-w`.
    let long: String = (0..1000).map(|i| (b'a' + (i % 26) as u8) as char).collect();
    assert_eq!(t.set_title(&long), NtStatus::SUCCESS);
    assert_eq!(drain(&mut master, 1005).len(), 1005);
    assert_eq!(t.title(false, 4000), (long.clone(), 1000));
    // Control characters stay out of the sequence; the title keeps them.
    assert_eq!(t.set_title("a\x07b\x1bc"), NtStatus::SUCCESS);
    assert_eq!(drain(&mut master, 8), b"\x1b]0;abc\x07");
    assert_eq!(t.title(false, 64).0, "a\x07b\x1bc");
    // An odd byte count is not a title; an unknown title selector.
    assert_eq!(t.con(Handle::NULL, op::SET_TITLE, b"abc", 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(Handle::NULL, op::GET_TITLE, &2u32.to_le_bytes(), 64), NtStatus::INVALID_PARAMETER);
    // Above MAX_TITLE units the title is cut (the call carries at most
    // MAX_TRANSFER bytes, one unit more).
    let units: Vec<u8> = [b'x', 0].repeat(con::MAX_TRANSFER as usize / 2);
    let c = RawCall::new(Sysno::MinwineConsole, &[0, op::SET_TITLE as u64, BUF, units.len() as u64, 0, 0, 0]);
    t.m.write(BUF, &units).unwrap();
    // The terminal takes the long sequence while a thread reads it.
    let mut reader = master.try_clone().unwrap();
    let drained = std::thread::spawn(move || drain(&mut reader, con::MAX_TITLE + 5));
    assert_eq!(t.call(c), NtStatus::SUCCESS);
    assert_eq!(drained.join().unwrap().len(), con::MAX_TITLE + 5);
    let (_, len) = t.title(false, 0);
    assert_eq!(len as usize, con::MAX_TITLE);
}

// ------------------------------------------------------------ size

#[test]
fn the_screen_buffer_is_the_terminals_size_and_the_record_takes_changes() {
    let (mut t, master) = with_console("con-size", 80, 25);
    // `size-csbi`, `size-csbiex`.
    let v = t.screen(STD_OUTPUT).unwrap();
    assert_eq!(t.m.read_u32(OUTB).unwrap(), 96, "cbSize");
    assert_eq!((i16_at(&v, si::SIZE), i16_at(&v, si::SIZE + 2)), (80, 25));
    assert_eq!((i16_at(&v, si::CURSOR), i16_at(&v, si::CURSOR + 2)), (0, 0));
    assert_eq!(i16_at(&v, si::ATTRIBUTES), 0x7);
    assert_eq!(&v[si::WINDOW..si::WINDOW + 8], coord(0, 0).iter().chain(&coord(79, 24)).copied().collect::<Vec<_>>());
    assert_eq!((i16_at(&v, si::MAXIMUM_WINDOW), i16_at(&v, si::MAXIMUM_WINDOW + 2)), (80, 25));
    assert_eq!(i16_at(&v, si::POPUP_ATTRIBUTES), 0xF5);
    assert_eq!(u32::from_le_bytes(v[si::FULLSCREEN..si::FULLSCREEN + 4].try_into().unwrap()), 0);
    let colors: Vec<u32> = v[si::COLOR_TABLE..].chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    assert_eq!(colors, defaults::COLOR_TABLE);
    assert_eq!(colors[..3], [0xC0C0C, 0xDA3700, 0xEA113], "as r1 prints them");
    // `size-largest`: the terminal's size (D607: no display's).
    assert_eq!(t.con_u32(STD_OUTPUT, op::GET_LARGEST_WINDOW, &[]), Ok(80 | 25 << 16));
    // `size-cursor-info`.
    assert_eq!(t.con(STD_OUTPUT, op::GET_CURSOR_INFO, &[], 8), NtStatus::SUCCESS);
    assert_eq!((t.m.read_u32(OUTB).unwrap(), t.m.read_u32(OUTB + 4).unwrap()), (25, 1));
    let info = |size: u32, visible: u32| [size.to_le_bytes(), visible.to_le_bytes()].concat();
    assert_eq!(t.con(STD_OUTPUT, op::SET_CURSOR_INFO, &info(50, 0), 0), NtStatus::SUCCESS);
    assert_eq!(t.con(STD_OUTPUT, op::SET_CURSOR_INFO, &info(0, 1), 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(STD_OUTPUT, op::SET_CURSOR_INFO, &info(101, 1), 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(STD_OUTPUT, op::GET_CURSOR_INFO, &[], 8), NtStatus::SUCCESS);
    assert_eq!((t.m.read_u32(OUTB).unwrap(), t.m.read_u32(OUTB + 4).unwrap()), (50, 0));
    // `size-set-cursor-*`: inside the buffer, or 87.
    for (x, y, ok) in [(5, 5, true), (79, 24, true), (80, 0, false), (0, 25, false), (-1, 0, false), (0, 1000, false)] {
        let want = if ok { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER };
        assert_eq!(t.con(STD_OUTPUT, op::SET_CURSOR_POSITION, &coord(x, y), 0), want, "{x},{y}");
    }
    let v = t.screen(STD_OUTPUT).unwrap();
    assert_eq!((i16_at(&v, si::CURSOR), i16_at(&v, si::CURSOR + 2)), (79, 24));
    // `size-csbi-after-resize`: the terminal's new size, at the next query.
    sys::tty::set_window_size(master.as_fd(), sys::tty::WinSize { cols: 100, rows: 30 }).unwrap();
    let v = t.screen(STD_OUTPUT).unwrap();
    assert_eq!((i16_at(&v, si::SIZE), i16_at(&v, si::SIZE + 2)), (100, 30));
    assert_eq!((i16_at(&v, si::WINDOW + 4), i16_at(&v, si::WINDOW + 6)), (99, 29));
    // `size-set-buffer-size-*`: same and larger change the record, smaller
    // than the window is 87.
    for (x, y, ok) in [(100, 30, true), (120, 40, true), (40, 10, false), (0, 40, false)] {
        let want = if ok { NtStatus::SUCCESS } else { NtStatus::INVALID_PARAMETER };
        assert_eq!(t.con(STD_OUTPUT, op::SET_BUFFER_SIZE, &coord(x, y), 0), want, "{x},{y}");
    }
    let v = t.screen(STD_OUTPUT).unwrap();
    assert_eq!((i16_at(&v, si::SIZE), i16_at(&v, si::SIZE + 2)), (120, 40));
    assert_eq!((i16_at(&v, si::MAXIMUM_WINDOW), i16_at(&v, si::MAXIMUM_WINDOW + 2)), (100, 30));
    assert_eq!(sys::tty::window_size(master.as_fd()).unwrap().cols, 100, "never the user's terminal");
    // `size-set-window-*`: accepted, larger than the buffer too.
    let rect =
        |abs: u32, l: i16, tp: i16, r: i16, b: i16| [abs.to_le_bytes().to_vec(), coord(l, tp), coord(r, b)].concat();
    for (l, tp, r, b) in [(0, 0, 99, 29), (0, 0, 39, 9), (0, 0, 139, 49)] {
        assert_eq!(t.con(STD_OUTPUT, op::SET_WINDOW_INFO, &rect(1, l, tp, r, b), 0), NtStatus::SUCCESS);
        let v = t.screen(STD_OUTPUT).unwrap();
        assert_eq!(&v[si::WINDOW..si::WINDOW + 8], &rect(1, l, tp, r, b)[4..]);
    }
    assert_eq!(t.con(STD_OUTPUT, op::SET_WINDOW_INFO, &rect(0, 1, 1, -1, -1), 0), NtStatus::SUCCESS, "relative");
    let v = t.screen(STD_OUTPUT).unwrap();
    assert_eq!(&v[si::WINDOW..si::WINDOW + 8], &rect(1, 1, 1, 138, 48)[4..]);
    assert_eq!(t.con(STD_OUTPUT, op::SET_WINDOW_INFO, &rect(1, 5, 0, 4, 9), 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(STD_OUTPUT, op::SET_WINDOW_INFO, &rect(1, -1, 0, 4, 9), 0), NtStatus::INVALID_PARAMETER);
    // A screen-buffer call on an input handle, or with a short input.
    assert_eq!(t.screen(STD_INPUT), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.con(STD_INPUT, op::GET_LARGEST_WINDOW, &[], 4), NtStatus::INVALID_HANDLE);
    assert_eq!(t.con(STD_OUTPUT, op::SET_CURSOR_POSITION, &[0; 2], 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(STD_OUTPUT, op::SET_WINDOW_INFO, &[0; 8], 0), NtStatus::INVALID_PARAMETER);
}

#[test]
fn a_terminal_without_a_size_is_80_by_25() {
    let (mut t, _m) = with_console("con-size-0", 0, 0);
    let v = t.screen(STD_OUTPUT).unwrap();
    assert_eq!((i16_at(&v, si::SIZE), i16_at(&v, si::SIZE + 2)), (80, 25));
}

// ------------------------------------------------------------ arguments

#[test]
fn console_call_malicious_arguments() {
    let (mut t, _m) = with_console("con-args", 80, 25);
    // An output too small for the answer; none at all.
    assert_eq!(t.con(STD_INPUT, op::GET_MODE, &[], 3), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.con(STD_OUTPUT, op::GET_SCREEN_INFO, &[], 95), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.m.read_vec(OUTB, 1).unwrap()[0], 0xEE, "nothing written");
    assert_eq!(t.con(STD_OUTPUT, op::GET_SCREEN_INFO, &[], 0), NtStatus::BUFFER_TOO_SMALL);
    // An unknown operation; a stale, pseudo or forged handle; the wrong
    // object.
    assert_eq!(t.con(STD_INPUT, 0, &[], 4), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.con(STD_INPUT, 1000, &[], 4), NtStatus::INVALID_PARAMETER);
    let (_, h) = t.open_console(r"\??\CONIN$", READ, disp::FILE_OPEN);
    assert_eq!(t.close(h), NtStatus::SUCCESS);
    assert_eq!(t.mode(h), Err(NtStatus::INVALID_HANDLE), "stale");
    for h in [Handle::CURRENT_THREAD, Handle(u64::MAX - 5), Handle(con::CONNECTION_MARKER)] {
        assert_eq!(t.mode(h), Err(NtStatus::INVALID_HANDLE), "{h:?}");
    }
    let e = t.call(RawCall::new(Sysno::NtCreateEvent, &[OUT, 0x1F_0003, 0, 0, 0]));
    assert_eq!(e, NtStatus::SUCCESS);
    let ev = Handle(t.m.read_u64(OUT).unwrap());
    assert_eq!(t.mode(ev), Err(NtStatus::INVALID_HANDLE));
    // Unmapped, NULL and wrapping buffers; a misaligned return length.
    let c = |input, ilen, output, olen, ret| {
        RawCall::new(Sysno::MinwineConsole, &[STD_INPUT.0, op::GET_MODE as u64, input, ilen, output, olen, ret])
    };
    assert_eq!(t.call(c(0, 4, OUTB, 4, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(0, 0, 0, 4, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(RO, 4, OUTB, 4, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(0, 0, u64::MAX - 1, 4, 0)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.call(c(0, 0, RO, 4, 0)), NtStatus::ACCESS_VIOLATION, "the copy-out fails");
    assert_eq!(t.call(c(0, 0, OUTB, 4, OUT + 9)), NtStatus::DATATYPE_MISALIGNMENT);
    assert_eq!(t.call(c(0, 0x1_0001, OUTB, 4, 0)), NtStatus::INVALID_PARAMETER);
    let mut short = c(0, 0, OUTB, 4, 0);
    short.argc = 6;
    assert_eq!(t.call(short), NtStatus::INVALID_PARAMETER);
}

// ------------------------------------------------------------ the terminal's state

#[test]
fn the_last_process_to_detach_restores_the_saved_terminal_state() {
    let pty = sys::tty::open_pty().unwrap();
    let cooked = sys::tty::tcgetattr(pty.slave.as_fd()).unwrap();
    let mut t = T::new("con-termios");
    t.b.create_console(pty.slave.try_clone().unwrap(), &[], [true; 3]).unwrap();
    let mut other = T::new("con-termios-2");
    other.b.attach_existing_console(t.b.console().unwrap()).unwrap();
    assert_eq!(t.b.console().unwrap().processes(), (2, vec![8, 8]));
    // The first process to change the terminal saves it and owns it.
    assert!(t.b.console().unwrap().save_termios().unwrap());
    assert!(!other.b.console().unwrap().save_termios().unwrap(), "saved once");
    sys::tty::tcsetattr(pty.slave.as_fd(), &cooked.with_line_and_echo(false, false)).unwrap();
    // The first process to detach restores nothing; the last one does
    // (D652 item 1).
    drop(other);
    assert!(!sys::tty::tcgetattr(pty.slave.as_fd()).unwrap().canonical());
    assert_eq!(t.b.console().unwrap().processes().0, 1);
    drop(t);
    assert_eq!(sys::tty::tcgetattr(pty.slave.as_fd()).unwrap(), cooked, "restored");
}
