//! `RtlIsNameInExpression` (and the broker's `NtQueryDirectoryFile`
//! filter): file name expressions with the NT wildcards.
//!
//! - `*` matches zero or more characters, `?` exactly one.
//! - `<` (`DOS_STAR`) matches zero or more characters, but not the name's
//!   last `.`.
//! - `>` (`DOS_QM`) matches one character, or nothing at a `.` or at the
//!   end of the name.
//! - `"` (`DOS_DOT`) matches a `.`, or nothing at the end of the name.
//!
//! Matching is a dynamic program over (expression, name) positions, so it
//! takes bounded time on any input; no recursion.

use crate::case::upcase;

pub const DOS_STAR: u16 = b'<' as u16;
pub const DOS_QM: u16 = b'>' as u16;
pub const DOS_DOT: u16 = b'"' as u16;
const STAR: u16 = b'*' as u16;
const QM: u16 = b'?' as u16;
const DOT: u16 = b'.' as u16;

/// Longest expression or name handled: a file name component.
pub const MAX_LEN: usize = 512;

/// Does `expr` contain a wildcard (`RtlDoesNameContainWildCards`)?
pub fn has_wildcards(expr: &[u16]) -> bool {
    expr.iter().any(|&c| matches!(c, STAR | QM | DOS_STAR | DOS_QM | DOS_DOT))
}

/// Does `name` match `expr`? With `ignore_case`, both are compared
/// upcased. Longer inputs than [`MAX_LEN`] never match.
pub fn matches(expr: &[u16], name: &[u16], ignore_case: bool) -> bool {
    let (e, n) = (expr.len(), name.len());
    if e > MAX_LEN || n > MAX_LEN {
        return false;
    }
    let eq = |a: u16, b: u16| if ignore_case { upcase(a) == upcase(b) } else { a == b };
    let last_dot = name.iter().rposition(|&c| c == DOT);
    // can[j]: expr[i..] matches name[j..], computed for i from e down to 0.
    let mut next = [false; MAX_LEN + 1];
    let mut cur = [false; MAX_LEN + 1];
    next[n] = true;
    for i in (0..e).rev() {
        for j in (0..=n).rev() {
            let c = expr[i];
            let here = j < n;
            cur[j] = match c {
                STAR => next[j] || (here && cur[j + 1]),
                QM => here && next[j + 1],
                DOS_STAR => next[j] || (here && Some(j) != last_dot && cur[j + 1]),
                DOS_QM => {
                    if here && name[j] != DOT {
                        next[j + 1]
                    } else {
                        next[j]
                    }
                }
                DOS_DOT => {
                    if here && name[j] == DOT {
                        next[j + 1]
                    } else {
                        !here && next[j]
                    }
                }
                _ => here && eq(c, name[j]) && next[j + 1],
            };
        }
        next[..=n].copy_from_slice(&cur[..=n]);
    }
    next[0]
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn m(e: &str, n: &str) -> bool {
        let (e, n): (Vec<u16>, Vec<u16>) = (e.encode_utf16().collect(), n.encode_utf16().collect());
        matches(&e, &n, true)
    }

    #[test]
    fn plain_wildcards() {
        assert!(m("*", "anything.txt"));
        assert!(m("*", ""));
        assert!(m("*.txt", "a.txt"));
        assert!(!m("*.txt", "a.txt.bak"));
        assert!(m("A?C", "abc"));
        assert!(!m("a?c", "ac"));
        assert!(m("a*b*c", "aXXbYYc"));
        assert!(!m("a*b*c", "aXXbYY"));
        assert!(m("ABC.TXT", "abc.txt"), "case-insensitive");
        let (e, n): (Vec<u16>, Vec<u16>) = ("ABC".encode_utf16().collect(), "abc".encode_utf16().collect());
        assert!(!matches(&e, &n, false), "case-sensitive");
        assert!(has_wildcards(&"a<b".encode_utf16().collect::<Vec<_>>()));
        assert!(!has_wildcards(&"a.b".encode_utf16().collect::<Vec<_>>()));
    }

    #[test]
    fn dos_wildcards() {
        // `*.*` as FindFirstFile translates it: `<"*` (DOS_STAR, DOS_DOT, *).
        assert!(m("<\"*", "readme"));
        assert!(m("<\"*", "a.b.c"));
        // `<` stops at the last dot.
        assert!(m("<.txt", "a.b.txt"));
        assert!(!m("<", "a.b"), "DOS_STAR cannot swallow the last dot");
        assert!(m("<", "abc"));
        // `?.txt` as `>.txt`... and `a??` as `a>>`: shorter names match.
        assert!(m("a>>", "a"));
        assert!(m("a>>", "ab"));
        assert!(m("a>>", "abc"));
        assert!(!m("a>>", "abcd"));
        assert!(m("a>>.txt", "a.txt"));
        assert!(m("a\"", "a"), "DOS_DOT matches nothing at the end");
        assert!(m("a\"", "a."));
        assert!(!m("a\"b", "ab"));
    }

    #[test]
    fn bounded() {
        let long: Vec<u16> = core::iter::repeat_n(b'a' as u16, MAX_LEN + 1).collect();
        assert!(!matches(&[STAR], &long, true));
        let stars: Vec<u16> = core::iter::repeat_n(STAR, MAX_LEN).collect();
        let name: Vec<u16> = core::iter::repeat_n(b'a' as u16, MAX_LEN).collect();
        assert!(matches(&stars, &name, true));
    }
}
