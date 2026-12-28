//! The user's changes of the locale (D1279): `SetLocaleInfoW` writes them to
//! the user's `Control Panel\International`, as Learn says, and the locale
//! and formatting functions read them there; `SetUserGeoID` and
//! `SetUserGeoName` do the same for the location. What may be changed, and
//! what follows from a change, is `crt::nls_user`.
//!
//! minwine has one user locale, English (United States) (D107), so a change
//! is that locale's. The invariant locale has none.

use crt::nls_user::{self, MAX};
use guest_common::log::Once;

use super::calendar::CalId;
use super::geo::GeoId;
use super::info::LcType;
use super::{Locale, NO_USER_OVERRIDE, Short};
use crate::answer::*;
use crate::registry::{self, key::OpenKey};

/// What minwine cannot do and a caller may not check, once per process.
static SAID: Once = Once::new();
const SAID_READING: u64 = 1;
const SAID_GEO: u64 = 2;

pub(crate) const INTERNATIONAL: &str = r"Control Panel\International";
const TWO_DIGIT_YEARS: &str = r"Control Panel\International\Calendars\TwoDigitYearMax";
const GEO: &str = r"Control Panel\International\Geo";

/// A value of the program's or the registry's.
pub(crate) type Value = Short<MAX>;

/// The user's changes, or none. Nothing of the program's is touched while one is owned: it
/// has a key open.
pub(crate) struct User(Option<OpenKey>);

impl User {
    /// Those that hold for a locale: none with `LOCALE_NOUSEROVERRIDE`.
    pub(crate) fn of(locale: Locale, flags: u32) -> User {
        let mine = locale == Locale::EnUs && flags & NO_USER_OVERRIDE == 0;
        User(if mine { registry::user_key(INTERNATIONAL) } else { None })
    }

    /// Those that can alter `item`: nothing is read for one that nobody
    /// can change (D1280).
    pub(crate) fn for_item(locale: Locale, flags: u32, item: LcType) -> User {
        if nls_user::changeable(item.0) { User::of(locale, flags) } else { User(None) }
    }

    /// The changed value of `item`, or its part of a changed one.
    pub(crate) fn text(&self, item: LcType) -> Option<Value> {
        let whole = nls_user::part_of(item.0).unwrap_or(item.0);
        let value = read(self.0.as_ref()?, nls_user::value_name(whole)?).filter(|v| nls_user::valid(whole, v))?;
        if whole == item.0 { Some(value) } else { Value::filled(|out| Some(nls_user::part(item.0, &value, out))) }
    }

    /// The changed number of `item`, or `default`.
    pub(crate) fn number(&self, item: LcType, default: u32) -> u32 {
        self.text(item).and_then(|v| nls_user::number(&v)).unwrap_or(default)
    }

    /// The changed grouping of `item` as NUMBERFMT has it, or `default`.
    pub(crate) fn grouping(&self, item: LcType, default: u32) -> u32 {
        self.text(item).map_or(default, |v| nls_user::grouping(&v))
    }

    /// The changed text of `item`, which has at most `LEN` units, or
    /// `default`.
    pub(crate) fn short<const LEN: usize>(&self, item: LcType, default: &[u16]) -> Short<LEN> {
        let changed = self.text(item).filter(|v| v.len() <= LEN);
        Short::of(changed.as_deref().unwrap_or(default).iter().copied())
    }
}

/// The text `name` of `key`.
fn read(key: &OpenKey, name: &str) -> Option<Value> {
    Value::filled(|out| key.text(name, out))
}

/// Say that `LOCALE_IREADINGLAYOUT` cannot be set.
pub(crate) fn say_no_reading() {
    SAID.log(SAID_READING, &[b"SetLocaleInfo: LOCALE_IREADINGLAYOUT cannot be set"]);
}

/// `v` in decimal.
pub(crate) fn decimal(v: u32) -> Short<10> {
    let mut text = Short::EMPTY;
    crt::duration::number(&mut |u| text.push(u), u64::from(v), 1);
    text
}

/// The value of a calendar in `TWO_DIGIT_YEARS`: its number.
fn calendar_name(calendar: CalId) -> Option<&'static str> {
    const NAMES: [&str; 24] = [
        "", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "", "", "", "", "", "", "", "", "", "", "23",
    ];
    NAMES.get(calendar.0 as usize).copied().filter(|n| !n.is_empty())
}

/// The user's last year of a calendar's two-digit years, if changed.
pub(crate) fn two_digit_year_max(calendar: CalId) -> Option<u32> {
    let year = read(&registry::user_key(TWO_DIGIT_YEARS)?, calendar_name(calendar)?)?;
    nls_user::number(&year).filter(|y| YEARS.contains(y))
}

/// The years `CAL_ITWODIGITYEARMAX` takes (inferred: a century must fit).
pub(crate) const YEARS: core::ops::RangeInclusive<u32> = 99..=9999;

/// Store it.
pub(crate) fn set_two_digit_year_max(calendar: CalId, year: u32) -> R<()> {
    let name = calendar_name(calendar).ok_or(Win32::INVALID_PARAMETER)?;
    registry::set_user_text(TWO_DIGIT_YEARS, name, &decimal(year))
}

/// The user's nation, if changed.
pub(crate) fn nation() -> Option<GeoId> {
    let nation = read(&registry::user_key(GEO)?, "Nation")?;
    nls_user::number(&nation).map(|id| GeoId(id as i32))
}

/// `ERROR_INVALID_PARAMETER` for a location minwine has no data for, which
/// Windows may know.
pub(crate) fn no_geo() -> Win32 {
    SAID.log(SAID_GEO, &[b"SetUserGeoID, SetUserGeoName: only the United States, Germany and Japan are known"]);
    Win32::INVALID_PARAMETER
}

/// Store a location by its number and its name.
pub(crate) fn set_geo(id: GeoId, name: &str) -> R<()> {
    registry::set_user_text(GEO, "Nation", &decimal(id.0 as u32))?;
    registry::set_user_text(GEO, "Name", &Short::<8>::of(name.encode_utf16()))
}
