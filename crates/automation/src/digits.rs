//! The decimal digits of a number, for the texts that show some of them.

use com::variant::Val;
use core::fmt::Write;

/// The most digits a number has: a VT_UI8 has 20, a DECIMAL 29.
const MOST: usize = 40;

/// `0.d1d2d3... * 10^point`, without zeros at either end; no digits for zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Digits {
    pub negative: bool,
    d: [u8; MOST],
    len: usize,
    /// The digits before the decimal point; fewer than none for a fraction
    /// that starts with zeros.
    pub point: i32,
}

/// A small text of ASCII.
struct Ascii([u8; 64], usize);

impl Write for Ascii {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.0.get_mut(self.1..self.1 + s.len()).ok_or(core::fmt::Error)?.copy_from_slice(s.as_bytes());
        self.1 += s.len();
        Ok(())
    }
}

impl Digits {
    pub const ZERO: Digits = Digits { negative: false, d: [0; MOST], len: 0, point: 0 };

    /// `mant / 10^scale`.
    pub fn of(negative: bool, mant: u128, scale: i32) -> Digits {
        let mut all = [0u8; MOST];
        let (mut n, mut m) = (0, mant);
        while m > 0 {
            all[n] = (m % 10) as u8;
            m /= 10;
            n += 1;
        }
        let mut x = Digits { negative, len: n, point: n as i32 - scale, ..Digits::ZERO };
        for (i, slot) in x.d[..n].iter_mut().enumerate() {
            *slot = all[n - 1 - i];
        }
        x.trimmed()
    }

    /// The digits of a number: 15 of a double and 7 of a float, as a text of
    /// one has. `None` for what is no finite number.
    pub fn of_value(v: Val) -> Option<Digits> {
        Some(match v {
            Val::Empty => Digits::ZERO,
            Val::Int(x, _) => Digits::of(x < 0, x.unsigned_abs(), 0),
            Val::Bool(b) => Digits::of(b < 0, b.unsigned_abs().into(), 0),
            Val::Cy(c) => Digits::of(c < 0, c.unsigned_abs().into(), 4),
            Val::Dec(d) => Digits::of(d.neg, d.mant, d.scale.into()),
            Val::R8(x) | Val::Date(x) => Digits::real(x, 14)?,
            Val::R4(x) => Digits::real(x.into(), 6)?,
            _ => return None,
        })
    }

    fn real(x: f64, decimals: usize) -> Option<Digits> {
        if !x.is_finite() {
            return None;
        }
        let mut t = Ascii([0; 64], 0);
        write!(t, "{:.decimals$e}", x.abs()).ok()?;
        let (mantissa, exponent) = core::str::from_utf8(&t.0[..t.1]).ok()?.split_once('e')?;
        let mant = mantissa.bytes().filter(u8::is_ascii_digit).fold(0u128, |m, b| m * 10 + u128::from(b - b'0'));
        Some(Digits::of(x < 0.0, mant, decimals as i32 - exponent.parse::<i32>().ok()?))
    }

    fn trimmed(mut self) -> Digits {
        while self.len > 0 && self.d[self.len - 1] == 0 {
            self.len -= 1;
        }
        if self.len == 0 { Digits::ZERO } else { self }
    }

    pub fn is_zero(&self) -> bool {
        self.len == 0
    }

    /// The digit worth `10^place`.
    pub fn at(&self, place: i32) -> u8 {
        usize::try_from(self.point - 1 - place).ok().filter(|&i| i < self.len).map_or(0, |i| self.d[i])
    }

    /// The digits after the decimal point.
    pub fn decimals(&self) -> i32 {
        (self.len as i32 - self.point).max(0)
    }

    /// Times `10^n`.
    pub fn shifted(mut self, n: i32) -> Digits {
        if self.len > 0 {
            self.point = self.point.saturating_add(n);
        }
        self
    }

    /// To `places` digits after the point, a half away from zero.
    pub fn rounded(mut self, places: i32) -> Digits {
        let keep = self.point.saturating_add(places);
        if keep >= self.len as i32 {
            return self;
        }
        let negative = self.negative;
        let Ok(keep) = usize::try_from(keep) else { return Digits { negative, ..Digits::ZERO } };
        let up = self.d[keep] >= 5;
        self.len = keep;
        if up {
            // Nines carry; past the first digit they become a new one.
            while self.len > 0 && self.d[self.len - 1] == 9 {
                self.len -= 1;
            }
            match self.len.checked_sub(1) {
                Some(last) => self.d[last] += 1,
                None => (self.d[0], self.len, self.point) = (1, 1, self.point + 1),
            }
        }
        Digits { negative, ..self.trimmed() }
    }

    /// Write the number plainly, with `places` digits after a `.`.
    pub fn write(&self, places: i32, out: &mut dyn FnMut(u16)) {
        if self.negative {
            out(b'-'.into());
        }
        let mut digit = |p| out(u16::from(b'0' + self.at(p)));
        (0..self.point.max(1)).rev().for_each(&mut digit);
        if places > 0 {
            out(b'.'.into());
            (1..=places).for_each(|p| out(u16::from(b'0' + self.at(-p))));
        }
    }
}
