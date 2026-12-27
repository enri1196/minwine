//! The strings that a program gives winmm or has it fill in: `char` for the
//! A functions, UTF-16 for the W ones (D1338).

use crate::ptr::GuestPtr;

/// The program's string, in the form that the function it called takes.
#[derive(Clone, Copy, Debug)]
pub enum Str {
    Ansi(GuestPtr<u8>),
    Wide(GuestPtr<u16>),
}

impl Str {
    /// The string at `addr`, UTF-16 when `wide`.
    pub fn at(addr: u64, wide: bool) -> Str {
        if wide { Str::Wide(GuestPtr::new(addr)) } else { Str::Ansi(GuestPtr::new(addr)) }
    }

    pub fn addr(self) -> u64 {
        match self {
            Str::Ansi(p) => p.addr(),
            Str::Wide(p) => p.addr(),
        }
    }

    pub fn is_null(self) -> bool {
        self.addr() == 0
    }

    pub fn is_wide(self) -> bool {
        matches!(self, Str::Wide(_))
    }

    /// Character `i`, a byte widened as it is (ASCII).
    pub fn get(self, i: usize) -> u16 {
        match self {
            Str::Ansi(p) => p.add(i).read().into(),
            Str::Wide(p) => p.add(i).read(),
        }
    }

    /// Store the ASCII character `c` as character `i`.
    pub fn set_ascii(self, i: usize, c: u8) {
        match self {
            Str::Ansi(p) => p.add(i).write(c),
            Str::Wide(p) => p.add(i).write(c.into()),
        }
    }
}

/// Copy the NUL-terminated string at `p` into `out`, one unit at a time and
/// none past its NUL: its length, or `None` when `out` has no room for it.
pub fn copy_in(p: GuestPtr<u16>, out: &mut [u16]) -> Option<usize> {
    (0..out.len()).find(|&i| {
        out[i] = p.add(i).read();
        out[i] == 0
    })
}

/// Copy `units` and a NUL to `p`, one unit at a time.
pub fn copy_out(p: GuestPtr<u16>, units: &[u16]) {
    for (i, &c) in units.iter().chain(&[0]).enumerate() {
        p.add(i).write(c);
    }
}
