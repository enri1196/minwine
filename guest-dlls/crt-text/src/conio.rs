//! conio (D656, amended by D658 item 6 and D660 item 2): console input and
//! output that never go through stdio.
//!
//! - **Handles.** conio reads `CONIN$` and writes `CONOUT$`, which it opens
//!   on first use and keeps; it never reads stdin. Without a console the
//!   opens fail: input is `EOF`/`WEOF`, output `EOF`/`WEOF`/-1.
//! - **Keys.** `_getch` and `_getwch` read key-down records with
//!   `ReadConsoleInputW`, the input mode 0 for the read and restored after.
//!   A character comes once per key-down record; `_getch` converts it
//!   through the console's input code page and returns the bytes one per
//!   call. A key without a character gives `0x00` or `0xE0` and then its
//!   code (`crt::conio::extended_key`).
//! - **Pushback.** `_ungetch` holds 3 values and `_ungetwch` 1, first in
//!   first out, separate, per process (D658 item 6). The rest of a
//!   multibyte character and an extended key's code wait in the same
//!   queues. A pushed-back value is returned before any console input and
//!   is not echoed.
//! - **Echo.** The `e` forms echo a character they read from the console
//!   through `_putwch`; an extended key's codes are not echoed.
//! - **Lines.** `_cgets_s` and `_cgetws_s` are cooked reads of size − 1
//!   units on conio's own `CONIN$` (D660 item 2, `crt::conio::Lines`).
//! - **Output.** `_putch`, `_cputs` and the narrow printf entry convert
//!   through the CRT locale's code page and write with `WriteConsoleW`.
//! - **Locking.** One conio lock per runtime DLL.
//! - **States (D1328).** ucrtbase and msvcrt each link this module, so each
//!   has its own handles, pushback and lock. A function takes `st`, whose
//!   locale converts, and `state`, whose `errno` it sets: ucrtbase's `_o_`
//!   forms convert in the application's locale and report in the OS state
//!   (D154).

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crt::conio::{self as logic, EOF, Fifo, LineCall, Lines, NARROW_DEPTH, WEOF, WIDE_DEPTH};
use crt::printf::{self, Config, Error, Out, Unit};
use crt::scanf;
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use guest_common::sync::CriticalSectionStorage;

use crate::Crt;
use crate::errno::{self, EBADF, EILSEQ, EINVAL};
use crate::imports::*;
use crate::invalid::fail_in;
use crate::locale::{file_codepage_in, mb_to_wide_in};
use crate::printf::GuestEnv;
use crate::scanf::{Read, Source, scan_source};

const R: Ordering = Ordering::Relaxed;

const INVALID_HANDLE_VALUE: u64 = u64::MAX;

const GENERIC_READ: u32 = 0x8000_0000;

const GENERIC_WRITE: u32 = 0x4000_0000;

const FILE_SHARE_READ: u32 = 1;

const FILE_SHARE_WRITE: u32 = 2;

const OPEN_EXISTING: u32 = 3;

const KEY_EVENT: u32 = 1;

/// `ENABLE_PROCESSED_INPUT | ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT`.
const COOKED: u32 = 0x7;

/// The conio lock (`CRITICAL_SECTION`).
static LOCK: CriticalSectionStorage = CriticalSectionStorage::new();

/// conio's `CONIN$` and `CONOUT$`, 0 until opened.
static CONIN: AtomicU64 = AtomicU64::new(0);

static CONOUT: AtomicU64 = AtomicU64::new(0);

/// `_ungetch`'s and `_ungetwch`'s pushback (`Fifo::to_bits`).
static NARROW: AtomicU64 = AtomicU64::new(0);

static WIDE: AtomicU64 = AtomicU64::new(0);

/// The lone line feed a line read left (`Lines`).
static LINE_FEED: AtomicBool = AtomicBool::new(false);

/// `_putch`'s incomplete multibyte character: bytes in bits 8.., the
/// count in bits 0..8.
static PUTCH: AtomicU64 = AtomicU64::new(0);

/// Called from `DLL_PROCESS_ATTACH`.
pub fn init() {
    RtlInitializeCriticalSection(LOCK.addr());
}

pub fn locked<T>(f: impl FnOnce() -> T) -> T {
    RtlEnterCriticalSection(LOCK.addr());
    let r = f();
    RtlLeaveCriticalSection(LOCK.addr());
    r
}

/// conio's handle in `slot`, opened on first use (not inheritable).
fn open(slot: &AtomicU64, name: &[u16]) -> Option<u64> {
    let h = slot.load(Ordering::Acquire);
    if h != 0 {
        return Some(h);
    }
    let h = CreateFileW(
        name.as_ptr() as u64,
        GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        0,
        OPEN_EXISTING,
        0,
        0,
    );
    if h == INVALID_HANDLE_VALUE || h == 0 {
        return None;
    }
    match slot.compare_exchange(0, h, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Some(h),
        Err(other) => {
            CloseHandle(h);
            Some(other)
        }
    }
}

fn conin() -> Option<u64> {
    const NAME: [u16; 7] = [b'C' as u16, b'O' as u16, b'N' as u16, b'I' as u16, b'N' as u16, b'$' as u16, 0];
    open(&CONIN, &NAME)
}

fn conout() -> Option<u64> {
    const NAME: [u16; 8] =
        [b'C' as u16, b'O' as u16, b'N' as u16, b'O' as u16, b'U' as u16, b'T' as u16, b'$' as u16, 0];
    open(&CONOUT, &NAME)
}

fn narrow() -> Fifo<NARROW_DEPTH> {
    Fifo::from_bits(NARROW.load(R))
}

fn set_narrow(f: Fifo<NARROW_DEPTH>) {
    NARROW.store(f.to_bits(), R);
}

fn wide() -> Fifo<WIDE_DEPTH> {
    Fifo::from_bits(WIDE.load(R))
}

fn set_wide(f: Fifo<WIDE_DEPTH>) {
    WIDE.store(f.to_bits(), R);
}

// ------------------------------------------------------------------ keys

/// A key-down record's character (`uChar`), or its extended codes.
enum Key {
    Char(u16),
    Extended(u8, u8),
}

/// What a key-down record can produce, if anything.
fn key_of(rec: &[u32; 5]) -> Option<Key> {
    if rec[0] & 0xFFFF != KEY_EVENT || rec[1] == 0 {
        return None;
    }
    let ch = (rec[3] >> 16) as u16;
    if ch != 0 {
        return Some(Key::Char(ch));
    }
    logic::extended_key(rec[3] as u16, rec[4]).map(|(lead, code)| Key::Extended(lead, code))
}

/// Wait for the next key that produces something, with the input mode 0
/// for the read. `None` without a console or when the read fails.
fn read_key() -> Option<Key> {
    let h = conin()?;
    let mut old = 0u32;
    let restore = GetConsoleMode(h, ptr::addr_of(&mut old)) != 0;
    SetConsoleMode(h, 0);
    let key = loop {
        let mut rec = [0u32; 5];
        let mut n = 0u32;
        if ReadConsoleInputW(h, rec.as_mut_ptr() as u64, 1, ptr::addr_of(&mut n)) == 0 || n == 0 {
            break None;
        }
        if let Some(k) = key_of(&rec) {
            break Some(k);
        }
    };
    if restore {
        SetConsoleMode(h, old);
    }
    key
}

pub fn getch_impl(echo: bool) -> i32 {
    let mut f = narrow();
    if let Some(v) = f.pop() {
        set_narrow(f);
        return i32::from(v);
    }
    match read_key() {
        None => EOF,
        Some(Key::Extended(lead, code)) => {
            f.push(u16::from(code));
            set_narrow(f);
            i32::from(lead)
        }
        Some(Key::Char(wc)) => {
            let mut b = [0u8; 8];
            let unit = [wc];
            let n = WideCharToMultiByte(GetConsoleCP(), 0, unit.as_ptr() as u64, 1, b.as_mut_ptr() as u64, 8, 0, 0);
            if n <= 0 {
                return EOF;
            }
            for &t in &b[1..n as usize] {
                f.push(u16::from(t));
            }
            set_narrow(f);
            if echo {
                putwch_impl(wc);
            }
            i32::from(b[0])
        }
    }
}

pub fn getwch_impl(echo: bool) -> u16 {
    let mut f = wide();
    if let Some(v) = f.pop() {
        set_wide(f);
        return v;
    }
    match read_key() {
        None => WEOF,
        Some(Key::Extended(lead, code)) => {
            f.push(u16::from(code));
            set_wide(f);
            u16::from(lead)
        }
        Some(Key::Char(wc)) => {
            if echo {
                putwch_impl(wc);
            }
            wc
        }
    }
}

pub fn ungetch_impl(c: i32) -> i32 {
    let mut f = narrow();
    let r = logic::ungetch(&mut f, c);
    set_narrow(f);
    r
}

pub fn ungetwch_impl(c: u16) -> u16 {
    let mut f = wide();
    let r = logic::ungetwch(&mut f, c);
    set_wide(f);
    r
}

/// Records `_kbhit` looks at in one peek.
const PEEK: usize = 128;

pub fn kbhit_impl() -> i32 {
    if !narrow().is_empty() || !wide().is_empty() {
        return 1;
    }
    let Some(h) = conin() else { return 0 };
    loop {
        let mut queued = 0u32;
        if GetNumberOfConsoleInputEvents(h, ptr::addr_of(&mut queued)) == 0 || queued == 0 {
            return 0;
        }
        let mut recs = [[0u32; 5]; PEEK];
        let mut n = 0u32;
        let want = queued.min(PEEK as u32);
        if PeekConsoleInputW(h, recs.as_mut_ptr() as u64, want, ptr::addr_of(&mut n)) == 0 || n == 0 {
            return 0;
        }
        if recs[..n as usize].iter().any(|r| key_of(r).is_some()) {
            return 1;
        }
        // None of them can produce a character: drop them.
        let mut dropped = 0u32;
        if ReadConsoleInputW(h, recs.as_mut_ptr() as u64, n, ptr::addr_of(&mut dropped)) == 0 {
            return 0;
        }
    }
}

// ---------------------------------------------------------------- output

fn write_units(units: &[u16]) -> bool {
    if units.is_empty() {
        return true;
    }
    let Some(h) = conout() else { return false };
    let mut done = 0usize;
    while done < units.len() {
        let mut w = 0u32;
        let rest = &units[done..];
        let n = rest.len().min(u32::MAX as usize) as u32;
        if WriteConsoleW(h, rest.as_ptr() as u64, n, ptr::addr_of(&mut w), 0) == 0 || w == 0 {
            return false;
        }
        done += w as usize;
    }
    true
}

pub fn putwch_impl(c: u16) -> u16 {
    if write_units(&[c]) { c } else { WEOF }
}

/// Bytes a multibyte character in the CRT locale still needs after
/// `bytes`, or `None` if they cannot start one.
fn still_needed(st: impl Crt, bytes: &[u8]) -> Option<usize> {
    if file_codepage_in(st) != 65001 {
        return None;
    }
    let need = match bytes[0] {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    if bytes.len() >= need || bytes[1..].iter().any(|&b| b & 0xC0 != 0x80) {
        return None;
    }
    Some(need - bytes.len())
}

/// Narrow text in the CRT locale's code page, converted to UTF-16 and
/// written in pieces. An incomplete character at the end waits in
/// `pending`.
struct NarrowSink<S: Crt> {
    st: S,
    buf: [u16; 256],
    n: usize,
    pending: [u8; 4],
    plen: usize,
    failed: bool,
    unmappable: bool,
}

impl<S: Crt> NarrowSink<S> {
    fn new(st: S) -> Self {
        NarrowSink { st, buf: [0; 256], n: 0, pending: [0; 4], plen: 0, failed: false, unmappable: false }
    }
    fn unit(&mut self, u: u16) {
        if self.n == self.buf.len() {
            self.flush();
        }
        self.buf[self.n] = u;
        self.n += 1;
    }
    fn flush(&mut self) {
        if !write_units(&self.buf[..self.n]) {
            self.failed = true;
        }
        self.n = 0;
    }
    fn byte(&mut self, b: u8) {
        self.pending[self.plen] = b;
        self.plen += 1;
        let bytes = &self.pending[..self.plen];
        match mb_to_wide_in(self.st, bytes) {
            Some((u, k, used)) if used == self.plen => {
                for &x in &u[..k] {
                    self.unit(x);
                }
                self.plen = 0;
            }
            _ if still_needed(self.st, bytes).is_some() => {}
            _ => {
                self.unmappable = true;
                self.plen = 0;
            }
        }
    }
}

impl<S: Crt> Out<u8> for NarrowSink<S> {
    fn put(&mut self, s: &[u8]) {
        for &b in s {
            self.byte(b);
        }
    }
}

/// Wide text, written in pieces.
struct WideSink {
    buf: [u16; 256],
    n: usize,
    failed: bool,
}

impl Out<u16> for WideSink {
    fn put(&mut self, s: &[u16]) {
        for &u in s {
            if self.n == self.buf.len() {
                self.failed |= !write_units(&self.buf[..self.n]);
                self.n = 0;
            }
            self.buf[self.n] = u;
            self.n += 1;
        }
    }
}

pub fn putch_impl(st: impl Crt, c: i32) -> i32 {
    let saved = PUTCH.load(R);
    let mut sink = NarrowSink::new(st);
    let plen = (saved & 0xFF) as usize;
    for (i, b) in sink.pending.iter_mut().take(plen.min(3)).enumerate() {
        *b = (saved >> (8 + 8 * i)) as u8;
    }
    sink.plen = plen.min(3);
    sink.byte(c as u8);
    let mut keep = sink.plen as u64;
    for (i, &b) in sink.pending[..sink.plen].iter().enumerate() {
        keep |= u64::from(b) << (8 + 8 * i);
    }
    PUTCH.store(keep, R);
    sink.flush();
    if sink.failed || sink.unmappable { EOF } else { c }
}

pub fn cputs_in(st: impl Crt, state: impl Crt, s: u64) -> i32 {
    if s == 0 {
        return fail_in(state, -1);
    }
    locked(|| {
        let mut sink = NarrowSink::new(st);
        sink.put(crate::ptr::cstr(s));
        sink.flush();
        if sink.failed || sink.unmappable { -1 } else { 0 }
    })
}

pub fn cputws_in(state: impl Crt, s: u64) -> i32 {
    if s == 0 {
        return fail_in(state, -1);
    }
    locked(|| {
        let mut sink = WideSink { buf: [0; 256], n: 0, failed: false };
        let len = ptr::wcslen(s);
        for c in GuestSlice::new(GuestPtr::<u16>::new(s), len).iter() {
            sink.put(&[c]);
        }
        let ok = write_units(&sink.buf[..sink.n]);
        if sink.failed || !ok { -1 } else { 0 }
    })
}

// ---------------------------------------------------------------- printf

fn print_result(state: impl Crt, r: Result<usize, Error>, failed: bool, unmappable: bool) -> i32 {
    match r {
        Err(Error::Invalid) => fail_in(state, -1),
        Err(Error::Encoding) => {
            errno::set_in(state, EILSEQ);
            -1
        }
        Ok(_) if unmappable => {
            errno::set_in(state, EILSEQ);
            -1
        }
        Ok(_) if failed => -1,
        Ok(n) => n.min(i32::MAX as usize) as i32,
    }
}

pub fn vcprintf_with<C: Unit>(st: impl Crt, state: impl Crt, format: u64, va: u64, cfg: &Config) -> i32 {
    if format == 0 {
        return fail_in(state, -1);
    }
    locked(|| {
        let mut env = GuestEnv::new_in(st, va);
        if C::WIDE {
            let mut sink = WideSink { buf: [0; 256], n: 0, failed: false };
            let r = printf::format::<u16, _, _>(format, &mut env, &mut sink, cfg);
            let ok = write_units(&sink.buf[..sink.n]);
            print_result(state, r, sink.failed || !ok, false)
        } else {
            let mut sink = NarrowSink::new(st);
            let r = printf::format::<u8, _, _>(format, &mut env, &mut sink, cfg);
            sink.flush();
            print_result(state, r, sink.failed, sink.unmappable)
        }
    })
}

// ----------------------------------------------------------------- scanf

/// conio input for the scanner: `_getche` (or `_getwche`) one character
/// at a time; what the scan did not consume goes back to the pushback, in
/// order, as far as the pushback takes it.
struct Keys {
    wide: bool,
}

impl Source for Keys {
    fn next(&self) -> Option<Read> {
        let unit = if self.wide {
            let c = getwch_impl(true);
            if c == WEOF {
                return None;
            }
            u32::from(c)
        } else {
            let c = getch_impl(true);
            if c == EOF {
                return None;
            }
            c as u32 & 0xFFFF
        };
        Some(Read { unit, ..Read::default() })
    }

    fn give_back(&self, reads: impl DoubleEndedIterator<Item = Read>) {
        for r in reads {
            if self.wide {
                ungetwch_impl(r.unit as u16);
            } else {
                ungetch_impl(r.unit as i32);
            }
        }
    }
}

/// `v_cscanf` and its forms: `st` has the locale, `state` the `errno`.
pub fn vcscanf_in(st: impl Crt, state: impl Crt, cfg: scanf::Config, format: u64, va: u64) -> i32 {
    if format == 0 {
        return fail_in(state, EOF);
    }
    locked(|| scan_source(st, cfg, &Keys { wide: cfg.wide }, format, va))
}

// ----------------------------------------------------------------- lines

/// A cooked read of `count` units into `buf` with the input mode
/// `COOKED` for the read; the units read, or the OS error.
fn cooked_read(h: u64, buf: u64, count: u32, wide: bool) -> Result<usize, u32> {
    let mut old = 0u32;
    let restore = GetConsoleMode(h, ptr::addr_of(&mut old)) != 0;
    SetConsoleMode(h, COOKED);
    let mut n = 0u32;
    let ok = if wide {
        ReadConsoleW(h, buf, count, ptr::addr_of(&mut n), 0)
    } else {
        ReadConsoleA(h, buf, count, ptr::addr_of(&mut n), 0)
    };
    let e = GetLastError();
    if restore {
        SetConsoleMode(h, old);
    }
    if ok == 0 { Err(e) } else { Ok(n as usize) }
}

/// `_cgets_s`/`_cgetws_s` in `state` (D660 item 2).
pub fn cgets_in(state: impl Crt, buf: u64, size: u64, size_read: u64, wide: bool) -> i32 {
    let unit = if wide { 2 } else { 1 };
    let put = |i: u64, v: u16| {
        if wide {
            GuestPtr::<u16>::new(buf).add(i as usize).write(v)
        } else {
            GuestPtr::<u8>::new(buf).add(i as usize).write(v as u8)
        }
    };
    if buf == 0 || size == 0 {
        return fail_in(state, EINVAL);
    }
    put(0, 0);
    if size_read == 0 {
        return fail_in(state, EINVAL);
    }
    ptr::write_ptr(size_read, 0);
    locked(|| {
        let mut lines = Lines::from_bits(LINE_FEED.load(R));
        let r = match logic::line_count(usize::try_from(size).unwrap_or(usize::MAX), wide) {
            LineCall::Invalid | LineCall::Nothing => 0,
            LineCall::ConsumeAndReport => {
                // The line is read and dropped (r3 `cgets-s-1-call
                // records=1`); what Windows returns after it is not
                // modelled (D660).
                if !lines.take_pending()
                    && let Some(h) = conin()
                {
                    let mut one = [0u8; 4];
                    let _ = cooked_read(h, one.as_mut_ptr() as u64, 1, false);
                }
                state.invalid_parameter();
                0
            }
            LineCall::Read(count) => {
                if lines.take_pending() {
                    0
                } else if let Some(h) = conin() {
                    let count = count.min(u32::MAX as usize >> 1) as u32;
                    match cooked_read(h, buf, count, wide) {
                        Ok(n) => {
                            let keep = lines.finish(n, |i| {
                                let a = buf + unit * i as u64;
                                if wide { u32::from(ptr::read_u16(a)) } else { u32::from(ptr::read_u8(a)) }
                            });
                            put(keep as u64, 0);
                            ptr::write_ptr(size_read, keep as u64);
                            0
                        }
                        Err(e) => {
                            let code = crt::dosmap::errno_of(e);
                            errno::set_in(state, code);
                            code
                        }
                    }
                } else {
                    errno::set_in(state, EBADF);
                    EBADF
                }
            }
        };
        LINE_FEED.store(lines.bits(), R);
        r
    })
}

/// The legacy forms: element 0 is the size, element 1 gets the count, the
/// string starts at element 2 (D656 item 4).
pub fn cgets_legacy(state: impl Crt, buf: u64, wide: bool) -> u64 {
    if buf == 0 {
        return fail_in(state, 0);
    }
    let unit = if wide { 2 } else { 1 };
    let size = if wide { u64::from(ptr::read_u16(buf)) } else { u64::from(ptr::read_u8(buf)) };
    let mut n = 0u64;
    if cgets_in(state, buf + 2 * unit, size, ptr::addr_of(&mut n), wide) != 0 {
        return 0;
    }
    if wide {
        GuestPtr::<u16>::new(buf).add(1).write(n as u16);
    } else {
        GuestPtr::<u8>::new(buf).add(1).write(n as u8);
    }
    buf + 2 * unit
}

// ------------------------------------------------------------------ beep
