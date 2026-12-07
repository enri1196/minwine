//! winhttp.dll's pure logic (M9 Task 46, D750 items 11 and 12):
//! `WinHttpCrackUrl`'s rules over [`crate::crack`], and
//! `WinHttpQueryHeaders`' info levels and header lookups over the header
//! blocks the host returns (`name: value` lines, each ended by CRLF).

use crate::{Cracked, INVALID_URL, Text, UNRECOGNIZED_SCHEME, scheme};

/// `INTERNET_SCHEME_HTTP` and `INTERNET_SCHEME_HTTPS` in winhttp.h (not
/// wininet's 3 and 4).
pub const SCHEME_HTTP: i32 = 1;
pub const SCHEME_HTTPS: i32 = 2;

/// `WinHttpCrackUrl`'s split (D750 item 12): only `http` and `https`
/// (else `ERROR_WINHTTP_UNRECOGNIZED_SCHEME`), winhttp's scheme numbers,
/// and with `reject_userpwd` (`ICU_REJECT_USERPWD`) a user name or
/// password is `ERROR_WINHTTP_INVALID_URL`.
pub fn crack<S: Text + ?Sized>(url: &S, reject_userpwd: bool) -> Result<Cracked, u32> {
    let mut c = crate::crack(url)?;
    c.scheme_id = match c.scheme_id {
        scheme::HTTP => SCHEME_HTTP,
        scheme::HTTPS => SCHEME_HTTPS,
        _ => return Err(UNRECOGNIZED_SCHEME),
    };
    if reject_userpwd && (c.user.len > 0 || c.password.len > 0) {
        return Err(INVALID_URL);
    }
    Ok(c)
}

/// What an info level asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    /// The named response (or request) header.
    Header(&'static str),
    /// `WINHTTP_QUERY_CUSTOM`: the name given.
    Custom,
    StatusCode,
    StatusText,
    Version,
    /// `\0`-separated, an extra `\0` at the end.
    Raw,
    /// CRLF-separated, an empty line at the end.
    RawCrlf,
    RequestMethod,
    Uri,
}

/// The header each `WINHTTP_QUERY_*` attribute (SDK values 0 to 78)
/// names; `None` for a value the SDK leaves unassigned or out of range.
pub fn query(level: u32) -> Option<Query> {
    const NAMES: [&str; 79] = [
        "mime-version",
        "content-type",
        "content-transfer-encoding",
        "content-id",
        "content-description",
        "content-length",
        "content-language",
        "allow",
        "public",
        "date",
        "expires",
        "last-modified",
        "message-id",
        "",
        "derived-from",
        "cost",
        "link",
        "pragma",
        "",
        "",
        "",
        "",
        "",
        "connection",
        "accept",
        "accept-charset",
        "accept-encoding",
        "accept-language",
        "authorization",
        "content-encoding",
        "forwarded",
        "from",
        "if-modified-since",
        "location",
        "orig-uri",
        "referer",
        "retry-after",
        "server",
        "title",
        "user-agent",
        "www-authenticate",
        "proxy-authenticate",
        "accept-ranges",
        "set-cookie",
        "cookie",
        "",
        "refresh",
        "content-disposition",
        "age",
        "cache-control",
        "content-base",
        "content-location",
        "content-md5",
        "content-range",
        "etag",
        "host",
        "if-match",
        "if-none-match",
        "if-range",
        "if-unmodified-since",
        "max-forwards",
        "proxy-authorization",
        "range",
        "transfer-encoding",
        "upgrade",
        "vary",
        "via",
        "warning",
        "expect",
        "proxy-connection",
        "unless-modified-since",
        "",
        "",
        "",
        "",
        "proxy-support",
        "authentication-info",
        "passport-urls",
        "passport-config",
    ];
    Some(match level {
        13 => Query::Uri,
        18 => Query::Version,
        19 => Query::StatusCode,
        20 => Query::StatusText,
        21 => Query::Raw,
        22 => Query::RawCrlf,
        45 => Query::RequestMethod,
        65535 => Query::Custom,
        l => {
            let n = *NAMES.get(l as usize)?;
            if n.is_empty() {
                return None;
            }
            Query::Header(n)
        }
    })
}

/// The `index`th value of header `name` (ASCII case-insensitive) in
/// `block`, and whether another follows.
pub fn find<'a>(block: &'a str, name: &str, index: usize) -> Option<(&'a str, bool)> {
    let mut hits = block.split("\r\n").filter_map(|l| {
        let (n, v) = l.split_once(':')?;
        n.trim().eq_ignore_ascii_case(name.trim()).then(|| v.trim())
    });
    let v = hits.nth(index)?;
    Some((v, hits.next().is_some()))
}

/// A header's value as `WINHTTP_QUERY_FLAG_NUMBER` reads it: decimal
/// digits after optional spaces; `None` otherwise (inferred).
pub fn number(v: &str) -> Option<u64> {
    let v = v.trim();
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    v.parse().ok()
}

/// The request line's method and target from the request block.
pub fn request_line(block: &str) -> Option<(&str, &str)> {
    let line = block.split("\r\n").next()?;
    let mut parts = line.split(' ');
    Some((parts.next()?, parts.next()?))
}

/// The request block's header lines (after its request line).
pub fn request_headers(block: &str) -> &str {
    block.split_once("\r\n").map_or("", |(_, rest)| rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crack_rules() {
        let u: &[u8] = b"https://u:p@h:8080/a?b";
        let c = crack(u, false).unwrap();
        assert_eq!((c.scheme_id, c.port), (SCHEME_HTTPS, 8080));
        assert_eq!(crack(u, true), Err(INVALID_URL));
        assert_eq!(crack(b"ftp://h/".as_slice(), false), Err(UNRECOGNIZED_SCHEME));
        assert_eq!(crack(b"http://h".as_slice(), false).unwrap().port, 80);
    }

    #[test]
    fn queries_and_lookups() {
        assert_eq!(query(5), Some(Query::Header("content-length")));
        assert_eq!(query(33), Some(Query::Header("location")));
        assert_eq!(query(19), Some(Query::StatusCode));
        assert_eq!(query(71), None);
        assert_eq!(query(79), None);
        assert_eq!(query(65535), Some(Query::Custom));
        let b = "content-length: 5\r\nx-a: 1\r\nX-A: 2\r\n";
        assert_eq!(find(b, "Content-Length", 0), Some(("5", false)));
        assert_eq!(find(b, "x-a", 0), Some(("1", true)));
        assert_eq!(find(b, "x-a", 1), Some(("2", false)));
        assert_eq!(find(b, "x-a", 2), None);
        assert_eq!(number(" 42 "), Some(42));
        assert_eq!(number("4x"), None);
        let r = "GET /p?q HTTP/1.1\r\nHost: h\r\n";
        assert_eq!(request_line(r), Some(("GET", "/p?q")));
        assert_eq!(request_headers(r), "Host: h\r\n");
    }
}
