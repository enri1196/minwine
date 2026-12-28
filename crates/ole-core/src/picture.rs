//! Metafiles as pictures of objects (D1414): the files static objects are
//! saved as, one in the window of another, and the lines of an icon's label.

use alloc::vec::Vec;

use com::hr;
use metafile::wmf::{self, Header, meta};
use metafile::{Fields, Writer, emf};

use crate::wire::{CORRUPT, put};
use crate::{Alloc, Result};

/// Hundredths of a millimetre in an inch.
pub const HIMETRIC: u16 = 2540;
/// The first four bytes of a placeable metafile (MS-WMF 2.3.2.3).
const KEY: u32 = 0x9AC6_CDD7;
const PLACEABLE: usize = 22;

/// What the contents of a static object are, by their first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bitmap,
    Placeable,
    Enhanced,
}

pub fn kind_of(file: &[u8]) -> Option<Kind> {
    if file.starts_with(b"BM") {
        Some(Kind::Bitmap)
    } else if file.starts_with(&KEY.to_le_bytes()) {
        Some(Kind::Placeable)
    } else {
        emf::Header::read(file).map(|_| Kind::Enhanced)
    }
}

/// Whether `b` begins as a Windows metafile and has all the bytes its header
/// says. Its records are not looked at (native run r2).
pub fn is_windows(b: &[u8]) -> bool {
    let words = |h: Header| usize::try_from(h.size).ok().and_then(|n| n.checked_mul(2));
    Header::read(b).and_then(words).is_some_and(|n| (wmf::HEADER..=b.len()).contains(&n))
}

/// The size of the picture of the enhanced metafile `b`: its frame's.
pub fn frame(b: &[u8]) -> Result<[u32; 2]> {
    let f = emf::Header::read(b).ok_or(CORRUPT)?.frame;
    Ok([f[2].abs_diff(f[0]), f[3].abs_diff(f[1])])
}

/// The Windows metafile `wmf` with a picture of `size` as a placeable one. A
/// `METAFILEPICT`'s negative size, a ratio, loses its sign.
/// It has `inch` units to an inch, or fewer when a word cannot hold that.
pub fn to_placeable<A: Alloc>(a: &A, wmf: &[u8], size: [u32; 2], inch: u16) -> Result<Vec<u8, A>> {
    let size = size.map(|v| u64::from(v.cast_signed().unsigned_abs()));
    let largest = size[0].max(size[1]).max(1);
    let inch = (u64::from(HIMETRIC) * i16::MAX as u64 / largest).clamp(1, inch.max(1).into());
    let half = u64::from(HIMETRIC / 2);
    let far = size.map(|v| ((v * inch + half) / u64::from(HIMETRIC)).min(i16::MAX as u64) as u16);
    let [lo, hi] = [KEY as u16, (KEY >> 16) as u16];
    let mut words = [lo, hi, 0, 0, 0, far[0], far[1], inch as u16, 0, 0, 0];
    words[10] = words.iter().fold(0, |sum, w| sum ^ w);
    let mut out = Vec::new_in(a.clone());
    put(&mut out, words.map(u16::to_le_bytes).as_flattened())?;
    put(&mut out, wmf)?;
    Ok(out)
}

/// The Windows metafile in a placeable one, and its picture's size. The
/// checksum is not looked at: some writers leave it out (inferred).
pub fn from_placeable(file: &[u8]) -> Result<(&[u8], [u32; 2])> {
    let f = Fields(file);
    let fields = || Some(([f.i16(6)?, f.i16(8)?, f.i16(10)?, f.i16(12)?], f.u16(14)?, file.get(PLACEABLE..)?));
    let (at, inch, wmf) = fields().ok_or(CORRUPT)?;
    if f.u32(0) != Some(KEY) || inch == 0 {
        return Err(CORRUPT);
    }
    let one = |from: i32, to: i32| to.abs_diff(from) * u32::from(HIMETRIC) / u32::from(inch);
    let len = wmf::check(wmf).ok_or(CORRUPT)?;
    Ok((&wmf[..len], [one(at[0], at[2]), one(at[1], at[3])]))
}

/// The origin and the extent of a window, x then y.
#[derive(Clone, Copy, Debug)]
struct Window {
    origin: [i64; 2],
    extent: [i64; 2],
}

/// The Windows metafile `wmf`, whose picture is `size`, to be played within
/// another one: `window` is that one's window (its origin, then its extent),
/// and `bounds` where the picture is to be in it. It is the outer one that
/// says where in the end everything goes, so its viewport and mapping mode
/// stay, and each window `wmf` sets becomes the one in which its picture is
/// at `bounds`.
pub fn nested<A: Alloc>(a: &A, wmf: &[u8], size: [u32; 2], bounds: [i32; 4], window: [i32; 4]) -> Result<Vec<u8, A>> {
    let (at, whole) = ([bounds[0], bounds[1]].map(i64::from), [window[2], window[3]].map(i64::from));
    let room = [i64::from(bounds[2]) - at[0], i64::from(bounds[3]) - at[1]];
    let from = [window[0], window[1]].map(i64::from);
    if room.contains(&0) || whole.contains(&0) {
        return Err(hr::OLE_E_INVALIDRECT);
    }
    let header = Header::read(wmf).ok_or(CORRUPT)?;
    // A metafile that sets no window has its picture's size as one.
    let extent = size.map(|v| i64::from(v.cast_signed().unsigned_abs()).max(1));
    let mut w = Window { origin: [0; 2], extent };
    let mut kept: Vec<Window, A> = Vec::new_in(a.clone());
    let mut out = Writer::new(a.clone());
    out.put(&[0; wmf::HEADER]);
    let place = |out: &mut Writer<A>, w: &Window| {
        for (kind, one) in [(meta::SETWINDOWORG, 0), (meta::SETWINDOWEXT, 1)] {
            let mut to = [0; 2];
            for i in 0..2 {
                let v = if one == 1 {
                    whole[i] * w.extent[i] / room[i]
                } else {
                    w.origin[i] - (at[i] - from[i]) * w.extent[i] / room[i]
                };
                to[i] = i16::try_from(v).map_err(|_| hr::VIEW_E_DRAW)?;
            }
            // The last argument is the first.
            out.wmf(kind).word(to[1].into()).word(to[0].into()).end_wmf();
        }
        Ok::<_, u32>(())
    };
    place(&mut out, &w)?;
    let mut records = wmf::records(wmf);
    for r in &mut records {
        let f = Fields(r);
        let arg = |i: usize| f.i16(6 + 2 * i).map(i64::from).ok_or(CORRUPT);
        let two = || Ok::<_, u32>([arg(1)?, arg(0)?]);
        match wmf::kind(r) {
            meta::SETWINDOWORG => w.origin = two()?,
            meta::OFFSETWINDOWORG => {
                let by = two()?;
                w.origin = [w.origin[0] + by[0], w.origin[1] + by[1]];
            }
            // One without an extent is not set.
            meta::SETWINDOWEXT => w.extent = Some(two()?).filter(|e| !e.contains(&0)).unwrap_or(w.extent),
            meta::SCALEWINDOWEXT => {
                let by = [[arg(3)?, arg(2)?], [arg(1)?, arg(0)?]];
                for (e, [n, d]) in w.extent.iter_mut().zip(by) {
                    // An extent stays what a word holds.
                    let v = if d == 0 { 0 } else { *e * n / d };
                    if i16::try_from(v).is_ok_and(|v| v != 0) {
                        *e = v;
                    }
                }
            }
            meta::SETMAPMODE
            | meta::SETVIEWPORTORG
            | meta::SETVIEWPORTEXT
            | meta::OFFSETVIEWPORTORG
            | meta::SCALEVIEWPORTEXT => continue,
            kind => {
                match kind {
                    meta::SAVEDC => crate::push(&mut kept, w)?,
                    meta::RESTOREDC => {
                        // The n-th saved from the first, or from the last.
                        let n = arg(0)?;
                        let to =
                            if n > 0 { n as usize - 1 } else { kept.len().wrapping_sub(n.unsigned_abs() as usize) };
                        if n != 0
                            && let Some(was) = kept.get(to).copied()
                        {
                            kept.truncate(to);
                            w = was;
                        }
                    }
                    _ => {}
                }
                out.copy(r);
                continue;
            }
        }
        place(&mut out, &w)?;
    }
    if !records.ended {
        return Err(CORRUPT);
    }
    out.wmf(meta::EOF).end_wmf();
    if out.failed() {
        return Err(hr::E_OUTOFMEMORY);
    }
    let (len, largest) = (out.bytes().len() as u32 / 2, out.largest() as u32 / 2);
    let max_record = header.max_record.max(largest);
    out.patch_file(0, &Header { size: len, max_record, ..header }.to_bytes());
    Ok(out.into_bytes())
}

/// Where the whole of a picture is on one axis when `part` of it, from `from` on,
/// is drawn at `at` with the length `length`: its two ends. `size` is the whole. A
/// half goes away from 0, and what no `i32` has is the last one that there is.
/// `None` when the part is nothing.
pub fn whole_axis([at, length]: [i32; 2], [from, part]: [i64; 2], size: i32) -> Option<[i32; 2]> {
    let (length, part) = (i128::from(length), i128::from(part));
    let scaled = |n: i128| {
        let (n, half) = (n * length, part.abs() / 2);
        (n + if n < 0 { -half } else { half }).checked_div(part)
    };
    let first = i128::from(at) - scaled(from.into())?;
    let last = first + scaled(size.into())?;
    Some([first, last].map(|n| n.clamp(i32::MIN.into(), i32::MAX.into()) as i32))
}

const SPACE: u16 = 0x20;

/// The lines of a label at most `most` wide by `width`: broken at spaces, and
/// a word that is wider alone where it must be.
pub fn lines(text: &[u16], most: u32, mut width: impl FnMut(&[u16]) -> u32) -> impl Iterator<Item = &[u16]> {
    let mut rest = text;
    core::iter::from_fn(move || {
        rest = &rest[rest.iter().position(|&c| c != SPACE)?..];
        // As many characters as fit, one at least.
        let mut n = 1;
        while n < rest.len() && width(&rest[..n + 1]) <= most {
            n += 1;
        }
        let end = if n == rest.len() || rest[n] == SPACE {
            n
        } else {
            rest[..n].iter().rposition(|&c| c == SPACE).unwrap_or(n)
        };
        let (line, after) = rest.split_at(end);
        rest = after;
        let trimmed = line.iter().rposition(|&c| c != SPACE).map_or(0, |i| i + 1);
        Some(&line[..trimmed])
    })
}

/// The file and the index an icon's place `file,index` in the registry names.
/// Without an index it is the first; a negative one is a resource's number.
pub fn icon_place(place: &[u16]) -> (&[u16], i32) {
    let number = |s: &[u16]| {
        let (minus, digits) = match s.split_first() {
            Some((&0x2D, d)) => (true, d),
            _ => (false, s),
        };
        let digit =
            |v: i32, &c: &u16| v.checked_mul(10)?.checked_add(char::from_u32(c.into())?.to_digit(10)?.cast_signed());
        let v = digits.iter().try_fold(0i32, digit).filter(|_| !digits.is_empty())?;
        Some(if minus { -v } else { v })
    };
    let trim = |s: &'_ [u16]| -> core::ops::Range<usize> {
        let out = |c: &u16| *c == SPACE || *c == 0x22;
        let from = s.iter().position(|c| !out(c)).unwrap_or(s.len());
        from..s.iter().rposition(|c| !out(c)).map_or(from, |i| i + 1)
    };
    let comma = place.iter().rposition(|&c| c == 0x2C);
    let found = comma.and_then(|i| {
        let n = &place[i + 1..];
        Some((&place[..i], number(&n[trim(n)])?))
    });
    let (file, index) = found.unwrap_or((place, 0));
    (&file[trim(file)], index)
}
