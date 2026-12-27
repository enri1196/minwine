//! Enhanced metafiles: MS-EMF's records.

use crate::Fields;
use crate::dib::{DIB_PAL_COLORS, DIB_RGB_COLORS, Dib};
use crate::op::{
    Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, P, PathOp, Point, Points, Poly, PolyText, R, Rgn, State, Text,
    Xform, sums_to,
};

/// Record types, by the SDK's names.
pub mod emr {
    pub const HEADER: u32 = 1;
    pub const POLYBEZIER: u32 = 2;
    pub const POLYGON: u32 = 3;
    pub const POLYLINE: u32 = 4;
    pub const POLYBEZIERTO: u32 = 5;
    pub const POLYLINETO: u32 = 6;
    pub const POLYPOLYLINE: u32 = 7;
    pub const POLYPOLYGON: u32 = 8;
    pub const SETWINDOWEXTEX: u32 = 9;
    pub const SETWINDOWORGEX: u32 = 10;
    pub const SETVIEWPORTEXTEX: u32 = 11;
    pub const SETVIEWPORTORGEX: u32 = 12;
    pub const SETBRUSHORGEX: u32 = 13;
    pub const EOF: u32 = 14;
    pub const SETPIXELV: u32 = 15;
    pub const SETMAPPERFLAGS: u32 = 16;
    pub const SETMAPMODE: u32 = 17;
    pub const SETBKMODE: u32 = 18;
    pub const SETPOLYFILLMODE: u32 = 19;
    pub const SETROP2: u32 = 20;
    pub const SETSTRETCHBLTMODE: u32 = 21;
    pub const SETTEXTALIGN: u32 = 22;
    pub const SETCOLORADJUSTMENT: u32 = 23;
    pub const SETTEXTCOLOR: u32 = 24;
    pub const SETBKCOLOR: u32 = 25;
    pub const OFFSETCLIPRGN: u32 = 26;
    pub const MOVETOEX: u32 = 27;
    pub const SETMETARGN: u32 = 28;
    pub const EXCLUDECLIPRECT: u32 = 29;
    pub const INTERSECTCLIPRECT: u32 = 30;
    pub const SCALEVIEWPORTEXTEX: u32 = 31;
    pub const SCALEWINDOWEXTEX: u32 = 32;
    pub const SAVEDC: u32 = 33;
    pub const RESTOREDC: u32 = 34;
    pub const SETWORLDTRANSFORM: u32 = 35;
    pub const MODIFYWORLDTRANSFORM: u32 = 36;
    pub const SELECTOBJECT: u32 = 37;
    pub const CREATEPEN: u32 = 38;
    pub const CREATEBRUSHINDIRECT: u32 = 39;
    pub const DELETEOBJECT: u32 = 40;
    pub const ANGLEARC: u32 = 41;
    pub const ELLIPSE: u32 = 42;
    pub const RECTANGLE: u32 = 43;
    pub const ROUNDRECT: u32 = 44;
    pub const ARC: u32 = 45;
    pub const CHORD: u32 = 46;
    pub const PIE: u32 = 47;
    pub const SELECTPALETTE: u32 = 48;
    pub const CREATEPALETTE: u32 = 49;
    pub const SETPALETTEENTRIES: u32 = 50;
    pub const RESIZEPALETTE: u32 = 51;
    pub const REALIZEPALETTE: u32 = 52;
    pub const EXTFLOODFILL: u32 = 53;
    pub const LINETO: u32 = 54;
    pub const ARCTO: u32 = 55;
    pub const POLYDRAW: u32 = 56;
    pub const SETARCDIRECTION: u32 = 57;
    pub const SETMITERLIMIT: u32 = 58;
    pub const BEGINPATH: u32 = 59;
    pub const ENDPATH: u32 = 60;
    pub const CLOSEFIGURE: u32 = 61;
    pub const FILLPATH: u32 = 62;
    pub const STROKEANDFILLPATH: u32 = 63;
    pub const STROKEPATH: u32 = 64;
    pub const FLATTENPATH: u32 = 65;
    pub const WIDENPATH: u32 = 66;
    pub const SELECTCLIPPATH: u32 = 67;
    pub const ABORTPATH: u32 = 68;
    pub const GDICOMMENT: u32 = 70;
    pub const FILLRGN: u32 = 71;
    pub const FRAMERGN: u32 = 72;
    pub const INVERTRGN: u32 = 73;
    pub const PAINTRGN: u32 = 74;
    pub const EXTSELECTCLIPRGN: u32 = 75;
    pub const BITBLT: u32 = 76;
    pub const STRETCHBLT: u32 = 77;
    pub const MASKBLT: u32 = 78;
    pub const PLGBLT: u32 = 79;
    pub const SETDIBITSTODEVICE: u32 = 80;
    pub const STRETCHDIBITS: u32 = 81;
    pub const EXTCREATEFONTINDIRECTW: u32 = 82;
    pub const EXTTEXTOUTA: u32 = 83;
    pub const EXTTEXTOUTW: u32 = 84;
    pub const POLYBEZIER16: u32 = 85;
    pub const POLYGON16: u32 = 86;
    pub const POLYLINE16: u32 = 87;
    pub const POLYBEZIERTO16: u32 = 88;
    pub const POLYLINETO16: u32 = 89;
    pub const POLYPOLYLINE16: u32 = 90;
    pub const POLYPOLYGON16: u32 = 91;
    pub const POLYDRAW16: u32 = 92;
    pub const CREATEMONOBRUSH: u32 = 93;
    pub const CREATEDIBPATTERNBRUSHPT: u32 = 94;
    pub const EXTCREATEPEN: u32 = 95;
    pub const POLYTEXTOUTA: u32 = 96;
    pub const POLYTEXTOUTW: u32 = 97;
    pub const SETICMMODE: u32 = 98;
    pub const CREATECOLORSPACE: u32 = 99;
    pub const SETCOLORSPACE: u32 = 100;
    pub const DELETECOLORSPACE: u32 = 101;
    pub const GLSRECORD: u32 = 102;
    pub const GLSBOUNDEDRECORD: u32 = 103;
    pub const PIXELFORMAT: u32 = 104;
    pub const DRAWESCAPE: u32 = 105;
    pub const EXTESCAPE: u32 = 106;
    pub const SMALLTEXTOUT: u32 = 108;
    pub const ALPHABLEND: u32 = 114;
    pub const SETLAYOUT: u32 = 115;
    pub const TRANSPARENTBLT: u32 = 116;
    pub const GRADIENTFILL: u32 = 118;
    pub const CREATECOLORSPACEW: u32 = 122;
}

/// ENHMETA_SIGNATURE, " EMF".
pub const SIGNATURE: u32 = 0x464D_4520;
/// ENHMETA_STOCK_OBJECT: the index is a stock object's number.
pub const STOCK: u32 = 0x8000_0000;
/// The sizes of ENHMETAHEADER in its three versions.
pub const HEADER_1: usize = 88;
pub const HEADER_2: usize = 100;
pub const HEADER_3: usize = 108;
/// The size of an EMR_EOF without a palette.
pub const EOF_SIZE: usize = 20;

/// ENHMETAHEADER, all of its fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub size: u32,
    /// In device units, both corners within.
    pub bounds: R,
    /// In 0.01 mm.
    pub frame: R,
    pub bytes: u32,
    pub records: u32,
    pub handles: u16,
    /// Characters and offset, both NULs with it.
    pub description: (u32, u32),
    pub palette: u32,
    pub device: P,
    pub millimeters: P,
    pub pixel_format: (u32, u32),
    pub open_gl: u32,
    pub micrometers: P,
}

fn rect(f: Fields, at: usize) -> Option<R> {
    Some([f.i32(at)?, f.i32(at + 4)?, f.i32(at + 8)?, f.i32(at + 12)?])
}

fn pt(f: Fields, at: usize) -> Option<P> {
    Some((f.i32(at)?, f.i32(at + 4)?))
}

fn xform(f: Fields, at: usize) -> Option<Xform> {
    let mut x = [0.0; 6];
    for (i, v) in x.iter_mut().enumerate() {
        *v = f.f32(at + 4 * i)?;
    }
    Some(x)
}

impl Header {
    /// The header record at the start of `b`; the fields its size does not
    /// reach are 0.
    pub fn read(b: &[u8]) -> Option<Header> {
        let f = Fields(b);
        let size = f.u32(4)?;
        let r = Fields(b.get(..size as usize)?);
        if f.u32(0)? != emr::HEADER || (size as usize) < HEADER_1 || size % 4 != 0 || r.u32(40)? != SIGNATURE {
            return None;
        }
        let mut h = Header {
            size,
            bounds: rect(r, 8)?,
            frame: rect(r, 24)?,
            bytes: r.u32(48)?,
            records: r.u32(52)?,
            handles: r.u16(56)?,
            description: (r.u32(60)?, r.u32(64)?),
            palette: r.u32(68)?,
            device: pt(r, 72)?,
            millimeters: pt(r, 80)?,
            ..Header::default()
        };
        // The later fields are there unless the description begins before
        // their end (MS-EMF 2.3.4.2).
        let fixed = match h.description {
            (n, at) if n != 0 && at != 0 => at.min(size),
            _ => size,
        } as usize;
        if fixed >= HEADER_2 {
            h.pixel_format = (r.u32(88)?, r.u32(92)?);
            h.open_gl = r.u32(96)?;
        }
        if fixed >= HEADER_3 {
            h.micrometers = pt(r, 100)?;
        }
        Some(h)
    }

    /// The fixed 108 bytes: EmfMetafileHeaderExtension2.
    pub fn to_bytes(&self) -> [u8; HEADER_3] {
        let mut b = [0u8; HEADER_3];
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let signed = [
            (8, &self.bounds[..]),
            (24, &self.frame[..]),
            (72, &[self.device.0, self.device.1]),
            (80, &[self.millimeters.0, self.millimeters.1]),
            (100, &[self.micrometers.0, self.micrometers.1]),
        ];
        for (at, v) in signed {
            for (i, &v) in v.iter().enumerate() {
                put(at + 4 * i, v as u32);
            }
        }
        let plain = [
            (0, emr::HEADER),
            (4, self.size),
            (40, SIGNATURE),
            (44, 0x10000),
            (48, self.bytes),
            (52, self.records),
            (56, self.handles.into()),
            (60, self.description.0),
            (64, self.description.1),
            (68, self.palette),
            (88, self.pixel_format.0),
            (92, self.pixel_format.1),
            (96, self.open_gl),
        ];
        for (at, v) in plain {
            put(at, v);
        }
        b
    }

    /// The description's UTF-16 units within the header record.
    pub fn description<'a>(&self, b: &'a [u8]) -> Option<&'a [u8]> {
        let (n, at) = self.description;
        if n == 0 || at == 0 {
            return None;
        }
        Fields(b.get(..self.size as usize)?).items(at as usize, n, 2)
    }
}

/// The records of `b` one after another, each whole; the end comes after
/// EMR_EOF or before the first record that is not within `b`.
#[derive(Clone, Debug)]
pub struct Records<'a> {
    rest: &'a [u8],
}

pub fn records(b: &[u8]) -> Records<'_> {
    Records { rest: b }
}

impl<'a> Iterator for Records<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        let f = Fields(self.rest);
        let (kind, size) = (f.u32(0)?, f.u32(4)? as usize);
        if kind == 0 || size < 8 || size % 4 != 0 {
            return None;
        }
        let (rec, rest) = self.rest.split_at_checked(size)?;
        self.rest = if kind == emr::EOF { &[] } else { rest };
        Some(rec)
    }
}

pub fn kind(rec: &[u8]) -> u32 {
    Fields(rec).u32(0).unwrap_or(0)
}

/// What bytes pass before they become an enhanced metafile: a header, and
/// whole records up to an EMR_EOF within the size the header gives. The
/// answer is the header with the number of records and the size there are.
pub fn check(b: &[u8]) -> Option<Header> {
    let mut h = Header::read(b)?;
    let b = b.get(..h.bytes as usize)?;
    let (mut size, mut count, mut last) = (0, 0u32, &b[..0]);
    for r in records(b) {
        size += r.len();
        count += 1;
        last = r;
    }
    if kind(last) != emr::EOF || last.len() < EOF_SIZE || h.handles == 0 {
        return None;
    }
    if h.palette != 0 && palette(last, h.palette).is_none() {
        return None;
    }
    h.bytes = size as u32;
    h.records = count;
    Some(h)
}

/// The `n` PALETTEENTRYs of the EMR_EOF record.
pub fn palette(eof: &[u8], n: u32) -> Option<&[u8]> {
    let f = Fields(eof);
    if n > f.u32(8)? {
        return None;
    }
    f.items(f.u32(12)? as usize, n, 4)
}

/// The DIB at the four offsets and sizes at `at`: the header's and the bits'.
fn dib<'a>(f: Fields<'a>, at: usize, usage: u32, lines: u32) -> Option<Option<Dib<'a>>> {
    let (info, info_len) = (f.u32(at)? as usize, f.u32(at + 4)? as usize);
    let (bits, bits_len) = (f.u32(at + 8)? as usize, f.u32(at + 12)? as usize);
    if info_len == 0 {
        return Some(None);
    }
    Some(Some(Dib::scans(f.slice(info, info_len)?, f.slice(bits, bits_len)?, usage, lines)?))
}

fn points<'a>(f: Fields<'a>, short: bool) -> Option<Points<'a>> {
    Points::at(f, 28, f.u32(24)?, short)
}

fn poly(f: Fields, kind: Poly, short: bool) -> Option<Op> {
    Some(Op::Poly(kind, points(f, short)?))
}

fn polypoly(f: Fields, closed: bool, short: bool) -> Option<Op> {
    let (n, total) = (f.u32(24)?, f.u32(28)?);
    let counts = Ints::at(f, 32, n, false)?;
    let points = Points::at(f, 32 + 4 * n as usize, total, short)?;
    sums_to(&counts, total.into()).then_some(Op::PolyPoly { closed, counts, points })
}

/// An EMRTEXT at `at`, its offsets from the start of the record.
fn text<'a>(f: Fields<'a>, at: usize, wide: bool, mode: u32, scale: (f32, f32)) -> Option<Text<'a>> {
    let (n, chars, options, dx) = (f.u32(at + 8)?, f.u32(at + 12)? as usize, f.u32(at + 16)?, f.u32(at + 36)?);
    let chars = if wide { Chars::Wide(f.items(chars, n, 2)?) } else { Chars::Ansi(f.items(chars, n, 1)?) };
    let each = if options & ETO_PDY != 0 { 2 } else { 1 };
    let dx = match dx {
        0 => None,
        dx => Some(Ints::at(f, dx as usize, n.checked_mul(each)?, false)?),
    };
    Some(Text { at: pt(f, at)?, options, rect: rect(f, at + 20)?, chars, dx, mode, scale })
}

pub const ETO_OPAQUE: u32 = 2;
pub const ETO_CLIPPED: u32 = 4;
pub const ETO_PDY: u32 = 0x2000;
/// EMR_SMALLTEXTOUT's: no rectangle, and characters of one byte.
const ETO_NO_RECT: u32 = 0x100;
const ETO_SMALL_CHARS: u32 = 0x200;
/// An EMRTEXT's size.
const EMRTEXT: usize = 40;

pub(crate) fn poly_text<'a>(p: &PolyText<'a>, i: u32) -> Option<Text<'a>> {
    if i >= p.count {
        return None;
    }
    let f = p.rec;
    text(f, 40 + EMRTEXT * i as usize, p.wide, f.u32(24)?, (f.f32(28)?, f.f32(32)?))
}

fn small_text(f: Fields) -> Option<Op> {
    let (n, options) = (f.u32(16)?, f.u32(20)?);
    let (rect, at) = if options & ETO_NO_RECT != 0 { ([0; 4], 36) } else { (rect(f, 36)?, 52) };
    let chars =
        if options & ETO_SMALL_CHARS != 0 { Chars::Low(f.items(at, n, 1)?) } else { Chars::Wide(f.items(at, n, 2)?) };
    // What only this record means by them is not passed on.
    let mut options = options & !ETO_SMALL_CHARS;
    if options & ETO_NO_RECT != 0 {
        options &= !(ETO_NO_RECT | ETO_OPAQUE | ETO_CLIPPED);
    }
    let scale = (f.f32(28)?, f.f32(32)?);
    Some(Op::Text(Text { at: pt(f, 8)?, options, rect, chars, dx: None, mode: f.u32(24)?, scale }))
}

/// The records from EMRBITBLT's form on: a destination, an operation and a
/// source; `more` what follows it.
fn blt<'a>(f: Fields<'a>, kind: BltKind, mask_at: Option<usize>, sized: bool) -> Option<Op<'a>> {
    // PLGBLT has three points for the rectangle and the operation.
    let plg = matches!(kind, BltKind::Plg(_));
    let from = if plg { 48 } else { 44 };
    let x = if plg { 64 } else { 52 };
    let usage = f.u32(x + 28)?;
    let image = dib(f, x + 32, usage, u32::MAX)?.map(Image::Dib);
    let size = if plg { (0, 0) } else { pt(f, 32)? };
    let from_size = if plg {
        pt(f, 56)?
    } else if sized {
        pt(f, 100)?
    } else {
        size
    };
    let mask = match mask_at {
        Some(at) => dib(f, at + 12, f.u32(at + 8)?, u32::MAX)?.map(|d| Some((pt(f, at)?, d))),
        None => None,
    };
    let mask = match mask {
        Some(m) => Some(m?),
        None => None,
    };
    Some(Op::Blt(Blt {
        kind,
        at: if plg { (0, 0) } else { pt(f, 24)? },
        size,
        // PlgBlt copies.
        rop: if plg { SRCCOPY } else { f.u32(40)? },
        from: pt(f, from)?,
        from_size,
        xform: xform(f, x)?,
        bk: f.u32(x + 24)?,
        image,
        mask,
    }))
}

pub const SRCCOPY: u32 = 0x00CC_0020;

fn ext_pen(f: Fields) -> Option<Op> {
    // A DIB pattern's usage is in the colour's low word (Learn, LOGBRUSH).
    let usage = if f.u32(40)? & 0xFFFF == DIB_PAL_COLORS { DIB_PAL_COLORS } else { DIB_RGB_COLORS };
    let object = Object::ExtPen {
        style: f.u32(28)?,
        width: f.u32(32)?,
        brush: f.u32(36)?,
        color: f.u32(40)?,
        hatch: f.u32(44)?,
        dib: dib(f, 12, usage, u32::MAX)?,
        dashes: Ints::at(f, 52, f.u32(48)?, false)?,
    };
    Some(Op::Create(Some(f.u32(8)?), object))
}

fn pattern(f: Fields, mono: bool) -> Option<Op> {
    let image = Image::Dib(dib(f, 16, f.u32(12)?, u32::MAX)??);
    Some(Op::Create(Some(f.u32(8)?), Object::Pattern { image, mono }))
}

fn gradient(f: Fields) -> Option<Op> {
    let (n, count, mode) = (f.u32(24)?, f.u32(28)?, f.u32(32)?);
    let vertices = f.items(36, n, 16)?;
    // GRADIENT_FILL_TRIANGLE (2) has three indices, a rectangle two.
    let mesh = f.items(36 + vertices.len(), count, if mode == 2 { 12 } else { 8 })?;
    Some(Op::Gradient { vertices, mesh, count, mode })
}

/// What the record does; `None` for one whose sizes, offsets or counts do
/// not fit it.
pub fn decode(rec: &[u8]) -> Option<Op<'_>> {
    let f = Fields(rec);
    let state = |s| Some(Op::State(s, f.u32(8)?));
    let point = |p| Some(Op::Point(p, pt(f, 8)?));
    let path = |p| Some(Op::Path(p));
    let scale = |window| Some(Op::Scale { window, num: (f.i32(8)?, f.i32(16)?), den: (f.i32(12)?, f.i32(20)?) });
    let arc = |a| Some(Op::Arc(a, rect(f, 8)?, pt(f, 24)?, pt(f, 32)?));
    let rgn = |at, len_at: usize| Some(Rgn::Data(f.slice(at, f.u32(len_at)? as usize)?));
    let color_space =
        |wide, len| Some(Op::Create(Some(f.u32(8)?), Object::ColorSpace { wide, data: f.slice(12, len)? }));
    match f.u32(0)? {
        emr::HEADER | emr::EOF => Some(Op::Nothing),
        emr::POLYBEZIER => poly(f, Poly::Bezier, false),
        emr::POLYGON => poly(f, Poly::Polygon, false),
        emr::POLYLINE => poly(f, Poly::Line, false),
        emr::POLYBEZIERTO => poly(f, Poly::BezierTo, false),
        emr::POLYLINETO => poly(f, Poly::LineTo, false),
        emr::POLYPOLYLINE => polypoly(f, false, false),
        emr::POLYPOLYGON => polypoly(f, true, false),
        emr::POLYBEZIER16 => poly(f, Poly::Bezier, true),
        emr::POLYGON16 => poly(f, Poly::Polygon, true),
        emr::POLYLINE16 => poly(f, Poly::Line, true),
        emr::POLYBEZIERTO16 => poly(f, Poly::BezierTo, true),
        emr::POLYLINETO16 => poly(f, Poly::LineTo, true),
        emr::POLYPOLYLINE16 => polypoly(f, false, true),
        emr::POLYPOLYGON16 => polypoly(f, true, true),
        kind @ (emr::POLYDRAW | emr::POLYDRAW16) => {
            let p = points(f, kind == emr::POLYDRAW16)?;
            let types = 28 + p.len() * if kind == emr::POLYDRAW16 { 4 } else { 8 };
            Some(Op::PolyDraw(p, f.slice(types, p.len())?))
        }
        emr::SETWINDOWEXTEX => point(Point::WindowExt),
        emr::SETWINDOWORGEX => point(Point::WindowOrg),
        emr::SETVIEWPORTEXTEX => point(Point::ViewportExt),
        emr::SETVIEWPORTORGEX => point(Point::ViewportOrg),
        emr::SETBRUSHORGEX => point(Point::BrushOrg),
        emr::MOVETOEX => point(Point::MoveTo),
        emr::LINETO => Some(Op::LineTo(pt(f, 8)?)),
        emr::SETPIXELV => Some(Op::SetPixel(pt(f, 8)?, f.u32(16)?)),
        emr::EXTFLOODFILL => Some(Op::FloodFill { at: pt(f, 8)?, color: f.u32(16)?, mode: f.u32(20)? }),
        emr::SETMAPPERFLAGS => state(State::MapperFlags),
        emr::SETMAPMODE => state(State::MapMode),
        emr::SETBKMODE => state(State::BkMode),
        emr::SETPOLYFILLMODE => state(State::PolyFill),
        emr::SETROP2 => state(State::Rop2),
        emr::SETSTRETCHBLTMODE => state(State::StretchMode),
        emr::SETTEXTALIGN => state(State::TextAlign),
        emr::SETTEXTCOLOR => state(State::TextColor),
        emr::SETBKCOLOR => state(State::BkColor),
        emr::SETARCDIRECTION => state(State::ArcDirection),
        emr::SETMITERLIMIT => state(State::MiterLimit),
        emr::SETICMMODE => state(State::IcmMode),
        emr::SETLAYOUT => state(State::Layout),
        emr::SETCOLORADJUSTMENT => Some(Op::ColorAdjust(f.slice(8, 24)?)),
        emr::OFFSETCLIPRGN => Some(Op::OffsetClip(pt(f, 8)?)),
        emr::SETMETARGN => Some(Op::MetaRgn),
        emr::EXCLUDECLIPRECT => Some(Op::ExcludeClip(rect(f, 8)?)),
        emr::INTERSECTCLIPRECT => Some(Op::IntersectClip(rect(f, 8)?)),
        emr::SCALEVIEWPORTEXTEX => scale(false),
        emr::SCALEWINDOWEXTEX => scale(true),
        emr::SAVEDC => Some(Op::Save),
        emr::RESTOREDC => Some(Op::Restore(f.i32(8)?)),
        emr::SETWORLDTRANSFORM => Some(Op::World(xform(f, 8)?)),
        emr::MODIFYWORLDTRANSFORM => Some(Op::ModifyWorld(xform(f, 8)?, f.u32(32)?)),
        emr::SELECTOBJECT => Some(Op::Select(f.u32(8)?)),
        emr::DELETEOBJECT => Some(Op::Delete(f.u32(8)?)),
        emr::CREATEPEN => {
            let pen = Object::Pen { style: f.u32(12)?, width: f.i32(16)?, color: f.u32(24)? };
            Some(Op::Create(Some(f.u32(8)?), pen))
        }
        emr::EXTCREATEPEN => ext_pen(f),
        emr::CREATEBRUSHINDIRECT => {
            let brush = Object::Brush { style: f.u32(12)?, color: f.u32(16)?, hatch: f.u32(20)? };
            Some(Op::Create(Some(f.u32(8)?), brush))
        }
        emr::CREATEMONOBRUSH => pattern(f, true),
        emr::CREATEDIBPATTERNBRUSHPT => pattern(f, false),
        emr::EXTCREATEFONTINDIRECTW => {
            f.slice(12, 92)?;
            Some(Op::Create(Some(f.u32(8)?), Object::FontW(rec.get(12..)?)))
        }
        emr::CREATEPALETTE => {
            let entries = f.items(16, f.u16(14)?.into(), 4)?;
            Some(Op::Create(Some(f.u32(8)?), Object::Palette(entries)))
        }
        emr::SELECTPALETTE => Some(Op::SelectPalette(f.u32(8)?)),
        emr::SETPALETTEENTRIES => Some(Op::PaletteEntries {
            index: Some(f.u32(8)?),
            start: f.u32(12)?,
            entries: f.items(20, f.u32(16)?, 4)?,
            animate: false,
        }),
        emr::RESIZEPALETTE => Some(Op::ResizePalette(Some(f.u32(8)?), f.u32(12)?)),
        emr::REALIZEPALETTE => Some(Op::RealizePalette),
        emr::ANGLEARC => {
            Some(Op::AngleArc { center: pt(f, 8)?, radius: f.u32(16)?, start: f.f32(20)?, sweep: f.f32(24)? })
        }
        emr::ELLIPSE => Some(Op::Ellipse(rect(f, 8)?)),
        emr::RECTANGLE => Some(Op::Rectangle(rect(f, 8)?)),
        emr::ROUNDRECT => Some(Op::RoundRect(rect(f, 8)?, pt(f, 24)?)),
        emr::ARC => arc(Arc::Arc),
        emr::CHORD => arc(Arc::Chord),
        emr::PIE => arc(Arc::Pie),
        emr::ARCTO => arc(Arc::To),
        emr::BEGINPATH => path(PathOp::Begin),
        emr::ENDPATH => path(PathOp::End),
        emr::CLOSEFIGURE => path(PathOp::Close),
        emr::FILLPATH => path(PathOp::Fill),
        emr::STROKEANDFILLPATH => path(PathOp::StrokeAndFill),
        emr::STROKEPATH => path(PathOp::Stroke),
        emr::FLATTENPATH => path(PathOp::Flatten),
        emr::WIDENPATH => path(PathOp::Widen),
        emr::ABORTPATH => path(PathOp::Abort),
        emr::SELECTCLIPPATH => Some(Op::SelectClipPath(f.u32(8)?)),
        emr::GDICOMMENT => Some(Op::Comment(f.slice(12, f.u32(8)? as usize)?)),
        emr::DRAWESCAPE | emr::EXTESCAPE => Some(Op::Escape(f.u32(8)?, f.slice(16, f.u32(12)? as usize)?)),
        emr::FILLRGN => Some(Op::FillRgn(rgn(32, 24)?, f.u32(28)?)),
        emr::FRAMERGN => Some(Op::FrameRgn(rgn(40, 24)?, f.u32(28)?, pt(f, 32)?)),
        emr::INVERTRGN => Some(Op::InvertRgn(rgn(28, 24)?)),
        emr::PAINTRGN => Some(Op::PaintRgn(rgn(28, 24)?)),
        emr::EXTSELECTCLIPRGN => {
            let data = if f.u32(8)? == 0 { None } else { Some(rgn(16, 8)?) };
            Some(Op::SelectClip(data, f.u32(12)?))
        }
        emr::BITBLT => blt(f, BltKind::Blt, None, false),
        emr::STRETCHBLT => blt(f, BltKind::Blt, None, true),
        emr::MASKBLT => blt(f, BltKind::Mask, Some(100), false),
        emr::PLGBLT => blt(f, BltKind::Plg([pt(f, 24)?, pt(f, 32)?, pt(f, 40)?]), Some(112), false),
        emr::ALPHABLEND => blt(f, BltKind::Alpha, None, true),
        emr::TRANSPARENTBLT => blt(f, BltKind::Transparent, None, true),
        emr::SETDIBITSTODEVICE => {
            let (start, lines) = (f.u32(68)?, f.u32(72)?);
            let dib = dib(f, 48, f.u32(64)?, lines)??;
            Some(Op::SetDibits { at: pt(f, 24)?, from: pt(f, 32)?, size: pt(f, 40)?, start, lines, dib })
        }
        emr::STRETCHDIBITS => {
            let (at, size, from, from_size) = (pt(f, 24)?, pt(f, 72)?, pt(f, 32)?, pt(f, 40)?);
            let rop = f.u32(68)?;
            Some(match dib(f, 48, f.u32(64)?, u32::MAX)? {
                Some(dib) => Op::StretchDib { at, size, from, from_size, rop, dib },
                // An operation without a source.
                None => Op::Blt(Blt {
                    kind: BltKind::Blt,
                    at,
                    size,
                    rop,
                    from,
                    from_size,
                    xform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    bk: 0,
                    image: None,
                    mask: None,
                }),
            })
        }
        emr::GRADIENTFILL => gradient(f),
        kind @ (emr::EXTTEXTOUTA | emr::EXTTEXTOUTW) => {
            Some(Op::Text(text(f, 36, kind == emr::EXTTEXTOUTW, f.u32(24)?, (f.f32(28)?, f.f32(32)?))?))
        }
        kind @ (emr::POLYTEXTOUTA | emr::POLYTEXTOUTW) => {
            let count = f.u32(36)?;
            f.items(40, count, EMRTEXT)?;
            Some(Op::PolyText(PolyText { rec: f, wide: kind == emr::POLYTEXTOUTW, count }))
        }
        emr::SMALLTEXTOUT => small_text(f),
        emr::CREATECOLORSPACE => color_space(false, 328),
        emr::CREATECOLORSPACEW => color_space(true, 588),
        emr::SETCOLORSPACE => Some(Op::SelectColorSpace(f.u32(8)?)),
        emr::DELETECOLORSPACE => Some(Op::DeleteColorSpace(f.u32(8)?)),
        _ => Some(Op::Unknown),
    }
}
