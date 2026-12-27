//! What monikers save in a stream ([MS-OSHARED] 2.3.7.3 to 2.3.7.9), the
//! display names with a syntax of their own, and the byte patterns by which
//! a file's class is found (Learn, `GetClassFile`).
//!
//! A moniker is read from a stream that goes on after it, so reading takes
//! exactly the moniker's bytes; a length in it is followed in small steps,
//! so that memory is only taken for bytes that are there.

use alloc::vec::Vec;

use com::{guid, hr};

use crate::propset::Text;
use crate::wire::{CORRUPT, append_u32, append_units, put, units};
use crate::{Alloc, Result, copied, extend, push};

/// Fills a buffer with the stream's next bytes, or fails.
pub type Input<'a> = &'a mut dyn FnMut(&mut [u8]) -> Result<()>;

fn take<const N: usize>(from: Input) -> Result<[u8; N]> {
    let mut b = [0; N];
    from(&mut b)?;
    Ok(b)
}

fn number(from: Input) -> Result<u32> {
    take(from).map(u32::from_le_bytes)
}

/// The next `n` bytes.
fn block<A: Alloc>(a: &A, from: Input, n: u32) -> Result<Vec<u8, A>> {
    const STEP: usize = 4096;
    let (mut v, mut left) = (Vec::new_in(a.clone()), n as usize);
    while left > 0 {
        let (at, step) = (v.len(), left.min(STEP));
        extend(&mut v, step, 0)?;
        from(&mut v[at..])?;
        left -= step;
    }
    Ok(v)
}

/// A file moniker: how many `..` its path begins with, and the rest of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileData<W> {
    pub up: u16,
    pub path: W,
}

const VERSION: u16 = 0xDEAD;
/// The kind of the path in UTF-16 that follows.
const UNICODE_PATH: u16 = 3;

impl<A: Alloc> FileData<Vec<u16, A>> {
    pub fn read<T: Text<A>>(a: &A, text: &T, from: Input) -> Result<Self> {
        let up = u16::from_le_bytes(take(from)?);
        let n = number(from)?;
        let ansi = block(a, from, n)?;
        let end = ansi.iter().position(|&c| c == 0).unwrap_or(ansi.len());
        // The server's end, the version and 20 reserved bytes.
        take::<2>(from)?;
        if u16::from_le_bytes(take(from)?) != VERSION {
            return Err(CORRUPT);
        }
        take::<20>(from)?;
        let more = number(from)?;
        if more == 0 {
            return Ok(FileData { up, path: text.wide(text.ansi(), &ansi[..end])? });
        }
        let n = number(from)?;
        if u16::from_le_bytes(take(from)?) != UNICODE_PATH || n % 2 != 0 || n.checked_add(6) != Some(more) {
            return Err(CORRUPT);
        }
        // A stream that ends in the path gives what there is of it: Windows
        // loads one that lacks its last byte (native run r2); what the path
        // is then is inferred.
        let mut path = Vec::new_in(a.clone());
        for _ in 0..n / 2 {
            let Ok(c) = take(from) else { break };
            push(&mut path, u16::from_le_bytes(c))?;
        }
        Ok(FileData { up, path })
    }
}

impl FileData<&[u16]> {
    pub fn write<A: Alloc, T: Text<A>>(&self, a: &A, text: &T) -> Result<Vec<u8, A>> {
        let ansi = text.bytes(text.ansi(), self.path)?;
        let mut out = Vec::new_in(a.clone());
        put(&mut out, &self.up.to_le_bytes())?;
        append_u32(&mut out, count(ansi.len() + 1)?)?;
        put(&mut out, &ansi)?;
        put(&mut out, &[0])?;
        put(&mut out, &server_end(self.path).to_le_bytes())?;
        put(&mut out, &VERSION.to_le_bytes())?;
        put(&mut out, &[0; 20])?;
        if text.wide(text.ansi(), &ansi)? == self.path {
            append_u32(&mut out, 0)?;
        } else {
            let n = count(2 * self.path.len())?;
            append_u32(&mut out, n + 6)?;
            append_u32(&mut out, n)?;
            put(&mut out, &UNICODE_PATH.to_le_bytes())?;
            append_units(&mut out, self.path)?;
        }
        Ok(out)
    }
}

fn count(n: usize) -> Result<u32> {
    u32::try_from(n).ok().filter(|&n| n <= u32::MAX - 6).ok_or(CORRUPT)
}

/// How many units the `\\server\share` a path begins with has; 0xFFFF
/// without one.
fn server_end(p: &[u16]) -> u16 {
    let sep = |c: &u16| *c == u16::from(b'\\');
    if !(p.len() > 2 && p[..2].iter().all(sep)) {
        return u16::MAX;
    }
    let mut seps = p.iter().enumerate().skip(2).filter(|(_, c)| sep(c)).map(|(i, _)| i);
    seps.next();
    u16::try_from(seps.next().unwrap_or(p.len())).unwrap_or(u16::MAX)
}

/// One text of an item moniker: its bytes' count, the text with a NUL in the
/// program's code page, and in UTF-16 when that loses something.
fn read_text<A: Alloc, T: Text<A>>(a: &A, text: &T, from: Input) -> Result<Vec<u16, A>> {
    let n = number(from)?;
    let b = block(a, from, n)?;
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    match b.get(end + 1..) {
        Some(w) if !w.is_empty() => units(a, w),
        _ => text.wide(text.ansi(), &b[..end]),
    }
}

fn write_text<A: Alloc, T: Text<A>>(out: &mut Vec<u8, A>, text: &T, s: &[u16]) -> Result<()> {
    let ansi = text.bytes(text.ansi(), s)?;
    let same = text.wide(text.ansi(), &ansi)? == s;
    append_u32(out, count(ansi.len() + 1 + if same { 0 } else { 2 * s.len() })?)?;
    put(out, &ansi)?;
    put(out, &[0])?;
    if same { Ok(()) } else { append_units(out, s) }
}

/// An item moniker's delimiter and name.
pub fn read_item<A: Alloc, T: Text<A>>(a: &A, text: &T, from: Input) -> Result<(Vec<u16, A>, Vec<u16, A>)> {
    let delimiter = read_text(a, text, from)?;
    Ok((delimiter, read_text(a, text, from)?))
}

pub fn write_item<A: Alloc, T: Text<A>>(a: &A, text: &T, delimiter: &[u16], item: &[u16]) -> Result<Vec<u8, A>> {
    let mut out = Vec::new_in(a.clone());
    write_text(&mut out, text, delimiter)?;
    write_text(&mut out, text, item)?;
    Ok(out)
}

/// An anti-moniker of a stream removes fewer monikers than this. The format
/// has it as the most there may be (\[MS-OSHARED\] 2.3.7.4), but Windows
/// refuses it too (native run r2); that one less is taken is inferred.
const MAX_ANTI: u32 = 1 << 20;

/// An anti-moniker: how many monikers it removes. Its name has three
/// characters for each, so a count is not taken as it comes.
pub fn read_anti(from: Input) -> Result<u32> {
    let n = number(from)?;
    if n < MAX_ANTI { Ok(n) } else { Err(hr::E_INVALIDARG) }
}

/// The count a composite begins with.
pub fn read_count(from: Input) -> Result<u32> {
    number(from)
}

/// A class moniker: the class, and the parameters after it (their layout is
/// inferred: a count of bytes, then UTF-16).
pub fn read_class<A: Alloc>(a: &A, from: Input) -> Result<([u8; 16], Vec<u16, A>)> {
    let clsid = take(from)?;
    let n = number(from)?;
    Ok((clsid, units(a, &block(a, from, n)?)?))
}

pub fn write_class<A: Alloc>(a: &A, clsid: &[u8; 16], params: &[u16]) -> Result<Vec<u8, A>> {
    let mut out = copied(a, clsid)?;
    append_u32(&mut out, count(2 * params.len())?)?;
    append_units(&mut out, params)?;
    Ok(out)
}

/// Bytes with their count before them (an objref moniker's marshal data).
pub fn read_block<A: Alloc>(a: &A, from: Input) -> Result<Vec<u8, A>> {
    let n = number(from)?;
    block(a, from, n)
}

pub fn write_block<A: Alloc>(a: &A, b: &[u8]) -> Result<Vec<u8, A>> {
    let mut out = Vec::new_in(a.clone());
    append_u32(&mut out, count(b.len())?)?;
    put(&mut out, b)?;
    Ok(out)
}

// ------------------------------------------------------------ display names

const CLSID_PREFIX: &str = "clsid:";
const OBJREF_PREFIX: &str = "objref:";
const COLON: u16 = b':' as u16;
/// The units of a GUID without its braces.
const GUID_UNITS: usize = 36;

fn after<'a>(s: &'a [u16], prefix: &str) -> Option<&'a [u16]> {
    let same = |(a, b): (&u16, u8)| u8::try_from(*a).is_ok_and(|a| a.eq_ignore_ascii_case(&b));
    (s.len() >= prefix.len() && s.iter().zip(prefix.bytes()).all(same)).then(|| &s[prefix.len()..])
}

/// A class moniker's name, `clsid:` GUID [`;`parameters] `:` at the
/// beginning of `s`: the class, the parameters (from their `;` on), and how
/// many units it has. The last colon may be missing at the end.
pub fn parse_class_name(s: &[u16]) -> Option<([u8; 16], &[u16], usize)> {
    let rest = after(s, CLSID_PREFIX)?;
    let (id, tail) = rest.split_at_checked(GUID_UNITS)?;
    let mut g = [0; 16];
    let braced = |i: usize| match i {
        0 => u16::from(b'{'),
        i if i <= GUID_UNITS => id[i - 1],
        i if i == GUID_UNITS + 1 => u16::from(b'}'),
        _ => 0,
    };
    if !guid::parse_braced(braced, &mut g) {
        return None;
    }
    let end = tail.iter().position(|&c| c == COLON);
    let params = &tail[..end.unwrap_or(tail.len())];
    if params.first().is_some_and(|&c| c != u16::from(b';')) {
        return None;
    }
    Some((g, params, CLSID_PREFIX.len() + GUID_UNITS + params.len() + usize::from(end.is_some())))
}

pub fn class_name<A: Alloc>(a: &A, clsid: &[u8; 16], params: &[u16]) -> Result<Vec<u16, A>> {
    let mut out = Vec::new_in(a.clone());
    CLSID_PREFIX.encode_utf16().try_for_each(|c| push(&mut out, c))?;
    guid::format(clsid)[1..=GUID_UNITS].iter().chain(params).chain(&[COLON]).try_for_each(|&c| push(&mut out, c))?;
    Ok(out)
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const PAD: u16 = b'=' as u16;

/// An objref moniker's name: `objref:`, the bytes in base 64, `:`.
pub fn objref_name<A: Alloc>(a: &A, b: &[u8]) -> Result<Vec<u16, A>> {
    let mut out = Vec::new_in(a.clone());
    OBJREF_PREFIX.encode_utf16().try_for_each(|c| push(&mut out, c))?;
    for c in b.chunks(3) {
        let v = c.iter().fold(0u32, |v, &b| v << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            let digit = DIGITS[(v >> (18 - 6 * i)) as usize & 63];
            push(&mut out, if i <= c.len() { u16::from(digit) } else { PAD })?;
        }
    }
    push(&mut out, COLON)?;
    Ok(out)
}

/// The bytes of an objref moniker's name at the beginning of `s`, and how
/// many units it has.
pub fn parse_objref_name<A: Alloc>(a: &A, s: &[u16]) -> Result<Option<(Vec<u8, A>, usize)>> {
    let Some(rest) = after(s, OBJREF_PREFIX) else { return Ok(None) };
    let end = rest.iter().position(|&c| c == COLON).unwrap_or(rest.len());
    let digits = &rest[..end];
    let body = digits.iter().position(|&c| c == PAD).unwrap_or(end);
    if !end.is_multiple_of(4) || end - body > 2 || digits[body..].iter().any(|&c| c != PAD) {
        return Ok(None);
    }
    let mut out = Vec::new_in(a.clone());
    let (mut v, mut bits) = (0u32, 0);
    for &c in &digits[..body] {
        let Some(d) = DIGITS.iter().position(|&d| u16::from(d) == c) else { return Ok(None) };
        (v, bits) = (v << 6 | d as u32, bits + 6);
        if bits >= 8 {
            bits -= 8;
            push(&mut out, (v >> bits) as u8)?;
        }
    }
    let used = OBJREF_PREFIX.len() + end + usize::from(end < rest.len());
    Ok(Some((out, used)))
}

// ------------------------------------------------------------ file types

/// One entry of a class under `FileType` in the registry: `offset, cb, mask,
/// value`. The offset counts from the end when it is negative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern<B> {
    pub offset: i64,
    /// All ones when the entry has none.
    pub mask: Option<B>,
    pub value: B,
}

/// The most bytes a pattern covers here; a longer one matches nothing.
const MAX_PATTERN: usize = 4096;

fn trimmed(mut s: &[u16]) -> &[u16] {
    let space = |c: &u16| *c == u16::from(b' ') || *c == u16::from(b'\t');
    while let [c, r @ ..] = s
        && space(c)
    {
        s = r;
    }
    while let [r @ .., c] = s
        && space(c)
    {
        s = r;
    }
    s
}

fn integer(s: &[u16]) -> Option<i64> {
    let (neg, s) = match s {
        [m, r @ ..] if *m == u16::from(b'-') => (true, r),
        s => (false, s),
    };
    if s.is_empty() || s.len() > 10 {
        return None;
    }
    let v = s.iter().try_fold(0i64, |v, &c| Some(10 * v + i64::from(char::from_u32(c.into())?.to_digit(10)?)))?;
    Some(if neg { -v } else { v })
}

fn hex<A: Alloc>(a: &A, s: &[u16], n: usize) -> Result<Option<Vec<u8, A>>> {
    if s.len() != 2 * n {
        return Ok(None);
    }
    let digit = |c: u16| char::from_u32(c.into())?.to_digit(16);
    let mut v = Vec::new_in(a.clone());
    for p in s.as_chunks::<2>().0 {
        let (Some(h), Some(l)) = (digit(p[0]), digit(p[1])) else { return Ok(None) };
        push(&mut v, (h << 4 | l) as u8)?;
    }
    Ok(Some(v))
}

impl<A: Alloc> Pattern<Vec<u8, A>> {
    /// `None` for an entry that is none.
    pub fn parse(a: &A, s: &[u16]) -> Result<Option<Self>> {
        let mut parts = s.split(|&c| c == u16::from(b',')).map(trimmed);
        let (Some(offset), Some(n), Some(mask), Some(value), None) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Ok(None);
        };
        let (Some(offset), Some(n)) = (integer(offset), integer(n)) else { return Ok(None) };
        let Some(n) = usize::try_from(n).ok().filter(|n| (1..=MAX_PATTERN).contains(n)) else { return Ok(None) };
        let Some(value) = hex(a, value, n)? else { return Ok(None) };
        let mask = if mask.is_empty() {
            None
        } else {
            match hex(a, mask, n)? {
                None => return Ok(None),
                m => m,
            }
        };
        Ok(Some(Pattern { offset, mask, value }))
    }

    /// Where the bytes are in a file of `size` bytes.
    pub fn place(&self, size: u64) -> Option<u64> {
        let at = if self.offset < 0 { size.checked_add_signed(self.offset)? } else { self.offset as u64 };
        (at.checked_add(self.value.len() as u64)? <= size).then_some(at)
    }

    /// Whether the file's bytes at that place match.
    pub fn matches(&self, b: &[u8]) -> bool {
        let mask = |i: usize| self.mask.as_ref().map_or(0xFF, |m| m[i]);
        b.len() == self.value.len() && b.iter().zip(&self.value).enumerate().all(|(i, (b, v))| b & mask(i) == *v)
    }
}
