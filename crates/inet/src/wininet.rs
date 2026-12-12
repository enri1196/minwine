//! wininet.dll's pure logic for its HTTP client (M11, D835): the
//! `HttpQueryInfo` levels wininet adds to WinHTTP's, the request header
//! edits of `HttpAddRequestHeaders` (and `WinHttpAddRequestHeaders`, whose
//! flags are the same), `InternetCreateUrl`, the HTTP dates of
//! `InternetTimeToSystemTime` and `HTTP_QUERY_FLAG_SYSTEMTIME`, and the
//! wininet error for a host outcome. The requests themselves run on the
//! host through `MinwineHttp`, as winhttp's do.

use crate::winhttp::{self, Query};
use crate::{SCHEMES, Text, UNRECOGNIZED_SCHEME, Unit, eq_ascii_ci, scheme};

/// The wininet errors this module gives (`wininet.h`).
pub mod error {
    pub const INVALID_PARAMETER: u32 = 87;
    pub const INVALID_CA: u32 = 12045;
    pub const SEC_CERT_DATE_INVALID: u32 = 12037;
    pub const SEC_CERT_CN_INVALID: u32 = 12038;
    pub const SEC_CERT_REV_FAILED: u32 = 12057;
    pub const SECURITY_CHANNEL_ERROR: u32 = 12157;
    pub const SEC_INVALID_CERT: u32 = 12169;
    pub const SEC_CERT_REVOKED: u32 = 12170;
    pub const HEADER_NOT_FOUND: u32 = 12150;
    pub const INVALID_HEADER: u32 = 12153;
    pub const HEADER_ALREADY_EXISTS: u32 = 12155;
    /// WinHTTP's `ERROR_WINHTTP_SECURE_FAILURE`, which wininet does not
    /// have (its 12175 is `ERROR_INTERNET_DECODING_FAILED`).
    pub const WINHTTP_SECURE_FAILURE: u32 = 12175;
}

/// The host's error (a WinHTTP or Win32 one) as wininet's (D835 item 6).
/// WinHTTP's errors 12001 to 12156 have wininet's numbers and meanings;
/// a TLS failure becomes the certificate error its flags name
/// (`WINHTTP_CALLBACK_STATUS_FLAG_*` bits in `secure`), else
/// `ERROR_INTERNET_SECURITY_CHANNEL_ERROR`.
pub fn error(e: u32, secure: u32) -> u32 {
    if e != error::WINHTTP_SECURE_FAILURE {
        return e;
    }
    const REV_FAILED: u32 = 0x1;
    const INVALID_CERT: u32 = 0x2;
    const REVOKED: u32 = 0x4;
    const INVALID_CA: u32 = 0x8;
    const CN_INVALID: u32 = 0x10;
    const DATE_INVALID: u32 = 0x20;
    const WRONG_USAGE: u32 = 0x40;
    [
        (REVOKED, error::SEC_CERT_REVOKED),
        (INVALID_CA, error::INVALID_CA),
        (CN_INVALID, error::SEC_CERT_CN_INVALID),
        (DATE_INVALID, error::SEC_CERT_DATE_INVALID),
        (REV_FAILED, error::SEC_CERT_REV_FAILED),
        (INVALID_CERT | WRONG_USAGE, error::SEC_INVALID_CERT),
    ]
    .iter()
    .find(|(bits, _)| secure & bits != 0)
    .map_or(error::SECURITY_CHANNEL_ERROR, |&(_, e)| e)
}

/// What an `HTTP_QUERY_*` level asks for: WinHTTP's levels 0 to 78 and
/// `CUSTOM`, and the headers wininet.h numbers 79 to 95.
pub fn query(level: u32) -> Option<Query> {
    const MORE: [&str; 17] = [
        "x-content-type-options",
        "p3p",
        "x-p2p-peerdist",
        "translate",
        "x-ua-compatible",
        "default-style",
        "x-frame-options",
        "x-xss-protection",
        "set-cookie2",
        "dnt",
        "keep-alive",
        "http2-settings",
        "strict-transport-security",
        "sec-token-binding",
        "include-referred-token-binding-id",
        "public-key-pins",
        "public-key-pins-report-only",
    ];
    match level {
        79..=95 => Some(Query::Header(MORE[level as usize - 79])),
        l => winhttp::query(l),
    }
}

/// `HTTP_ADDREQ_FLAG_*` (`WINHTTP_ADDREQ_FLAG_*` has the same values).
pub mod addreq {
    pub const ADD_IF_NEW: u32 = 0x1000_0000;
    pub const ADD: u32 = 0x2000_0000;
    pub const COALESCE_WITH_COMMA: u32 = 0x4000_0000;
    pub const COALESCE_WITH_SEMICOLON: u32 = 0x0100_0000;
    pub const REPLACE: u32 = 0x8000_0000;
}

/// One change to a header block (`Name: value` lines, each ended by
/// CRLF): the bytes `start..end` replaced by `parts` joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit<'a> {
    pub start: usize,
    pub end: usize,
    pub parts: [&'a str; 4],
}

/// The first line of `block` whose name is `name` (ASCII
/// case-insensitive): its start, the end of its value, and its end (after
/// the CRLF).
fn line_of(block: &str, name: &str) -> Option<(usize, usize, usize)> {
    let mut at = 0;
    for l in block.split_inclusive("\r\n") {
        let body = l.strip_suffix("\r\n").unwrap_or(l);
        if let Some((n, _)) = body.split_once(':')
            && n.trim().eq_ignore_ascii_case(name)
        {
            return Some((at, at + body.trim_end().len(), at + l.len()));
        }
        at += l.len();
    }
    None
}

/// What `HttpAddRequestHeaders` does with one header line `line` (no
/// CRLF) and `modifiers` to `block` (Learn; D835 item 4): `Ok(None)` when
/// nothing changes.
///
/// - `ADD_IF_NEW`: added unless a header of that name exists, else
///   `ERROR_HTTP_HEADER_ALREADY_EXISTS`;
/// - `COALESCE_WITH_COMMA` / `_SEMICOLON`: the value joined to the first
///   header of that name, added when there is none;
/// - `REPLACE`: the first header's value replaced, or the header removed
///   when the value is empty; with no header of that name, added with
///   `ADD`, else `ERROR_HTTP_HEADER_NOT_FOUND` (inferred);
/// - otherwise (`ADD` or no flag): added, even when one exists.
///
/// A line without a `:` or with an empty name is `ERROR_HTTP_INVALID_HEADER`.
pub fn add_header<'a>(block: &str, line: &'a str, modifiers: u32) -> Result<Option<Edit<'a>>, u32> {
    let (name, value) = line.split_once(':').ok_or(error::INVALID_HEADER)?;
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() || name.bytes().any(|b| b <= b' ' || b >= 0x7F) {
        return Err(error::INVALID_HEADER);
    }
    let found = line_of(block, name);
    let append = Edit { start: block.len(), end: block.len(), parts: [name, ": ", value, "\r\n"] };
    if modifiers & addreq::ADD_IF_NEW != 0 {
        return if found.is_some() { Err(error::HEADER_ALREADY_EXISTS) } else { Ok(Some(append)) };
    }
    if modifiers & addreq::REPLACE != 0 {
        return match found {
            Some((start, _, end)) if value.is_empty() => Ok(Some(Edit { start, end, parts: [""; 4] })),
            Some((start, _, end)) => Ok(Some(Edit { start, end, ..append })),
            None if value.is_empty() => Ok(None),
            None if modifiers & addreq::ADD != 0 => Ok(Some(append)),
            None => Err(error::HEADER_NOT_FOUND),
        };
    }
    let sep = if modifiers & addreq::COALESCE_WITH_COMMA != 0 {
        Some(", ")
    } else if modifiers & addreq::COALESCE_WITH_SEMICOLON != 0 {
        Some("; ")
    } else {
        None
    };
    match (sep, found) {
        (Some(sep), Some((_, vend, _))) => Ok(Some(Edit { start: vend, end: vend, parts: [sep, value, "", ""] })),
        _ => Ok(Some(append)),
    }
}

/// A `SYSTEMTIME`'s fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

fn leap(y: u32) -> bool {
    y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400))
}

fn days_in(y: u32, m: u32) -> u32 {
    match m {
        2 if leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Sunday 0 (Sakamoto's method).
fn weekday(y: u32, m: u32, d: u32) -> u16 {
    const T: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + T[m as usize - 1] + d) % 7) as u16
}

/// An HTTP date (D835 item 7): the RFC 1123 form `Sun, 06 Nov 1994
/// 08:49:37 GMT`, the RFC 850 form `Sunday, 06-Nov-94 08:49:37 GMT` and
/// asctime's `Sun Nov  6 08:49:37 1994`, read as words and numbers: a
/// month name, the day (the first number up to 31), the year (the other
/// number; two digits are 19xx from 70, else 20xx) and `h:m[:s]`. The
/// weekday is computed, not read; the time zone is taken as GMT. `None`
/// without a month, day and year, or with a field out of range (chosen).
pub fn parse_time<S: Text + ?Sized>(s: &S) -> Option<SystemTime> {
    let n = s.len();
    let code = |i: usize| s.at(i).code();
    let alpha = |c: u32| c < 0x80 && (c as u8).is_ascii_alphabetic();
    let digit = |c: u32| (0x30..=0x39).contains(&c);
    let (mut month, mut day, mut year) = (None, None, None);
    let mut time: Option<[u32; 3]> = None;
    let mut i = 0;
    while i < n {
        let c = code(i);
        if alpha(c) {
            let start = i;
            while i < n && alpha(code(i)) {
                i += 1;
            }
            if i - start >= 3 && month.is_none() {
                let w = [code(start) as u8, code(start + 1) as u8, code(start + 2) as u8];
                if let Some(m) = MONTHS.iter().position(|m| m.as_bytes().eq_ignore_ascii_case(&w)) {
                    month = Some(m as u32 + 1);
                }
            }
        } else if digit(c) {
            let mut fields = [0u32; 3];
            let (mut k, mut digits) = (0, 0);
            while i < n && (digit(code(i)) || code(i) == u32::from(b':')) {
                if code(i) == u32::from(b':') {
                    k += 1;
                    digits = 0;
                    if k > 2 {
                        return None;
                    }
                } else {
                    digits += 1;
                    if digits > 4 {
                        return None;
                    }
                    fields[k] = fields[k] * 10 + (code(i) - 0x30);
                }
                i += 1;
            }
            if k > 0 {
                time.get_or_insert(fields);
            } else if day.is_none() && fields[0] >= 1 && fields[0] <= 31 && digits <= 2 {
                day = Some(fields[0]);
            } else if year.is_none() {
                year = Some(match (fields[0], digits) {
                    (y, 1 | 2) if y >= 70 => 1900 + y,
                    (y, 1 | 2) => 2000 + y,
                    (y, _) => y,
                });
            }
        } else {
            i += 1;
        }
    }
    let (y, m, d) = (year?, month?, day?);
    let [h, mi, se] = time.unwrap_or([0; 3]);
    if !(1601..=30827).contains(&y) || d > days_in(y, m) || h > 23 || mi > 59 || se > 59 {
        return None;
    }
    Some(SystemTime {
        year: y as u16,
        month: m as u16,
        day_of_week: weekday(y, m, d),
        day: d as u16,
        hour: h as u16,
        minute: mi as u16,
        second: se as u16,
        milliseconds: 0,
    })
}

/// `InternetCreateUrl`'s components, each `len` units (D835 item 8).
#[derive(Clone, Copy, Debug)]
pub struct UrlParts<'a, U> {
    /// Empty: the name of `scheme_id`.
    pub scheme: &'a [U],
    /// `INTERNET_SCHEME`, 0 (`INTERNET_SCHEME_DEFAULT`) for HTTP.
    pub scheme_id: i32,
    pub host: &'a [U],
    /// 0, or the scheme's default port: none written.
    pub port: u16,
    pub user: &'a [U],
    pub password: &'a [U],
    pub path: &'a [U],
    pub extra: &'a [U],
}

/// Units that `ICU_ESCAPE` writes as `%XX` (chosen): controls, space,
/// DEL, bytes 0x80 to 0xFF and `"<>\^`{|}`.
fn unsafe_unit(c: u32) -> bool {
    c <= 0x20 || (0x7F..=0xFF).contains(&c) || b"\"<>\\^`{|}".iter().any(|&b| u32::from(b) == c)
}

/// Write the URL `InternetCreateUrl` makes from `p` to `out`, one unit at
/// a time; the count of units. `scheme:` then, for a host or a
/// hierarchical scheme (http, https, ftp, gopher, file), `//`, the user
/// name with `:password` and `@`, the host and a port other than the
/// scheme's default; then the path (a `/` put before one that lacks it
/// when there is a host) and the extra information. `escape`
/// (`ICU_ESCAPE`) writes the unsafe units of the path and the extra
/// information as `%XX`. An `INTERNET_SCHEME` with no name and no scheme
/// given is `ERROR_INTERNET_UNRECOGNIZED_SCHEME`.
pub fn create_url<U: Unit>(p: &UrlParts<'_, U>, escape: bool, mut out: impl FnMut(U)) -> Result<usize, u32> {
    let mut n = 0usize;
    let mut put = |c: U| {
        out(c);
        n += 1;
    };
    let id = if p.scheme.is_empty() {
        let id = if p.scheme_id == 0 { scheme::HTTP } else { p.scheme_id };
        let s = SCHEMES.iter().find(|s| s.1 == id).ok_or(UNRECOGNIZED_SCHEME)?;
        s.0.bytes().for_each(|b| put(U::from_byte(b)));
        id
    } else {
        p.scheme.iter().for_each(|&c| put(c));
        SCHEMES.iter().find(|s| eq_ascii_ci(p.scheme, p.scheme.len(), s.0)).map_or(scheme::UNKNOWN, |s| s.1)
    };
    let default_port = SCHEMES.iter().find(|s| s.1 == id).map_or(0, |s| s.2);
    put(U::from_byte(b':'));
    let hierarchical = matches!(id, scheme::HTTP | scheme::HTTPS | scheme::FTP | scheme::GOPHER | scheme::FILE);
    if !p.host.is_empty() || hierarchical {
        put(U::from_byte(b'/'));
        put(U::from_byte(b'/'));
        if !p.user.is_empty() {
            p.user.iter().for_each(|&c| put(c));
            if !p.password.is_empty() {
                put(U::from_byte(b':'));
                p.password.iter().for_each(|&c| put(c));
            }
            put(U::from_byte(b'@'));
        }
        p.host.iter().for_each(|&c| put(c));
        if p.port != 0 && p.port != default_port {
            put(U::from_byte(b':'));
            let mut d = [0u8; 5];
            let mut k = d.len();
            let mut v = p.port;
            while v > 0 {
                k -= 1;
                d[k] = b'0' + (v % 10) as u8;
                v /= 10;
            }
            d[k..].iter().for_each(|&b| put(U::from_byte(b)));
        }
    }
    if !p.host.is_empty() && p.path.first().is_some_and(|c| c.code() != u32::from(b'/')) {
        put(U::from_byte(b'/'));
    }
    for &c in p.path.iter().chain(p.extra.iter()) {
        let v = c.code();
        if escape && unsafe_unit(v) {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            put(U::from_byte(b'%'));
            put(U::from_byte(HEX[(v >> 4) as usize & 0xF]));
            put(U::from_byte(HEX[v as usize & 0xF]));
        } else {
            put(c);
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    fn apply(block: &str, e: Option<Edit<'_>>) -> std::string::String {
        let Some(e) = e else { return block.into() };
        let mut s = std::string::String::from(&block[..e.start]);
        e.parts.iter().for_each(|p| s.push_str(p));
        s.push_str(&block[e.end..]);
        s
    }

    #[test]
    fn errors_map_to_wininet() {
        assert_eq!(error(12029, 0), 12029);
        assert_eq!(error(12007, 0), 12007);
        assert_eq!(error(12175, 0x8), error::INVALID_CA);
        assert_eq!(error(12175, 0x10 | 0x20), error::SEC_CERT_CN_INVALID);
        assert_eq!(error(12175, 0x20), error::SEC_CERT_DATE_INVALID);
        assert_eq!(error(12175, 0x4 | 0x8), error::SEC_CERT_REVOKED);
        assert_eq!(error(12175, 0x40), error::SEC_INVALID_CERT);
        assert_eq!(error(12175, 0x8000_0000), error::SECURITY_CHANNEL_ERROR);
    }

    #[test]
    fn query_levels() {
        assert_eq!(query(19), Some(Query::StatusCode));
        assert_eq!(query(5), Some(Query::Header("content-length")));
        assert_eq!(query(91), Some(Query::Header("strict-transport-security")));
        assert_eq!(query(85), Some(Query::Header("x-frame-options")));
        assert_eq!(query(96), None);
        assert_eq!(query(65535), Some(Query::Custom));
    }

    #[test]
    fn header_edits() {
        let b = "Accept: a\r\nX-A: 1\r\n";
        let add = |l: &str, m: u32| add_header(b, l, m).map(|e| apply(b, e));
        assert_eq!(add("X-B: 2", 0).unwrap(), "Accept: a\r\nX-A: 1\r\nX-B: 2\r\n");
        assert_eq!(add("x-a: 2", addreq::ADD).unwrap(), "Accept: a\r\nX-A: 1\r\nx-a: 2\r\n");
        assert_eq!(add("x-a: 2", addreq::ADD_IF_NEW), Err(error::HEADER_ALREADY_EXISTS));
        assert_eq!(add("X-C:  3 ", addreq::ADD_IF_NEW).unwrap(), "Accept: a\r\nX-A: 1\r\nX-C: 3\r\n");
        assert_eq!(add("accept: b", addreq::COALESCE_WITH_COMMA).unwrap(), "Accept: a, b\r\nX-A: 1\r\n");
        assert_eq!(add("Accept: b", addreq::COALESCE_WITH_SEMICOLON).unwrap(), "Accept: a; b\r\nX-A: 1\r\n");
        assert_eq!(add("X-N: b", addreq::COALESCE_WITH_COMMA).unwrap(), "Accept: a\r\nX-A: 1\r\nX-N: b\r\n");
        assert_eq!(add("X-A: 9", addreq::REPLACE).unwrap(), "Accept: a\r\nX-A: 9\r\n");
        assert_eq!(add("Accept:", addreq::REPLACE).unwrap(), "X-A: 1\r\n");
        assert_eq!(add("X-Z: 1", addreq::REPLACE), Err(error::HEADER_NOT_FOUND));
        assert_eq!(add("X-Z: 1", addreq::REPLACE | addreq::ADD).unwrap(), "Accept: a\r\nX-A: 1\r\nX-Z: 1\r\n");
        assert_eq!(add("X-Z:", addreq::REPLACE).unwrap(), b);
        assert_eq!(add("no colon", 0), Err(error::INVALID_HEADER));
        assert_eq!(add(": v", 0), Err(error::INVALID_HEADER));
        assert_eq!(add("A B: v", 0), Err(error::INVALID_HEADER));
    }

    #[test]
    fn http_dates() {
        let want = SystemTime {
            year: 1994,
            month: 11,
            day_of_week: 0,
            day: 6,
            hour: 8,
            minute: 49,
            second: 37,
            milliseconds: 0,
        };
        for s in ["Sun, 06 Nov 1994 08:49:37 GMT", "Sunday, 06-Nov-94 08:49:37 GMT", "Sun Nov  6 08:49:37 1994"] {
            assert_eq!(parse_time(s.as_bytes()), Some(want), "{s}");
            let w: std::vec::Vec<u16> = s.encode_utf16().collect();
            assert_eq!(parse_time(w.as_slice()), Some(want), "{s}");
        }
        // The weekday is computed, not read.
        assert_eq!(parse_time(b"Mon, 29 Feb 2016 00:00:00 GMT".as_slice()).unwrap().day_of_week, 1);
        assert_eq!(parse_time(b"Thu, 01 Jan 70 00:00:00 GMT".as_slice()).unwrap().year, 1970);
        assert_eq!(parse_time(b"Wed, 01 Jan 25 12:00 GMT".as_slice()).unwrap().year, 2025);
        assert_eq!(parse_time(b"29 Feb 2015".as_slice()), None);
        assert_eq!(parse_time(b"Sun, 06 Nov 1994 25:00:00 GMT".as_slice()), None);
        assert_eq!(parse_time(b"".as_slice()), None);
        assert_eq!(parse_time(b"not a date".as_slice()), None);
    }

    fn url(p: &UrlParts<'_, u8>, escape: bool) -> Result<std::string::String, u32> {
        let mut s = std::string::String::new();
        let n = create_url(p, escape, |c| s.push(c as char))?;
        assert_eq!(n, s.len());
        Ok(s)
    }

    #[test]
    fn urls_are_made() {
        let none: &[u8] = b"";
        let base = UrlParts {
            scheme: b"https".as_slice(),
            scheme_id: 0,
            host: b"example.test".as_slice(),
            port: 443,
            user: none,
            password: none,
            path: b"/a b".as_slice(),
            extra: b"?q=1".as_slice(),
        };
        assert_eq!(url(&base, false).unwrap(), "https://example.test/a b?q=1");
        assert_eq!(url(&base, true).unwrap(), "https://example.test/a%20b?q=1");
        let p = UrlParts { port: 8443, user: b"u".as_slice(), password: b"p".as_slice(), ..base };
        assert_eq!(url(&p, false).unwrap(), "https://u:p@example.test:8443/a b?q=1");
        let p =
            UrlParts { scheme: none, scheme_id: scheme::HTTP, port: 80, path: b"x".as_slice(), extra: none, ..base };
        assert_eq!(url(&p, false).unwrap(), "http://example.test/x");
        let p = UrlParts { scheme: none, scheme_id: 0, port: 0, path: none, extra: none, ..base };
        assert_eq!(url(&p, false).unwrap(), "http://example.test");
        let p = UrlParts { scheme: none, scheme_id: 42, ..base };
        assert_eq!(url(&p, false), Err(UNRECOGNIZED_SCHEME));
        let p = UrlParts {
            scheme: b"mailto".as_slice(),
            host: none,
            port: 0,
            path: b"a@b.test".as_slice(),
            extra: none,
            ..base
        };
        assert_eq!(url(&p, false).unwrap(), "mailto:a@b.test");
    }
}
