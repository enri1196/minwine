//! `WinHttpQueryHeaders` (D750 item 11) over the `HEADERS` answer cached
//! when the response arrived: a `HeadersHeader`, the reason phrase, the
//! response header lines, the request as sent and the redirect URLs.

use inet::winhttp::{self as w, Query};
use nt_types::abi::Plain;
use nt_types::http::HeadersHeader;

use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::{Bytes, bytes, copy, push, utf8, utf16};
use crate::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
    ERROR_WINHTTP_HEADER_NOT_FOUND,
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
pub(crate) fn redirects(b: &[u8]) -> Option<&[u8]> {
    parts(b).map(|p| p.redirects)
}

fn text(s: &str) -> Result<Bytes, u32> {
    copy(s.as_bytes())
}

fn decimal(mut n: u64, out: &mut Bytes) -> Result<(), u32> {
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
    push(out, &d[i..])
}

/// `HTTP/1.1`.
fn version(head: &HeadersHeader) -> Result<Bytes, u32> {
    let mut v = text("HTTP/")?;
    decimal(u64::from(head.major), &mut v)?;
    push(&mut v, b".")?;
    decimal(u64::from(head.minor), &mut v)?;
    Ok(v)
}

fn status_line(p: &Parts<'_>) -> Result<Bytes, u32> {
    let mut v = version(&p.head)?;
    push(&mut v, b" ")?;
    decimal(u64::from(p.head.status), &mut v)?;
    push(&mut v, b" ")?;
    push(&mut v, p.reason.as_bytes())?;
    Ok(v)
}

/// The raw block: the first line, then each header line, each ended by
/// `sep`; then `sep` again.
fn raw(first: &[u8], lines: &str, sep: &[u8]) -> Result<Bytes, u32> {
    let mut v = bytes();
    push(&mut v, first)?;
    push(&mut v, sep)?;
    for l in lines.split("\r\n").filter(|l| !l.is_empty()) {
        push(&mut v, l.as_bytes())?;
        push(&mut v, sep)?;
    }
    push(&mut v, sep)?;
    Ok(v)
}

/// Answer from `block` into `buf`, whose size in bytes is at `len`; the
/// header's number among those of its name is at `index`, if that is given.
pub(crate) fn query_headers(
    block: &[u8],
    level: u32,
    name: GuestPtr<u16>,
    buf: GuestPtr<u8>,
    len: GuestPtr<u32>,
    index: GuestPtr<u32>,
) -> Result<(), u32> {
    if len.is_null() {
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
    let idx = if index.is_null() { 0 } else { index.read() as usize };
    let mut by_name = false;
    let value: Bytes = match q {
        Query::Header(n) => {
            by_name = true;
            text(w::find(lines, n, idx).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.0)?
        }
        Query::Custom => {
            if name.is_null() {
                return Err(ERROR_INVALID_PARAMETER);
            }
            let n = utf8(ptr::wide_str(name))?;
            let n = core::str::from_utf8(&n).map_err(|_| ERROR_INVALID_PARAMETER)?;
            by_name = true;
            text(w::find(lines, n, idx).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.0)?
        }
        _ if idx > 0 => return Err(ERROR_WINHTTP_HEADER_NOT_FOUND),
        Query::StatusCode if !request_side => {
            let mut v = bytes();
            decimal(u64::from(p.head.status), &mut v)?;
            v
        }
        Query::StatusText if !request_side => text(p.reason)?,
        Query::Version if !request_side => version(&p.head)?,
        Query::Raw | Query::RawCrlf => {
            let first =
                if request_side { text(p.request.split("\r\n").next().unwrap_or(""))? } else { status_line(&p)? };
            raw(&first, lines, if q == Query::Raw { b"\0" } else { b"\r\n" })?
        }
        Query::RequestMethod => text(w::request_line(p.request).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.0)?,
        Query::Uri => text(w::request_line(p.request).ok_or(ERROR_WINHTTP_HEADER_NOT_FOUND)?.1)?,
        _ => return Err(ERROR_WINHTTP_HEADER_NOT_FOUND),
    };
    let have = len.read();
    if modifiers & (FLAG_NUMBER | FLAG_NUMBER64) != 0 {
        let s = core::str::from_utf8(&value).unwrap_or("");
        let n = w::number(s).ok_or(ERROR_INVALID_DATA)?;
        let size = if modifiers & FLAG_NUMBER64 != 0 { 8 } else { 4 };
        if buf.is_null() || have < size {
            len.write(size);
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        if size == 8 {
            buf.cast::<u64>().write(n);
        } else {
            buf.cast::<u32>().write(n as u32);
        }
        len.write(size);
    } else {
        let mut units = utf16(&value)?;
        units.push(0);
        let need = units.len() as u32 * 2;
        if buf.is_null() || have < need {
            len.write(need);
            return Err(ERROR_INSUFFICIENT_BUFFER);
        }
        GuestSlice::new(buf.cast(), units.len()).copy_from(&units);
        // Without the NUL.
        len.write(need - 2);
    }
    if by_name && !index.is_null() {
        index.write(idx as u32 + 1);
    }
    Ok(())
}
