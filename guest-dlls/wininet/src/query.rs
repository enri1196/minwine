//! `HttpQueryInfoA/W` (M11, D835 item 5) over the `HEADERS` answer cached
//! when the response arrived (a `HeadersHeader`, the reason phrase, the
//! response header lines, the request as sent and the redirect URLs), or
//! before the request is sent, the request headers added so far. The
//! levels and lookups are `inet::wininet`'s and `inet::winhttp`'s.

use http_host::headers::Answer;
use http_host::text::{Bytes, bytes, copy, push};
use inet::winhttp::{Query, find, number, request_headers, request_line};
use nt_types::http::error as he;

use crate::handle::HInternet;
use crate::object::HANDLES;
use crate::ptr::{GuestPtr, SystemTime};
use crate::text::{Char, Output};
use crate::{ERROR_INCORRECT_HANDLE_STATE, ERROR_INTERNAL_ERROR, ERROR_INVALID_PARAMETER, succeeded};

/// `HTTP_QUERY_FLAG_*`.
const FLAG_REQUEST_HEADERS: u32 = 0x8000_0000;
const FLAG_SYSTEMTIME: u32 = 0x4000_0000;
const FLAG_NUMBER: u32 = 0x2000_0000;
const FLAG_COALESCE: u32 = 0x1000_0000;
const FLAG_NUMBER64: u32 = 0x0800_0000;

/// `BOOL HttpQueryInfoW(HINTERNET hRequest, DWORD dwInfoLevel, LPVOID
/// lpBuffer, LPDWORD lpdwBufferLength, LPDWORD lpdwIndex)` (D835 item 5).
#[unsafe(no_mangle)]
pub extern "system" fn HttpQueryInfoW(
    h: HInternet,
    level: u32,
    buffer: GuestPtr<u8>,
    size: GuestPtr<u32>,
    index: GuestPtr<u32>,
) -> u32 {
    succeeded(query_info::<u16>(h, level, Output { buffer, size }, index))
}

/// `HttpQueryInfoA`: [`HttpQueryInfoW`] with ANSI strings, sizes in bytes.
#[unsafe(no_mangle)]
pub extern "system" fn HttpQueryInfoA(
    h: HInternet,
    level: u32,
    buffer: GuestPtr<u8>,
    size: GuestPtr<u32>,
    index: GuestPtr<u32>,
) -> u32 {
    succeeded(query_info::<u8>(h, level, Output { buffer, size }, index))
}

fn text(s: &str) -> Result<Bytes, u32> {
    copy(s.as_bytes())
}

/// The raw block: the first line, then each header line, each ended by
/// `sep`. `HTTP_QUERY_RAW_HEADERS` (`\0`): the string's own NUL is the
/// extra one that ends the list; `RAW_HEADERS_CRLF`: an empty line ends it.
fn raw(first: &[u8], lines: &str, crlf: bool) -> Result<Bytes, u32> {
    let sep: &[u8] = if crlf { b"\r\n" } else { b"\0" };
    let mut v = bytes();
    let lines = lines.split("\r\n").map(str::as_bytes);
    for l in core::iter::once(first).chain(lines).filter(|l| !l.is_empty()) {
        push(&mut v, l)?;
        push(&mut v, sep)?;
    }
    if crlf {
        push(&mut v, sep)?;
    }
    Ok(v)
}

/// The header's number among those of its name is at `index`, if that is
/// given.
fn query_info<C: Char>(h: HInternet, level: u32, out: Output, index: GuestPtr<u32>) -> Result<(), u32> {
    if out.size.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let (block, added) = {
        let mut handles = HANDLES.lock();
        let (_, request) = handles.request(h)?;
        (request.headers.as_deref().map(copy).transpose()?, copy(&request.added)?)
    };
    let modifiers = level & 0xFFFF_0000;
    if modifiers & !(FLAG_REQUEST_HEADERS | FLAG_SYSTEMTIME | FLAG_NUMBER | FLAG_COALESCE | FLAG_NUMBER64) != 0 {
        return Err(he::INVALID_QUERY_REQUEST);
    }
    let q = inet::wininet::query(level & 0xFFFF).ok_or(he::INVALID_QUERY_REQUEST)?;
    let answer = match &block {
        Some(b) => Some(Answer::parse(b).ok_or(ERROR_INTERNAL_ERROR)?),
        None => None,
    };
    let request_side = modifiers & FLAG_REQUEST_HEADERS != 0;
    let lines = match (&answer, request_side) {
        (Some(a), true) => request_headers(a.request),
        (None, true) => core::str::from_utf8(&added).unwrap_or(""),
        (Some(a), false) => a.response,
        (None, false) => return Err(ERROR_INCORRECT_HANDLE_STATE),
    };
    let idx = if index.is_null() { 0 } else { index.read() as usize };
    let not_found = he::HEADER_NOT_FOUND;
    let answered = answer.ok_or(not_found);
    let mut by_name = false;
    let value: Bytes = match q {
        Query::Header(n) => {
            by_name = true;
            text(find(lines, n, idx).ok_or(not_found)?.0)?
        }
        Query::Custom => {
            // wininet's HTTP_QUERY_CUSTOM: the name is in lpBuffer.
            if out.buffer.is_null() {
                return Err(ERROR_INVALID_PARAMETER);
            }
            let n = C::to_utf8(C::string(out.buffer.cast()))?;
            let n = core::str::from_utf8(&n).map_err(|_| ERROR_INVALID_PARAMETER)?;
            by_name = true;
            text(find(lines, n, idx).ok_or(not_found)?.0)?
        }
        _ if idx > 0 => return Err(not_found),
        Query::StatusCode | Query::StatusText | Query::Version if request_side => return Err(not_found),
        Query::StatusCode => answered?.status()?,
        Query::StatusText => text(answered?.reason)?,
        Query::Version => answered?.version()?,
        Query::Raw | Query::RawCrlf => {
            let first = match &answer {
                Some(a) if request_side => text(a.request_line())?,
                Some(a) => a.status_line()?,
                None => bytes(),
            };
            raw(&first, lines, q == Query::RawCrlf)?
        }
        Query::RequestMethod => text(request_line(answered?.request).ok_or(not_found)?.0)?,
        Query::Uri => text(request_line(answered?.request).ok_or(not_found)?.1)?,
    };
    let s = core::str::from_utf8(&value).unwrap_or("");
    if modifiers & (FLAG_NUMBER | FLAG_NUMBER64) != 0 {
        let n = number(s).ok_or(he::INVALID_HEADER)?;
        if modifiers & FLAG_NUMBER64 != 0 {
            out.value(n)?;
        } else {
            out.value(n as u32)?;
        }
    } else if modifiers & FLAG_SYSTEMTIME != 0 {
        out.value(SystemTime::from(inet::wininet::parse_time(s.as_bytes()).ok_or(he::INVALID_HEADER)?))?;
    } else {
        out.text::<C>(&value)?;
    }
    if by_name && !index.is_null() {
        index.write(idx as u32 + 1);
    }
    Ok(())
}
