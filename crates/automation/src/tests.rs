extern crate std;

use com::decimal::Dec;
use com::hr;
use com::variant::{Val, vt};
use std::string::String;
use std::vec::Vec;

use crate::date::{self, Udate};
use crate::locale::{Item, Locale, lctype};
use crate::number::{self, Parsed, flag};

/// English (United States), or with `.` and `,` swapped and another symbol.
pub struct Table {
    pub swapped: bool,
}

pub const US: Table = Table { swapped: false };
pub const SWAPPED: Table = Table { swapped: true };

impl Locale for Table {
    fn text(&self, t: u32) -> Item {
        Item::of(match (t, self.swapped) {
            (lctype::SDECIMAL | lctype::SMONDECIMALSEP, false)
            | (lctype::STHOUSAND | lctype::SMONTHOUSANDSEP, true) => ".",
            (lctype::SDECIMAL | lctype::SMONDECIMALSEP, true)
            | (lctype::STHOUSAND | lctype::SMONTHOUSANDSEP, false) => ",",
            (lctype::IDATE, false) => "0",
            (lctype::IDATE, true) => "1",
            (lctype::SDATE, false) => "/",
            (lctype::SDATE, true) => ".",
            (lctype::S1159, _) => "AM",
            (lctype::S2359, _) => "PM",
            (lctype::SDAYNAME1..=0x30, _) => DAYS[(t - lctype::SDAYNAME1) as usize],
            (lctype::SABBREVDAYNAME1..=0x37, _) => &DAYS[(t - lctype::SABBREVDAYNAME1) as usize][..3],
            (lctype::SMONTHNAME1..=0x43, _) => MONTHS[(t - lctype::SMONTHNAME1) as usize],
            (lctype::SABBREVMONTHNAME1..=0x4F, _) => &MONTHS[(t - lctype::SABBREVMONTHNAME1) as usize][..3],
            (lctype::SCURRENCY, false) => "$",
            (lctype::SCURRENCY, true) => "Kr.",
            _ => "",
        })
    }
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn reader(s: &str) -> impl Fn(usize) -> u16 {
    let units: Vec<u16> = s.encode_utf16().collect();
    move |i| units.get(i).copied().unwrap_or(0)
}

fn parsed(s: &str, flags: u32, room: usize) -> (String, Parsed, Result<(), u32>) {
    let mut digits = std::vec![0xEE; room];
    let (p, r) = number::parse(reader(s), flags, &US, &mut digits);
    (digits[..p.digits].iter().map(|&d| char::from_digit(d.into(), 16).unwrap()).collect(), p, r)
}

#[test]
fn numbers_are_digits_and_a_power_of_ten() {
    let is = |s: &str, digits: &str, power, out| {
        let (d, p, r) = parsed(s, flag::STD, 30);
        assert_eq!((d.as_str(), p.power, p.out, r), (digits, power, out, Ok(())), "{s}");
        assert_eq!(p.used, s.encode_utf16().count(), "{s}");
    };
    is("0", "0", 0, 0);
    is("000", "0", 0, 0);
    is("0.000", "0", 0, flag::DECIMAL);
    is("00120", "12", 1, 0);
    is("1,234.50", "12345", -1, flag::THOUSANDS | flag::DECIMAL | flag::CURRENCY);
    is(".05", "5", -2, flag::DECIMAL);
    is("5.", "5", 0, flag::DECIMAL);
    is("  -7 ", "7", 0, flag::LEADING_WHITE | flag::LEADING_MINUS | flag::NEG | flag::TRAILING_WHITE);
    is("7-", "7", 0, flag::TRAILING_MINUS | flag::NEG);
    is("7+", "7", 0, flag::TRAILING_PLUS);
    is("($1,000)", "1", 3, flag::PARENS | flag::NEG | flag::CURRENCY | flag::THOUSANDS);
    is("- $ 5", "5", 0, flag::LEADING_MINUS | flag::NEG | flag::CURRENCY | flag::LEADING_WHITE);
    is("5 $", "5", 0, flag::TRAILING_WHITE | flag::CURRENCY);
    is("1.5E-3", "15", -4, flag::DECIMAL | flag::EXPONENT);
    is("2d+4", "2", 4, flag::EXPONENT);
    let (d, p, r) = parsed("&h0fF", flag::STD, 30);
    assert_eq!((d.as_str(), p.base_shift, p.out, r), ("ff", 4, flag::HEX_OCT, Ok(())));
    let (d, p, r) = parsed("&O017", flag::STD, 30);
    assert_eq!((d.as_str(), p.base_shift, p.power, r), ("17", 3, 0, Ok(())));
}

#[test]
fn what_is_no_number_is_a_type_mismatch() {
    for s in ["", " ", "abc", "-", ".", "$", "()", "&H", "&HG", "&Q1", ",1", "--1", "+-1", "0x10", "True"] {
        let (_, p, r) = parsed(s, flag::STD, 30);
        assert_eq!(r, Err(hr::DISP_E_TYPEMISMATCH), "{s}");
        if s != "0x10" {
            assert_eq!((p.digits, p.used), (0, 0), "{s}");
        }
    }
    // A missing parenthesis or a rest that is not used: the rest is told.
    let (d, p, r) = parsed("(12", flag::STD, 30);
    assert_eq!((d.as_str(), p.used, p.out & flag::NEG, r), ("12", 3, flag::NEG, Err(hr::DISP_E_TYPEMISMATCH)));
    for s in ["1 2", "1e", "1-2", "12)", "1.2.3", "-1-", "(-1)"] {
        assert_eq!(parsed(s, flag::STD, 30).2, Err(hr::DISP_E_TYPEMISMATCH), "{s}");
    }
}

#[test]
fn each_flag_allows_its_part_alone() {
    let stops = |s: &str, flags, used| {
        let (_, p, r) = parsed(s, flags, 30);
        assert_eq!((p.used, r), (used, Ok(())), "{s} with {flags:#x}");
    };
    stops("12.5", 0, 2);
    stops("12.5", flag::DECIMAL, 4);
    stops("1,000", 0, 1);
    stops("1,000", flag::THOUSANDS, 1);
    stops("1,000", flag::THOUSANDS | flag::CURRENCY, 5);
    stops("12 ", 0, 2);
    stops("12-", flag::LEADING_MINUS, 2);
    stops("12e3", flag::DECIMAL, 2);
    stops("12e3x", flag::EXPONENT, 4);
    for (s, flags) in [(" 1", !flag::LEADING_WHITE), ("-1", !flag::LEADING_MINUS), ("+1", !flag::LEADING_PLUS)] {
        assert_eq!(parsed(s, flags & flag::STD, 30).2, Err(hr::DISP_E_TYPEMISMATCH), "{s}");
    }
    assert_eq!(parsed("12 x", flag::STD & !flag::USE_ALL, 30).1.used, 3);
}

#[test]
fn digits_without_room_are_told() {
    let (d, p, r) = parsed("123456", flag::STD, 4);
    assert_eq!((d.as_str(), p.power, p.out, r), ("1234", 2, flag::INEXACT, Ok(())));
    let (d, p, r) = parsed("123400", flag::STD, 4);
    assert_eq!((d.as_str(), p.power, p.out, r), ("1234", 2, 0, Ok(())));
    let (d, p, r) = parsed("1.2345", flag::STD, 3);
    assert_eq!((d.as_str(), p.power, r), ("123", -2, Ok(())));
    assert_eq!(p.out, flag::INEXACT | flag::DECIMAL);
    assert_eq!(parsed("&H12345", flag::STD, 4).2, Err(hr::DISP_E_OVERFLOW));
    let (_, p, r) = parsed("1e99999", flag::STD, 4);
    assert_eq!((p.used, r), (1, Err(hr::DISP_E_OVERFLOW)));
    assert_eq!(parsed("1", flag::STD, 0).1.digits, 0);
}

fn value(s: &str, types: &[u16]) -> Result<Val, u32> {
    let mut digits = [0; number::DIGITS];
    let (p, r) = number::parse(reader(s), flag::STD, &US, &mut digits);
    r?;
    number::value(&p, &digits, types.iter().map(|t| 1 << t).sum())
}

#[test]
fn a_number_takes_the_first_type_that_holds_it() {
    use Val::*;
    let ints = [vt::I1, vt::UI1, vt::I2, vt::UI2, vt::I4, vt::UI4, vt::I8, vt::UI8];
    let int = |s: &str, v, t| assert_eq!(value(s, &ints), Ok(Int(v, t)), "{s}");
    int("127", 127, vt::I1);
    int("128", 128, vt::UI1);
    int("-129", -129, vt::I2);
    int("65535", 65535, vt::UI2);
    int("-2147483648", -2_147_483_648, vt::I4);
    int("4294967295", 4_294_967_295, vt::UI4);
    int("9223372036854775807", i64::MAX.into(), vt::I8);
    int("18446744073709551615", u64::MAX.into(), vt::UI8);
    int("&HFF", 255, vt::UI1);
    int("&HFFFF", -1, vt::I1);
    int("&HFFFFFFFF", -1, vt::I1);
    int("&H8000", -32768, vt::I2);
    assert_eq!(value("18446744073709551616", &ints), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("&HFFFF", &[vt::I2]), Ok(Int(-1, vt::I2)));
    assert_eq!(value("&HFFFF", &[vt::I4]), Ok(Int(0xFFFF, vt::I4)));
    assert_eq!(value("&HFFFF", &[vt::UI2]), Ok(Int(0xFFFF, vt::UI2)));
    assert_eq!(value("&H10000", &[vt::I2]), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("&HFFFFFFFFFFFFFFFFF", &ints), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("&H10", &[vt::R8]), Ok(R8(16.0)));
    let all = [vt::I2, vt::I4, vt::R8, vt::CY, vt::DECIMAL];
    assert_eq!(value("1.5", &all), Ok(Cy(15_000)));
    assert_eq!(value("1.23456", &all), Ok(R8(1.23456)));
    assert_eq!(value("3000000000", &all), Ok(R8(3e9)));
    // Rounded, half to even, when only integers are allowed.
    assert_eq!(value("2.5", &[vt::I4]), Ok(Int(2, vt::I4)));
    assert_eq!(value("3.5", &[vt::I4]), Ok(Int(4, vt::I4)));
    assert_eq!(value("-0.5000001", &[vt::I4]), Ok(Int(-1, vt::I4)));
    assert_eq!(value("255.4", &[vt::UI1]), Ok(Int(255, vt::UI1)));
    assert_eq!(value("255.5", &[vt::UI1]), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("1e-400", &[vt::I4]), Ok(Int(0, vt::I4)));
    assert_eq!(value("1.23455", &[vt::CY]), Ok(Cy(12346)));
    assert_eq!(value("1.23465", &[vt::CY]), Ok(Cy(12346)));
    assert_eq!(value("-922337203685477.5808", &[vt::CY]), Ok(Cy(i64::MIN)));
    assert_eq!(value("922337203685477.5808", &[vt::CY]), Err(hr::DISP_E_OVERFLOW));
    let max = "79228162514264337593543950335";
    assert_eq!(value(max, &[vt::DECIMAL]), Ok(Dec(self::Dec { neg: false, scale: 0, mant: com::decimal::MAX })));
    assert_eq!(value("79228162514264337593543950335.5", &[vt::DECIMAL]), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("1e400", &[vt::R8]), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("1e39", &[vt::R4]), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(value("1e39", &[vt::R4, vt::R8]), Ok(R8(1e39)));
    assert_eq!(value("1", &[]), Err(hr::DISP_E_OVERFLOW));
}

#[test]
fn number_text_in_follows_run_r5() {
    let of = |s: &str, t| number::from_text(reader(s), &US, t);
    assert_eq!(of("  12  ", vt::I4), Ok(Val::Int(12, vt::I4)));
    assert_eq!(of("1.5", vt::I2), Ok(Val::Int(2, vt::I2)));
    assert_eq!(of("1,5", vt::R8), Ok(Val::R8(15.0)));
    assert_eq!(of("1,234", vt::UI1), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(of("1e3", vt::CY), Ok(Val::Cy(10_000_000)));
    assert_eq!(of("&H10", vt::R4), Ok(Val::R4(16.0)));
    assert_eq!(of("-3", vt::UI4), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(of("99999999999", vt::I8), Ok(Val::Int(99_999_999_999, vt::I8)));
    assert_eq!(of("-42", vt::INT), Ok(Val::Int(-42, vt::INT)));
    assert_eq!(of("&HFFFFFFFF", vt::INT), Ok(Val::Int(-1, vt::INT)));
    assert_eq!(of("4294967295", vt::UINT), Ok(Val::Int(4_294_967_295, vt::UINT)));
    assert_eq!(of("4294967295", vt::INT), Err(hr::DISP_E_OVERFLOW));
    assert_eq!(of("-1", vt::UINT), Err(hr::DISP_E_OVERFLOW));
    for bad in ["abc", "", "0x10", "True", "#TRUE#"] {
        assert_eq!(of(bad, vt::R8), Err(hr::DISP_E_TYPEMISMATCH), "{bad}");
    }
    let of = |s: &str, t| number::from_text(reader(s), &SWAPPED, t);
    assert_eq!(of("1,5", vt::R8), Ok(Val::R8(1.5)));
    assert_eq!(of("1.5", vt::R8), Ok(Val::R8(15.0)));
    assert_eq!(of("Kr. 2,5", vt::R8), Ok(Val::R8(2.5)));
}

/// Two digits of a year, as Windows' default last year 2049 has them.
fn century(y: u16) -> u16 {
    if y < 50 { 2000 + y } else { 1900 + y }
}

fn parts(year: u16, month: u16, day: u16, hour: u16, minute: u16, second: u16) -> Udate {
    Udate { year, month, day, hour, minute, second, ..Udate::default() }
}

#[test]
fn calendar_parts_become_a_date() {
    let of = |u: Udate, flags| date::pack(&u, flags, century);
    assert_eq!(of(parts(1899, 12, 30, 0, 0, 0), 0), Ok(0.0));
    assert_eq!(of(parts(1900, 1, 4, 6, 0, 0), 0), Ok(5.25)); // [MS-OAUT] 2.2.25
    assert_eq!(of(parts(1900, 1, 1, 12, 0, 0), 0), Ok(2.5)); // Learn
    assert_eq!(of(parts(1899, 12, 29, 12, 0, 0), 0), Ok(-1.5));
    assert_eq!(of(parts(100, 1, 1, 0, 0, 0), 0), Ok(-657_434.0));
    assert_eq!(of(parts(9999, 12, 31, 0, 0, 0), 0), Ok(2_958_465.0));
    let day = |y, m, d| of(parts(y, m, d, 0, 0, 0), 0);
    // Learn's examples of dates that are put right.
    assert_eq!(day(2001, 2, 29), day(2001, 3, 1));
    assert_eq!(day(2001, 2, 0), day(2001, 1, 31));
    assert_eq!(day(2003, 1, 0), day(2002, 12, 31));
    assert_eq!(day(49, 1, 1), day(2049, 1, 1));
    assert_eq!(day(50, 1, 1), day(1950, 1, 1));
    for bad in [
        parts(2001, 0, 1, 0, 0, 0),
        parts(2001, 13, 1, 0, 0, 0),
        parts(2001, 1, 32, 0, 0, 0),
        parts(2001, 1, 1, 24, 0, 0),
        parts(2001, 1, 1, 0, 60, 0),
        parts(2001, 1, 1, 0, 0, 60),
        parts(10000, 1, 1, 0, 0, 0),
        parts(100, 1, 0, 0, 0, 0),
    ] {
        assert_eq!(of(bad, 0), Err(hr::E_INVALIDARG), "{bad:?}");
    }
    assert_eq!(of(parts(2001, 99, 99, 6, 0, 0), date::flag::TIME_ONLY), Ok(0.25));
    assert_eq!(of(parts(1900, 1, 1, 99, 0, 0), date::flag::DATE_ONLY), Ok(2.0));
}

#[test]
fn a_date_becomes_calendar_parts() {
    let u = date::unpack(5.25, 0).unwrap();
    assert_eq!((u.year, u.month, u.day, u.hour, u.day_of_week, u.day_of_year), (1900, 1, 4, 6, 4, 4));
    assert_eq!(date::unpack(45_657.0, 0).unwrap().day_of_year, 366); // 31 December 2024
    assert_eq!(date::unpack(5.25, date::flag::DATE_ONLY).unwrap().hour, 0);
    assert_eq!(date::unpack(3e6, 0), Err(hr::E_INVALIDARG));
    // Every day there and back, with a time.
    for d in (-657_434..=2_958_465).step_by(97) {
        let d = f64::from(d) + if d < 0 { -0.75 } else { 0.75 };
        let u = date::unpack(d, 0).unwrap();
        assert_eq!(date::pack(&u, 0, century), Ok(d));
    }
}

#[test]
fn ms_dos_dates_pack_their_bits() {
    let u = date::from_dos(0x2A21, 0x6000);
    assert_eq!((u.year, u.month, u.day, u.hour), (2001, 1, 1, 12));
    assert_eq!(date::to_dos(&u), Some((0x2A21, 0x6000)));
    assert_eq!(date::to_dos(&parts(1979, 12, 31, 0, 0, 0)), None);
    assert_eq!(date::to_dos(&parts(2099, 12, 31, 23, 59, 59)), Some((0xEF9F, 0xBF7D)));
    assert_eq!(date::to_dos(&parts(2100, 1, 1, 0, 0, 0)), None);
}

#[test]
fn date_text_in() {
    let of = |s: &str| date::parse(reader(s), &US, 0, 2026, century);
    let at = |y, m, d, h, min, s| date::pack(&parts(y, m, d, h, min, s), 0, century);
    // Native run r5 (in 2026).
    assert_eq!(of("1.5").map(f64::to_bits), Ok(0x3FA7_1C71_C71C_71C7));
    assert_eq!(of("1,5"), Ok(46027.0));
    assert_eq!(of("1,234").map(f64::to_bits), Ok(0xC122_91D8_0000_0000));
    for bad in ["12", "  12  ", "abc", "", "True", "1e3", "&H10", "0x10", "+7", "-3", "99999999999"] {
        assert_eq!(of(bad), Err(hr::DISP_E_TYPEMISMATCH), "{bad}");
    }
    assert_eq!(of("1/2/2003"), at(2003, 1, 2, 0, 0, 0));
    assert_eq!(of("1/2/03 4:05:06 PM"), at(2003, 1, 2, 16, 5, 6));
    assert_eq!(of("4:05 1/2/2003"), at(2003, 1, 2, 4, 5, 0));
    assert_eq!(of("2003-01-02 04:05"), at(2003, 1, 2, 4, 5, 0));
    assert_eq!(of("31/1/2003"), at(2003, 1, 31, 0, 0, 0));
    assert_eq!(of("January 2, 2003"), at(2003, 1, 2, 0, 0, 0));
    assert_eq!(of("January 2, 2003 12:00 AM"), at(2003, 1, 2, 0, 0, 0));
    // No weekday (native run r2, `m11_b_p15_convert`).
    assert_eq!(of("Thursday, January 2, 2003"), Err(hr::DISP_E_TYPEMISMATCH));
    assert_eq!(of("2 jan 2003"), at(2003, 1, 2, 0, 0, 0));
    assert_eq!(of("2-JAN-03"), at(2003, 1, 2, 0, 0, 0));
    assert_eq!(of("Mar 5"), at(2026, 3, 5, 0, 0, 0));
    assert_eq!(of("Mar 2004"), at(2004, 3, 1, 0, 0, 0));
    assert_eq!(of("5 PM"), Ok(17.0 / 24.0));
    assert_eq!(of("12:30 am"), Ok(30.0 / 1440.0));
    assert_eq!(of("12:30 pm"), Ok(750.0 / 1440.0));
    assert_eq!(of("13:30"), Ok(810.0 / 1440.0));
    for bad in [
        "1/2/",
        "25:00",
        "1:60",
        "17 PM",
        "25:10 PM",
        "25.6.2011",
        "25.6.2011 10:20",
        "30/2/2003",
        "January",
        "Monday",
        "1:2:3:4",
        "1/2/3/4",
        "1::2",
    ] {
        assert_eq!(of(bad), Err(hr::DISP_E_TYPEMISMATCH), "{bad}");
    }
    // An hour past 12 needs no half of the day.
    assert_eq!(of("17:20 AM"), Ok(1040.0 / 1440.0));
    assert_eq!(of("8/9/2015 14:30 PM"), at(2015, 8, 9, 14, 30, 0));
    // Month, day, year; then year, month, day; then day, month, year.
    assert_eq!(of("6 25 11"), at(2011, 6, 25, 0, 0, 0));
    assert_eq!(of("25 6 11"), at(2025, 6, 11, 0, 0, 0));
    assert_eq!(of("25 6 2011"), at(2011, 6, 25, 0, 0, 0));
    let de = |s: &str| date::parse(reader(s), &SWAPPED, 0, 2026, century);
    assert_eq!(de("1/2/2003"), at(2003, 2, 1, 0, 0, 0));
    assert_eq!(de("31.12.1999"), at(1999, 12, 31, 0, 0, 0));
    let only = |flags| date::parse(reader("1/2/2003 6:00"), &US, flags, 2026, century);
    assert_eq!(only(date::flag::TIME_ONLY), Ok(0.25));
    assert_eq!(only(date::flag::DATE_ONLY), at(2003, 1, 2, 0, 0, 0));
}

#[test]
fn dates_by_pictures() {
    let show = |u: &Udate, p: &str, long: bool| {
        let p: Vec<u16> = p.encode_utf16().collect();
        let mut out = Vec::new();
        crate::picture::write(u, &p, long, &US, &mut |c| out.push(c));
        String::from_utf16(&out).unwrap()
    };
    let u = Udate { year: 107, month: 3, day: 9, day_of_week: 0, hour: 0, minute: 5, second: 7, ..Udate::default() };
    assert_eq!(show(&u, "M/d/yyyy", false), "3/9/0107");
    assert_eq!(show(&u, "dd.MM.yy", false), "09.03.07");
    assert_eq!(show(&u, "dd.MM.yy", true), "09.03.0107");
    assert_eq!(show(&u, "dddd, MMMM d 'of' ddd MMM", false), "Sunday, March 9 of Sun Mar");
    assert_eq!(show(&u, "h:mm:ss tt", false), "12:05:07 AM");
    assert_eq!(show(&u, "HH'h'm t", false), "00h5 A");
    assert_eq!(show(&u, "'it''s' H", false), "it's 0");
    assert_eq!(show(&u, "'open", false), "open");
}
