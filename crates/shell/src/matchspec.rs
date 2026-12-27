//! `PathMatchSpecW` (D740 item 4): DOS wildcards, `*` and `?`, matched
//! without regard to case, against a list of patterns separated by `;`.

fn fold(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

use crate::text::Text;

/// Whether `name` (`n_len` units) matches the pattern `spec[ps..pe]`.
fn matches(name: &(impl Text + ?Sized), n_len: usize, spec: &(impl Text + ?Sized), ps: usize, pe: usize) -> bool {
    // Iterative glob with one backtrack point (the last `*`).
    let (mut n, mut p) = (0usize, ps);
    let mut star: Option<(usize, usize)> = None;
    while n < n_len {
        if p < pe && (spec.at(p) == u16::from(b'?') || fold(spec.at(p)) == fold(name.at(n))) {
            n += 1;
            p += 1;
        } else if p < pe && spec.at(p) == u16::from(b'*') {
            star = Some((p, n));
            p += 1;
        } else if let Some((sp, sn)) = star {
            p = sp + 1;
            n = sn + 1;
            star = Some((sp, sn + 1));
        } else {
            return false;
        }
    }
    (p..pe).all(|i| spec.at(i) == u16::from(b'*'))
}

/// `PathMatchSpecW(pszFile, pszSpec)`: whether `name` matches one of the
/// `;`-separated patterns of `spec`, each with its leading spaces skipped
/// (inferred); `*.*` matches every name, a dot or none (inferred: the DOS
/// convention); an empty pattern matches nothing (inferred).
pub fn path_match_spec(name: &(impl Text + ?Sized), spec: &(impl Text + ?Sized)) -> bool {
    match_spec(name, spec, PMSF_MULTIPLE)
}

/// `PathMatchSpecEx`'s flags. `PMSF_NORMAL` is 0.
pub const PMSF_MULTIPLE: u32 = 1;
pub const PMSF_DONT_STRIP_SPACES: u32 = 0x1_0000;

/// [`path_match_spec`] by `PathMatchSpecEx`'s flags (D1324): one pattern, in
/// which `;` is a character like others, or a list, and leading spaces
/// ignored or not.
pub fn match_spec(name: &(impl Text + ?Sized), spec: &(impl Text + ?Sized), flags: u32) -> bool {
    let n_len = name.len();
    let s_len = spec.len();
    let mut start = 0usize;
    while start <= s_len {
        let split = |&i: &usize| flags & PMSF_MULTIPLE != 0 && spec.at(i) == u16::from(b';');
        let end = (start..s_len).find(split).unwrap_or(s_len);
        let mut ps = start;
        while flags & PMSF_DONT_STRIP_SPACES == 0 && ps < end && spec.at(ps) == u16::from(b' ') {
            ps += 1;
        }
        let star_dot_star = end - ps == 3
            && spec.at(ps) == u16::from(b'*')
            && spec.at(ps + 1) == u16::from(b'.')
            && spec.at(ps + 2) == u16::from(b'*');
        if ps < end && (star_dot_star || matches(name, n_len, spec, ps, end)) {
            return true;
        }
        start = end + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    fn m(name: &str, spec: &str) -> bool {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        path_match_spec(&w(name)[..], &w(spec)[..])
    }

    #[test]
    fn wildcards_and_lists() {
        assert!(m("readme.TXT", "*.txt"));
        assert!(!m("readme.txt", "*.doc"));
        assert!(m("readme.txt", "*.doc; *.txt"));
        assert!(m("a", "?"));
        assert!(!m("ab", "?"));
        assert!(m("makefile", "*.*"));
        assert!(m("x.tar.gz", "*.gz"));
        assert!(m("abcabd", "a*d"));
        assert!(!m("abcabe", "a*d"));
        assert!(m("", "*"));
        assert!(!m("x", ""));
        assert!(!m("x", ";"));
    }

    #[test]
    fn flags() {
        let m = |name: &str, spec: &str, flags| {
            let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
            match_spec(&w(name)[..], &w(spec)[..], flags)
        };
        assert!(m("a;b", "a;?", 0) && !m("a", "a;b", 0) && m("b", "a; b", PMSF_MULTIPLE));
        assert!(m("a", "  a", 0) && !m("a", " a", PMSF_DONT_STRIP_SPACES));
        assert!(!m("b", "a; b", PMSF_MULTIPLE | PMSF_DONT_STRIP_SPACES));
    }
}
