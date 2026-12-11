//! Typed names (D753 §3): resolved against the dialog's current folder,
//! split into the quoted names of a multiple selection, checked for
//! wildcards and for characters a name cannot hold.

use crate::{Sink, u};

const BS: u16 = u(b'\\');
const SLASH: u16 = u(b'/');
const COLON: u16 = u(b':');
const DOT: u16 = u(b'.');
const QUOTE: u16 = u(b'"');
const SPACE: u16 = u(b' ');

/// Whether `s` holds `*` or `?`: the user typed a pattern, which filters
/// the list instead of naming a file (doc, "Open and Save As Dialog
/// Boxes").
pub fn has_wildcard(s: &[u16]) -> bool {
    s.iter().any(|&c| c == u(b'*') || c == u(b'?'))
}

/// Whether `s` holds a character no file name can (doc, "Naming Files":
/// `<`, `>`, `"`, `|` and the control characters; `:` other than a drive's
/// second character). `*` and `?` are left to [`has_wildcard`]; `/` reads
/// as `\`.
pub fn has_invalid(s: &[u16]) -> bool {
    s.iter()
        .enumerate()
        .any(|(i, &c)| c < 0x20 || c == u(b'<') || c == u(b'>') || c == QUOTE || c == u(b'|') || (c == COLON && i != 1))
}

/// The quoted names of a multiple selection, `"a.txt" "b.txt"`, or the
/// whole text (trimmed) when it holds no quote. An empty name is left out.
pub fn split_names(typed: &[u16]) -> impl Iterator<Item = &[u16]> {
    let quoted = typed.contains(&QUOTE);
    let mut rest = typed;
    let mut whole = Some(crate::filter::trim(typed));
    core::iter::from_fn(move || {
        if !quoted {
            return whole.take().filter(|w| !w.is_empty());
        }
        loop {
            let open = rest.iter().position(|&c| c == QUOTE)?;
            let after = &rest[open + 1..];
            let close = after.iter().position(|&c| c == QUOTE).unwrap_or(after.len());
            let name = &after[..close];
            rest = after.get(close + 1..).unwrap_or(&[]);
            if !name.is_empty() {
                return Some(name);
            }
        }
    })
}

/// The length of the root of an absolute path: `X:\` (3), `\\server\share\`
/// (through the share's backslash, or the end), or 0 when `p` has none.
pub fn root_len(p: &[u16]) -> usize {
    if p.len() >= 3 && p[1] == COLON && p[2] == BS {
        return 3;
    }
    if p.len() >= 2 && p[0] == BS && p[1] == BS {
        // \\server\share\
        let mut seen = 0;
        for (i, &c) in p.iter().enumerate().skip(2) {
            if c == BS {
                seen += 1;
                if seen == 2 {
                    return i + 1;
                }
            }
        }
        return p.len();
    }
    0
}

/// The full path `typed` names in folder `dir` (an absolute path), into
/// `out`; false when it does not fit or `dir` is not absolute.
///
/// - `/` reads as `\`; surrounding spaces are dropped (inferred).
/// - `X:\…` and `\\server\share\…` are absolute; `\…` is on `dir`'s drive;
///   `X:name` (a drive with no backslash) is read as `X:\name` (inferred:
///   no per-drive current folders here); anything else is in `dir`.
/// - `.` components go, `..` drops the one before (never the root), and
///   repeated separators fold to one.
/// - Only a root keeps a trailing backslash.
pub fn resolve(dir: &[u16], typed: &[u16], out: &mut impl Sink) -> bool {
    let typed = crate::filter::trim(typed);
    let mut joined = crate::Buf::<{ MAX }>::new();
    let slash = |c: u16| if c == SLASH { BS } else { c };
    let t = |i: usize| slash(typed[i]);
    let dir_root = root_len(dir);
    if dir_root == 0 {
        return false;
    }
    let ok = if typed.len() >= 2 && t(0) == BS && t(1) == BS {
        typed.iter().all(|&c| joined.push(slash(c)))
    } else if typed.len() >= 2 && t(1) == COLON {
        let drive = joined.push(typed[0]) && joined.push(COLON) && joined.push(BS);
        drive && typed[2..].iter().all(|&c| joined.push(slash(c)))
    } else if !typed.is_empty() && t(0) == BS {
        let drive = if dir[1] == COLON { &dir[..2] } else { &dir[..dir_root.saturating_sub(1)] };
        joined.extend(drive) && typed.iter().all(|&c| joined.push(slash(c)))
    } else {
        joined.extend(dir) && joined.push(BS) && typed.iter().all(|&c| joined.push(slash(c)))
    };
    ok && canonical(joined.units(), out)
}

/// Paths up to this many units are resolved (inferred: long enough for
/// any name a dialog shows, and small enough for a guest thread's stack).
pub const MAX: usize = 4096;

/// `p` (absolute, `\` separators) with `.` and `..` folded and repeated
/// separators dropped, into `out`.
pub fn canonical(p: &[u16], out: &mut impl Sink) -> bool {
    let root = root_len(p);
    if root == 0 {
        return false;
    }
    // The component starts, as (start, end) in `p`, kept on a fixed stack.
    let mut stack = [(0usize, 0usize); 512];
    let mut depth = 0usize;
    let body = &p[root..];
    let mut at = root;
    for comp in body.split(|&c| c == BS) {
        let start = at;
        at += comp.len() + 1;
        match comp {
            [] => {}
            [d] if *d == DOT => {}
            [d, e] if *d == DOT && *e == DOT => depth = depth.saturating_sub(1),
            _ => {
                if depth == stack.len() {
                    return false;
                }
                stack[depth] = (start, start + comp.len());
                depth += 1;
            }
        }
    }
    let mut root_part = &p[..root];
    // A UNC root without its trailing backslash keeps the form given.
    if root_part.last() == Some(&BS) && depth > 0 {
        root_part = &p[..root - 1];
    }
    if !out.extend(root_part) {
        return false;
    }
    for (i, &(s, e)) in stack[..depth].iter().enumerate() {
        if (i > 0 || root_part.last() != Some(&BS)) && !out.push(BS) {
            return false;
        }
        if !out.extend(&p[s..e]) {
            return false;
        }
    }
    true
}

/// The index where the last component of `path` starts.
pub fn name_start(path: &[u16]) -> usize {
    match path.iter().rposition(|&c| c == BS || c == SLASH) {
        Some(i) => i + 1,
        None if path.len() >= 2 && path[1] == COLON => 2,
        None => 0,
    }
}

/// The last component of `path`.
pub fn file_name(path: &[u16]) -> &[u16] {
    &path[name_start(path)..]
}

/// The folder part of `path`: everything before its last component, a
/// root keeping its backslash.
pub fn parent(path: &[u16]) -> &[u16] {
    let start = name_start(path);
    let root = root_len(path);
    if start <= root { &path[..root.min(path.len())] } else { &path[..start - 1] }
}

/// The extension of the last component of `path`: the units after its
/// last dot (empty when it ends with the dot), or `None` with no dot.
pub fn extension(path: &[u16]) -> Option<&[u16]> {
    let name = file_name(path);
    let dot = name.iter().rposition(|&c| c == DOT)?;
    Some(&name[dot + 1..])
}

/// Whether a default extension is appended to `typed`: its last component
/// has no dot at all (doc: "if the user fails to type an extension"; a
/// name ending with a dot keeps it as typed, inferred). Leading dots
/// (`.profile`) count as a name, not an extension (inferred).
pub fn wants_extension(typed: &[u16]) -> bool {
    let name = file_name(typed);
    let body = match name.iter().position(|&c| c != DOT) {
        Some(i) => &name[i..],
        None => return false,
    };
    !body.contains(&DOT)
}

/// `name` with the default extension `ext` (without its dot; a leading
/// dot is dropped) appended, into `out`.
pub fn with_extension(name: &[u16], ext: &[u16], out: &mut impl Sink) -> bool {
    let ext = ext.strip_prefix(&[DOT]).unwrap_or(ext);
    out.extend(name) && (ext.is_empty() || (out.push(DOT) && out.extend(ext)))
}

/// `GetFileTitle`'s title of `path` (D798 item 8): the units after its last
/// `\`, `/` or `:` (Learn: the name without its path), extension kept
/// (inferred: Learn keeps it as the user's display preference says, and
/// minwine models a preference that shows extensions). `None` for a name
/// Learn calls illegal: empty (also a path that ends with a separator), or
/// holding a wildcard or a character no file name can (inferred: Learn
/// leaves the result for an illegal name unspecified).
pub fn file_title(path: &[u16]) -> Option<&[u16]> {
    let start = path.iter().rposition(|&c| c == BS || c == SLASH || c == COLON).map_or(0, |i| i + 1);
    let title = &path[start..];
    if title.is_empty() || has_wildcard(title) || has_invalid(title) {
        return None;
    }
    Some(title)
}

/// Whether `s` is only spaces (an empty name).
pub fn is_blank(s: &[u16]) -> bool {
    s.iter().all(|&c| c == SPACE)
}
