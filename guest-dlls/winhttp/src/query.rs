//! `WinHttpQueryHeaders` (D750 item 11) over the `HEADERS` answer cached
//! when the response arrived: a `HeadersHeader`, the reason phrase, the
//! response header lines, the request as sent and the redirect URLs.

use alloc::vec::Vec;
use guest_common::ptr::{self, GuestPtr};
use inet::winhttp::{self as w, Query};
use nt_types::abi::Plain;
use nt_types::http::HeadersHeader;

use crate::{
    Bytes, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
    ERROR_WINHTTP_HEADER_NOT_FOUND, bytes, imports::ProcessHeap, utf8, utf16,
};

/// `WINHTTP_QUERY_FLAG_*` (SDK).
const FLAG_REQUEST_HEADERS: u32 = 0x8000_0000;
const FLAG_SYSTEMTIME: u32 = 0x4000_0000;
const FLAG_NUMBER: u32 = 0x2000_0000;
const FLAG_NUMBER64: u32 = 0x0800_0000;

/// The cached answer's parts.
struct Parts<'a> {
    head: HeadersHeader,
    reason: &'a str,
    response: &'a str,
    request: &'a str,
    redirects: &'a [u8],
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
    let redirects = take(head.redirects_len)?;
    Some(Parts { head, reason, response, request, redirects })
}

/// The redirect URLs, each ended by LF.
pub fn redirects(b: &[u8]) -> Option<&[u8]> {
    parts(b).map(|p| p.redirects)
}

fn text(s: &str) -> Bytes {
    let mut v = bytes();
    v.extend_from_slice(s.as_bytes());
    v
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

fn status_line(p: &Parts<'_>, out: &mut Bytes) {
    out.extend_from_slice(b"HTTP/");
    decimal(u64::from(p.head.major), out);
    out.push(b'.');
    decimal(u64::from(p.head.minor), out);
    out.push(b' ');
    decimal(u64::from(p.head.status), out);
    out.push(b' ');
    out.extend_from_slice(p.reason.as_bytes());
}

/// The raw block: the first line, then each header line, each ended by
/// `sep`; then `sep` again.
fn raw(first: &[u8], lines: &str, sep: &[u8]) -> Bytes {
    let mut v = bytes();
    v.extend_from_slice(first);
    v.extend_from_slice(sep);
    for l in lines.split("\r\n").filter(|l| !l.is_empty()) {
        v.extend_from_slice(l.as_bytes());
        v.extend_from_slice(sep);
    }
    v.extend_from_slice(sep);
    v
}

pub fn query_headers(block: &[u8], level: u32, name: u64, buf: u64, len: u64, index: u64) -> Result<u32, u32> {
    if len == 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let modifiers = level & 0xFFFF_0000;
    if modifiers & !(FLAG_REQUEST_HEADERS | FLAG_SYSTEMTIME | FLAG_NUMBER | FLAG_NUMBER64) != 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    if modifiers & FLAG_SYSTEMTIME != 0 {
        return Err(ERROR_NOT_SUPPORTED);
    }
    let q = w::query(level & 0xFFFF).ok_or(ERROR_INVALID_PARAMETER)?;
    let p = parts(block).ok_or(crate::ERROR_WINHTTP_INTERNAL_ERROR)?;
    let request_side = modifiers & FLAG_REQUEST_HEADERS != 0;
    let lines = if request_side { w::request_headers(p.request) } else { p.response };
    let idx = if index == 0 { 0 } else { ptr::read_u32(index) as usize };
    let mut by_name = false;
    let value: Bytes = match q {
        Query::Header(n) => {
            by_name = true;
            text(w::find(lines, n, idx).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.0)
        }
        Query::Custom => {
            if name == 0 {
                return Err(ERROR_INVALID_PARAMETER);
            }
            let n = utf8(name, None)?;
            let n = core::str::from_utf8(&n).map_err(|_| ERROR_INVALID_PARAMETER)?;
            by_name = true;
            text(w::find(lines, n, idx).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.0)
        }
        _ if idx > 0 => return Err(ERROR_WINHTTP_HEADER_NOT_FOUND),
        Query::StatusCode if !request_side => {
            let mut v = bytes();
            decimal(u64::from(p.head.status), &mut v);
            v
        }
        Query::StatusText if !request_side => text(p.reason),
        Query::Version if !request_side => {
            let mut v = text("HTTP/");
            decimal(u64::from(p.head.major), &mut v);
            v.push(b'.');
            decimal(u64::from(p.head.minor), &mut v);
            v
        }
        Query::Raw | Query::RawCrlf => {
            let mut first = bytes();
            if request_side {
                first.extend_from_slice(p.request.split("\r\n").next().unwrap_or("").as_bytes());
            } else {
                status_line(&p, &mut first);
            }
            raw(&first, lines, if q == Query::Raw { b"\0" } else { b"\r\n" })
        }
        Query::RequestMethod => text(w::request_line(p.request).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.0),
        Query::Uri => text(w::request_line(p.request).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.1),
        _ => return Err(ERROR_WINHTTP_HEADER_NOT_FOUND),
    };
    let have = ptr::read_u32(len);
    if modifiers & (FLAG_NUMBER | FLAG_NUMBER64) != 0 {
        let s = core::str::from_utf8(&value).unwrap_or("");
        let n = w::number(s).ok_or(ERROR_INVALID_DATA)?;
        let size = if modifiers & FLAG_NUMBER64 != 0 { 8 } else { 4 };
        if buf == 0 || have < size {
            ptr::write_u32(len, size);
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        if size == 8 {
            ptr::write_u64(buf, n);
        } else {
            ptr::write_u32(buf, n as u32);
        }
        ptr::write_u32(len, size);
    } else {
        let units: Vec<u16, ProcessHeap> = utf16(&value);
        let need = (units.len() as u32 + 1) * 2;
        if buf == 0 || have < need {
            ptr::write_u32(len, need);
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        let out = GuestPtr::<u16>::new(buf);
        for (i, &u) in units.iter().enumerate() {
            out.add(i).write(u);
        }
        out.add(units.len()).write(0);
        ptr::write_u32(len, need - 2);
    }
    if by_name && index != 0 {
        ptr::write_u32(index, idx as u32 + 1);
    }
    Ok(1)
}
