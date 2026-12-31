//! shlwapi's URL functions but the escaping (M11, D1324): the parts of a URL,
//! RFC 3986's resolution with the exceptions Learn names, file URLs, and the
//! repairs of a URL a person typed.
//!
//! Everything works on slices of the caller's. A buffer of [`bound`] units is
//! room for any result, and what a function returns is the units it wrote.
//! Rules Learn does not state are marked "inferred".

use crate::text::{
    BACKSLASH, COLON, DOT, NUL, QUESTION, SLASH, SPACE, Text, TextMut, is_letter, starts_with_ci, upper,
};
use crate::url::{
    self, HASH, PERCENT, Scheme, URL_DONT_ESCAPE_EXTRA_INFO, URL_ESCAPE_AS_UTF8, URL_ESCAPE_PERCENT,
    URL_ESCAPE_SPACES_ONLY,
};

pub const URL_UNESCAPE: u32 = 0x1000_0000;
pub const URL_ESCAPE_UNSAFE: u32 = 0x2000_0000;
pub const URL_PLUGGABLE_PROTOCOL: u32 = 0x4000_0000;
pub const URL_DONT_SIMPLIFY: u32 = 0x0800_0000;
/// `URL_UNESCAPE_AS_UTF8`.
pub const AS_UTF8: u32 = URL_ESCAPE_AS_UTF8;
/// `URL_DONT_UNESCAPE_EXTRA_INFO`.
pub const DONT_UNESCAPE_EXTRA_INFO: u32 = URL_DONT_ESCAPE_EXTRA_INFO;

const PIPE: u16 = b'|' as u16;
const AT: u16 = b'@' as u16;

/// Room for any result made of `n` units: nine for one that becomes three
/// escaped UTF-8 bytes, and what a file URL adds.
pub fn bound(n: usize) -> usize {
    9 * n + 32
}

/// Units appended to a buffer; what is past its end is dropped.
struct Out<'a> {
    buf: &'a mut [u16],
    n: usize,
}

impl Out<'_> {
    fn push(&mut self, u: u16) {
        if let Some(b) = self.buf.get_mut(self.n) {
            *b = u;
            self.n += 1;
        }
    }

    fn all(&mut self, units: impl IntoIterator<Item = u16>) {
        units.into_iter().for_each(|u| self.push(u));
    }

    fn str(&mut self, s: &str) {
        self.all(s.bytes().map(u16::from));
    }

    fn percent(&mut self, b: u8) {
        url::percent(b, &mut |u| self.push(u));
    }
}

fn lower(c: u16) -> u16 {
    if (0x41..=0x5A).contains(&c) { c + 0x20 } else { c }
}

fn slash(c: u16) -> bool {
    c == SLASH || c == BACKSLASH
}

/// `C:` or `C|` at `i`, and nothing or a slash after it.
fn is_drive(t: &[u16], i: usize) -> bool {
    is_letter(t.at(i))
        && matches!(t.at(i + 1), COLON | PIPE)
        && (slash(t.at(i + 2)) || matches!(t.at(i + 2), NUL | QUESTION | HASH))
}

/// The names of `URL_SCHEME` from 1 on, in its order; an empty name has no
/// scheme of its own.
const SCHEMES: [&str; 26] = [
    "ftp",
    "http",
    "gopher",
    "mailto",
    "news",
    "nntp",
    "telnet",
    "wais",
    "file",
    "mk",
    "https",
    "shell",
    "snews",
    "local",
    "javascript",
    "vbscript",
    "about",
    "res",
    "ms-shell-rooted",
    "ms-shell-idlist",
    "hcp",
    "",
    "*",
    "search-ms",
    "search",
    "knownfolder",
];

/// Is `t`'s first `n` units `name`, without case?
fn named(t: &(impl Text + ?Sized), n: usize, name: &str) -> bool {
    name.len() == n && n > 0 && starts_with_ci(t, 0, name)
}

/// `ParseURL`: the scheme's length, where the suffix starts and the
/// `URL_SCHEME`, 0 for one it does not name. `None` without a scheme. A file
/// URL's slashes before a drive are no part of the suffix (Learn's output;
/// the third slash is inferred), nor are its first two, nor the third of four (run B38).
pub fn parse(t: &[u16]) -> Option<(usize, usize, i32)> {
    let (s, at) = url::scheme(t);
    if at == 0 {
        return None;
    }
    let number = SCHEMES.iter().position(|name| named(t, at - 1, name)).map_or(0, |i| i as i32 + 1);
    let mut suffix = at;
    if s == Scheme::File && t.at(at) == SLASH && t.at(at + 1) == SLASH {
        suffix += 2;
        if t.at(suffix) == SLASH && (t.at(suffix + 1) == SLASH || is_drive(t, suffix + 1)) {
            suffix += 1;
        }
    }
    Some((at - 1, suffix, number))
}

/// Is it a URL: does it have a scheme?
pub fn is_url(t: &[u16]) -> bool {
    url::scheme(t).1 != 0
}

/// Schemes whose URL always names a host, so that one of a host alone gets the
/// path `/` (RFC 3986, 6.2.3).
const HOSTS: [&str; 4] = ["http", "https", "ftp", "gopher"];

/// The schemes whose URLs are opaque: a list, against Learn's "a URL that has a
/// scheme that is not followed by two slashes", for `news:a` and a scheme that
/// Windows does not know are not opaque there (run 51923981536), nor are `mk`
/// and `res` (run 52106714478, which shows `vbscript` and `shell`).
const OPAQUE: [&str; 5] = ["mailto", "about", "javascript", "vbscript", "shell"];

/// The schemes whose URLs leave no history: `about` and `javascript`, and not
/// `mailto` (run 51923981536), and `vbscript` (run 52106714478).
pub const NO_HISTORY: [&str; 3] = ["about", "javascript", "vbscript"];

/// Is its scheme one of [`OPAQUE`], without two slashes after it (Learn)?
pub fn is_opaque(t: &(impl Text + ?Sized)) -> bool {
    let (_, at) = url::scheme(t);
    has_scheme(t, &OPAQUE) && !(t.at(at) == SLASH && t.at(at + 1) == SLASH)
}

/// Is its scheme one of these?
pub fn has_scheme(t: &(impl Text + ?Sized), names: &[&str]) -> bool {
    let (_, at) = url::scheme(t);
    at != 0 && names.iter().any(|n| named(t, at - 1, n))
}

/// Where the first `?` or `#` is, or the end.
fn extra(t: &[u16], from: usize) -> usize {
    (from..t.len()).find(|&i| matches!(t[i], QUESTION | HASH)).unwrap_or(t.len())
}

/// `UrlGetLocation`: where the first `#` of a URL is, which an opaque one and a text
/// without a scheme do not have (runs B38 and B39). Learn has "a ? or # character", but
/// Windows does not answer the `?` of a file URL without a `#` (run 52106714478).
pub fn location(t: &(impl Text + ?Sized)) -> Option<usize> {
    if url::scheme(t).1 == 0 || is_opaque(t) {
        return None;
    }
    let mut i = 0;
    loop {
        match t.at(i) {
            NUL => return None,
            HASH => return Some(i),
            _ => i += 1,
        }
    }
}

/// Does the path of the URL end with a slash? One of a host alone is `/`, and a scheme alone
/// counts as well; a text without a scheme is no URL (run B39).
pub fn is_directory(t: &[u16]) -> bool {
    let (end, p) = (extra(t, 0), split(t));
    if p.scheme.is_empty() || p.whole {
        return !p.scheme.is_empty() && p.path_is_empty();
    }
    t[end - 1] == SLASH || end == p.scheme.len() + 1 || (p.authority.is_some() && p.path_is_empty())
}

pub fn has_query(t: &[u16]) -> bool {
    t[..t.iter().position(|&c| c == HASH).unwrap_or(t.len())].contains(&QUESTION)
}

/// A URL in parts, each a piece of the text it was split from. The path is
/// the pieces one after another.
#[derive(Clone, Copy, Debug, Default)]
struct Parts<'a> {
    /// Without its colon, empty for none.
    scheme: &'a [u16],
    /// [`is_opaque`].
    opaque: bool,
    /// There is no hierarchy: `path` is all of the rest, extra parts included.
    whole: bool,
    /// Where the rooted path starts in `path`: after the file's name and `::`
    /// in `mk:@MSITStore:D:\x.chm::/a/b`, else 0.
    root: usize,
    /// Is a backslash a slash?
    dos: bool,
    /// Is the path made of the base's folder and a relative path?
    merged: bool,
    authority: Option<&'a [u16]>,
    path: [&'a [u16]; 2],
    query: Option<&'a [u16]>,
    fragment: Option<&'a [u16]>,
}

impl Parts<'_> {
    fn is_file(&self) -> bool {
        named(self.scheme, self.scheme.len(), "file")
    }

    fn has_root(&self) -> bool {
        HOSTS.iter().any(|s| named(self.scheme, self.scheme.len(), s))
    }

    fn path_is_empty(&self) -> bool {
        self.path.iter().all(|p| p.is_empty())
    }
}

const ONE_SLASH: &[u16] = &[SLASH];

fn split(t: &[u16]) -> Parts<'_> {
    split_as(t, false)
}

/// [`split`], where `dos` says whether a backslash is a slash in a text without a scheme: as
/// in the URL that it is relative to, and not in one of its own (run B39).
fn split_as(t: &[u16], dos: bool) -> Parts<'_> {
    let (s, at) = url::scheme(t);
    let mut p = Parts { scheme: &t[..at.saturating_sub(1)], ..Parts::default() };
    p.dos = matches!(s, Scheme::File | Scheme::Http) || p.has_root() || (s == Scheme::None && dos);
    let sep = |i: usize| t.at(i) == SLASH || (p.dos && t.at(i) == BACKSLASH);
    let double = sep(at) && sep(at + 1);
    let end = extra(t, at);
    p.opaque = is_opaque(t);
    // A path without a slash after `http:` is still a path.
    if at != 0 && !double && s != Scheme::File && !p.has_root() {
        if named(p.scheme, p.scheme.len(), "mk") {
            p.root = t[at..end].windows(2).position(|w| w == [COLON; 2]).map_or(0, |i| i + 2);
        }
        if !sep(at + p.root) {
            p.whole = true;
            p.path[0] = &t[at..];
            return p;
        }
    }
    if t.at(end) == QUESTION {
        let hash = (end..t.len()).find(|&i| t[i] == HASH).unwrap_or(t.len());
        p.query = Some(&t[end + 1..hash]);
        p.fragment = t.get(hash + 1..);
    } else {
        p.fragment = t.get(end + 1..);
    }
    let authority_end = |from: usize| (from..end).find(|&i| sep(i)).unwrap_or(end);
    if s == Scheme::File {
        let k = (at..end).take_while(|&i| sep(i)).count();
        let from = at + k;
        p.authority = Some(&[]);
        if k == 0 && !is_drive(t, from) {
            // `file:a` stays as it is (run B39).
            p.authority = None;
            p.path[0] = &t[from..end];
        } else if is_drive(t, from) {
            p.path = [ONE_SLASH, &t[from..end]];
        } else if k == 2 || k > 3 {
            // A server; more than three slashes are a UNC path's own
            // (inferred).
            let host = authority_end(from);
            if !named(&t[from..host], host - from, "localhost") {
                p.authority = Some(&t[from..host]);
            }
            p.path[0] = &t[host..end];
        } else {
            p.path[0] = &t[from - 1..end];
        }
    } else if double {
        let host = authority_end(at + 2);
        p.authority = Some(&t[at + 2..host]);
        p.path[0] = &t[host..end];
    } else {
        p.path[0] = &t[at..end];
    }
    p
}

/// Learn's "." and ".." as navigation, in place: what is left of the path. A
/// path that begins with one of them stays exactly as it is (Learn, and run
/// 51923981536), unless it is `whole`: then nothing is above its start. A ".."
/// above the root goes (RFC 3986, 5.2.4, and the run); one above a path without
/// a root stays, for its base is not known yet (inferred). A drive is not left.
fn simplify(p: &mut [u16], whole: bool) -> usize {
    let n = p.len();
    let root = if p.at(0) == SLASH && is_drive(p, 1) { 3 } else { 0 };
    let start = root + usize::from(p.at(root) == SLASH);
    let dots = |p: &[u16], a: usize, b: usize| match b - a {
        1 => usize::from(p[a] == DOT),
        2 if p[a] == DOT && p[a + 1] == DOT => 2,
        _ => 0,
    };
    let end_of = |p: &[u16], from: usize| (from..n).find(|&i| p[i] == SLASH).unwrap_or(n);
    if start >= n || (!whole && dots(p, start, end_of(p, start)) != 0) {
        return n;
    }
    let (mut read, mut write, mut depth) = (start, start, 0);
    loop {
        let end = end_of(p, read);
        match dots(p, read, end) {
            1 => {}
            2 if depth == 0 && (whole || start != 0) => {}
            2 if depth > 0 => {
                depth -= 1;
                // Back over the slash and the folder before it.
                write -= 1;
                while write > start && p[write - 1] != SLASH {
                    write -= 1;
                }
            }
            d => {
                depth += usize::from(d == 0);
                p.copy_within(read..end, write);
                write += end - read;
                if end < n {
                    p[write] = SLASH;
                    write += 1;
                }
            }
        }
        if end == n {
            return write;
        }
        read = end + 1;
    }
}

/// Learn's unsafe characters, an ampersand (run B39), a space and controls (inferred), and a backquote
/// where Learn prints an apostrophe: RFC 1738's list, which it repeats, has
/// that one (inferred).
fn is_unsafe(c: u16) -> bool {
    c <= SPACE
        || c == 0x7F
        || (c < 0x7F
            && matches!(
                c as u8,
                b'&' | b'<' | b'>' | b'"' | b'#' | b'{' | b'}' | b'|' | b'\\' | b'^' | b'[' | b']' | b'`'
            ))
}

/// Append a part, escaped as the flags say. `URL_ESCAPE_PERCENT` and
/// `URL_ESCAPE_AS_UTF8` alone escape nothing (run 52106714478): they change
/// what the two flags that escape do.
fn escaped(out: &mut Out<'_>, t: &[u16], flags: u32, opaque: bool) {
    let flags = if flags & (URL_ESCAPE_UNSAFE | URL_ESCAPE_SPACES_ONLY) == 0 { 0 } else { flags };
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        i += 1;
        if c >= 0x80 && flags & AS_UTF8 != 0 {
            i += url::utf8(c, t.at(i), &mut |u| out.push(u), &mut 0) - 1;
        } else if c == PERCENT && flags & URL_ESCAPE_PERCENT != 0 {
            out.percent(b'%');
        } else if flags & URL_ESCAPE_SPACES_ONLY != 0 {
            if c == SPACE && !opaque { out.percent(b' ') } else { out.push(c) }
        } else if flags & URL_ESCAPE_UNSAFE != 0 && (is_unsafe(c) || (0x80..0x100).contains(&c)) {
            out.percent(c as u8);
        } else {
            out.push(c);
        }
    }
}

/// The host without the port that its scheme has anyway: run 52106714478 shows
/// it for `http` and 80, the others are RFC 3986's (6.2.3; inferred).
fn without_default_port<'a>(scheme: &[u16], host: &'a [u16]) -> &'a [u16] {
    let port = [":80", ":443", ":21", ":70"].into_iter().zip(HOSTS).find(|(_, s)| named(scheme, scheme.len(), s));
    port.and_then(|(p, _)| {
        let at = host.len().checked_sub(p.len())?;
        starts_with_ci(host, at, p).then(|| &host[..at])
    })
    .unwrap_or(host)
}

/// Write the URL in canonical form; `scratch` has room for its path.
fn write(p: &Parts<'_>, flags: u32, scratch: &mut [u16], out: &mut Out<'_>) {
    if !p.scheme.is_empty() {
        out.all(p.scheme.iter().map(|&c| lower(c)));
        out.push(COLON);
    }
    if p.whole {
        for (mark, part) in
            [(None, Some(p.path[0])), (None, Some(p.path[1])), (Some(QUESTION), p.query), (Some(HASH), p.fragment)]
        {
            if let Some(part) = part {
                out.all(mark);
                escaped(out, part, flags, p.opaque);
            }
        }
        return;
    }
    if let Some(a) = p.authority {
        out.all([SLASH, SLASH]);
        // The host has no case; the user's name has (RFC 3986, 6.2.2.1).
        let host = a.iter().rposition(|&c| c == AT).map_or(0, |i| i + 1);
        out.all(a[..host].iter().copied());
        // Without a scheme it is no host yet (run B39).
        let kept = |c| if p.scheme.is_empty() { c } else { lower(c) };
        out.all(without_default_port(p.scheme, &a[host..]).iter().map(|&c| kept(c)));
    }
    let mut path = Out { buf: scratch, n: 0 };
    let units = p.path.iter().flat_map(|s| s.iter().copied());
    path.all(units.map(|c| if p.dos && c == BACKSLASH { SLASH } else { c }));
    let n = path.n;
    let path = &mut scratch[..n];
    if p.is_file() && path.at(0) == SLASH && is_drive(path, 1) {
        path[2] = COLON;
    }
    if path.is_empty() && p.authority.is_some() {
        out.push(SLASH);
    }
    // A text of its own without a scheme loses the dots it begins with, is a slash when it
    // has nothing else, and a backslash at its start is one (run B39).
    let alone = p.scheme.is_empty() && p.authority.is_none() && !p.merged;
    let mut dots = 0;
    if alone && path.at(0) == BACKSLASH {
        path[0] = SLASH;
    }
    if alone && flags & URL_DONT_SIMPLIFY == 0 {
        while path.at(dots) == DOT && path.at(dots + 1) == SLASH {
            dots += 2;
        }
        dots += usize::from(path[dots..] == [DOT]);
        if dots == n && n > 0 {
            out.push(SLASH);
        }
    }
    let path = &mut path[dots..];
    let n = n - dots;
    let plain = flags & URL_DONT_SIMPLIFY != 0
        || (flags & URL_PLUGGABLE_PROTOCOL != 0 && !SCHEMES.iter().any(|s| named(p.scheme, p.scheme.len(), s)));
    let root = p.root.min(n);
    // Windows does not keep the dots before a path that it merged itself
    // (`http://a` and `../b`), nor those of `http:../a` (run 51923981536). A
    // merged path without a root keeps them (inferred).
    let rooted = path.at(root) == SLASH;
    let whole = if rooted { p.merged } else { p.has_root() };
    let n = if plain { n } else { root + simplify(&mut path[root..], whole) };
    escaped(out, &path[..n], flags, p.opaque);
    if alone && dots_last(&path[..n]) {
        out.push(SLASH);
    }
    // `URL_ESCAPE_UNSAFE` leaves the query as it is (run 52106714478), and the
    // fragment (inferred); Learn has `URL_DONT_ESCAPE_EXTRA_INFO` "used with
    // URL_ESCAPE_SPACES_ONLY", which escapes both.
    let extra = flags & URL_DONT_ESCAPE_EXTRA_INFO == 0 && flags & URL_ESCAPE_SPACES_ONLY != 0;
    let flags = if extra { flags } else { 0 };
    if let Some(q) = p.query {
        out.push(QUESTION);
        escaped(out, q, flags, p.opaque);
    }
    if let Some(f) = p.fragment {
        out.push(HASH);
        escaped(out, f, flags, p.opaque);
    }
}

fn hex(c: u16) -> Option<u8> {
    char::from_u32(u32::from(c)).and_then(|c| c.to_digit(16)).map(|d| d as u8)
}

/// The byte of an escape sequence at `i`.
fn sequence(t: &[u16], i: usize) -> Option<u8> {
    (t.at(i) == PERCENT).then_some(())?;
    Some(hex(t.at(i + 1))? << 4 | hex(t.at(i + 2))?)
}

/// `UrlUnescape`: the units of `t` with their escape sequences decoded, to
/// `push`. `keep` says which bytes stay sequences; one for NUL always does
/// (inferred), and `%` without two digits is only a `%`. A byte is a unit of
/// its own, or with `URL_UNESCAPE_AS_UTF8` a part of a UTF-8 character;
/// U+FFFD stands for what is none (inferred).
pub fn unescape(t: &[u16], flags: u32, keep: impl Fn(u8) -> bool, mut push: impl FnMut(u16)) {
    let stop = if flags & DONT_UNESCAPE_EXTRA_INFO != 0 { extra(t, 0) } else { t.len() };
    let mut i = 0;
    while i < t.len() {
        let Some(b) = sequence(t, i).filter(|&b| i < stop && b != 0 && !keep(b)) else {
            push(t[i]);
            i += 1;
            continue;
        };
        if b < 0x80 || flags & AS_UTF8 == 0 {
            push(u16::from(b));
            i += 3;
            continue;
        }
        let size = b.leading_ones() as usize;
        let mut bytes = [b, 0, 0, 0];
        let ok = (2..=4).contains(&size)
            && (1..size).all(|k| {
                sequence(t, i + 3 * k).is_some_and(|b| {
                    bytes[k] = b;
                    true
                })
            });
        match core::str::from_utf8(&bytes[..if ok { size } else { 1 }]) {
            Ok(s) => {
                s.encode_utf16().for_each(&mut push);
                i += 3 * size;
            }
            Err(_) => {
                push(0xFFFD);
                i += 3;
            }
        }
    }
}

/// Does it begin with a drive, whatever comes after it (run B39)?
pub fn has_drive(t: &(impl Text + ?Sized)) -> bool {
    is_letter(t.at(0)) && matches!(t.at(1), COLON | PIPE)
}

/// Is it a DOS path with a drive or a server?
fn is_dos_path(t: &[u16]) -> bool {
    has_drive(t) || (t.at(0) == BACKSLASH && t.at(1) == BACKSLASH)
}

/// A URL made ready to be split: no blanks or controls around it, no tabs or
/// line ends in it (both inferred), its sequences decoded with `URL_UNESCAPE`,
/// those of `?` and `#` too (run 52106714478, against Learn). With `path`, a DOS path becomes its file
/// URL. `out` has [`bound`] units.
pub fn clean(t: &[u16], flags: u32, path: bool, scratch: &mut [u16], out: &mut [u16]) -> usize {
    let start = t.iter().position(|&c| c > SPACE).unwrap_or(t.len());
    let end = t.iter().rposition(|&c| c > SPACE).map_or(start, |i| i + 1);
    let t = &t[start..end];
    if has_drive(t) || (path && is_dos_path(t)) {
        return from_path(t, scratch, out);
    }
    let mut out = Out { buf: out, n: 0 };
    let mut push = |c: u16| {
        if !matches!(c, 9 | 10 | 13) {
            out.push(c);
        }
    };
    if flags & URL_UNESCAPE != 0 {
        unescape(t, flags & AS_UTF8, |_| false, push);
    } else {
        t.iter().for_each(|&c| push(c));
    }
    out.n
}

/// `UrlCombine` of two [`clean`] URLs, and `UrlCanonicalize` with an empty
/// `base`: RFC 3986, 5.2.2 (not strict: a scheme that is the base's own does
/// not make a URL absolute when no slashes follow it, but for a base without a
/// hierarchy), then the canonical form. Windows departs from the RFC twice (run
/// 51923981536): an empty text is the base's folder, and a path after an opaque
/// base is appended to it (`mailto:a` and `b` are `mailto:ab`). A path after a base
/// that has neither root nor slashes replaces all of it but the scheme (`odd:a/b`
/// and `c` are `odd:c`, run 52106714478); without a scheme it is nothing beside a path, and
/// the answer beside an empty text (run B39). A help file's
/// page is relative to the pages of its file (known only from Wine's
/// behaviour). `scratch` has room for both.
pub fn combine(base: &[u16], relative: &[u16], flags: u32, scratch: &mut [u16], out: &mut [u16]) -> usize {
    let mut out = Out { buf: out, n: 0 };
    let b = split(base);
    let loose = !base.is_empty()
        && b.scheme.is_empty()
        && b.authority.is_none()
        && !matches!(b.path[0].at(0), SLASH | BACKSLASH);
    if loose && (relative.is_empty() || split(relative).path[0].at(0) != 0) {
        write(&split(if relative.is_empty() { base } else { relative }), flags, scratch, &mut out);
        return out.n;
    }
    let mut r = split_as(relative, b.dos);
    if !r.scheme.is_empty() && r.authority.is_none() && !(b.whole || b.root != 0) && r.scheme.len() == b.scheme.len() {
        let same = r.scheme.iter().zip(b.scheme).all(|(&x, &y)| lower(x) == lower(y));
        if same {
            r = split_as(&relative[r.scheme.len() + 1..], b.dos);
        }
    }
    if base.is_empty() || !r.scheme.is_empty() {
        write(&r, flags, scratch, &mut out);
        return out.n;
    }
    if b.opaque && r.authority.is_none() && (relative.is_empty() || !r.path_is_empty()) {
        let u = Parts { path: [b.path[0], relative], ..b };
        write(&u, flags, scratch, &mut out);
        return out.n;
    }
    let mut u = b;
    u.fragment = r.fragment;
    let sep = |c: u16| c == SLASH || (b.dos && c == BACKSLASH);
    let folder = |p: &[u16]| p.iter().rposition(|&c| sep(c)).map_or(0, |i| i + 1);
    if b.whole && r.authority.is_none() && !sep(r.path[0].at(0)) {
        let all = b.path[0];
        let end = extra(all, 0);
        let end = match (r.path_is_empty(), r.query) {
            (true, Some(_)) => end,
            (true, None) if !relative.is_empty() => all.iter().position(|&c| c == HASH).unwrap_or(all.len()),
            _ => 0,
        };
        u.path = [&all[..end], r.path[0]];
        u.query = r.query;
        write(&u, flags, scratch, &mut out);
        return out.n;
    }
    if r.authority.is_some() {
        u = Parts { scheme: b.scheme, dos: b.dos, ..r };
    } else if r.path_is_empty() && !relative.is_empty() {
        u.query = r.query.or(b.query);
    } else {
        u.query = r.query;
        u.whole = false;
        u.merged = !sep(r.path[0].at(0));
        let [head, tail] = b.path;
        if sep(r.path[0].at(0)) {
            // A rooted path stays on the base's drive (inferred).
            let drive = if b.is_file() && head.len() == 1 && is_drive(tail, 0) { &tail[..2] } else { &[][..] };
            u.path = if !drive.is_empty() {
                // "/C:" and the path, which has room for one piece more
                // through the scratch buffer.
                return with_folder(&u, drive, r.path[0], flags, scratch, &mut out);
            } else {
                [&head[..b.root], r.path[0]]
            };
        } else {
            u.path = if !tail.is_empty() {
                // A file URL's slash and its path.
                return with_folder(&u, &tail[..folder(tail)], r.path[0], flags, scratch, &mut out);
            } else if head.is_empty() && b.authority.is_some() {
                [ONE_SLASH, r.path[0]]
            } else {
                [&head[..folder(head)], r.path[0]]
            };
        }
    }
    write(&u, flags, scratch, &mut out);
    out.n
}

/// A file URL's path of three pieces: the slash, `a` and `b`.
fn with_folder(u: &Parts<'_>, a: &[u16], b: &[u16], flags: u32, scratch: &mut [u16], out: &mut Out<'_>) -> usize {
    let (joined, rest) = scratch.split_at_mut(1 + a.len() + b.len());
    let mut j = Out { buf: joined, n: 0 };
    j.push(SLASH);
    j.all(a.iter().chain(b).copied());
    let u = Parts { path: [&*joined, &[]], ..*u };
    write(&u, flags, rest, out);
    out.n
}

/// `UrlCreateFromPath`: the file URL of a DOS path without the blanks around it. The `\\?\`
/// prefix, which Learn says it does not support, is a server's name. Characters a URL gives
/// a meaning, or that are unsafe, are escaped; what is past Latin-1 is not (inferred, as
/// `UrlEscape` does, D962). Dots are simplified ("a canonicalized URL", Learn), those left
/// at the end get a slash, and so does a server alone (all in runs B38 and B39). `scratch` has
/// room for the path.
pub fn from_path(t: &[u16], scratch: &mut [u16], out: &mut [u16]) -> usize {
    let start = t.iter().position(|&c| c > SPACE).unwrap_or(t.len());
    let t = &t[start..t.iter().rposition(|&c| c > SPACE).map_or(start, |i| i + 1)];
    let mut out = Out { buf: out, n: 0 };
    let (unc, drive) = (slash(t.at(0)) && slash(t.at(1)), has_drive(t));
    out.str(if unc {
        if has_drive(&t[2..]) { "file:/" } else { "file:" }
    } else if drive {
        "file:///"
    } else if slash(t.at(0)) {
        "file://"
    } else {
        "file:"
    });
    let mut path = Out { buf: scratch, n: 0 };
    path.all(t.iter().map(|&c| if c == BACKSLASH { SLASH } else { c }));
    let n = path.n;
    // The dots after the drive, or after the server.
    let skip = if unc {
        (2..n).find(|&i| scratch[i] == SLASH).unwrap_or(n)
    } else if drive {
        2
    } else {
        0
    };
    let n = skip + simplify(&mut scratch[skip..n], false);
    for &c in &scratch[..n] {
        match c {
            PERCENT | QUESTION => out.percent(c as u8),
            _ if is_unsafe(c) || (0x80..0x100).contains(&c) => out.percent(c as u8),
            _ => out.push(c),
        }
    }
    if (unc && skip == n) || dots_last(&scratch[..n]) {
        out.push(SLASH);
    }
    out.n
}

/// Is the last segment of a path `.` or `..`?
fn dots_last(path: &[u16]) -> bool {
    let from = path.iter().rposition(|&c| c == SLASH).map_or(0, |i| i + 1);
    matches!(path[from..], [DOT] | [DOT, DOT])
}

/// `PathCreateFromUrl`: the DOS path of a file URL as it was given, without its
/// query but with its fragment; a slash alone is no path, and one that was a sequence stays
/// one (all in run B39). `None` for another URL.
pub fn to_path(t: &[u16], out: &mut [u16]) -> Option<usize> {
    if url::scheme(t).0 != Scheme::File {
        return None;
    }
    let p = split(&t[..t.iter().position(|&c| c == QUESTION).unwrap_or(t.len())]);
    let mut out = Out { buf: out, n: 0 };
    let host = p.authority.unwrap_or(&[]);
    let decoded = |piece: &[u16], out: &mut Out<'_>| {
        for run in piece.chunk_by(|&a, &b| slash(a) == slash(b)) {
            if slash(run[0]) {
                out.all(run.iter().map(|_| BACKSLASH));
            } else {
                unescape(run, 0, |_| false, |c| out.push(c));
            }
        }
    };
    // `C|x` is no server but a drive (run B39).
    let from = if has_drive(host) { 0 } else { host.len() };
    if !host.is_empty() {
        out.all((from > 0).then_some([BACKSLASH; 2]).into_iter().flatten());
        decoded(host, &mut out);
    }
    if p.path[1].is_empty() && p.path[0].len() <= 1 && p.fragment.is_none() {
        return Some(out.n);
    }
    // The slash before a drive or a relative path is only the URL's.
    let rooted = p.path[1].is_empty() && !(host.is_empty() && is_drive(p.path[0], 1));
    let first = if rooted { p.path[0] } else { p.path[0].get(1..).unwrap_or(&[]) };
    let from = if from == 0 { 0 } else { out.n };
    decoded(first, &mut out);
    decoded(p.path[1], &mut out);
    if let Some(fragment) = p.fragment {
        out.push(HASH);
        decoded(fragment, &mut out);
    }
    let n = out.n;
    if has_drive(&out.buf[from..n]) {
        out.buf[from + 1] = COLON;
    }
    Some(n)
}

/// `URL_PART`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Scheme,
    HostName,
    UserName,
    Password,
    Port,
    Query,
}

impl Part {
    pub fn from_number(n: u32) -> Option<Part> {
        use Part::*;
        [Scheme, HostName, UserName, Password, Port, Query].get((n as usize).checked_sub(1)?).copied()
    }
}

/// `UrlGetPart`: the part of the URL and the scheme that
/// `URL_PARTFLAG_KEEPSCHEME` puts before it, empty for none: a scheme, a query
/// and the host that a file URL does not name get none. The part is empty when
/// its place in the URL is, and when there is no scheme, host or query. A user,
/// a password or a port that is not there is `E_INVALIDARG`, and `E_FAIL` in a
/// URL that cannot have them (all in run 51923981536). One whose scheme Windows
/// does not know gives no user (run 52106714478); that it is `E_FAIL`, and that
/// it is so for the host and port too, is inferred.
pub fn part(t: &[u16], which: Part) -> Result<(&[u16], &[u16]), u32> {
    use crate::hr::{E_FAIL, E_INVALIDARG};
    let p = split(t);
    let of_host = !matches!(which, Part::Scheme | Part::Query);
    let authority = match p.authority {
        _ if of_host && !SCHEMES.iter().any(|s| named(p.scheme, p.scheme.len(), s)) => return Err(E_FAIL),
        None if of_host => return Err(E_FAIL),
        Some(_) if p.is_file() && of_host && which != Part::HostName => return Err(E_FAIL),
        a => a.unwrap_or(&[]),
    };
    let (user, server) = match authority.iter().rposition(|&c| c == AT) {
        Some(i) => (Some(&authority[..i]), &authority[i + 1..]),
        None => (None, authority),
    };
    let password = user.and_then(|u| u.iter().position(|&c| c == COLON));
    // The colons in the brackets of an IPv6 address are no port's.
    let bracket = server.iter().rposition(|&c| c == b']' as u16).unwrap_or(0);
    let port = server[bracket..].iter().position(|&c| c == COLON).map(|i| bracket + i);
    let found = match which {
        Part::Scheme => Some(p.scheme),
        Part::HostName => Some(&server[..port.unwrap_or(server.len())]),
        Part::UserName => user.map(|u| &u[..password.unwrap_or(u.len())]),
        Part::Password => user.zip(password).map(|(u, i)| &u[i + 1..]),
        Part::Port => port.map(|i| &server[i + 1..]),
        Part::Query => Some(p.query.unwrap_or(&[])),
    };
    let bare = !of_host || (p.is_file() && authority.is_empty());
    found.map(|v| (v, if bare { &[][..] } else { p.scheme })).ok_or(E_INVALIDARG)
}

/// The units of a URL that `UrlCompare` looks at: with `ignore_slash`, a slash at its end
/// does not count.
pub fn compared(t: &(impl Text + ?Sized), ignore_slash: bool) -> usize {
    let n = t.len();
    n - usize::from(ignore_slash && n > 0 && t.at(n - 1) == SLASH)
}

/// The scheme and slashes that a server's name suggests, when the registry's
/// list has nothing: the two hosts by convention, of which `ftp` needs no dot (run B39).
pub fn guess(t: &[u16]) -> Option<&'static str> {
    [("www.", "http://"), ("ftp", "ftp://")].into_iter().find(|(host, _)| starts_with_ci(t, 0, host)).map(|(_, s)| s)
}

/// `URL_APPLY_GUESSFILE`: does it look like a file's path? `C|` does not (run B39).
pub fn looks_like_path(t: &[u16]) -> bool {
    is_dos_path(t) && t.at(1) != PIPE
}

/// The edits from `a` to `b`, without case, where a character more or less
/// counts `gap` and another one 1; names are at most 15 characters.
fn distance(a: &[u16], b: &str, gap: usize) -> usize {
    const MAX: usize = 16;
    if a.len() >= MAX || b.len() >= MAX {
        return MAX;
    }
    let mut row = [0usize; MAX];
    row.iter_mut().enumerate().for_each(|(i, r)| *r = i * gap);
    for (i, &x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = (i + 1) * gap;
        for (j, y) in b.bytes().enumerate() {
            let same = upper(x) == upper(u16::from(y));
            let next = (diagonal + usize::from(!same)).min(row[j] + gap).min(row[j + 1] + gap);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The scheme meant by a misspelt one: of `URL_SCHEME`'s with the same first
/// letter that are two edits away or fewer the nearest, a character more or less
/// counting two, or the first that is one edit away. Learn gives the priority of
/// the first letter and seven results, run 52106714478 `hcp` for `htp`; the
/// distances are inferred from those.
fn meant(name: &[u16]) -> Option<&'static str> {
    let known = || SCHEMES.iter().copied().filter(|s| s.len() > 1);
    known()
        .find(|s| named(name, name.len(), s))
        .or_else(|| {
            known()
                .filter(|s| upper(name.at(0)) == upper(u16::from(s.as_bytes()[0])) && distance(name, s, 1) <= 2)
                .min_by_key(|s| distance(name, s, 2))
        })
        .or_else(|| known().find(|s| distance(name, s, 1) <= 1))
}

/// `UrlFixup`: the URL with the scheme that was meant, and two slashes after
/// one whose URLs name a server. `None` when there is no scheme to be
/// recognized.
pub fn fixup(t: &[u16], out: &mut [u16]) -> Option<usize> {
    let (_, at) = url::scheme(t);
    if at == 0 {
        return None;
    }
    let name = meant(&t[..at - 1])?;
    let mut out = Out { buf: out, n: 0 };
    out.str(name);
    out.push(COLON);
    let mut i = at;
    if ["ftp", "http", "https", "gopher", "telnet", "wais", "nntp"].contains(&name) {
        i += t[at..].iter().take_while(|&&c| slash(c)).count().min(2);
        out.all([SLASH, SLASH]);
    }
    out.all(t[i..].iter().copied());
    Some(out.n)
}

/// What a byte becomes in [`hash`]: every byte once. Observed, not taken from any source: these are
/// the first 256 places of the hash of a single byte 0 in run B45 (D1452).
#[rustfmt::skip]
static SCRAMBLED: [u8; 256] = [
    0x01, 0x0E, 0x6E, 0x19, 0x61, 0xAE, 0x84, 0x77, 0x8A, 0xAA, 0x7D, 0x76, 0x1B, 0xE9, 0x8C, 0x33,
    0x57, 0xC5, 0xB1, 0x6B, 0xEA, 0xA9, 0x38, 0x44, 0x1E, 0x07, 0xAD, 0x49, 0xBC, 0x28, 0x24, 0x41,
    0x31, 0xD5, 0x68, 0xBE, 0x39, 0xD3, 0x94, 0xDF, 0x30, 0x73, 0x0F, 0x02, 0x43, 0xBA, 0xD2, 0x1C,
    0x0C, 0xB5, 0x67, 0x46, 0x16, 0x3A, 0x4B, 0x4E, 0xB7, 0xA7, 0xEE, 0x9D, 0x7C, 0x93, 0xAC, 0x90,
    0xB0, 0xA1, 0x8D, 0x56, 0x3C, 0x42, 0x80, 0x53, 0x9C, 0xF1, 0x4F, 0x2E, 0xA8, 0xC6, 0x29, 0xFE,
    0xB2, 0x55, 0xFD, 0xED, 0xFA, 0x9A, 0x85, 0x58, 0x23, 0xCE, 0x5F, 0x74, 0xFC, 0xC0, 0x36, 0xDD,
    0x66, 0xDA, 0xFF, 0xF0, 0x52, 0x6A, 0x9E, 0xC9, 0x3D, 0x03, 0x59, 0x09, 0x2A, 0x9B, 0x9F, 0x5D,
    0xA6, 0x50, 0x32, 0x22, 0xAF, 0xC3, 0x64, 0x63, 0x1A, 0x96, 0x10, 0x91, 0x04, 0x21, 0x08, 0xBD,
    0x79, 0x40, 0x4D, 0x48, 0xD0, 0xF5, 0x82, 0x7A, 0x8F, 0x37, 0x69, 0x86, 0x1D, 0xA4, 0xB9, 0xC2,
    0xC1, 0xEF, 0x65, 0xF2, 0x05, 0xAB, 0x7E, 0x0B, 0x4A, 0x3B, 0x89, 0xE4, 0x6C, 0xBF, 0xE8, 0x8B,
    0x06, 0x18, 0x51, 0x14, 0x7F, 0x11, 0x5B, 0x5C, 0xFB, 0x97, 0xE1, 0xCF, 0x15, 0x62, 0x71, 0x70,
    0x54, 0xE2, 0x12, 0xD6, 0xC7, 0xBB, 0x0D, 0x20, 0x5E, 0xDC, 0xE0, 0xD4, 0xF7, 0xCC, 0xC4, 0x2B,
    0xF9, 0xEC, 0x2D, 0xF4, 0x6F, 0xB6, 0x99, 0x88, 0x81, 0x5A, 0xD9, 0xCA, 0x13, 0xA5, 0xE7, 0x47,
    0xE6, 0x8E, 0x60, 0xE3, 0x3E, 0xB3, 0xF6, 0x72, 0xA2, 0x35, 0xA0, 0xD7, 0xCD, 0xB4, 0x2F, 0x6D,
    0x2C, 0x26, 0x1F, 0x95, 0x87, 0x00, 0xD8, 0x34, 0x3F, 0x17, 0x25, 0x45, 0x27, 0x75, 0x92, 0xB8,
    0xA3, 0xC8, 0xDE, 0xEB, 0xF8, 0xF3, 0xDB, 0x0A, 0x98, 0x83, 0x7B, 0xE5, 0xCB, 0x4C, 0x78, 0xD1,
];

/// `HashData` and `UrlHash`: the `size` bytes of `data` to the `count` bytes at `to`. Place `i`
/// begins as the byte `i`, and each byte of the data, the last one first, scrambles all places.
/// Those are done from the last to the first and the byte is read for each of them, which shows
/// when both are in the same memory (all read from run B45; D1452).
pub fn hash(data: &(impl Text + ?Sized), size: usize, to: &mut (impl TextMut + ?Sized), count: usize) {
    (0..count).rev().for_each(|i| to.put(i, i as u16 & 0xFF));
    for k in (0..size).rev() {
        for i in (0..count).rev() {
            let place = usize::from((to.at(i) ^ data.at(k)) & 0xFF);
            to.put(i, SCRAMBLED[place].into());
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use core::cell::RefCell;
    use std::string::String;
    use std::vec;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn run(n: usize, f: impl FnOnce(&mut [u16], &mut [u16]) -> usize) -> String {
        let (mut a, mut b) = (vec![0; bound(n)], vec![0; bound(n)]);
        let n = f(&mut a, &mut b);
        String::from_utf16(&b[..n]).unwrap()
    }

    fn join(base: &str, relative: &str, flags: u32) -> String {
        let ready = |s: &str, path: bool| w(&run(s.len(), |x, y| clean(&w(s), flags, path, x, y)));
        let (b, r) = (ready(base, true), ready(relative, base.is_empty()));
        run(b.len() + r.len(), |x, y| combine(&b, &r, flags, x, y))
    }

    fn canon(s: &str, flags: u32) -> String {
        join("", s, flags)
    }

    #[test]
    fn rfc_3986_examples() {
        // Section 5.4's base and references. Its "g:h" has a scheme of one
        // letter, which is a drive's here (Learn: two or more), and "/./g" and
        // "/../g" are http://a/g there, but Learn's exception here.
        let b = "http://a/b/c/d;p?q";
        for (r, want) in [
            ("gg:h", "gg:h"),
            ("g", "http://a/b/c/g"),
            ("./g", "http://a/b/c/g"),
            ("g/", "http://a/b/c/g/"),
            ("/g", "http://a/g"),
            ("//g", "http://g/"),
            ("?y", "http://a/b/c/d;p?y"),
            ("g?y", "http://a/b/c/g?y"),
            ("#s", "http://a/b/c/d;p?q#s"),
            ("g#s", "http://a/b/c/g#s"),
            (";x", "http://a/b/c/;x"),
            // The RFC has the base itself for an empty reference; Windows its
            // folder.
            ("", "http://a/b/c/"),
            (".", "http://a/b/c/"),
            ("..", "http://a/b/"),
            ("../..", "http://a/"),
            ("../../g", "http://a/g"),
            ("g;x", "http://a/b/c/g;x"),
            ("g;x?y#s", "http://a/b/c/g;x?y#s"),
            ("g?y#s", "http://a/b/c/g?y#s"),
            ("./", "http://a/b/c/"),
            ("../", "http://a/b/"),
            ("../g", "http://a/b/g"),
            ("../../", "http://a/"),
            // Section 5.4.2.
            ("../../../g", "http://a/g"),
            ("../../../../g", "http://a/g"),
            ("/./g", "http://a/./g"),
            ("/../g", "http://a/../g"),
            ("g.", "http://a/b/c/g."),
            (".g", "http://a/b/c/.g"),
            ("g..", "http://a/b/c/g.."),
            ("..g", "http://a/b/c/..g"),
            ("./../g", "http://a/b/g"),
            ("./g/.", "http://a/b/c/g/"),
            ("g/./h", "http://a/b/c/g/h"),
            ("g/../h", "http://a/b/c/h"),
            ("g;x=1/./y", "http://a/b/c/g;x=1/y"),
            ("g;x=1/../y", "http://a/b/c/y"),
            ("g?y/./x", "http://a/b/c/g?y/./x"),
            ("g?y/../x", "http://a/b/c/g?y/../x"),
            ("g#s/./x", "http://a/b/c/g#s/./x"),
            ("g#s/../x", "http://a/b/c/g#s/../x"),
            ("http:g", "http://a/b/c/g"),
        ] {
            assert_eq!(join(b, r, 0), want, "{r}");
        }
    }

    #[test]
    fn canonical() {
        assert_eq!(canon("  HTTP://Me@Host.Example/Up/./x/../Y \n", 0), "http://Me@host.example/Up/Y");
        assert_eq!(canon("https://host", 0), "https://host/");
        assert_eq!(canon("http://host?a=/../b", 0), "http://host/?a=/../b");
        assert_eq!(canon("http://h/../a/./b", 0), "http://h/../a/./b");
        assert_eq!(canon("http://h/a/../b", URL_DONT_SIMPLIFY), "http://h/a/../b");
        assert_eq!(canon("http:\\\\h\\a\\b", 0), "http://h/a/b");
        assert_eq!(canon("odd://h/a/../b", 0), "odd://h/b");
        assert_eq!(canon("odd://h/a/../b", URL_PLUGGABLE_PROTOCOL), "odd://h/a/../b");
        assert_eq!(canon("mailto:A b/../c", URL_ESCAPE_SPACES_ONLY), "mailto:A b/../c");
        assert_eq!(canon("mailto:A b", URL_ESCAPE_UNSAFE), "mailto:A%20b");
        assert_eq!(canon("http://h/a b^c?d e", URL_ESCAPE_UNSAFE), "http://h/a%20b%5Ec?d e");
        assert_eq!(canon("http://h/a b^c%", URL_ESCAPE_SPACES_ONLY | URL_ESCAPE_UNSAFE), "http://h/a%20b^c%");
        assert_eq!(canon("http://h/a%20b\u{e9}", URL_ESCAPE_PERCENT | AS_UTF8), "http://h/a%20b\u{e9}");
        assert_eq!(canon("http://h/a%20b", URL_ESCAPE_PERCENT | URL_ESCAPE_UNSAFE), "http://h/a%2520b");
        assert_eq!(canon("http://me@H:80/a", 0), "http://me@h/a");
        assert_eq!(canon("http://h:8080", 0), "http://h:8080/");
        assert_eq!(canon("https://h:80/:443", 0), "https://h:80/:443");
        assert_eq!(canon("http://h/a%20b%3F%23%2e", URL_UNESCAPE), "http://h/a b?#.");
        assert_eq!(
            canon("http://h/\u{e9}\u{20ac}\u{1F600}", URL_ESCAPE_UNSAFE | AS_UTF8),
            "http://h/%C3%A9%E2%82%AC%F0%9F%98%80"
        );
        assert_eq!(canon("http://h/%C3%A9", URL_UNESCAPE | AS_UTF8 | URL_ESCAPE_UNSAFE), "http://h/%C3%A9");
        assert_eq!(canon("", 0), "");
    }

    #[test]
    fn above_the_root() {
        for (s, want) in [
            ("http://h/a/../../b", "http://h/b"),
            ("http://h/a/../..", "http://h/"),
            ("http://h/a/b/../../../c/../d", "http://h/d"),
            ("odd://h/a/../../b", "odd://h/b"),
            ("odd:/a/../../b", "odd:/b"),
            ("file:///D:/a/../../b", "file:///D:/b"),
            ("/a/../../b", "/b"),
            ("a/../../b", "../b"),
            ("odd:a/../../b", "odd:a/../../b"),
            ("http:a/../b", "http:b"),
            ("http:../../a", "http:a"),
            ("http:./a?../b", "http:a?../b"),
            ("../a/../b", "../a/../b"),
        ] {
            assert_eq!(canon(s, 0), want, "{s}");
        }
        assert_eq!(canon("http:../../a", URL_DONT_SIMPLIFY), "http:../../a");
        // Dots that a merged path begins with go, those of a rooted one stay.
        for (b, r, want) in [
            ("http://h", "../../c", "http://h/c"),
            ("http://h/a", "./c", "http://h/c"),
            ("http://h/../a/b", "c", "http://h/a/c"),
            ("http://h/a", "/../c", "http://h/../c"),
            ("http://h/a", "//k/./c", "http://k/./c"),
            // Nothing of a base without a root stays (run B39).
            ("a/b", "../../c", "../../c"),
            ("../%20/<%", "x", "x"),
            ("a/b?c#d", "", "a/b?c#d"),
        ] {
            assert_eq!(join(b, r, 0), want, "{b} {r}");
        }
    }

    #[test]
    fn without_two_slashes() {
        let help = "mk:@MSITStore:D:\\Doc\\guide.chm::/first/page.htm";
        let at = |rest: &str| std::format!("mk:@MSITStore:D:\\Doc\\guide.chm::{rest}");
        for (r, want) in [
            ("next.htm", at("/first/next.htm")),
            ("../index.htm", at("/index.htm")),
            ("../../../index.htm", at("/index.htm")),
            ("/top.htm", at("/top.htm")),
            ("#part", at("/first/page.htm#part")),
            ("?q", at("/first/page.htm?q")),
            ("mk:other", "mk:other".into()),
        ] {
            assert_eq!(join(help, r, 0), want, "{r}");
        }
        assert_eq!(canon(&at("/a/../b"), 0), at("/b"));
        for (b, r, want) in [
            ("odd:/one", "two", "odd:/two"),
            ("odd:/one/two?three/four", "five", "odd:/one/five"),
            ("odd:/one/two", "../../five", "odd:/five"),
            ("odd:/one/two", "/five", "odd:/five"),
            ("odd:/one/two", "//host/five", "odd://host/five"),
            ("odd:/one/two", "odd:five", "odd:/one/five"),
            ("odd:/one/two#a", "#b", "odd:/one/two#b"),
            ("odd:one/two?a#b", "five", "odd:five"),
            ("odd:one/two?a#b", "?c", "odd:one/two?c"),
            ("odd:one/two?a#b", "", "odd:"),
            ("odd:one", "/five", "odd:/five"),
            ("odd:one", "odd:two/three", "odd:two/three"),
            ("odd:one", "gg:x", "gg:x"),
            ("http:one/two", "five", "http:one/five"),
        ] {
            assert_eq!(join(b, r, 0), want, "{b} {r}");
        }
        assert_eq!(canon("odd:/a b?c d#e f", URL_ESCAPE_SPACES_ONLY), "odd:/a%20b?c%20d#e%20f");
        assert_eq!(canon("about:a b?c d#e f", URL_ESCAPE_SPACES_ONLY), "about:a b?c d#e f");
        assert_eq!(canon("odd:/a b?c d#e f", URL_ESCAPE_UNSAFE), "odd:/a%20b?c d#e f");
        assert_eq!(canon("odd:a#b", URL_ESCAPE_UNSAFE), "odd:a%23b");
    }

    #[test]
    fn files() {
        for (s, want) in [
            ("file:///D:/a/../b", "file:///D:/b"),
            ("file://D|\\a", "file:///D:/a"),
            ("file:D:/a", "file:///D:/a"),
            ("file://localhost/etc", "file:///etc"),
            ("file://Box/share/x", "file://box/share/x"),
            ("file:////box/share", "file://box/share"),
            ("D:\\a b\\c#d", "file:///D:/a%20b/c%23d"),
            ("\\\\box\\share\\x", "file://box/share/x"),
        ] {
            assert_eq!(canon(s, 0), want, "{s}");
        }
        assert_eq!(join("file:///D:/a/b", "c", 0), "file:///D:/a/c");
        assert_eq!(join("file:///D:/a/b", "/c", 0), "file:///D:/c");
        assert_eq!(join("D:\\a\\b", "..\\c d", 0), "file:///D:/c d");
        assert_eq!(join("http://h/a", "D:\\x", 0), "file:///D:/x");
        assert_eq!(join("http://h/a", "\\\\box\\x", 0), "http://box/x");
        assert_eq!(join("mailto:me#a", "#b", 0), "mailto:me#b");
        assert_eq!(join("mailto:me", "x/y", 0), "mailto:mex/y");
        assert_eq!(join("about:one/two?a", "../b?c#d", 0), "about:one/two?a../b?c#d");
        assert_eq!(join("mailto:me", "", 0), "mailto:me");
        assert_eq!(join("file:///D:/a/b?c", "", 0), "file:///D:/a/");
    }

    #[test]
    fn paths() {
        let to = |s: &str| {
            let mut o = vec![0; bound(s.len())];
            to_path(&w(s), &mut o).map(|n| String::from_utf16(&o[..n]).unwrap())
        };
        for (url, path) in [
            ("file:///D:/a%20b/c", "D:\\a b\\c"),
            ("file://D|/a", "D:\\a"),
            ("file:///", ""),
            ("file://box/", "\\\\box"),
            ("file://b%2fx/a%2fb", "\\\\b/x\\a/b"),
            ("file:///a#b/c?d", "\\a#b\\c"),
            ("file:D:/a?q", "D:\\a"),
            ("file://box/share/x%23y", "\\\\box\\share\\x#y"),
            ("file://localhost/D:/a", "D:\\a"),
            ("file:///a/b", "\\a\\b"),
            ("file:a/b", "a\\b"),
        ] {
            assert_eq!(to(url).as_deref(), Some(path), "{url}");
        }
        assert_eq!(to("http://h/a"), None);
        let from = |s: &str| run(s.len(), |x, y| from_path(&w(s), x, y));
        assert_eq!(from("D:\\100% {a}\\b?"), "file:///D:/100%25%20%7Ba%7D/b%3F");
        assert_eq!(from("D:\\a\\..\\b"), "file:///D:/b");
        assert_eq!(from("\\\\box\\share\\\u{e9}\u{20ac}"), "file://box/share/%E9\u{20ac}");
        assert_eq!(from("a\\b"), "file:a/b");
        assert_eq!(from("\\a"), "file:///a");
        for (path, url) in [
            ("\\\\?\\D:\\a", "file://%3F/D:/a"),
            ("\\\\box", "file://box/"),
            ("//C:\\", "file:///C:/"),
            ("D|", "file:///D%7C"),
            ("d:x", "file:///d:x"),
            (" 1: ", "file:1:"),
            ("..", "file:../"),
        ] {
            assert_eq!(from(path), url, "{path}");
        }
    }

    #[test]
    fn unescaped() {
        let u = |s: &str, flags| {
            let mut v = Vec::new();
            unescape(&w(s), flags, |_| false, |c| v.push(c));
            String::from_utf16(&v).unwrap()
        };
        assert_eq!(u("a%20b%3f%zz%4", 0), "a b?%zz%4");
        assert_eq!(u("a%20b?c%20d", DONT_UNESCAPE_EXTRA_INFO), "a b?c%20d");
        assert_eq!(u("%C3%A9%00", 0), "\u{c3}\u{a9}%00");
        assert_eq!(u("%C3%A9%F0%9F%98%80%E2%82", AS_UTF8), "\u{e9}\u{1F600}\u{fffd}\u{fffd}");
    }

    #[test]
    fn taken_apart() {
        let p = |s: &str, which| {
            let t = w(s);
            part(&t, which).map(|(v, _)| String::from_utf16(v).unwrap())
        };
        let none = |s: &str, which| p(s, which).unwrap_err();
        let same = |got: Result<String, u32>, want: &str| {
            assert_eq!(got.as_deref(), Ok(want));
        };
        let s = "ftp://me:secret@[::1]:2121/dir?list=1#top";
        for (which, want) in [
            (Part::Scheme, "ftp"),
            (Part::HostName, "[::1]"),
            (Part::UserName, "me"),
            (Part::Password, "secret"),
            (Part::Port, "2121"),
            (Part::Query, "list=1"),
        ] {
            same(p(s, which), want);
        }
        use crate::hr::{E_FAIL, E_INVALIDARG};
        for which in [Part::Port, Part::UserName, Part::Password] {
            assert_eq!(none("http://h/", which), E_INVALIDARG);
            assert_eq!(none("file://h/", which), E_FAIL);
            assert_eq!(none("h/a", which), E_FAIL);
        }
        assert_eq!(none("https://me@h/", Part::Password), E_INVALIDARG);
        assert_eq!(none("mailto:me@h", Part::HostName), E_FAIL);
        assert_eq!(none("odd://me@h/", Part::UserName), E_FAIL);
        for (s, which) in [
            ("http://h/", Part::Query),
            ("h", Part::Scheme),
            ("file:///D:/a", Part::HostName),
            ("http://@h:/", Part::UserName),
            ("http://@h:/", Part::Port),
        ] {
            same(p(s, which), "");
        }
        let before = |s: &str, which| part(&w(s), which).map(|(_, b)| String::from_utf16(b).unwrap());
        for (s, which, want) in [
            ("http://h:1/?q", Part::HostName, "http"),
            ("http://:1/", Part::HostName, "http"),
            ("http://h:1/?q", Part::Port, "http"),
            ("http://h:1/?q", Part::Query, ""),
            ("http://h:1/?q", Part::Scheme, ""),
            ("file:///D:/a", Part::HostName, ""),
            ("file://h/a", Part::HostName, "file"),
        ] {
            same(before(s, which), want);
        }
        assert_eq!(parse(&w("file://C:\\AUTOEXEC.BAT")), Some((4, 7, 9)));
        assert_eq!(parse(&w("file:///D:/a")), Some((4, 8, 9)));
        assert_eq!(parse(&w("knownfolder:x")), Some((11, 12, 26)));
        assert_eq!(parse(&w("odd:x")), Some((3, 4, 0)));
        assert_eq!(parse(&w("D:\\a")), None);
        assert!(is_opaque(&w("mailto:x")[..]) && !is_opaque(&w("http://x")[..]) && !is_opaque(&w("x")[..]));
        for s in ["odd:x", "news:x", "odd:/x", "HTTPS:x", "file:x", "mailto://x"] {
            assert!(!is_opaque(&w(s)[..]), "{s}");
        }
        assert!(is_opaque(&w("ABOUT:x")[..]) && is_opaque(&w("javascript:x")[..]));
        assert!(is_directory(&w("http://x/a/?q")) && !is_directory(&w("http://x/a")));
        assert!(is_directory(&w("https://x")) && is_directory(&w("http://x?q")));
        assert!(!is_directory(&w("http:x")) && is_directory(&w("odd://x")) && !is_directory(&w("")));
        assert!(is_directory(&w("odd:")) && is_directory(&w("http:")) && !is_directory(&w("odd:./")));
        assert!(!is_directory(&w("/")) && !is_directory(&w("a/")) && !is_directory(&w("C:/")));
        assert!(has_query(&w("a?b")) && !has_query(&w("a#b?c")));
        let at = |s: &str| location(&w(s)[..]);
        assert_eq!([at("http:a?b#c"), at("http:a?b"), at("a?b#c"), at("mailto:a#b")], [Some(8), None, None, None]);
        let n = |s: &str, ignore| compared(&w(s)[..], ignore);
        assert_eq!([n("http://a/", true), n("http://a/", false), n("http://a", true), n("", true)], [8, 9, 8, 0]);
    }

    #[test]
    fn fixed_up() {
        let f = |s: &str| {
            let mut o = vec![0; bound(s.len())];
            fixup(&w(s), &mut o).map(|n| String::from_utf16(&o[..n]).unwrap())
        };
        // Learn's program and its output.
        for (s, want) in [
            ("http://www.microsoft.com", Some("http://www.microsoft.com")),
            ("http:www.microsoft.com", Some("http://www.microsoft.com")),
            ("mail:someone@example.com", Some("mailto:someone@example.com")),
            ("abc:def", None),
            ("someone@example.com", None),
            ("htpp:wwwmicrosoft.com", Some("http://wwwmicrosoft.com")),
            ("htps:\\\\www.microsoft.com", Some("http://www.microsoft.com")),
            ("http:someone@example.com", Some("http://someone@example.com")),
            // Its remarks.
            ("htttp://a", Some("http://a")),
            ("htp://a", Some("hcp://a")),
            ("https://a", Some("https://a")),
            ("ttp://a", Some("ftp://a")),
        ] {
            assert_eq!(f(s).as_deref(), want, "{s}");
        }
    }

    /// The bytes of the program's memory.
    struct Bytes<'a>(&'a RefCell<Vec<u8>>, usize);
    impl Text for Bytes<'_> {
        fn at(&self, i: usize) -> u16 {
            self.0.borrow()[self.1 + i].into()
        }
    }
    impl TextMut for Bytes<'_> {
        fn put(&mut self, i: usize, c: u16) {
            self.0.borrow_mut()[self.1 + i] = u8::try_from(c).unwrap();
        }
    }
    fn hashed(data: &[u8], n: usize) -> Vec<u8> {
        let (from, to) = (RefCell::new(data.to_vec()), RefCell::new(vec![7; n]));
        hash(&Bytes(&from, 0), data.len(), &mut Bytes(&to, 0), n);
        to.into_inner()
    }
    fn digits(bytes: &[u8]) -> String {
        bytes.iter().map(|b| std::format!("{b:02x}")).collect()
    }

    /// Every line of run B45, in both widths.
    #[test]
    fn hashes_as_windows() {
        macro_rules! run {
            ($name:literal) => {
                include_str!(concat!(
                    "../../../docs/m11-evidence/typed/B45/",
                    $name,
                    "_kernelbase_hash_probe-stdout.txt"
                ))
            };
        }
        let text = |k: u32, n: usize| -> Vec<u8> {
            let byte = |i: u32| match k {
                0 => 0,
                1 => i,
                _ => i * i * 5 + i / 7 + 3,
            };
            (0..n as u32).map(|i| byte(i) as u8).collect()
        };
        for run in [run!("m11"), run!("m11_wow64")] {
            let (mut texts, mut shared) = (0, 0);
            for line in run.lines() {
                if let Some((what, want)) =
                    line.strip_prefix("result at ").and_then(|l| l.split_once(" of the data: 0 "))
                {
                    let at = 8 + what.parse::<isize>().unwrap();
                    let memory = RefCell::new((0..32).map(|k| (k * 11 + 1) as u8).collect::<Vec<_>>());
                    hash(&Bytes(&memory, 8), 8, &mut Bytes(&memory, at as usize), 8);
                    assert_eq!(digits(&memory.into_inner()), want, "{line}");
                    shared += 1;
                    continue;
                }
                let Some((what, want)) = line.split_once(": ") else { continue };
                let (what, count) = what.split_once(" to ").unwrap_or((what, "16"));
                let (data, want) = if let Some(rest) = what.strip_prefix("text ") {
                    let (k, n) = rest.split_once(", ").unwrap();
                    (text(k.parse().unwrap(), n.parse().unwrap()), want.replace(' ', ""))
                } else if what.starts_with("address ") {
                    // Both forms and the bytes have one hash; the bytes are known for the first ones.
                    let mut hashes = want.split(", ").map(|part| part.rsplit(' ').next().unwrap());
                    let first = hashes.next().unwrap();
                    assert!(hashes.all(|hash| hash == first), "{line}");
                    let urls = ["", "a", "A", "http://a/b", "HTTP://A/b", "http://a/%20b", "http://a/ b"];
                    let Some(url) = what.split(&[' ', ',']).nth(1).and_then(|n| urls.get(n.parse::<usize>().unwrap()))
                    else {
                        continue;
                    };
                    (url.as_bytes().to_vec(), first.into())
                } else {
                    let bytes = (0..what.len()).step_by(2).map(|i| u8::from_str_radix(&what[i..i + 2], 16).unwrap());
                    (bytes.collect(), want.replace(' ', ""))
                };
                assert_eq!(digits(&hashed(&data, count.parse().unwrap())), want, "{line}");
                texts += 1;
            }
            assert_eq!((texts, shared), (256 + 4 + 39 + 128 + 7, 5));
        }
    }

    /// The hashes of runs B38 and B39: `HashData`'s, and `UrlHash`'s of random addresses.
    #[test]
    fn address_hashes_as_windows() {
        macro_rules! run {
            ($name:literal) => {
                String::from_utf8_lossy(include_bytes!(concat!(
                    "../../../docs/m11-evidence/typed/",
                    $name,
                    "-stdout.txt"
                )))
            };
        }
        // As the programs print it: signs as they are, `{e9}` for others.
        let shown = |units: &[u8]| -> String {
            let one = |&c: &u8| if (32..127).contains(&c) { char::from(c).into() } else { std::format!("{{{c:x}}}") };
            units.iter().map(one).collect()
        };
        let read = |mut s: &str| {
            let mut units = Vec::new();
            while let Some(c) = s.chars().next() {
                let other = s.strip_prefix('{').and_then(|s| s.split_once('}'));
                let (unit, rest) =
                    other.map_or((c as u8, &s[1..]), |(hex, rest)| (u8::from_str_radix(hex, 16).unwrap(), rest));
                units.push(unit);
                s = rest;
            }
            units
        };
        let mut lines = 0;
        for run in [
            run!("B38/m11_kernelbase_shell_random"),
            run!("B38/m11_wow64_kernelbase_shell_random"),
            run!("B39/m11_kernelbase_shell_more"),
        ] {
            for line in run.lines() {
                // 48600 UrlHashW("file:",out,9): 0 e777 [...]
                let Some((_, call)) = line.split_once(" UrlHash") else { continue };
                let Some((url, rest)) = call.get(3..).and_then(|c| c.split_once("\",out,")) else { continue };
                let Some((count, got)) = rest.split_once("): 0 e777 ") else { continue };
                let mut hash = hashed(&read(url), count.parse().unwrap());
                // The room had sevens in it, and those at its end are not printed.
                while hash.last() == Some(&7) {
                    hash.pop();
                }
                assert_eq!(std::format!("[{}]", shown(&hash)), got, "{line}");
                lines += 1;
            }
        }
        assert_eq!(lines, 753);
        let mut lines = 0;
        let data: Vec<_> = (0..300u32).map(|i| (i * 7) as u8).collect();
        for run in [run!("B38/m11_kernelbase_shell"), run!("B38/m11_wow64_kernelbase_shell")] {
            for line in run.lines() {
                // HashData 100 to 16: 0 40f2...07 7
                let Some((what, got)) = line.strip_prefix("HashData ").and_then(|l| l.split_once(": 0 ")) else {
                    continue;
                };
                let (size, count) = what.split_once(" to ").unwrap();
                let mut room = hashed(&data[..size.parse().unwrap()], count.parse().unwrap());
                room.resize(room.len().max(1001), 7);
                assert_eq!(std::format!("{} {}", digits(&room[..18]), room[1000]), got, "{line}");
                lines += 1;
            }
        }
        assert_eq!(lines, 48);
    }
}
