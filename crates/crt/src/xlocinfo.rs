//! msvcp140's `xlocinfo.h` helpers (D796): `_Mbrtowc`'s conversion of one
//! multibyte character under a `_Cvtvec`, and the weekday and month names
//! `_Locinfo::_W_Getdays` and `_W_Getmonths` return.
//!
//! What is documented and what is inferred: the header declares
//! `_Mbrtowc(wchar_t*, const char*, size_t, mbstate_t*, const _Cvtvec*)`
//! and its inlined `codecvt<wchar_t, char, _Mbstatet>::do_in` reads the
//! result as `mbrtowc`'s (Learn "mbrtowc"; C11 7.29.6.3.2): the bytes of
//! one character, 0 for the null character, -2 for an incomplete but
//! valid prefix, -1 for an encoding error. Unlike `mbrtowc`'s, an
//! incomplete UTF-8 prefix is not kept: the call with the rest of the
//! character is an encoding error (native run 51756426351 `mbr.*`, D1265). Under which code page each byte converts is the `_Cvtvec`'s.
//! The names follow the `:abbreviation:full` form the header's `time_get`
//! parses, in the English names of [`crate::nls`], which are the "C"
//! locale's and minwine's only other locale's.

use crate::secure::{Pending, Step, single_wchar, utf8_step};

/// What `_Mbrtowc` needs of a `_Cvtvec`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cvt {
    /// `_Page`.
    pub page: u32,
    /// `_Mbcurmax`.
    pub mbcurmax: u32,
    /// `_Isclocale`.
    pub isclocale: bool,
}

/// `CP_UTF8`.
pub const CP_UTF8: u32 = 65001;

/// `_Mbrtowc`'s result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mbrtowc {
    /// `unit` converted from `used` bytes of this call's input; `used` is
    /// 0 for the null character.
    Wide { unit: u16, used: usize },
    /// All the input was an incomplete prefix, which nothing keeps: -2.
    Incomplete,
    /// An encoding error: -1 with `EILSEQ`.
    Invalid,
    /// A multibyte code page other than UTF-8 (a DBCS page), which
    /// minwine's locales never produce.
    Unsupported,
}

/// One character of `input` (the call's `n` bytes, or fewer when the DLL
/// stops at a terminator it has read) under `cvt`. `single` converts one
/// byte of a single-byte page other than the "C" locale's.
pub fn mbrtowc(cvt: &Cvt, input: &[u8], single: impl Fn(u8) -> Option<u16>) -> Mbrtowc {
    let wide = |unit: u16, used: usize| Mbrtowc::Wide { unit, used: if unit == 0 { 0 } else { used } };
    if cvt.isclocale {
        // The "C" locale: each byte is its own code point.
        return match input.first() {
            None => Mbrtowc::Incomplete,
            Some(&b) => wide(u16::from(b), 1),
        };
    }
    if cvt.page == CP_UTF8 {
        return match utf8_step(&mut Pending::default(), input) {
            Step::Done { ch, used } => wide(single_wchar(ch), used),
            Step::Incomplete => Mbrtowc::Incomplete,
            Step::Invalid => Mbrtowc::Invalid,
        };
    }
    if cvt.mbcurmax > 1 {
        return Mbrtowc::Unsupported;
    }
    match input.first() {
        None => Mbrtowc::Incomplete,
        Some(&b) => match single(b) {
            Some(unit) => wide(unit, 1),
            None => Mbrtowc::Invalid,
        },
    }
}

/// `_W_Getdays`'s and `_Getdays`'s text, Sunday first.
pub const DAYS: &str = ":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday";

/// `_W_Getmonths`'s and `_Getmonths`'s text.
pub const MONTHS: &str = ":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August:Sep:September:Oct:October:Nov:November:Dec:December";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nls;

    const C: Cvt = Cvt { page: 0, mbcurmax: 1, isclocale: true };
    const ANSI: Cvt = Cvt { page: 1252, mbcurmax: 1, isclocale: false };
    const UTF8: Cvt = Cvt { page: CP_UTF8, mbcurmax: 4, isclocale: false };

    fn one(cvt: &Cvt, bytes: &[u8]) -> Mbrtowc {
        mbrtowc(cvt, bytes, |b| if b == 0x81 { None } else { Some(u16::from(b) + 0x100) })
    }

    #[test]
    fn the_c_locale_widens_each_byte() {
        assert_eq!(one(&C, b"A"), Mbrtowc::Wide { unit: 0x41, used: 1 });
        assert_eq!(one(&C, b"\xe9z"), Mbrtowc::Wide { unit: 0xe9, used: 1 });
        assert_eq!(one(&C, b"\0"), Mbrtowc::Wide { unit: 0, used: 0 });
        assert_eq!(one(&C, b""), Mbrtowc::Incomplete);
    }

    #[test]
    fn single_byte_pages_use_their_table() {
        assert_eq!(one(&ANSI, b"\x80"), Mbrtowc::Wide { unit: 0x180, used: 1 });
        assert_eq!(one(&ANSI, b"\x81"), Mbrtowc::Invalid);
        assert_eq!(one(&Cvt { page: 932, mbcurmax: 2, isclocale: false }, b"A"), Mbrtowc::Unsupported);
    }

    #[test]
    fn utf8_does_not_restart_across_calls() {
        assert_eq!(one(&UTF8, "é".as_bytes()), Mbrtowc::Wide { unit: 0xe9, used: 2 });
        assert_eq!(one(&UTF8, "😀".as_bytes()), Mbrtowc::Wide { unit: 0xfffd, used: 4 });
        assert_eq!(one(&UTF8, b"\xff"), Mbrtowc::Invalid);
        // Native run 51756426351: `mbr.two-bytes -2 .. then -1`, and
        // `mbr.three-bytes` the same after two of the three (D1265).
        assert_eq!(one(&UTF8, &"é".as_bytes()[..1]), Mbrtowc::Incomplete);
        assert_eq!(one(&UTF8, &"é".as_bytes()[1..]), Mbrtowc::Invalid);
        assert_eq!(one(&UTF8, &"€".as_bytes()[..2]), Mbrtowc::Incomplete);
        assert_eq!(one(&UTF8, &"€".as_bytes()[2..]), Mbrtowc::Invalid);
        assert_eq!(one(&UTF8, b"\0"), Mbrtowc::Wide { unit: 0, used: 0 });
    }

    #[test]
    fn names_follow_the_nls_tables() {
        let mut days = [""; 14];
        for i in 0..7 {
            // nls is Monday first; the text is Sunday first.
            let d = (i + 6) % 7;
            days[2 * i] = nls::ABBREV_DAYS[d];
            days[2 * i + 1] = nls::DAYS[d];
        }
        assert!(DAYS.strip_prefix(':').unwrap().split(':').eq(days.iter().copied()));
        let mut months = [""; 24];
        for i in 0..12 {
            months[2 * i] = nls::ABBREV_MONTHS[i];
            months[2 * i + 1] = nls::MONTHS[i];
        }
        assert!(MONTHS.strip_prefix(':').unwrap().split(':').eq(months.iter().copied()));
    }
}
