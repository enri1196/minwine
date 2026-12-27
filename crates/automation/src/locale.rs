//! The texts of a locale, asked for one at a time: a string of digits needs
//! none, and each costs oleaut32 a call of `GetLocaleInfoW` (D1280 measured
//! 2 µs for one the user may have changed).

/// `LCTYPE` constants (`winnls.h`).
pub mod lctype {
    /// None: its text is empty.
    pub const NONE: u32 = 0;
    pub const SGROUPING: u32 = 0x10;
    pub const IDIGITS: u32 = 0x11;
    pub const ILZERO: u32 = 0x12;
    pub const SMONGROUPING: u32 = 0x18;
    pub const ICURRDIGITS: u32 = 0x19;
    pub const ICURRENCY: u32 = 0x1B;
    pub const INEGCURR: u32 = 0x1C;
    pub const INEGNUMBER: u32 = 0x1010;
    pub const IFIRSTDAYOFWEEK: u32 = 0x100C;
    pub const IFIRSTWEEKOFYEAR: u32 = 0x100D;
    pub const SDATE: u32 = 0x1D;
    pub const STIME: u32 = 0x1E;
    pub const STHOUSAND: u32 = 0x0F;
    pub const SDECIMAL: u32 = 0x0E;
    pub const SCURRENCY: u32 = 0x14;
    pub const SMONDECIMALSEP: u32 = 0x16;
    pub const SMONTHOUSANDSEP: u32 = 0x17;
    pub const IDATE: u32 = 0x21;
    pub const SSHORTDATE: u32 = 0x1F;
    pub const SLONGDATE: u32 = 0x20;
    pub const STIMEFORMAT: u32 = 0x1003;
    pub const SSHORTTIME: u32 = 0x79;
    pub const S1159: u32 = 0x28;
    pub const S2359: u32 = 0x29;
    pub const SDAYNAME1: u32 = 0x2A;
    pub const SABBREVDAYNAME1: u32 = 0x31;
    pub const SMONTHNAME1: u32 = 0x38;
    pub const SABBREVMONTHNAME1: u32 = 0x44;
}

/// The longest text of a locale read here, in units: `LOCALE_S1159` has 15
/// characters at most, `LOCALE_SMONTHNAME1` and its kin 80 (Learn).
pub const LONGEST: usize = 80;

/// A short text of a locale.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub units: [u16; LONGEST],
    pub len: usize,
}

impl Item {
    pub const EMPTY: Item = Item { units: [0; LONGEST], len: 0 };

    pub fn of(s: &str) -> Item {
        let mut item = Item::EMPTY;
        for (slot, unit) in item.units.iter_mut().zip(s.encode_utf16()) {
            *slot = unit;
            item.len += 1;
        }
        item
    }

    pub fn as_slice(&self) -> &[u16] {
        self.units.get(..self.len).unwrap_or(&self.units)
    }
}

/// Where the texts come from.
pub trait Locale {
    /// The text for `lctype`, empty when there is none.
    fn text(&self, lctype: u32) -> Item;
}
