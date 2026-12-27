extern crate std;

use super::digits::Digits;
use super::format::{Host, LONGEST, MOST_BYTES, Operand, Weeks, apply, size, tokenize};
use super::locale::{Item, Locale, lctype};
use com::hr;
use com::variant::{Val, vt};
use std::string::String;
use std::vec;
use std::vec::Vec;

/// An American.
struct Us;

impl Locale for Us {
    fn text(&self, item: u32) -> Item {
        Item::of(match item {
            lctype::SDECIMAL => ".",
            lctype::STHOUSAND => ",",
            lctype::SGROUPING => "3;0",
            lctype::STIME => ":",
            lctype::SDATE => "/",
            lctype::S1159 => "AM",
            lctype::S2359 => "PM",
            lctype::SSHORTDATE => "M/d/yyyy",
            lctype::SLONGDATE => "dddd, MMMM d, yyyy",
            lctype::STIMEFORMAT => "h:mm:ss tt",
            lctype::IFIRSTDAYOFWEEK => "6",
            lctype::IFIRSTWEEKOFYEAR => "0",
            _ => "x",
        })
    }
}

impl Host for Us {
    fn cased(&self, c: u16, upper: bool) -> u16 {
        u8::try_from(c).map_or(c, |b| if upper { b.to_ascii_uppercase() } else { b.to_ascii_lowercase() }.into())
    }
    fn plain(&self, v: Val, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
        Digits::of_value(v).ok_or(hr::DISP_E_TYPEMISMATCH).map(|d| d.write(d.decimals(), out))
    }
    fn money(&self, v: Val, out: &mut dyn FnMut(u16)) -> Result<(), u32> {
        self.plain(v, out)
    }
    fn parsed(&self, text: &[u16], _: bool) -> Result<Val, u32> {
        String::from_utf16_lossy(text).parse().map(Val::R8).map_err(|_| hr::DISP_E_TYPEMISMATCH)
    }
}

const SUNDAY: Weeks = Weeks { first_day: 1, first_week: 1 };

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn go(v: Operand, format: &str) -> Result<String, u32> {
    let f = wide(format);
    let mut t = [0; MOST_BYTES];
    let n = tokenize(&f, SUNDAY, &mut t)?;
    assert_eq!(size([t[0], t[1], t[2]]), Some(n));
    let mut out = vec![];
    apply(v, &f, &t[..n], &Us, &mut |c| out.push(c))?;
    Ok(String::from_utf16_lossy(&out))
}

fn real(x: f64, format: &str) -> String {
    go(Operand::Value(Val::R8(x)), format).unwrap()
}

fn text(s: &str, format: &str) -> String {
    go(Operand::Text(&wide(s)), format).unwrap()
}

#[test]
fn the_examples_of_learn() {
    let when = Val::Date(33996.0 + f64::from(17 * 3600 + 4 * 60 + 23) / 86400.0);
    for (f, want) in [
        ("h:m:s", "17:4:23"),
        ("hh:mm:ss am/pm", "05:04:23 pm"),
        ("hh:mm:ss AM/PM", "05:04:23 PM"),
        ("yyyy-mm-dd q y", "1993-01-27 1 27"),
    ] {
        assert_eq!(go(Operand::Value(when), f).unwrap(), want);
    }
    assert_eq!(real(5459.4, "##,##0.00"), "5,459.40");
    assert_eq!(real(334.9, "###0.00"), "334.90");
    assert_eq!(real(5.0, "0.00%"), "500.00%");
    assert_eq!(text("HELLO", "<"), "hello");
    assert_eq!(text("This is it", ">"), "THIS IS IT");
    assert_eq!(real(0.0, "$#,##0;;\\Z\\e\\r\\o"), "Zero");
    assert_eq!(real(1e8, "##0,,"), "100");
}

#[test]
fn numbers() {
    assert_eq!(real(-1234.5, "$#,##0.00;($#,##0.00)"), "($1,234.50)");
    assert_eq!(real(0.0, "#"), "");
    assert_eq!(real(0.5, "#.##"), ".5");
    assert_eq!(real(999.996, "0.00"), "1000.00");
    assert_eq!(real(12345.678, "0.00E+00"), "1.23E+04");
    assert_eq!(real(0.00012, "0.0E-00"), "1.2E-04");
    assert_eq!(real(-0.004, "$0.00;($0.00)"), "$0.00");
    assert_eq!(real(-12.0, "\\x"), "-x");
    assert_eq!(real(0.05, "%0"), "%0");
    assert_eq!(text("12.5", "0.00"), "12.50");
    assert_eq!(text("twelve", "0.00"), "twelve");
    assert_eq!(go(Operand::Value(Val::Null), "0;0;0;none"), Ok("none".into()));
    assert_eq!(go(Operand::Value(Val::Null), "0"), Ok("".into()));
}

#[test]
fn strings() {
    assert_eq!(text("5551234", "@@@-@@@@"), "555-1234");
    assert_eq!(text("ab", "@@@@"), "  ab");
    assert_eq!(text("ab", "!@@@@"), "ab  ");
    assert_eq!(text("ab", "&&&&"), "ab");
    assert_eq!(text("", "@;none"), "none");
    assert_eq!(text("", "\\x@@"), "");
    assert_eq!(text("abcdef", "@@-@@"), "ab-cdef");
    assert_eq!(text("abc", "@\\x"), "axbc");
}

#[test]
fn a_format_is_cut_and_a_buffer_kept_to() {
    let long = "x".repeat(400);
    assert_eq!(real(1.0, &long), "x".repeat(LONGEST));
    let f = wide(&"\\a;".repeat(200));
    let mut t = [0; MOST_BYTES];
    let n = tokenize(&f, SUNDAY, &mut t).unwrap();
    for short in 0..n {
        assert_eq!(tokenize(&f, SUNDAY, &mut t[..short]), Err(hr::DISP_E_BUFFERTOOSMALL));
    }
}

/// A caller may hand over anything as tokens: an error or some text, and
/// never more than the format allows.
#[test]
fn broken_tokens_do_no_harm() {
    let f = wide("#,##0.00E+00 dd ww @@&!<>:/ \"x\";0;0;0");
    let mut t = [0; MOST_BYTES];
    let mut seed = 1u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let n = tokenize(&f, SUNDAY, &mut t).unwrap();
    let values =
        [Val::R8(-1234.5), Val::Null, Val::Empty, Val::Date(2_958_465.9), Val::Date(1e300), Val::Int(7, vt::I4)];
    for round in 0..60_000 {
        let mut bad = t;
        for _ in 0..1 + round % 6 {
            bad[next() as usize % n] = next() as u8;
        }
        let end = if round % 3 == 0 { next() as usize % n } else { n };
        for v in values {
            let mut len = 0;
            let _ = apply(Operand::Value(v), &f, &bad[..end], &Us, &mut |_| len += 1);
            assert!(len < 0x10000);
        }
    }
}

#[test]
fn digits_round_away_from_zero() {
    let shown = |d: Digits, places| {
        let mut out = vec![];
        d.write(places, &mut |c| out.push(c));
        String::from_utf16_lossy(&out)
    };
    for (mant, scale, places, want) in [
        (25, 1, 0, "3"),
        (995, 1, 0, "100"),
        (994, 1, 0, "99"),
        (5, 1, 0, "1"),
        (4, 1, 0, "0"),
        (5, 3, 2, "0.01"),
        (5, 9, 2, "0.00"),
    ] {
        assert_eq!(shown(Digits::of(false, mant, scale).rounded(places), places), want);
    }
    assert_eq!(shown(Digits::of(true, u128::from(u64::MAX), 0), 0), "-18446744073709551615");
    assert!(!Digits::of(true, u128::from(u64::MAX), 0).rounded(-19).is_zero());
    assert!(Digits::of(false, 1, 0).rounded(-20).is_zero());
}
