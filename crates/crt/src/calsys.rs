//! The calendars of kernel32's CALDATETIME functions (D1171): days, months,
//! eras and leap years of each calendar identifier, without guest memory.
//!
//! The rules are those Microsoft Learn publishes on the .NET class of each
//! calendar (`HijriCalendar`, `HebrewCalendar`, `JapaneseCalendar`, ...) and,
//! for the Hebrew new year, the published arithmetic of the mean conjunction
//! (molad) and its four postponements. A day is a number: days since
//! 1970-01-01, as [`crate::calendar::days_from_civil`] counts them.
//!
//! Um Al Qura (23) is not here: its months follow a table of observations,
//! not a rule.

use crate::calendar::{civil_from_days, days_from_civil, is_leap};
use crate::nls;

/// Ticks (100 ns) in a second and in a day.
pub const TICKS_PER_SECOND: u32 = 10_000_000;
const TICKS_PER_DAY: i64 = 864_000_000_000;

/// Why a date is refused. Learn gives the CALDATETIME functions one error for
/// each: `ERROR_INVALID_PARAMETER` and `ERROR_DATE_OUT_OF_RANGE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not a date of the calendar: no such calendar, era, month or day.
    Invalid,
    /// A date outside what the calendar supports.
    Range,
}

/// How a calendar divides the days, whatever it calls the years.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Civil,
    Hijri,
    Hebrew,
}

/// A calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calendar {
    base: Base,
    /// What the base's year is more than era 1's; 0 for Japan, which has
    /// [`JAPAN`].
    offset: i64,
    japan: bool,
    /// The first and the last day supported.
    first: i64,
    last: i64,
}

/// An era of the Japanese calendar: the base year before its first year, its
/// first day, its name.
struct Era {
    before: i64,
    first: (i64, i64, i64),
    name: &'static str,
}

/// Learn, "Era Handling for the Japanese Calendar" (the first days and the
/// English names) and .NET's `JapaneseCalendar.Eras` (their numbers, 1 to 5,
/// and Reiwa).
const JAPAN: [Era; 5] = [
    Era { before: 1867, first: (1868, 1, 1), name: "Meiji" },
    Era { before: 1911, first: (1912, 7, 30), name: "Taisho" },
    Era { before: 1925, first: (1926, 12, 25), name: "Showa" },
    Era { before: 1988, first: (1989, 1, 8), name: "Heisei" },
    Era { before: 2018, first: (2019, 5, 1), name: "Reiwa" },
];

/// A date in a calendar. An `era` of 0 is the calendar's current one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalDate {
    pub era: u32,
    pub year: u32,
    pub month: u32,
    pub day: u32,
}

/// What `AdjustCalendarDate` counts in (CALDATETIME_DATEUNIT, from 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Year,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Tick,
}

impl Unit {
    /// The unit of a CALDATETIME_DATEUNIT. `EraUnit` (0) is none: no calendar
    /// has a rule for the date some eras later.
    pub fn new(unit: u32) -> Option<Unit> {
        use Unit::*;
        [Year, Month, Week, Day, Hour, Minute, Second, Tick].get(unit.checked_sub(1)? as usize).copied()
    }

    /// For a unit within a day, its ticks.
    fn ticks(self) -> Option<i64> {
        Some(match self {
            Unit::Hour => 3600 * i64::from(TICKS_PER_SECOND),
            Unit::Minute => 60 * i64::from(TICKS_PER_SECOND),
            Unit::Second => i64::from(TICKS_PER_SECOND),
            Unit::Tick => 1,
            _ => return None,
        })
    }
}

/// The names of the Hijri months, transliterated (Learn, `HijriCalendar`).
const HIJRI_MONTHS: [&str; 12] = [
    "Muharram",
    "Safar",
    "Rabi I",
    "Rabi II",
    "Jumada I",
    "Jumada II",
    "Rajab",
    "Shaban",
    "Ramadan",
    "Shawwal",
    "Zulkadah",
    "Zulhijjah",
];

/// The names of the Hebrew months in a leap year, transliterated (Learn,
/// `HebrewCalendar`); a common year has Adar for the two Adars.
const HEBREW_MONTHS: [&str; 13] = [
    "Tishrei",
    "Cheshvan",
    "Kislev",
    "Tevet",
    "Shevat",
    "Adar Alef",
    "Adar Beit",
    "Nissan",
    "Iyar",
    "Sivan",
    "Tamuz",
    "Av",
    "Elul",
];

/// 0001-01-01 of the Hijri calendar: July 18, 622, the date Learn gives for
/// `HijriCalendar.MinSupportedDateTime`.
const HIJRI_EPOCH: (i64, i64, i64) = (622, 7, 18);

fn hijri_leap(y: i64) -> bool {
    // The 2nd, 5th, 7th, 10th, 13th, 16th, 18th, 21st, 24th, 26th and 29th
    // year of each 30.
    (11 * y + 14).rem_euclid(30) < 11
}

/// The days before the first day of Hijri year `y`, from the epoch.
fn hijri_year_start(y: i64) -> i64 {
    354 * (y - 1) + (11 * y + 3).div_euclid(30)
}

fn hebrew_leap(y: i64) -> bool {
    // The 3rd, 6th, 8th, 11th, 14th, 17th and 19th year of each 19.
    (7 * y + 1).rem_euclid(19) < 7
}

/// The day of 1 Tishrei of Hebrew year `y`.
fn hebrew_new_year(y: i64) -> i64 {
    // The months before the year, and its mean conjunction: 29 days, 12 hours
    // and 793 parts (of 1080 to the hour) a month, the first at 5 hours and
    // 204 parts of a Monday.
    let cycle = (y - 1).div_euclid(19);
    let in_cycle = (y - 1).rem_euclid(19);
    let months = 235 * cycle + 12 * in_cycle + (7 * in_cycle + 1) / 19;
    let parts = 204 + 793 * months.rem_euclid(1080);
    let hours = 5 + 12 * months + 793 * months.div_euclid(1080) + parts.div_euclid(1080);
    let mut day = 1 + 29 * months + hours.div_euclid(24);
    // Parts since the evening before, 6 pm.
    let time = 1080 * hours.rem_euclid(24) + parts.rem_euclid(1080);
    // Postponed when the conjunction is at noon or later, on a Tuesday after
    // 3:11:20 am of a common year, or on a Monday after 9:32:43 am after a
    // leap year; then when the day is a Sunday, Wednesday or Friday.
    if time >= 18 * 1080
        || (day.rem_euclid(7) == 2 && time >= 9 * 1080 + 204 && !hebrew_leap(y))
        || (day.rem_euclid(7) == 1 && time >= 15 * 1080 + 589 && hebrew_leap(y - 1))
    {
        day += 1;
    }
    if matches!(day.rem_euclid(7), 0 | 3 | 5) {
        day += 1;
    }
    // Day 1 of this count is Monday, October 7, 3761 BC (Julian): September
    // 7, -3760 of the Gregorian calendar carried back.
    day - 1 + days_from_civil(-3760, 9, 7)
}

impl Base {
    fn months(self, y: i64) -> i64 {
        if self == Base::Hebrew && hebrew_leap(y) { 13 } else { 12 }
    }

    fn leap(self, y: i64) -> bool {
        match self {
            Base::Civil => is_leap(y),
            Base::Hijri => hijri_leap(y),
            Base::Hebrew => hebrew_leap(y),
        }
    }

    /// The days of month `m`, 1 to [`Base::months`].
    fn days(self, y: i64, m: i64) -> i64 {
        match self {
            Base::Civil if m == 2 => 28 + i64::from(is_leap(y)),
            Base::Civil => 30 + i64::from(matches!(m, 1 | 3 | 5 | 7 | 8 | 10 | 12)),
            Base::Hijri if m == 12 => 29 + i64::from(hijri_leap(y)),
            Base::Hijri => 29 + m % 2,
            Base::Hebrew => {
                let length = hebrew_new_year(y + 1) - hebrew_new_year(y);
                match (m, hebrew_leap(y)) {
                    // Cheshvan has 30 days in a year of 355 or 385 days,
                    // Kislev 29 in one of 353 or 383.
                    (2, _) => 29 + i64::from(length % 10 == 5),
                    (3, _) => 30 - i64::from(length % 10 == 3),
                    (..=5, _) => 29 + m % 2,
                    (6, true) => 30,
                    (_, true) => 29 + (m + 1) % 2 * i64::from(m != 7),
                    (_, false) => 29 + m % 2,
                }
            }
        }
    }

    fn day(self, y: i64, m: i64, d: i64) -> i64 {
        let before = |start: i64| start + (1..m).map(|k| self.days(y, k)).sum::<i64>() + d - 1;
        match self {
            Base::Civil => days_from_civil(y, m, d),
            Base::Hijri => {
                let (ey, em, ed) = HIJRI_EPOCH;
                before(days_from_civil(ey, em, ed) + hijri_year_start(y))
            }
            Base::Hebrew => before(hebrew_new_year(y)),
        }
    }

    fn date(self, day: i64) -> (i64, i64, i64) {
        let (mut y, step) = match self {
            Base::Civil => return civil_from_days(day),
            // A year too many at most; the loop takes it back.
            Base::Hijri => ((day - self.day(1, 1, 1)) * 30 / 10_631 + 2, 1),
            Base::Hebrew => ((day - self.day(1, 1, 1)) * 100 / 36_524 + 3, 1),
        };
        while self.day(y, 1, 1) > day {
            y -= step;
        }
        let mut rest = day - self.day(y, 1, 1);
        let mut m = 1;
        while rest >= self.days(y, m) {
            rest -= self.days(y, m);
            m += 1;
        }
        (y, m, rest + 1)
    }
}

impl Calendar {
    /// The calendar with identifier `id` (Learn, "Calendar Identifiers").
    /// `None` for one that is not defined and for `CAL_UMALQURA`.
    ///
    /// The days supported are those of the .NET class, from January 1, 1601
    /// (Learn, `GetCalendarSupportedDateRange`).
    pub fn new(id: u32) -> Option<Calendar> {
        let earliest = days_from_civil(1601, 1, 1);
        let mut c = Calendar {
            base: Base::Civil,
            offset: 0,
            japan: false,
            first: earliest,
            last: days_from_civil(9999, 12, 31),
        };
        match id {
            // CAL_GREGORIAN, CAL_GREGORIAN_US, and the Middle East French,
            // Arabic and transliterated ones: the names differ alone.
            1 | 2 | 9..=12 => {}
            // CAL_JAPAN: Meiji is the first era.
            3 => {
                c.japan = true;
                c.first = days_from_civil(1868, 1, 1);
            }
            // CAL_TAIWAN: year 1 is 1912.
            4 => {
                c.offset = 1911;
                c.first = days_from_civil(1912, 1, 1);
            }
            // CAL_KOREA and CAL_THAI.
            5 => c.offset = -2333,
            7 => c.offset = -543,
            6 => c.base = Base::Hijri,
            8 => {
                c.base = Base::Hebrew;
                c.last = days_from_civil(2239, 9, 29);
            }
            _ => return None,
        }
        Some(c)
    }

    /// The first and the last day supported.
    pub fn range(&self) -> (i64, i64) {
        (self.first, self.last)
    }

    fn era_index(&self, era: u32) -> Result<usize, Error> {
        let count = if self.japan { JAPAN.len() } else { 1 };
        match era as usize {
            0 => Ok(count - 1),
            e if e <= count => Ok(e - 1),
            _ => Err(Error::Invalid),
        }
    }

    /// The first and the last day of an era.
    fn era_days(&self, index: usize) -> (i64, i64) {
        if !self.japan {
            return self.range();
        }
        let start = |e: &Era| days_from_civil(e.first.0, e.first.1, e.first.2);
        (start(&JAPAN[index]), JAPAN.get(index + 1).map_or(self.last, |e| start(e) - 1))
    }

    /// The base's year for `year` of `era`, which must hold a day of it.
    fn base_year(&self, year: u32, era: u32) -> Result<i64, Error> {
        let index = self.era_index(era)?;
        if year == 0 {
            return Err(Error::Invalid);
        }
        let y = i64::from(year) + if self.japan { JAPAN[index].before } else { self.offset };
        let (first, last) = self.era_days(index);
        if y < self.base.date(first).0 || y > self.base.date(last).0 {
            return Err(Error::Range);
        }
        Ok(y)
    }

    /// The months of a year.
    pub fn months_in_year(&self, year: u32, era: u32) -> Result<u32, Error> {
        Ok(self.base.months(self.base_year(year, era)?) as u32)
    }

    fn base_month(&self, year: u32, month: u32, era: u32) -> Result<(i64, i64), Error> {
        let y = self.base_year(year, era)?;
        let m = i64::from(month);
        if !(1..=self.base.months(y)).contains(&m) { Err(Error::Invalid) } else { Ok((y, m)) }
    }

    /// The days of a month.
    pub fn days_in_month(&self, year: u32, month: u32, era: u32) -> Result<u32, Error> {
        let (y, m) = self.base_month(year, month, era)?;
        Ok(self.base.days(y, m) as u32)
    }

    pub fn is_leap_year(&self, year: u32, era: u32) -> Result<bool, Error> {
        Ok(self.base.leap(self.base_year(year, era)?))
    }

    /// Learn: "Adar Beit is the only leap month"; no other calendar has one.
    pub fn is_leap_month(&self, year: u32, month: u32, era: u32) -> Result<bool, Error> {
        let (y, m) = self.base_month(year, month, era)?;
        Ok(self.base == Base::Hebrew && m == 7 && self.base.leap(y))
    }

    /// Learn: February 29, the 30th of Zulhijjah, and the last day of Adar
    /// Alef with all of Adar Beit.
    pub fn is_leap_day(&self, year: u32, month: u32, day: u32, era: u32) -> Result<bool, Error> {
        let (y, m) = self.base_month(year, month, era)?;
        let d = i64::from(day);
        if !(1..=self.base.days(y, m)).contains(&d) {
            return Err(Error::Invalid);
        }
        Ok(match self.base {
            Base::Civil => m == 2 && d == 29,
            Base::Hijri => m == 12 && d == 30,
            Base::Hebrew => self.base.leap(y) && (m == 7 || m == 6 && d == 30),
        })
    }

    /// The day of a date.
    pub fn day(&self, date: &CalDate) -> Result<i64, Error> {
        let (y, m) = self.base_month(date.year, date.month, date.era)?;
        let d = i64::from(date.day);
        if !(1..=self.base.days(y, m)).contains(&d) {
            return Err(Error::Invalid);
        }
        let day = self.base.day(y, m, d);
        let (first, last) = self.era_days(self.era_index(date.era)?);
        if (first..=last).contains(&day) { Ok(day) } else { Err(Error::Range) }
    }

    /// The date of a day, its era numbered.
    pub fn date(&self, day: i64) -> Result<CalDate, Error> {
        if !(self.first..=self.last).contains(&day) {
            return Err(Error::Range);
        }
        let (y, m, d) = self.base.date(day);
        let (era, before) = if self.japan {
            let index = (0..JAPAN.len()).rev().find(|&i| self.era_days(i).0 <= day).unwrap_or(0);
            (index as u32 + 1, JAPAN[index].before)
        } else {
            (1, self.offset)
        };
        Ok(CalDate { era, year: (y - before) as u32, month: m as u32, day: d as u32 })
    }

    /// `day` and `ticks` of that day moved by `amount` units. Years and months
    /// keep the day of the month, or take the last one of a shorter month
    /// (Learn, `AddMonths` and `AddYears` of the .NET classes).
    pub fn adjust(&self, day: i64, ticks: i64, unit: Unit, amount: i32) -> Result<(i64, i64), Error> {
        let amount = i64::from(amount);
        let (mut to, mut time) = (day, ticks);
        match unit {
            Unit::Week => to += 7 * amount,
            Unit::Day => to += amount,
            Unit::Year | Unit::Month => {
                let (mut y, mut m, d) = self.base.date(day);
                let years = (self.base.date(self.first).0, self.base.date(self.last).0);
                if unit == Unit::Year {
                    y += amount;
                } else {
                    m += amount;
                    // Whole cycles of years with the same months, then one by
                    // one: 19 Hebrew years have 235, others 12 each.
                    let (cycle, in_cycle) = if self.base == Base::Hebrew { (19, 235) } else { (1, 12) };
                    y += cycle * (m - 1).div_euclid(in_cycle);
                    m = (m - 1).rem_euclid(in_cycle) + 1;
                    while m > self.base.months(y) {
                        m -= self.base.months(y);
                        y += 1;
                    }
                }
                if y < years.0 || y > years.1 {
                    return Err(Error::Range);
                }
                m = m.min(self.base.months(y));
                to = self.base.day(y, m, d.min(self.base.days(y, m)));
            }
            _ => {
                let each = unit.ticks().unwrap_or(1);
                let per_day = TICKS_PER_DAY / each;
                time += amount.rem_euclid(per_day) * each;
                to += amount.div_euclid(per_day) + time.div_euclid(TICKS_PER_DAY);
                time = time.rem_euclid(TICKS_PER_DAY);
            }
        }
        if (self.first..=self.last).contains(&to) { Ok((to, time)) } else { Err(Error::Range) }
    }

    /// The parts of a date picture for `day` (`GetCalendarDateFormatEx`). The
    /// Gregorian months have their English names; the Hijri and Hebrew ones
    /// have no abbreviations. The era is what Learn calls it on the .NET
    /// classes, and nothing where it has no name there.
    pub fn parts(&self, day: i64) -> Result<nls::Parts<'static>, Error> {
        let date = self.date(day)?;
        let (y, m, _) = self.base.date(day);
        let index = date.month as usize - 1;
        let (month_name, month_abbrev) = match self.base {
            Base::Civil => (nls::MONTHS[index], nls::ABBREV_MONTHS[index]),
            Base::Hijri => (HIJRI_MONTHS[index], HIJRI_MONTHS[index]),
            Base::Hebrew => {
                let name = match (m, hebrew_leap(y)) {
                    (6, false) => "Adar",
                    (7.., false) => HEBREW_MONTHS[index + 1],
                    _ => HEBREW_MONTHS[index],
                };
                (name, name)
            }
        };
        let era = match self.base {
            Base::Civil if self.japan => JAPAN[date.era as usize - 1].name,
            Base::Civil if self.offset == 0 => nls::ERA,
            Base::Civil => "",
            Base::Hijri => "A.H.",
            Base::Hebrew => "A.M.",
        };
        Ok(nls::Parts {
            year: date.year,
            // Learn: a one-digit year is written with a zero.
            year_digits: 2,
            month: date.month,
            day: date.day,
            weekday: weekday(day) as u16,
            month_name,
            month_abbrev,
            era,
        })
    }
}

/// The day of the week, 0 for Sunday as in SYSTEMTIME.
pub fn weekday(day: i64) -> u32 {
    // 1970-01-01 was a Thursday.
    (day + 4).rem_euclid(7) as u32
}

/// LOCALE_IFIRSTDAYOFWEEK's day (0 Monday to 6 Sunday) as SYSTEMTIME's (0
/// Sunday to 6 Saturday).
pub fn win32_day_of_week(nls_day: u32) -> u32 {
    (nls_day % 7 + 1) % 7
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn cal(id: u32) -> Calendar {
        Calendar::new(id).unwrap()
    }

    fn date(era: u32, year: u32, month: u32, day: u32) -> CalDate {
        CalDate { era, year, month, day }
    }

    fn on(id: u32, y: i64, m: i64, d: i64) -> CalDate {
        cal(id).date(days_from_civil(y, m, d)).unwrap()
    }

    #[test]
    fn dates_learn_gives() {
        // The January 1, 2001 of each .NET class's remarks.
        assert_eq!(on(8, 2001, 1, 1), date(1, 5761, 4, 6));
        assert_eq!(on(6, 2001, 1, 1), date(1, 1421, 10, 6));
        assert_eq!(on(3, 2001, 1, 1), date(4, 13, 1, 1));
        assert_eq!(on(4, 2001, 1, 1), date(1, 90, 1, 1));
        assert_eq!(on(5, 2001, 1, 1), date(1, 4334, 1, 1));
        assert_eq!(on(7, 2001, 1, 1), date(1, 2544, 1, 1));
        assert_eq!(on(1, 2001, 1, 1), date(1, 2001, 1, 1));
        // HebrewCalendar's supported years end with 5999.
        assert_eq!(on(8, 2239, 9, 29), date(1, 5999, 13, 29));
    }

    #[test]
    fn hebrew_new_years() {
        // Rosh Hashanah of published almanacs.
        for (year, y, m, d) in [
            (5758, 1997, 10, 2),
            (5765, 2004, 9, 16),
            (5771, 2010, 9, 9),
            (5774, 2013, 9, 5),
            (5782, 2021, 9, 7),
            (5785, 2024, 10, 3),
            (5786, 2025, 9, 23),
        ] {
            assert_eq!(on(8, y, m, d), date(1, year, 1, 1), "{year}");
        }
        for y in 5343..=5999 {
            let days = hebrew_new_year(y + 1) - hebrew_new_year(y);
            let want: &[i64] = if hebrew_leap(y) { &[383, 384, 385] } else { &[353, 354, 355] };
            assert!(want.contains(&days), "{y} has {days}");
            let sum: i64 = (1..=Base::Hebrew.months(y)).map(|m| Base::Hebrew.days(y, m)).sum();
            assert_eq!(sum, days, "{y}");
        }
    }

    #[test]
    fn month_tables() {
        let days = |id, y, n| (1..=n).map(|m| cal(id).days_in_month(y, m, 0).unwrap()).collect::<Vec<_>>();
        // Learn's tables: Hebrew 5784 is a leap year, 5783 a common one, both
        // with a regular or a full pair of Cheshvan and Kislev.
        assert_eq!(days(8, 5784, 13)[3..], [29, 30, 30, 29, 30, 29, 30, 29, 30, 29]);
        assert_eq!(days(8, 5783, 12)[3..], [29, 30, 29, 30, 29, 30, 29, 30, 29]);
        assert_eq!(days(6, 1445, 12), [30, 29, 30, 29, 30, 29, 30, 29, 30, 29, 30, 30]);
        assert_eq!(days(6, 1446, 12)[11], 29);
        assert_eq!(days(1, 2100, 2), [31, 28]);
        assert_eq!(days(7, 2543, 2), [31, 29]);
    }

    #[test]
    fn leaps() {
        let leap: Vec<u32> = (1..=30).filter(|&y| hijri_leap(i64::from(y))).collect();
        assert_eq!(leap, [2, 5, 7, 10, 13, 16, 18, 21, 24, 26, 29]);
        let leap: Vec<u32> = (1..=19).filter(|&y| hebrew_leap(i64::from(y))).collect();
        assert_eq!(leap, [3, 6, 8, 11, 14, 17, 19]);
        let h = cal(8);
        assert_eq!(h.months_in_year(5784, 1), Ok(13));
        assert_eq!(h.is_leap_month(5784, 7, 1), Ok(true));
        assert_eq!(h.is_leap_month(5784, 6, 1), Ok(false));
        assert_eq!(h.is_leap_month(5783, 7, 1), Ok(false));
        assert_eq!(h.is_leap_day(5784, 6, 30, 1), Ok(true));
        assert_eq!(h.is_leap_day(5784, 6, 29, 1), Ok(false));
        assert_eq!(h.is_leap_day(5784, 7, 1, 1), Ok(true));
        assert_eq!(cal(6).is_leap_day(1445, 12, 30, 0), Ok(true));
        assert_eq!(cal(6).is_leap_day(1446, 12, 30, 0), Err(Error::Invalid));
        assert_eq!(cal(4).is_leap_year(113, 1), Ok(true));
        assert_eq!(cal(3).is_leap_year(6, 5), Ok(true));
        assert_eq!(cal(1).is_leap_day(2024, 2, 29, 1), Ok(true));
        assert_eq!(cal(1).is_leap_year(1900, 1), Ok(false));
    }

    #[test]
    fn eras() {
        assert_eq!(on(3, 2019, 4, 30), date(4, 31, 4, 30));
        assert_eq!(on(3, 2019, 5, 1), date(5, 1, 5, 1));
        assert_eq!(on(3, 1989, 1, 7), date(3, 64, 1, 7));
        assert_eq!(on(3, 1868, 1, 1), date(1, 1, 1, 1));
        let j = cal(3);
        // The current era by 0, a date before its first day, one after its
        // last, a year it does not have, an era there is not.
        assert_eq!(j.day(&date(0, 2, 1, 1)), Ok(days_from_civil(2020, 1, 1)));
        assert_eq!(j.day(&date(5, 1, 4, 30)), Err(Error::Range));
        assert_eq!(j.day(&date(4, 31, 5, 1)), Err(Error::Range));
        assert_eq!(j.day(&date(4, 32, 1, 1)), Err(Error::Range));
        assert_eq!(j.day(&date(6, 1, 1, 1)), Err(Error::Invalid));
        assert_eq!(cal(1).day(&date(2, 2000, 1, 1)), Err(Error::Invalid));
    }

    #[test]
    fn every_day_round_trips() {
        for id in (1..=12).filter_map(|i| Calendar::new(i).map(|c| (i, c))) {
            let (first, last) = id.1.range();
            let end = last.min(first + 250_000);
            for day in (first..=end).chain(last - 1000..=last) {
                let d = id.1.date(day).unwrap();
                assert_eq!(id.1.day(&d), Ok(day), "calendar {} {d:?}", id.0);
            }
            assert_eq!(id.1.date(first - 1), Err(Error::Range));
            assert_eq!(id.1.date(last + 1), Err(Error::Range));
        }
    }

    #[test]
    fn bad_dates() {
        assert!([0, 13, 22, 23, 24, u32::MAX].iter().all(|&i| Calendar::new(i).is_none()));
        let g = cal(1);
        for bad in
            [date(1, 0, 1, 1), date(1, 2023, 0, 1), date(1, 2023, 13, 1), date(1, 2023, 2, 29), date(1, 2023, 1, 0)]
        {
            assert_eq!(g.day(&bad), Err(Error::Invalid), "{bad:?}");
        }
        for far in [date(1, 1600, 12, 31), date(1, 10_000, 1, 1), date(1, u32::MAX, 1, 1)] {
            assert_eq!(g.day(&far), Err(Error::Range), "{far:?}");
        }
        assert_eq!(cal(8).day(&date(1, 5783, 13, 1)), Err(Error::Invalid));
        assert_eq!(cal(8).day(&date(1, 6000, 1, 1)), Err(Error::Range));
        assert_eq!(g.days_in_month(2023, 13, 1), Err(Error::Invalid));
        assert_eq!(g.months_in_year(1500, 1), Err(Error::Range));
    }

    #[test]
    fn adjustments() {
        let move_by = |id: u32, from: CalDate, unit, n| {
            let c = cal(id);
            c.adjust(c.day(&from).unwrap(), 0, unit, n).and_then(|(d, _)| c.date(d))
        };
        assert_eq!(move_by(1, date(1, 2024, 1, 31), Unit::Month, 1), Ok(date(1, 2024, 2, 29)));
        assert_eq!(move_by(1, date(1, 2024, 2, 29), Unit::Year, -1), Ok(date(1, 2023, 2, 28)));
        assert_eq!(move_by(1, date(1, 2024, 1, 15), Unit::Month, -13), Ok(date(1, 2022, 12, 15)));
        assert_eq!(move_by(1, date(1, 2024, 12, 30), Unit::Week, 1), Ok(date(1, 2025, 1, 6)));
        assert_eq!(move_by(1, date(1, 9999, 12, 31), Unit::Day, 1), Err(Error::Range));
        assert_eq!(move_by(1, date(1, 2000, 1, 1), Unit::Year, i32::MAX), Err(Error::Range));
        assert_eq!(move_by(8, date(1, 5784, 1, 1), Unit::Month, i32::MIN), Err(Error::Range));
        // The era changes with the date.
        assert_eq!(move_by(3, date(4, 31, 4, 30), Unit::Day, 1), Ok(date(5, 1, 5, 1)));
        // Learn's HijriCalendar.AddYears and AddMonths examples.
        assert_eq!(move_by(6, date(1, 1445, 12, 30), Unit::Year, 1), Ok(date(1, 1446, 12, 29)));
        assert_eq!(move_by(6, date(1, 1444, 11, 30), Unit::Month, 3), Ok(date(1, 1445, 2, 29)));
        // Over a leap month, and back; the 13th month of a common year.
        assert_eq!(move_by(8, date(1, 5784, 5, 30), Unit::Month, 9), Ok(date(1, 5785, 1, 30)));
        assert_eq!(move_by(8, date(1, 5785, 1, 1), Unit::Month, -13), Ok(date(1, 5784, 1, 1)));
        assert_eq!(move_by(8, date(1, 5784, 13, 1), Unit::Year, 1), Ok(date(1, 5785, 12, 1)));
        assert_eq!(move_by(8, date(1, 5784, 3, 1), Unit::Month, 235), Ok(date(1, 5803, 3, 1)));
        // Times carry into days.
        let c = cal(1);
        let hour = 3600 * i64::from(TICKS_PER_SECOND);
        assert_eq!(c.adjust(100, 23 * hour, Unit::Hour, 2), Ok((101, hour)));
        assert_eq!(c.adjust(100, 0, Unit::Tick, -1), Ok((99, TICKS_PER_DAY - 1)));
        assert_eq!(c.adjust(100, 0, Unit::Second, i32::MAX), Ok((100 + 24_855, 11_647 * i64::from(TICKS_PER_SECOND))));
        assert_eq!(c.adjust(100, 0, Unit::Minute, -1441), Ok((98, 1439 * 60 * i64::from(TICKS_PER_SECOND))));
        assert_eq!(
            (Unit::new(0), Unit::new(1), Unit::new(8), Unit::new(9)),
            (None, Some(Unit::Year), Some(Unit::Tick), None)
        );
    }

    #[test]
    fn week_days() {
        assert_eq!(weekday(days_from_civil(2024, 2, 29)), 4);
        assert_eq!(weekday(-4), 0);
        assert_eq!([0, 1, 5, 6].map(win32_day_of_week), [1, 2, 6, 0]);
    }

    #[test]
    fn picture_parts() {
        let p = |id: u32, y, m, d| cal(id).parts(days_from_civil(y, m, d)).unwrap();
        assert_eq!((p(3, 2024, 2, 29).era, p(3, 2024, 2, 29).month_name), ("Reiwa", "February"));
        assert_eq!(p(6, 2001, 1, 1).month_name, "Shawwal");
        assert_eq!(p(8, 2024, 2, 29).month_name, "Adar Alef");
        assert_eq!(p(8, 2024, 3, 29).month_name, "Adar Beit");
        assert_eq!(p(8, 2025, 3, 10).month_name, "Adar");
        assert_eq!(p(8, 2025, 4, 10).month_name, "Nissan");
        assert_eq!((p(4, 2024, 1, 1).era, p(8, 2024, 1, 1).era, p(1, 2024, 1, 1).era), ("", "A.M.", nls::ERA));
    }
}
