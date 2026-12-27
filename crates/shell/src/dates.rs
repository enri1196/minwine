//! The pictures of `SHFormatDateTime`'s dates (M11, D1324): the word for a
//! near day in place of the weekday, and the marks that keep a date's order in
//! text of the other direction.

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

/// 100 ns intervals of a day.
const DAY: u64 = 864_000_000_000;

/// Whether the flags go together (Learn). No date and no time is nothing to
/// write (inferred).
pub fn valid(flags: u32) -> bool {
    let one = |a, b| flags & (a | b) != a | b;
    flags & (SHORT_DATE | LONG_DATE | SHORT_TIME | LONG_TIME) != 0
        && one(SHORT_DATE, LONG_DATE)
        && one(SHORT_TIME, LONG_TIME)
        && one(LTR_DATE, RTL_DATE)
        && one(LTR_DATE, NO_AUTO_ORDER)
        && one(RTL_DATE, NO_AUTO_ORDER)
}

/// The word for `time`'s day as seen on `now`'s, both local file times.
pub fn near(time: u64, now: u64) -> Option<&'static str> {
    match (now / DAY).checked_sub(time / DAY) {
        Some(0) => Some("Today"),
        Some(1) => Some("Yesterday"),
        _ => None,
    }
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
        assert_eq!(near(5 * DAY, 5 * DAY + 9), Some("Today"));
        assert_eq!(near(5 * DAY - 1, 5 * DAY), Some("Yesterday"));
        assert_eq!(near(3 * DAY, 5 * DAY), None);
        assert_eq!(near(6 * DAY, 5 * DAY), None);
        assert!(valid(SHORT_DATE | SHORT_TIME) && valid(LONG_TIME) && valid(LONG_DATE | RELATIVE | NO_AUTO_ORDER));
        assert!(!valid(0) && !valid(RELATIVE) && !valid(SHORT_DATE | LONG_DATE) && !valid(SHORT_TIME | LONG_TIME));
        assert!(!valid(SHORT_DATE | LTR_DATE | RTL_DATE) && !valid(SHORT_DATE | LTR_DATE | NO_AUTO_ORDER));
    }
}
