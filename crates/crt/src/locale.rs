//! D107/D193 locale names, categories and formatting values (D177).
use core::sync::atomic::{AtomicU32, Ordering};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Locale {
    C = 0,
    Ansi = 1,
    Utf8 = 2,
}
impl Locale {
    pub fn lookup(name: &[u8]) -> Option<Self> {
        match name {
            b"C" => Some(Self::C),
            b"" | b".1252" | b"English_United States.1252" => Some(Self::Ansi),
            _ => None,
        }
    }
    /// The names msvcrt's `setlocale` takes besides [`Self::lookup`]'s (D1332,
    /// run 51923981536), all of them this locale: natively also other
    /// languages and code pages, which there is no data for. That the case of
    /// the letters does not count is inferred from "english".
    pub fn lookup_old(name: &[u8]) -> Option<Self> {
        if let Some(locale) = Self::lookup(name) {
            return Some(locale);
        }
        let dot = name.iter().position(|&c| c == b'.').unwrap_or(name.len());
        let (language, page) = name.split_at(dot);
        let is = |s: &[u8], w: &[u8]| s.eq_ignore_ascii_case(w);
        let english = is(language, b"English_United States") || is(language, b"English") || is(language, b"USA");
        let ansi = page == b".1252" || is(page, b".ACP");
        (if language.is_empty() { ansi } else { english && (page.is_empty() || ansi) }).then_some(Self::Ansi)
    }
    /// D203: Windows runs 42117821746 and 42215027991, UCRT names.
    pub fn lookup_ucrt(name: &[u8]) -> Option<Self> {
        match name {
            b"en-US" => Some(Self::Ansi),
            b".UTF-8" | b".UTF8" | b".utf8" | b"English_United States.utf8" | b".65001" => Some(Self::Utf8),
            _ => Self::lookup(name),
        }
    }
    /// Setter result only; stored category/query names retain their prior form.
    pub fn ucrt_set_name(self, input: &[u8]) -> &'static [u8] {
        if input == b"en-US" { b"en-US\0" } else { self.name() }
    }
    pub const fn name(self) -> &'static [u8] {
        match self {
            Self::C => b"C\0",
            Self::Ansi => b"English_United States.1252\0",
            Self::Utf8 => b"English_United States.utf8\0",
        }
    }
    pub const fn codepage(self) -> u32 {
        match self {
            Self::C => 0,
            Self::Ansi => 1252,
            Self::Utf8 => 65001,
        }
    }
    pub const fn mb_max(self) -> i32 {
        if matches!(self, Self::Utf8) { 4 } else { 1 }
    }
}
/// The categories in the LC_ALL syntax, `LC_COLLATE` (1) first.
const CATEGORIES: [&[u8]; 5] = [b"LC_COLLATE=", b"LC_CTYPE=", b"LC_MONETARY=", b"LC_NUMERIC=", b"LC_TIME="];
/// Five categories in a single atomic word in the DLL (LC_ALL is not stored).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State(pub u32);
impl State {
    pub fn get(self, category: i32) -> Locale {
        match (self.0 >> (2 * (category - 1))) & 3 {
            1 => Locale::Ansi,
            2 => Locale::Utf8,
            _ => Locale::C,
        }
    }
    pub fn set(self, category: i32, locale: Locale) -> Self {
        if category == 0 {
            return Self((locale as u32) * 0x155);
        }
        let shift = 2 * (category - 1);
        Self((self.0 & !(3 << shift)) | ((locale as u32) << shift))
    }
    /// msvcrt's `setlocale(category, name)` (D1332): `None` if it refuses the
    /// name. For `LC_ALL` also what [`Self::describe`] writes, or a part of
    /// it, which leaves the other categories as they are (inferred).
    pub fn set_old(self, category: i32, name: &[u8]) -> Option<Self> {
        if category != 0 || !name.contains(&b'=') {
            return Some(self.set(category, Locale::lookup_old(name)?));
        }
        name.split(|&c| c == b';').try_fold(self, |state, part| {
            let at = part.iter().position(|&c| c == b'=')?;
            let category = CATEGORIES.iter().position(|&c| c == &part[..=at])?;
            Some(state.set(category as i32 + 1, Locale::lookup_old(&part[at + 1..])?))
        })
    }
    /// The Windows LC_ALL query syntax; caller supplies its own storage.
    pub fn describe(self, out: &mut [u8; 256]) -> usize {
        let mut at = 0;
        let mut append = |bytes: &[u8]| {
            out[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        };
        if (2..=5).all(|c| self.get(c) == self.get(1)) {
            append(self.get(1).name());
        } else {
            for (i, prefix) in CATEGORIES.iter().enumerate() {
                if i != 0 {
                    append(b";");
                }
                append(prefix);
                let name = self.get(i as i32 + 1).name();
                append(&name[..name.len() - 1]);
            }
            append(b"\0");
        }
        at
    }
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
/// ([`Locale::lookup_ucrt`]).
pub fn create(category: i32, name: &[u8]) -> Option<State> {
    if !(0..=5).contains(&category) {
        return None;
    }
    Some(State(0).set(category, Locale::lookup_ucrt(name)?))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn create_sets_one_category_or_all() {
        assert_eq!(create(0, b"C"), Some(State(0)));
        let all = create(0, b".UTF8").unwrap();
        assert!((1..=5).all(|c| all.get(c) == Locale::Utf8));
        let numeric = create(4, b".1252").unwrap();
        assert_eq!(numeric.get(4), Locale::Ansi);
        assert!([1, 2, 3, 5].iter().all(|&c| numeric.get(c) == Locale::C));
        assert_eq!(create(2, b"en-US").map(|s| s.get(2)), Some(Locale::Ansi));
        for category in [-1, 6, 100] {
            assert_eq!(create(category, b"C"), None);
        }
        for name in [b"de-DE".as_slice(), b"French", b"c"] {
            assert_eq!(create(0, name), None);
        }
    }
    #[test]
    fn lconv_generations_preserve_and_invalidate_thread_objects() {
        let global = LconvGeneration::initial();
        let other_dll = LconvGeneration::initial();
        let built = global.refresh_generation(0).unwrap();
        assert_eq!(global.refresh_generation(built), None);
        global.bump();
        assert!(global.refresh_generation(built).is_some());
        assert_eq!(other_dll.refresh_generation(built), None);
        let rebuilt = global.current();
        assert_eq!(global.refresh_generation(rebuilt), None);
        // Zero stays reserved even on wraparound.
        let wrapping = LconvGeneration(AtomicU32::new(u32::MAX));
        wrapping.bump();
        assert_eq!(wrapping.refresh_generation(0), Some(1));
    }
    #[test]
    fn ucrt_accepted_names_only() {
        for (name, expected) in [
            (b"C".as_slice(), Locale::C),
            (b"", Locale::Ansi),
            (b".1252", Locale::Ansi),
            (b"English_United States.1252", Locale::Ansi),
            (b".UTF-8", Locale::Utf8),
            (b".UTF8", Locale::Utf8),
            (b".utf8", Locale::Utf8),
            (b"en-US", Locale::Ansi),
            (b"English_United States.utf8", Locale::Utf8),
            (b".65001", Locale::Utf8),
        ] {
            assert_eq!(Locale::lookup_ucrt(name), Some(expected));
            assert_eq!(expected.ucrt_set_name(name), if name == b"en-US" { b"en-US\0" } else { expected.name() });
            assert_eq!(
                expected.codepage(),
                match expected {
                    Locale::C => 0,
                    Locale::Ansi => 1252,
                    Locale::Utf8 => 65001,
                }
            );
        }
        for name in [b"POSIX".as_slice(), b".utf-8", b"French", b"c"] {
            assert_eq!(Locale::lookup_ucrt(name), None);
        }
    }
    #[test]
    fn accepted_names_only() {
        for (name, expected) in [
            (b"C".as_slice(), Locale::C),
            (b"", Locale::Ansi),
            (b".1252", Locale::Ansi),
            (b"English_United States.1252", Locale::Ansi),
        ] {
            assert_eq!(Locale::lookup(name), Some(expected));
        }
        for name in [
            b".UTF-8".as_slice(),
            b".UTF8",
            b".utf8",
            b"English_United States.utf8",
            b"en-US",
            b"POSIX",
            b".utf-8",
            b".65001",
            b"French",
            b"c",
        ] {
            assert_eq!(Locale::lookup(name), None);
        }
    }
    /// Run 51923981536's rows of msvcrt's `setlocale` (D1332).
    #[test]
    fn msvcrt_names() {
        let us = State(0).set(0, Locale::Ansi);
        for name in
            [&b""[..], b"English_United States.1252", b"English_United States", b"english", b"USA", b".1252", b".ACP"]
        {
            assert_eq!(State(0).set_old(0, name), Some(us), "{name:?}");
        }
        for name in [&b"en-US"[..], b"en_US", b"en-US.1252", b".65001", b".UTF-8", b"nowhere"] {
            assert_eq!(State(0).set_old(0, name), None, "{name:?}");
        }
        assert_eq!(State(0).set_old(0, b"LC_CTYPE=C"), Some(State(0)));
        let mixed = b"LC_COLLATE=C;LC_CTYPE=English_United States.1252;LC_MONETARY=C;LC_NUMERIC=C;LC_TIME=C";
        assert_eq!(State(0).set_old(0, mixed), Some(State(0).set(2, Locale::Ansi)));
        assert_eq!(us.set_old(0, mixed), Some(State(0).set(2, Locale::Ansi)));
        for name in [&b"LC_CTYPE="[..], b"LC_CTYPE=nowhere", b"LC_ALL=C", b"=C", b"LC_CTYPE=C;"] {
            let want = (name == b"LC_CTYPE=").then_some(State(0).set(2, Locale::Ansi));
            assert_eq!(State(0).set_old(0, name), want, "{name:?}");
        }
        assert_eq!(State(0).set_old(2, b"LC_CTYPE=C"), None);
    }
    #[test]
    fn independent_categories() {
        let state = State(0).set(4, Locale::Ansi);
        assert_eq!(state.get(2), Locale::C);
        assert_eq!(conventions(state, false).0, [1, 2, 3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(conventions(state, false).1, [127; 8]);
        assert_eq!(conventions(State(0), true).1, [255; 8]);
        assert_eq!(conventions(State(0).set(0, Locale::Utf8), false).1, [2, 2, 1, 0, 1, 0, 3, 0]);
        let mut buf = [0; 256];
        let n = state.describe(&mut buf);
        assert_eq!(
            &buf[..n],
            b"LC_COLLATE=C;LC_CTYPE=C;LC_MONETARY=C;LC_NUMERIC=English_United States.1252;LC_TIME=C\0"
        );
    }
}
