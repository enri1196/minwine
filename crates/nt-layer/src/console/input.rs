//! The console's input side (M9 Task 40 slice 3, D652 items 2 to 4): the
//! terminal's bytes into the queue, cooked and character reads, the queue's
//! calls, and waits on an input handle.
//!
//! - **Pumping.** Under the record's lock, whichever process needs input
//!   reads what the terminal has (never waiting: `FIONREAD`, then that
//!   many bytes) and parses it ([`super::vt`]) into the record's queue.
//!   The typeahead a cooked terminal holds when minwine takes its input
//!   side passed through `ICRNL`: its line feeds are Return again
//!   ([`take_typeahead`], D662 item 4).
//!   With `ENABLE_PROCESSED_INPUT`, Ctrl-C never enters the queue: it ends
//!   the line reads waiting and raises `CTRL_C_EVENT` in every attached
//!   process ([`ctrl_c_event`], D654 item 3). While minwine owns the
//!   terminal's input side, each process's watcher pumps too, so that a
//!   Ctrl-C typed while nothing reads still raises the event, as conhost,
//!   which always reads its input, raises it (r1 `ctrl-term-c`).
//! - **Reads** are pending requests (D255) of the reading thread, which
//!   blocks without the NT-layer lock on the terminal and its own eventfd
//!   ([`sys::tty::poll_input`]), rechecking the queue at least every
//!   [`TICK`] for another process's change. A cancel
//!   (`NtCancelSynchronousIoFile`, `NtCancelIoFileEx`, `NtCancelIoFile`),
//!   the process's exit or the thread's end wake it; it ends with
//!   `STATUS_CANCELLED` (`ERROR_OPERATION_ABORTED`).
//! - **Line mode** edits a line: echo, backspace, Escape, `\r\n` appended
//!   at Return; a line feed (Ctrl+Enter) is dropped and does not end it
//!   (D662 item 4); a character in `dwCtrlWakeupMask` ends it at once. A short
//!   read leaves the rest in the handle object's remainder
//!   ([`super::ConsoleHandle::remainder`]), which the next read returns
//!   before any new input. **Character mode** returns the characters queued
//!   now, at least one.
//! - **A and `ReadFile`** convert through the input code page; a character
//!   that does not fit stays in the remainder (its bytes, when not even one
//!   fits). A `ReadFile` line that starts with Ctrl-Z is 0 bytes.

use std::sync::Arc;

use nt_abi::NtReply;
use nt_types::NtStatus;
use nt_types::console::{
    self as con, InputRecord, STATUS_READ_ABORTED, input_header as ih, mode, read_flag as rf, read_header as rh,
};

use super::vt::{self, Parsed};
use super::{Console, ConsoleHandle, Done, Guard, Record, at};
use crate::handles::{Access, Object};
use crate::pending::{self, RequestId};
use crate::sync::{SyncBackend, SyncObject};
use crate::{CallCtx, NtLayer};

/// The longest wait before a waiter looks at the queue again: another
/// process's change (a `WriteConsoleInput`, a read of the terminal that
/// queued records) reaches this process's waiters within it.
pub const TICK: std::time::Duration = std::time::Duration::from_millis(100);
/// The watcher's longest sleep while no wait on an input handle has
/// happened: it has only the size to follow, which `SIGWINCH` and the
/// queries bring anyway.
pub const IDLE_TICK: std::time::Duration = std::time::Duration::from_secs(1);
/// The longest line a cooked read keeps, `\r\n` excluded; past it typed
/// characters are dropped (minwine's bound).
pub const LINE_MAX: usize = 4094;
/// The most bytes one pump reads from the terminal.
const PUMP_MAX: usize = 4096;

const VK_ESCAPE: u16 = 0x1B;

/// A short read's remainder (D652 item 3): the units a line read left, and
/// the bytes of a character an A read could not fit whole.
#[derive(Debug, Default)]
pub struct Remainder {
    units: Vec<u16>,
    bytes: Vec<u8>,
}

impl Remainder {
    fn is_empty(&self) -> bool {
        self.units.is_empty() && self.bytes.is_empty()
    }
}

fn now() -> u64 {
    sys::shm::monotonic_ns()
}

// ------------------------------------------------------------ code pages

/// One code page byte for `u`, or `?` (no best fit, as kernelbase's).
fn single_byte(cp: u32, u: u16) -> u8 {
    let b = match cp {
        437 => rtl::cp437::from_unicode(u),
        1252 => rtl::cp1252::from_unicode(u),
        _ => (u < 0x80).then_some(u as u8),
    };
    b.unwrap_or(b'?')
}

/// The bytes of one character (one unit, or a surrogate pair) in `cp`.
pub(crate) fn encode_char(cp: u32, units: &[u16]) -> Vec<u8> {
    if cp == 65001 {
        return String::from_utf16_lossy(units).into_bytes();
    }
    if units.len() > 1 { vec![b'?'] } else { vec![single_byte(cp, units[0])] }
}

/// The character a code page byte is (an A record's character).
pub(crate) fn decode_byte(cp: u32, b: u8) -> u16 {
    match cp {
        437 => rtl::cp437::to_unicode(b),
        1252 => rtl::cp1252::to_unicode(b),
        _ if b < 0x80 => u16::from(b),
        _ => 0xFFFD,
    }
}

/// How many units the character at `i` takes.
fn char_width(units: &[u16], i: usize) -> usize {
    let hi = (0xD800..0xDC00).contains(&units[i]);
    if hi && units.get(i + 1).is_some_and(|u| (0xDC00..0xE000).contains(u)) { 2 } else { 1 }
}

/// Give `units` to a buffer of `cap` bytes, as units (W) or bytes through
/// `cp` (A); what does not fit goes to `rem` (D652 item 3).
fn deliver(units: &[u16], ansi: bool, cp: u32, cap: usize, rem: &mut Remainder) -> Vec<u8> {
    if !ansi {
        let mut n = (cap / 2).min(units.len());
        if n < units.len() && n > 1 && (0xD800..0xDC00).contains(&units[n - 1]) {
            n -= 1;
        }
        rem.units = units[n..].to_vec();
        rem.bytes.clear();
        return units[..n].iter().flat_map(|u| u.to_le_bytes()).collect();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let w = char_width(units, i);
        let enc = encode_char(cp, &units[i..i + w]);
        if out.len() + enc.len() > cap {
            if out.is_empty() && cap > 0 {
                // Not even one character fits: its first bytes now, the
                // rest next time.
                out.extend_from_slice(&enc[..cap]);
                rem.bytes = enc[cap..].to_vec();
                i += w;
            }
            break;
        }
        out.extend(enc);
        i += w;
    }
    rem.units = units[i..].to_vec();
    out
}

/// A read served from the remainder alone (D652 item 3: before any new
/// input).
fn from_remainder(rem: &mut Remainder, ansi: bool, cp: u32, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if ansi {
        let k = rem.bytes.len().min(cap);
        out = rem.bytes.drain(..k).collect();
        if !rem.bytes.is_empty() {
            return out;
        }
    } else {
        // A W read after an A read that split a character: the split
        // character is gone.
        rem.bytes.clear();
    }
    let units = std::mem::take(&mut rem.units);
    out.extend(deliver(&units, ansi, cp, cap - out.len(), rem));
    out
}

// ------------------------------------------------------------ the queue

/// A Ctrl-C with processed input (D654 item 3): `CTRL_C_EVENT` in every
/// process attached to the console (r1 `ctrl-term-c`); the line reads
/// waiting end too (D652 item 3), through the record's Ctrl-C count.
pub(crate) fn ctrl_c_event(c: &Console, g: &Guard<'_>) {
    // At least this process is attached while it pumps.
    let _ = c.raise_locked(g, con::ctrl_event::C, 0);
}

/// Read what the terminal has (if `read`) and parse it into the queue, and
/// end a lone `ESC` whose time is up. Under the record's lock.
pub(crate) fn pump(c: &Console, g: &Guard<'_>, read: bool) {
    let bytes = if read { read_terminal(c) } else { Vec::new() };
    feed(c, g, &bytes);
}

/// What the terminal has now (`FIONREAD`, then that many bytes, at most
/// [`PUMP_MAX`]), without waiting.
fn read_terminal(c: &Console) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(tty) = c.tty()
        && let Ok(n) = sys::tty::pending_bytes(tty)
        && n > 0
    {
        bytes.resize(n.min(PUMP_MAX), 0);
        match sys::tty::read(tty, &mut bytes) {
            Ok(k) => bytes.truncate(k),
            Err(_) => bytes.clear(),
        }
    }
    bytes
}

/// The typeahead a cooked terminal holds when minwine takes its input side
/// (D662 item 4): those bytes went through the line discipline's `ICRNL`,
/// so a `LF` among them was typed as Return and becomes `CR` again; they
/// are parsed into the queue now, before any raw byte. Under the record's
/// lock.
pub(crate) fn take_typeahead(c: &Console, g: &Guard<'_>, icrnl: bool) {
    let mut bytes = read_terminal(c);
    if icrnl {
        for b in &mut bytes {
            if *b == b'\n' {
                *b = b'\r';
            }
        }
    }
    feed(c, g, &bytes);
}

/// Parse `bytes` (and a lone `ESC` whose time is up) into the queue.
fn feed(c: &Console, g: &Guard<'_>, bytes: &[u8]) {
    let r = &c.record;
    let mut st = r.parser(g);
    if bytes.is_empty() && st.pending.is_empty() {
        return;
    }
    let m = r.get(g, at::INPUT_MODE);
    let mut out = Vec::new();
    st.feed(bytes, now(), m & mode::ENABLE_VIRTUAL_TERMINAL_INPUT != 0, c.layout, &mut out);
    r.set_parser(g, &st);
    for p in out {
        match p {
            Parsed::Record(rec) => {
                // Ctrl-C with processed input never enters the queue (D652
                // item 3): a line read waiting ends, and slice 5 raises the
                // event.
                if m & mode::ENABLE_PROCESSED_INPUT != 0
                    && let Some(k) = rec.as_key()
                    && k.ch == 0x03
                {
                    if k.down {
                        r.set(g, at::CTRL_C, r.get(g, at::CTRL_C).wrapping_add(1));
                        r.set(g, at::CTRL_C_AHEAD, r.queue_len(g) as u32);
                        ctrl_c_event(c, g);
                    }
                    continue;
                }
                r.queue_push(g, rec);
            }
            Parsed::CursorReport { row, col } => {
                r.set(g, at::CPR_COUNT, r.get(g, at::CPR_COUNT).wrapping_add(1));
                r.set(g, at::CPR_LAST, u32::from(row) | u32::from(col) << 16);
            }
        }
    }
}

/// The parser's deadline, if a sequence is unfinished.
fn parser_deadline(r: &Record, g: &Guard<'_>) -> Option<u64> {
    r.parser(g).deadline()
}

/// `GetNumberOfConsoleInputEvents` (D652 item 4): the terminal's bytes
/// parsed, without waiting, then the records counted.
pub(crate) fn event_count(c: &Console) -> usize {
    let g = c.record.lock();
    c.take_input_locked(&g);
    c.refresh_size(&g);
    pump(c, &g, true);
    c.record.queue_len(&g)
}

/// `FlushConsoleInputBuffer` (D652 item 4): the queue, the parser's
/// unfinished bytes, the handle's remainder and the terminal's unread bytes
/// go.
pub(crate) fn flush(c: &Console, h: &ConsoleHandle) {
    {
        let g = c.record.lock();
        c.take_input_locked(&g);
        c.record.queue_clear(&g);
        c.record.set_parser(&g, &vt::State::default());
        if let Some(tty) = c.tty() {
            let _ = sys::tty::flush_input(tty);
        }
    }
    *h.remainder().lock().unwrap_or_else(|p| p.into_inner()) = Remainder::default();
    c.wake_local();
}

/// `WriteConsoleInputW`/`A` (D652 item 4): the records queued as typed;
/// the A form's characters through the input code page. The count.
pub(crate) fn write_input(c: &Console, input: &[u8]) -> Result<u32, NtStatus> {
    if input.len() < 4 || !(input.len() - 4).is_multiple_of(con::INPUT_RECORD_SIZE) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let flags = u32::from_le_bytes(input[..4].try_into().expect("4 bytes"));
    if flags & !rf::ANSI != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let records = &input[4..];
    {
        let g = c.record.lock();
        c.take_input_locked(&g);
        let cp = c.record.get(&g, at::INPUT_CP);
        for b in records.chunks(con::INPUT_RECORD_SIZE) {
            let mut rec = InputRecord(b.try_into().expect("a record"));
            if flags & rf::ANSI != 0
                && let Some(k) = rec.as_key()
            {
                rec = rec.with_char(decode_byte(cp, k.ch as u8));
            }
            c.record.queue_push(&g, rec);
        }
    }
    c.wake_local();
    Ok((records.len() / con::INPUT_RECORD_SIZE) as u32)
}

/// Up to `max` records from the queue's front, removed unless peeking;
/// the A form's key characters through `cp`, one record per byte (a
/// multi-byte character is several records, as conhost splits a DBCS
/// character). Whole queue records only.
fn take_records(r: &Record, g: &Guard<'_>, flags: u32, max: usize) -> Vec<u8> {
    let cp = r.get(g, at::INPUT_CP);
    let ansi = flags & rf::ANSI != 0;
    let mut out = Vec::new();
    let (mut n, mut taken) = (0, 0);
    for i in 0..r.queue_len(g) {
        let rec = r.queue_at(g, i);
        let expanded: Vec<InputRecord> = match rec.as_key() {
            Some(k) if ansi && k.ch != 0 => {
                encode_char(cp, &[k.ch]).into_iter().map(|b| rec.with_char(u16::from(b))).collect()
            }
            _ => vec![rec],
        };
        if n + expanded.len() > max {
            break;
        }
        n += expanded.len();
        taken += 1;
        for e in expanded {
            out.extend_from_slice(&e.0);
        }
    }
    if flags & rf::NOREMOVE == 0 {
        r.queue_pop(g, taken);
    }
    out
}

/// The characters queued now (character mode, D652 item 3): key-down
/// records with a character, up to what `cap` bytes hold; other records
/// are consumed and dropped.
fn take_chars(r: &Record, g: &Guard<'_>, ansi: bool, cp: u32, cap: usize) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    let mut used = 0;
    while r.queue_len(g) > 0 {
        match r.queue_at(g, 0).as_key() {
            Some(k) if k.down && k.ch != 0 => {
                let w = if ansi { encode_char(cp, &[k.ch]).len() } else { 2 };
                if used + w > cap && (!out.is_empty() || cap == 0) {
                    break;
                }
                out.push(k.ch);
                used += w;
            }
            _ => {}
        }
        r.queue_pop(g, 1);
    }
    out
}

// ------------------------------------------------------------ line editing

/// How a cooked line ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineEnd {
    /// Return: `\r\n` appended.
    Line,
    /// A character in `dwCtrlWakeupMask`.
    Wakeup,
    /// Ctrl-C with processed input.
    Aborted,
}

/// A line being edited (D652 item 3).
#[derive(Debug)]
struct LineEdit {
    line: Vec<u16>,
    echo: bool,
    wakeup: u32,
    /// The record's Ctrl-C count when the read began.
    ctrl_c: u32,
    /// What to write to the terminal for the edits so far.
    echoed: Vec<u16>,
}

impl LineEdit {
    fn echo_char(&mut self, c: u16) {
        if !self.echo {
            return;
        }
        if c < 0x20 && c != 0x09 {
            // A control character shows as `^X`, as conhost echoes Ctrl-Z.
            self.echoed.extend([u16::from(b'^'), c + 0x40]);
        } else {
            self.echoed.push(c);
        }
    }

    fn rub_out(&mut self) {
        let Some(c) = self.line.pop() else { return };
        if (0xDC00..0xE000).contains(&c) && self.line.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
            self.line.pop();
        }
        if self.echo {
            let w = if c < 0x20 && c != 0x09 { 2 } else { 1 };
            for _ in 0..w {
                self.echoed.extend([0x08, 0x20, 0x08]);
            }
        }
    }

    /// Consume queued records until the line ends; `None` while it goes on.
    /// A Ctrl-C since the read began ends it, after the records typed
    /// before the Ctrl-C (they were this line's).
    fn step(&mut self, r: &Record, g: &Guard<'_>) -> Option<LineEnd> {
        let aborted = r.get(g, at::CTRL_C) != self.ctrl_c;
        let mut budget = if aborted { (r.get(g, at::CTRL_C_AHEAD) as usize).min(r.queue_len(g)) } else { usize::MAX };
        let end = self.consume(r, g, &mut budget);
        if end.is_none() && aborted {
            return Some(LineEnd::Aborted);
        }
        end
    }

    /// Consume at most `budget` queued records until the line ends.
    fn consume(&mut self, r: &Record, g: &Guard<'_>, budget: &mut usize) -> Option<LineEnd> {
        while r.queue_len(g) > 0 && *budget > 0 {
            *budget -= 1;
            let rec = r.queue_at(g, 0);
            r.queue_pop(g, 1);
            let Some(k) = rec.as_key() else { continue };
            if !k.down || k.ch == 0 {
                continue;
            }
            let c = k.ch;
            if c < 0x20 && self.wakeup & (1 << c) != 0 {
                self.line.push(c);
                self.echo_char(c);
                return Some(LineEnd::Wakeup);
            }
            match c {
                // A line feed (Ctrl+Enter) is dropped and does not end the
                // line (D662 item 4, r4 `lf-line-read-1` "abcd\r\n").
                0x0A => {}
                0x0D => {
                    self.line.extend([0x0D, 0x0A]);
                    if self.echo {
                        self.echoed.extend([0x0D, 0x0A]);
                    }
                    return Some(LineEnd::Line);
                }
                0x08 => self.rub_out(),
                0x1B if k.vk == VK_ESCAPE => {
                    while !self.line.is_empty() {
                        self.rub_out();
                    }
                }
                _ if self.line.len() < LINE_MAX => {
                    self.line.push(c);
                    self.echo_char(c);
                }
                _ => {}
            }
        }
        None
    }

    fn take_echo(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.echoed)
    }
}

// ------------------------------------------------------------ reads

/// A text read: `ReadConsoleW`/`A` or a console `ReadFile`.
#[derive(Debug)]
struct Text {
    flags: u32,
    /// The caller's buffer in bytes.
    cap: usize,
    initial: Vec<u16>,
    wakeup: u32,
    /// The input mode when the read began.
    mode: Option<u32>,
    line: Option<LineEdit>,
}

#[derive(Debug)]
enum Work {
    Text(Text),
    /// `ReadConsoleInput*` waiting for a record.
    Records {
        flags: u32,
        max: usize,
    },
}

/// A console read that blocks without the NT-layer lock (D652 item 3): the
/// pending request `id` of thread `tid`.
pub struct ReadOp {
    console: Arc<Console>,
    handle: ConsoleHandle,
    id: RequestId,
    tid: u32,
    serving: Arc<crate::Serving>,
    work: Work,
}

impl std::fmt::Debug for ReadOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadOp").field("id", &self.id).field("work", &self.work).finish_non_exhaustive()
    }
}

/// One look at the queue under the record's lock: the outcome, if the
/// read is done; the units to echo go to `echo`.
fn attempt(
    c: &Console,
    handle: &ConsoleHandle,
    work: &mut Work,
    g: &Guard<'_>,
    echo: &mut Vec<u16>,
) -> Option<(NtStatus, Vec<u8>)> {
    let r = &c.record;
    let t = match work {
        Work::Records { flags, max } => {
            let data = take_records(r, g, *flags, *max);
            return (!data.is_empty()).then_some((NtStatus::SUCCESS, data));
        }
        Work::Text(t) => t,
    };
    let ansi = t.flags & (rf::ANSI | rf::FILE) != 0;
    let cp = r.get(g, at::INPUT_CP);
    let remainder = handle.remainder();
    if t.line.is_none() {
        let mut rem = remainder.lock().unwrap_or_else(|p| p.into_inner());
        if !rem.is_empty() {
            return Some((NtStatus::SUCCESS, from_remainder(&mut rem, ansi, cp, t.cap)));
        }
    }
    let m = *t.mode.get_or_insert_with(|| r.get(g, at::INPUT_MODE));
    if m & mode::ENABLE_LINE_INPUT != 0 {
        let ctrl_c = r.get(g, at::CTRL_C);
        let initial = std::mem::take(&mut t.initial);
        let ed = t.line.get_or_insert_with(|| LineEdit {
            line: initial,
            echo: m & mode::ENABLE_ECHO_INPUT != 0,
            wakeup: t.wakeup,
            ctrl_c,
            echoed: Vec::new(),
        });
        let end = ed.step(r, g);
        echo.extend(ed.take_echo());
        let end = end?;
        let units = std::mem::take(&mut ed.line);
        if end == LineEnd::Aborted {
            return Some((NtStatus(STATUS_READ_ABORTED), Vec::new()));
        }
        // `ReadFile` of a line that starts with Ctrl-Z: 0 bytes, the end
        // of file to a CRT (r1 `read-ctrlz-readfile`).
        if end == LineEnd::Line && t.flags & rf::FILE != 0 && units.first() == Some(&0x1A) {
            return Some((NtStatus::SUCCESS, Vec::new()));
        }
        let mut rem = remainder.lock().unwrap_or_else(|p| p.into_inner());
        return Some((NtStatus::SUCCESS, deliver(&units, ansi, cp, t.cap, &mut rem)));
    }
    let chars = take_chars(r, g, ansi, cp, t.cap);
    if chars.is_empty() {
        return None;
    }
    let mut rem = remainder.lock().unwrap_or_else(|p| p.into_inner());
    Some((NtStatus::SUCCESS, deliver(&chars, ansi, cp, t.cap, &mut rem)))
}

impl ReadOp {
    /// Block until the read is done, cancelled, or the thread is no longer
    /// served: its terminal completion, for the NT-layer lock to publish.
    pub fn run(mut self) -> pending::Completion {
        let waker = self.console.register_waker().ok();
        let result = loop {
            if self.console.take_cancel(self.id) || !self.serving.serves(self.tid) || self.console.is_detached() {
                break Err(NtStatus::CANCELLED);
            }
            let mut echo = Vec::new();
            let console = self.console.clone();
            let (done, deadline) = {
                let g = console.record.lock();
                console.take_input_locked(&g);
                console.refresh_size(&g);
                pump(&console, &g, true);
                let done = attempt(&console, &self.handle, &mut self.work, &g, &mut echo);
                (done, parser_deadline(&console.record, &g))
            };
            // The echo goes through the output path (D653): the shadow and
            // its cursor follow it.
            if !echo.is_empty() {
                super::output::echo(&self.console, &echo);
            }
            if let Some(d) = done {
                break Ok(d);
            }
            let timeout = deadline
                .map(|d| std::time::Duration::from_nanos(d.saturating_sub(now())))
                .unwrap_or(TICK)
                .clamp(std::time::Duration::from_millis(1), TICK);
            match &waker {
                Some(w) => {
                    match self.console.tty() {
                        Some(tty) => {
                            let _ = sys::tty::poll_input(tty, std::os::fd::AsFd::as_fd(&**w), timeout);
                        }
                        // A headless console: only a wake brings input.
                        None => {
                            let _ = sys::notify::wait_readable(&**w, Some(timeout));
                        }
                    }
                    let _ = sys::notify::drain(w);
                }
                None => std::thread::sleep(timeout.min(std::time::Duration::from_millis(10))),
            }
        };
        if let Some(w) = &waker {
            self.console.unregister_waker(w);
        }
        self.console.take_cancel(self.id);
        match result {
            Ok((status, data)) => {
                pending::Completion { id: self.id, result: Ok((status, data.len() as u64)), staging: data }
            }
            Err(s) => pending::Completion { id: self.id, result: Err(s), staging: Vec::new() },
        }
    }
}

/// The `IO_STATUS_BLOCK` address of a header: non-NULL, 8-byte aligned.
fn io_status_of(addr: u64) -> Result<u64, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if !addr.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    Ok(addr)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"))
}

/// A read of `handle` as pending request (D255) that a cancel reaches.
#[allow(clippy::too_many_arguments)]
fn start(
    b: &mut NtLayer,
    ctx: &CallCtx,
    console: &Arc<Console>,
    handle: ConsoleHandle,
    access: Access,
    io_status: u64,
    buffer: u64,
    length: usize,
    event: Option<SyncObject>,
    apc: Option<pending::ApcDescriptor>,
    work: Option<Work>,
) -> Result<crate::files::IoOp, NtStatus> {
    let object = Object::Console(handle.clone());
    let id = b.pending.prepare(pending::Prepare {
        initiator: *ctx,
        file: object.clone(),
        access,
        mode: pending::Mode::Synchronous,
        operation: pending::Operation::Read { offset: None, length },
        io_status,
        buffer,
        event,
        apc,
        port: None,
        cancellable: true,
    })?;
    // Its handle's close does not end it; no file object event.
    let waited = pending::Waited { close_cancels: false, file_event: false };
    b.pending.set_waited(id, waited).map_err(|_| NtStatus::INTERNAL_ERROR)?;
    let job = b.submit_request(id);
    let Some(work) = work else {
        // Nothing to wait for (a zero-length read): done now.
        let c = pending::Completion { id: job.id, result: Ok((NtStatus::SUCCESS, 0)), staging: Vec::new() };
        return Ok(crate::files::done_op(b, object, access, c));
    };
    // The calling thread waits for it itself: a cancel reaches it from now.
    b.pending.wait_here(job.id).map_err(|_| NtStatus::INTERNAL_ERROR)?;
    let op = ReadOp { console: console.clone(), handle, id: job.id, tid: ctx.tid, serving: b.serving(), work };
    Ok(crate::files::console_op(b, object, access, op))
}

/// `ReadConsoleW`/`A` (`input_op::READ`, D652 item 3).
#[allow(clippy::too_many_arguments)]
pub(crate) fn read(
    b: &mut NtLayer,
    ctx: &CallCtx,
    console: &Arc<Console>,
    handle: ConsoleHandle,
    access: Access,
    input: &[u8],
    output: guest_mem::GuestPtr<u8>,
    output_length: u32,
) -> Result<Done, NtStatus> {
    if input.len() < rh::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let flags = u32_at(input, rh::FLAGS);
    let initial = u32_at(input, rh::INITIAL) as usize;
    let wakeup = u32_at(input, rh::WAKEUP_MASK);
    if flags & !rf::ANSI != 0 || u32_at(input, 12) != 0 || input.len() != rh::SIZE + 2 * initial {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let io_status = io_status_of(u64_at(input, rh::IO_STATUS))?;
    // The initial characters are the start of the line, already in the
    // caller's buffer: as many as it holds at most.
    let unit = if flags & rf::ANSI != 0 { 1 } else { 2 };
    if initial * unit > output_length as usize {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let initial: Vec<u16> = input[rh::SIZE..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    console.take_input();
    let work = (output_length > 0).then_some(Work::Text(Text {
        flags,
        cap: output_length as usize,
        initial,
        wakeup,
        mode: None,
        line: None,
    }));
    let op =
        start(b, ctx, console, handle, access, io_status, output.addr(), output_length as usize, None, None, work)?;
    Ok(Done::Read(op))
}

/// `NtReadFile` of a console input handle (D652 items 3 and 5): a cooked
/// read through the input code page, as `ReadConsoleA` with the Ctrl-Z rule.
#[allow(clippy::too_many_arguments)]
pub(crate) fn file_read(
    b: &mut NtLayer,
    ctx: &CallCtx,
    handle: ConsoleHandle,
    access: Access,
    io_status: u64,
    buffer: u64,
    length: usize,
    event: Option<SyncObject>,
    apc: Option<pending::ApcDescriptor>,
) -> Result<crate::files::IoOp, NtStatus> {
    let console = handle.console.clone().ok_or(NtStatus::INVALID_HANDLE)?;
    if !b.console.as_ref().is_some_and(|c| Arc::ptr_eq(c, &console)) {
        return Err(NtStatus::INVALID_HANDLE);
    }
    console.take_input();
    let work = (length > 0).then_some(Work::Text(Text {
        flags: rf::FILE,
        cap: length,
        initial: Vec::new(),
        wakeup: 0,
        mode: None,
        line: None,
    }));
    start(b, ctx, &console, handle, access, io_status, buffer, length, event, apc, work)
}

/// `PeekConsoleInput*`, `ReadConsoleInput*` (`input_op::READ_INPUT`, D652
/// item 4): what is queued now; a read with nothing queued waits for one
/// record unless `CONSOLE_READ_NOWAIT`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_input(
    b: &mut NtLayer,
    ctx: &CallCtx,
    console: &Arc<Console>,
    handle: ConsoleHandle,
    access: Access,
    input: &[u8],
    output: guest_mem::GuestPtr<u8>,
    output_length: u32,
) -> Result<Done, NtStatus> {
    if input.len() != ih::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let flags = u32_at(input, ih::FLAGS);
    if flags & !(rf::ANSI | rf::NOREMOVE | rf::NOWAIT) != 0 || u32_at(input, 4) != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let io_status = io_status_of(u64_at(input, ih::IO_STATUS))?;
    let max = output_length as usize / con::INPUT_RECORD_SIZE;
    let data = {
        let g = console.record.lock();
        console.take_input_locked(&g);
        console.refresh_size(&g);
        pump(console, &g, true);
        take_records(&console.record, &g, flags, max)
    };
    if !data.is_empty() || max == 0 || flags & (rf::NOREMOVE | rf::NOWAIT) != 0 {
        let iosb = guest_mem::GuestPtr::new(io_status);
        return Ok(Done::Reply(NtReply::io_data(NtStatus::SUCCESS, output, data, iosb)));
    }
    let work = Some(Work::Records { flags, max });
    let op =
        start(b, ctx, console, handle, access, io_status, output.addr(), output_length as usize, None, None, work)?;
    Ok(Done::Read(op))
}

// ------------------------------------------------------------ waits

/// Does the console have input for a wait (D652 item 4): a queued record,
/// or bytes the terminal has not given yet? A lone `ESC` whose time is up
/// is parsed first.
pub(crate) fn input_ready(c: &Console) -> bool {
    let g = c.record.lock();
    pump(c, &g, false);
    c.record.queue_len(&g) > 0 || c.tty().and_then(|t| sys::tty::pending_bytes(t).ok()).unwrap_or(0) > 0
}

fn set_ready(engine: &crate::sync::Engine, o: &SyncObject, ready: bool) {
    let _ = if ready { engine.set_event(o) } else { engine.reset_event(o) };
}

/// The engine event a wait on an input handle waits for (D652 item 4),
/// brought up to date now; the watcher keeps it so while the wait blocks.
/// A wait takes the terminal's input side (D652 item 1).
pub(crate) fn wait_object<'a>(b: &'a NtLayer, c: &Arc<Console>) -> Option<&'a SyncObject> {
    let o = b.console_ready.as_ref()?;
    c.take_input();
    c.waited.store(true, std::sync::atomic::Ordering::Release);
    start_watcher(c, b.engine.clone(), o.clone());
    set_ready(&b.engine, o, input_ready(c));
    Some(o)
}

/// Start the console's watcher thread once (D652 item 4): it keeps the
/// input handles' event `ready` set while input is there, catches up the
/// record with the terminal's size (queueing `WINDOW_BUFFER_SIZE_EVENT`
/// with `ENABLE_WINDOW_INPUT`), and wakes on the terminal, on
/// [`Console::wake_local`] and on `SIGWINCH` ([`Console::watch_fd`]), or
/// at the latest every [`TICK`] once a wait happened ([`IDLE_TICK`]
/// before). It ends when the console goes.
///
/// Slice 5 (D654 item 3): while minwine owns the terminal's input side it
/// reads the terminal too (a Ctrl-C byte raises its event though nothing
/// reads), and a `SIGINT` or `SIGHUP` the process caught
/// ([`sys::signals::watch_control`], which signals the same eventfd)
/// becomes `CTRL_C_EVENT` or `CTRL_CLOSE_EVENT` in this process. The
/// kernel sends a terminal's `SIGINT` to every process of its foreground
/// group, so each attached minwine process there raises its own event:
/// one event per process, as one Ctrl-C byte gives.
pub(crate) fn start_watcher(c: &Arc<Console>, engine: crate::sync::Engine, ready: SyncObject) {
    c.watcher.get_or_init(|| {
        let weak = Arc::downgrade(c);
        let tty = match c.tty() {
            Some(t) => match t.try_clone_to_owned() {
                Ok(t) => Some(t),
                Err(_) => return,
            },
            None => None,
        };
        let wake = c.watch_wake.clone();
        let _ = std::thread::Builder::new()
            .name("minwine-console".into())
            .spawn(move || watch(weak, tty, wake, engine, ready));
    });
}

fn watch(
    weak: std::sync::Weak<Console>,
    tty: Option<std::os::fd::OwnedFd>,
    wake: Arc<std::os::fd::OwnedFd>,
    engine: crate::sync::Engine,
    ready: SyncObject,
) {
    use std::os::fd::AsFd;
    loop {
        let Some(c) = weak.upgrade() else { return };
        if c.is_detached() {
            return;
        }
        let signals = sys::signals::take_control_signals();
        if signals.interrupt {
            c.raise_here(con::ctrl_event::C);
        }
        if signals.hangup {
            c.raise_here(con::ctrl_event::CLOSE);
        }
        let (queued, unread) = {
            let g = c.record.lock();
            c.refresh_size(&g);
            let owned = c.input_owned(&g);
            pump(&c, &g, owned);
            let unread = tty.as_ref().and_then(|t| sys::tty::pending_bytes(t.as_fd()).ok()).unwrap_or(0) > 0;
            (c.record.queue_len(&g) > 0, unread)
        };
        set_ready(&engine, &ready, queued || unread);
        let tick = if c.waited.load(std::sync::atomic::Ordering::Acquire) { TICK } else { IDLE_TICK };
        drop(c);
        match &tty {
            // Readable already, or no terminal: wait for a change.
            Some(tty) if !unread => {
                let _ = sys::tty::poll_input(tty.as_fd(), wake.as_fd(), tick);
            }
            _ => {
                let _ = sys::notify::wait_readable(&*wake, Some(tick));
            }
        }
        let _ = sys::notify::drain(&wake);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_splits_lines_and_characters() {
        let line: Vec<u16> = "abcdef\r\n".encode_utf16().collect();
        let mut rem = Remainder::default();
        // W: 3 units, the rest left.
        assert_eq!(deliver(&line, false, 437, 6, &mut rem), b"a\0b\0c\0");
        assert_eq!(String::from_utf16(&rem.units).unwrap(), "def\r\n");
        let rest = from_remainder(&mut rem, false, 437, 128);
        assert_eq!(rest.len(), 10);
        assert!(rem.is_empty());
        // A through 437 and 65001 (r1 `read-a-437`, `-a-65001`).
        let e: Vec<u16> = "\u{e9}\r\n".encode_utf16().collect();
        assert_eq!(deliver(&e, true, 437, 64, &mut rem), b"\x82\r\n");
        assert_eq!(deliver(&e, true, 65001, 64, &mut rem), b"\xc3\xa9\r\n");
        // A character that does not fit stays; one byte of one that
        // cannot fit at all.
        assert_eq!(deliver(&e, true, 65001, 1, &mut rem), b"\xc3");
        assert_eq!(rem.bytes, b"\xa9");
        assert_eq!(from_remainder(&mut rem, true, 65001, 1), b"\xa9");
        assert_eq!(from_remainder(&mut rem, true, 65001, 1), b"\r");
        assert_eq!(from_remainder(&mut rem, true, 65001, 8), b"\n");
        assert!(rem.is_empty());
        let ab: Vec<u16> = "a\u{e9}".encode_utf16().collect();
        assert_eq!(deliver(&ab, true, 65001, 2, &mut rem), b"a");
        assert_eq!(rem.units, [0xE9]);
    }

    #[test]
    fn code_pages() {
        assert_eq!(encode_char(437, &[0xE9]), [0x82]);
        assert_eq!(encode_char(1252, &[0xE9]), [0xE9]);
        assert_eq!(encode_char(20127, &[0xE9]), [b'?']);
        assert_eq!(encode_char(65001, &[0xD83D, 0xDE00]), "\u{1F600}".as_bytes());
        assert_eq!(decode_byte(437, 0x82), 0xE9);
        assert_eq!(decode_byte(65001, b'x'), u16::from(b'x'));
        assert_eq!(decode_byte(65001, 0xC3), 0xFFFD);
    }
}
