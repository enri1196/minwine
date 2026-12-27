//! MS-DOS 8.3 file names (`RtlIsNameLegalDOS8Dot3`, `RtlGenerate8dot3Name`)
//! and NetBIOS computer names (`RtlDnsHostNameToComputerName`) (D1277).
//!
//! The rules are Learn's (ntifs.h, winbase.h `DnsHostnameToComputerName`,
//! "Naming Files, Paths, and Namespaces"); the names a repeated call gives
//! and their check digits are those of native run 51923981536 (D1400).

use nt_types::NtStatus;

use crate::case::upcase;
use crate::cp437;
use crate::field;
use crate::mem::{At, Memory};

/// The longest short name: eight characters, a period and three more.
pub const SHORT: usize = 12;

/// The units Learn's naming rules reserve in every file name.
fn reserved(c: u16) -> bool {
    c < 0x20 || matches!(u8::try_from(c), Ok(b'<' | b'>' | b':' | b'"' | b'/' | b'\\' | b'|' | b'?' | b'*'))
}

/// The units a long name may hold and a short name may not: Learn has
/// `RtlGenerate8dot3Name` write an underscore for each (with the colon).
fn long_only(c: u16) -> bool {
    matches!(u8::try_from(c), Ok(b':' | b';' | b',' | b'+' | b'=' | b'[' | b']'))
}

/// A legal short name in the OEM code page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Legal {
    bytes: [u8; SHORT],
    len: usize,
    /// The name holds spaces.
    pub spaces: bool,
}

impl Legal {
    pub fn oem(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// `RtlIsNameLegalDOS8Dot3`: the upper-case OEM form of `name` when it is a
/// legal 8.3 name. One to eight characters, then optionally a period and one
/// to three more; no part ends with a space, but one may begin with
/// it (native run 51923981536, D1400); `.` and `..` are legal.
pub fn legal(name: impl Iterator<Item = u16>) -> Option<Legal> {
    let mut out = Legal { bytes: [0; SHORT], len: 0, spaces: false };
    for c in name {
        let bad = reserved(c) || long_only(c);
        let b = cp437::from_unicode(upcase(c)).filter(|_| !bad)?;
        *out.bytes.get_mut(out.len)? = b;
        out.len += 1;
        out.spaces |= b == b' ';
    }
    let name = out.oem();
    if matches!(name, b"" | b"." | b"..") {
        return Some(out);
    }
    let (base, ext) = match name.iter().position(|&b| b == b'.') {
        Some(i) => (&name[..i], Some(&name[i + 1..])),
        None => (name, None),
    };
    let fits = |part: &[u8], most: usize| (1..=most).contains(&part.len()) && !part.contains(&b'.');
    let ends = |part: &[u8]| part.last() == Some(&b' ');
    let ok = fits(base, 8) && !ends(base) && ext.is_none_or(|e| fits(e, 3) && !ends(e));
    ok.then_some(out)
}

/// `GENERATE_NAME_CONTEXT`: what a caller keeps, zeroed at first, between
/// the calls for one long name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Context {
    pub checksum: u16,
    pub checksum_inserted: u8,
    pub name_length: u8,
    pub name: [u16; 8],
    pub extension_length: u32,
    pub extension: [u16; 4],
    pub last_index: u32,
}

const _: () = assert!(size_of::<Context>() == 36);

impl Context {
    /// The caller's structure at `at`.
    pub fn load(m: &impl Memory, at: u64) -> Context {
        let units = |at: At<[u16; 8]>, i: usize| m.get(At::<u16>::new(at.addr()).add(i as u64));
        Context {
            checksum: m.get(field!(at, Context, checksum)),
            checksum_inserted: m.get(field!(at, Context, checksum_inserted)),
            name_length: m.get(field!(at, Context, name_length)),
            name: core::array::from_fn(|i| units(field!(at, Context, name), i)),
            extension_length: m.get(field!(at, Context, extension_length)),
            extension: core::array::from_fn(|i| units(At::new(field!(at, Context, extension).addr()), i)),
            last_index: m.get(field!(at, Context, last_index)),
        }
    }

    pub fn store(&self, m: &mut impl Memory, at: u64) {
        m.set(field!(at, Context, checksum), self.checksum);
        m.set(field!(at, Context, checksum_inserted), self.checksum_inserted);
        m.set(field!(at, Context, name_length), self.name_length);
        m.set(field!(at, Context, extension_length), self.extension_length);
        m.set(field!(at, Context, last_index), self.last_index);
        for (i, &u) in self.name.iter().enumerate() {
            m.set(At::<u16>::new(field!(at, Context, name).addr()).add(i as u64), u);
        }
        for (i, &u) in self.extension.iter().enumerate() {
            m.set(At::<u16>::new(field!(at, Context, extension).addr()).add(i as u64), u);
        }
    }
}

/// The retries after which Learn has the function give up.
const RETRIES: u32 = 1_000_000;

const DOT: u16 = b'.' as u16;
const TILDE: u16 = b'~' as u16;

/// The short name's unit for `c` of the long name, if it has one.
fn short_unit(c: u16, extended: bool) -> Option<u16> {
    if long_only(c) {
        return Some(b'_'.into());
    }
    let c = upcase(c);
    let kept =
        c != DOT && c > 0x20 && !reserved(c) && if extended { cp437::from_unicode(c).is_some() } else { c < 0x7F };
    kept.then_some(c)
}

/// The first `N` short units of `part`, and how many there are in all.
fn squeeze<const N: usize>(part: &[u16], extended: bool) -> ([u16; N], usize) {
    let mut out = [0; N];
    let mut n = 0;
    for c in part.iter().filter_map(|&c| short_unit(c, extended)) {
        if let Some(o) = out.get_mut(n) {
            *o = c;
        }
        n += 1;
    }
    (out, n)
}

/// The check digits of a long name, as run 51923981536 gives them for nine
/// names (D1400): a hash of all its units, multiplied and reduced. The first
/// digit is the lowest four bits.
fn checksum(long: &[u16]) -> u16 {
    let h = long.iter().fold(0u16, |h, &c| h.wrapping_mul(0x25).wrapping_add(c));
    let h = i32::from(h).wrapping_mul(314_159_269).unsigned_abs();
    h.wrapping_sub(((u64::from(h) * 1_152_921_497) >> 60) as u32 * 1_000_000_007) as u16
}

/// `RtlGenerate8dot3Name`: the next short name for `long`. The first calls
/// give the first six characters with `~1` to `~4`, the later ones two
/// characters and the name's four check digits; a digit more in the number is
/// a character less before it. An extension of more than three characters
/// keeps two and gets a `~` (D1400).
pub fn generate(long: &[u16], extended: bool, state: &mut Context) -> Result<([u16; SHORT], usize), NtStatus> {
    if state.last_index == 0 {
        let sum = checksum(long);
        let start = long.iter().position(|&c| c != DOT).unwrap_or(long.len());
        let long = &long[start..];
        let dot = long.iter().rposition(|&c| c == DOT);
        let (base, extension) = (&long[..dot.unwrap_or(long.len())], &long[dot.map_or(long.len(), |i| i + 1)..]);
        let (name, n) = squeeze::<6>(base, extended);
        let (mut ext, e) = squeeze::<3>(extension, extended);
        if e > 3 {
            ext[2] = TILDE;
        }
        let (n, e) = (n.min(6), e.min(3));
        *state = Context { checksum: sum, name_length: n as u8, extension_length: e as u32, ..Context::default() };
        state.name[..n].copy_from_slice(&name[..n]);
        state.extension[..e].copy_from_slice(&ext[..e]);
        if n <= 2 {
            insert_checksum(state);
        }
    }
    if state.last_index >= RETRIES {
        return Err(NtStatus::FILE_SYSTEM_LIMITATION);
    }
    state.last_index += 1;
    if state.checksum_inserted == 0 && state.last_index > 4 {
        insert_checksum(state);
        state.last_index = 1;
    }
    let mut digits = [0u8; 64];
    let digits = crate::number::format(state.last_index.into(), 10, &mut digits)?;
    let mut out = [0; SHORT];
    let base = (usize::from(state.name_length) + 1).saturating_sub(digits.len()).min(7 - digits.len());
    let tail = core::iter::once(TILDE).chain(digits.iter().map(|&d| d.into()));
    let ext = &state.extension[..(state.extension_length as usize).min(3)];
    let dot = (!ext.is_empty()).then_some(DOT);
    let mut n = 0;
    for u in state.name[..base].iter().copied().chain(tail).chain(dot).chain(ext.iter().copied()) {
        out[n] = u;
        n += 1;
    }
    Ok((out, n))
}

/// Two characters of the name and the four digits of its checksum.
fn insert_checksum(state: &mut Context) {
    let n = usize::from(state.name_length).min(2);
    for k in 0..4 {
        let digit = (state.checksum >> (4 * k)) & 15;
        state.name[n + k] = char::from_digit(digit.into(), 16).map_or(0, |c| c.to_ascii_uppercase() as u16);
    }
    state.name_length = n as u8 + 4;
    state.checksum_inserted = 1;
}

/// `MAX_COMPUTERNAME_LENGTH`.
pub const COMPUTER_NAME: usize = 15;

/// `RtlDnsHostNameToComputerName`: the leftmost label of `host`, cut to 15
/// OEM characters, in upper case where that has an OEM form. `None` when a
/// character has no OEM form or the label is empty: Learn's "not a valid,
/// translatable name". Spaces and punctuation are taken (D1416, seen of
/// kernel32's `DnsHostnameToComputerName`); a control character is not
/// *(inferred)*.
pub fn computer_name(host: impl Iterator<Item = u16>) -> Option<([u16; COMPUTER_NAME], usize)> {
    let mut out = [0; COMPUTER_NAME];
    let mut n = 0;
    for c in host.take_while(|&c| c != DOT).take(COMPUTER_NAME) {
        out[n] = [upcase(c), c].into_iter().find(|&c| cp437::from_unicode(c).is_some_and(|b| b >= b' '))?;
        n += 1;
    }
    (n != 0).then_some((out, n))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::collections::BTreeSet;
    use std::string::String;
    use std::vec::Vec;

    use super::*;
    use crate::mem::testing::Fake;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn legal_names() {
        for (name, oem) in [
            ("report.txt", &b"REPORT.TXT"[..]),
            ("abcdefgh.xyz", b"ABCDEFGH.XYZ"),
            ("a", b"A"),
            (".", b"."),
            ("..", b".."),
            ("", b""),
            ("été.c", b"\x90T\x90.C"),
            // Native run 51923981536 (D1400).
            (" a", b" A"),
        ] {
            let l = legal(w(name).into_iter()).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((l.oem(), l.spaces), (oem, name.contains(' ')), "{name}");
        }
        assert!(legal(w("a b.c").into_iter()).unwrap().spaces);
        for name in [
            "abcdefghi",
            "a.wxyz",
            "a.",
            ".a",
            "a.b.c",
            "...",
            "a ",
            "a .b",
            "a.b ",
            "a+b",
            "a:b",
            "a?b",
            "a\tb",
            "a[b",
            "a/b",
            "日本.a",
            "abcdefgh.xyzw",
        ] {
            assert_eq!(legal(w(name).into_iter()), None, "{name}");
        }
    }

    fn names(long: &str, extended: bool, count: usize) -> Vec<String> {
        let mut state = Context::default();
        (0..count)
            .map(|_| {
                let (s, n) = generate(&w(long), extended, &mut state).unwrap();
                String::from_utf16(&s[..n]).unwrap()
            })
            .collect()
    }

    #[test]
    fn generated_names() {
        assert_eq!(
            names("A long file name.text", false, 4),
            ["ALONGF~1.TE~", "ALONGF~2.TE~", "ALONGF~3.TE~", "ALONGF~4.TE~"]
        );
        // Native run 51923981536's (D1400).
        for (long, fifth, fourteenth) in [
            ("Long name of a file.text", "LO2316~1.TE~", "LO231~10.TE~"),
            ("Another long name.text", "AN26F2~1.TE~", "AN26F~10.TE~"),
            ("a.b.c.data", "ABEC82~1.DA~", "ABEC8~10.DA~"),
            ("ab", "AB69D1~5", "AB69D~14"),
            ("[x]+y,z.c++", "_X4D0B~1.C__", "_X4D0~10.C__"),
            ("été sans fin.txt", "TS7E1B~1.TXT", "TS7E1~10.TXT"),
            ("...", "A535~5", "A53~14"),
            (".profile", "PREA01~1", "PREA0~10"),
            ("nine45678", "NI9449~1", "NI944~10"),
        ] {
            let all = names(long, false, 14);
            assert_eq!((all[4].as_str(), all[13].as_str()), (fifth, fourteenth), "{long}");
        }
        assert_eq!(names("..profile", false, 1), ["PROFIL~1"]);
        assert_eq!(names("a;b,c+d=e[f]", false, 1), ["A_B_C_~1"]);
        assert_eq!(names("été.tar.gz", true, 1), ["ÉTÉTAR~1.GZ"]);
        assert!(names("été.tar.gz", false, 1)[0].starts_with("TTAR~1"));
        assert!(names("日本語", true, 1)[0].ends_with("~1"));
    }

    #[test]
    fn repeated_calls_give_new_legal_names_until_the_limit() {
        let mut state = Context::default();
        let mut seen = BTreeSet::new();
        let long = w("the same long name.extension");
        for _ in 0..RETRIES + 4 {
            let (s, n) = generate(&long, false, &mut state).unwrap();
            assert!(legal(s[..n].iter().copied()).is_some());
            assert!(seen.insert(s));
        }
        assert_eq!(generate(&long, false, &mut state), Err(NtStatus::FILE_SYSTEM_LIMITATION));
        // A context the caller filled with something else is only odd input.
        state = Context { name_length: 255, extension_length: u32::MAX, last_index: 9, ..Context::default() };
        assert!(generate(&long, false, &mut state).is_ok());
    }

    #[test]
    fn contexts_live_in_the_callers_memory() {
        let mut m = Fake::<u32>::default();
        let at = m.alloc(36);
        m.fill(at, 36, 0);
        let mut state = Context::load(&m, at);
        generate(&w("a longer name.text"), false, &mut state).unwrap();
        state.store(&mut m, at);
        assert_eq!((Context::load(&m, at), state.last_index), (state, 1));
    }

    #[test]
    fn computer_names() {
        let of = |s: &str| computer_name(w(s).into_iter()).map(|(u, n)| String::from_utf16(&u[..n]).unwrap());
        assert_eq!(of("lathe.example.com").as_deref(), Some("LATHE"));
        assert_eq!(of("a-very-long-host-name").as_deref(), Some("A-VERY-LONG-HOS"));
        assert_eq!(of("é").as_deref(), Some("É"));
        // Native run 52106714478's.
        for (host, name) in [
            ("abc.", "ABC"),
            ("x y", "X Y"),
            (" abc", " ABC"),
            ("abc ", "ABC "),
            ("a*b", "A*B"),
            ("a:b", "A:B"),
            ("-", "-"),
            ("ä", "Ä"),
            ("ß", "ß"),
            ("α", "α"),
        ] {
            assert_eq!(of(host).as_deref(), Some(name), "{host}");
        }
        for bad in ["", ".", ".example.com", "日本", "あ", "a\tb"] {
            assert_eq!(of(bad), None, "{bad}");
        }
    }
}
