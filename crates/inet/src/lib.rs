//! wininet's `InternetCrackUrlA/W` as pure logic (M9 Task 46, D737).
//!
//! `no_std`, no allocator, no `unsafe`. The guest wininet.dll reads the URL
//! and the `URL_COMPONENTS` structure; this crate says where each component
//! is ([`crack`]), how a component is decoded into a caller's buffer
//! ([`decode`]) and whether it fits ([`fit`]). It works on [`Unit`]s:
//! bytes for the A form, UTF-16 units for the W form.
//!
//! Which rules come from Learn and which are minwine's reading is recorded
//! in D737; none has been checked against a native run yet.

#![no_std]

/// A character of the URL: a byte (A) or a UTF-16 unit (W).
pub trait Unit: Copy {
    fn code(self) -> u32;
    fn from_byte(b: u8) -> Self;
}

impl Unit for u8 {
    fn code(self) -> u32 {
        u32::from(self)
    }
    fn from_byte(b: u8) -> Self {
        b
    }
}

impl Unit for u16 {
    fn code(self) -> u32 {
        u32::from(self)
    }
    fn from_byte(b: u8) -> Self {
        u16::from(b)
    }
}

/// A URL's units, read one at a time: a slice on the host, guest memory
/// in wininet.dll.
pub trait Text {
    type U: Unit;
    fn len(&self) -> usize;
    fn at(&self, i: usize) -> Self::U;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<T: Unit> Text for [T] {
    type U = T;
    fn len(&self) -> usize {
        <[T]>::len(self)
    }
    fn at(&self, i: usize) -> T {
        self[i]
    }
}

/// `ERROR_INTERNET_INVALID_URL`.
pub const INVALID_URL: u32 = 12005;
/// `ERROR_INTERNET_UNRECOGNIZED_SCHEME`.
pub const UNRECOGNIZED_SCHEME: u32 = 12006;

/// `INTERNET_SCHEME` (`wininet.h`).
pub mod scheme {
    pub const UNKNOWN: i32 = -1;
    pub const FTP: i32 = 1;
    pub const GOPHER: i32 = 2;
    pub const HTTP: i32 = 3;
    pub const HTTPS: i32 = 4;
    pub const FILE: i32 = 5;
    pub const NEWS: i32 = 6;
    pub const MAILTO: i32 = 7;
    pub const SOCKS: i32 = 8;
    pub const JAVASCRIPT: i32 = 9;
    pub const VBSCRIPT: i32 = 10;
    pub const RES: i32 = 11;
}

/// The schemes `INTERNET_SCHEME` names, with their default ports.
const SCHEMES: [(&str, i32, u16); 11] = [
    ("ftp", scheme::FTP, 21),
    ("gopher", scheme::GOPHER, 70),
    ("http", scheme::HTTP, 80),
    ("https", scheme::HTTPS, 443),
    ("file", scheme::FILE, 0),
    ("news", scheme::NEWS, 0),
    ("mailto", scheme::MAILTO, 0),
    ("socks", scheme::SOCKS, 0),
    ("javascript", scheme::JAVASCRIPT, 0),
    ("vbscript", scheme::VBSCRIPT, 0),
    ("res", scheme::RES, 0),
];

/// A component: `len` units from `start` in the URL. An absent component
/// has length 0 at the place it would start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub start: usize,
    pub len: usize,
}

/// Where each component of a URL is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cracked {
    pub scheme: Part,
    /// `INTERNET_SCHEME`: [`scheme::UNKNOWN`] for a name it does not list.
    pub scheme_id: i32,
    pub user: Part,
    pub password: Part,
    pub host: Part,
    /// The URL's port, else the scheme's default (0 if none).
    pub port: u16,
    pub path: Part,
    /// From the first `?` or `#` after the authority to the end.
    pub extra: Part,
}

fn is(c: u32, ch: char) -> bool {
    c == ch as u32
}

fn eq_ascii_ci<S: Text + ?Sized>(s: &S, len: usize, name: &str) -> bool {
    len == name.len()
        && name.bytes().enumerate().all(|(i, b)| {
            let c = s.at(i).code();
            c < 0x80 && (c as u8).eq_ignore_ascii_case(&b)
        })
}

/// Split `url` (without its NUL) as `InternetCrackUrl` does (D737): the
/// scheme up to the first `:` (letters, digits, `+`, `-`, `.`); after `//`
/// an authority `[user[:password]@]host[:port]` up to the first `/`, `?` or
/// `#`; the path up to the first `?` or `#`; the extra information after.
pub fn crack<S: Text + ?Sized>(url: &S) -> Result<Cracked, u32> {
    let end = url.len();
    let code = |i: usize| url.at(i).code();
    let colon = (0..end).find(|&i| is(code(i), ':')).ok_or(UNRECOGNIZED_SCHEME)?;
    let scheme_ok = |c: u32| c < 0x80 && ((c as u8).is_ascii_alphanumeric() || b"+-.".contains(&(c as u8)));
    if colon == 0 || !(0..colon).all(|i| scheme_ok(code(i))) {
        return Err(UNRECOGNIZED_SCHEME);
    }
    let (scheme_id, default_port) =
        SCHEMES.iter().find(|s| eq_ascii_ci(url, colon, s.0)).map_or((scheme::UNKNOWN, 0), |s| (s.1, s.2));
    let mut c = Cracked { scheme: Part { start: 0, len: colon }, scheme_id, port: default_port, ..Cracked::default() };
    let mut at = colon + 1;
    let empty = |p: usize| Part { start: p, len: 0 };
    let slash = |i: usize| i < end && is(code(i), '/');
    if slash(at) && slash(at + 1) {
        at += 2;
        let auth_end = (at..end).find(|&i| matches!(char::from_u32(code(i)), Some('/' | '?' | '#'))).unwrap_or(end);
        // The user information ends at the last `@`.
        let host_start = match (at..auth_end).rev().find(|&i| is(code(i), '@')) {
            Some(atsign) => {
                match (at..atsign).find(|&i| is(code(i), ':')) {
                    Some(p) => {
                        c.user = Part { start: at, len: p - at };
                        c.password = Part { start: p + 1, len: atsign - p - 1 };
                    }
                    None => {
                        c.user = Part { start: at, len: atsign - at };
                        c.password = empty(atsign);
                    }
                }
                atsign + 1
            }
            None => {
                c.user = empty(at);
                c.password = empty(at);
                at
            }
        };
        match (host_start..auth_end).find(|&i| is(code(i), ':')) {
            Some(p) => {
                c.host = Part { start: host_start, len: p - host_start };
                if p + 1 < auth_end {
                    let mut v: u32 = 0;
                    for i in p + 1..auth_end {
                        let d = code(i);
                        if !(0x30..=0x39).contains(&d) {
                            return Err(INVALID_URL);
                        }
                        v = v * 10 + (d - 0x30);
                        if v > 65535 {
                            return Err(INVALID_URL);
                        }
                    }
                    c.port = v as u16;
                }
            }
            None => c.host = Part { start: host_start, len: auth_end - host_start },
        }
        at = auth_end;
    } else {
        c.user = empty(at);
        c.password = empty(at);
        c.host = empty(at);
    }
    let extra_start = (at..end).find(|&i| matches!(char::from_u32(code(i)), Some('?' | '#'))).unwrap_or(end);
    c.path = Part { start: at, len: extra_start - at };
    c.extra = Part { start: extra_start, len: end - extra_start };
    Ok(c)
}

fn hex(c: u32) -> Option<u8> {
    char::from_u32(c)?.to_digit(16).map(|d| d as u8)
}

/// `part` of `src` with each `%xx` (two hex digits) as the byte it names, one unit
/// each (D737: in the W form the byte's value, not UTF-8); a `%` without
/// two hex digits stays. Each unit is given to `out`; returns the count.
pub fn decode<S: Text + ?Sized>(src: &S, part: Part, mut out: impl FnMut(S::U)) -> usize {
    let (mut i, mut n) = (part.start, 0);
    let end = part.start + part.len;
    let digit = |k: usize| if k < end { hex(src.at(k).code()) } else { None };
    while i < end {
        let c = src.at(i);
        if is(c.code(), '%')
            && let (Some(h), Some(l)) = (digit(i + 1), digit(i + 2))
        {
            out(S::U::from_byte(h << 4 | l));
            i += 3;
        } else {
            out(c);
            i += 1;
        }
        n += 1;
    }
    n
}

/// What a component's pointer and length fields ask for (Learn,
/// URL_COMPONENTS and InternetCrackUrl's remarks; D737).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    /// NULL with length 0, or a buffer with length 0: not returned.
    Nothing,
    /// NULL with a nonzero length: a pointer into the URL and the length.
    Pointer,
    /// A buffer of this many units (the NUL included).
    Copy(u32),
}

pub fn want(pointer_null: bool, length: u32) -> Want {
    match (pointer_null, length) {
        (_, 0) => Want::Nothing,
        (true, _) => Want::Pointer,
        (false, n) => Want::Copy(n),
    }
}

/// A component of `len` units copied into a buffer of `cap` units: `Ok`
/// when it fits with its NUL, else `Err` with the size needed, NUL
/// included (ERROR_INSUFFICIENT_BUFFER, inferred).
pub fn fit(cap: u32, len: usize) -> Result<(), u32> {
    if (len as u64) < u64::from(cap) { Ok(()) } else { Err(u32::try_from(len + 1).unwrap_or(u32::MAX)) }
}

pub mod winhttp;
pub mod wininet;

#[cfg(test)]
mod tests;
