//! D107's locale names, categories and formatting values (D177).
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
            b"" | b".1252" => Some(Self::Ansi),
            b".UTF-8" | b".UTF8" | b".utf8" => Some(Self::Utf8),
            _ => None,
        }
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
            for (i, prefix) in [b"LC_COLLATE=".as_slice(), b"LC_CTYPE=", b"LC_MONETARY=", b"LC_NUMERIC=", b"LC_TIME="]
                .iter()
                .enumerate()
            {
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
/// x64 Windows public layout, including the Windows 7+ wide tail in msvcrt.
#[derive(Debug)]
#[repr(C)]
pub struct Lconv {
    pub narrow: [u64; 10],
    pub chars: [u8; 8],
    pub wide: [u64; 8],
}
/// String indices shared by narrow and wide lconv fields.
pub const C_STRINGS: [usize; 10] = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
pub const US_STRINGS: [usize; 10] = [1, 2, 3, 4, 5, 1, 2, 3, 0, 6];
pub const WIDE_FIELDS: [usize; 8] = [0, 1, 3, 4, 5, 6, 8, 9];
pub const NARROW: [&[u8]; 7] = [b"\0", b".\0", b",\0", b"\x03\0", b"USD \0", b"$\0", b"-\0"];
pub const WIDE: [&[u16]; 7] = [&[0], &[46, 0], &[44, 0], &[3, 0], &[85, 83, 68, 32, 0], &[36, 0], &[45, 0]];
pub fn conventions(state: State, unsigned_char: bool) -> ([usize; 10], [u8; 8]) {
    let mut strings = if state.get(3) == Locale::C { C_STRINGS } else { US_STRINGS };
    let numeric = if state.get(4) == Locale::C { C_STRINGS } else { US_STRINGS };
    strings[..3].copy_from_slice(&numeric[..3]);
    let chars =
        if state.get(3) == Locale::C { [if unsigned_char { 255 } else { 127 }; 8] } else { [2, 2, 1, 0, 1, 0, 3, 0] };
    (strings, chars)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepted_names_only() {
        for (name, expected) in [
            (b"C".as_slice(), Locale::C),
            (b"", Locale::Ansi),
            (b".1252", Locale::Ansi),
            (b".UTF-8", Locale::Utf8),
            (b".UTF8", Locale::Utf8),
            (b".utf8", Locale::Utf8),
        ] {
            assert_eq!(Locale::lookup(name), Some(expected));
        }
        for name in [b"en-US".as_slice(), b"POSIX", b".utf-8", b".65001", b"French", b"c"] {
            assert_eq!(Locale::lookup(name), None);
        }
    }
    #[test]
    fn independent_categories_and_layout() {
        assert_eq!(core::mem::size_of::<Lconv>(), 152);
        assert_eq!(core::mem::align_of::<Lconv>(), 8);
        assert_eq!(core::mem::offset_of!(Lconv, chars), 80);
        assert_eq!(core::mem::offset_of!(Lconv, wide), 88);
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
