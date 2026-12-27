//! The streams OLE keeps in an object's storage ([MS-OLEDS] 2.3): what the
//! object is (`\1CompObj`), whether it is a link (`\1Ole`) and pictures of
//! it (`\2OlePres000` and on).
//!
//! The parsers take the whole stream. Every length is checked against what
//! is left of it.

use alloc::vec::Vec;

use com::hr;

use crate::wire::{Reader, append_u32, append_units, put, units};
use crate::{Alloc, Result};

/// A stream's name: `COMP_OBJ`, `OLE` and `NATIVE`.
pub const COMP_OBJ: &str = "\u{1}CompObj";
pub const OLE: &str = "\u{1}Ole";
pub const OLE10_NATIVE: &str = "\u{1}Ole10Native";
/// The name of presentation stream `n`, which is below 1000.
pub fn presentation_name(n: u32) -> [u16; 11] {
    let mut name = [2, 0x4F, 0x6C, 0x65, 0x50, 0x72, 0x65, 0x73, 0, 0, 0];
    for (i, d) in [n / 100 % 10, n / 10 % 10, n % 10].iter().enumerate() {
        name[8 + i] = 0x30 + *d as u16;
    }
    name
}

/// A clipboard format: a standard one's number, or a registered one's name
/// in units of `T`, without its NUL (2.3.1, 2.3.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Format<T> {
    None,
    Standard(u32),
    Named(T),
}

/// The marks of a standard format.
const STANDARD: u32 = 0xFFFF_FFFF;
const STANDARD_TOO: u32 = 0xFFFF_FFFE;

/// Read a format whose name has at most `most` units of `size` bytes; a
/// longer one is `DV_E_CLIPFORMAT` (notes 16, 24 and 25).
fn read_format<'a>(r: &mut Reader<'a>, most: u32, size: usize) -> Result<Format<&'a [u8]>> {
    match r.u32()? {
        0 => Ok(Format::None),
        STANDARD | STANDARD_TOO => Ok(Format::Standard(r.u32()?)),
        n if n > most => Err(hr::DV_E_CLIPFORMAT),
        n => {
            let name = r.take(n as usize * size)?;
            let end = name.chunks(size).position(|c| c.iter().all(|&b| b == 0)).map_or(name.len(), |i| i * size);
            Ok(Format::Named(&name[..end]))
        }
    }
}

fn write_format<A: Alloc>(out: &mut Vec<u8, A>, f: &Format<&[u8]>) -> Result<()> {
    match f {
        Format::None => append_u32(out, 0),
        Format::Standard(cf) => {
            append_u32(out, STANDARD)?;
            append_u32(out, *cf)
        }
        Format::Named(n) => put_ansi(out, n),
    }
}

/// A length with the NUL, the text, the NUL; an empty text is a length of 0.
fn put_ansi<A: Alloc>(out: &mut Vec<u8, A>, s: &[u8]) -> Result<()> {
    if s.is_empty() {
        return append_u32(out, 0);
    }
    append_u32(out, s.len() as u32 + 1)?;
    put(out, s)?;
    put(out, &[0])
}

fn put_wide<A: Alloc>(out: &mut Vec<u8, A>, s: &[u16]) -> Result<()> {
    if s.is_empty() {
        return append_u32(out, 0);
    }
    append_u32(out, s.len() as u32 + 1)?;
    append_units(out, s)?;
    put(out, &[0, 0])
}

/// A counted text without its NUL.
fn counted<'a>(r: &mut Reader<'a>, size: usize) -> Result<&'a [u8]> {
    let n = r.count(size)?;
    let s = r.take(n * size)?;
    let end = s.chunks(size).position(|c| c.iter().all(|&b| b == 0)).unwrap_or(n);
    Ok(&s[..end * size])
}

/// Which text a `\1CompObj` stream has: old ones have no Unicode part.
#[derive(Clone, Debug)]
pub enum UserType<A: Alloc> {
    Ansi(Vec<u8, A>),
    Wide(Vec<u16, A>),
}

/// What `ReadFmtUserTypeStg` reads (2.3.8).
#[derive(Debug)]
pub struct CompObj<A: Alloc> {
    pub user_type: UserType<A>,
    pub format: Format<Vec<u8, A>>,
}

/// The mark before the Unicode part.
const UNICODE: u32 = 0x71B2_39F4;
const HEAD: usize = 28;
const MOST_NAME: u32 = 0x190;

impl<A: Alloc> CompObj<A> {
    pub fn parse(a: &A, b: &[u8]) -> Result<Self> {
        let mut r = Reader::new(b);
        r.take(HEAD)?;
        let ansi = counted(&mut r, 1)?;
        let format = match read_format(&mut r, MOST_NAME, 1)? {
            Format::None => Format::None,
            Format::Standard(cf) => Format::Standard(cf),
            Format::Named(n) => Format::Named(crate::copied(a, n)?),
        };
        let user_type = match wide_user_type(&mut r) {
            Some(w) => UserType::Wide(units(a, w)?),
            None => UserType::Ansi(crate::copied(a, ansi)?),
        };
        Ok(CompObj { user_type, format })
    }
}

/// The Unicode part's text, when the stream has that part.
fn wide_user_type<'a>(r: &mut Reader<'a>) -> Option<&'a [u8]> {
    // The reserved text: none, or too long a one, ends the stream.
    let n = r.u32().ok()?;
    if n == 0 || n > 0x28 {
        return None;
    }
    r.take(n as usize).ok()?;
    if r.u32().ok()? != UNICODE {
        return None;
    }
    counted(r, 2).ok()
}

/// The stream `WriteFmtUserTypeStg` writes: the text and the format in both
/// alphabets. The reserved text is the ProgID: a stream without it has no
/// Unicode part a reader looks at, so an unknown one is a NUL alone.
pub fn write_comp_obj<A: Alloc>(
    a: &A,
    clsid: &[u8; 16],
    ansi: (&[u8], &Format<&[u8]>, &[u8]),
    wide: (&[u16], &Format<&[u16]>, &[u16]),
) -> Result<Vec<u8, A>> {
    let mut out = Vec::new_in(a.clone());
    // The header's fields mean nothing to a reader (2.3.7).
    for v in [0xFFFE_0001, 0x0A03, u32::MAX] {
        append_u32(&mut out, v)?;
    }
    put(&mut out, clsid)?;
    let (user, format, prog) = ansi;
    put_ansi(&mut out, user)?;
    write_format(&mut out, format)?;
    if prog.is_empty() || prog.len() >= 0x28 {
        append_u32(&mut out, 1)?;
        put(&mut out, &[0])?;
    } else {
        put_ansi(&mut out, prog)?;
    }
    append_u32(&mut out, UNICODE)?;
    let (user, format, prog) = wide;
    put_wide(&mut out, user)?;
    match format {
        Format::None => append_u32(&mut out, 0)?,
        Format::Standard(cf) => {
            append_u32(&mut out, STANDARD)?;
            append_u32(&mut out, *cf)?;
        }
        Format::Named(n) => put_wide(&mut out, n)?,
    }
    put_wide(&mut out, prog)?;
    Ok(out)
}

/// `\1Ole`'s version.
const OLE_VERSION: u32 = 0x0200_0001;
/// `\1Ole`'s flags: the object is a link; it is to be converted to the
/// storage's class. The second is not in [MS-OLEDS].
pub const FLAG_LINK: u32 = 1;
pub const FLAG_CONVERT: u32 = 4;

/// What `\1Ole` says of a link; a moniker is its class and its data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Link<'a> {
    pub relative: Option<&'a [u8]>,
    pub absolute: Option<&'a [u8]>,
    pub clsid: [u8; 16],
    pub display_name: &'a [u8],
    /// The link's, the check's and the source's time.
    pub times: [u64; 3],
}

/// The `\1Ole` stream (2.3.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ole<'a> {
    pub flags: u32,
    pub update: u32,
    pub reserved: Option<&'a [u8]>,
    pub link: Option<Link<'a>>,
}

/// A moniker's bytes: their count includes its own four.
fn read_moniker<'a>(r: &mut Reader<'a>) -> Result<Option<&'a [u8]>> {
    match r.u32()? as usize {
        0 => Ok(None),
        n => r.take(n.checked_sub(4).ok_or(crate::wire::CORRUPT)?).map(Some),
    }
}

fn put_moniker<A: Alloc>(out: &mut Vec<u8, A>, m: Option<&[u8]>) -> Result<()> {
    let Some(m) = m else { return append_u32(out, 0) };
    append_u32(out, m.len() as u32 + 4)?;
    put(out, m)
}

impl<'a> Ole<'a> {
    pub fn parse(b: &'a [u8]) -> Result<Self> {
        let r = &mut Reader::new(b);
        if r.u32()? != OLE_VERSION {
            return Err(hr::DV_E_CLIPFORMAT);
        }
        let (flags, update) = (r.u32()?, r.u32()?);
        if r.u32()? != 0 {
            return Err(hr::DV_E_CLIPFORMAT);
        }
        let reserved = read_moniker(r)?;
        if flags & FLAG_LINK == 0 {
            return Ok(Ole { flags, update, reserved, link: None });
        }
        let relative = read_moniker(r)?;
        let absolute = read_moniker(r)?;
        if r.u32()? != u32::MAX {
            return Err(hr::STG_E_INVALIDHEADER);
        }
        let mut clsid = [0; 16];
        clsid.copy_from_slice(r.take(16)?);
        let display_name = counted(r, 2)?;
        r.u32()?;
        let mut times = [0; 3];
        for t in &mut times {
            *t = u64::from(r.u32()?) | u64::from(r.u32()?) << 32;
        }
        let link = Some(Link { relative, absolute, clsid, display_name, times });
        Ok(Ole { flags, update, reserved, link })
    }

    pub fn write<A: Alloc>(&self, a: &A) -> Result<Vec<u8, A>> {
        let mut out = Vec::new_in(a.clone());
        for v in [OLE_VERSION, self.flags, self.update, 0] {
            append_u32(&mut out, v)?;
        }
        put_moniker(&mut out, self.reserved)?;
        if let Some(l) = &self.link {
            put_moniker(&mut out, l.relative)?;
            put_moniker(&mut out, l.absolute)?;
            append_u32(&mut out, u32::MAX)?;
            put(&mut out, &l.clsid)?;
            append_u32(&mut out, l.display_name.len() as u32 / 2 + 1)?;
            put(&mut out, l.display_name)?;
            put(&mut out, &[0; 6])?;
            for t in l.times {
                put(&mut out, &t.to_le_bytes())?;
            }
        }
        Ok(out)
    }
}

/// A picture of an object (2.3.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation<'a> {
    pub format: Format<&'a [u8]>,
    /// A `DVTARGETDEVICE` in its stored form.
    pub target: Option<&'a [u8]>,
    pub aspect: u32,
    pub lindex: i32,
    pub advf: u32,
    /// Its extent: pixels, or hundredths of a millimetre for a metafile.
    pub extent: [u32; 2],
    pub data: &'a [u8],
}

const CF_BITMAP: u32 = 2;
const CF_METAFILEPICT: u32 = 3;

impl<'a> Presentation<'a> {
    pub fn parse(b: &'a [u8]) -> Result<Self> {
        let r = &mut Reader::new(b);
        let format = read_format(r, 0x201, 1)?;
        if matches!(format, Format::None | Format::Standard(CF_BITMAP)) {
            return Err(hr::DV_E_CLIPFORMAT);
        }
        // The size includes its own four bytes.
        let target = match r.u32()? {
            0..4 => return Err(crate::wire::CORRUPT),
            4 => None,
            n => Some(r.take(n as usize - 4)?),
        };
        let (aspect, lindex, advf) = (r.u32()?, r.u32()?.cast_signed(), r.u32()?);
        r.u32()?;
        let extent = [r.u32()?, r.u32()?];
        // A stream that ends before its data do has as much as there is; the
        // largest lengths are refused (native run r2, where the limit is one
        // of 0x7FFFFFFF).
        let n = r.u32()?;
        if n >= i32::MAX.cast_unsigned() {
            return Err(crate::wire::CORRUPT);
        }
        let n = r.left().min(n as usize);
        Ok(Presentation { format, target, aspect, lindex, advf, extent, data: r.take(n)? })
    }

    pub fn write<A: Alloc>(&self, a: &A) -> Result<Vec<u8, A>> {
        let mut out = Vec::new_in(a.clone());
        write_format(&mut out, &self.format)?;
        let target = self.target.unwrap_or_default();
        append_u32(&mut out, target.len() as u32 + 4)?;
        put(&mut out, target)?;
        for v in [self.aspect, self.lindex.cast_unsigned(), self.advf, 0, self.extent[0], self.extent[1]] {
            append_u32(&mut out, v)?;
        }
        append_u32(&mut out, self.data.len() as u32)?;
        put(&mut out, self.data)?;
        if self.format == Format::Standard(CF_METAFILEPICT) {
            put(&mut out, &[0; 18])?;
        }
        Ok(out)
    }
}
