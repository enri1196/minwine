//! What a record does, in both formats: gdi32's calls with their arguments,
//! the variable parts still in the record's bytes.

use crate::Fields;
use crate::dib::Dib;

/// A point (or a size) in the metafile's logical units.
pub type P = (i32, i32);

/// A rectangle: left, top, right, bottom.
pub type R = [i32; 4];

/// An XFORM's FLOATs: eM11, eM12, eM21, eM22, eDx, eDy.
pub type Xform = [f32; 6];

/// Points in a record, in 16 or 32 bits a coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Points<'a> {
    bytes: &'a [u8],
    short: bool,
}

impl<'a> Points<'a> {
    /// POINTs, or with `short` POINTS.
    pub fn new(bytes: &'a [u8], short: bool) -> Points<'a> {
        Points { bytes, short }
    }

    /// `count` points at `at` of `f`.
    pub(crate) fn at(f: Fields<'a>, at: usize, count: u32, short: bool) -> Option<Points<'a>> {
        Some(Points { bytes: f.items(at, count, if short { 4 } else { 8 })?, short })
    }

    fn size(&self) -> usize {
        if self.short { 4 } else { 8 }
    }

    pub fn len(&self) -> usize {
        self.bytes.len() / self.size()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = P> + 'a {
        let short = self.short;
        self.bytes.chunks_exact(self.size()).map(move |c| {
            let f = Fields(c);
            let p = if short { (f.i16(0), f.i16(2)) } else { (f.i32(0), f.i32(4)) };
            (p.0.unwrap_or(0), p.1.unwrap_or(0))
        })
    }
}

/// Integers in a record: counts of points, advances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ints<'a> {
    bytes: &'a [u8],
    short: bool,
}

impl<'a> Ints<'a> {
    /// 32-bit integers, or with `short` 16-bit ones.
    pub fn new(bytes: &'a [u8], short: bool) -> Ints<'a> {
        Ints { bytes, short }
    }

    pub(crate) fn at(f: Fields<'a>, at: usize, count: u32, short: bool) -> Option<Ints<'a>> {
        Some(Ints { bytes: f.items(at, count, if short { 2 } else { 4 })?, short })
    }

    pub fn len(&self) -> usize {
        self.bytes.len() / if self.short { 2 } else { 4 }
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = i32> + 'a {
        let short = self.short;
        self.bytes
            .chunks_exact(if short { 2 } else { 4 })
            .map(move |c| if short { Fields(c).i16(0) } else { Fields(c).i32(0) }.unwrap_or(0))
    }
}

/// How many points `counts` make, when that is `total` and every polygon has
/// a point.
pub(crate) fn sums_to(counts: &Ints, total: u64) -> bool {
    let mut sum = 0u64;
    for c in counts.iter() {
        match u64::try_from(c) {
            Ok(c) if c > 0 => sum += c,
            _ => return false,
        }
    }
    sum == total
}

/// A value of the DC's state that is one number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    BkColor,
    TextColor,
    BkMode,
    Rop2,
    PolyFill,
    StretchMode,
    TextAlign,
    MapMode,
    MapperFlags,
    Layout,
    /// The FLOAT's bits.
    MiterLimit,
    ArcDirection,
    IcmMode,
    CharExtra,
    /// SetRelAbs, which no Windows does anything for.
    RelAbs,
}

/// A point of the DC's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    WindowOrg,
    WindowExt,
    ViewportOrg,
    ViewportExt,
    OffsetWindowOrg,
    OffsetViewportOrg,
    BrushOrg,
    MoveTo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathOp {
    Begin,
    End,
    Close,
    Flatten,
    Widen,
    Abort,
    Fill,
    Stroke,
    StrokeAndFill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poly {
    Line,
    LineTo,
    Polygon,
    Bezier,
    BezierTo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arc {
    Arc,
    Chord,
    Pie,
    To,
}

/// A region a record names: its RGNDATA (EMF) or a handle's index (WMF).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rgn<'a> {
    Data(&'a [u8]),
    Index(u32),
}

/// The pixels a record carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Image<'a> {
    Dib(Dib<'a>),
    /// WMF's Bitmap16: a device's bitmap, its rows of a multiple of two
    /// bytes from the top down.
    Ddb {
        width: u32,
        height: u32,
        planes: u32,
        bpp: u32,
        bits: &'a [u8],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BltKind {
    /// BitBlt or StretchBlt.
    Blt,
    Mask,
    /// PlgBlt: the parallelogram's three corners.
    Plg([P; 3]),
    /// GdiAlphaBlend: `rop` is the BLENDFUNCTION.
    Alpha,
    /// GdiTransparentBlt: `rop` is the colour.
    Transparent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blt<'a> {
    pub kind: BltKind,
    pub at: P,
    pub size: P,
    pub rop: u32,
    pub from: P,
    pub from_size: P,
    /// The source DC's world-to-device transform and background colour.
    pub xform: Xform,
    pub bk: u32,
    /// None for a raster operation without a source.
    pub image: Option<Image<'a>>,
    pub mask: Option<(P, Dib<'a>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chars<'a> {
    /// UTF-16 units.
    Wide(&'a [u8]),
    /// Bytes in the font's code page.
    Ansi(&'a [u8]),
    /// The low bytes of UTF-16 units.
    Low(&'a [u8]),
}

impl Chars<'_> {
    pub fn len(&self) -> usize {
        match self {
            Chars::Wide(b) => b.len() / 2,
            Chars::Ansi(b) | Chars::Low(b) => b.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Text<'a> {
    pub at: P,
    /// ETO_* flags; the rectangle counts with ETO_OPAQUE or ETO_CLIPPED.
    pub options: u32,
    pub rect: R,
    pub chars: Chars<'a>,
    /// An advance for each character (two values with ETO_PDY).
    pub dx: Option<Ints<'a>>,
    /// The graphics mode it was recorded in, and in GM_COMPATIBLE the scale
    /// from page units to 0.01 mm.
    pub mode: u32,
    pub scale: (f32, f32),
}

/// PolyTextOut's strings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PolyText<'a> {
    pub(crate) rec: Fields<'a>,
    pub(crate) wide: bool,
    pub count: u32,
}

impl<'a> PolyText<'a> {
    /// The string `i`; `None` when it lies outside the record.
    pub fn get(&self, i: u32) -> Option<Text<'a>> {
        crate::emf::poly_text(self, i)
    }
}

/// An object a record creates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Object<'a> {
    Pen {
        style: u32,
        width: i32,
        color: u32,
    },
    ExtPen {
        style: u32,
        width: u32,
        brush: u32,
        color: u32,
        hatch: u32,
        dib: Option<Dib<'a>>,
        dashes: Ints<'a>,
    },
    Brush {
        style: u32,
        color: u32,
        hatch: u32,
    },
    /// A pattern brush; `mono`: its bits are 0 and 1, the text and the
    /// background colour of the DC that uses it.
    Pattern {
        image: Image<'a>,
        mono: bool,
    },
    /// A LOGFONTW, and what follows it in the record.
    FontW(&'a [u8]),
    /// WMF's Font object: a LOGFONT of words, the face name in bytes.
    FontA(&'a [u8]),
    /// PALETTEENTRYs.
    Palette(&'a [u8]),
    Region(crate::wmf::Scans<'a>),
    /// A LOGCOLORSPACEW or LOGCOLORSPACEA.
    ColorSpace {
        wide: bool,
        data: &'a [u8],
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op<'a> {
    /// The header, the end, and records that draw nothing.
    Nothing,
    /// A record type this has no operation for.
    Unknown,
    Comment(&'a [u8]),
    /// Escape or ExtEscape: the function and its input.
    Escape(u32, &'a [u8]),
    Save,
    Restore(i32),
    State(State, u32),
    Point(Point, P),
    /// ScaleWindowExtEx (`window`) or ScaleViewportExtEx.
    Scale {
        window: bool,
        num: P,
        den: P,
    },
    World(Xform),
    ModifyWorld(Xform, u32),
    Justify {
        extra: i32,
        count: i32,
    },
    ColorAdjust(&'a [u8]),
    ExcludeClip(R),
    IntersectClip(R),
    OffsetClip(P),
    MetaRgn,
    /// ExtSelectClipRgn; no region with RGN_COPY takes the clip away.
    SelectClip(Option<Rgn<'a>>, u32),
    SelectClipPath(u32),
    Path(PathOp),
    LineTo(P),
    Rectangle(R),
    Ellipse(R),
    RoundRect(R, P),
    Arc(Arc, R, P, P),
    AngleArc {
        center: P,
        radius: u32,
        start: f32,
        sweep: f32,
    },
    Poly(Poly, Points<'a>),
    PolyPoly {
        closed: bool,
        counts: Ints<'a>,
        points: Points<'a>,
    },
    PolyDraw(Points<'a>, &'a [u8]),
    SetPixel(P, u32),
    FloodFill {
        at: P,
        color: u32,
        mode: u32,
    },
    FillRgn(Rgn<'a>, u32),
    FrameRgn(Rgn<'a>, u32, P),
    InvertRgn(Rgn<'a>),
    PaintRgn(Rgn<'a>),
    /// GdiGradientFill: TRIVERTEXes, and GRADIENT_RECTs or
    /// GRADIENT_TRIANGLEs.
    Gradient {
        vertices: &'a [u8],
        mesh: &'a [u8],
        count: u32,
        mode: u32,
    },
    Text(Text<'a>),
    PolyText(PolyText<'a>),
    Blt(Blt<'a>),
    SetDibits {
        at: P,
        from: P,
        size: P,
        start: u32,
        lines: u32,
        dib: Dib<'a>,
    },
    StretchDib {
        at: P,
        size: P,
        from: P,
        from_size: P,
        rop: u32,
        dib: Dib<'a>,
    },
    /// `None`: the lowest free index (WMF).
    Create(Option<u32>, Object<'a>),
    /// An index, or for EMF [`STOCK`](crate::emf::STOCK) and a stock
    /// object's number.
    Select(u32),
    SelectPalette(u32),
    Delete(u32),
    SelectColorSpace(u32),
    DeleteColorSpace(u32),
    RealizePalette,
    /// SetPaletteEntries of the palette at an index, or of the DC's own
    /// (`None`); `animate`: AnimatePalette.
    PaletteEntries {
        index: Option<u32>,
        start: u32,
        entries: &'a [u8],
        animate: bool,
    },
    ResizePalette(Option<u32>, u32),
}
