//! `__stdio_common_v*scanf`: `crt::scanf` over guest strings and streams
//! (D106, D183).
//!
//! The `va_list` is a pointer to 8-byte slots (Win64). The string
//! functions read `count` units, or up to the NUL when the count is
//! `(size_t)-1`; a NUL inside the count ends the input too. The stream
//! functions hold the stream's lock for the call, read through its
//! buffer, and give back the characters they read but did not consume
//! (the one that stopped a field). The wide stream function reads an
//! ANSI-mode stream's multibyte characters in the locale's code page
//! (Learn's fwscanf: "behave identically if the stream is opened in ANSI
//! mode"); Unicode stream modes are not supported (D183, partial). Each
//! entry point has an `_o_` twin over the same core (D154, D888, D890).

use core::cell::Cell;
use guest_common::ptr::VaList;
use nt_types::Ptr;

use crt::scanf::{self, Config, EOF, Scan};
use guest_common::ptr::{self, GuestPtr};

use crate::errno::State;
use crate::stdio::{self, Stream};
use crate::{invalid, locale};

/// The `va_list` and the stores, shared by every input.
pub(crate) struct Args {
    pub(crate) va: VaList,
}

impl Args {
    pub(crate) fn new(va: u64) -> Args {
        Args { va: VaList::new(va) }
    }

    pub(crate) fn arg(&mut self) -> u64 {
        self.va.arg()
    }
}

pub(crate) fn store(addr: u64, value: u64, size: usize) {
    match size {
        1 => ptr::write_u8(addr, value as u8),
        2 => ptr::write_u16(addr, value as u16),
        4 => ptr::write_u32(addr, value as u32),
        _ => ptr::write_u64(addr, value),
    }
}

pub(crate) fn mb_to_wide(bytes: &[u8]) -> Option<(u16, usize)> {
    mb_to_wide_in(State::App, bytes)
}

/// [`mb_to_wide`] in CRT state `st`'s locale (D890).
fn mb_to_wide_in(st: State, bytes: &[u8]) -> Option<(u16, usize)> {
    // A character outside the BMP is not one `wchar_t`.
    match locale::mb_to_wide_in(st, bytes)? {
        (u, 1, used) => Some((u[0], used)),
        _ => None,
    }
}

pub(crate) fn wide_to_mb(c: u16) -> Option<([u8; 4], usize)> {
    wide_to_mb_in(State::App, c)
}

/// [`wide_to_mb`] in CRT state `st`'s locale (D890).
fn wide_to_mb_in(st: State, c: u16) -> Option<([u8; 4], usize)> {
    locale::wide_to_mb_in(st, u32::from(c))
}

/// A format string in guest memory: `wide` units or bytes, read no
/// further than the NUL.
pub(crate) struct Format {
    pub(crate) addr: u64,
    pub(crate) wide: bool,
}

impl Format {
    fn at(&self, i: usize) -> u32 {
        if self.wide {
            u32::from(GuestPtr::<u16>::new(self.addr).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(self.addr).add(i).read())
        }
    }
}

/// A string input of `len` units (or NUL-terminated), converted in `st`'s
/// locale.
struct StrScan {
    st: State,
    fmt: Format,
    fmt_end: Cell<usize>,
    input: u64,
    len: usize,
    args: Args,
}

impl StrScan {
    fn unit(&self, i: usize) -> u32 {
        if self.fmt.wide {
            u32::from(GuestPtr::<u16>::new(self.input).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(self.input).add(i).read())
        }
    }
}

/// The format unit at `i`, remembering where the NUL is so nothing past
/// it is read.
pub(crate) fn fmt_at(fmt: &Format, end: &Cell<usize>, i: usize) -> u32 {
    if i >= end.get() {
        return 0;
    }
    let c = fmt.at(i);
    if c == 0 {
        end.set(i);
    }
    c
}

impl Scan for StrScan {
    const X86: bool = cfg!(target_arch = "x86");

    fn fmt(&self, i: usize) -> u32 {
        fmt_at(&self.fmt, &self.fmt_end, i)
    }
    fn input(&self, i: usize) -> Option<u32> {
        if i >= self.len {
            return None;
        }
        match self.unit(i) {
            0 => None,
            u => Some(u),
        }
    }
    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        store(addr, value, size)
    }
    fn mb_to_wide(&self, bytes: &[u8]) -> Option<(u16, usize)> {
        mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        wide_to_mb_in(self.st, c)
    }
}

/// Characters a stream scan may look ahead of what it consumed.
const WINDOW: usize = 2048;

/// A stream input. `window` holds the characters read from the stream
/// and not yet committed, from absolute index `start`; each one keeps
/// the bytes it was read from, to give them back.
struct StreamScan<'a> {
    st: State,
    fmt: Format,
    fmt_end: Cell<usize>,
    stream: &'a Stream,
    args: Args,
    window: [Cell<(u32, [u8; 4], u8)>; WINDOW],
    start: Cell<usize>,
    len: Cell<usize>,
    ended: Cell<bool>,
}

impl StreamScan<'_> {
    /// Read the next character from the stream into the window.
    fn fill(&self) -> bool {
        if self.ended.get() || self.len.get() == WINDOW {
            return false;
        }
        let Some(first) = self.stream.read_byte_in(self.st) else {
            self.ended.set(true);
            return false;
        };
        let mut bytes = [first, 0, 0, 0];
        let mut n = 1usize;
        let unit = if self.fmt.wide {
            // Read the rest of a multibyte character, one byte at a time.
            loop {
                if let Some((u, 1, used)) = locale::mb_to_wide_in(self.st, &bytes[..n])
                    && used == n
                {
                    break u32::from(u[0]);
                }
                let next = if n < 4 { self.stream.read_byte_in(self.st) } else { None };
                match next {
                    Some(b) => {
                        bytes[n] = b;
                        n += 1;
                    }
                    None => {
                        // Not one convertible character: the input ends
                        // here and the bytes go back to the stream.
                        for &b in bytes[..n].iter().rev() {
                            let _ = self.stream.unread_byte(b);
                        }
                        self.ended.set(true);
                        return false;
                    }
                }
            }
        } else {
            u32::from(first)
        };
        self.window[self.len.get()].set((unit, bytes, n as u8));
        self.len.set(self.len.get() + 1);
        true
    }

    /// Give every character after `consumed` back to the stream, last
    /// first.
    fn give_back(&self, consumed: usize) {
        let keep = consumed.saturating_sub(self.start.get()).min(self.len.get());
        for k in (keep..self.len.get()).rev() {
            let (_, bytes, n) = self.window[k].get();
            for &b in bytes[..usize::from(n)].iter().rev() {
                // Only one byte is guaranteed (C); our buffer usually
                // takes more.
                let _ = self.stream.unread_byte(b);
            }
        }
    }
}

impl Scan for StreamScan<'_> {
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
        Some(self.window[k].get().0)
    }
    fn arg(&mut self) -> u64 {
        self.args.arg()
    }
    fn store(&mut self, addr: u64, value: u64, size: usize) {
        store(addr, value, size)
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
        mb_to_wide_in(self.st, bytes)
    }
    fn wide_to_mb(&self, c: u16) -> Option<([u8; 4], usize)> {
        wide_to_mb_in(self.st, c)
    }
}

fn common_vsscanf(st: State, options: u64, input: u64, count: u64, format: u64, va: u64, wide: bool) -> i32 {
    if input == 0 || format == 0 || count == 0 {
        return invalid::fail_in(st, EOF);
    }
    let mut s = StrScan {
        st,
        fmt: Format { addr: format, wide },
        fmt_end: Cell::new(usize::MAX),
        input,
        len: usize::try_from(count).unwrap_or(usize::MAX),
        args: Args::new(va),
    };
    scanf::scan_with(&mut s, Config::ucrt(options, wide)).result
}

fn common_vfscanf(st: State, options: u64, file: u64, format: u64, va: u64, wide: bool) -> i32 {
    if file == 0 || format == 0 {
        return invalid::fail_in(st, EOF);
    }
    stdio::with_in(st, file, EOF, |stream| {
        let mut s = StreamScan {
            st,
            fmt: Format { addr: format, wide },
            fmt_end: Cell::new(usize::MAX),
            stream,
            args: Args::new(va),
            window: [const { Cell::new((0, [0; 4], 0)) }; WINDOW],
            start: Cell::new(0),
            len: Cell::new(0),
            ended: Cell::new(false),
        };
        let r = scanf::scan_with(&mut s, Config::ucrt(options, wide));
        s.give_back(r.consumed);
        r.result
    })
}

// Each entry point and its OS-mode twin run one core with the CRT state
// first (D154, D888, D890): the twin converts in the OS locale and reports
// through the OS `errno` and handler; the stream table is shared (D888).

fn vsscanf_in(st: State, options: u64, input: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsscanf(st, options, input, count, format, va, false)
}

twin! {
    /// `int __stdio_common_vsscanf(unsigned __int64 options, const char *input,
    /// size_t count, const char *format, _locale_t locale, va_list args)`
    __stdio_common_vsscanf, _o___stdio_common_vsscanf =>
        vsscanf_in(options: u64, input: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vswscanf_in(st: State, options: u64, input: u64, count: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vsscanf(st, options, input, count, format, va, true)
}

twin! {
    /// `int __stdio_common_vswscanf(unsigned __int64 options, const wchar_t
    /// *input, size_t count, const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vswscanf, _o___stdio_common_vswscanf =>
        vswscanf_in(options: u64, input: Ptr, count: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfscanf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vfscanf(st, options, file, format, va, false)
}

twin! {
    /// `int __stdio_common_vfscanf(unsigned __int64 options, FILE *stream,
    /// const char *format, _locale_t locale, va_list args)`
    __stdio_common_vfscanf, _o___stdio_common_vfscanf =>
        vfscanf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}

fn vfwscanf_in(st: State, options: u64, file: u64, format: u64, _locale: u64, va: u64) -> i32 {
    common_vfscanf(st, options, file, format, va, true)
}

twin! {
    /// `int __stdio_common_vfwscanf(unsigned __int64 options, FILE *stream,
    /// const wchar_t *format, _locale_t locale, va_list args)`
    __stdio_common_vfwscanf, _o___stdio_common_vfwscanf =>
        vfwscanf_in(options: u64, file: Ptr, format: Ptr, _locale: Ptr, va: Ptr) -> i32
}
