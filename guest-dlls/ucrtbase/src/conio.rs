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
//! - **Locking.** One process-wide conio lock; the `_nolock` forms skip it.
//!   The `_o_` forms are the same functions; those that report an invalid
//!   parameter or set `errno` do so in the OS CRT state (D154).

use core::cell::Cell;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use nt_types::Ptr;

use crt::conio::{self as logic, EOF, Fifo, LineCall, Lines, NARROW_DEPTH, WEOF, WIDE_DEPTH};
use crt::printf::{self, Config, Error, Out, Unit};
use crt::scanf::{self, Scan};
use guest_common::ptr::{self, GuestPtr, GuestSlice};
use guest_common::sync::CriticalSectionStorage;

use crate::errno::{self, EBADF, EILSEQ, EINVAL, State};
use crate::imports::{
    CloseHandle, CreateFileW, GetConsoleCP, GetConsoleMode, GetLastError, GetNumberOfConsoleInputEvents,
    PeekConsoleInputW, ReadConsoleA, ReadConsoleInputW, ReadConsoleW, RtlEnterCriticalSection,
    RtlInitializeCriticalSection, RtlLeaveCriticalSection, SetConsoleMode, Sleep, WideCharToMultiByte, WriteConsoleW,
};
use crate::printf::{GuestEnv, config, config_p};
use crate::scanf::{Args, Format, fmt_at};
use crate::{invalid, locale, lowio};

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

fn locked<T>(f: impl FnOnce() -> T) -> T {
    RtlEnterCriticalSection(LOCK.addr());
    let r = f();
    RtlLeaveCriticalSection(LOCK.addr());
    r
}

fn fail_in<T>(state: State, ret: T) -> T {
    invalid::parameter_for(state);
    errno::set_in(state, EINVAL);
    ret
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

fn getch_impl(echo: bool) -> i32 {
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

fn getwch_impl(echo: bool) -> u16 {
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

/// `int _getch(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getch() -> i32 {
    locked(|| getch_impl(false))
}

/// `int _getch_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getch_nolock() -> i32 {
    getch_impl(false)
}

/// `int _getche(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getche() -> i32 {
    locked(|| getch_impl(true))
}

/// `int _getche_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getche_nolock() -> i32 {
    getch_impl(true)
}

/// `wint_t _getwch(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwch() -> u16 {
    locked(|| getwch_impl(false))
}

/// `wint_t _getwch_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwch_nolock() -> u16 {
    getwch_impl(false)
}

/// `wint_t _getwche(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwche() -> u16 {
    locked(|| getwch_impl(true))
}

/// `wint_t _getwche_nolock(void)`
#[unsafe(no_mangle)]
pub extern "C" fn _getwche_nolock() -> u16 {
    getwch_impl(true)
}

/// `int _ungetch_nolock(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetch_nolock(c: i32) -> i32 {
    let mut f = narrow();
    let r = logic::ungetch(&mut f, c);
    set_narrow(f);
    r
}

/// `int _ungetch(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetch(c: i32) -> i32 {
    locked(|| _ungetch_nolock(c))
}

/// `wint_t _ungetwch_nolock(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetwch_nolock(c: u16) -> u16 {
    let mut f = wide();
    let r = logic::ungetwch(&mut f, c);
    set_wide(f);
    r
}

/// `wint_t _ungetwch(wint_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _ungetwch(c: u16) -> u16 {
    locked(|| _ungetwch_nolock(c))
}

/// Records `_kbhit` looks at in one peek.
const PEEK: usize = 128;

fn kbhit_impl() -> i32 {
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

/// `int _kbhit(void)`: 1 when pushback is pending or a queued key-down
/// record gives a character or an extended code; peeks without waiting.
#[unsafe(no_mangle)]
pub extern "C" fn _kbhit() -> i32 {
    locked(kbhit_impl)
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

fn putwch_impl(c: u16) -> u16 {
    if write_units(&[c]) { c } else { WEOF }
}

/// Bytes a multibyte character in the CRT locale still needs after
/// `bytes`, or `None` if they cannot start one.
fn still_needed(bytes: &[u8]) -> Option<usize> {
    if locale::file_codepage() != 65001 {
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
struct NarrowSink {
    buf: [u16; 256],
    n: usize,
    pending: [u8; 4],
    plen: usize,
    failed: bool,
    unmappable: bool,
}

impl NarrowSink {
    fn new() -> Self {
        NarrowSink { buf: [0; 256], n: 0, pending: [0; 4], plen: 0, failed: false, unmappable: false }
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
        match locale::mb_to_wide(bytes) {
            Some((u, k, used)) if used == self.plen => {
                for &x in &u[..k] {
                    self.unit(x);
                }
                self.plen = 0;
            }
            _ if still_needed(bytes).is_some() => {}
            _ => {
                self.unmappable = true;
                self.plen = 0;
            }
        }
    }
}

impl Out<u8> for NarrowSink {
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

fn putch_impl(c: i32) -> i32 {
    let saved = PUTCH.load(R);
    let mut sink = NarrowSink::new();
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

/// `int _putch(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putch(c: i32) -> i32 {
    locked(|| putch_impl(c))
}

/// `int _putch_nolock(int c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putch_nolock(c: i32) -> i32 {
    putch_impl(c)
}

/// `wint_t _putwch(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putwch(c: u16) -> u16 {
    locked(|| putwch_impl(c))
}

/// `wint_t _putwch_nolock(wchar_t c)`
#[unsafe(no_mangle)]
pub extern "C" fn _putwch_nolock(c: u16) -> u16 {
    putwch_impl(c)
}

fn cputs_in(state: State, s: u64) -> i32 {
    if s == 0 {
        return fail_in(state, -1);
    }
    locked(|| {
        let mut sink = NarrowSink::new();
        sink.put(crate::ptr::cstr(s));
        sink.flush();
        if sink.failed || sink.unmappable { -1 } else { 0 }
    })
}

fn cputws_in(state: State, s: u64) -> i32 {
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

/// `int _cputs(const char *s)`: 0, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _cputs(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputs_in(State::App, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cputs(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputs_in(State::Os, s)
}

/// `int _cputws(const wchar_t *s)`: 0, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn _cputws(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputws_in(State::App, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cputws(s: Ptr) -> i32 {
    let s = nt_types::wide(s);
    cputws_in(State::Os, s)
}

// ---------------------------------------------------------------- printf

fn print_result(state: State, r: Result<usize, Error>, failed: bool, unmappable: bool) -> i32 {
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

fn vcprintf_with<C: Unit>(state: State, format: u64, va: u64, cfg: &Config) -> i32 {
    if format == 0 {
        return fail_in(state, -1);
    }
    locked(|| {
        let mut env = GuestEnv::new_in(State::App, va);
        if C::WIDE {
            let mut sink = WideSink { buf: [0; 256], n: 0, failed: false };
            let r = printf::format::<u16, _, _>(format, &mut env, &mut sink, cfg);
            let ok = write_units(&sink.buf[..sink.n]);
            print_result(state, r, sink.failed || !ok, false)
        } else {
            let mut sink = NarrowSink::new();
            let r = printf::format::<u8, _, _>(format, &mut env, &mut sink, cfg);
            sink.flush();
            print_result(state, r, sink.failed, sink.unmappable)
        }
    })
}

macro_rules! vcprintf_entries {
    ($( $name:ident, $o_name:ident, $unit:ty, $cfg:ident; )*) => {
        $(
            /// `int <name>(unsigned __int64 options, const <char> *format,
            /// _locale_t locale, va_list args)`: the count of characters
            /// written, or -1.
            #[unsafe(no_mangle)]
            pub extern "C" fn $name(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
                vcprintf_with::<$unit>(State::App, nt_types::wide(format), nt_types::wide(va), &$cfg(options))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn $o_name(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
                vcprintf_with::<$unit>(State::Os, nt_types::wide(format), nt_types::wide(va), &$cfg(options))
            }
        )*
    };
}

vcprintf_entries! {
    __conio_common_vcprintf, _o___conio_common_vcprintf, u8, config;
    __conio_common_vcprintf_p, _o___conio_common_vcprintf_p, u8, config_p;
    __conio_common_vcprintf_s, _o___conio_common_vcprintf_s, u8, config;
    __conio_common_vcwprintf, _o___conio_common_vcwprintf, u16, config;
    __conio_common_vcwprintf_p, _o___conio_common_vcwprintf_p, u16, config_p;
    __conio_common_vcwprintf_s, _o___conio_common_vcwprintf_s, u16, config;
}

// ----------------------------------------------------------------- scanf

/// Characters a conio scan may hold ahead of what it consumed.
const WINDOW: usize = 1024;

/// conio input for the scanner: `_getche` (or `_getwche`) one character
/// at a time; what the scan did not consume goes back to the pushback.
struct ConioScan {
    fmt: Format,
    fmt_end: Cell<usize>,
    args: Args,
    window: [Cell<u32>; WINDOW],
    start: Cell<usize>,
    len: Cell<usize>,
    ended: Cell<bool>,
}

impl ConioScan {
    fn fill(&self) -> bool {
        if self.ended.get() || self.len.get() == WINDOW {
            return false;
        }
        let c = if self.fmt.wide {
            let c = getwch_impl(true);
            if c == WEOF { None } else { Some(u32::from(c)) }
        } else {
            let c = getch_impl(true);
            if c == EOF { None } else { Some(c as u32 & 0xFFFF) }
        };
        let Some(c) = c else {
            self.ended.set(true);
            return false;
        };
        self.window[self.len.get()].set(c);
        self.len.set(self.len.get() + 1);
        true
    }

    /// Push back what follows `consumed`, in order, as far as the pushback
    /// takes it.
    fn give_back(&self, consumed: usize) {
        let keep = consumed.saturating_sub(self.start.get()).min(self.len.get());
        for k in keep..self.len.get() {
            let c = self.window[k].get();
            if self.fmt.wide {
                _ungetwch_nolock(c as u16);
            } else {
                _ungetch_nolock(c as i32);
            }
        }
    }
}

impl Scan for ConioScan {
    const X86: bool = cfg!(target_arch = "x86");

    fn fmt(&self, i: usize) -> u32 {
        fmt_at(&self.fmt, &self.fmt_end, i)
    }
    fn input(&self, i: usize) -> Option<u32> {
        let k = i.checked_sub(self.start.get())?;
        while k >= self.len.get() {
            if !self.fill() {
                return None;
            }
        }
        Some(self.window[k].get())
    }
    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        crate::scanf::store(addr, value, size)
    }
    fn commit(&mut self, i: usize) {
        let drop = i.saturating_sub(self.start.get()).min(self.len.get());
        if drop == 0 {
            return;
        }
        let len = self.len.get();
        for k in drop..len {
            self.window[k - drop].set(self.window[k].get());
        }
        self.len.set(len - drop);
        self.start.set(self.start.get() + drop);
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        crate::scanf::mb_to_wide(bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        crate::scanf::wide_to_mb(c)
    }
}

fn vcscanf_in(state: State, options: u64, format: u64, va: u64, wide: bool) -> i32 {
    if format == 0 {
        return fail_in(state, EOF);
    }
    locked(|| {
        let mut s = ConioScan {
            fmt: Format { addr: format, wide },
            fmt_end: Cell::new(usize::MAX),
            args: Args::new(va),
            window: [const { Cell::new(0) }; WINDOW],
            start: Cell::new(0),
            len: Cell::new(0),
            ended: Cell::new(false),
        };
        let r = scanf::scan_with(&mut s, scanf::Config::ucrt(options, wide));
        s.give_back(r.consumed);
        r.result
    })
}

/// `int __conio_common_vcscanf(unsigned __int64 options, const char
/// *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __conio_common_vcscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::App, options, format, va, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o___conio_common_vcscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::Os, options, format, va, false)
}

/// `int __conio_common_vcwscanf(unsigned __int64 options, const wchar_t
/// *format, _locale_t locale, va_list args)`
#[unsafe(no_mangle)]
pub extern "C" fn __conio_common_vcwscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::App, options, format, va, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o___conio_common_vcwscanf(options: u64, format: Ptr, _locale: Ptr, va: Ptr) -> i32 {
    let format = nt_types::wide(format);
    let va = nt_types::wide(va);
    vcscanf_in(State::Os, options, format, va, true)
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
fn cgets_in(state: State, buf: u64, size: u64, size_read: u64, wide: bool) -> i32 {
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
                invalid::parameter_for(state);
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
                            let code = lowio::errno_of(e);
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

/// `errno_t _cgets_s(char *buffer, size_t size, size_t *read)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgets_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::App, buf, size, size_read, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgets_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::Os, buf, size, size_read, false)
}

/// `errno_t _cgetws_s(wchar_t *buffer, size_t size, size_t *read)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgetws_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::App, buf, size, size_read, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgetws_s(buf: Ptr, size: Ptr, size_read: Ptr) -> i32 {
    let buf = nt_types::wide(buf);
    let size = nt_types::wide(size);
    let size_read = nt_types::wide(size_read);
    cgets_in(State::Os, buf, size, size_read, true)
}

/// The legacy forms: element 0 is the size, element 1 gets the count, the
/// string starts at element 2 (D656 item 4).
fn cgets_legacy(state: State, buf: u64, wide: bool) -> u64 {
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

/// `char *_cgets(char *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgets(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::App, buf, false)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgets(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::Os, buf, false)
}

/// `wchar_t *_cgetws(wchar_t *buffer)`
#[unsafe(no_mangle)]
pub extern "C" fn _cgetws(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::App, buf, true)
}

#[unsafe(no_mangle)]
pub extern "C" fn _o__cgetws(buf: Ptr) -> u64 {
    let buf = nt_types::wide(buf);
    cgets_legacy(State::Os, buf, true)
}

// ------------------------------------------------------------------ beep

/// `void _beep(unsigned frequency, unsigned duration)`: `Beep` is POST and
/// minwine plays no tones, so this waits `duration` milliseconds with no
/// sound and no audio device (D656 item 6).
#[unsafe(no_mangle)]
pub extern "C" fn _beep(_frequency: u32, duration: u32) {
    Sleep(duration);
}
