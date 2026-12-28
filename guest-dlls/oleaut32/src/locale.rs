//! The texts of a locale from kernelbase, for the `automation` crate.

use automation::locale::{Item, LONGEST, Locale};
use com::hr;
use guest_common::ptr::{GuestPtr, start_of_mut};
use nt_types::abi::SystemTime;

use crate::imports as k;

pub const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
pub const LOCALE_USER_DEFAULT: u32 = 0x400;
const LOCALE_SYSTEM_DEFAULT: u32 = 0x800;
const LCID_INSTALLED: u32 = 1;

/// A locale and whose settings of it count: the user's, or, with
/// `LOCALE_NOUSEROVERRIDE`, the system's (D1320).
#[derive(Clone, Copy, Debug)]
pub struct Texts {
    pub lcid: u32,
    /// `LOCALE_NOUSEROVERRIDE` or 0.
    pub flags: u32,
}

impl Texts {
    /// `E_INVALIDARG` for a locale kernelbase does not have. The neutral
    /// locale, 0, is the user's.
    pub fn new(lcid: u32, flags: u32) -> Result<Texts, u32> {
        let lcid = if lcid == 0 { LOCALE_USER_DEFAULT } else { lcid };
        if !matches!(lcid, LOCALE_USER_DEFAULT | LOCALE_SYSTEM_DEFAULT) && k::IsValidLocale(lcid, LCID_INSTALLED) == 0 {
            return Err(hr::E_INVALIDARG);
        }
        Ok(Texts { lcid, flags: flags & LOCALE_NOUSEROVERRIDE })
    }

    /// The year of four digits for one of two, by the calendar's setting
    /// (`CAL_ITWODIGITYEARMAX`).
    pub fn century(&self, year: u16) -> u16 {
        const CAL_GREGORIAN: u32 = 1;
        const TWO_DIGIT_YEAR_MAX_NUMBER: u32 = 0x2000_0030;
        let mut max = 0u32;
        let r = k::GetCalendarInfoW(
            self.lcid,
            CAL_GREGORIAN,
            TWO_DIGIT_YEAR_MAX_NUMBER | self.flags,
            GuestPtr::null(),
            0,
            GuestPtr::of(&mut max),
        );
        let max = if r == 0 || max < 99 { 2049 } else { max as u16 };
        let y = max - max % 100 + year;
        if y > max { y - 100 } else { y }
    }
}

impl Locale for Texts {
    fn text(&self, lctype: u32) -> Item {
        let mut item = Item::EMPTY;
        let n = k::GetLocaleInfoW(self.lcid, lctype | self.flags, start_of_mut(&mut item.units), LONGEST as i32);
        item.len = (n.max(1) - 1) as usize;
        item
    }
}

/// The year it is.
pub fn this_year() -> u16 {
    let mut now = SystemTime::default();
    k::GetLocalTime(GuestPtr::of(&mut now));
    now.year
}
