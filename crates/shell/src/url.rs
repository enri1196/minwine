//! `UrlEscapeW`'s rules (M11, D962): which units of a URL become `%XX`
//! escapes, from Learn's flag descriptions and remarks. The caller keeps
//! the size protocol; [`escape`] gives the escaped units one by one.
//!
//! - By default the text after the first `?` or `#` is copied as it is
//!   (Learn: "UrlEscape ignores any text following a # or ? character").
//!   What precedes it has its unsafe units escaped: controls, DEL and the
//!   Latin-1 range, space and `< > " { } | \ ^ [ ] \` &`. A URL that names
//!   a scheme gets that scheme's handling of `/`, `\`, `?` and `#`
//!   ([`Scheme`]).
//! - `URL_ESCAPE_SPACES_ONLY`: only spaces, everywhere; the other flags but
//!   `URL_ESCAPE_AS_UTF8` are ignored with it.
//! - `URL_ESCAPE_SEGMENT_ONLY`: the whole string is one segment, so `/`,
//!   `?` and `#` are escaped too and nothing stops the escaping.
//! - `URL_ESCAPE_PERCENT`: `%` too.
//! - `URL_ESCAPE_AS_UTF8`: every non-ASCII character as its UTF-8 bytes (an
//!   unpaired surrogate as U+FFFD's).
//! - `URL_ESCAPE_ASCII_URI_COMPONENT`: every ASCII character outside RFC
//!   3986's unreserved set (`A-Z a-z 0-9 - . _ ~`) but `/`, `?` and `#`, which stay what they
//!   are without the flag (run B39).

use crate::text::{BACKSLASH, DOT, NUL, QUESTION, SLASH, SPACE, Text, starts_with_ci};

pub const URL_ESCAPE_SPACES_ONLY: u32 = 0x0400_0000;
pub const URL_DONT_ESCAPE_EXTRA_INFO: u32 = 0x0200_0000;
pub const URL_ESCAPE_PERCENT: u32 = 0x0000_1000;
pub const URL_ESCAPE_SEGMENT_ONLY: u32 = 0x0000_2000;
pub const URL_ESCAPE_AS_UTF8: u32 = 0x0004_0000;
pub const URL_ESCAPE_ASCII_URI_COMPONENT: u32 = 0x0008_0000;

pub(crate) const HASH: u16 = b'#' as u16;
pub(crate) const PERCENT: u16 = b'%' as u16;
const COLON: u16 = b':' as u16;

/// The scheme of a URL, as far as escaping cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    /// No `scheme:` prefix: `/` stays, `?` and `#` stop the escaping.
    None,
    /// `file:`: `\` reads as `/`, the slashes after the colon are made
    /// canonical, `#` is escaped and only `?` stops.
    File,
    /// `http:` and `https:`: `\` reads as `/`; `/` is escaped when the text
    /// after the colon starts with neither.
    Http,
    /// `mailto:`, and `about:`, `javascript:` and `vbscript:` as well (run B39 for `about`):
    /// `/`, `?` and `#` are all escaped; nothing stops.
    Mailto,
    /// Any other scheme: `/` is escaped when the text after the colon does
    /// not start with one.
    Other,
}

/// The scheme of `t` and where the text after its colon starts: two or
/// more letters, digits, `+`, `-` or `.`, then `:` (a drive letter is no
/// scheme).
pub fn scheme(t: &(impl Text + ?Sized)) -> (Scheme, usize) {
    let mut i = 0;
    loop {
        let c = t.at(i);
        let ok = c < 0x80 && ((c as u8).is_ascii_alphanumeric() || matches!(c as u8, b'+' | b'-' | b'.'));
        if !ok {
            break;
        }
        i += 1;
    }
    if i < 2 || t.at(i) != COLON {
        return (Scheme::None, 0);
    }
    let is = |name: &str| name.len() == i && starts_with_ci(t, 0, name);
    let s = if is("file") {
        Scheme::File
    } else if is("http") || is("https") {
        Scheme::Http
    } else if is("mailto") || is("about") || is("javascript") || is("vbscript") {
        Scheme::Mailto
    } else {
        Scheme::Other
    };
    (s, i + 1)
}

/// The rules one call escapes by, after the flags and the scheme.
#[derive(Clone, Copy, Debug)]
struct Rules {
    flags: u32,
    slash: bool,
    question: bool,
    hash: bool,
    stop_question: bool,
    stop_hash: bool,
    backslash_is_slash: bool,
}

fn rules(t: &(impl Text + ?Sized), flags: u32) -> (Rules, Scheme, usize) {
    let mut r = Rules {
        flags,
        slash: false,
        question: false,
        hash: false,
        stop_question: false,
        stop_hash: false,
        backslash_is_slash: false,
    };
    if flags & URL_ESCAPE_SEGMENT_ONLY != 0 {
        r.slash = true;
        r.question = true;
        r.hash = true;
        return (r, Scheme::None, 0);
    }
    // Learn: the text after `?` or `#` is never escaped by default.
    r.stop_question = true;
    r.stop_hash = true;
    let (s, after) = scheme(t);
    let first = t.at(after);
    match s {
        Scheme::None => {}
        Scheme::File => {
            r.backslash_is_slash = true;
            r.hash = true;
            r.stop_hash = false;
        }
        Scheme::Http => {
            r.backslash_is_slash = true;
            r.slash = first != SLASH && first != BACKSLASH;
        }
        Scheme::Mailto => {
            r.slash = true;
            r.question = true;
            r.hash = true;
            r.stop_question = false;
            r.stop_hash = false;
        }
        Scheme::Other => r.slash = first != SLASH,
    }
    (r, s, after)
}

/// Is `c` escaped (before any stop)?
fn needs_escape(c: u16, r: &Rules) -> bool {
    if r.flags & URL_ESCAPE_PERCENT != 0 && c == PERCENT {
        return true;
    }
    if c >= 0x80 {
        return r.flags & URL_ESCAPE_AS_UTF8 != 0 || c <= 0xFF;
    }
    let b = c as u8;
    if r.flags & URL_ESCAPE_ASCII_URI_COMPONENT != 0 {
        return match b {
            b'/' => r.slash,
            b'?' => r.question,
            b'#' => r.hash,
            _ => !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')),
        };
    }
    if b <= 0x1F || b == 0x7F {
        return true;
    }
    match b {
        b' ' | b'<' | b'>' | b'"' | b'{' | b'}' | b'|' | b'\\' | b'^' | b'[' | b']' | b'`' | b'&' => true,
        b'/' => r.slash,
        b'?' => r.question,
        b'#' => r.hash,
        _ => false,
    }
}

const HEX: &[u8; 16] = b"0123456789ABCDEF";

pub(crate) fn percent(b: u8, out: &mut impl FnMut(u16)) -> usize {
    out(PERCENT);
    out(HEX[usize::from(b >> 4)] as u16);
    out(HEX[usize::from(b & 15)] as u16);
    3
}

/// `c` (with `next` when it completes a surrogate pair) as UTF-8 escapes;
/// the units of `t` it used.
pub(crate) fn utf8(c: u16, next: u16, out: &mut impl FnMut(u16), n: &mut usize) -> usize {
    let (ch, used) = if (0xD800..0xDC00).contains(&c) && (0xDC00..0xE000).contains(&next) {
        (0x10000 + ((u32::from(c) - 0xD800) << 10) + (u32::from(next) - 0xDC00), 2)
    } else {
        (u32::from(c), 1)
    };
    let ch = char::from_u32(ch).unwrap_or(char::REPLACEMENT_CHARACTER);
    let mut b = [0u8; 4];
    for &x in ch.encode_utf8(&mut b).as_bytes() {
        *n += percent(x, out);
    }
    used
}

/// The file scheme's slashes after its colon at `at`: how many units of
/// `t` they take and the slashes written for them (D962).
fn file_slashes(t: &(impl Text + ?Sized), at: usize) -> (usize, usize) {
    let sep = |c: u16| c == SLASH || c == BACKSLASH;
    let mut k = 0;
    while sep(t.at(at + k)) {
        k += 1;
    }
    match k {
        0 => (0, 0),
        1 | 3 => (k, 3),
        2 if starts_with_ci(t, at + 2, "localhost") && sep(t.at(at + 11)) => (12, 3),
        _ => (k, 2),
    }
}

/// Where the server's name after the two slashes at `at` ends.
fn host_end(t: &(impl Text + ?Sized), at: usize, r: &Rules) -> usize {
    let ends = |c| match c {
        NUL | SLASH => true,
        BACKSLASH => r.backslash_is_slash,
        QUESTION => r.stop_question,
        HASH => r.stop_hash,
        _ => false,
    };
    (at..).find(|&i| ends(t.at(i))).unwrap_or(at)
}

/// `UrlEscapeW`'s output for the NUL-terminated `t` under `flags`, unit by
/// unit to `out`; the number of units, without a NUL. The scheme and a server's name are copied as they are, a name
/// alone gets a slash behind it, and so does a last segment of dots (run B39).
pub fn escape(t: &(impl Text + ?Sized), flags: u32, mut out: impl FnMut(u16)) -> usize {
    let mut n = 0;
    let mut emit = |c: u16, n: &mut usize| {
        out(c);
        *n += 1;
    };
    if flags & URL_ESCAPE_SPACES_ONLY != 0 {
        let mut i = 0;
        while t.at(i) != NUL {
            let c = t.at(i);
            if c == SPACE {
                n += percent(b' ', &mut |u| emit(u, &mut 0));
            } else {
                emit(c, &mut n);
            }
            i += 1;
        }
        return n;
    }
    let (r, s, after) = rules(t, flags);
    let mut i = 0;
    let mut stopped = false;
    let sep = |i: usize| t.at(i) == SLASH || (r.backslash_is_slash && t.at(i) == BACKSLASH);
    // Where a slash is missing.
    let mut missing = None;
    // The server's name.
    let mut host = 0..0;
    if s != Scheme::Mailto && !r.slash && sep(after) && sep(after + 1) && !(s == Scheme::File && sep(after + 2)) {
        host = after + 2..host_end(t, after + 2, &r);
        missing = Some(host.end).filter(|&end| !sep(end));
    }
    if !r.slash && missing.is_none() {
        let end = (after..)
            .find(|&i| {
                t.at(i) == NUL
                    || matches!((t.at(i), r.stop_question, r.stop_hash), (QUESTION, true, _) | (HASH, _, true))
            })
            .unwrap_or(0);
        let from = (after..end).rev().find(|&i| sep(i)).map_or(after, |i| i + 1);
        let dots = (1..=2).contains(&(end - from)) && (from..end).all(|i| t.at(i) == DOT);
        missing = dots.then_some(end);
    }
    loop {
        if missing == Some(i) {
            missing = None;
            emit(SLASH, &mut n);
        }
        if t.at(i) == NUL {
            break;
        }
        if i < after || host.contains(&i) {
            emit(t.at(i), &mut n);
            i += 1;
            continue;
        }
        if s == Scheme::File && i == after && !stopped {
            let (used, slashes) = file_slashes(t, i);
            if used > 0 {
                for _ in 0..slashes {
                    emit(SLASH, &mut n);
                }
                i += used;
                continue;
            }
        }
        let mut c = t.at(i);
        if (c == QUESTION && r.stop_question) || (c == HASH && r.stop_hash) {
            stopped = true;
        }
        if stopped {
            emit(c, &mut n);
            i += 1;
            continue;
        }
        // So is the one that a text without a scheme begins with.
        let first = i == 0 && s == Scheme::None && flags & URL_ESCAPE_SEGMENT_ONLY == 0;
        if c == BACKSLASH && (first || r.backslash_is_slash) {
            c = SLASH;
        }
        if !needs_escape(c, &r) {
            emit(c, &mut n);
            i += 1;
        } else if c >= 0x80 && flags & URL_ESCAPE_AS_UTF8 != 0 {
            let mut k = 0;
            i += utf8(c, t.at(i + 1), &mut |u| emit(u, &mut 0), &mut k);
            n += k;
        } else {
            n += percent(c as u8, &mut |u| emit(u, &mut 0));
            i += 1;
        }
    }
    n
}
