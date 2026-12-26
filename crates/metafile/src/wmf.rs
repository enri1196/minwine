//! Windows metafiles: MS-WMF's records, which have their arguments in 16-bit
//! words, the last one first.

use crate::Fields;
use crate::dib::Dib;
use crate::op::{
    Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, P, Point, Points, Poly, R, Rgn, State, Text, sums_to,
};

/// Record functions, by the SDK's names. A record is known by the low byte;
/// the high one counts its words.
pub mod meta {
    pub const EOF: u16 = 0;
    pub const SETBKCOLOR: u16 = 0x0201;
    pub const SETBKMODE: u16 = 0x0102;
    pub const SETMAPMODE: u16 = 0x0103;
    pub const SETROP2: u16 = 0x0104;
    pub const SETRELABS: u16 = 0x0105;
    pub const SETPOLYFILLMODE: u16 = 0x0106;
    pub const SETSTRETCHBLTMODE: u16 = 0x0107;
    pub const SETTEXTCHAREXTRA: u16 = 0x0108;
    pub const SETTEXTCOLOR: u16 = 0x0209;
    pub const SETTEXTJUSTIFICATION: u16 = 0x020A;
    pub const SETWINDOWORG: u16 = 0x020B;
    pub const SETWINDOWEXT: u16 = 0x020C;
    pub const SETVIEWPORTORG: u16 = 0x020D;
    pub const SETVIEWPORTEXT: u16 = 0x020E;
    pub const OFFSETWINDOWORG: u16 = 0x020F;
    pub const SCALEWINDOWEXT: u16 = 0x0410;
    pub const OFFSETVIEWPORTORG: u16 = 0x0211;
    pub const SCALEVIEWPORTEXT: u16 = 0x0412;
    pub const LINETO: u16 = 0x0213;
    pub const MOVETO: u16 = 0x0214;
    pub const EXCLUDECLIPRECT: u16 = 0x0415;
    pub const INTERSECTCLIPRECT: u16 = 0x0416;
    pub const ARC: u16 = 0x0817;
    pub const ELLIPSE: u16 = 0x0418;
    pub const FLOODFILL: u16 = 0x0419;
    pub const PIE: u16 = 0x081A;
    pub const RECTANGLE: u16 = 0x041B;
    pub const ROUNDRECT: u16 = 0x061C;
    pub const PATBLT: u16 = 0x061D;
    pub const SAVEDC: u16 = 0x001E;
    pub const SETPIXEL: u16 = 0x041F;
    pub const OFFSETCLIPRGN: u16 = 0x0220;
    pub const TEXTOUT: u16 = 0x0521;
    pub const BITBLT: u16 = 0x0922;
    pub const STRETCHBLT: u16 = 0x0B23;
    pub const POLYGON: u16 = 0x0324;
    pub const POLYLINE: u16 = 0x0325;
    pub const ESCAPE: u16 = 0x0626;
    pub const RESTOREDC: u16 = 0x0127;
    pub const FILLREGION: u16 = 0x0228;
    pub const FRAMEREGION: u16 = 0x0429;
    pub const INVERTREGION: u16 = 0x012A;
    pub const PAINTREGION: u16 = 0x012B;
    pub const SELECTCLIPREGION: u16 = 0x012C;
    pub const SELECTOBJECT: u16 = 0x012D;
    pub const SETTEXTALIGN: u16 = 0x012E;
    pub const CHORD: u16 = 0x0830;
    pub const SETMAPPERFLAGS: u16 = 0x0231;
    pub const EXTTEXTOUT: u16 = 0x0A32;
    pub const SETDIBTODEV: u16 = 0x0D33;
    pub const SELECTPALETTE: u16 = 0x0234;
    pub const REALIZEPALETTE: u16 = 0x0035;
    pub const ANIMATEPALETTE: u16 = 0x0436;
    pub const SETPALENTRIES: u16 = 0x0037;
    pub const POLYPOLYGON: u16 = 0x0538;
    pub const RESIZEPALETTE: u16 = 0x0139;
    pub const DIBBITBLT: u16 = 0x0940;
    pub const DIBSTRETCHBLT: u16 = 0x0B41;
    pub const DIBCREATEPATTERNBRUSH: u16 = 0x0142;
    pub const STRETCHDIB: u16 = 0x0F43;
    pub const EXTFLOODFILL: u16 = 0x0548;
    pub const SETLAYOUT: u16 = 0x0149;
    pub const DELETEOBJECT: u16 = 0x01F0;
    pub const CREATEPALETTE: u16 = 0x00F7;
    pub const CREATEPATTERNBRUSH: u16 = 0x01F9;
    pub const CREATEPENINDIRECT: u16 = 0x02FA;
    pub const CREATEFONTINDIRECT: u16 = 0x02FB;
    pub const CREATEBRUSHINDIRECT: u16 = 0x02FC;
    pub const CREATEREGION: u16 = 0x06FF;
}

/// METAHEADER's size in bytes.
pub const HEADER: usize = 18;
/// A record's size in words and its function.
const HEAD: usize = 6;

/// METAHEADER.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub version: u16,
    /// In words.
    pub size: u32,
    pub objects: u16,
    pub max_record: u32,
}

impl Header {
    pub fn read(b: &[u8]) -> Option<Header> {
        let f = Fields(b);
        let known = matches!(f.u16(0)?, 1 | 2) && f.u16(2)? == 9 && matches!(f.u16(4)?, 0x100 | 0x300);
        let h = Header { version: f.u16(4)?, size: f.u32(6)?, objects: f.u16(10)?, max_record: f.u32(12)? };
        (known && b.len() >= HEADER).then_some(h)
    }

    pub fn to_bytes(self) -> [u8; HEADER] {
        let (size, max) = (self.size.to_le_bytes(), self.max_record.to_le_bytes());
        // The type (in memory), this header's size in words, the version, the
        // size, the objects, the largest record; no parameters.
        let words = [1, 9, self.version].map(u16::to_le_bytes);
        let fields = [words.as_flattened(), &size, &self.objects.to_le_bytes(), &max, &[0; 2]];
        let mut b = [0u8; HEADER];
        crate::lay_out(&mut b, &fields);
        b
    }
}

/// The records after the header one after another, each whole; the end comes
/// at META_EOF, which is not one of them, or before the first record that is
/// not within `b`.
#[derive(Clone, Debug)]
pub struct Records<'a> {
    rest: &'a [u8],
    /// The end was META_EOF.
    pub ended: bool,
}

pub fn records(b: &[u8]) -> Records<'_> {
    Records { rest: b.get(HEADER..).unwrap_or(&[]), ended: false }
}

impl<'a> Iterator for Records<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        let f = Fields(self.rest);
        let (size, kind) = (f.u32(0)?, f.u16(4)?);
        let size = (size as usize).checked_mul(2).filter(|&s| s >= HEAD)?;
        let (rec, rest) = self.rest.split_at_checked(size)?;
        if kind == meta::EOF {
            self.ended = true;
            self.rest = &[];
            return None;
        }
        self.rest = rest;
        Some(rec)
    }
}

pub fn kind(rec: &[u8]) -> u16 {
    Fields(rec).u16(4).unwrap_or(0)
}

/// What bytes pass before they become a metafile: a header, and whole records
/// up to a META_EOF. The answer is the size of it all in bytes; the header's
/// own size may be wrong, as in some files.
pub fn check(b: &[u8]) -> Option<usize> {
    Header::read(b)?;
    let mut r = records(b);
    let size: usize = HEADER + r.by_ref().map(<[u8]>::len).sum::<usize>();
    let end = Fields(b).u32(size)? as usize * 2;
    r.ended.then_some(size + end)
}

/// A Region object's scans (MS-WMF 2.2.1.5), in device units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scans<'a>(&'a [u8]);

/// One Scan object: how many edges, its top and bottom, the edges.
fn scan(b: &[u8]) -> Option<(i32, i32, Ints<'_>, usize)> {
    let f = Fields(b);
    let n = f.u16(0)?;
    let edges = Ints::at(f, 6, n.into(), true)?;
    let size = 8 + 2 * usize::from(n);
    // The count is there again after the edges.
    (n % 2 == 0 && f.u16(size - 2)? == n).then_some((f.i16(2)?, f.i16(4)?, edges, size))
}

impl<'a> Scans<'a> {
    fn read(f: Fields<'a>) -> Option<Scans<'a>> {
        let (count, all) = (f.u16(HEAD + 10)?, f.0.get(HEAD + 22..)?);
        let mut size = 0;
        for _ in 0..count {
            size += scan(all.get(size..)?)?.3;
        }
        Some(Scans(&all[..size]))
    }

    /// Its rectangles.
    pub fn rects(&self) -> impl Iterator<Item = R> + 'a {
        let mut rest = self.0;
        core::iter::from_fn(move || {
            let (top, bottom, edges, size) = scan(rest)?;
            rest = rest.get(size..)?;
            let pairs = (0..edges.len() / 2).map(move |i| {
                let mut e = edges.iter().skip(2 * i);
                [e.next().unwrap_or(0), top, e.next().unwrap_or(0), bottom]
            });
            Some(pairs)
        })
        .flatten()
    }
}

/// A Bitmap16 at `at`, its bits `gap` bytes after its ten.
fn ddb(f: Fields, at: usize, gap: usize) -> Option<Image> {
    let (width, height) = (f.i16(at + 2)?, f.i16(at + 4)?);
    let (stride, b) = (f.u16(at + 6)?, f.slice(at + 8, 2)?);
    let (planes, bpp) = (u32::from(b[0]), u32::from(b[1]));
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    // Rows of whole words; a file that has others is not this format.
    let row = (width.checked_mul(bpp)?).div_ceil(16) * 2;
    if width == 0 || height == 0 || planes == 0 || bpp == 0 || u32::from(stride) != row {
        return None;
    }
    let bits = f.slice(at + 10 + gap, (row as usize * planes as usize).checked_mul(height as usize)?)?;
    Some(Image::Ddb { width, height, planes, bpp, bits })
}

fn blt(f: Fields, stretch: bool, dib: bool) -> Option<Op> {
    let w = |i: usize| f.i16(HEAD + 2 * i);
    let none = f.u32(0)? == u32::from(f.u16(4)? >> 8) + 3;
    // The operation, the source's size, its place; then a spare word when
    // there is no bitmap.
    let from = if stretch { 4 } else { 2 };
    let to = from + 2 + usize::from(none);
    let size = (w(to + 1)?, w(to)?);
    let from_size = if stretch { (w(3)?, w(2)?) } else { size };
    let image = HEAD + 2 * (to + 4);
    let image = match (none, dib) {
        (true, _) => None,
        (_, true) => Some(Image::Dib(Dib::packed(f.0.get(image..)?, 0)?)),
        (_, false) => Some(ddb(f, image, 0)?),
    };
    Some(Op::Blt(Blt {
        kind: BltKind::Blt,
        at: (w(to + 3)?, w(to + 2)?),
        size,
        rop: f.u32(HEAD)?,
        from: (w(from + 1)?, w(from)?),
        from_size,
        xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        bk: 0xFF_FFFF,
        image,
        mask: None,
    }))
}

fn ext_text(f: Fields) -> Option<Op> {
    use crate::emf::{ETO_CLIPPED, ETO_OPAQUE, ETO_PDY};
    let w = |i: usize| f.i16(HEAD + 2 * i);
    let (n, options) = (u32::from(f.u16(HEAD + 4)?), u32::from(f.u16(HEAD + 6)?));
    let (rect, at) = if options & (ETO_CLIPPED | ETO_OPAQUE) != 0 {
        ([w(4)?, w(5)?, w(6)?, w(7)?], HEAD + 16)
    } else {
        ([0; 4], HEAD + 8)
    };
    let chars = f.items(at, n, 1)?;
    // The advances, when the record goes on.
    let each = if options & ETO_PDY != 0 { 2 } else { 1 };
    let dx = Ints::at(f, at + (n as usize).next_multiple_of(2), n * each, true).filter(|d| !d.is_empty());
    let at = (w(1)?, w(0)?);
    Some(Op::Text(Text { at, options, rect, chars: Chars::Ansi(chars), dx, mode: 1, scale: (0.0, 0.0) }))
}

/// What the record does; `None` for one whose sizes or counts do not fit it.
/// An object goes to the lowest free place of the table.
pub fn decode(rec: &[u8]) -> Option<Op<'_>> {
    let f = Fields(rec);
    let w = |i: usize| f.i16(HEAD + 2 * i);
    let u = |i: usize| f.u16(HEAD + 2 * i).map(u32::from);
    let long = f.u32(HEAD);
    // The point whose y is the parameter `i`.
    let p = |i: usize| -> Option<P> { Some((w(i + 1)?, w(i)?)) };
    // The rectangle whose bottom is the parameter `i`.
    let r = |i: usize| -> Option<R> { Some([w(i + 3)?, w(i + 2)?, w(i + 1)?, w(i)?]) };
    let state = |s| Some(Op::State(s, u(0)?));
    let point = |k| Some(Op::Point(k, p(0)?));
    let scale = |window| Some(Op::Scale { window, num: (w(3)?, w(1)?), den: (w(2)?, w(0)?) });
    let arc = |a| Some(Op::Arc(a, r(4)?, p(2)?, p(0)?));
    let poly = |k| Some(Op::Poly(k, Points::at(f, HEAD + 2, u(0)?, true)?));
    let entries = |animate| {
        let entries = f.items(HEAD + 4, u(1)?, 4)?;
        Some(Op::PaletteEntries { index: None, start: u(0)?, entries, animate })
    };
    let create = |o| Some(Op::Create(None, o));
    match kind(rec) & 0xFF {
        0x01 => Some(Op::State(State::BkColor, long?)),
        0x02 => state(State::BkMode),
        0x03 => state(State::MapMode),
        0x04 => state(State::Rop2),
        0x05 => state(State::RelAbs),
        0x06 => state(State::PolyFill),
        0x07 => state(State::StretchMode),
        0x08 => Some(Op::State(State::CharExtra, w(0)? as u32)),
        0x09 => Some(Op::State(State::TextColor, long?)),
        0x0A => Some(Op::Justify { count: w(0)?, extra: w(1)? }),
        0x0B => point(Point::WindowOrg),
        0x0C => point(Point::WindowExt),
        0x0D => point(Point::ViewportOrg),
        0x0E => point(Point::ViewportExt),
        0x0F => point(Point::OffsetWindowOrg),
        0x10 => scale(true),
        0x11 => point(Point::OffsetViewportOrg),
        0x12 => scale(false),
        0x13 => Some(Op::LineTo(p(0)?)),
        0x14 => point(Point::MoveTo),
        0x15 => Some(Op::ExcludeClip(r(0)?)),
        0x16 => Some(Op::IntersectClip(r(0)?)),
        0x17 => arc(Arc::Arc),
        0x18 => Some(Op::Ellipse(r(0)?)),
        // FLOODFILLBORDER is 0.
        0x19 => Some(Op::FloodFill { color: long?, at: p(2)?, mode: 0 }),
        0x1A => arc(Arc::Pie),
        0x1B => Some(Op::Rectangle(r(0)?)),
        0x1C => Some(Op::RoundRect(r(2)?, p(0)?)),
        0x1D => Some(Op::Blt(Blt {
            kind: BltKind::Blt,
            at: p(4)?,
            size: p(2)?,
            rop: long?,
            from: (0, 0),
            from_size: (0, 0),
            xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            bk: 0xFF_FFFF,
            image: None,
            mask: None,
        })),
        0x1E => Some(Op::Save),
        0x1F => Some(Op::SetPixel(p(2)?, long?)),
        0x20 => Some(Op::OffsetClip(p(0)?)),
        0x21 => {
            let n = u(0)?;
            let after = HEAD + 2 + (n as usize).next_multiple_of(2);
            let text = Text {
                at: (f.i16(after + 2)?, f.i16(after)?),
                options: 0,
                rect: [0; 4],
                chars: Chars::Ansi(f.items(HEAD + 2, n, 1)?),
                dx: None,
                mode: 1,
                scale: (0.0, 0.0),
            };
            Some(Op::Text(text))
        }
        0x22 => blt(f, false, false),
        0x23 => blt(f, true, false),
        0x24 => poly(Poly::Polygon),
        0x25 => poly(Poly::Line),
        0x26 => Some(Op::Escape(u(0)?, f.slice(HEAD + 4, u(1)? as usize)?)),
        0x27 => Some(Op::Restore(w(0)?)),
        0x28 => Some(Op::FillRgn(Rgn::Index(u(0)?), u(1)?)),
        0x29 => Some(Op::FrameRgn(Rgn::Index(u(0)?), u(1)?, p(2)?)),
        0x2A => Some(Op::InvertRgn(Rgn::Index(u(0)?))),
        0x2B => Some(Op::PaintRgn(Rgn::Index(u(0)?))),
        // RGN_COPY is 5.
        0x2C => Some(Op::SelectClip(Some(Rgn::Index(u(0)?)), 5)),
        0x2D => Some(Op::Select(u(0)?)),
        0x2E => state(State::TextAlign),
        0x30 => arc(Arc::Chord),
        0x31 => Some(Op::State(State::MapperFlags, long?)),
        0x32 => ext_text(f),
        0x33 => {
            let dib = Dib::packed_scans(rec.get(HEAD + 18..)?, u(0)?, u(1)?)?;
            Some(Op::SetDibits { lines: u(1)?, start: u(2)?, from: p(3)?, size: p(5)?, at: p(7)?, dib })
        }
        0x34 => Some(Op::SelectPalette(u(0)?)),
        0x35 => Some(Op::RealizePalette),
        0x36 => entries(true),
        0x37 => entries(false),
        0x38 => {
            let n = u(0)?;
            let counts = Ints::at(f, HEAD + 2, n, true)?;
            let at = HEAD + 2 + 2 * n as usize;
            let total = (rec.len() - at) / 4;
            let sum: i64 = counts.iter().map(i64::from).sum();
            if !sums_to(&counts, u64::try_from(sum).ok()?) || sum as usize > total {
                return None;
            }
            Some(Op::PolyPoly { closed: true, counts, points: Points::at(f, at, sum as u32, true)? })
        }
        0x39 => Some(Op::ResizePalette(None, u(0)?)),
        0x40 => blt(f, false, true),
        0x41 => blt(f, true, true),
        0x42 => {
            // BS_PATTERN (3) has a bitmap of one bit a pixel here, too.
            let image = Image::Dib(Dib::packed(rec.get(HEAD + 4..)?, u(1)? & 1)?);
            create(Object::Pattern { image, mono: u(0)? == 3 })
        }
        0x43 => Some(Op::StretchDib {
            rop: long?,
            from_size: p(3)?,
            from: p(5)?,
            size: p(7)?,
            at: p(9)?,
            dib: Dib::packed(rec.get(HEAD + 22..)?, u(2)?)?,
        }),
        0x48 => Some(Op::FloodFill { mode: u(0)?, color: f.u32(HEAD + 2)?, at: p(3)? }),
        0x49 => state(State::Layout),
        0xF0 => Some(Op::Delete(u(0)?)),
        0xF7 => create(Object::Palette(f.items(HEAD + 4, u(1)?, 4)?)),
        0xF9 => create(Object::Pattern { image: ddb(f, HEAD, 22)?, mono: false }),
        0xFA => create(Object::Pen { style: u(0)?, width: w(1)?, color: f.u32(HEAD + 6)? }),
        0xFB => {
            // The face name ends with the record or its 32 characters.
            f.slice(HEAD, 18)?;
            create(Object::FontA(rec.get(HEAD..)?))
        }
        0xFC => create(Object::Brush { style: u(0)?, color: f.u32(HEAD + 2)?, hatch: u(3)? }),
        0xFF => create(Object::Region(Scans::read(f)?)),
        _ => Some(Op::Unknown),
    }
}
