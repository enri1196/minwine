//! What `setlocale` takes for the name of a locale: English (United States) and
//! "C", in the spellings native run C11 has (D1463), with code page 1252, 437
//! or 65001. Natively the other languages too, which there is no data for.

use core::sync::atomic::{AtomicU8, AtomicU16, Ordering};

use super::{Code, Locale};

/// The spellings of English that Windows' own locale names have, in small
/// letters. ucrtbase keeps one of them as the program wrote it.
const SPELLINGS: [&[u8]; 9] =
    [b"en", b"en.utf8", b"en.utf-8", b"en-us", b"en-us.utf8", b"en-us.utf-8", b"en_us", b"en_us.utf8", b"en_us.utf-8"];
/// The longest spelling and its NUL.
const LONGEST: usize = 12;
/// `en-US`, Windows' name of the user's locale.
pub(super) const EN_US: [u16; WINDOWS] = [b'e' as u16, b'n' as u16, b'-' as u16, b'U' as u16, b'S' as u16, 0];
/// It and its NUL.
const WINDOWS: usize = 6;

/// The names of the language, and of the language with its country.
const LANGUAGES: [&[u8]; 10] = [
    b"English",
    b"American",
    b"American English",
    b"American-English",
    b"English-American",
    b"English-US",
    b"English-USA",
    b"ENU",
    b"US",
    b"USA",
];
const COUNTRIES: [&[u8]; 5] = [b"United States", b"United-States", b"America", b"US", b"USA"];

fn is(text: &[u8], name: &[u8]) -> bool {
    text.eq_ignore_ascii_case(name)
}

/// "English", or "English_United States".
fn english(text: &[u8]) -> bool {
    let mut parts = text.splitn(2, |&c| c == b'_');
    let language = parts.next().unwrap_or(text);
    let country = parts.next();
    LANGUAGES.iter().any(|name| is(language, name))
        && country.is_none_or(|country| COUNTRIES.iter().any(|name| is(country, name)))
}

/// The locale of the code page `text`, what follows a name's dot.
fn page(text: &[u8]) -> Option<Locale> {
    match text {
        b"1252" => Some(Locale::Ansi),
        b"437" => Some(Locale::Oem),
        b"65001" => Some(Locale::Utf8),
        _ if is(text, b"ACP") => Some(Locale::Ansi),
        _ if is(text, b"OCP") => Some(Locale::Oem),
        _ if is(text, b"utf8") || is(text, b"utf-8") => Some(Locale::Utf8),
        _ => None,
    }
}

/// `name` before its dot, and the code page after it.
fn split(name: &[u8]) -> (&[u8], Option<&[u8]>) {
    match name.iter().position(|&c| c == b'.') {
        Some(dot) => (&name[..dot], Some(&name[dot + 1..])),
        None => (name, None),
    }
}

/// msvcrt's names: no UTF-8, and a code page only after a country or alone.
pub(super) fn msvcrt(name: &[u8]) -> Option<Code> {
    let (text, after) = split(name);
    let known = match after {
        None => text.is_empty() || english(text),
        Some(_) => text.is_empty() || text.contains(&b'_') && english(text),
    };
    let locale = match name {
        b"C" => Locale::C,
        _ if known => after.map_or(Some(Locale::Ansi), page).filter(|&l| l != Locale::Utf8)?,
        _ => return None,
    };
    Some(locale.code())
}

/// ucrtbase's names, those it keeps as they are written in `kept`.
pub(super) fn ucrt(name: &[u8], kept: &Spellings) -> Option<Code> {
    if name == b"C" {
        return Some(Locale::C.code());
    }
    if let Some(spelling) = Spelling::of(name) {
        let locale = if name.contains(&b'.') { Locale::Utf8 } else { Locale::Ansi };
        return Some(kept.keep(spelling).map_or(locale.code(), |i| Code::spelled(i, locale)));
    }
    let (text, after) = split(name);
    let locale = after.map_or(Some(Locale::Ansi), page)?;
    if text.is_empty() {
        return Some(Code::of_user(locale));
    }
    english(text).then_some(locale.code())
}

/// One of [`SPELLINGS`] and which of its letters are capitals, in a number that
/// is not 0.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Spelling(u16);

impl Spelling {
    const CAPITALS: u32 = LONGEST as u32 - 1;

    fn of(name: &[u8]) -> Option<Spelling> {
        let which = SPELLINGS.iter().position(|s| is(name, s))?;
        let capitals = name.iter().rev().fold(0, |bits, c| bits << 1 | u16::from(c.is_ascii_uppercase()));
        Some(Spelling(0x8000 | (which as u16) << Self::CAPITALS | capitals))
    }

    /// The name, up to its NUL.
    fn text(self) -> [u8; LONGEST] {
        let mut text = [0; LONGEST];
        let which = usize::from((self.0 & 0x7fff) >> Self::CAPITALS);
        for (i, (to, &c)) in text.iter_mut().zip(SPELLINGS[which]).enumerate() {
            *to = if self.0 >> i & 1 != 0 { c.to_ascii_uppercase() } else { c };
        }
        text
    }
}

/// A [`Spelling`], or 0, and its text.
#[derive(Debug)]
struct Slot {
    spelling: AtomicU16,
    text: [AtomicU8; LONGEST],
    /// Windows' name: the text before the dot, in UTF-16; `en-us` for `en_us.utf8`, but
    /// `en_us` for that alone (native runs C14 and C15).
    windows: [AtomicU16; WINDOWS],
}

/// The names `setlocale` was given and gives back as they were written: a DLL's
/// own, at most 28 and never forgotten, so that a pointer to one stays good. A
/// program that spells `en-US` in yet another way gets the long name back.
#[derive(Debug)]
pub struct Spellings([Slot; Spellings::MOST]);

impl Default for Spellings {
    fn default() -> Self {
        Self::new()
    }
}

impl Spellings {
    pub(super) const MOST: usize = 28;

    pub const fn new() -> Self {
        Self(
            [const {
                Slot {
                    spelling: AtomicU16::new(0),
                    text: [const { AtomicU8::new(0) }; LONGEST],
                    windows: [const { AtomicU16::new(0) }; WINDOWS],
                }
            }; Self::MOST],
        )
    }

    /// The number of `spelling`, unless there is no room for it.
    fn keep(&self, spelling: Spelling) -> Option<usize> {
        self.0.iter().position(|slot| {
            let taken = slot.spelling.compare_exchange(0, spelling.0, Ordering::AcqRel, Ordering::Acquire);
            let mine = taken.err().is_none_or(|other| other == spelling.0);
            if mine {
                // Whoever else keeps this one now writes the same bytes, so the text
                // is there before a state that has its number.
                let text = spelling.text();
                for (to, c) in slot.text.iter().zip(text) {
                    to.store(c, Ordering::Release);
                }
                let (name, page) = split(&text);
                for (i, to) in slot.windows.iter().enumerate() {
                    let c = match name.get(i) {
                        Some(b'_') if page.is_some() => b'-',
                        c => c.copied().unwrap_or(0),
                    };
                    to.store(c.into(), Ordering::Release);
                }
            }
            mine
        })
    }

    /// What Windows calls number `i`, with its NUL.
    pub(super) fn windows(&self, i: usize) -> &[AtomicU16] {
        &self.0[i].windows
    }

    /// Text number `i` with its NUL.
    pub(super) fn text(&self, i: usize) -> &[AtomicU8] {
        &self.0[i].text
    }
}
