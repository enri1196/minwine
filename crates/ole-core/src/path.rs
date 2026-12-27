//! What file monikers do with paths (Learn's pages of `IMoniker`'s file
//! moniker): composing, the common prefix and the relative path.
//!
//! A path is a list of components: a machine and share (`\\server\share`)
//! or a drive (`C:`) first if it has one, then names. A relative path may
//! begin with `..` components.

use alloc::vec::Vec;
use core::cmp::Ordering;

use com::hr;

use crate::names::upper;
use crate::{Alloc, Result, copied, push};

const SEP: u16 = b'\\' as u16;

fn is_sep(c: u16) -> bool {
    c == SEP || c == u16::from(b'/')
}

/// Whether two texts are the same but for their case.
pub fn same_text(a: &[u16], b: &[u16]) -> bool {
    a.iter().map(|&c| upper(c)).cmp(b.iter().map(|&c| upper(c))) == Ordering::Equal
}

/// The number `IMoniker::Hash` gives for a text, which does not mind its case
/// (D1403: the numbers of native run r1).
pub fn hash_text(s: &[u16]) -> u32 {
    s.iter().fold(0, |h: u32, &c| h.wrapping_mul(3) ^ u32::from(upper(c)))
}

/// The upper-cased text, as a running object table compares it.
pub fn upper_text(s: &[u16]) -> impl Iterator<Item = u16> + '_ {
    s.iter().map(|&c| upper(c))
}

/// How many units the path's root takes: `\\server\share`, `C:`, or the
/// `\` of a path from the current drive's root.
fn root_len(p: &[u16]) -> usize {
    match p {
        [a, b, ..] if is_sep(*a) && is_sep(*b) => {
            let after = |from: usize| p[from..].iter().position(|&c| is_sep(c)).map_or(p.len(), |i| from + i);
            let server = after(2);
            if server == p.len() { server } else { after(server + 1) }
        }
        [_, c, ..] if *c == u16::from(b':') => 2,
        _ => 0,
    }
}

/// Whether the path begins at a drive, a share or a root.
pub fn is_absolute(p: &[u16]) -> bool {
    root_len(p) > 0 || p.first().is_some_and(|&c| is_sep(c))
}

/// The components of `p`, with the places they end at.
fn components(p: &[u16]) -> impl Iterator<Item = (&[u16], usize)> {
    let root = root_len(p);
    let mut at = 0;
    core::iter::from_fn(move || {
        if at == 0 && root > 0 {
            at = root;
            return Some((&p[..root], root));
        }
        while p.get(at).is_some_and(|&c| is_sep(c)) {
            at += 1;
        }
        let from = at;
        while p.get(at).is_some_and(|&c| !is_sep(c)) {
            at += 1;
        }
        (at > from).then(|| (&p[from..at], at))
    })
}

fn is_up(c: &[u16]) -> bool {
    c == [u16::from(b'.'); 2]
}

/// `p` for one component more: a separator unless it has none before it.
fn join<A: Alloc>(p: &mut Vec<u16, A>, c: &[u16]) -> Result<()> {
    if p.last().is_some_and(|&c| !is_sep(c)) {
        push(p, SEP)?;
    }
    p.try_reserve(c.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
    p.extend_from_slice(c);
    Ok(())
}

/// File moniker `left` composed with file moniker `right`: `right`'s
/// leading `..` each take a component off `left`. An absolute `right` is
/// `MK_E_SYNTAX`.
pub fn compose<A: Alloc>(a: &A, left: &[u16], right: &[u16]) -> Result<Vec<u16, A>> {
    if is_absolute(right) {
        return Err(hr::MK_E_SYNTAX);
    }
    let mut out = copied(a, left)?;
    let mut leading = true;
    for (c, _) in components(right) {
        leading &= is_up(c);
        let last = components(&out).last();
        match last {
            Some((l, _)) if leading && !is_up(l) => {
                // Up to the end of the component before it.
                let n = components(&out).count();
                let keep = if n < 2 { 0 } else { components(&out).nth(n - 2).map_or(0, |(_, end)| end) };
                out.truncate(keep);
            }
            _ => join(&mut out, c)?,
        }
    }
    Ok(out)
}

/// How two paths stand to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Common {
    /// They have no component in common.
    None,
    /// They are the same path.
    Same,
    /// The first is the beginning of the second.
    First,
    /// The second is the beginning of the first.
    Second,
    /// They begin with the same this many units of the first.
    Part(usize),
}

/// What paths `a` and `b` have in common at the beginning.
pub fn common(a: &[u16], b: &[u16]) -> Common {
    let (mut x, mut y) = (components(a), components(b));
    let mut shared = 0;
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Common::Same,
            (None, _) => return if shared == 0 { Common::None } else { Common::First },
            (_, None) => return if shared == 0 { Common::None } else { Common::Second },
            (Some((c, end)), Some((d, _))) if same_text(c, d) => shared = end,
            _ if shared == 0 => return Common::None,
            // With the separator after them, which Learn's example lacks
            // (native run r2).
            _ => return Common::Part(shared + a[shared..].iter().take_while(|c| is_sep(**c)).count()),
        }
    }
}

/// The path that composed to the right of `from` gives `to`; `None` when
/// they have nothing in common.
pub fn relative<A: Alloc>(a: &A, from: &[u16], to: &[u16]) -> Result<Option<Vec<u16, A>>> {
    let same = components(from).zip(components(to)).take_while(|((c, _), (d, _))| same_text(c, d)).count();
    if same == 0 {
        return Ok(None);
    }
    let mut out = Vec::new_in(a.clone());
    for _ in components(from).skip(same) {
        join(&mut out, &[u16::from(b'.'); 2])?;
    }
    for (c, _) in components(to).skip(same) {
        join(&mut out, c)?;
    }
    Ok(Some(out))
}

/// How many `..` the path begins with, and what follows them.
pub fn split_up(p: &[u16]) -> (usize, &[u16]) {
    let mut n = 0;
    let mut rest = p;
    for (c, end) in components(p) {
        if !is_up(c) {
            break;
        }
        n += 1;
        rest = &p[end..];
        while let [first, tail @ ..] = rest
            && is_sep(*first)
        {
            rest = tail;
        }
    }
    (n, rest)
}
