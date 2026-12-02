//! The console's output side (M9 Task 40 slice 4, D653 as amended by
//! D658): writes through the output code page and mode onto the shadow
//! screen buffers, the screen-buffer calls, and what the terminal gets.
//!
//! - **The shadow** of each screen buffer lives in the console record (a
//!   slot of [`super::slot`] fields and [`super::MAX_CELLS`] cells), so
//!   every attached process sees it. [`screen`] holds the rules; this
//!   module applies them to the record's cells under the record's lock.
//! - **Terminal bytes are written without the NT-layer lock** and outside
//!   the record's lock: under the console's writer (one process's writes
//!   reach the terminal in the order their shadow changes were made), the
//!   record's lock is taken to change the shadow and make the bytes, then
//!   released, then the bytes are written (D653 item 1: before the call
//!   returns). The lock order is writer, then record.
//! - **The cursor of a user's terminal** is unknown at first (D653 item
//!   3). Writes never ask for it: they go to the terminal and the shadow
//!   assumes D653's fallback start, column 0 of the last row, so a program
//!   that only prints sends no query, waits for nothing and leaves the
//!   termios alone (a reply arriving after minwine exits would reach the
//!   user's shell). Only a call that reports or depends on the cursor or
//!   the cells asks, once: `GetConsoleScreenBufferInfo(Ex)`, the
//!   `ReadConsoleOutput*` calls, and the screen-buffer writes whose render
//!   puts the cursor back (`ESC [ 6 n`, at most [`CURSOR_QUERY`]; the reply
//!   is the report slice 3's parser parks in the record). The reply
//!   re-bases the shadow's cursor and keeps its cells as they are (a
//!   recorded approximation); without one the assumed cursor stays. The
//!   query turns the terminal's canonical mode and echo off while it waits
//!   (else the reply would be echoed and held until a new line), then puts
//!   them back. A console `start_pseudoconsole` started knows its cursor
//!   and never asks.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use guest_mem::GuestPtr;
use nt_abi::{NtReply, Output};
use nt_types::NtStatus;
use nt_types::console::{self as con, mode, output_op as oo, read_flag as rf, screen_info as si};

use super::input::{decode_byte, encode_char};
use super::screen::{self, Buffer, Cell, Grid, Term, Vt, Writer};
use super::{
    Console, Done, Guard, MAX_CELLS, MAX_SCREENS, Record, TerminalWrite, at, cells_off, defaults, flag, pack, slot,
    unpack,
};
use crate::handles::{Access, Entry, Object};

/// How long the cursor query waits for the terminal's report (D653 item
/// 3).
pub const CURSOR_QUERY: std::time::Duration = std::time::Duration::from_millis(200);

// ------------------------------------------------------------ the record's cells

/// Slot `slot`'s cells, under the record's lock. Row `y` is stored in row
/// `(y + top) % h`: a whole-buffer scroll turns the rows.
pub(crate) struct SlotGrid<'a> {
    g: &'a Guard<'a>,
    slot: usize,
    w: i32,
    h: i32,
    top: i32,
}

impl<'a> SlotGrid<'a> {
    pub(crate) fn new(g: &'a Guard<'a>, slot: usize) -> SlotGrid<'a> {
        let r = g.0;
        let (w, h) = unpack(r.slot_get(g, slot, slot::BUFFER));
        let (w, h) = (i32::from(w).max(1), i32::from(h).max(1));
        let top = (r.slot_get(g, slot, slot::TOP) as i32).rem_euclid(h);
        SlotGrid { g, slot, w, h, top }
    }

    fn off(&self, x: i32, y: i32) -> usize {
        cells_off(self.slot) + 4 * (((y + self.top) % self.h) * self.w + x) as usize
    }
}

impl Grid for SlotGrid<'_> {
    fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }

    fn get(&self, x: i32, y: i32) -> Cell {
        Cell::from_word(self.g.0.word(self.g, self.off(x, y)).load(Ordering::Relaxed))
    }

    fn set(&mut self, x: i32, y: i32, c: Cell) {
        self.g.0.word(self.g, self.off(x, y)).store(c.to_word(), Ordering::Relaxed);
    }

    fn scroll_up(&mut self, top: i32, bottom: i32, n: i32, fill: Cell) {
        if top == 0 && bottom == self.h - 1 && n < self.h {
            // The whole buffer: turn the rows, blank the new bottom ones.
            self.top = (self.top + n) % self.h;
            self.g.0.slot_set(self.g, self.slot, slot::TOP, self.top as u32);
            for y in self.h - n..self.h {
                for x in 0..self.w {
                    self.set(x, y, fill);
                }
            }
            return;
        }
        for y in top..=bottom {
            for x in 0..self.w {
                let c = if y + n <= bottom { self.get(x, y + n) } else { fill };
                self.set(x, y, c);
            }
        }
    }
}

/// Size slot `i` to `size` (D653 item 3): cells kept by coordinate, new
/// ones blank in the buffer's attribute, the cursor and window moved
/// inside. A size past [`MAX_CELLS`] keeps fewer rows.
pub(crate) fn resize(r: &Record, g: &Guard<'_>, i: usize, size: (i16, i16)) {
    let (nw, mut nh) = (i32::from(size.0).max(1), i32::from(size.1).max(1));
    if (nw as usize) * (nh as usize) > MAX_CELLS {
        nh = (MAX_CELLS / nw as usize).max(1) as i32;
    }
    let (ow, oh) = unpack(r.slot_get(g, i, slot::BUFFER));
    let fill = Cell::blank(r.slot_get(g, i, slot::ATTRIBUTES) as u16 & screen::RENDERED);
    let old: Vec<Vec<Cell>> = if ow > 0 && oh > 0 {
        let grid = SlotGrid::new(g, i);
        (0..i32::from(oh).min(nh)).map(|y| (0..i32::from(ow).min(nw)).map(|x| grid.get(x, y)).collect()).collect()
    } else {
        Vec::new()
    };
    r.slot_set(g, i, slot::BUFFER, pack(nw as i16, nh as i16));
    r.slot_set(g, i, slot::TOP, 0);
    let mut grid = SlotGrid::new(g, i);
    for y in 0..nh {
        for x in 0..nw {
            let c = old.get(y as usize).and_then(|row| row.get(x as usize)).copied().unwrap_or(fill);
            grid.set(x, y, c);
        }
    }
    let (cx, cy) = unpack(r.slot_get(g, i, slot::CURSOR));
    r.slot_set(g, i, slot::CURSOR, pack(cx.min(nw as i16 - 1), cy.min(nh as i16 - 1)));
    let (l, t) = unpack(r.slot_get(g, i, slot::WINDOW_LT));
    let (rr, b) = unpack(r.slot_get(g, i, slot::WINDOW_RB));
    if ow == 0 || rr >= nw as i16 || b >= nh as i16 {
        let (ww, wh) = (i32::from(rr - l) + 1, i32::from(b - t) + 1);
        let (ww, wh) = if ow == 0 { (nw, nh) } else { (ww.min(nw), wh.min(nh)) };
        let (l, t) = (0, 0);
        r.slot_set(g, i, slot::WINDOW_LT, pack(l, t));
        r.slot_set(g, i, slot::WINDOW_RB, pack(ww as i16 - 1, wh as i16 - 1));
    }
}

/// Slot `i`'s state as [`screen::Buffer`].
fn load(r: &Record, g: &Guard<'_>, i: usize) -> Buffer {
    let flags = r.slot_get(g, i, slot::FLAGS);
    let (x, y) = unpack(r.slot_get(g, i, slot::CURSOR));
    let vt_len = (r.slot_get(g, i, slot::VT_LEN) as usize).min(screen::VT_MAX);
    let (sx, sy) = unpack(r.slot_get(g, i, slot::SAVED_CURSOR));
    Buffer {
        mode: r.slot_get(g, i, slot::MODE),
        x: i32::from(x),
        y: i32::from(y),
        attr: r.slot_get(g, i, slot::ATTRIBUTES) as u16,
        pending: flags & flag::PENDING_WRAP != 0,
        visible: r.slot_get(g, i, slot::CURSOR_VISIBLE) != 0,
        saved: (flags & flag::SAVED != 0).then_some((
            i32::from(sx),
            i32::from(sy),
            r.slot_get(g, i, slot::SAVED_ATTR) as u16,
        )),
        vt: Vt {
            state: r.slot_get(g, i, slot::VT_STATE) as u8,
            buf: r.units(g, super::slot_off(i) + slot::VT_BUF, vt_len),
        },
    }
}

fn store(r: &Record, g: &Guard<'_>, i: usize, b: &Buffer) {
    let mut flags = r.slot_get(g, i, slot::FLAGS) & !(flag::PENDING_WRAP | flag::SAVED);
    if b.pending {
        flags |= flag::PENDING_WRAP;
    }
    if let Some((x, y, a)) = b.saved {
        flags |= flag::SAVED;
        r.slot_set(g, i, slot::SAVED_CURSOR, pack(x as i16, y as i16));
        r.slot_set(g, i, slot::SAVED_ATTR, u32::from(a));
    }
    r.slot_set(g, i, slot::FLAGS, flags);
    r.slot_set(g, i, slot::MODE, b.mode);
    r.slot_set(g, i, slot::CURSOR, pack(b.x as i16, b.y as i16));
    r.slot_set(g, i, slot::ATTRIBUTES, u32::from(b.attr));
    r.slot_set(g, i, slot::CURSOR_VISIBLE, u32::from(b.visible));
    r.slot_set(g, i, slot::VT_STATE, u32::from(b.vt.state));
    let n = b.vt.buf.len().min(screen::VT_MAX);
    r.set_units(g, super::slot_off(i) + slot::VT_BUF, &b.vt.buf[..n]);
    r.slot_set(g, i, slot::VT_LEN, n as u32);
}

/// What the terminal is known to have, for slot `i`.
fn term_of(c: &Console, g: &Guard<'_>, i: usize) -> Term {
    let r = &c.record;
    let (cols, rows) = unpack(r.get(g, at::TERMINAL));
    // While the output side is the user's, its `ONLCR` returns at a new
    // line (D653 item 2).
    let onlcr = !c.output_owned(g) && c.tty().is_some_and(|t| sys::tty::tcgetattr(t).is_ok_and(|t| t.output_returns()));
    Term {
        attr: r.get(g, at::TERM_ATTR) as u16,
        onlcr,
        active: r.get(g, at::ACTIVE) as usize == i,
        cols: i32::from(cols).max(1),
        rows: i32::from(rows).max(1),
    }
}

/// Write `units` to slot `i` through its mode (or, for an echo, as
/// processed output without VT): the terminal's bytes.
fn process(c: &Console, g: &Guard<'_>, i: usize, units: &[u16], echo: bool) -> Vec<u8> {
    let r = &c.record;
    let mut buf = load(r, g, i);
    let mode_was = buf.mode;
    if echo {
        buf.mode = (buf.mode & (mode::ENABLE_WRAP_AT_EOL_OUTPUT | mode::DISABLE_NEWLINE_AUTO_RETURN))
            | mode::ENABLE_PROCESSED_OUTPUT;
    }
    let mut term = term_of(c, g, i);
    let mut grid = SlotGrid::new(g, i);
    let mut out = Vec::new();
    Writer { grid: &mut grid, buf: &mut buf, term: &mut term, out: &mut out, began: 0 }.write(units);
    if echo {
        buf.mode = mode_was;
    }
    store(r, g, i, &buf);
    if term.active {
        r.set(g, at::TERM_ATTR, u32::from(term.attr));
    } else {
        let f = r.slot_get(g, i, slot::FLAGS);
        r.slot_set(g, i, slot::FLAGS, f | flag::DIRTY);
    }
    out
}

/// Under the writer: the cursor asked for first if `ask` (a call that
/// depends on it), then `f` under the record's lock, then its bytes
/// written. `f`'s answer.
fn with_terminal<T>(c: &Console, ask: bool, f: impl FnOnce(&Guard<'_>) -> (T, Vec<u8>)) -> T {
    let w = c.writer.clone();
    let mut w = w.lock().unwrap_or_else(|p| p.into_inner());
    if ask {
        query_cursor(c, &mut **w);
    }
    let (t, bytes) = {
        let g = c.record.lock();
        c.refresh_size(&g);
        f(&g)
    };
    if !bytes.is_empty() {
        let _ = w.write_all(&bytes).and_then(|()| w.flush());
    }
    t
}

/// `WriteConsoleA` and `NtWriteFile` to slot `i` (D653 item 1): the bytes
/// through the output code page, an unfinished UTF-8 character kept in the
/// slot for the next write. Every byte counts as written.
pub(crate) fn write_bytes(c: &Console, i: usize, data: &[u8]) {
    with_terminal(c, false, |g| {
        let r = &c.record;
        let cp = r.get(g, at::OUTPUT_CP);
        let n = (r.slot_get(g, i, slot::CARRY_LEN) as usize).min(3);
        let mut carry = r.slot_get(g, i, slot::CARRY).to_le_bytes()[..n].to_vec();
        let units = decode(cp, &mut carry, data);
        let mut word = [0u8; 4];
        word[..carry.len()].copy_from_slice(&carry);
        r.slot_set(g, i, slot::CARRY, u32::from_le_bytes(word));
        r.slot_set(g, i, slot::CARRY_LEN, carry.len() as u32);
        ((), process(c, g, i, &units, false))
    });
}

/// A cooked read's echo (D652 item 3) to the active buffer: through this
/// output path, so the shadow and the cursor follow it (processed output,
/// no VT).
pub(crate) fn echo(c: &Console, units: &[u16]) {
    with_terminal(c, false, |g| {
        let i = c.record.get(g, at::ACTIVE) as usize;
        ((), process(c, g, i, units, true))
    });
}

/// Bytes in code page `cp` as units (D653 item 1). Under 65001 an
/// unfinished sequence at the end goes to `carry` and the next call starts
/// with it; an invalid one is U+FFFD (r1 `cp-screen-wca-82-65001`).
pub(crate) fn decode(cp: u32, carry: &mut Vec<u8>, data: &[u8]) -> Vec<u16> {
    if cp != 65001 {
        carry.clear();
        return data.iter().map(|&b| decode_byte(cp, b)).collect();
    }
    let mut bytes = std::mem::take(carry);
    bytes.extend_from_slice(data);
    let mut out = Vec::new();
    let mut rest = &bytes[..];
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.extend(s.encode_utf16());
                break;
            }
            Err(e) => {
                let ok = std::str::from_utf8(&rest[..e.valid_up_to()]).expect("the valid part");
                out.extend(ok.encode_utf16());
                match e.error_len() {
                    Some(n) => {
                        out.push(0xFFFD);
                        rest = &rest[e.valid_up_to() + n..];
                    }
                    None => {
                        *carry = rest[e.valid_up_to()..].to_vec();
                        break;
                    }
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------ the cursor

/// Does the active buffer's cursor match the terminal's?
pub(crate) fn cursor_known(c: &Console) -> bool {
    let g = c.record.lock();
    c.record.get(&g, at::CURSOR_KNOWN) != 0
}

/// Ask the terminal for its cursor, once (D653 item 3).
pub(crate) fn ensure_cursor(c: &Console) {
    if cursor_known(c) {
        return;
    }
    let w = c.writer.clone();
    let mut w = w.lock().unwrap_or_else(|p| p.into_inner());
    query_cursor(c, &mut **w);
}

/// The cursor query under the writer (D653 item 3), once: `ESC [ 6 n`,
/// then the report slice 3's parser parks (whichever attached process
/// reads it), at most [`CURSOR_QUERY`]. A report re-bases the active
/// buffer's cursor (its cells stay as they are); without one the assumed
/// cursor stays.
fn query_cursor(c: &Console, w: &mut dyn Write) {
    let Some(tty) = c.tty() else {
        // A headless console's cursor is the shadow's (D655 item 2).
        let g = c.record.lock();
        c.record.set(&g, at::CURSOR_KNOWN, 1);
        return;
    };
    let (before, restore) = {
        let g = c.record.lock();
        if c.record.get(&g, at::CURSOR_KNOWN) != 0 || c.is_detached() {
            return;
        }
        // The terminal's state is saved first, as for any change.
        if c.save_locked(&g).is_err() {
            c.record.set(&g, at::CURSOR_KNOWN, 1);
            return;
        }
        c.arm_locked(&g);
        let restore = sys::tty::tcgetattr(tty).ok().filter(|t| t.canonical() || t.echo());
        if let Some(t) = restore {
            let _ = sys::tty::tcsetattr(tty, &t.with_line_and_echo(false, false));
        }
        (c.record.get(&g, at::CPR_COUNT), restore)
    };
    let _ = w.write_all(b"\x1b[6n").and_then(|()| w.flush());
    let deadline = std::time::Instant::now() + CURSOR_QUERY;
    let report = loop {
        {
            let g = c.record.lock();
            super::input::pump(c, &g, true);
            if c.record.get(&g, at::CPR_COUNT) != before {
                let last = c.record.get(&g, at::CPR_LAST);
                break Some((last as u16, (last >> 16) as u16));
            }
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            break None;
        }
        let _ = sys::tty::wait_readable(tty, (deadline - now).min(std::time::Duration::from_millis(20)));
    };
    if let Some(t) = restore {
        let _ = sys::tty::tcsetattr(tty, &t);
    }
    let g = c.record.lock();
    let r = &c.record;
    let i = r.get(&g, at::ACTIVE) as usize;
    let (bw, bh) = unpack(r.slot_get(&g, i, slot::BUFFER));
    if let Some((row, col)) = report {
        let (x, y) = (i32::from(col) - 1, i32::from(row) - 1);
        let (x, y) = (x.clamp(0, i32::from(bw).max(1) - 1), y.clamp(0, i32::from(bh).max(1) - 1));
        r.slot_set(&g, i, slot::CURSOR, pack(x as i16, y as i16));
        let f = r.slot_get(&g, i, slot::FLAGS);
        r.slot_set(&g, i, slot::FLAGS, f & !flag::PENDING_WRAP);
    }
    r.set(&g, at::CURSOR_KNOWN, 1);
}

impl Console {
    /// The start of a console that minwine's `CreatePseudoConsole` made
    /// (D653 item 3, slice 6's caller): as conhost starts one with flags
    /// 0, the terminal gets `ESC [ 2 J ESC [ m ESC [ H`, and the shadow is
    /// blank with its cursor at 0,0.
    pub fn start_pseudoconsole(&self) {
        let w = self.writer.clone();
        let mut w = w.lock().unwrap_or_else(|p| p.into_inner());
        {
            let g = self.record.lock();
            let r = &self.record;
            self.refresh_size(&g);
            let i = r.get(&g, at::ACTIVE) as usize;
            let fill = Cell::blank(defaults::ATTRIBUTES as u16);
            let mut grid = SlotGrid::new(&g, i);
            let (gw, gh) = grid.size();
            for y in 0..gh {
                for x in 0..gw {
                    grid.set(x, y, fill);
                }
            }
            r.slot_set(&g, i, slot::CURSOR, 0);
            r.slot_set(&g, i, slot::ATTRIBUTES, defaults::ATTRIBUTES);
            r.set(&g, at::TERM_ATTR, defaults::ATTRIBUTES);
            r.set(&g, at::CURSOR_KNOWN, 1);
        }
        let _ = w.write_all(b"\x1b[2J\x1b[m\x1b[H").and_then(|()| w.flush());
    }
}

// ------------------------------------------------------------ the record's calls

/// `GetConsoleScreenBufferInfoEx` of slot `i` (D651 item 7, D653 item 3).
pub(crate) fn screen_info(c: &Console, g: &Guard<'_>, i: usize) -> Vec<u8> {
    let r = &c.record;
    let (bx, by) = unpack(r.slot_get(g, i, slot::BUFFER));
    let (tx, ty) = unpack(r.get(g, at::TERMINAL));
    let mut v = vec![0u8; con::SCREEN_INFO_SIZE];
    let mut put = |off: usize, bytes: &[u8]| v[off..off + bytes.len()].copy_from_slice(bytes);
    put(si::CB_SIZE, &(con::SCREEN_INFO_SIZE as u32).to_le_bytes());
    put(si::SIZE, &r.slot_get(g, i, slot::BUFFER).to_le_bytes());
    put(si::CURSOR, &r.slot_get(g, i, slot::CURSOR).to_le_bytes());
    put(si::ATTRIBUTES, &(r.slot_get(g, i, slot::ATTRIBUTES) as u16 & screen::RENDERED).to_le_bytes());
    put(si::WINDOW, &r.slot_get(g, i, slot::WINDOW_LT).to_le_bytes());
    put(si::WINDOW + 4, &r.slot_get(g, i, slot::WINDOW_RB).to_le_bytes());
    // The largest window the buffer and the terminal allow.
    put(si::MAXIMUM_WINDOW, &pack(bx.min(tx), by.min(ty)).to_le_bytes());
    put(si::POPUP_ATTRIBUTES, &defaults::POPUP_ATTRIBUTES.to_le_bytes());
    put(si::FULLSCREEN, &0u32.to_le_bytes());
    for (k, col) in defaults::COLOR_TABLE.iter().enumerate() {
        put(si::COLOR_TABLE + 4 * k, &col.to_le_bytes());
    }
    v
}

/// An output `SetConsoleMode` of slot `i`: the mode, and `DECAWM` to the
/// terminal when an active buffer's wrap changes (D653 item 2).
pub(crate) fn set_mode(c: &Console, g: &Guard<'_>, i: usize, v: u32) -> Vec<u8> {
    let r = &c.record;
    let old = r.slot_get(g, i, slot::MODE);
    r.slot_set(g, i, slot::MODE, v);
    let wrap = mode::ENABLE_WRAP_AT_EOL_OUTPUT;
    if v & wrap == 0 {
        let f = r.slot_get(g, i, slot::FLAGS);
        r.slot_set(g, i, slot::FLAGS, f & !flag::PENDING_WRAP);
    }
    if (old ^ v) & wrap != 0 && r.get(g, at::ACTIVE) as usize == i {
        return if v & wrap != 0 { b"\x1b[?7h".to_vec() } else { b"\x1b[?7l".to_vec() };
    }
    Vec::new()
}

/// `SetConsoleCursorPosition` of slot `i` (inside the buffer): `CUP` for
/// the active buffer (D653 item 3), whose cursor the terminal's then is.
pub(crate) fn set_cursor(c: &Console, g: &Guard<'_>, i: usize, x: i16, y: i16) -> Vec<u8> {
    let r = &c.record;
    r.slot_set(g, i, slot::CURSOR, pack(x, y));
    let f = r.slot_get(g, i, slot::FLAGS);
    r.slot_set(g, i, slot::FLAGS, f & !flag::PENDING_WRAP);
    if r.get(g, at::ACTIVE) as usize != i {
        return Vec::new();
    }
    r.set(g, at::CURSOR_KNOWN, 1);
    screen::cup(i32::from(x), i32::from(y))
}

/// A handle object now names slot `i`; a slot that is no buffer is slot 0.
pub(crate) fn retain(c: &Console, i: usize) -> usize {
    let g = c.record.lock();
    let r = &c.record;
    let i = if r.slot_in_use(&g, i) { i } else { 0 };
    let n = r.slot_get(&g, i, slot::REFS);
    r.slot_set(&g, i, slot::REFS, n.saturating_add(1));
    i
}

/// A handle object naming slot `i` went: a buffer no handle names and
/// that is not active goes (slot 0 stays).
pub(crate) fn release(c: &Console, i: usize) {
    let g = c.record.lock();
    let r = &c.record;
    let n = r.slot_get(&g, i, slot::REFS).saturating_sub(1);
    r.slot_set(&g, i, slot::REFS, n);
    free_if_unused(r, &g, i);
}

fn free_if_unused(r: &Record, g: &Guard<'_>, i: usize) {
    if i != 0 && r.slot_get(g, i, slot::REFS) == 0 && r.get(g, at::ACTIVE) as usize != i {
        r.slot_set(g, i, slot::FLAGS, 0);
    }
}

/// `CreateConsoleScreenBuffer` (D651 item 4, D658 item 4): a new buffer of
/// the terminal's size, mode 0x7, cursor 0,0, attribute 0x7, and a handle
/// to it. Past [`MAX_SCREENS`], `STATUS_NO_MEMORY`.
pub(crate) fn create_screen_buffer(
    b: &mut crate::NtLayer,
    console: &Arc<Console>,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
) -> Result<Done, NtStatus> {
    if input.len() != 12 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let word = |k: usize| u32::from_le_bytes(input[4 * k..4 * k + 4].try_into().expect("4 bytes"));
    let (access, attributes, flags) = (word(0), word(1), word(2));
    if flags != con::CONSOLE_TEXTMODE_BUFFER {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if output_length < 8 {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let i = {
        let g = console.record.lock();
        let r = &console.record;
        console.refresh_size(&g);
        let i = (1..MAX_SCREENS).find(|&i| !r.slot_in_use(&g, i)).ok_or(NtStatus::NO_MEMORY)?;
        r.init_slot(&g, i, unpack(r.get(&g, at::TERMINAL)));
        i
    };
    let object = Object::Console(super::ConsoleHandle::of_slot(true, Some(console.clone()), i));
    let entry = Entry {
        object,
        access: Access(access),
        inherit: attributes & nt_types::file::OBJ_INHERIT != 0,
        protect: false,
    };
    let h = b.handles.insert_entry(entry)?;
    let reply = NtReply::Out {
        status: NtStatus::SUCCESS,
        outputs: vec![Output::new(output.addr(), h.0.to_le_bytes().to_vec())],
    };
    Ok(Done::Reply(reply))
}

/// A `SMALL_RECT`: left, top, right, bottom.
type Rect = [i32; 4];

fn rect_arg(b: &[u8]) -> Rect {
    let v = |k: usize| i32::from(i16::from_le_bytes([b[2 * k], b[2 * k + 1]]));
    [v(0), v(1), v(2), v(3)]
}

fn rect_bytes(r: Rect) -> Vec<u8> {
    r.iter().flat_map(|&v| (v as i16).to_le_bytes()).collect()
}

fn coord(b: &[u8]) -> (i32, i32) {
    (i32::from(i16::from_le_bytes([b[0], b[1]])), i32::from(i16::from_le_bytes([b[2], b[3]])))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"))
}

fn intersect(a: Rect, b: Rect) -> Rect {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

fn is_empty(r: Rect) -> bool {
    r[0] > r[2] || r[1] > r[3]
}

/// The rows a run of `n` cells from `(x, y)` covers, in a buffer `w` wide.
fn run_rows(x: i32, y: i32, n: i32, w: i32) -> Vec<(i32, i32, i32)> {
    let mut rows = Vec::new();
    let (mut x, mut y, mut left) = (x, y, n);
    while left > 0 {
        let k = left.min(w - x);
        rows.push((y, x, x + k - 1));
        left -= k;
        x = 0;
        y += 1;
    }
    rows
}

/// Render `rows` of slot `i` if it is active (D653 item 4): `CUP` + `SGR`
/// + text, then the cursor back.
fn render_rows(c: &Console, g: &Guard<'_>, i: usize, rows: &[(i32, i32, i32)]) -> Vec<u8> {
    let r = &c.record;
    let mut term = term_of(c, g, i);
    if !term.active {
        let f = r.slot_get(g, i, slot::FLAGS);
        r.slot_set(g, i, slot::FLAGS, f | flag::DIRTY);
        return Vec::new();
    }
    let buf = load(r, g, i);
    let grid = SlotGrid::new(g, i);
    let mut out = Vec::new();
    screen::render(&grid, &buf, &mut term, rows, &mut out);
    r.set(g, at::TERM_ATTR, u32::from(term.attr));
    out
}

/// A call whose outcome comes with its terminal bytes, without the
/// NT-layer lock; `ask`: it renders and puts the cursor back, so it asks
/// for an unknown cursor first.
fn job(
    c: &Arc<Console>,
    ask: bool,
    return_length: Option<GuestPtr<u32>>,
    f: impl FnOnce(&Console, &Guard<'_>) -> (Result<(u32, Vec<Output>), NtStatus>, Vec<u8>) + Send + 'static,
) -> Done {
    let c = c.clone();
    Done::Write(TerminalWrite::job(move || {
        let r = with_terminal(&c, ask, |g| f(&c, g));
        match r {
            Ok((n, mut outputs)) => {
                if let Some(p) = return_length {
                    outputs.push(Output::u32(p, n));
                }
                NtReply::Out { status: NtStatus::SUCCESS, outputs }
            }
            Err(s) => NtReply::Status(s),
        }
    }))
}

/// The cells' units of a character write: units (W) or bytes through the
/// output code page (A, each character's byte count beside it).
fn chars_of(cp: u32, ansi: bool, data: &[u8]) -> Result<Vec<(u16, u32)>, NtStatus> {
    if !ansi {
        if !data.len().is_multiple_of(2) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        return Ok(data.chunks(2).map(|p| (u16::from_le_bytes([p[0], p[1]]), 1)).collect());
    }
    if cp != 65001 {
        return Ok(data.iter().map(|&b| (decode_byte(cp, b), 1)).collect());
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k < data.len() {
        let mut carry = Vec::new();
        let len = (1..=4.min(data.len() - k)).find(|&n| std::str::from_utf8(&data[k..k + n]).is_ok()).unwrap_or(1);
        let units = decode(cp, &mut carry, &data[k..k + len]);
        let units = if units.is_empty() { vec![0xFFFD] } else { units };
        for (j, u) in units.iter().enumerate() {
            out.push((*u, if j == 0 { len as u32 } else { 0 }));
        }
        k += len;
    }
    Ok(out)
}

/// The screen-buffer operations of slot `i` (`output_op`, D653 item 4 as
/// D658 item 4 amends it).
#[allow(clippy::too_many_arguments)]
pub(crate) fn request(
    c: &Arc<Console>,
    i: usize,
    op: u32,
    input: &[u8],
    output: GuestPtr<u8>,
    output_length: u32,
    return_length: Option<GuestPtr<u32>>,
) -> Result<Done, NtStatus> {
    // The reads report cells relative to the cursor's place: an unknown
    // cursor is asked for first, without the NT-layer lock (D653 item 3).
    if matches!(op, oo::READ_CHARS | oo::READ_ATTRS | oo::READ_RECT) && !cursor_known(c) {
        let (c, input) = (c.clone(), input.to_vec());
        return Ok(Done::Write(TerminalWrite::job(move || {
            ensure_cursor(&c);
            match request(&c, i, op, &input, output, output_length, return_length) {
                Ok(Done::Reply(r)) => r,
                Ok(_) => NtReply::Status(NtStatus::INTERNAL_ERROR),
                Err(s) => NtReply::Status(s),
            }
        })));
    }
    let r = &c.record;
    let ansi_flag = |f: u32| -> Result<bool, NtStatus> {
        if f & !rf::ANSI != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        Ok(f & rf::ANSI != 0)
    };
    let reply = |data: Vec<u8>, n: Option<u32>| {
        let mut outputs = Vec::new();
        if !data.is_empty() {
            outputs.push(Output::new(output.addr(), data));
        }
        if let (Some(p), Some(n)) = (return_length, n) {
            outputs.push(Output::u32(p, n));
        }
        Ok(Done::Reply(NtReply::Out { status: NtStatus::SUCCESS, outputs }))
    };
    match op {
        oo::WRITE => {
            if !input.len().is_multiple_of(2) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let units: Vec<u16> = input.chunks(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            let n = units.len() as u32;
            if units.is_empty() {
                return reply(Vec::new(), Some(0));
            }
            Ok(job(c, false, return_length, move |c, g| (Ok((n, Vec::new())), process(c, g, i, &units, false))))
        }
        oo::WRITE_A => {
            let data = input.to_vec();
            let n = data.len() as u32;
            if data.is_empty() {
                return reply(Vec::new(), Some(0));
            }
            let c2 = c.clone();
            Ok(Done::Write(TerminalWrite::job(move || {
                write_bytes(&c2, i, &data);
                let mut outputs = Vec::new();
                if let Some(p) = return_length {
                    outputs.push(Output::u32(p, n));
                }
                NtReply::Out { status: NtStatus::SUCCESS, outputs }
            })))
        }
        oo::READ_CHARS | oo::READ_ATTRS => {
            let want = if op == oo::READ_CHARS { 12 } else { 8 };
            if input.len() != want {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (x, y) = coord(input);
            let count = u32_at(input, 4) as usize;
            let ansi = op == oo::READ_CHARS && ansi_flag(u32_at(input, 8))?;
            let g = r.lock();
            let grid = SlotGrid::new(&g, i);
            let (w, h) = grid.size();
            // Outside the buffer: nothing read, success (r2 `roc-outside`).
            if x < 0 || y < 0 || x >= w || y >= h {
                return reply(Vec::new(), Some(0));
            }
            let cells = count.min(((h - y) * w - x) as usize);
            let cp = r.get(&g, at::OUTPUT_CP);
            let mut data = Vec::new();
            let mut n = 0u32;
            for k in 0..cells as i32 {
                let (cx, cy) = ((x + k) % w, y + (x + k) / w);
                let cell = grid.get(cx, cy);
                if op == oo::READ_ATTRS {
                    if data.len() + 2 > output_length as usize {
                        break;
                    }
                    data.extend(cell.attr.to_le_bytes());
                    n += 1;
                } else if ansi {
                    let b = encode_char(cp, &[cell.ch]);
                    if data.len() + b.len() > output_length as usize {
                        break;
                    }
                    n += b.len() as u32;
                    data.extend(b);
                } else {
                    if data.len() + 2 > output_length as usize {
                        break;
                    }
                    data.extend(cell.ch.to_le_bytes());
                    n += 1;
                }
            }
            reply(data, Some(n))
        }
        oo::WRITE_CHARS | oo::WRITE_ATTRS => {
            let head = if op == oo::WRITE_CHARS { 8 } else { 4 };
            if input.len() < head {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (x, y) = coord(input);
            let items: Vec<(u16, u32)> = if op == oo::WRITE_CHARS {
                let ansi = ansi_flag(u32_at(input, 4))?;
                let cp = {
                    let g = r.lock();
                    r.get(&g, at::OUTPUT_CP)
                };
                chars_of(cp, ansi, &input[head..])?
            } else {
                if !(input.len() - head).is_multiple_of(2) {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                input[head..].chunks(2).map(|p| (u16::from_le_bytes([p[0], p[1]]), 1)).collect()
            };
            {
                // A start outside the buffer is 87 (r2 `woc-outside-*`).
                let g = r.lock();
                let (w, h) = SlotGrid::new(&g, i).size();
                if x < 0 || y < 0 || x >= w || y >= h {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
            }
            if items.is_empty() {
                return reply(Vec::new(), Some(0));
            }
            Ok(job(c, true, return_length, move |c, g| {
                let mut grid = SlotGrid::new(g, i);
                let (w, h) = grid.size();
                let (x, y) = (x.min(w - 1), y.min(h - 1));
                let k = (items.len() as i32).min((h - y) * w - x);
                let mut n = 0u32;
                for (j, &(v, cost)) in items[..k as usize].iter().enumerate() {
                    let j = j as i32;
                    let (cx, cy) = ((x + j) % w, y + (x + j) / w);
                    let mut cell = grid.get(cx, cy);
                    if op == oo::WRITE_CHARS {
                        cell.ch = v;
                        cell.attr &= !(screen::LEADING | screen::TRAILING);
                    } else {
                        cell.attr = v;
                    }
                    grid.set(cx, cy, cell);
                    n += cost;
                }
                let rows = run_rows(x, y, k, w);
                (Ok((n, Vec::new())), render_rows(c, g, i, &rows))
            }))
        }
        oo::FILL => {
            if input.len() != 16 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let (x, y) = coord(input);
            let count = u32_at(input, 4);
            let (kind, value) = (u32_at(input, 8), u32_at(input, 12));
            if kind > oo::fill::ATTRIBUTE {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            Ok(job(c, true, return_length, move |c, g| {
                let r = &c.record;
                let mut grid = SlotGrid::new(g, i);
                let (w, h) = grid.size();
                // Outside: success, nothing filled (r2 `fill-*-outside`);
                // clipped at the buffer's end (`fill-*-past`, `-all`).
                if x < 0 || y < 0 || x >= w || y >= h || count == 0 {
                    return (Ok((0, Vec::new())), Vec::new());
                }
                let k = (count as i64).min(i64::from((h - y) * w - x)) as i32;
                let ch = match kind {
                    oo::fill::CHAR_W => value as u16,
                    _ => decode_byte(r.get(g, at::OUTPUT_CP), value as u8),
                };
                for j in 0..k {
                    let (cx, cy) = ((x + j) % w, y + (x + j) / w);
                    let mut cell = grid.get(cx, cy);
                    if kind == oo::fill::ATTRIBUTE {
                        cell.attr = value as u16;
                    } else {
                        cell.ch = ch;
                        cell.attr &= !(screen::LEADING | screen::TRAILING);
                    }
                    grid.set(cx, cy, cell);
                }
                let rows = run_rows(x, y, k, w);
                (Ok((k as u32, Vec::new())), render_rows(c, g, i, &rows))
            }))
        }
        oo::READ_RECT => {
            if input.len() != 12 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let region = rect_arg(input);
            let ansi = ansi_flag(u32_at(input, 8))?;
            let g = r.lock();
            let grid = SlotGrid::new(&g, i);
            let (w, h) = grid.size();
            // Clipped to the buffer (r2 `rco-*`).
            let clip = intersect(region, [0, 0, w - 1, h - 1]);
            let mut data = rect_bytes(clip);
            if !is_empty(clip) {
                let cells = ((clip[2] - clip[0] + 1) * (clip[3] - clip[1] + 1)) as usize;
                if 8 + 4 * cells > output_length as usize {
                    return Err(NtStatus::BUFFER_TOO_SMALL);
                }
                let cp = r.get(&g, at::OUTPUT_CP);
                for y in clip[1]..=clip[3] {
                    for x in clip[0]..=clip[2] {
                        let cell = grid.get(x, y);
                        let ch = if ansi { u16::from(encode_char(cp, &[cell.ch])[0]) } else { cell.ch };
                        data.extend(ch.to_le_bytes());
                        data.extend(cell.attr.to_le_bytes());
                    }
                }
            }
            if data.len() > output_length as usize {
                return Err(NtStatus::BUFFER_TOO_SMALL);
            }
            reply(data, None)
        }
        oo::WRITE_RECT => {
            if input.len() < 12 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let region = rect_arg(input);
            let ansi = ansi_flag(u32_at(input, 8))?;
            if is_empty(region) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let cells = ((region[2] - region[0] + 1) as usize) * ((region[3] - region[1] + 1) as usize);
            if input.len() != 12 + 4 * cells || output_length < 8 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let data = input[12..].to_vec();
            Ok(job(c, true, None, move |c, g| {
                let r = &c.record;
                let cp = r.get(g, at::OUTPUT_CP);
                let mut grid = SlotGrid::new(g, i);
                let (w, h) = grid.size();
                let clip = intersect(region, [0, 0, w - 1, h - 1]);
                let rw = region[2] - region[0] + 1;
                let mut rows = Vec::new();
                if !is_empty(clip) {
                    for y in clip[1]..=clip[3] {
                        for x in clip[0]..=clip[2] {
                            let k = (4 * ((y - region[1]) * rw + (x - region[0]))) as usize;
                            let ch = u16::from_le_bytes([data[k], data[k + 1]]);
                            let ch = if ansi { decode_byte(cp, ch as u8) } else { ch };
                            let attr = u16::from_le_bytes([data[k + 2], data[k + 3]]);
                            grid.set(x, y, Cell { ch, attr });
                        }
                        rows.push((y, clip[0], clip[2]));
                    }
                }
                let out = vec![Output::new(output.addr(), rect_bytes(clip))];
                (Ok((0, out)), render_rows(c, g, i, &rows))
            }))
        }
        oo::SCROLL => {
            if input.len() != 32 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let src = rect_arg(&input[0..8]);
            let has_clip = u32_at(input, 8) != 0;
            let clip_arg = rect_arg(&input[12..20]);
            let dest = coord(&input[20..24]);
            let fill_ch = u16::from_le_bytes([input[24], input[25]]);
            let fill_attr = u16::from_le_bytes([input[26], input[27]]);
            let ansi = ansi_flag(u32_at(input, 28))?;
            Ok(job(c, true, None, move |c, g| {
                let r = &c.record;
                let mut grid = SlotGrid::new(g, i);
                let (w, h) = grid.size();
                let whole = [0, 0, w - 1, h - 1];
                let s = intersect(src, whole);
                if is_empty(s) {
                    return (Err(NtStatus::INVALID_PARAMETER), Vec::new());
                }
                let clip = intersect(if has_clip { clip_arg } else { whole }, whole);
                // The destination moves with the source's clipping.
                let (dx, dy) = (dest.0 + (s[0] - src[0]), dest.1 + (s[1] - src[1]));
                let d = [dx, dy, dx + s[2] - s[0], dy + s[3] - s[1]];
                let ch = if ansi { decode_byte(r.get(g, at::OUTPUT_CP), fill_ch as u8) } else { fill_ch };
                let fill = Cell { ch, attr: fill_attr };
                let inside = |x: i32, y: i32, q: Rect| x >= q[0] && x <= q[2] && y >= q[1] && y <= q[3];
                let copy: Vec<Vec<Cell>> =
                    (s[1]..=s[3]).map(|y| (s[0]..=s[2]).map(|x| grid.get(x, y)).collect()).collect();
                // The source's cells the destination does not cover get the
                // fill; then the destination gets the source (r2 `scroll`).
                for y in s[1]..=s[3] {
                    for x in s[0]..=s[2] {
                        if !inside(x, y, d) && inside(x, y, clip) {
                            grid.set(x, y, fill);
                        }
                    }
                }
                for y in d[1]..=d[3] {
                    for x in d[0]..=d[2] {
                        if inside(x, y, clip) {
                            grid.set(x, y, copy[(y - d[1]) as usize][(x - d[0]) as usize]);
                        }
                    }
                }
                let changed = intersect([s[0].min(d[0]), s[1].min(d[1]), s[2].max(d[2]), s[3].max(d[3])], clip);
                let rows: Vec<(i32, i32, i32)> = if is_empty(changed) {
                    Vec::new()
                } else {
                    (changed[1]..=changed[3]).map(|y| (y, changed[0], changed[2])).collect()
                };
                (Ok((0, Vec::new())), render_rows(c, g, i, &rows))
            }))
        }
        oo::SET_TEXT_ATTRIBUTE => {
            if input.len() != 4 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let g = r.lock();
            // The attribute of later writes (r2 `text-attr`).
            r.slot_set(&g, i, slot::ATTRIBUTES, u32_at(input, 0) & 0xFFFF);
            reply(Vec::new(), None)
        }
        oo::SET_ACTIVE => Ok(job(c, true, None, move |c, g| (Ok((0, Vec::new())), set_active(c, g, i)))),
        _ => Err(NtStatus::INVALID_PARAMETER),
    }
}

/// `SetConsoleActiveScreenBuffer` (D653 item 4, D658 item 4): from the
/// first buffer to another, the terminal's alternate screen and the new
/// buffer rendered; back to the first, the alternate screen left (and the
/// first buffer's cells re-rendered if they changed meanwhile); between
/// two others, the new one rendered over the alternate screen.
fn set_active(c: &Console, g: &Guard<'_>, i: usize) -> Vec<u8> {
    let r = &c.record;
    let old = r.get(g, at::ACTIVE) as usize;
    if old == i {
        return Vec::new();
    }
    r.set(g, at::ACTIVE, i as u32);
    let mut term = term_of(c, g, i);
    let buf = load(r, g, i);
    let grid = SlotGrid::new(g, i);
    let mut out = Vec::new();
    if i == 0 {
        out.extend_from_slice(b"\x1b[?1049l");
        term.attr = r.get(g, at::TERM_ATTR_MAIN) as u16;
        let flags = r.slot_get(g, 0, slot::FLAGS);
        if flags & flag::DIRTY != 0 {
            let (w, h) = grid.size();
            let rows: Vec<(i32, i32, i32)> = (0..h).map(|y| (y, 0, w - 1)).collect();
            screen::render(&grid, &buf, &mut term, &rows, &mut out);
            r.slot_set(g, 0, slot::FLAGS, flags & !flag::DIRTY);
        } else {
            screen::put_cursor(&grid, &buf, &mut term, &mut out);
        }
        let m = buf.mode & mode::ENABLE_WRAP_AT_EOL_OUTPUT != 0;
        out.extend_from_slice(if m { b"\x1b[?7h" } else { b"\x1b[?7l" });
        out.extend_from_slice(if buf.visible { b"\x1b[?25h" } else { b"\x1b[?25l" });
    } else {
        if old == 0 {
            out.extend_from_slice(b"\x1b[?1049h");
            r.set(g, at::TERM_ATTR_MAIN, r.get(g, at::TERM_ATTR));
        }
        screen::render_all(&grid, &buf, &mut term, &mut out);
        let f = r.slot_get(g, i, slot::FLAGS);
        r.slot_set(g, i, slot::FLAGS, f & !flag::DIRTY);
    }
    r.set(g, at::TERM_ATTR, u32::from(term.attr));
    r.set(g, at::CURSOR_KNOWN, 1);
    free_if_unused(r, g, old);
    out
}

/// `NtWriteFile` of an output handle (D653 item 1): `WriteConsoleA`'s
/// path; every byte counts.
pub(crate) fn write_file(handle: &super::ConsoleHandle, data: &[u8]) -> Result<usize, NtStatus> {
    let c = handle.console.as_ref().ok_or(NtStatus::INVALID_HANDLE)?;
    if !data.is_empty() {
        write_bytes(c, handle.screen(), data);
    }
    Ok(data.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_carries_an_unfinished_character() {
        // r1 `cp-wca-split-65001`: C3 then A9 is one "é".
        let mut carry = Vec::new();
        assert!(decode(65001, &mut carry, b"\xc3").is_empty());
        assert_eq!(carry, b"\xc3");
        assert_eq!(decode(65001, &mut carry, b"\xa9"), [0xE9]);
        assert!(carry.is_empty());
        // `82` is U+FFFD under 65001 and "é" under 437; C3 A9 under 437 is
        // "├⌐" (r1 `cp-screen-*`).
        assert_eq!(decode(65001, &mut carry, b"\x82"), [0xFFFD]);
        assert_eq!(decode(437, &mut carry, b"\x82"), [0xE9]);
        assert_eq!(decode(437, &mut carry, b"\xc3\xa9"), [0x251C, 0x2310]);
        assert_eq!(decode(65001, &mut carry, b"a\xe2\x82"), [0x61]);
        assert_eq!(decode(65001, &mut carry, b"\xacb"), [0x20AC, 0x62]);
    }

    #[test]
    fn character_writes_count_bytes_under_utf8() {
        assert_eq!(chars_of(65001, true, "a\u{e9}".as_bytes()).unwrap(), [(0x61, 1), (0xE9, 2)]);
        assert_eq!(chars_of(437, true, b"\x82").unwrap(), [(0xE9, 1)]);
        assert_eq!(chars_of(65001, true, b"\xff").unwrap(), [(0xFFFD, 1)]);
        assert!(chars_of(437, false, b"abc").is_err());
    }

    #[test]
    fn runs_cover_rows() {
        assert_eq!(run_rows(77, 1, 6, 80), [(1, 77, 79), (2, 0, 2)]);
        assert_eq!(run_rows(0, 0, 0, 80), []);
    }
}
