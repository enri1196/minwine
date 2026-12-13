//! The naming rules of atom tables (M11, D862), shared by the host's tables
//! (`nt_layer::atoms`) and kernel32's atom functions.
//!
//! From Learn ("About Atom Tables", `AddAtomW`, `GetAtomNameW`): integer
//! atoms are 0x0001 to 0xBFFF and need no table; string atoms are 0xC000 to
//! 0xFFFF; a string of the form `#1234` names the integer atom 1234, and
//! one whose value is 0 or at least 0xC000 is an error; strings that differ
//! only in case are one atom; a name has at most 255 characters; the name
//! of an integer atom is `#` and its decimal value. Inferred (not
//! observed): only `#` followed by decimal digits and nothing else is an
//! integer name (anything else after `#` is an ordinary string), and the
//! case comparison is `RtlUpcaseUnicodeChar`'s, unit by unit.

use crate::case::upcase;

/// The largest integer atom (`MAXINTATOM - 1`).
pub const MAX_INTEGER: u16 = 0xBFFF;
/// The first string atom (`MAXINTATOM`).
pub const FIRST_STRING: u16 = 0xC000;
/// The most characters a string atom's name has.
pub const MAX_NAME: usize = 255;
/// The units of the longest integer atom name, `#49151`.
pub const INTEGER_NAME_UNITS: usize = 6;

/// What a name string stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name<'a> {
    /// `#` and a decimal value in 1 to 0xBFFF: that integer atom.
    Integer(u16),
    /// `#` and a decimal value of 0 or at least 0xC000: no atom.
    BadInteger,
    /// Any other string: a string atom's name.
    String(&'a [u16]),
}

/// Is `atom` an integer atom (0x0001 to 0xBFFF)?
pub fn is_integer(atom: u16) -> bool {
    (1..=MAX_INTEGER).contains(&atom)
}

/// What `units` (without its NUL) names.
pub fn classify(units: &[u16]) -> Name<'_> {
    let Some((&first, digits)) = units.split_first() else { return Name::String(units) };
    if first != u16::from(b'#') || digits.is_empty() || !digits.iter().all(|&c| (0x30..=0x39).contains(&c)) {
        return Name::String(units);
    }
    let value = digits.iter().fold(0u32, |v, &c| v.saturating_mul(10).saturating_add(u32::from(c - 0x30)));
    match u16::try_from(value) {
        Ok(v) if is_integer(v) => Name::Integer(v),
        _ => Name::BadInteger,
    }
}

/// Are `a` and `b` the same name, case aside?
pub fn same(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| upcase(x) == upcase(y))
}

/// The name of integer atom `atom` (`#` and its decimal value) into `out`;
/// how many units.
pub fn integer_name(atom: u16, out: &mut [u16; INTEGER_NAME_UNITS]) -> usize {
    out[0] = u16::from(b'#');
    let mut digits = [0u16; 5];
    let (mut v, mut n) = (atom, 0);
    loop {
        digits[n] = 0x30 + v % 10;
        n += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    for i in 0..n {
        out[1 + i] = digits[n - 1 - i];
    }
    1 + n
}

/// `GetAtomName`'s copy of `name` into a buffer of `size` elements (UTF-16
/// units, or bytes for the ANSI form): at most `size - 1` and a NUL
/// (truncation inferred), through `put(index, element)`. How many were
/// copied, without the NUL; `None` for a size of 0.
pub fn copy_name<T: Copy + From<u8>>(name: &[T], size: usize, mut put: impl FnMut(usize, T)) -> Option<usize> {
    let n = name.len().min(size.checked_sub(1)?);
    for (i, &c) in name[..n].iter().enumerate() {
        put(i, c);
    }
    put(n, T::from(0));
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> [u16; 16] {
        let mut b = [0u16; 16];
        for (d, c) in b.iter_mut().zip(s.encode_utf16()) {
            *d = c;
        }
        b
    }

    fn name(s: &str) -> Name<'static> {
        let b = w(s);
        let n = s.len();
        match classify(&b[..n]) {
            Name::String(_) => Name::String(&[]),
            Name::Integer(v) => Name::Integer(v),
            Name::BadInteger => Name::BadInteger,
        }
    }

    #[test]
    fn hash_names_are_integer_atoms() {
        // Learn's example: "#1234" is 0x04D2.
        assert_eq!(name("#1234"), Name::Integer(0x04D2));
        assert_eq!(name("#1"), Name::Integer(1));
        assert_eq!(name("#49151"), Name::Integer(0xBFFF));
        assert_eq!(name("#0001"), Name::Integer(1));
        // 0 and 0xC000 or more are errors (Learn).
        assert_eq!(name("#0"), Name::BadInteger);
        assert_eq!(name("#49152"), Name::BadInteger);
        assert_eq!(name("#65536"), Name::BadInteger);
        assert_eq!(name("#99999999999999"), Name::BadInteger);
        // Anything else is a string (inferred).
        assert_eq!(name("#"), Name::String(&[]));
        assert_eq!(name("#12a"), Name::String(&[]));
        assert_eq!(name("#-1"), Name::String(&[]));
        assert_eq!(name("1234"), Name::String(&[]));
        assert_eq!(name(""), Name::String(&[]));
    }

    #[test]
    fn names_compare_without_case() {
        let (a, b, c) = (w("MfcAtom"), w("MFCATOM"), w("MfcAtom2"));
        assert!(same(&a[..7], &b[..7]));
        assert!(!same(&a[..7], &c[..8]));
        assert!(same(&[0xE9], &[0xC9]), "Unicode case, not only ASCII");
    }

    #[test]
    fn integer_atoms_are_named_with_a_hash() {
        let mut out = [0u16; INTEGER_NAME_UNITS];
        let n = integer_name(1234, &mut out);
        assert_eq!(&out[..n], &w("#1234")[..5]);
        let n = integer_name(0xBFFF, &mut out);
        assert_eq!(&out[..n], &w("#49151")[..6]);
        let n = integer_name(7, &mut out);
        assert_eq!(&out[..n], &w("#7")[..2]);
        assert!(is_integer(1) && is_integer(0xBFFF) && !is_integer(0) && !is_integer(0xC000));
    }

    #[test]
    fn names_are_copied_with_a_nul_and_cut_to_the_buffer() {
        let s = w("abcdef");
        let mut b = [0xFFFFu16; 8];
        assert_eq!(copy_name(&s[..6], 8, |i, c| b[i] = c), Some(6));
        assert_eq!(&b[..7], &[97, 98, 99, 100, 101, 102, 0]);
        let mut b = [0xFFFFu16; 8];
        assert_eq!(copy_name(&s[..6], 4, |i, c| b[i] = c), Some(3));
        assert_eq!(&b[..5], &[97, 98, 99, 0, 0xFFFF]);
        assert_eq!(copy_name(&s[..6], 1, |i, c| b[i] = c), Some(0));
        assert_eq!(b[0], 0);
        assert_eq!(copy_name(&s[..6], 0, |_, _| panic!("nothing written")), None);
    }
}
