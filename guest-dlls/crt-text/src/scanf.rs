//! `scanf` from the caller's string: `crt::scanf` over guest memory (D106,
//! D183).

use core::cell::Cell;

use crt::scanf::{self, Config, EOF, Scan};
use guest_common::ptr::{self, GuestPtr, VaList};

use crate::{Crt, invalid, locale};

/// The `va_list` and the stores, shared by every input.
pub struct Args {
    pub va: VaList,
}

impl Args {
    pub fn new(va: u64) -> Args {
        Args { va: VaList::new(va) }
    }

    pub fn arg(&mut self) -> u64 {
        self.va.arg()
    }
}

pub fn store(addr: u64, value: u64, size: usize) {
    match size {
        1 => ptr::write_u8(addr, value as u8),
        2 => ptr::write_u16(addr, value as u16),
        4 => ptr::write_u32(addr, value as u32),
        _ => ptr::write_u64(addr, value),
    }
}

/// [`mb_to_wide`] in CRT state `st`'s locale (D890).
pub fn mb_to_wide_in(st: impl Crt, bytes: &[u8]) -> Option<(u16, usize)> {
    // A character outside the BMP is not one `wchar_t`.
    match locale::mb_to_wide_in(st, bytes)? {
        (u, 1, used) => Some((u[0], used)),
        _ => None,
    }
}

/// [`wide_to_mb`] in CRT state `st`'s locale (D890).
pub fn wide_to_mb_in(st: impl Crt, c: u16) -> Option<([u8; 4], usize)> {
    locale::wide_to_mb_in(st, u32::from(c))
}

/// A format string in guest memory: `wide` units or bytes, read no
/// further than the NUL.
pub struct Format {
    pub addr: u64,
    pub wide: bool,
}

impl Format {
    pub fn at(&self, i: usize) -> u32 {
        if self.wide {
            u32::from(GuestPtr::<u16>::new(self.addr).add(i).read())
        } else {
            u32::from(GuestPtr::<u8>::new(self.addr).add(i).read())
        }
    }
}

/// A string input of `len` units (or NUL-terminated), converted in `st`'s
/// locale.
pub struct StrScan<S: Crt> {
    st: S,
    fmt: Format,
    fmt_end: Cell<usize>,
    input: u64,
    len: usize,
    args: Args,
}

impl<S: Crt> StrScan<S> {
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
pub fn fmt_at(fmt: &Format, end: &Cell<usize>, i: usize) -> u32 {
    if i >= end.get() {
        return 0;
    }
    let c = fmt.at(i);
    if c == 0 {
        end.set(i);
    }
    c
}

impl<S: Crt> Scan for StrScan<S> {
    const X86: bool = cfg!(target_arch = "x86");
    const OLD_FLOATS: bool = S::LEGACY_FLOATS;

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

pub fn common_vsscanf(st: impl Crt, cfg: Config, input: u64, count: u64, format: u64, va: u64) -> i32 {
    if input == 0 || format == 0 || count == 0 {
        return invalid::fail_in(st, EOF);
    }
    let mut s = StrScan {
        st,
        fmt: Format { addr: format, wide: cfg.wide },
        fmt_end: Cell::new(usize::MAX),
        input,
        len: usize::try_from(count).unwrap_or(usize::MAX),
        args: Args::new(va),
    };
    scanf::scan_with(&mut s, cfg).result
}
