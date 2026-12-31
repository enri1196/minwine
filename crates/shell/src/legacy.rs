//! shlwapi's `Path*` helpers (kernelbase's `api-ms-win-core-shlwapi-legacy`
//! set), as native probe runs measured them (D325). They work in place on
//! the caller's buffer, which is `MAX_PATH` units by contract; A and W are
//! the same rules ([`crate::text`]). Roots and canonicalization are
//! [`crate::cch`]'s.

use crate::cch::{self, MAX_PATH, Out, Root};
use crate::text::{BACKSLASH, COLON, DOT, NUL, QUOTE, SLASH, SPACE, Text, TextMut, is_letter};

/// `PathFindExtension`: the last `.` of the last component, unless a space
/// follows it; else the end.
pub fn find_extension(t: &(impl Text + ?Sized)) -> usize {
    let mut ext = None;
    let mut i = 0;
    loop {
        match t.at(i) {
            NUL => return ext.unwrap_or(i),
            BACKSLASH | SPACE => ext = None,
            DOT => ext = Some(i),
            _ => {}
        }
        i += 1;
    }
}

/// `PathFindFileName`: after the last `\`, `/` or `:` that something other
/// than a separator follows. A component with a second `:` has none (run B39).
pub fn find_file_name(t: &(impl Text + ?Sized)) -> usize {
    // Where the name starts, where it does without a `:`, and whether there was one.
    let (mut last, mut component, mut colon) = (0, 0, false);
    let mut i = 0;
    loop {
        let c = t.at(i);
        if c == NUL {
            return last;
        }
        i += 1;
        let more = !matches!(t.at(i), NUL | BACKSLASH | SLASH);
        match c {
            BACKSLASH | SLASH => {
                if more {
                    (last, component) = (i, i);
                } else {
                    component = last;
                }
                colon = false;
            }
            COLON if colon => last = component,
            COLON => {
                if more {
                    last = i;
                }
                colon = true;
            }
            _ => {}
        }
    }
}

/// `PathStripPath`: the file name [`find_file_name`] finds, moved with its
/// NUL to the start of the buffer (Learn: the path portion removed). A
/// path whose file name is the whole path is left as it is.
pub fn strip_path(t: &mut (impl TextMut + ?Sized)) {
    let f = find_file_name(t);
    if f == 0 {
        return;
    }
    let mut i = 0;
    loop {
        let c = t.at(f + i);
        t.put(i, c);
        if c == NUL {
            return;
        }
        i += 1;
    }
}

/// `PathSkipRoot`:`PathCchSkipRoot`'s answer, except that a drive without
/// its `\` has no root to skip.
pub fn skip_root(t: &(impl Text + ?Sized), ext: bool) -> Option<usize> {
    match cch::root_ext(t, ext) {
        Root::Drive { slash: false } => None,
        r => r.end(),
    }
}

/// `PathGetDriveNumber`: 0 to 25 for `X:` (also behind `\\?\`), else -1.
pub fn drive_number(t: &(impl Text + ?Sized), ext: bool) -> i32 {
    let at = match cch::root_ext(t, ext) {
        Root::ExtDrive { .. } => 4,
        Root::ExtUnc { .. } | Root::Volume { .. } | Root::ExtOther => return -1,
        _ => 0,
    };
    let c = t.at(at);
    if is_letter(c) && t.at(at + 1) == COLON { ((c | 0x20) - b'a' as u16) as i32 } else { -1 }
}

/// `PathIsRelative`: no `\` first and no drive.
pub fn is_relative(t: &(impl Text + ?Sized)) -> bool {
    let c = t.at(0);
    !(c == BACKSLASH || (is_letter(c) && t.at(1) == COLON))
}

/// `PathIsRoot`: as `PathCchIsRoot`.
pub fn is_root(t: &(impl Text + ?Sized), ext: bool) -> bool {
    cch::is_root_ext(t, ext)
}

/// `PathIsUNC`: `\\` first, except an extended path other than
/// `\\?\UNC\`.
pub fn is_unc(t: &(impl Text + ?Sized), ext: bool) -> bool {
    matches!(cch::root_ext(t, ext), Root::Unc { .. } | Root::ExtUnc { .. })
}

/// `PathAddBackslash`: where the terminator now is, or `None` when the
/// result would not fit `MAX_PATH`.
pub fn add_backslash(t: &mut (impl TextMut + ?Sized)) -> Option<usize> {
    let n = t.len();
    // Nothing is said of a path that is too long already, `\` behind it or not (run B39).
    if n >= MAX_PATH {
        return None;
    }
    if n == 0 || t.at(n - 1) == BACKSLASH {
        return Some(n);
    }
    if n + 1 >= MAX_PATH {
        return None;
    }
    t.put(n, BACKSLASH);
    t.put(n + 1, NUL);
    Some(n + 1)
}

/// `PathRemoveBackslash`: the last unit's position, a NUL there now if it
/// was a `\` that is not part of a root.
pub fn remove_backslash(t: &mut (impl TextMut + ?Sized), ext: bool) -> usize {
    let n = t.len();
    if n == 0 {
        return 0;
    }
    let p = n - 1;
    if t.at(p) == BACKSLASH && !cch::is_root_ext(t, ext) {
        t.put(p, NUL);
    }
    p
}

/// `PathRemoveExtension`: a path of `MAX_PATH` units or more is left alone (run B39).
pub fn remove_extension(t: &mut (impl TextMut + ?Sized)) {
    let e = find_extension(t);
    if t.at(e) != NUL && t.len() < MAX_PATH {
        t.put(e, NUL);
    }
}

/// The part of a path `PathRemoveFileSpec` never removes: a drive (`X:`,
/// `X:\`, also behind `\\?\`), a volume's root, a leading `\` or `\\`.
fn file_spec_root(t: &(impl Text + ?Sized), ext: bool) -> usize {
    let r = cch::root_ext(t, ext);
    match r {
        Root::Drive { slash } => 2 + slash as usize,
        Root::ExtDrive { slash } => 6 + slash as usize,
        Root::Volume { .. } => r.end().unwrap_or(0),
        Root::Rooted => 1,
        Root::Unc { .. } | Root::ExtUnc { .. } | Root::ExtOther => 2,
        Root::None => 0,
    }
}

/// Where the last component's separator is, or the one before it when there are more:
/// of a longer run the first ones stay (run B39). `root` is where the path's root ends;
/// without a separator behind it that is the answer.
pub(crate) fn last_separator(t: &(impl Text + ?Sized), root: usize, n: usize) -> usize {
    let Some(last) = (root..n).rev().find(|&i| t.at(i) == BACKSLASH) else { return root };
    if last > root && t.at(last - 1) == BACKSLASH { last - 1 } else { last }
}

/// `PathRemoveFileSpec`: cut at the separators before the last component
/// ([`last_separator`]); true if anything was cut.
pub fn remove_file_spec(t: &mut (impl TextMut + ?Sized), ext: bool) -> bool {
    let n = t.len();
    let root = file_spec_root(t, ext);
    if n <= root {
        return false;
    }
    let cut = last_separator(t, root, n);
    t.put(cut, NUL);
    true
}

/// `PathStripToRoot`: `PathCchStripToRoot` with `MAX_PATH` units.
pub fn strip_to_root(t: &mut (impl TextMut + ?Sized), ext: bool) -> bool {
    !crate::hr::failed(strip_root_core(t, ext))
}

/// `PathCchStripToRoot` without its size checks.
pub(crate) fn strip_root_core(t: &mut (impl TextMut + ?Sized), ext: bool) -> u32 {
    let n = t.len();
    let r = cch::root_ext(t, ext);
    let Some(mut end) = r.end() else {
        t.put(0, NUL);
        return crate::hr::E_INVALIDARG;
    };
    if matches!(r, Root::Unc { .. } | Root::ExtUnc { .. }) && end > 2 && t.at(end - 1) == BACKSLASH {
        end -= 1;
    }
    if end >= n {
        return crate::hr::S_FALSE;
    }
    t.put(end, NUL);
    crate::hr::S_OK
}

/// `PathUnquoteSpaces`: `"..."` loses its quotes. One quote alone is both of them (runs
/// B38 and B39).
pub fn unquote_spaces(t: &mut (impl TextMut + ?Sized)) -> bool {
    let n = t.len();
    if n < 1 || t.at(0) != QUOTE || t.at(n - 1) != QUOTE {
        return false;
    }
    let inside = n.saturating_sub(2);
    for k in 0..inside {
        let c = t.at(k + 1);
        t.put(k, c);
    }
    t.put(inside, NUL);
    true
}

/// `PathRemoveBlanks`: the string without the spaces before and after it. It
/// moves to the start whole, and is ended after that at the first of the spaces
/// behind it (run 52348517945 shows what stays in the buffer).
pub fn remove_blanks(t: &mut (impl TextMut + ?Sized)) {
    let mut start = 0;
    while t.at(start) == SPACE {
        start += 1;
    }
    let mut n = 0;
    loop {
        let c = t.at(start + n);
        if start > 0 {
            t.put(n, c);
        }
        if c == NUL {
            break;
        }
        n += 1;
    }
    let mut end = n;
    while end > 0 && t.at(end - 1) == SPACE {
        end -= 1;
    }
    if end < n {
        t.put(end, NUL);
    }
}

/// `PathQuoteSpaces`: a path with a space gets quotes, if they fit.
pub fn quote_spaces(t: &mut (impl TextMut + ?Sized)) -> bool {
    let n = t.len();
    if !(0..n).any(|i| t.at(i) == SPACE) {
        return false;
    }
    if n + 3 > MAX_PATH {
        return false;
    }
    t.put(n + 2, NUL);
    t.put(n + 1, QUOTE);
    for k in (0..n).rev() {
        let c = t.at(k);
        t.put(k + 1, c);
    }
    t.put(0, QUOTE);
    true
}

/// `PathAddExtension`: `ext` (`.exe` when absent) after a path that has
/// none.
pub fn add_extension(t: &mut (impl TextMut + ?Sized), ext: Option<&(impl Text + ?Sized)>) -> bool {
    let n = t.len();
    if t.at(find_extension(t)) != NUL {
        return false;
    }
    let exe: &[u16] = &[DOT, b'e' as u16, b'x' as u16, b'e' as u16];
    let len = ext.map_or(exe.len(), |e| e.len());
    if n + len >= MAX_PATH {
        return false;
    }
    let unit = |k: usize| ext.map_or_else(|| exe.at(k), |e| e.at(k));
    for k in 0..len {
        t.put(n + k, unit(k));
    }
    t.put(n + len, NUL);
    true
}

/// `PathRenameExtension`: `ext` in place of the path's extension.
pub fn rename_extension(t: &mut (impl TextMut + ?Sized), ext: &(impl Text + ?Sized)) -> bool {
    let e = find_extension(t);
    let len = ext.len();
    if e + len >= MAX_PATH {
        return false;
    }
    for k in 0..len {
        t.put(e + k, ext.at(k));
    }
    t.put(e + len, NUL);
    true
}

/// `PathCanonicalize`: `PathCchCanonicalize` into a `MAX_PATH` buffer;
/// false (and an empty result) when it does not fit.
pub fn canonicalize(dst: &mut (impl TextMut + ?Sized), src: &(impl Text + ?Sized), ext: bool) -> bool {
    let mut out = Out::new(dst, MAX_PATH);
    let c = cch::canonicalize_ext(src, 0, ext, &mut out);
    if !out.fits() || c.len >= MAX_PATH {
        dst.put(0, NUL);
        return false;
    }
    true
}

/// Two strings read as one, with a `\` between them when `sep`.
#[derive(Debug)]
pub struct Join<'a, A: Text + ?Sized, B: Text + ?Sized> {
    pub a: &'a A,
    pub a_len: usize,
    pub sep: bool,
    pub b: &'a B,
}

impl<A: Text + ?Sized, B: Text + ?Sized> Text for Join<'_, A, B> {
    fn at(&self, i: usize) -> u16 {
        if i < self.a_len {
            return self.a.at(i);
        }
        let i = i - self.a_len;
        if self.sep {
            if i == 0 {
                return BACKSLASH;
            }
            return self.b.at(i - 1);
        }
        self.b.at(i)
    }
}

/// `PathCombine`'s joined path, before canonicalization: `b` alone when it
/// has a root of its own; `a`'s root then `b` when `b` starts with a `\`
/// (`None` when `a` has no root); else `a`, a `\` if needed, `b`.
pub(crate) fn joined<'a, A: Text + ?Sized, B: Text + ?Sized>(a: &'a A, b: &'a B, ext: bool) -> Option<Join<'a, A, B>> {
    let a_len = a.len();
    Some(match cch::root_ext(b, ext) {
        Root::None => {
            let sep = a_len > 0 && a.at(a_len - 1) != BACKSLASH && !b.is_empty();
            Join { a, a_len, sep, b }
        }
        Root::Rooted if a_len > 0 => {
            let r = cch::root_ext(a, ext);
            let keep = match r {
                Root::None | Root::ExtOther => return None,
                Root::Drive { .. } => 2,
                Root::ExtDrive { .. } => 6,
                Root::Unc { end } | Root::ExtUnc { end } => {
                    if end > 2 && a.at(end - 1) == BACKSLASH {
                        end - 1
                    } else {
                        end
                    }
                }
                Root::Volume { .. } => r.end().unwrap_or(0).min(4 + 7 + 36 + 1),
                Root::Rooted => 0,
            };
            Join { a, a_len: keep, sep: false, b }
        }
        _ => Join { a, a_len: 0, sep: false, b },
    })
}

/// `PathCombine`: `dst` (its start) or `None`, `dst` then empty.
pub fn combine(
    dst: &mut (impl TextMut + ?Sized),
    a: Option<&(impl Text + ?Sized)>,
    b: Option<&(impl Text + ?Sized)>,
    ext: bool,
) -> Option<usize> {
    // The A form refuses a part of `MAX_PATH` units or more before writing
    // anything (run r1).
    if !ext && (a.is_some_and(|a| a.len() >= MAX_PATH) || b.is_some_and(|b| b.len() >= MAX_PATH)) {
        dst.put(0, NUL);
        return None;
    }
    if combine_into(dst, a, b, ext) {
        return Some(0);
    }
    dst.put(0, NUL);
    None
}

fn combine_into(
    dst: &mut (impl TextMut + ?Sized),
    a: Option<&(impl Text + ?Sized)>,
    b: Option<&(impl Text + ?Sized)>,
    ext: bool,
) -> bool {
    let empty: &[u16] = &[];
    match (a, b) {
        (None, None) => false,
        (Some(a), None) => joined(a, empty, ext).is_some_and(|j| canonicalize(dst, &j, ext)),
        (None, Some(b)) => joined(empty, b, ext).is_some_and(|j| canonicalize(dst, &j, ext)),
        (Some(a), Some(b)) => joined(a, b, ext).is_some_and(|j| canonicalize(dst, &j, ext)),
    }
}

/// `PathAppend`: `PathCombine` of the path and `more` into the path, a
/// `more` with one leading `\` read as relative. In the A form (`ext` false) that is
/// `\\?\` too, without both of its first (run B39).
pub fn append(t: &mut (impl TextMut + ?Sized), more: Option<&(impl Text + ?Sized)>, ext: bool) -> bool {
    let n = t.len();
    if n >= MAX_PATH {
        t.put(0, NUL);
        return false;
    }
    let mut copy = [0u16; MAX_PATH];
    for (i, c) in copy.iter_mut().enumerate().take(n) {
        *c = t.at(i);
    }
    let a: &[u16] = &copy[..n];
    let Some(more) = more else { return combine(t, Some(a), None::<&[u16]>, ext).is_some() };
    let slashes = match cch::root_ext(more, ext) {
        Root::Rooted => 1,
        Root::ExtOther if !ext => 2,
        _ => 0,
    };
    if slashes > 0 {
        let rest = Skip { t: more, n: slashes };
        return combine(t, Some(a), Some(&rest), ext).is_some();
    }
    combine(t, Some(a), Some(more), ext).is_some()
}

/// A string without its first `n` units.
#[derive(Debug)]
pub struct Skip<'a, T: Text + ?Sized> {
    pub t: &'a T,
    pub n: usize,
}

impl<T: Text + ?Sized> Text for Skip<'_, T> {
    fn at(&self, i: usize) -> u16 {
        self.t.at(self.n + i)
    }
}
