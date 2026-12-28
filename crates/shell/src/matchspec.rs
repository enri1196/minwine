//! `PathMatchSpec` (D740 item 4, D1467): DOS wildcards, `*` and `?`, matched
//! without regard to case, against a list of patterns separated by `;`.
//! [`path_match_spec`] and [`match_spec`] have the older rules, for comdlg32 and for
//! kernelbase's `PathMatchSpecEx`; shlwapi's function is [`path_match_by`].

fn fold(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

use crate::text::{NUL, Text};

const SEMICOLON: u16 = b';' as u16;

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

const STAR: u16 = b'*' as u16;
const ANY: u16 = b'?' as u16;
const DOT: u16 = b'.' as u16;
const SPACE: u16 = b' ' as u16;

fn is_wild(c: u16) -> bool {
    c == STAR || c == ANY
}

/// Is `spec[from..end]` the `*.*` that every name matches?
fn is_everything(spec: &(impl Text + ?Sized), from: usize, end: usize) -> bool {
    end.checked_sub(from) == Some(3) && [STAR, DOT, STAR].into_iter().enumerate().all(|(i, c)| spec.at(from + i) == c)
}

/// Whether the whole `name` matches `spec[from..end]`. A `*` that is not the
/// last one starts what follows it at a character of the name, never at its end,
/// and with a last `.*` after it takes the rest of the name, dot or not. With `strip` the
/// spaces behind a `*` are skipped, as those at the start of a pattern are.
fn glob(
    name: &(impl Text + ?Sized),
    spec: &(impl Text + ?Sized),
    from: usize,
    end: usize,
    strip: bool,
    fold: &impl Fn(u16) -> u16,
) -> bool {
    let (mut n, mut p) = (0, from);
    // What follows the last `*`, and where in the name it was tried.
    let mut star: Option<(usize, usize)> = None;
    loop {
        let c = name.at(n);
        let s = if p < end { Some(spec.at(p)) } else { None };
        match s {
            Some(STAR) if c != NUL => {
                if p + 1 == end || is_everything(spec, p, end) || is_everything(spec, p + 1, end) {
                    return true;
                }
                p += 1;
                while strip && p < end && spec.at(p) == SPACE {
                    p += 1;
                }
                star = Some((p, n));
                continue;
            }
            // Nothing is left of the name: a last `*` of the pattern is not missed,
            // nor is the space of a last `*. `.
            _ if c == NUL => {
                let before = |n, c| p >= from + n && spec.at(p - n) == c;
                let missed =
                    |s| (s == STAR && !before(1, STAR)) || (strip && s == SPACE && before(1, DOT) && before(2, STAR));
                return s.is_none_or(|s| p + 1 == end && missed(s));
            }
            Some(s) if s == ANY || s == c || fold(s) == fold(c) => (n, p) = (n + 1, p + 1),
            _ => {
                let Some((after, tried)) = star else { return false };
                (n, p) = (tried + 1, after);
                star = Some((after, n));
                if name.at(n) == NUL {
                    return false;
                }
            }
        }
    }
}

/// Whether `name` matches the pattern `spec[from..end]`. At the end of the name
/// a last `?` is not missed, nor are two wildcards with a dot between them.
fn matches_one(
    name: &(impl Text + ?Sized),
    spec: &(impl Text + ?Sized),
    from: usize,
    end: usize,
    strip: bool,
    fold: &impl Fn(u16) -> u16,
) -> bool {
    let wild = |back: usize| from + back <= end && is_wild(spec.at(end - back));
    let without = |back: usize| {
        let cut = end - back;
        (cut == from || spec.at(cut - 1) != STAR) && glob(name, spec, from, cut, strip, fold)
    };
    is_everything(spec, from, end)
        || glob(name, spec, from, end, strip, fold)
        || (wild(1) && spec.at(end - 1) == ANY && without(1))
        || (wild(1) && wild(3) && spec.at(end - 2) == DOT && without(3))
}

/// Whether `name` matches one of the `;`-separated patterns of `spec`, each with its
/// leading spaces skipped (inferred); `*.*` matches every name, a dot or none; an empty
/// pattern matches nothing (inferred).
pub fn path_match_spec(name: &(impl Text + ?Sized), spec: &(impl Text + ?Sized)) -> bool {
    match_spec(name, spec, PMSF_MULTIPLE)
}

/// `PathMatchSpecEx`: whether `name` matches the pattern `spec`, an empty one matching the
/// empty name alone. With [`PMSF_MULTIPLE`] it matches one of the `;`-separated patterns, an
/// empty list matching every name; without it a `;` is a character like others. Spaces at
/// the start and behind a `*` are skipped but with [`PMSF_DONT_STRIP_SPACES`]; other flags say
/// nothing. `PathMatchSpec` is the one with `PMSF_MULTIPLE`. These rules give every answer of
/// runs 52351796023, 52354630882, 52358195642 and 52373578846 (D1467); `fold` makes the cases
/// of a letter one.
pub fn path_match_by(
    name: &(impl Text + ?Sized),
    spec: &(impl Text + ?Sized),
    flags: u32,
    fold: impl Fn(u16) -> u16,
) -> bool {
    let (list, strip) = (flags & PMSF_MULTIPLE != 0, flags & PMSF_DONT_STRIP_SPACES == 0);
    if list && spec.at(0) == NUL {
        return true;
    }
    let mut from = 0;
    loop {
        while strip && spec.at(from) == SPACE {
            from += 1;
        }
        let mut end = from;
        while spec.at(end) != NUL && !(list && spec.at(end) == SEMICOLON) {
            end += 1;
        }
        if matches_one(name, spec, from, end, strip, &fold) {
            return true;
        }
        if spec.at(end) == NUL {
            return false;
        }
        from = end + 1;
    }
}

/// `PathMatchSpecEx`'s flags. `PMSF_NORMAL` is 0.
pub const PMSF_MULTIPLE: u32 = 1;
pub const PMSF_DONT_STRIP_SPACES: u32 = 0x1_0000;

/// A match by `PathMatchSpecEx`'s flags (D1324): one pattern, in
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
        path_match_by(&w(name)[..], &w(spec)[..], PMSF_MULTIPLE, fold)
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
        assert!(m("x", ""));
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
