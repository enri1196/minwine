//! The `PathCch*` functions of `api-ms-win-core-path-l1-1-0` (kernelbase),
//! as native probe runs measured them (D325): roots, canonicalization,
//! sized buffers and their HRESULTs. shlwapi's legacy helpers build on the
//! same roots and the same canonicalization ([`crate::legacy`]).
//!
//! Canonicalization streams into the caller's buffer, writing what Windows
//! writes in the order it writes it, so the units past the result's
//! terminator match a native run's too.

use crate::hr;
use crate::text::{
    BACKSLASH, COLON, DOT, NUL, QUESTION, SLASH, SPACE, Text, TextMut, is_letter, starts_with_ci, upper,
};

pub const MAX_PATH: usize = 260;
/// `PATHCCH_MAX_CCH`: the largest buffer a `PathCch*` function takes.
pub const MAX_CCH: usize = 0x8000;

/// `PATHCCH_*` options.
pub mod flags {
    pub const ALLOW_LONG_PATHS: u32 = 0x01;
    pub const FORCE_ENABLE_LONG_NAME_PROCESS: u32 = 0x02;
    pub const FORCE_DISABLE_LONG_NAME_PROCESS: u32 = 0x04;
    pub const DO_NOT_NORMALIZE_SEGMENTS: u32 = 0x08;
    pub const ENSURE_IS_EXTENDED_LENGTH_PATH: u32 = 0x10;
    pub const ENSURE_TRAILING_SLASH: u32 = 0x20;
    pub const CANONICALIZE_SLASHES: u32 = 0x40;
    pub const ALL: u32 = 0x7F;
}

/// The kind of a path's root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    /// No root: a relative path (`a\b`, `1:\`).
    None,
    /// `X:` (`slash` false) or `X:\`.
    Drive { slash: bool },
    /// `\` alone, not `\\`.
    Rooted,
    /// `\\server\share\`: `end` is where the root ends, after the share's
    /// separator if there is one.
    Unc { end: usize },
    /// `\\?\X:` or `\\?\X:\`.
    ExtDrive { slash: bool },
    /// `\\?\UNC\server\share\`.
    ExtUnc { end: usize },
    /// `\\?\Volume{GUID}` with its separator if any.
    Volume { slash: bool },
    /// `\\?\` and anything else: no root `PathCchSkipRoot` accepts.
    ExtOther,
}

impl Root {
    /// Where the root ends in the path ([`skip_root`]'s answer).
    pub fn end(self) -> Option<usize> {
        match self {
            Root::None | Root::ExtOther => None,
            Root::Drive { slash } => Some(2 + slash as usize),
            Root::Rooted => Some(1),
            Root::Unc { end } | Root::ExtUnc { end } => Some(end),
            Root::ExtDrive { slash } => Some(6 + slash as usize),
            Root::Volume { slash } => Some(VOLUME_LEN + slash as usize),
        }
    }
}

/// `\\?\Volume{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`.
const VOLUME_LEN: usize = 4 + 7 + 36 + 1;

fn is_hex(c: u16) -> bool {
    (b'0' as u16..=b'9' as u16).contains(&c) || (b'A' as u16..=b'F' as u16).contains(&upper(c))
}

fn is_volume_guid(t: &(impl Text + ?Sized), at: usize) -> bool {
    if !starts_with_ci(t, at, "Volume{") {
        return false;
    }
    let g = at + 7;
    for i in 0..36 {
        let c = t.at(g + i);
        let ok = if matches!(i, 8 | 13 | 18 | 23) { c == b'-' as u16 } else { is_hex(c) };
        if !ok {
            return false;
        }
    }
    t.at(g + 36) == b'}' as u16
}

/// `\\server\share\` from `at` (just after the leading `\\` or
/// `\\?\UNC\`): where it ends. An empty share is none, and its separator not the
/// root's (run B39).
fn unc_end(t: &(impl Text + ?Sized), at: usize) -> usize {
    let mut i = at;
    while t.at(i) != NUL && t.at(i) != BACKSLASH {
        i += 1;
    }
    if t.at(i) != BACKSLASH {
        return i;
    }
    i += 1;
    let share = i;
    while t.at(i) != NUL && t.at(i) != BACKSLASH {
        i += 1;
    }
    if t.at(i) == BACKSLASH && i > share { i + 1 } else { i }
}

/// Is the path extended (`\\?\`)?
pub fn is_extended(t: &(impl Text + ?Sized)) -> bool {
    t.at(0) == BACKSLASH && t.at(1) == BACKSLASH && t.at(2) == QUESTION && t.at(3) == BACKSLASH
}

/// The root of a path.
pub fn root(t: &(impl Text + ?Sized)) -> Root {
    root_ext(t, true)
}

/// The root of a path; with `ext` false (shlwapi's A functions), an
/// extended path (`\\?\...`) has none (run r1).
pub fn root_ext(t: &(impl Text + ?Sized), ext: bool) -> Root {
    let (c0, c1) = (t.at(0), t.at(1));
    if c0 == BACKSLASH && c1 == BACKSLASH {
        if is_extended(t) {
            if !ext {
                return Root::ExtOther;
            }
            if is_letter(t.at(4)) && t.at(5) == COLON {
                return Root::ExtDrive { slash: t.at(6) == BACKSLASH };
            }
            if starts_with_ci(t, 4, "UNC\\") {
                return Root::ExtUnc { end: unc_end(t, 8) };
            }
            if is_volume_guid(t, 4) {
                return Root::Volume { slash: t.at(VOLUME_LEN) == BACKSLASH };
            }
            return Root::ExtOther;
        }
        return Root::Unc { end: unc_end(t, 2) };
    }
    if c0 == BACKSLASH {
        return Root::Rooted;
    }
    if is_letter(c0) && c1 == COLON {
        return Root::Drive { slash: t.at(2) == BACKSLASH };
    }
    Root::None
}

/// `PathCchSkipRoot`: where the root ends, or `E_INVALIDARG`.
pub fn skip_root(t: &(impl Text + ?Sized)) -> Result<usize, u32> {
    if t.is_empty() {
        return Err(hr::E_INVALIDARG);
    }
    root(t).end().ok_or(hr::E_INVALIDARG)
}

/// `PathCchIsRoot`.
pub fn is_root(t: &(impl Text + ?Sized)) -> bool {
    is_root_ext(t, true)
}

/// [`is_root`], with [`root_ext`]'s `ext`.
pub fn is_root_ext(t: &(impl Text + ?Sized), ext: bool) -> bool {
    let n = t.len();
    let r = root_ext(t, ext);
    match r {
        Root::None | Root::ExtOther => false,
        Root::Drive { slash } | Root::ExtDrive { slash } => slash && r.end() == Some(n),
        Root::Rooted => n == 1,
        Root::Volume { slash } => slash && n == VOLUME_LEN + 1,
        Root::Unc { end } | Root::ExtUnc { end } => end == n && (end == 2 || t.at(n - 1) != BACKSLASH),
    }
}

// ------------------------------------------------------------ the output

/// Writes into a caller's buffer of `cap` units, counting what does not
/// fit.
#[derive(Debug)]
pub struct Out<'a, T: TextMut + ?Sized> {
    t: &'a mut T,
    pub cap: usize,
    pub w: usize,
    /// The furthest position written or needed.
    pub need: usize,
}

impl<'a, T: TextMut + ?Sized> Out<'a, T> {
    pub fn new(t: &'a mut T, cap: usize) -> Self {
        Out { t, cap, w: 0, need: 0 }
    }

    fn put_at(&mut self, i: usize, c: u16) {
        if i < self.cap {
            self.t.put(i, c);
        }
        self.need = self.need.max(i + 1);
    }

    pub fn push(&mut self, c: u16) {
        let w = self.w;
        self.put_at(w, c);
        self.w += 1;
    }

    /// A NUL at the write position, which stays there.
    pub fn terminate(&mut self) {
        let w = self.w;
        self.put_at(w, NUL);
    }

    pub fn at(&self, i: usize) -> u16 {
        if i < self.cap { self.t.at(i) } else { 0 }
    }

    pub fn fits(&self) -> bool {
        self.need <= self.cap
    }
}

// ------------------------------------------------------------ canonicalization

/// What [`canonicalize`] made: its length and the HRESULT it ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Canon {
    pub len: usize,
}

fn is_sep(c: u16, slashes: bool) -> bool {
    c == BACKSLASH || (slashes && c == SLASH)
}

/// The canonical form of `src` written to `out`, without its checks of
/// size: roots (`\\?\X:` loses its prefix, `\\?\UNC\` becomes `\\`, a bare
/// `X:` gains its `\`), `.` and `..` components removed, the last
/// component's trailing dots dropped, an empty result `\`.
pub fn canonicalize<T: TextMut + ?Sized>(src: &(impl Text + ?Sized), flags_: u32, out: &mut Out<'_, T>) -> Canon {
    canonicalize_ext(src, flags_, true, out)
}

/// [`canonicalize`]; with `ext` false an extended path keeps its prefix
/// and its components are canonicalized as written (shlwapi's A
/// functions).
pub fn canonicalize_ext<T: TextMut + ?Sized>(
    src: &(impl Text + ?Sized),
    flags_: u32,
    ext: bool,
    out: &mut Out<'_, T>,
) -> Canon {
    canon(src, flags_, ext, false, out)
}

/// Does a path with this root take the extended prefix (`\\?\` before a
/// drive, `\\?\UNC\` before a share)?
fn prefixable(r: Root) -> bool {
    matches!(r, Root::Drive { .. } | Root::Unc { .. } | Root::ExtDrive { .. } | Root::ExtUnc { .. })
}

/// The canonicalizer; with `pre`, a drive or UNC path is written behind
/// the extended prefix.
fn canon<T: TextMut + ?Sized>(
    src: &(impl Text + ?Sized),
    flags_: u32,
    ext: bool,
    pre: bool,
    out: &mut Out<'_, T>,
) -> Canon {
    let slashes = flags_ & flags::CANONICALIZE_SLASHES != 0;
    // An extended result keeps its trailing dots (run r2).
    let normalize = flags_ & (flags::DO_NOT_NORMALIZE_SEGMENTS | flags::ENSURE_IS_EXTENDED_LENGTH_PATH) == 0;
    let mut r = root_ext(src, ext);
    let pre = pre && prefixable(r);
    // `X:name` is relative to the drive's current directory, which
    // canonicalization treats as a relative path (`C:a\..\b` is `\b`); a
    // bare `X:` is the drive's root.
    if !pre && r == (Root::Drive { slash: false }) && src.at(2) != NUL {
        r = Root::None;
    }
    // The root.
    let start = match r {
        Root::Drive { slash } if pre => {
            for c in "\\\\?\\".bytes() {
                out.push(c as u16);
            }
            out.push(src.at(0));
            out.push(COLON);
            if slash {
                out.push(BACKSLASH);
            }
            2 + slash as usize
        }
        Root::ExtDrive { slash } if pre => {
            for i in 0..6 + slash as usize {
                out.push(src.at(i));
            }
            6 + slash as usize
        }
        Root::Unc { .. } | Root::ExtUnc { .. } if pre => {
            for c in "\\\\?\\UNC\\".bytes() {
                out.push(c as u16);
            }
            if matches!(r, Root::ExtUnc { .. }) { 8 } else { 2 }
        }
        Root::None => 0,
        Root::Drive { slash } => {
            out.push(src.at(0));
            out.push(COLON);
            // A bare drive gains its `\` when there is room for it (run r2).
            if slash || (src.at(2) == NUL && out.cap >= 4) {
                out.push(BACKSLASH);
            }
            2 + slash as usize
        }
        Root::Rooted => {
            out.push(BACKSLASH);
            1
        }
        Root::Unc { .. } => {
            out.push(BACKSLASH);
            out.push(BACKSLASH);
            2
        }
        Root::ExtDrive { slash } => {
            out.push(src.at(4));
            out.push(COLON);
            // `\\?\C:a` is as relative as `C:a` (run B39).
            if slash || src.at(6) == NUL {
                out.push(BACKSLASH);
            }
            6 + slash as usize
        }
        Root::ExtUnc { .. } => {
            out.push(BACKSLASH);
            out.push(BACKSLASH);
            8
        }
        Root::Volume { slash } => {
            for i in 0..VOLUME_LEN + slash as usize {
                out.push(src.at(i));
            }
            VOLUME_LEN + slash as usize
        }
        Root::ExtOther => {
            for i in 0..4 {
                out.push(src.at(i));
            }
            4
        }
    };
    let base = out.w;
    if base > 0 {
        out.terminate();
    }
    // Components are written each with the separator that follows it, a
    // NUL after the separator.
    let mut i = start;
    // The last component written, if it is the last of the input.
    let mut last_normal: Option<usize> = None;
    let mut after_dot = false;
    let n = src.len();
    while i < n {
        // One component: [i, e), then its separator if any.
        let mut e = i;
        while e < n && !is_sep(src.at(e), slashes) {
            e += 1;
        }
        let sep = e < n;
        let len = e - i;
        let dot = len == 1 && src.at(i) == DOT;
        let dotdot = len == 2 && src.at(i) == DOT && src.at(i + 1) == DOT;
        // With `CANONICALIZE_SLASHES` an empty component goes too, except
        // right after a `.` (run r2).
        let empty = len == 0 && slashes && sep && !after_dot;
        after_dot = dot;
        last_normal = None;
        if empty {
        } else if dot {
            // Removed with its separator; the last component takes the
            // separator before it too (`C:\a\.` is `C:\a`).
            if !sep && out.w > base && out.at(out.w - 1) == BACKSLASH {
                out.w -= 1;
            }
        } else if dotdot {
            // Removes the previous component and its separator.
            if out.w > base {
                let mut p = out.w;
                if out.at(p - 1) == BACKSLASH {
                    p -= 1;
                }
                while p > base && out.at(p - 1) != BACKSLASH {
                    p -= 1;
                }
                out.w = p;
                // A relative path that loses its first component keeps
                // the separator that followed it (`a\..\b` is `\b`).
                if p == 0 && r == Root::None {
                    out.push(BACKSLASH);
                }
                // An extended drive path ending in `..` that reaches its
                // root loses the root's `\` (`\\?\C:\a\..`, run r2).
                if pre && !sep && p == base && matches!(r, Root::Drive { slash: true } | Root::ExtDrive { slash: true })
                {
                    out.w = base - 1;
                } else if !sep && out.w > base && out.at(out.w - 1) == BACKSLASH {
                    // As the last component it takes the separator before too.
                    out.w -= 1;
                }
            }
        } else {
            let at = out.w;
            for k in i..e {
                let c = src.at(k);
                out.push(if slashes && c == SLASH { BACKSLASH } else { c });
            }
            if sep {
                out.push(BACKSLASH);
                out.terminate();
            } else {
                last_normal = Some(at);
            }
        }
        i = if sep { e + 1 } else { e };
    }
    // The last component's trailing dots.
    if normalize && let Some(at) = last_normal {
        let mut w = out.w;
        while w > at && out.at(w - 1) == DOT {
            w -= 1;
        }
        if w != out.w {
            out.terminate();
            out.w = w;
        }
    }
    // What is left may be a drive alone, or look like one (`1:.`, run B39).
    if out.w == 2 && out.at(1) == COLON && out.cap >= 4 {
        out.push(BACKSLASH);
    }
    // An empty result is `\`, when there is room for it (run r2).
    if out.w == 0 && out.cap >= 2 {
        out.push(BACKSLASH);
    }
    out.terminate();
    Canon { len: out.w }
}

// ------------------------------------------------------------ the API

/// The length of a string within `cch` units, if it ends there.
pub fn strnlen(t: &(impl Text + ?Sized), cch: usize) -> Option<usize> {
    (0..cch).find(|&i| t.at(i) == NUL)
}

/// Do these options combine? A `FORCE_*` needs `ALLOW_LONG_PATHS` and
/// excludes the other, and `ALLOW_LONG_PATHS` excludes
/// `ENSURE_IS_EXTENDED_LENGTH_PATH`; other bits are ignored (run r2).
pub fn flags_ok(f: u32) -> bool {
    use flags::*;
    let force = f & (FORCE_ENABLE_LONG_NAME_PROCESS | FORCE_DISABLE_LONG_NAME_PROCESS);
    if force != 0
        && (f & ALLOW_LONG_PATHS == 0 || force == FORCE_ENABLE_LONG_NAME_PROCESS | FORCE_DISABLE_LONG_NAME_PROCESS)
    {
        return false;
    }
    !(f & ALLOW_LONG_PATHS != 0 && f & ENSURE_IS_EXTENDED_LENGTH_PATH != 0)
}

/// `PathCchAddBackslashEx`: the HRESULT, the terminator's position and the
/// units left after it.
pub fn add_backslash_ex(t: &mut (impl TextMut + ?Sized), cch: usize) -> (u32, Option<usize>, usize) {
    let Some(n) = strnlen(t, cch) else { return (hr::INSUFFICIENT_BUFFER, None, 0) };
    if n == 0 || t.at(n - 1) == BACKSLASH {
        return (hr::S_FALSE, Some(n), cch - n);
    }
    if n + 2 > cch {
        return (hr::INSUFFICIENT_BUFFER, None, 0);
    }
    t.put(n, BACKSLASH);
    t.put(n + 1, NUL);
    (hr::S_OK, Some(n + 1), cch - n - 1)
}

/// `PathCchAddBackslash`.
pub fn add_backslash(t: &mut (impl TextMut + ?Sized), cch: usize) -> u32 {
    add_backslash_ex(t, cch).0
}

/// `PathCchRemoveBackslashEx`.
pub fn remove_backslash_ex(t: &mut (impl TextMut + ?Sized), cch: usize) -> (u32, Option<usize>, usize) {
    let Some(n) = strnlen(t, cch) else { return (hr::E_INVALIDARG, None, 0) };
    if n > 0 && t.at(n - 1) == BACKSLASH {
        if is_root(t) {
            // The end is the root's own `\`.
            return (hr::S_FALSE, Some(n - 1), cch - n + 1);
        }
        t.put(n - 1, NUL);
        return (hr::S_OK, Some(n - 1), cch - n + 1);
    }
    (hr::S_FALSE, Some(n), cch - n)
}

/// `PathCchRemoveBackslash`.
pub fn remove_backslash(t: &mut (impl TextMut + ?Sized), cch: usize) -> u32 {
    remove_backslash_ex(t, cch).0
}

/// The extension `PathCchFindExtension` finds: the last `.` of the last
/// component, else the end.
fn extension_at(t: &(impl Text + ?Sized), n: usize) -> usize {
    let mut ext = n;
    for i in 0..n {
        match t.at(i) {
            BACKSLASH | SPACE => ext = n,
            DOT => ext = i,
            _ => {}
        }
    }
    ext
}

/// `PathCchFindExtension`: the extension's position (the end when there is
/// none).
pub fn find_extension(t: &(impl Text + ?Sized), cch: usize) -> (u32, Option<usize>) {
    if cch == 0 || cch > MAX_CCH {
        return (hr::E_INVALIDARG, None);
    }
    match strnlen(t, cch) {
        Some(n) => (hr::S_OK, Some(extension_at(t, n))),
        None => (hr::E_INVALIDARG, None),
    }
}

/// `PathCchRemoveExtension`.
pub fn remove_extension(t: &mut (impl TextMut + ?Sized), cch: usize) -> u32 {
    let (h, e) = find_extension(t, cch);
    let Some(e) = e else { return h };
    if t.len() >= MAX_PATH {
        return hr::E_INVALIDARG;
    }
    if t.at(e) == NUL {
        return hr::S_FALSE;
    }
    t.put(e, NUL);
    hr::S_OK
}

/// Is `ext` an extension `PathCch*Extension` accepts (an optional `.`,
/// then no `.`, `\` or space)? Its text without the dot, as (start, len).
fn ext_ok(ext: &(impl Text + ?Sized)) -> Option<(usize, usize)> {
    let n = ext.len();
    let s = usize::from(ext.at(0) == DOT);
    for i in s..n {
        if matches!(ext.at(i), DOT | BACKSLASH | SPACE) {
            return None;
        }
    }
    Some((s, n - s))
}

/// `PathCchAddExtension`: `S_FALSE` when the path has one already.
pub fn add_extension(t: &mut (impl TextMut + ?Sized), cch: usize, ext: &(impl Text + ?Sized)) -> u32 {
    if cch == 0 || cch > MAX_CCH {
        return hr::E_INVALIDARG;
    }
    let Some(n) = strnlen(t, cch) else { return hr::E_INVALIDARG };
    let Some((s, len)) = ext_ok(ext) else { return hr::E_INVALIDARG };
    if extension_at(t, n) != n {
        return hr::S_FALSE;
    }
    if len == 0 {
        return hr::S_OK;
    }
    if n + 1 + len + 1 > cch {
        return hr::INSUFFICIENT_BUFFER;
    }
    t.put(n, DOT);
    for k in 0..len {
        t.put(n + 1 + k, ext.at(s + k));
    }
    t.put(n + 1 + len, NUL);
    hr::S_OK
}

/// `PathCchRenameExtension`. As much of the extension is written as has room (run B39).
pub fn rename_extension(t: &mut (impl TextMut + ?Sized), cch: usize, ext: &(impl Text + ?Sized)) -> u32 {
    if cch == 0 || cch > MAX_CCH {
        return hr::E_INVALIDARG;
    }
    let Some(n) = strnlen(t, cch) else { return hr::E_INVALIDARG };
    let Some((s, len)) = ext_ok(ext) else { return hr::E_INVALIDARG };
    let e = extension_at(t, n);
    if len == 0 {
        if e != n {
            t.put(e, NUL);
        }
        return hr::S_OK;
    }
    let end = cch.min(e + 1 + len + 1) - 1;
    for i in e..end {
        t.put(i, if i == e { DOT } else { ext.at(s + i - e - 1) });
    }
    t.put(end, NUL);
    if end - e < 1 + len { hr::INSUFFICIENT_BUFFER } else { hr::S_OK }
}

/// `PathCchRemoveFileSpec`: like shlwapi's, except that a UNC root keeps
/// its share.
pub fn remove_file_spec(t: &mut (impl TextMut + ?Sized), cch: usize) -> u32 {
    if cch == 0 || cch > MAX_CCH {
        return hr::E_INVALIDARG;
    }
    let n = t.len();
    let r = root(t);
    let mut root_end = r.end().unwrap_or(0);
    // The root must end inside the buffer (run r2).
    if root_end >= cch {
        return hr::E_INVALIDARG;
    }
    if matches!(r, Root::Unc { .. } | Root::ExtUnc { .. }) && root_end > 2 && t.at(root_end - 1) == BACKSLASH {
        root_end -= 1;
    }
    if n <= root_end {
        return hr::S_FALSE;
    }
    let cut = crate::legacy::last_separator(t, root_end, n);
    // And so must the cut.
    if cut >= cch {
        return hr::E_INVALIDARG;
    }
    t.put(cut, NUL);
    hr::S_OK
}

/// `PathCchStripPrefix`: `\\?\X:` loses `\\?\`, `\\?\UNC\` becomes `\\`.
pub fn strip_prefix(t: &mut (impl TextMut + ?Sized), cch: usize) -> u32 {
    if cch == 0 || cch > MAX_CCH {
        return hr::E_INVALIDARG;
    }
    let skip = match root(t) {
        Root::ExtDrive { .. } => 4,
        Root::ExtUnc { .. } => 6,
        _ => return hr::S_FALSE,
    };
    let mut to = if skip == 6 {
        t.put(1, BACKSLASH);
        2
    } else {
        0
    };
    loop {
        let c = t.at(to + skip);
        t.put(to, c);
        if c == NUL {
            return hr::S_OK;
        }
        to += 1;
    }
}

/// `PathCchStripToRoot`.
pub fn strip_to_root(t: &mut (impl TextMut + ?Sized), cch: usize) -> u32 {
    if cch == 0 || cch > MAX_CCH {
        return hr::E_INVALIDARG;
    }
    let end = root(t).end().unwrap_or(0);
    if end >= cch {
        t.put(0, NUL);
        return hr::E_INVALIDARG;
    }
    crate::legacy::strip_root_core(t, true)
}

/// `PathCchCanonicalizeEx`. A buffer over the limit is emptied (run B39).
pub fn canonicalize_ex(out: &mut (impl TextMut + ?Sized), cch: usize, src: &(impl Text + ?Sized), f: u32) -> u32 {
    if cch == 0 {
        return hr::E_INVALIDARG;
    }
    if cch > MAX_CCH || !flags_ok(f) {
        out.put(0, NUL);
        return hr::E_INVALIDARG;
    }
    let long = f & flags::ALLOW_LONG_PATHS != 0;
    let ensure = f & flags::ENSURE_IS_EXTENDED_LENGTH_PATH != 0;
    let cap = if long { cch } else { cch.min(MAX_PATH) };
    let r = root(src);
    let pre = (long || ensure) && prefixable(r);
    let plen = match r {
        _ if !pre => 0,
        Root::Unc { .. } | Root::ExtUnc { .. } => 8,
        _ => 4,
    };
    let mut o = Out::new(out, cap);
    // `ENSURE_TRAILING_SLASH` canonicalizes the path with a `\` after it
    // (so its last component keeps its trailing dots, run r2).
    let n = src.len();
    let slash: &[u16] = &[BACKSLASH];
    let mut len = if f & flags::ENSURE_TRAILING_SLASH != 0 && n > 0 && src.at(n - 1) != BACKSLASH {
        let j = crate::legacy::Join { a: src, a_len: n, sep: false, b: slash };
        canon(&j, f, true, pre, &mut o).len
    } else {
        canon(src, f, true, pre, &mut o).len
    };
    if f & flags::ENSURE_TRAILING_SLASH != 0 && (len == 0 || o.at(len - 1) != BACKSLASH) {
        o.w = len;
        o.push(BACKSLASH);
        o.terminate();
        len += 1;
    }
    let too_long = if long { len >= MAX_CCH } else { len >= MAX_PATH };
    if !o.fits() || too_long {
        // It is the buffer that is too small below `MAX_PATH`, however long the path (run B39).
        let limit = too_long || o.need > MAX_PATH && (!long || cch == MAX_PATH);
        let h = if limit && cch >= MAX_PATH { hr::FILENAME_EXCED_RANGE } else { hr::INSUFFICIENT_BUFFER };
        out.put(0, NUL);
        return h;
    }
    // A long-path result that fits MAX_PATH loses its prefix again: `\\?\`
    // before a drive, `?\UNC\` inside `\\?\UNC\`.
    let drop_n = if plen == 8 { 6 } else { plen };
    if long && !ensure && pre && len - drop_n < MAX_PATH {
        let from = if plen == 8 {
            out.put(1, BACKSLASH);
            2
        } else {
            0
        };
        for k in from..=len - drop_n {
            let c = out.at(k + drop_n);
            out.put(k, c);
        }
        len -= drop_n;
        // A bare drive gains its `\` now.
        let drive_only = len == 2 && out.at(1) == COLON;
        if drive_only && len + 2 <= cch {
            out.put(len, BACKSLASH);
            out.put(len + 1, NUL);
        }
    }
    hr::S_OK
}

/// `PathCchCombineEx`: `a` and `b` joined as shlwapi's `PathCombine` joins
/// them, then canonicalized with the options.
///
/// With `ALLOW_LONG_PATHS` the path is first canonicalized as without it,
/// into `out`; only a result too long for that is made again, extended, in
/// `scratch` (at least `cch` units) and its string copied out (run r2).
pub fn combine_ex(
    out: &mut (impl TextMut + ?Sized),
    cch: usize,
    a: Option<&(impl Text + ?Sized)>,
    b: Option<&(impl Text + ?Sized)>,
    f: u32,
    scratch: &mut (impl TextMut + ?Sized),
) -> u32 {
    if cch == 0 || cch > MAX_CCH {
        return hr::E_INVALIDARG;
    }
    if !flags_ok(f) || (a.is_none() && b.is_none()) {
        out.put(0, NUL);
        return hr::E_INVALIDARG;
    }
    /// The options that say something of a long path alone.
    const LONG: u32 =
        flags::ALLOW_LONG_PATHS | flags::FORCE_ENABLE_LONG_NAME_PROCESS | flags::FORCE_DISABLE_LONG_NAME_PROCESS;
    let long = f & flags::ALLOW_LONG_PATHS != 0;
    let Some(h) = combine_into(out, cch, a, b, f & !LONG) else {
        out.put(0, NUL);
        return hr::E_INVALIDARG;
    };
    if !long || h != hr::FILENAME_EXCED_RANGE {
        return h;
    }
    let h = combine_into(scratch, cch, a, b, f).unwrap_or(hr::E_INVALIDARG);
    if hr::failed(h) {
        out.put(0, NUL);
        return h;
    }
    let n = scratch.len();
    for i in 0..=n {
        out.put(i, scratch.at(i));
    }
    h
}

fn combine_into(
    dst: &mut (impl TextMut + ?Sized),
    cch: usize,
    a: Option<&(impl Text + ?Sized)>,
    b: Option<&(impl Text + ?Sized)>,
    f: u32,
) -> Option<u32> {
    let empty: &[u16] = &[];
    match (a, b) {
        (Some(a), Some(b)) => crate::legacy::joined(a, b, true).map(|j| canonicalize_ex(dst, cch, &j, f)),
        (Some(a), None) => crate::legacy::joined(a, empty, true).map(|j| canonicalize_ex(dst, cch, &j, f)),
        (None, Some(b)) => crate::legacy::joined(empty, b, true).map(|j| canonicalize_ex(dst, cch, &j, f)),
        (None, None) => None,
    }
}

/// `PathCchAppendEx` into `out`, the path's own text being `path` (the
/// caller copies it first, since `out` is the same buffer). A `more` with
/// one leading `\` is relative, as `PathAppend` reads it.
pub fn append_ex(
    out: &mut (impl TextMut + ?Sized),
    cch: usize,
    path: &(impl Text + ?Sized),
    more: Option<&(impl Text + ?Sized)>,
    f: u32,
    scratch: &mut (impl TextMut + ?Sized),
) -> u32 {
    match more {
        Some(m) if root(m) == Root::Rooted => {
            let rest = crate::legacy::Skip { t: m, n: 1 };
            combine_ex(out, cch, Some(path), Some(&rest), f, scratch)
        }
        Some(m) => combine_ex(out, cch, Some(path), Some(m), f, scratch),
        None => combine_ex(out, cch, Some(path), None::<&[u16]>, f, scratch),
    }
}

/// `PathCchCanonicalize`: the options none.
pub fn canonicalize_cch(out: &mut (impl TextMut + ?Sized), cch: usize, src: &(impl Text + ?Sized)) -> u32 {
    canonicalize_ex(out, cch, src, 0)
}
