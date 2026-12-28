//! The pictures of `SHFormatDateTime`'s dates (M11, D1324, D1467): the word for a
//! near day in place of the weekday, how long ago a time of today is, and the
//! marks that keep a date's order in text of the other direction.

pub const SHORT_TIME: u32 = 0x1;
pub const SHORT_DATE: u32 = 0x2;
pub const LONG_DATE: u32 = 0x4;
pub const LONG_TIME: u32 = 0x8;
pub const RELATIVE: u32 = 0x10;
pub const LTR_DATE: u32 = 0x100;
pub const RTL_DATE: u32 = 0x200;
pub const NO_AUTO_ORDER: u32 = 0x400;

/// U+200E, left-to-right mark, and U+200F, right-to-left mark.
pub const LTR_MARK: u16 = 0x200E;
pub const RTL_MARK: u16 = 0x200F;

/// The marks that the flags ask for: one before each field of a date, and two before
/// a time. A text from left to right is the default; the date looks at
/// `FDTF_LTRDATE` first and the time at `FDTF_RTLDATE` (runs 52348517945 and
/// 52351796023).
pub fn date_mark(flags: u32) -> Option<u16> {
    match flags {
        f if f & LTR_DATE != 0 => Some(LTR_MARK),
        f if f & RTL_DATE != 0 => Some(RTL_MARK),
        f if f & NO_AUTO_ORDER != 0 => None,
        _ => Some(LTR_MARK),
    }
}

pub fn time_marks(flags: u32) -> &'static [u16] {
    match flags {
        f if f & RTL_DATE != 0 => &[LTR_MARK, RTL_MARK],
        f if f & NO_AUTO_ORDER != 0 && f & LTR_DATE == 0 => &[],
        _ => &[RTL_MARK, LTR_MARK],
    }
}

/// 100 ns intervals of a minute and of a day.
const MINUTE: u64 = 600_000_000;
const DAY: u64 = 1440 * MINUTE;

/// The day of a time as seen from today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    /// Before yesterday.
    Past,
    /// Yesterday, today or tomorrow, with its word.
    Near(&'static str),
    /// After tomorrow.
    Future,
}

/// `time`'s day on `now`'s, both local file times.
pub fn day(time: u64, now: u64) -> Day {
    match (time / DAY) as i64 - (now / DAY) as i64 {
        ..-1 => Day::Past,
        -1 => Day::Near("Yesterday"),
        0 => Day::Near("Today"),
        1 => Day::Near("Tomorrow"),
        _ => Day::Future,
    }
}

/// How long ago a time of today is: a number and its unit. `None` for the minute
/// that is, for what is to come and for another day, which show the time. The
/// minutes are the clock's, so 30 seconds may be one, and 90 minutes are 2 hours (run
/// 52354630882; that 30 minutes round up is inferred from it).
pub fn ago(time: u64, now: u64) -> Option<(u64, &'static str)> {
    let minutes = (now / MINUTE).checked_sub(time / MINUTE).filter(|&m| m > 0 && time / DAY == now / DAY)?;
    Some(match (minutes, (minutes + 30) / 60) {
        (1, _) => (1, " minute ago"),
        (2..60, _) => (minutes, " minutes ago"),
        (_, 1) => (1, " hour ago"),
        (_, hours) => (hours, " hours ago"),
    })
}

/// Rewrite a date picture (`GetDateFormat`'s): `word` stands for the weekday's
/// name, and `mark` comes before each field (its place is inferred). Whether
/// the word was used.
pub fn rewrite(picture: &[u16], word: Option<&str>, mark: Option<u16>, mut out: impl FnMut(u16)) -> bool {
    const QUOTE: u16 = 0x27;
    let field = |c: u16| matches!(u8::try_from(c), Ok(b'd' | b'M' | b'y' | b'g'));
    let (mut i, mut used) = (0, false);
    while let Some(&c) = picture.get(i) {
        if c == QUOTE {
            let end = picture[i + 1..].iter().position(|&c| c == QUOTE).map_or(picture.len(), |n| i + n + 2);
            picture[i..end].iter().for_each(|&c| out(c));
            i = end;
            continue;
        }
        if !field(c) {
            out(c);
            i += 1;
            continue;
        }
        let end = picture[i..].iter().position(|&d| d != c).map_or(picture.len(), |n| i + n);
        mark.into_iter().for_each(&mut out);
        match word {
            Some(word) if c == u16::from(b'd') && end - i >= 4 => {
                out(QUOTE);
                word.encode_utf16().for_each(&mut out);
                out(QUOTE);
                used = true;
            }
            _ => picture[i..end].iter().for_each(|&c| out(c)),
        }
        i = end;
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    fn over(p: &str, word: Option<&str>, mark: Option<u16>) -> (String, bool) {
        let mut v = Vec::new();
        let p: Vec<u16> = p.encode_utf16().collect();
        let used = rewrite(&p, word, mark, |c| v.push(c));
        (String::from_utf16(&v).unwrap(), used)
    }

    #[test]
    fn pictures() {
        assert_eq!(over("dddd, MMMM d, yyyy", Some("Today"), None), ("'Today', MMMM d, yyyy".into(), true));
        assert_eq!(over("M/d/yyyy", Some("Today"), Some(0x2D)), ("-M/-d/-yyyy".into(), false));
        assert_eq!(over("'dddd' d", Some("Today"), Some(0x2D)), ("'dddd' -d".into(), false));
        assert_eq!(over("d 'open", None, None), ("d 'open".into(), false));
        assert_eq!(over("", Some("Today"), Some(0x2D)), (String::new(), false));
        assert_eq!(over("'", None, None), ("'".into(), false));
    }

    #[test]
    fn days_and_flags() {
        assert_eq!(day(5 * DAY, 5 * DAY + 9), Day::Near("Today"));
        assert_eq!(day(5 * DAY - 1, 5 * DAY), Day::Near("Yesterday"));
        assert_eq!(day(6 * DAY, 6 * DAY - 1), Day::Near("Tomorrow"));
        assert_eq!((day(3 * DAY, 5 * DAY), day(7 * DAY, 5 * DAY)), (Day::Past, Day::Future));
        assert_eq!((day(0, u64::MAX), day(u64::MAX, 0)), (Day::Past, Day::Future));
        // Not over midnight, and nothing for what is to come.
        assert_eq!((ago(5 * DAY - 1, 5 * DAY + MINUTE), ago(MINUTE, 0)), (None, None));
    }
}
