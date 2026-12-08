//! Filter strings (doc: `OPENFILENAME.lpstrFilter`): pairs of a
//! description and a pattern list, each NUL-terminated, the list ended by
//! an empty string. A pattern list holds patterns separated by `;`.

use crate::u;

/// The pairs of a filter block. `block` holds the units of the whole
/// block, NULs included; its end, or an empty description, ends it.
#[derive(Clone, Copy, Debug)]
pub struct Filters<'a> {
    block: &'a [u16],
}

impl<'a> Filters<'a> {
    pub const fn new(block: &'a [u16]) -> Self {
        Filters { block }
    }

    /// The pairs, in order: `(description, patterns)`. A description with
    /// no pattern after it (the block ends) is left out (inferred).
    pub fn iter(self) -> impl Iterator<Item = (&'a [u16], &'a [u16])> {
        let mut rest = self.block;
        core::iter::from_fn(move || {
            let (desc, after) = split_nul(rest)?;
            if desc.is_empty() {
                return None;
            }
            let (pat, after) = split_nul(after)?;
            rest = after;
            Some((desc, pat))
        })
    }

    pub fn count(self) -> usize {
        self.iter().count()
    }

    /// Pair `i`, from 0.
    pub fn get(self, i: usize) -> Option<(&'a [u16], &'a [u16])> {
        self.iter().nth(i)
    }

    /// The number of units of the block up to and including its final
    /// empty string (what a copy of it must take), or `None` when `units`
    /// ends first.
    pub fn block_len(units: &[u16]) -> Option<usize> {
        let mut at = 0;
        loop {
            let n = units.get(at..)?.iter().position(|&c| c == 0)?;
            if n == 0 {
                return Some(at + 1);
            }
            at += n + 1;
            let m = units.get(at..)?.iter().position(|&c| c == 0)?;
            at += m + 1;
        }
    }
}

/// The units before the first NUL of `s`, and the rest after it; the
/// whole of `s` when it has none (its end reads as NUL), `None` when `s` is
/// empty.
fn split_nul(s: &[u16]) -> Option<(&[u16], &[u16])> {
    if s.is_empty() {
        return None;
    }
    match s.iter().position(|&c| c == 0) {
        Some(i) => Some((&s[..i], &s[i + 1..])),
        None => Some((s, &[])),
    }
}

/// The patterns of a pattern list, each with surrounding spaces trimmed;
/// empty ones left out.
pub fn patterns(list: &[u16]) -> impl Iterator<Item = &[u16]> {
    list.split(|&c| c == u(b';')).map(trim).filter(|p| !p.is_empty())
}

/// `s` without leading and trailing spaces.
pub fn trim(s: &[u16]) -> &[u16] {
    let start = s.iter().position(|&c| c != u(b' ')).unwrap_or(s.len());
    let end = s.iter().rposition(|&c| c != u(b' ')).map_or(start, |i| i + 1);
    &s[start..end]
}

/// The extension a pattern list gives a saved name: its first pattern's,
/// when it is `*.ext` with no wildcard in `ext` (`*.txt` gives `txt`;
/// `*.*`, `*` and `a*.txt` give none). Doc: `IFileDialog::SetDefaultExtension`
/// ("the extension of the current file type"); for `lpstrDefExt`,
/// inferred.
pub fn extension_of(list: &[u16]) -> Option<&[u16]> {
    let p = patterns(list).next()?;
    let ext = p.strip_prefix(&[u(b'*'), u(b'.')])?;
    let plain = !ext.is_empty() && !ext.iter().any(|&c| c == u(b'*') || c == u(b'?'));
    plain.then_some(ext)
}

/// Whether `name` matches one of the patterns of `list`
/// (`PathMatchSpec`'s rules, D740: `*.*` matches every name).
pub fn matches(name: &[u16], list: &[u16]) -> bool {
    shell::matchspec::path_match_spec(name, list)
}
