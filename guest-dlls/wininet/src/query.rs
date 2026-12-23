//! `HttpQueryInfoA/W` (M11, D835 item 5) over the `HEADERS` answer cached
//! when the response arrived (a `HeadersHeader`, the reason phrase, the
//! response header lines, the request as sent and the redirect URLs), or
//! before the request is sent, the request headers added so far. The
//! levels and lookups are `inet::wininet`'s and `inet::winhttp`'s.

use guest_common::ptr;
use inet::winhttp::{Query, find, number, request_headers, request_line};
use nt_types::Ptr;
use nt_types::abi::Plain;
use nt_types::http::{HeadersHeader, error as he};

use crate::client::{Kind, copy, with_kind};
use crate::text::{Cs, arg, put_fixed, put_string};
use crate::{Bytes, ERROR_INCORRECT_HANDLE_STATE, ERROR_INTERNAL_ERROR, ERROR_INVALID_PARAMETER, bytes};

/// `HTTP_QUERY_FLAG_*`.
const FLAG_REQUEST_HEADERS: u32 = 0x8000_0000;
const FLAG_SYSTEMTIME: u32 = 0x4000_0000;
const FLAG_NUMBER: u32 = 0x2000_0000;
const FLAG_COALESCE: u32 = 0x1000_0000;
const FLAG_NUMBER64: u32 = 0x0800_0000;

/// The cached answer's parts.
struct Parts<'a> {
    head: HeadersHeader,
    reason: &'a str,
    response: &'a str,
    request: &'a str,
}

fn parts(b: &[u8]) -> Option<Parts<'_>> {
    let head = HeadersHeader::read_from(b)?;
    let mut at = <HeadersHeader as Plain>::SIZE;
    let mut take = |n: u32| {
        let s = b.get(at..at + n as usize);
        at += n as usize;
        s
    };
    let reason = core::str::from_utf8(take(head.reason_len)?).ok()?;
    let response = core::str::from_utf8(take(head.response_len)?).ok()?;
    let request = core::str::from_utf8(take(head.request_len)?).ok()?;
    Some(Parts { head, reason, response, request })
}

fn text(s: &str) -> Result<Bytes, u32> {
    copy(s.as_bytes())
}

fn decimal(mut n: u64, out: &mut Bytes) {
    let mut d = [0u8; 20];
    let mut i = d.len();
    loop {
        i -= 1;
        d[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&d[i..]);
}

fn version(p: &Parts<'_>, out: &mut Bytes) {
    out.extend_from_slice(b"HTTP/");
    decimal(u64::from(p.head.major), out);
    out.push(b'.');
    decimal(u64::from(p.head.minor), out);
}

/// The raw block: the first line, then each header line, each ended by
/// `sep`. `HTTP_QUERY_RAW_HEADERS` (`\0`): the string's own NUL is the
/// extra one that ends the list; `RAW_HEADERS_CRLF`: an empty line ends it.
fn raw(first: &[u8], lines: &str, crlf: bool) -> Bytes {
    let sep: &[u8] = if crlf { b"\r\n" } else { b"\0" };
    let mut v = bytes();
    if !first.is_empty() {
        v.extend_from_slice(first);
        v.extend_from_slice(sep);
    }
    for l in lines.split("\r\n").filter(|l| !l.is_empty()) {
        v.extend_from_slice(l.as_bytes());
        v.extend_from_slice(sep);
    }
    if crlf {
        v.extend_from_slice(sep);
    }
    v
}

pub fn query_info(cs: Cs, h: u64, level: u32, buf: u64, len: u64, index: u64) -> Result<u32, u32> {
    if len == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let (block, added) = with_kind(h, Kind::Request, |o| {
        let block = match &o.headers {
            Some(b) => Some(copy(b)?),
            None => None,
        };
        Ok::<_, u32>((block, copy(&o.added)?))
    })??;
    let modifiers = level & 0xFFFF_0000;
    if modifiers & !(FLAG_REQUEST_HEADERS | FLAG_SYSTEMTIME | FLAG_NUMBER | FLAG_COALESCE | FLAG_NUMBER64) != 0 {
        return Err(he::INVALID_QUERY_REQUEST);
    }
    let q = inet::wininet::query(level & 0xFFFF).ok_or(he::INVALID_QUERY_REQUEST)?;
    let p = match &block {
        Some(b) => Some(parts(b).ok_or(ERROR_INTERNAL_ERROR)?),
        None => None,
    };
    let request_side = modifiers & FLAG_REQUEST_HEADERS != 0;
    let added = core::str::from_utf8(&added).unwrap_or("");
    let lines = match (&p, request_side) {
        (Some(p), true) => request_headers(p.request),
        (None, true) => added,
        (Some(p), false) => p.response,
        (None, false) => return Err(ERROR_INCORRECT_HANDLE_STATE),
    };
    let idx = if index == 0 { 0 } else { ptr::read_u32(index) as usize };
    let not_found = he::HEADER_NOT_FOUND;
    let mut by_name = false;
    let value: Bytes = match q {
        Query::Header(n) => {
            by_name = true;
            text(find(lines, n, idx).ok_or(not_found)?.0)?
        }
        Query::Custom => {
            // wininet's HTTP_QUERY_CUSTOM: the name is in lpBuffer.
            if buf == 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            let n = arg(buf, None, cs)?;
            let n = core::str::from_utf8(&n).map_err(|_| ERROR_INVALID_PARAMETER)?;
            by_name = true;
            text(find(lines, n, idx).ok_or(not_found)?.0)?
        }
        _ if idx > 0 => return Err(not_found),
        Query::StatusCode | Query::StatusText | Query::Version if request_side => return Err(not_found),
        Query::StatusCode => {
            let mut v = bytes();
            decimal(u64::from(p.as_ref().ok_or(not_found)?.head.status), &mut v);
            v
        }
        Query::StatusText => text(p.as_ref().ok_or(not_found)?.reason)?,
        Query::Version => {
            let mut v = bytes();
            version(p.as_ref().ok_or(not_found)?, &mut v);
            v
        }
        Query::Raw | Query::RawCrlf => {
            let mut first = bytes();
            match (&p, request_side) {
                (Some(p), true) => first.extend_from_slice(p.request.split("\r\n").next().unwrap_or("").as_bytes()),
                (Some(p), false) => {
                    version(p, &mut first);
                    first.push(b' ');
                    decimal(u64::from(p.head.status), &mut first);
                    first.push(b' ');
                    first.extend_from_slice(p.reason.as_bytes());
                }
                (None, _) => {}
            }
            raw(&first, lines, q == Query::RawCrlf)
        }
        Query::RequestMethod => text(p.and_then(|p| request_line(p.request)).ok_or(not_found)?.0)?,
        Query::Uri => text(p.and_then(|p| request_line(p.request)).ok_or(not_found)?.1)?,
    };
    let s = core::str::from_utf8(&value).unwrap_or("");
    if modifiers & (FLAG_NUMBER | FLAG_NUMBER64) != 0 {
        let n = number(s).ok_or(he::INVALID_HEADER)?;
        if modifiers & FLAG_NUMBER64 != 0 {
            put_fixed(8, buf, len, |b| ptr::write_u64(b, n))?;
        } else {
            put_fixed(4, buf, len, |b| ptr::write_u32(b, n as u32))?;
        }
    } else if modifiers & FLAG_SYSTEMTIME != 0 {
        let t = inet::wininet::parse_time(s.as_bytes()).ok_or(he::INVALID_HEADER)?;
        put_fixed(16, buf, len, |b| crate::write_systemtime(b, t))?;
    } else {
        put_string(&value, cs, buf, len)?;
    }
    if by_name && index != 0 {
        ptr::write_u32(index, idx as u32 + 1);
    }
    Ok(1)
}

/// `BOOL HttpQueryInfoW(HINTERNET hRequest, DWORD dwInfoLevel, LPVOID
/// lpBuffer, LPDWORD lpdwBufferLength, LPDWORD lpdwIndex)` (D835 item 5).
#[unsafe(no_mangle)]
pub extern "system" fn HttpQueryInfoW(h: Ptr, level: u32, buf: Ptr, len: Ptr, index: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let index = nt_types::wide(index);
    query_info(Cs::W, h, level, buf, len, index).unwrap_or_else(crate::fail)
}

/// `HttpQueryInfoA`: [`HttpQueryInfoW`] with ANSI strings, sizes in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn HttpQueryInfoA(h: Ptr, level: u32, buf: Ptr, len: Ptr, index: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let buf = nt_types::wide(buf);
    let len = nt_types::wide(len);
    let index = nt_types::wide(index);
    query_info(Cs::A, h, level, buf, len, index).unwrap_or_else(crate::fail)
}
