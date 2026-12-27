//! A request's header lines, and the host's `HEADERS` answer.

use inet::wininet::add_header;
use nt_types::abi::Plain;
use nt_types::http::{HeadersHeader, error};

use crate::text::{Bytes, bytes, copy, push, room_for};

/// Apply each header line of `text` (CRLF or LF separated; empty lines
/// skipped) to `block` with `modifiers` (`inet::wininet::add_header`,
/// D835 item 4). The first line that fails stops the rest; the lines
/// before it stay.
pub fn add_lines(block: &mut Bytes, text: &[u8], modifiers: u32) -> Result<(), u32> {
    let text = core::str::from_utf8(text).map_err(|_| error::INVALID_HEADER)?;
    for line in text.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()) {
        let edit = add_header(core::str::from_utf8(block).unwrap_or(""), line, modifiers)?;
        let Some(e) = edit else { continue };
        let mut next = room_for(block.len() + line.len() + 4)?;
        push(&mut next, &block[..e.start])?;
        for p in e.parts {
            push(&mut next, p.as_bytes())?;
        }
        push(&mut next, &block[e.end..])?;
        *block = next;
    }
    Ok(())
}

/// The parts of a `HEADERS` answer.
#[derive(Clone, Copy, Debug)]
pub struct Answer<'a> {
    pub head: HeadersHeader,
    pub reason: &'a str,
    /// The response's header lines.
    pub response: &'a str,
    /// The request as it was sent: its line and its headers.
    pub request: &'a str,
    /// The URLs that redirects went to, each ended by LF.
    pub redirects: &'a [u8],
}

impl<'a> Answer<'a> {
    pub fn parse(b: &'a [u8]) -> Option<Answer<'a>> {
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
        Some(Answer { head, reason, response, request, redirects })
    }

    /// `HTTP/1.1`.
    pub fn version(&self) -> Result<Bytes, u32> {
        let mut v = copy(b"HTTP/")?;
        decimal(u64::from(self.head.major), &mut v)?;
        push(&mut v, b".")?;
        decimal(u64::from(self.head.minor), &mut v)?;
        Ok(v)
    }

    /// `200`.
    pub fn status(&self) -> Result<Bytes, u32> {
        let mut v = bytes();
        decimal(u64::from(self.head.status), &mut v)?;
        Ok(v)
    }

    /// `HTTP/1.1 200 OK`.
    pub fn status_line(&self) -> Result<Bytes, u32> {
        let mut v = self.version()?;
        for part in [b" ", &*self.status()?, b" ", self.reason.as_bytes()] {
            push(&mut v, part)?;
        }
        Ok(v)
    }

    /// `GET / HTTP/1.1`.
    pub fn request_line(&self) -> &'a str {
        self.request.split("\r\n").next().unwrap_or("")
    }
}

/// `n` in decimal, after `out`.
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
