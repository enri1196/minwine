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
use guest_common::ptr::GuestPtr;
use nt_types::Ptr;

use crate::base::{TRUE, close, err, fail};
use crate::nls::{self, Which};
use crate::registry;

const LOCALE_NOUSEROVERRIDE: u32 = 0x8000_0000;
const LOCALE_USE_CP_ACP: u32 = 0x4000_0000;
/// LOCALE_IREADINGLAYOUT: settable, its value name documented nowhere.
const LOCALE_IREADINGLAYOUT: u32 = 0x70;

/// What minwine cannot do and a caller may not check, once per process.
static SAID: Once = Once::new();
const SAID_READING: u64 = 1;
const SAID_GEO: u64 = 2;

const INTERNATIONAL: &str = r"Control Panel\International";
const TWO_DIGIT_YEARS: &str = r"Control Panel\International\Calendars\TwoDigitYearMax";
const GEO: &str = r"Control Panel\International\Geo";

/// A string of the program or the registry, without its terminator.
pub(crate) type Text = [u16; MAX];

/// The user's changes, or none.
pub(crate) struct User(Option<u64>);

impl User {
    /// Those that hold for a locale: none with `LOCALE_NOUSEROVERRIDE`.
    pub(crate) fn of(which: Which, flags: u32) -> User {
        let mine = which == Which::EnUs && flags & LOCALE_NOUSEROVERRIDE == 0;
        User(if mine { registry::open_user_key(INTERNATIONAL) } else { None })
    }

    /// Those that can alter `lctype`: nothing is read for one that nobody
    /// can change (D1280).
    pub(crate) fn for_item(which: Which, flags: u32, lctype: u32) -> User {
        if nls_user::changeable(lctype) { User::of(which, flags) } else { User(None) }
    }

    /// The changed value of `lctype`, or its part of a changed one.
    pub(crate) fn text(&self, lctype: u32, out: &mut Text) -> Option<usize> {
        let key = self.0?;
        let whole = nls_user::part_of(lctype).unwrap_or(lctype);
        let mut value = [0; MAX];
        let n = registry::user_text(key, nls_user::value_name(whole)?, &mut value)?;
        let value = value.get(..n).filter(|v| nls_user::valid(whole, v))?;
        if whole != lctype {
            return Some(nls_user::part(lctype, value, out));
        }
        out[..n].copy_from_slice(value);
        Some(n)
    }

    /// The changed number of `lctype`, or `default`.
    pub(crate) fn number(&self, lctype: u32, default: u32) -> u32 {
        let mut value = [0; MAX];
        self.text(lctype, &mut value).and_then(|n| nls_user::number(&value[..n])).unwrap_or(default)
    }

    /// The changed grouping of `lctype` as NUMBERFMT has it, or `default`.
    pub(crate) fn grouping(&self, lctype: u32, default: u32) -> u32 {
        let mut value = [0; MAX];
        self.text(lctype, &mut value).map_or(default, |n| nls_user::grouping(&value[..n]))
    }

    /// The changed text of `lctype`, which has at most `N` units, or
    /// `default`.
    pub(crate) fn short<const N: usize>(&self, lctype: u32, default: &[u16]) -> ([u16; N], usize) {
        let mut value = [0; MAX];
        let changed = self.text(lctype, &mut value).map(|n| &value[..n]).filter(|v| v.len() <= N);
        let mut out = [0; N];
        let text = changed.unwrap_or(default);
        out[..text.len()].copy_from_slice(text);
        (out, text.len())
    }
}

impl Drop for User {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            close(h);
        }
    }
}

/// The program's string at `at` without its terminator; `None` for one
/// longer than any value.
pub(crate) fn string(at: u64) -> Option<(Text, usize)> {
    let mut out = [0; MAX];
    for i in 0..MAX {
        let c = GuestPtr::<u16>::new(at).add(i).read();
        if c == 0 {
            return Some((out, i));
        }
        out[i] = c;
    }
    None
}

/// TRUE, or FALSE with a registry function's error.
fn stored(e: u32) -> u32 {
    if e == 0 { TRUE } else { fail(e) }
}

/// `BOOL SetLocaleInfoW(LCID Locale, LCTYPE LCType, LPCWSTR lpLCData)`
/// (Learn): the locale is ignored. LOCALE_SDATE, LOCALE_STIME and
/// LOCALE_ITIME change the short date and the time format they are parts of
/// (Learn's table of related constants; inferred for this direction). A
/// constant that cannot be set is `ERROR_INVALID_FLAGS`, a value it does not
/// allow `ERROR_INVALID_PARAMETER`.
#[unsafe(no_mangle)]
pub extern "system" fn SetLocaleInfoW(_lcid: u32, lctype: u32, data: Ptr) -> u32 {
    let data = nt_types::wide(data);
    if data == 0 {
        return fail(err::INVALID_PARAMETER);
    }
    let lctype = lctype & !LOCALE_USE_CP_ACP;
    if lctype == LOCALE_IREADINGLAYOUT {
        SAID.log(SAID_READING, &[b"SetLocaleInfo: LOCALE_IREADINGLAYOUT cannot be set"]);
        return fail(err::CALL_NOT_IMPLEMENTED);
    }
    if let Some(name) = nls_user::value_name(lctype) {
        return match string(data).filter(|(v, n)| nls_user::valid(lctype, &v[..*n])) {
            Some((v, n)) => stored(registry::set_user_text(INTERNATIONAL, name, &v[..n])),
            None => fail(err::INVALID_PARAMETER),
        };
    }
    let whole = nls_user::part_of(lctype).filter(|_| matches!(lctype, 0x1d | 0x1e | 0x23));
    let Some((whole, name)) = whole.and_then(|w| Some((w, nls_user::value_name(w)?))) else {
        return fail(err::INVALID_FLAGS);
    };
    let (mut old, mut new) = ([0; MAX], [0; MAX]);
    let Some(n) = nls::locale_text(Which::EnUs, &User::of(Which::EnUs, 0), whole, &mut old) else {
        return fail(err::INVALID_FLAGS);
    };
    let changed = string(data).and_then(|(v, k)| nls_user::with_part(lctype, &old[..n], &v[..k], &mut new));
    match changed {
        Some(n) => stored(registry::set_user_text(INTERNATIONAL, name, &new[..n])),
        None => fail(err::INVALID_PARAMETER),
    }
}

/// `v` in decimal.
fn decimal(v: u32) -> ([u16; 10], usize) {
    let (mut out, mut at, mut v) = ([0; 10], 10, v);
    loop {
        at -= 1;
        out[at] = u16::from(b'0') + (v % 10) as u16;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.rotate_left(at);
    (out, 10 - at)
}

/// The value of a calendar in `TWO_DIGIT_YEARS`: its identifier.
fn calendar_name(id: u32) -> Option<&'static str> {
    const NAMES: [&str; 24] = [
        "", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "", "", "", "", "", "", "", "", "", "", "23",
    ];
    NAMES.get(id as usize).copied().filter(|n| !n.is_empty())
}

/// The user's last year of a calendar's two-digit years, if changed.
pub(crate) fn two_digit_year_max(id: u32) -> Option<u32> {
    let key = registry::open_user_key(TWO_DIGIT_YEARS)?;
    let mut value = [0; MAX];
    let n = calendar_name(id).and_then(|name| registry::user_text(key, name, &mut value));
    close(key);
    nls_user::number(value.get(..n?)?).filter(|y| YEARS.contains(y))
}

/// The years `CAL_ITWODIGITYEARMAX` takes (inferred: a century must fit).
pub(crate) const YEARS: core::ops::RangeInclusive<u32> = 99..=9999;

/// Store it; the error.
pub(crate) fn set_two_digit_year_max(id: u32, year: u32) -> u32 {
    let Some(name) = calendar_name(id) else { return err::INVALID_PARAMETER };
    let (text, n) = decimal(year);
    registry::set_user_text(TWO_DIGIT_YEARS, name, &text[..n])
}

/// The user's location, if changed: the text of `Nation`, a GeoID, or of
/// `Name`.
pub(crate) fn geo(name: &str) -> Option<(Text, usize)> {
    let key = registry::open_user_key(GEO)?;
    let mut value = [0; MAX];
    let n = registry::user_text(key, name, &mut value);
    close(key);
    Some((value, n?))
}

/// `ERROR_INVALID_PARAMETER` for a location minwine has no data for, which
/// Windows may know.
pub(crate) fn no_geo() -> u32 {
    SAID.log(SAID_GEO, &[b"SetUserGeoID, SetUserGeoName: only the United States, Germany and Japan are known"]);
    fail(err::INVALID_PARAMETER)
}

/// Store a location by its GeoID and its name.
pub(crate) fn set_geo(id: u32, name: &str) -> u32 {
    let (nation, n) = decimal(id);
    let mut units = [0u16; 8];
    let mut len = 0;
    for (to, c) in units.iter_mut().zip(name.encode_utf16()) {
        *to = c;
        len += 1;
    }
    let e = registry::set_user_text(GEO, "Nation", &nation[..n]);
    stored(if e == 0 { registry::set_user_text(GEO, "Name", &units[..len]) } else { e })
}
