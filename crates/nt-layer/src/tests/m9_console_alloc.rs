//! M9 Task 40 slice 6 (D655, D658 item 5): allocation, attachment,
//! `FreeConsole`, the process list, headless consoles and the
//! pseudoconsole, over owned PTYs and pipes only. Each case names the line
//! of native runs r1 and r2 (`docs/m9-evidence/task40-console-r*-windows/`)
//! it follows. Calls go through the real decoder over mock memory.

use std::time::{Duration, Instant};

use nt_types::console::{self as con, alloc_flag, alloc_op as ao, alloc_result, input_op as iop, op, output_op as oo};

use super::inherit::{attach, child_with_std, fds_of};
use super::m9_pipes::Create;
use super::*;
use crate::inherit::StdSource;

const IN: u64 = BUF + 0x8000;
const OUTB: u64 = BUF + 0x9000;
const RET: u64 = OUT + 8;

impl T {
    /// `MinwineConsole(h, op, input at IN, output of `out_len` at OUTB,
    /// return length at RET)`.
    fn ac(&mut self, h: Handle, op: u32, input: &[u8], out_len: u64) -> NtStatus {
        self.m.write(IN, input).unwrap();
        self.m.write(OUTB, &[0xEE; 64]).unwrap();
        self.m.write_u32(RET, 0xEEEE_EEEE).unwrap();
        let input_ptr = if input.is_empty() { 0 } else { IN };
        let out_ptr = if out_len == 0 { 0 } else { OUTB };
        self.call(RawCall::new(
            Sysno::MinwineConsole,
            &[h.0, op as u64, input_ptr, input.len() as u64, out_ptr, out_len, RET],
        ))
    }

    /// `ALLOC` or `ATTACH`: the status, the result and the three handles.
    fn a_alloc_like(&mut self, op: u32, a: u32, null: u32) -> (NtStatus, u32, [Handle; 3]) {
        let input = [a.to_le_bytes(), null.to_le_bytes()].concat();
        let s = self.ac(Handle::NULL, op, &input, 32);
        let reply: nt_types::console::AllocReply = self.m.read_pod(GuestPtr::new(OUTB)).unwrap();
        (s, reply.result, reply.handles.map(Handle))
    }

    fn a_alloc(&mut self, flags: u32, null: u32) -> (NtStatus, u32, [Handle; 3]) {
        self.a_alloc_like(ao::ALLOC, flags, null)
    }

    fn a_attach(&mut self, pid: u32, null: u32) -> (NtStatus, [Handle; 3]) {
        let (s, _, h) = self.a_alloc_like(ao::ATTACH, pid, null);
        (s, h)
    }

    fn a_free(&mut self) -> NtStatus {
        self.ac(Handle::NULL, ao::FREE, &[], 0)
    }

    /// `GetConsoleProcessList` with room for `n` ids: the status, the count
    /// and the ids written.
    fn a_list(&mut self, n: u64) -> (NtStatus, u32, Vec<u32>) {
        let s = self.ac(Handle::NULL, ao::PROCESS_LIST, &[], 4 * n);
        let count = self.m.read_u32(RET).unwrap();
        let ids = GuestPtr::<u32>::new(OUTB);
        let ids = (0..n.min(count as u64) as usize).map(|i| self.m.read_pod(ids.add(i)).unwrap()).collect();
        (s, count, ids)
    }

    fn a_mode(&mut self, h: Handle) -> Result<u32, NtStatus> {
        match self.ac(h, op::GET_MODE, &[], 4) {
            NtStatus::SUCCESS => Ok(self.m.read_u32(OUTB).unwrap()),
            s => Err(s),
        }
    }

    fn a_kind(&self, h: Handle) -> Option<(bool, bool)> {
        let e = self.b.handles().get(h).ok()?;
        match &e.object {
            Object::Console(c) => Some((c.output, e.inherit)),
            _ => None,
        }
    }

    /// `WriteConsoleW` of `s` on `h`.
    fn a_write(&mut self, h: Handle, s: &str) -> NtStatus {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        self.ac(h, oo::WRITE, &units, 0)
    }

    /// `ReadConsoleOutputCharacterW` of `n` cells at (x, y).
    fn a_chars(&mut self, h: Handle, x: i16, y: i16, n: u32) -> String {
        let mut v = [x.to_le_bytes(), y.to_le_bytes()].concat();
        v.extend(n.to_le_bytes());
        v.extend(0u32.to_le_bytes());
        assert_eq!(self.ac(h, oo::READ_CHARS, &v, 2 * n as u64), NtStatus::SUCCESS);
        let got = self.m.read_u32(RET).unwrap() as usize;
        let units: Vec<u16> =
            self.m.read_vec(OUTB, 2 * got).unwrap().chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16(&units).unwrap()
    }

    fn a_count(&mut self, h: Handle) -> u32 {
        assert_eq!(self.ac(h, iop::GET_EVENT_COUNT, &[], 4), NtStatus::SUCCESS);
        self.m.read_u32(OUTB).unwrap()
    }
}

/// A key-down and key-up record of `ch`.
fn key_records(ch: char) -> Vec<u8> {
    let mut v = Vec::new();
    for down in [true, false] {
        let k = con::KeyEvent { down, repeat: 1, vk: 0, scan: 0, ch: ch as u16, state: 0 };
        v.extend(nt_types::abi::InputRecord::key(k).bytes());
    }
    v
}

#[test]
fn without_a_console_free_succeeds_and_the_list_is_an_invalid_handle() {
    // r1 `nocons-free 1 0`, `nocons-process-list 0 6`.
    let mut t = T::new("alloc-nocons");
    assert_eq!(t.a_free(), NtStatus::SUCCESS);
    assert_eq!(t.a_list(64).0, NtStatus::INVALID_HANDLE);
    // No family member has that id (r1 `attach-bogus 0 87`); a root
    // process's creator has no console minwine knows (6).
    t.b.family().unwrap();
    assert_eq!(t.a_attach(0x0FFF_FFFC, 0).0, NtStatus::INVALID_PARAMETER);
    assert_eq!(t.a_attach(con::ATTACH_PARENT_PROCESS, 0).0, NtStatus::INVALID_HANDLE);
    // Arguments.
    assert_eq!(t.ac(Handle::NULL, ao::ALLOC, &[0; 4], 32), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ac(Handle::NULL, ao::ALLOC, &[0; 8], 16), NtStatus::BUFFER_TOO_SMALL);
    assert!(t.b.console().is_none(), "a refused allocation made nothing");
}

/// r1 `alloc-*` and r2 `alloc-null-std-*`, in one process: a headless
/// console, its handles, `AllocConsole` while attached, `FreeConsole`, a
/// second one, and a windowless one.
#[test]
fn alloc_and_free_follow_r1_and_r2() {
    let mut t = T::new("alloc-free");
    t.b.family().unwrap();
    let me = t.b.process_id() as u32;
    // AllocConsole with every std slot NULL (r2 `alloc-null-std-alloc`):
    // three handles of their own, input then two outputs, inheritable.
    let (s, r, h) = t.a_alloc(0, 7);
    assert_eq!((s, r), (NtStatus::SUCCESS, alloc_result::NEW));
    assert_eq!(t.a_kind(h[0]), Some((false, true)));
    assert_eq!(t.a_kind(h[1]), Some((true, true)));
    assert_eq!(t.a_kind(h[2]), Some((true, true)));
    assert!(h[1] != h[2], "out-err=other");
    let c = t.b.console().unwrap().clone();
    assert!(c.tty().is_none(), "headless: no terminal was named (D655 item 2)");
    assert_eq!(c.processes(), (1, vec![me]), "alloc-process-list 1");
    // The defaults of a new console (r1 `inherit-grand-newconsole-*`).
    assert_eq!(t.a_mode(h[0]), Ok(0x1F7));
    assert_eq!(t.a_mode(h[1]), Ok(0x7));
    // A slot not NULL gets nothing (r1 `alloc-alloc-same`: kept).
    // While attached: 5, or with options result 2 (r1 `alloc-attached`,
    // `alloc-options-attached 0x0 result=2`).
    assert_eq!(t.a_alloc(0, 7).0, NtStatus::ACCESS_DENIED);
    let (s, r, again) = t.a_alloc(alloc_flag::OPTIONS, 7);
    assert_eq!((s, r, again), (NtStatus::SUCCESS, alloc_result::EXISTING, [Handle::NULL; 3]));
    assert_eq!(t.a_attach(me, 0).0, NtStatus::ACCESS_DENIED);
    // Headless output: the shadow changes, no terminal is involved.
    assert_eq!(t.a_write(h[1], "hi"), NtStatus::SUCCESS);
    assert_eq!(t.a_chars(h[1], 0, 0, 2), "hi");
    // Headless input: only WriteConsoleInput.
    assert_eq!(t.a_count(h[0]), 0);
    let mut recs = 0u32.to_le_bytes().to_vec();
    recs.extend(key_records('x'));
    assert_eq!(t.ac(h[0], iop::WRITE_INPUT, &recs, 0), NtStatus::SUCCESS);
    assert_eq!(t.a_count(h[0]), 2);
    // The family's member table names the console for AttachConsole.
    let fam = t.b.family().unwrap();
    assert!(matches!(fam.console_of_pid(me), Ok(Some((_, _, None)))));

    // FreeConsole (r1 `alloc-free`, `after-free-*`): the console handles
    // close, every console call is 6, the process list too.
    assert_eq!(t.a_free(), NtStatus::SUCCESS);
    for x in h {
        assert_eq!(t.b.handles().get(x).err(), Some(NtStatus::INVALID_HANDLE));
    }
    assert_eq!(t.a_mode(h[1]), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(t.a_list(64).0, NtStatus::INVALID_HANDLE);
    assert_eq!(t.open_console_name(r"\??\CONOUT$"), NtStatus::INVALID_HANDLE, "after-free-open-conout fail 6");
    assert!(c.is_detached());
    assert_eq!(c.processes().0, 0);
    assert_eq!(fam.console_of_pid(me), Ok(None));
    // A second FreeConsole succeeds (r1 `free-again 1 0`).
    assert_eq!(t.a_free(), NtStatus::SUCCESS);

    // AllocConsole after FreeConsole: a new console (r1
    // `alloc-after-free`); with only stdout NULL, only stdout gets one.
    let (s, r, h2) = t.a_alloc(0, 2);
    assert_eq!((s, r), (NtStatus::SUCCESS, alloc_result::NEW));
    assert_eq!(h2[0], Handle::NULL);
    assert_eq!(h2[2], Handle::NULL);
    assert_eq!(t.a_kind(h2[1]), Some((true, true)));
    assert!(!Arc::ptr_eq(t.b.console().unwrap(), &c), "a new console");
    assert_eq!(t.a_free(), NtStatus::SUCCESS);
    // AllocConsoleWithOptions, no window: result 1 (r1
    // `alloc-options-nowindow 0x0 result=1`), CREATE_NO_WINDOW's output
    // mode 0x3.
    let (s, r, h3) = t.a_alloc(alloc_flag::OPTIONS | alloc_flag::NO_WINDOW, 7);
    assert_eq!((s, r), (NtStatus::SUCCESS, alloc_result::NEW));
    assert_eq!(t.a_mode(h3[1]), Ok(0x3));
    assert_eq!(t.a_mode(h3[0]), Ok(0x1F7));
}

impl T {
    fn open_console_name(&mut self, name: &str) -> NtStatus {
        self.create(0, name, acc::GENERIC_WRITE | acc::SYNCHRONIZE, disp::FILE_OPEN, 0).0
    }
}

/// `AttachConsole(pid)` across two members of one family (D655 item 3): the
/// holder's console record reopens through `/proc`, both are listed, newest
/// first (r1 `attach-holder-process-list 2`); `ATTACH_PARENT_PROCESS` is
/// the creator; a process without a console is 6.
#[test]
fn attach_reopens_a_members_console_and_lists_newest_first() {
    let mut p = T::new("alloc-attach-p");
    let fam = p.b.family().unwrap();
    let parent = p.b.process_id() as u32;
    let export = p.b.export_inheritable(Some(&[]), 40, &[]).unwrap();
    let mut c =
        child_with_std(attach(&export), &export.records, fds_of(&export), "alloc-attach-c", [StdSource::Null; 3])
            .unwrap();
    export.commit();
    // The creator has no console yet: 6.
    assert_eq!(c.a_attach(con::ATTACH_PARENT_PROCESS, 0).0, NtStatus::INVALID_HANDLE);
    assert_eq!(c.a_attach(parent, 0).0, NtStatus::INVALID_HANDLE);
    let (s, _, ph) = p.a_alloc(0, 7);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(p.a_write(ph[1], "holder"), NtStatus::SUCCESS);
    let (s, ch) = c.a_attach(con::ATTACH_PARENT_PROCESS, 5);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(ch[1], Handle::NULL);
    assert_eq!(c.a_kind(ch[0]), Some((false, true)));
    assert_eq!(c.a_kind(ch[2]), Some((true, true)));
    // The console's state is visible (r1 `attach-holder-cp`, `-open-conout`).
    assert_eq!(c.a_chars(ch[2], 0, 0, 6), "holder");
    let (s, count, ids) = c.a_list(64);
    assert_eq!((s, count, ids), (NtStatus::SUCCESS, 2, vec![40, parent]), "newest first");
    // A buffer too small: the count needed, nothing written.
    let (s, count, _) = c.a_list(1);
    assert_eq!((s, count), (NtStatus::SUCCESS, 2));
    assert_eq!(c.m.read_u32(OUTB).unwrap(), 0xEEEE_EEEE);
    assert_eq!(fam.console_of_pid(40).unwrap().map(|(_, _, tty)| tty), Some(None));
    // The child leaves; the holder lists itself again.
    assert_eq!(c.a_free(), NtStatus::SUCCESS);
    assert_eq!(p.a_list(4).2, vec![parent]);
    // A process detached by FreeConsole can attach again by id.
    assert_eq!(c.a_attach(parent, 0).0, NtStatus::SUCCESS);
    assert_eq!(p.b.console().unwrap().processes().0, 2);
}

/// `CreatePseudoConsole` over two anonymous pipes (D655 item 4): the start
/// sequence reaches the output pipe; a process attached to its record
/// writes through it and reads what the input pipe carries; a resize
/// reaches the record with `WINDOW_BUFFER_SIZE_EVENT`; the close raises
/// `CTRL_CLOSE_EVENT` and ends the output pipe.
#[test]
fn a_pseudoconsole_relays_its_pipes_and_closes() {
    let mut t = T::new("pseudo");
    let (in_r, in_w) = t.anon(Create::default());
    let (out_r, out_w) = t.anon(Create::default());
    let req = |w: i16, h: i16, flags: u32, a: Handle, b: Handle| {
        let mut v = [w.to_le_bytes(), h.to_le_bytes()].concat();
        v.extend(flags.to_le_bytes());
        v.extend(a.0.to_le_bytes());
        v.extend(b.0.to_le_bytes());
        v
    };
    // E_INVALIDARG's cases: a zero size, a handle that is no pipe or file,
    // an undefined flag; a short output.
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(0, 25, 0, in_r, out_w), 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(80, -1, 0, in_r, out_w), 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(
        t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(80, 25, 0, Handle(0x7FF0), out_w), 8),
        NtStatus::INVALID_PARAMETER
    );
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(80, 25, 2, in_r, out_w), 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(80, 25, 0, in_r, out_w), 4), NtStatus::BUFFER_TOO_SMALL);
    // The output pipe's read end cannot be written: refused.
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(80, 25, 0, in_r, out_r), 8), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &req(80, 25, 0, in_r, out_w), 8), NtStatus::SUCCESS);
    let hpc = t.m.read_u64(OUTB).unwrap();
    assert_ne!(hpc, 0);
    assert!(t.b.console().is_none(), "the creator is not attached to it");
    // The caller may close its ends now (the probe does).
    assert_eq!(t.close(in_r), NtStatus::SUCCESS);
    assert_eq!(t.close(out_w), NtStatus::SUCCESS);
    // The start sequence of flags 0 (D653 item 3).
    let mut got = Vec::new();
    while got.len() < 10 {
        let (s, d) = t.read(out_r, 64, None);
        assert_eq!(s, NtStatus::SUCCESS);
        got.extend(d);
    }
    assert_eq!(got, b"\x1b[2J\x1b[m\x1b[H");

    // A process attached to it, as a child started with the attribute.
    let (record, tty) = t.b.pseudoconsole_source(hpc).unwrap();
    assert_eq!(t.b.pseudoconsole_source(hpc + 1).err(), Some(NtStatus::INVALID_PARAMETER));
    let mut c = T::new("pseudo-child");
    c.b.attach_console(record, Some(tty), 0).unwrap();
    c.b.console().unwrap().claim_title(&"C:\\app\\child.exe".encode_utf16().collect::<Vec<_>>());
    let (s, cout) = c.create(0, r"\??\CONOUT$", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    let (s, cin) = c.create(0, r"\??\CONIN$", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    let console = c.b.console().unwrap().clone();
    assert_eq!(console.processes().0, 1, "the child alone (r1 `alloc-process-list 1`)");
    assert_eq!(c.a_write(cout, "ok"), NtStatus::SUCCESS);
    let mut got = Vec::new();
    while !got.ends_with(b"ok") {
        got.extend(t.read(out_r, 64, None).1);
    }
    // Typed into the input pipe: records in the console's queue.
    assert_eq!(t.write(in_w, b"abc\r", None), NtStatus::SUCCESS);
    let t0 = Instant::now();
    while c.a_count(cin) < 8 {
        assert!(t0.elapsed() < Duration::from_secs(5), "the input never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    // ResizePseudoConsole: the record's size, and with ENABLE_WINDOW_INPUT
    // a WINDOW_BUFFER_SIZE_EVENT (r1 `size-resize-rec-0 type=0x4`).
    assert_eq!(c.ac(cin, op::SET_MODE, &0x1FFu32.to_le_bytes(), 0), NtStatus::SUCCESS);
    let mut v = hpc.to_le_bytes().to_vec();
    v.extend([100i16.to_le_bytes(), 30i16.to_le_bytes()].concat());
    assert_eq!(t.ac(Handle::NULL, ao::RESIZE_PSEUDO, &v, 0), NtStatus::SUCCESS);
    assert_eq!(c.a_count(cin), 9);
    assert_eq!(c.ac(cout, op::GET_LARGEST_WINDOW, &[], 4), NtStatus::SUCCESS);
    assert_eq!(c.m.read_u32(OUTB).unwrap(), 100 | 30 << 16);
    let mut bad = (hpc + 16).to_le_bytes().to_vec();
    bad.extend([100i16.to_le_bytes(), 30i16.to_le_bytes()].concat());
    assert_eq!(t.ac(Handle::NULL, ao::RESIZE_PSEUDO, &bad, 0), NtStatus::INVALID_PARAMETER);
    let mut zero = hpc.to_le_bytes().to_vec();
    zero.extend([0i16.to_le_bytes(), 30i16.to_le_bytes()].concat());
    assert_eq!(t.ac(Handle::NULL, ao::RESIZE_PSEUDO, &zero, 0), NtStatus::INVALID_PARAMETER);

    // ClosePseudoConsole: CTRL_CLOSE_EVENT to the attached process, which
    // leaves; the close returns once it has, before its 5 s.
    let pc = t.b.pseudoconsole(hpc).unwrap();
    let closer = std::thread::spawn(move || {
        let t0 = Instant::now();
        pc.close();
        t0.elapsed()
    });
    let t0 = Instant::now();
    let mut events = 0;
    while events & 1 << con::ctrl_event::CLOSE == 0 {
        assert!(t0.elapsed() < Duration::from_secs(5), "no CTRL_CLOSE_EVENT");
        events |= console.take_events(Duration::from_millis(50));
    }
    c.b.free_console();
    assert!(closer.join().unwrap() < pseudo_close_bound());
    // The op closes what is left; the output pipe ends.
    assert_eq!(t.ac(Handle::NULL, ao::CLOSE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::SUCCESS);
    assert_eq!(t.ac(Handle::NULL, ao::CLOSE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::INVALID_PARAMETER);
    loop {
        let (s, _) = t.read(out_r, 64, None);
        if s == NtStatus::PIPE_BROKEN {
            break;
        }
        assert_eq!(s, NtStatus::SUCCESS);
    }
}

fn pseudo_close_bound() -> Duration {
    crate::console::pseudo::CLOSE_DRAIN
}

/// `ReleasePseudoConsole` (D1122): the output pipe ends once the last
/// process that attached has left, not before the first one has come; the
/// `HPCON` still closes.
#[test]
fn a_released_pseudoconsole_ends_with_its_last_process() {
    let mut t = T::new("pseudo-release");
    let (in_r, _in_w) = t.anon(Create::default());
    let (out_r, out_w) = t.anon(Create::default());
    let mut v = [80i16.to_le_bytes(), 25i16.to_le_bytes()].concat();
    v.extend(con::PSEUDOCONSOLE_INHERIT_CURSOR.to_le_bytes());
    v.extend(in_r.0.to_le_bytes());
    v.extend(out_w.0.to_le_bytes());
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &v, 8), NtStatus::SUCCESS);
    assert_eq!(t.close(out_w), NtStatus::SUCCESS);
    let hpc = t.m.read_u64(OUTB).unwrap();
    // Bad arguments: another value, a short input.
    assert_eq!(t.ac(Handle::NULL, ao::RELEASE_PSEUDO, &(hpc + 16).to_le_bytes(), 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ac(Handle::NULL, ao::RELEASE_PSEUDO, &[0; 4], 0), NtStatus::INVALID_PARAMETER);
    assert_eq!(t.ac(Handle::NULL, ao::RELEASE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::SUCCESS);
    assert_eq!(t.ac(Handle::NULL, ao::RELEASE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::SUCCESS, "again");
    std::thread::sleep(Duration::from_millis(100));
    let (record, tty) = t.b.pseudoconsole_source(hpc).unwrap();
    let mut c = T::new("pseudo-release-child");
    c.b.attach_console(record, Some(tty), 0).unwrap();
    let (s, cout) = c.create(0, r"\??\CONOUT$", RW, disp::FILE_OPEN, SYNC);
    assert_eq!(s, NtStatus::SUCCESS);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(c.a_write(cout, "alive"), NtStatus::SUCCESS);
    c.b.free_console();
    // What it wrote, then the end.
    let mut got = Vec::new();
    loop {
        let (s, d) = t.read(out_r, 64, None);
        if s == NtStatus::PIPE_BROKEN {
            break;
        }
        assert_eq!(s, NtStatus::SUCCESS);
        got.extend(d);
    }
    assert!(got.ends_with(b"alive"), "{got:?}");
    assert_eq!(t.ac(Handle::NULL, ao::CLOSE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::SUCCESS);
    assert_eq!(t.ac(Handle::NULL, ao::RELEASE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::INVALID_PARAMETER);
}

/// `PSEUDOCONSOLE_INHERIT_CURSOR` (D655 item 4): no start sequence, and
/// the cursor is asked of the terminal on first need.
#[test]
fn a_pseudoconsole_that_inherits_the_cursor_sends_no_start() {
    let mut t = T::new("pseudo-inherit");
    let (in_r, _in_w) = t.anon(Create::default());
    let (out_r, out_w) = t.anon(Create::default());
    let mut v = [80i16.to_le_bytes(), 25i16.to_le_bytes()].concat();
    v.extend(con::PSEUDOCONSOLE_INHERIT_CURSOR.to_le_bytes());
    v.extend(in_r.0.to_le_bytes());
    v.extend(out_w.0.to_le_bytes());
    assert_eq!(t.ac(Handle::NULL, ao::CREATE_PSEUDO, &v, 8), NtStatus::SUCCESS);
    let hpc = t.m.read_u64(OUTB).unwrap();
    let pc = t.b.pseudoconsole(hpc).unwrap();
    assert!(!crate::console::output::cursor_known(pc.console()), "the cursor is the terminal's");
    assert_eq!(t.ac(Handle::NULL, ao::CLOSE_PSEUDO, &hpc.to_le_bytes(), 0), NtStatus::SUCCESS);
    assert_eq!(t.close(out_w), NtStatus::SUCCESS);
    // Nothing was written before the end.
    assert_eq!(t.read(out_r, 64, None).0, NtStatus::PIPE_BROKEN);
}
