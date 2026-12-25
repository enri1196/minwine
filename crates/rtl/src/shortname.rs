//! MS-DOS 8.3 file names (`RtlIsNameLegalDOS8Dot3`, `RtlGenerate8dot3Name`)
//! and NetBIOS computer names (`RtlDnsHostNameToComputerName`) (D1277).
//!
//! The rules are Learn's (ntifs.h, winbase.h `DnsHostnameToComputerName`,
//! "Naming Files, Paths, and Namespaces"). Marked *(inferred)* below: the
//! order of the names a repeated call gives, their check digits, and what a
//! name without a usable character becomes; Learn leaves them open.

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
/// to three more; no part begins or ends with a space at the name's edges or
/// before the period; `.` and `..` are legal.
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
    let edge = |part: &[u8]| part.first() == Some(&b' ') || part.last() == Some(&b' ');
    let (base, ext) = match name.iter().position(|&b| b == b'.') {
        Some(i) => (&name[..i], Some(&name[i + 1..])),
        None => (name, None),
    };
    let fits = |part: &[u8], most: usize| (1..=most).contains(&part.len()) && !part.contains(&b'.');
    let ok = fits(base, 8) && !edge(base) && ext.is_none_or(|e| fits(e, 3) && e.last() != Some(&b' '));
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

/// The first `N` short units of `part`, and how many there are.
fn squeeze<const N: usize>(part: &[u16], extended: bool) -> ([u16; N], usize) {
    let mut out = [0; N];
    let mut n = 0;
    for c in part.iter().filter_map(|&c| short_unit(c, extended)).take(N) {
        out[n] = c;
        n += 1;
    }
    (out, n)
}

/// `RtlGenerate8dot3Name`: the next short name for `long`. The first calls
/// give the first six characters with `~1` to `~4`, the later ones two
/// characters and the name's four check digits, so that they stay distinct
/// from other names' *(inferred)*.
pub fn generate(long: &[u16], extended: bool, state: &mut Context) -> Result<([u16; SHORT], usize), NtStatus> {
    if state.last_index == 0 {
        let start = long.iter().position(|&c| c != DOT).unwrap_or(long.len());
        let long = &long[start..];
        let dot = long.iter().rposition(|&c| c == DOT);
        let (base, extension) = (&long[..dot.unwrap_or(long.len())], &long[dot.map_or(long.len(), |i| i + 1)..]);
        let (name, n) = squeeze::<6>(base, extended);
        let (ext, e) = squeeze::<3>(extension, extended);
        *state = Context { name_length: n as u8, extension_length: e as u32, ..Context::default() };
        state.name[..n].copy_from_slice(&name[..n]);
        state.extension[..e].copy_from_slice(&ext[..e]);
        state.checksum = long.iter().fold(0, |s: u16, &c| s.rotate_left(5).wrapping_add(c));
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
    let base = usize::from(state.name_length).min(7 - digits.len());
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
        let digit = (state.checksum >> (12 - 4 * k)) & 15;
        state.name[n + k] = char::from_digit(digit.into(), 16).map_or(0, |c| c.to_ascii_uppercase() as u16);
    }
    state.name_length = n as u8 + 4;
    state.checksum_inserted = 1;
}

/// `MAX_COMPUTERNAME_LENGTH`.
pub const COMPUTER_NAME: usize = 15;

/// `RtlDnsHostNameToComputerName`: the leftmost label of `host`, cut to 15
/// OEM characters, in upper case *(inferred: NetBIOS names are)*. `None`
/// when a character has no OEM form or the label is empty: Learn's "not a
/// valid, translatable name".
pub fn computer_name(host: impl Iterator<Item = u16>) -> Option<([u16; COMPUTER_NAME], usize)> {
    let mut out = [0; COMPUTER_NAME];
    let mut n = 0;
    for c in host.take_while(|&c| c != DOT).take(COMPUTER_NAME) {
        let c = upcase(c);
        cp437::from_unicode(c).filter(|&b| b > b' ')?;
        out[n] = c;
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
        ] {
            let l = legal(w(name).into_iter()).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((l.oem(), l.spaces), (oem, false), "{name}");
        }
        assert!(legal(w("a b.c").into_iter()).unwrap().spaces);
        for name in [
            "abcdefghi",
            "a.wxyz",
            "a.",
            ".a",
            "a.b.c",
            "...",
            " a",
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
            ["ALONGF~1.TEX", "ALONGF~2.TEX", "ALONGF~3.TEX", "ALONGF~4.TEX"]
        );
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
        for bad in ["", ".example.com", "日本", "a b"] {
            assert_eq!(of(bad), None, "{bad}");
        }
    }
}
