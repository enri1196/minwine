//! D107/D193 locale names, categories and formatting values (D177).
use core::sync::atomic::{AtomicU8, AtomicU16, AtomicU32, Ordering};

mod names;

use names::EN_US;
pub use names::Spellings;

/// Each DLL owns a generation; zero in a thread's block means never built.
#[derive(Debug)]
pub struct LconvGeneration(AtomicU32);
impl LconvGeneration {
    pub const fn initial() -> Self {
        Self(AtomicU32::new(1))
    }
    pub fn current(&self) -> u32 {
        self.0.load(Ordering::Acquire)
    }
    pub fn bump(&self) {
        let _ = self.0.try_update(Ordering::AcqRel, Ordering::Acquire, |n| Some(n.wrapping_add(1).max(1)));
    }
    pub fn refresh_generation(&self, recorded: u32) -> Option<u32> {
        let current = self.current();
        (recorded != current).then_some(current)
    }
}

/// The locales there are data for: "C", and English (United States) in each of
/// its code pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Locale {
    C = 0,
    /// Code page 1252.
    Ansi = 1,
    Utf8 = 2,
    /// Code page 437 (`.OCP`, native run C11).
    Oem = 3,
}
impl Locale {
    pub const fn name(self) -> &'static [u8] {
        match self {
            Self::C => b"C\0",
            Self::Ansi => b"English_United States.1252\0",
            Self::Utf8 => b"English_United States.utf8\0",
            Self::Oem => b"English_United States.437\0",
        }
    }
    pub const fn codepage(self) -> u32 {
        match self {
            Self::C => 0,
            Self::Ansi => 1252,
            Self::Utf8 => 65001,
            Self::Oem => 437,
        }
    }
    pub const fn mb_max(self) -> i32 {
        if matches!(self, Self::Utf8) { 4 } else { 1 }
    }
    /// It by its long name.
    const fn code(self) -> Code {
        Code(self as u32)
    }
}

/// The locale of one category and the name it was given, in the six bits
/// [`State`] has for them: a [`Locale`] by its long name, 4 more for the user's locale
/// (`""` and `.1252`, which `setlocale` calls the same), or 8 on, twice the number of a
/// name in [`Spellings`] and whether it is UTF-8.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Code(u32);
impl Code {
    const BITS: i32 = 6;
    const MASK: u32 = (1 << Self::BITS) - 1;
    const USER: u32 = 4;
    const KEPT: u32 = 8;

    /// The user's, with the code page of `locale`.
    const fn of_user(locale: Locale) -> Self {
        Self(Self::USER + locale as u32)
    }
    /// Its name for `setlocale`: two of the same have the same.
    const fn long(self) -> Self {
        if self.0 >= Self::USER && self.0 < Self::KEPT { Self(self.0 - Self::USER) } else { self }
    }

    /// Name number `i`, which is `locale`'s.
    const fn spelled(i: usize, locale: Locale) -> Self {
        Self(Self::KEPT + 2 * i as u32 + matches!(locale, Locale::Utf8) as u32)
    }
    const fn locale(self) -> Locale {
        match self.long().0 {
            0 => Locale::C,
            1 => Locale::Ansi,
            2 => Locale::Utf8,
            3 => Locale::Oem,
            n if n % 2 == 1 => Locale::Utf8,
            _ => Locale::Ansi,
        }
    }
    /// The number of its name in [`Spellings`], if it has one there.
    fn kept(self) -> Option<usize> {
        self.0.checked_sub(Self::KEPT).map(|n| n as usize / 2)
    }
}

/// The name of a category's locale, with its NUL.
#[derive(Debug)]
pub enum Name<'a> {
    Long(&'static [u8]),
    /// As the program wrote it.
    Kept(&'a [AtomicU8]),
}

/// Windows' name of a category's locale, in UTF-16.
#[derive(Debug)]
pub enum WindowsName<'a> {
    /// With its NUL: `en-US` of the user's locale, `en` of the long names.
    Known(&'static [u16]),
    /// As the program wrote it, up to a NUL.
    Kept(&'a [AtomicU16]),
}

/// The categories in the LC_ALL syntax, `LC_COLLATE` (1) first.
const CATEGORIES: [&[u8]; 5] = [b"LC_COLLATE=", b"LC_CTYPE=", b"LC_MONETARY=", b"LC_NUMERIC=", b"LC_TIME="];
/// Five categories in a single atomic word in the DLL (LC_ALL is not stored).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State(pub u32);
impl State {
    fn code(self, category: i32) -> Code {
        Code(self.0 >> (Code::BITS * (category - 1)) & Code::MASK)
    }
    pub fn get(self, category: i32) -> Locale {
        self.code(category).locale()
    }
    pub fn set(self, category: i32, locale: Locale) -> Self {
        self.with(category, locale.code())
    }
    /// `code` in `category`; 0, `LC_ALL`, is all five. One that `setlocale` calls the
    /// same as the category's leaves that one, Windows' name included (native run C15).
    fn with(self, category: i32, code: Code) -> Self {
        if category == 0 {
            return (1..=5).fold(self, |state, category| state.with(category, code));
        }
        if code.long() == self.code(category).long() {
            return self;
        }
        let shift = Code::BITS * (category - 1);
        Self(self.0 & !(Code::MASK << shift) | code.0 << shift)
    }
    /// msvcrt's `setlocale(category, name)` (D1402): `None` if it refuses the
    /// name.
    pub fn set_old(self, category: i32, name: &[u8]) -> Option<Self> {
        self.named(category, name, names::msvcrt)
    }
    /// ucrtbase's, which keeps some of the names in `kept` (D203, D1463).
    pub fn set_ucrt(self, category: i32, name: &[u8], kept: &Spellings) -> Option<Self> {
        self.named(category, name, |name| names::ucrt(name, kept))
    }
    /// `name` in `category`, by the DLL's own reading of one name. For `LC_ALL`
    /// also what [`Self::describe`] writes, or parts of it in any order: the other
    /// categories stay, and so does one whose name is refused, unless none is left
    /// (native run C11).
    fn named(self, category: i32, name: &[u8], read: impl Fn(&[u8]) -> Option<Code>) -> Option<Self> {
        if category != 0 || !name.contains(&b'=') {
            return Some(self.with(category, read(name)?));
        }
        name.split(|&c| c == b';').fold(None, |state, part| {
            let at = part.iter().position(|&c| c == b'=');
            let parts = at.map(|at| part.split_at(at + 1));
            let set = parts.and_then(|(category, name)| {
                let category = CATEGORIES.iter().position(|&c| c == category)?;
                Some(state.unwrap_or(self).with(category as i32 + 1, read(name)?))
            });
            set.or(state)
        })
    }
    /// Whether every category has the same name, which is then `LC_ALL`'s too.
    pub fn has_one_name(self) -> bool {
        (2..=5).all(|category| self.code(category).long() == self.code(1).long())
    }
    /// The name of `category`'s locale, kept in `kept` if it is there.
    pub fn name(self, category: i32, kept: &Spellings) -> Name<'_> {
        let code = self.code(category);
        code.kept().map_or(Name::Long(code.locale().name()), |i| Name::Kept(kept.text(i)))
    }
    /// Windows' name of `category`'s locale (native runs C13 and C14); `None` for "C".
    pub fn windows_name(self, category: i32, kept: &Spellings) -> Option<WindowsName<'_>> {
        const EN: [u16; 3] = [b'e' as u16, b'n' as u16, 0];
        let code = self.code(category);
        Some(match code.kept() {
            Some(i) => WindowsName::Kept(kept.windows(i)),
            None if code == Locale::C.code() => return None,
            None => WindowsName::Known(if code == code.long() { &EN } else { &EN_US }),
        })
    }
    /// The Windows LC_ALL query syntax; caller supplies its own storage. With the
    /// long names, as msvcrt has no others.
    pub fn describe(self, out: &mut [u8; 256]) -> usize {
        self.write(out, |out, category| append(out, self.get(category).name().iter().copied()))
    }
    /// [`Self::describe`] with the names kept in `kept`.
    pub fn describe_kept(self, kept: &Spellings, out: &mut [u8; 256]) -> usize {
        self.write(out, |out, category| match self.name(category, kept) {
            Name::Long(name) => append(out, name.iter().copied()),
            Name::Kept(name) => append(out, name.iter().map(|c| c.load(Ordering::Acquire))),
        })
    }
    /// The one name that all categories have, or each category and its own, by
    /// `name`, which appends one and gives its length.
    fn write(self, out: &mut [u8; 256], name: impl Fn(&mut [u8], i32) -> usize) -> usize {
        let mut at = 0;
        if self.has_one_name() {
            at = name(out, 1);
        } else {
            for (category, prefix) in (1..).zip(CATEGORIES) {
                if category != 1 {
                    at += append(&mut out[at..], *b";");
                }
                at += append(&mut out[at..], prefix.iter().copied());
                at += name(&mut out[at..], category);
            }
        }
        out[at] = 0;
        at + 1
    }
}
/// The bytes of `text` before its NUL at the start of `out`: their number.
fn append(out: &mut [u8], text: impl IntoIterator<Item = u8>) -> usize {
    out.iter_mut().zip(text.into_iter().take_while(|&c| c != 0)).map(|(to, c)| *to = c).count()
}
/// The public `lconv` layout, defined with the CRT's other structures.
pub use crate::abi::Lconv;
/// String indices shared by narrow and wide lconv fields.
pub const C_STRINGS: [usize; 10] = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
pub const US_STRINGS: [usize; 10] = [1, 2, 3, 4, 5, 1, 2, 3, 0, 6];
pub const WIDE_FIELDS: [usize; 8] = [0, 1, 3, 4, 5, 6, 8, 9];
pub const NARROW: [&[u8]; 7] = [b"\0", b".\0", b",\0", b"\x03\0", b"USD\0", b"$\0", b"-\0"];
pub const WIDE: [&[u16]; 7] = [&[0], &[46, 0], &[44, 0], &[3, 0], &[85, 83, 68, 0], &[36, 0], &[45, 0]];
pub fn conventions(state: State, unsigned_char: bool) -> ([usize; 10], [u8; 8]) {
    let mut strings = if state.get(3) == Locale::C { C_STRINGS } else { US_STRINGS };
    let numeric = if state.get(4) == Locale::C { C_STRINGS } else { US_STRINGS };
    strings[..3].copy_from_slice(&numeric[..3]);
    let chars =
        if state.get(3) == Locale::C { [if unsigned_char { 255 } else { 127 }; 8] } else { [2, 2, 1, 0, 1, 0, 3, 0] };
    (strings, chars)
}
/// `_create_locale(category, name)`'s categories (D892): `name` set in
/// `category` (`LC_ALL` sets all five), the others "C"; `None` for a
/// category outside `LC_ALL` to `LC_TIME` or a name `setlocale` refuses
/// ([`State::set_ucrt`]).
pub fn create(category: i32, name: &[u8], kept: &Spellings) -> Option<State> {
    if !(0..=5).contains(&category) {
        return None;
    }
    State(0).set_ucrt(category, name, kept)
}
#[cfg(test)]
mod tests;
