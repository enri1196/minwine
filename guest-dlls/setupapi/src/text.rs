//! Text: the program's strings of either width, and minwine's own.

use crate::ptr::GuestPtr;

/// The program's characters: bytes for an A function, UTF-16 for a W one.
/// Every text of this DLL's is ASCII, so a byte is a unit.
#[derive(Clone, Copy)]
pub enum Chars {
    Ansi(GuestPtr<u8>),
    Wide(GuestPtr<u16>),
}

impl Chars {
    pub fn is_null(self) -> bool {
        match self {
            Chars::Ansi(p) => p.is_null(),
            Chars::Wide(p) => p.is_null(),
        }
    }

    /// The size of `n` characters in bytes.
    pub fn bytes(self, n: usize) -> u32 {
        match self {
            Chars::Ansi(_) => n as u32,
            Chars::Wide(_) => 2 * n as u32,
        }
    }

    fn get(self, i: usize) -> u16 {
        match self {
            Chars::Ansi(p) => p.add(i).read().into(),
            Chars::Wide(p) => p.add(i).read(),
        }
    }

    /// Store `units` from the first character on; the caller checked that there
    /// is room.
    pub fn write(self, units: impl Iterator<Item = u16>) {
        for (i, u) in units.enumerate() {
            match self {
                Chars::Ansi(p) => p.add(i).write(u as u8),
                Chars::Wide(p) => p.add(i).write(u),
            }
        }
    }
}

/// The longest device instance id (`MAX_DEVICE_ID_LEN`).
const MAX_DEVICE_ID_LEN: usize = 200;

/// A text of at most 511 units (a HID record's hardware ids are the longest).
#[derive(Clone, Copy)]
pub struct Text {
    units: [u16; 512],
    len: usize,
}

impl Text {
    pub const fn new() -> Text {
        Text { units: [0; 512], len: 0 }
    }

    pub fn push(&mut self, u: u16) {
        if self.len < self.units.len() - 1 {
            self.units[self.len] = u;
            self.len += 1;
        }
    }

    /// `self` with `units` after it.
    pub fn and(mut self, units: impl IntoIterator<Item = u16>) -> Text {
        for u in units {
            self.push(u);
        }
        self
    }

    /// The program's NUL-terminated string; `None` for one longer than a device
    /// instance id can be.
    pub fn read(from: Chars) -> Option<Text> {
        let mut t = Text::new();
        for i in 0..MAX_DEVICE_ID_LEN {
            match from.get(i) {
                0 => return Some(t),
                u => t.push(u),
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn units(&self) -> &[u16] {
        &self.units[..self.len]
    }

    /// Its units and a NUL.
    pub fn terminated(&self) -> impl Iterator<Item = u16> {
        self.units[..=self.len].iter().copied()
    }

    /// Its first `n` parts, which backslashes separate.
    fn parts(&self, n: usize) -> &[u16] {
        let mut ends = self.units().iter().enumerate().filter(|(_, u)| **u == BACKSLASH);
        &self.units[..ends.nth(n - 1).map_or(self.len, |(end, _)| end)]
    }

    /// Is this device instance id what `filter` names: a device, an enumerator
    /// (`HID`), or an enumerator and a device id?
    pub fn is_of(&self, filter: &Text) -> bool {
        let parts = filter.units().iter().filter(|u| **u == BACKSLASH).count() + 1;
        same(self.parts(parts), filter.units())
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Text {
        Text::new().and(s.encode_utf16())
    }
}

pub const BACKSLASH: u16 = b'\\' as u16;

fn upper(u: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&u) { u - 32 } else { u }
}

/// Are they equal, but for the case of ASCII letters?
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| upper(x) == upper(y))
}
