//! The GDI object table: handles, DCs, bitmaps, brushes, regions and stock
//! objects, and every operation of the subset with the results and error
//! codes native runs r1 and r2 printed.
//!
//! Handles are `uniq << 24 | type << 16 | index` with Windows' type
//! numbers (DC 0x01, region 0x04, bitmap 0x05, palette 0x08, font 0x0A,
//! brush 0x10, pen 0x30) and 0x80 in the type byte for stock objects, so a
//! handle names its kind and a reused slot gets a new value. A DIB
//! section's bits are guest memory gdi32 allocated; every other bitmap's
//! are owned here.

use crate::blit::{self, Brush, Gather, Gathered, Plan, Reach, Source, Surface};
use crate::dib::{self, Info, Section};
use crate::format::{DEFAULT_PALETTE, Fault, GuestBits, Layout, Pixel, VGA_PALETTE, ddb_stride, dib_stride};
use crate::rect::Rect;
use crate::region::{self, Region, TooLarge};
use crate::rop;
use crate::stock;
use crate::xform::{self, Mapping};
use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::abi::{
    Bitmap as NtBitmap, BitmapInfoHeader, DibSection, ExtLogPen, LogBrush, LogPen, Plain, Point as NtPoint,
};
use std::mem::offset_of;
use std::sync::Arc;

pub type Handle = u64;

pub mod kind {
    pub const DC: u8 = 0x01;
    pub const REGION: u8 = 0x04;
    pub const BITMAP: u8 = 0x05;
    pub const PALETTE: u8 = 0x08;
    pub const COLORSPACE: u8 = 0x09;
    pub const FONT: u8 = 0x0A;
    pub const BRUSH: u8 = 0x10;
    pub const PEN: u8 = 0x30;
    /// ExtCreatePen's pens (D438).
    pub const EXTPEN: u8 = 0x50;
    /// A DC that records an enhanced (EMF) or a Windows (WMF) metafile, and
    /// the two metafiles (P11, D1312).
    pub const ENHMETADC: u8 = 0x21;
    pub const METADC: u8 = 0x66;
    pub const METAFILE: u8 = 0x26;
    pub const ENHMETAFILE: u8 = 0x46;
}

/// Win32 errors the subset sets.
pub mod err {
    pub const INVALID_HANDLE: u32 = 6;
    pub const NOT_ENOUGH_MEMORY: u32 = 8;
    pub const NOT_SUPPORTED: u32 = 50;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const INSUFFICIENT_BUFFER: u32 = 122;
    pub const NOACCESS: u32 = 998;
    pub const CAN_NOT_COMPLETE: u32 = 1003;
    pub const DC_NOT_FOUND: u32 = 1425;
}

const STOCK_FLAG: u8 = 0x80;
const MAX_SLOTS: usize = 0xFFFF;
/// The stock 1x1 monochrome bitmap: GetStockObject(21), every new memory
/// DC's bitmap and what a zero-sized bitmap request returns (run r1,
/// bitmap-zero-same, select-default-bitmap-is-zero-bitmap).
pub const STOCK_BITMAP: i32 = 21;

/// The display GetDeviceCaps answers for, as the calling thread sees it
/// (M9 Task 25, D340): the primary monitor in its DPI view, the same
/// monitor's pixels (DESKTOPHORZRES/VERTRES) and the thread's DPI
/// (LOGPIXELSX/Y: 96 unaware, the system DPI otherwise).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub width: i32,
    pub height: i32,
    pub refresh: i32,
    pub desktop_width: i32,
    pub desktop_height: i32,
    pub dpi: i32,
}

impl Display {
    /// A display of `width` by `height` at 96 dpi.
    pub fn plain(width: i32, height: i32, refresh: i32) -> Display {
        Display { width, height, refresh, desktop_width: width, desktop_height: height, dpi: 96 }
    }
}

/// Windows' default system colours, COLORREFs (nt-types', M9 Task 26).
pub use nt_types::window::SYS_COLORS;

/// A COLORREF (0x00BBGGRR) as RGB (0x00RRGGBB). PALETTEINDEX and
/// PALETTERGB values use their low 24 bits.
pub fn colorref_rgb(c: u32) -> u32 {
    ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

/// Bits of a bitmap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Store {
    Owned(Vec<u8>),
    /// A DIB section's guest memory, which gdi32 allocated and frees.
    Guest {
        base: u64,
        len: u64,
    },
}

#[derive(Clone, Debug)]
pub struct Bitmap {
    pub layout: Layout,
    pub pixel: Pixel,
    pub store: Store,
    /// A DIB section: what GetObject reports beyond BITMAP.
    pub section: Option<Section>,
    /// The DC it is selected into (a slot index).
    pub selected: Option<usize>,
    /// DeleteObject while selected: it goes when deselected (run r1,
    /// delete-selected-bitmap 1 then the object still answers).
    pub doomed: bool,
    /// SetBitmapDimensionEx's size, in 0.1 mm (P10).
    pub dimension: (i32, i32),
}

/// A window DC's target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowDc {
    pub hwnd: u64,
    /// The area drawing may touch, in the DC's coordinates (BeginPaint's
    /// update region); `None` is the whole client.
    pub vis: Option<Region>,
    /// The window's own DC (CS_OWNDC): GetDC returns it, ReleaseDC keeps it.
    pub own: bool,
    /// Released into the window's cache: the next GetDC or BeginPaint of
    /// the window takes this handle again, as Windows' DC cache does (run
    /// r1, updatewindow-ps: ShowWindow's erase DC is BeginPaint's).
    pub cached: bool,
    /// M9 Task 26 (D366): the top-level frame the DC draws on (0: the
    /// window's own), the DC's origin in it, and the window's visible
    /// region in the DC's coordinates (`None`: unclipped).
    pub root: u64,
    pub origin: (i32, i32),
    pub place_vis: Option<Region>,
    /// M9 Task 46 (D443): GetDCEx's DCX_NORESETATTRS: ReleaseDC keeps the
    /// DC's attributes, and the next GetDC of the window that takes this
    /// handle again finds them.
    pub keep: bool,
    /// The DCX_INTERSECTRGN or DCX_EXCLUDERGN region the system owns from
    /// GetDCEx on (Learn): deleted when the DC is released.
    pub owned_rgn: Handle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DcKind {
    Memory,
    /// GetDC(NULL): device caps only; this subset cannot draw on the screen.
    Screen,
    Window(WindowDc),
    /// A metafile's (P11, D1312): gdi32 records the calls; here it keeps the
    /// state, the path and what the drawing covers. `wmf`: CreateMetaFile's.
    Meta {
        wmf: bool,
    },
}

/// A brush object (LOGBRUSH), and what a DC keeps of the selected one: a
/// deleted brush keeps drawing until another is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrushObj {
    /// BS_SOLID (0), BS_NULL (1), BS_HATCHED (2) or BS_PATTERN (3).
    pub style: u32,
    /// The COLORREF (resolved through the DC's palette when drawn).
    pub color: u32,
    /// lbHatch: the HS_* style, or the pattern's bitmap handle.
    pub hatch: u64,
    /// A pattern brush's pixels, copied at creation (D438).
    pub pattern: Option<Arc<PatternBits>>,
    /// The stock DC_BRUSH: it draws in the DC's SetDCBrushColor colour.
    pub dc_brush: bool,
}

impl BrushObj {
    pub fn solid(color: u32) -> BrushObj {
        BrushObj { style: 0, color, hatch: 0, pattern: None, dc_brush: false }
    }
}

/// A pattern brush's bitmap: RGB values, or for a monochrome bitmap 0 and
/// 1 (the DC's text and background colours when drawn, Learn,
/// CreatePatternBrush), or for a DIB_PAL_COLORS DIB its indices into the
/// palette of the DC it is drawn on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternBits {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<u32>,
    pub mono: bool,
    pub indices: bool,
}

/// A pen object: CreatePen's (GetObject answers its LOGPEN) or
/// ExtCreatePen's (its EXTLOGPEN), and what a DC keeps of the selected one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PenObj {
    /// The whole style: PS_* line style, end cap, join and type bits.
    pub style: u32,
    pub width: u32,
    pub color: u32,
    /// Made by ExtCreatePen.
    pub ext: bool,
    /// ExtCreatePen's brush style and lbHatch.
    pub brush_style: u32,
    pub hatch: u64,
    /// PS_USERSTYLE's dash and gap lengths.
    pub user: Vec<u32>,
    /// The stock DC_PEN: it draws in the DC's DC pen colour.
    pub dc_pen: bool,
}

impl PenObj {
    fn from_logpen(b: &[u8; 16], dc_pen: bool) -> PenObj {
        let l = LogPen::read_from(b).expect("a LOGPEN is 16 bytes");
        PenObj {
            style: l.style,
            width: l.width.x as u32,
            color: l.color,
            ext: false,
            brush_style: 0,
            hatch: 0,
            user: Vec::new(),
            dc_pen,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Dc {
    pub kind: DcKind,
    /// Memory DCs: the selected bitmap.
    pub bitmap: Handle,
    pub brush: Handle,
    pub brush_value: BrushObj,
    pub pen_value: PenObj,
    pub pen: Handle,
    pub font: Handle,
    pub palette: Handle,
    /// SetTextColor, SetBkColor (COLORREFs), SetBkMode and SetTextAlign
    /// (M9 Task 26, D385).
    pub text_color: u32,
    pub bk_color: u32,
    pub bk_mode: u32,
    pub text_align: u32,
    /// SelectObject of a region (SelectClipRgn), in DC coordinates.
    pub clip: Option<Region>,
    /// The thread that got a window DC: only it may release it (run r1,
    /// releasedc-other-thread-dc: ERROR_DC_NOT_FOUND).
    pub tid: u32,
    /// D438: SetROP2, SetStretchBltMode, SetPolyFillMode, SetGraphicsMode,
    /// SetLayout, SetDCBrushColor and the DC pen colour, SetBrushOrgEx,
    /// the mapping (SetMapMode, origins, the world transform) and the
    /// current position (MoveToEx, in logical units).
    pub rop2: i32,
    pub stretch_mode: i32,
    pub poly_fill: i32,
    pub graphics_mode: i32,
    pub layout: u32,
    pub dc_brush_color: u32,
    pub dc_pen_color: u32,
    pub brush_org: (i32, i32),
    pub map: Mapping,
    pub cur: (i32, i32),
    /// What P10's functions keep (D1310).
    pub more: ext::Extra,
    /// SaveDC's saved states, the oldest first.
    pub saved: Vec<Dc>,
}

#[derive(Clone, Debug)]
pub enum Object {
    Brush(BrushObj),
    Pen(Box<PenObj>),
    /// GetObjectW's and GetObjectA's bytes (a LOGFONTW or LOGFONTA first).
    Font {
        w: Box<[u8; 128]>,
        a: Box<[u8; 128]>,
    },
    /// PALETTEENTRYs (red, green, blue, flags).
    Palette(Vec<[u8; 4]>),
    /// A LOGCOLORSPACEW's bytes (P11).
    ColorSpace(Box<meta::ColorSpaceBytes>),
    Bitmap(Box<Bitmap>),
    Region(Region),
    Dc(Box<Dc>),
    /// A metafile: `data` is gdi32's address of its bits (P11).
    Meta {
        enh: bool,
        data: u64,
    },
}

impl Object {
    fn kind(&self) -> u8 {
        match self {
            Object::Brush(_) => kind::BRUSH,
            Object::Pen(p) if p.ext => kind::EXTPEN,
            Object::Pen(_) => kind::PEN,
            Object::Font { .. } => kind::FONT,
            Object::Palette(_) => kind::PALETTE,
            Object::ColorSpace(_) => kind::COLORSPACE,
            Object::Bitmap(_) => kind::BITMAP,
            Object::Region(_) => kind::REGION,
            Object::Dc(d) => match d.kind {
                DcKind::Meta { wmf: true } => kind::METADC,
                DcKind::Meta { wmf: false } => kind::ENHMETADC,
                _ => kind::DC,
            },
            Object::Meta { enh: true, .. } => kind::ENHMETAFILE,
            Object::Meta { enh: false, .. } => kind::METAFILE,
        }
    }
}

#[derive(Debug)]
struct Slot {
    uniq: u8,
    stock: bool,
    obj: Option<Object>,
}

/// Guest memory gdi32 must free: a DIB section's bits.
pub type Free = Option<(u64, u64)>;

/// Window surfaces, provided by the runtime: run `f` on the client surface
/// of `hwnd` (32 bpp, top-down, row 0 at the client's top); the answer is
/// `None` when the window has no surface. `f` returns the rectangle it
/// changed, which the runtime presents.
pub trait Frames {
    fn frame(&self, hwnd: u64, f: &mut dyn FnMut(&mut Surface) -> Result<Rect, Fault>) -> Option<Result<Rect, Fault>>;
}

/// No window surfaces (tests of memory DCs).
#[derive(Debug)]
pub struct NoFrames;
impl Frames for NoFrames {
    fn frame(&self, _: u64, _: &mut dyn FnMut(&mut Surface) -> Result<Rect, Fault>) -> Option<Result<Rect, Fault>> {
        None
    }
}

/// An operation's failure: the Win32 error to set (0 for none).
pub type Failed = u32;

/// How a drawing operation gathers its source for the destination format
/// and area.
type SourceFn<'a> = &'a dyn Fn(&Gdi, &Pixel, Rect) -> Result<DrawSource<'a>, Fault>;

/// A draw's source.
pub(crate) enum DrawSource<'a> {
    /// Read: nothing about it can fail any more.
    Read(Gather),
    /// A same-format SRCCOPY's, still in guest memory (D1063).
    InGuest(blit::GuestCopy<'a>),
}

/// The largest copy buffer kept between draws (D741).
const COPY_BUF_KEEP: usize = 64 << 20;

/// Draw a gathered source (or none) with ROP `r`: [`blit::put_rows`] for a
/// same-format copy's bytes, which only SRCCOPY gathers, [`blit::apply`]
/// otherwise.
fn put(
    s: &mut Surface,
    area: Rect,
    clip: &[Rect],
    r: u8,
    brush: &Brush,
    g: Option<&mut Gather>,
) -> Result<Rect, Fault> {
    match g {
        Some(Gather::Rows(rows)) => {
            debug_assert_eq!(r, 0xCC);
            blit::put_rows(s, area, clip, rows)
        }
        Some(Gather::Vals(v)) => blit::apply(s, area, clip, r, brush, Some(v)),
        None => blit::apply(s, area, clip, r, brush, None),
    }
}

#[derive(Debug)]
pub struct Gdi {
    slots: Vec<Slot>,
    free: Vec<usize>,
    stock: [Handle; 22],
    /// GetSysColorBrush's brushes, made at their first need (M9 Task 26,
    /// D387): stock objects, which DeleteObject leaves alive.
    sys_brushes: [Handle; 31],
    /// The system colours of this process (SetSysColors, D1314).
    sys_colors: [u32; SYS_COLORS.len()],
    /// The buffer a same-format copy reads its source into, kept for the
    /// next (D741).
    copy_buf: std::sync::Mutex<Vec<u8>>,
}

impl Default for Gdi {
    fn default() -> Self {
        Self::new()
    }
}

fn handle(index: usize, s: &Slot, k: u8) -> Handle {
    (u64::from(s.uniq) << 24) | (u64::from(k | if s.stock { STOCK_FLAG } else { 0 }) << 16) | index as u64
}

impl Gdi {
    pub fn new() -> Gdi {
        let mut g = Gdi {
            slots: Vec::new(),
            free: Vec::new(),
            stock: [0; 22],
            sys_brushes: [0; 31],
            sys_colors: SYS_COLORS,
            copy_buf: Default::default(),
        };
        let brushes = [(0, 0xFFFFFF), (0, 0xC0C0C0), (0, 0x808080), (0, 0x404040), (0, 0), (1, 0)];
        for (i, (style, color)) in brushes.into_iter().enumerate() {
            g.stock[i] = g.add_stock(Object::Brush(BrushObj { style, ..BrushObj::solid(color) }));
        }
        g.stock[6] = g.add_stock(Object::Pen(Box::new(PenObj::from_logpen(&stock::PEN_6, false))));
        g.stock[7] = g.add_stock(Object::Pen(Box::new(PenObj::from_logpen(&stock::PEN_7, false))));
        g.stock[8] = g.add_stock(Object::Pen(Box::new(PenObj::from_logpen(&stock::PEN_8, false))));
        let fonts: [(usize, &'static [u8; 128], &'static [u8; 128]); 7] = [
            (10, &stock::FONT_10_W, &stock::FONT_10_A),
            (11, &stock::FONT_11_W, &stock::FONT_11_A),
            (12, &stock::FONT_12_W, &stock::FONT_12_A),
            (13, &stock::FONT_13_W, &stock::FONT_13_A),
            (14, &stock::FONT_14_W, &stock::FONT_14_A),
            (16, &stock::FONT_16_W, &stock::FONT_16_A),
            (17, &stock::FONT_17_W, &stock::FONT_17_A),
        ];
        for (i, w, a) in fonts {
            g.stock[i] = g.add_stock(Object::Font { w: Box::new(*w), a: Box::new(*a) });
        }
        let default: Vec<[u8; 4]> =
            DEFAULT_PALETTE.iter().map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 0]).collect();
        g.stock[15] = g.add_stock(Object::Palette(default));
        g.stock[18] = g.add_stock(Object::Brush(BrushObj { dc_brush: true, ..BrushObj::solid(0xFFFFFF) }));
        g.stock[19] = g.add_stock(Object::Pen(Box::new(PenObj::from_logpen(&stock::PEN_19, true))));
        g.stock[20] = g.add_stock(Object::ColorSpace(Box::new(meta::srgb())));
        let mono = Bitmap {
            layout: Layout { width: 1, height: 1, stride: 2, top_down: true },
            pixel: Pixel::Mono,
            store: Store::Owned(vec![0; 2]),
            section: None,
            selected: None,
            doomed: false,
            dimension: (0, 0),
        };
        g.stock[21] = g.add_stock(Object::Bitmap(Box::new(mono)));
        g
    }

    fn add_stock(&mut self, o: Object) -> Handle {
        let k = o.kind();
        let s = Slot { uniq: 1, stock: true, obj: Some(o) };
        let i = self.slots.len();
        let h = handle(i, &s, k);
        self.slots.push(s);
        h
    }

    fn add(&mut self, o: Object) -> Result<Handle, Failed> {
        let k = o.kind();
        let i = match self.free.pop() {
            Some(i) => i,
            None => {
                if self.slots.len() >= MAX_SLOTS {
                    return Err(err::NOT_ENOUGH_MEMORY);
                }
                self.slots.push(Slot { uniq: 0, stock: false, obj: None });
                self.slots.len() - 1
            }
        };
        let s = &mut self.slots[i];
        s.uniq = if s.uniq >= 0x7F { 1 } else { s.uniq + 1 };
        s.obj = Some(o);
        Ok(handle(i, s, k))
    }

    /// The live objects (stock ones included), for leak checks.
    pub fn live(&self) -> usize {
        self.slots.iter().filter(|s| s.obj.is_some()).count()
    }

    fn index(&self, h: Handle) -> Option<usize> {
        let i = (h & 0xFFFF) as usize;
        let s = self.slots.get(i)?;
        let o = s.obj.as_ref()?;
        let want = handle(i, s, o.kind());
        (want == h & 0xFFFF_FFFF && h >> 32 == 0).then_some(i)
    }

    fn obj(&self, h: Handle) -> Option<&Object> {
        self.index(h).and_then(|i| self.slots[i].obj.as_ref())
    }

    fn release(&mut self, i: usize) -> Option<Object> {
        let o = self.slots[i].obj.take();
        self.free.push(i);
        o
    }

    /// GetSysColorBrush: one shared brush per colour (run r3
    /// help-syscolorbrush-again same), a stock object (help-syscolorbrush-
    /// after-delete same); 0 for an index past COLOR_MENUBAR.
    pub fn sys_color_brush(&mut self, i: i32) -> Handle {
        let Some(slot) = usize::try_from(i).ok().filter(|&i| i < 31) else { return 0 };
        if self.sys_brushes[slot] == 0 {
            self.sys_brushes[slot] = self.add_stock(Object::Brush(BrushObj::solid(self.sys_colors[slot])));
        }
        self.sys_brushes[slot]
    }

    /// System colour `i`, 0 for none.
    pub fn sys_color(&self, i: usize) -> u32 {
        self.sys_colors.get(i).copied().unwrap_or(0)
    }

    /// SetSysColors for one colour (D1314): GetSysColorBrush's brush keeps its
    /// handle and has the new colour. False for no such colour.
    pub fn set_sys_color(&mut self, i: usize, color: u32) -> bool {
        let Some(&brush) = self.sys_brushes.get(i) else { return false };
        self.sys_colors[i] = color;
        if let Some(at) = self.index(brush) {
            self.slots[at].obj = Some(Object::Brush(BrushObj::solid(color)));
        }
        true
    }

    /// The objects the process made, now and at most so far (GetGuiResources,
    /// D1314): a slot is used again before a new one is added, so there are as
    /// many as there ever were objects at once.
    pub fn tally(&self) -> (usize, usize) {
        let made = self.slots.iter().filter(|s| !s.stock);
        (made.clone().filter(|s| s.obj.is_some()).count(), made.count())
    }

    pub fn stock(&self, i: i32) -> Handle {
        if (0..=21).contains(&i) { self.stock[i as usize] } else { 0 }
    }

    pub fn is_dc(&self, h: Handle) -> bool {
        matches!(self.obj(h), Some(Object::Dc(_)))
    }

    pub fn dc(&self, h: Handle) -> Option<&Dc> {
        match self.obj(h) {
            Some(Object::Dc(d)) => Some(d),
            _ => None,
        }
    }

    pub(crate) fn dc_mut(&mut self, h: Handle) -> Option<&mut Dc> {
        let i = self.index(h)?;
        match self.slots[i].obj.as_mut() {
            Some(Object::Dc(d)) => Some(d),
            _ => None,
        }
    }

    pub fn bitmap(&self, h: Handle) -> Option<&Bitmap> {
        match self.obj(h) {
            Some(Object::Bitmap(b)) => Some(b),
            _ => None,
        }
    }

    fn bitmap_mut(&mut self, h: Handle) -> Option<&mut Bitmap> {
        let i = self.index(h)?;
        match self.slots[i].obj.as_mut() {
            Some(Object::Bitmap(b)) => Some(b),
            _ => None,
        }
    }

    pub fn region(&self, h: Handle) -> Option<&Region> {
        match self.obj(h) {
            Some(Object::Region(r)) => Some(r),
            _ => None,
        }
    }

    /// Replace a region object's area (GetUpdateRgn).
    pub fn set_region(&mut self, h: Handle, r: Region) -> bool {
        let Some(i) = self.index(h) else { return false };
        match self.slots[i].obj.as_mut() {
            Some(Object::Region(x)) => {
                *x = r;
                true
            }
            _ => false,
        }
    }

    fn brush_of(&self, h: Handle) -> Option<BrushObj> {
        match self.obj(h) {
            Some(Object::Brush(b)) => Some(b.clone()),
            _ => None,
        }
    }

    fn pen_of(&self, h: Handle) -> Option<PenObj> {
        match self.obj(h) {
            Some(Object::Pen(p)) => Some((**p).clone()),
            _ => None,
        }
    }

    fn new_dc(&self, kind: DcKind, tid: u32) -> Dc {
        Dc {
            kind,
            bitmap: self.stock[STOCK_BITMAP as usize],
            brush: self.stock[0],
            brush_value: BrushObj::solid(0xFFFFFF),
            pen_value: PenObj::from_logpen(&stock::PEN_7, false),
            pen: self.stock[7],
            font: self.stock[13],
            palette: self.stock[15],
            text_color: 0,
            bk_color: 0xFFFFFF,
            bk_mode: 2,
            text_align: 0,
            clip: None,
            tid,
            rop2: 13,
            stretch_mode: 1,
            poly_fill: 1,
            graphics_mode: xform::GM_COMPATIBLE,
            layout: 0,
            dc_brush_color: 0xFFFFFF,
            dc_pen_color: 0,
            brush_org: (0, 0),
            map: Mapping::default(),
            cur: (0, 0),
            more: ext::Extra::default(),
            saved: Vec::new(),
        }
    }

    // ------------------------------------------------------------ creation

    pub fn create_brush(&mut self, colorref: u32) -> Result<Handle, Failed> {
        self.add(Object::Brush(BrushObj::solid(colorref)))
    }

    /// CreateRectRgn: corners in any order, 28-bit coordinates.
    pub fn create_rect_rgn(&mut self, l: i32, t: i32, r: i32, b: i32) -> Result<Handle, Failed> {
        let ok = |v: i32| (region::MIN_COORD..=region::MAX_COORD).contains(&v);
        if !(ok(l) && ok(t) && ok(r) && ok(b)) {
            return Err(err::INVALID_PARAMETER);
        }
        self.add(Object::Region(Region::from_rect(Rect::new(l, t, r, b))))
    }

    /// CreateCompatibleDC: of NULL (the screen), a memory DC or a window DC.
    pub fn create_compatible_dc(&mut self, hdc: Handle, tid: u32) -> Result<Handle, Failed> {
        if hdc != 0 && !self.is_dc(hdc) {
            return Err(0);
        }
        let dc = self.new_dc(DcKind::Memory, tid);
        self.add(Object::Dc(Box::new(dc)))
    }

    /// A window DC (GetDC, GetWindowDC, BeginPaint) or the screen's: a
    /// cached DC of the window if one was released, else a new one.
    pub fn window_dc(&mut self, hwnd: u64, vis: Option<Region>, own: bool, tid: u32) -> Result<Handle, Failed> {
        let kind = if hwnd == 0 {
            DcKind::Screen
        } else {
            DcKind::Window(WindowDc {
                hwnd,
                vis: vis.clone(),
                own,
                cached: false,
                root: 0,
                origin: (0, 0),
                place_vis: None,
                keep: false,
                owned_rgn: 0,
            })
        };
        if hwnd != 0 && !own {
            let reuse = self.slots.iter().enumerate().find_map(|(i, s)| match &s.obj {
                Some(Object::Dc(d)) => match &d.kind {
                    DcKind::Window(w) if w.hwnd == hwnd && w.cached => Some((handle(i, s, kind::DC), w.keep)),
                    _ => None,
                },
                _ => None,
            });
            if let Some((h, keep)) = reuse {
                let fresh = (!keep).then(|| self.new_dc(kind.clone(), tid));
                let dc = self.dc_mut(h).expect("cached dc");
                match fresh {
                    Some(f) => *dc = f,
                    None => {
                        // Released under DCX_NORESETATTRS (D443): the
                        // attributes stay.
                        dc.kind = kind;
                        dc.tid = tid;
                    }
                }
                return Ok(h);
            }
        }
        let dc = self.new_dc(kind, tid);
        self.add(Object::Dc(Box::new(dc)))
    }

    /// The DC, unless it was released.
    pub fn live_dc(&self, h: Handle) -> Option<&Dc> {
        self.dc(h).filter(|d| !matches!(&d.kind, DcKind::Window(w) if w.cached))
    }

    /// Set what a window DC may draw on (BeginPaint and EndPaint of an own DC).
    pub fn set_vis(&mut self, hdc: Handle, vis: Option<Region>) {
        if let Some(Dc { kind: DcKind::Window(w), .. }) = self.dc_mut(hdc) {
            w.vis = vis;
        }
    }

    /// GetDCEx's extras for a window DC (M9 Task 46, D443): whether its
    /// release keeps its attributes, and the region the system now owns and
    /// deletes when the DC is released.
    pub fn set_dc_extras(&mut self, hdc: Handle, keep: bool, owned_rgn: Handle) {
        if let Some(Dc { kind: DcKind::Window(w), .. }) = self.dc_mut(hdc) {
            w.keep = keep;
            w.owned_rgn = owned_rgn;
        }
    }

    /// Delete the region a window DC owns (D443).
    fn drop_owned_rgn(&mut self, hdc: Handle) {
        let owned = match self.dc_mut(hdc) {
            Some(Dc { kind: DcKind::Window(w), .. }) => std::mem::take(&mut w.owned_rgn),
            _ => 0,
        };
        if owned != 0 && self.region(owned).is_some() {
            let _ = self.delete_object(owned);
        }
    }

    /// Where a window DC draws (M9 Task 26, D366): a child window's DC
    /// draws on its top-level window's frame at the child's client origin,
    /// within its visible region; the window system sets it whenever it
    /// hands the DC out.
    pub fn set_place(&mut self, hdc: Handle, root: u64, origin: (i32, i32), vis: Option<Region>) {
        if let Some(Dc { kind: DcKind::Window(w), .. }) = self.dc_mut(hdc) {
            w.root = root;
            w.origin = origin;
            w.place_vis = vis;
        }
    }

    /// CreateBitmap: planes x bits rounded up to 1, 4, 8, 16, 24 or 32
    /// (run r1: 2 is 4, 0 is 1, planes 2 x 1 is 4, 33 fails); zero sizes give
    /// the stock bitmap; rows are word aligned; `bits` initializes them.
    pub fn create_bitmap(
        &mut self,
        w: i32,
        h: i32,
        planes: u32,
        bpp: u32,
        bits: Option<&[u8]>,
    ) -> Result<Handle, Failed> {
        let total = planes.max(1).saturating_mul(bpp.max(1));
        let bpp = match total {
            1 => 1,
            2..=4 => 4,
            5..=8 => 8,
            9..=16 => 16,
            17..=24 => 24,
            25..=32 => 32,
            _ => return Err(err::INVALID_PARAMETER),
        };
        if w < 0 || h < 0 {
            return Err(err::INVALID_PARAMETER);
        }
        if w == 0 || h == 0 {
            return Ok(self.stock[STOCK_BITMAP as usize]);
        }
        let stride = ddb_stride(w as u32, bpp).ok_or(err::INVALID_PARAMETER)?;
        let layout = Layout { width: w as u32, height: h as u32, stride, top_down: true };
        if layout.size() > dib::MAX_BYTES {
            return Err(err::INVALID_PARAMETER);
        }
        let mut data = vec![0u8; layout.size() as usize];
        if let Some(b) = bits {
            let n = b.len().min(data.len());
            data[..n].copy_from_slice(&b[..n]);
        }
        self.add(Object::Bitmap(Box::new(Bitmap {
            layout,
            pixel: ddb_pixel(bpp),
            store: Store::Owned(data),
            section: None,
            selected: None,
            doomed: false,
            dimension: (0, 0),
        })))
    }

    /// CreateCompatibleBitmap: monochrome for a memory DC with a
    /// monochrome bitmap (run r1, compat-mem), else 32 bpp; NULL DC fails
    /// without an error code.
    pub fn create_compatible_bitmap(&mut self, hdc: Handle, w: i32, h: i32) -> Result<Handle, Failed> {
        let dc = self.dc(hdc).ok_or(0u32)?;
        let mono = dc.kind == DcKind::Memory && self.bitmap(dc.bitmap).is_some_and(|b| b.pixel == Pixel::Mono);
        self.create_bitmap(w, h, 1, if mono { 1 } else { 32 }, None)
    }

    /// The palette DIB_PAL_COLORS indexes for `hdc`, its selected logical
    /// palette's colours (D438; the default palette's 20 unless another is
    /// selected): `None` without a DC.
    pub fn dc_palette(&self, hdc: Handle) -> Option<Vec<u32>> {
        let dc = self.dc(hdc)?;
        Some(self.palette_rgb(dc.palette).unwrap_or_else(|| DEFAULT_PALETTE.to_vec()))
    }

    /// A palette's colours as RGB.
    pub(crate) fn palette_rgb(&self, h: Handle) -> Option<Vec<u32>> {
        match self.obj(h) {
            Some(Object::Palette(e)) => {
                Some(e.iter().map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])).collect())
            }
            _ => None,
        }
    }

    /// A DIB section over guest bits gdi32 allocated for `section`.
    pub fn add_section(&mut self, section: Section, base: u64) -> Result<Handle, Failed> {
        let len = section.layout.size();
        self.add(Object::Bitmap(Box::new(Bitmap {
            layout: section.layout,
            pixel: section.pixel.clone(),
            store: Store::Guest { base, len },
            section: Some(section),
            selected: None,
            doomed: false,
            dimension: (0, 0),
        })))
    }

    /// CreateBitmap's initial bits (word-aligned rows, as many as fit).
    pub fn set_bitmap_bits(&mut self, h: Handle, bits: &[u8]) {
        if let Some(Bitmap { store: Store::Owned(v), .. }) = self.bitmap_mut(h) {
            let n = bits.len().min(v.len());
            v[..n].copy_from_slice(&bits[..n]);
        }
    }

    // ------------------------------------------------------------ selection and deletion

    /// SelectObject. The value is the previous object (for a region, the
    /// type of the new clip region); `Free` names guest bits to free.
    pub fn select(&mut self, hdc: Handle, h: Handle) -> Result<(u64, Free), Failed> {
        let Some(di) = self.index(hdc).filter(|_| self.is_dc(hdc)) else {
            return Err(if hdc == 0 { err::INVALID_HANDLE } else { 0 });
        };
        let k = self.obj(h).ok_or(0u32)?.kind();
        let dc = self.dc(hdc).expect("checked").clone();
        match k {
            kind::BRUSH => {
                let v = self.brush_of(h).expect("a brush");
                let d = self.dc_mut(hdc).expect("dc");
                let old = std::mem::replace(&mut d.brush, h);
                d.brush_value = v;
                Ok((old, None))
            }
            kind::PEN | kind::EXTPEN => {
                let v = self.pen_of(h).expect("a pen");
                let d = self.dc_mut(hdc).expect("dc");
                let old = std::mem::replace(&mut d.pen, h);
                d.pen_value = v;
                Ok((old, None))
            }
            kind::FONT => Ok((std::mem::replace(&mut self.dc_mut(hdc).expect("dc").font, h), None)),
            kind::REGION => {
                let r = self.region(h).expect("a region").clone();
                let bounds = self.dc_bounds(&dc);
                let clip = r.intersect_rect(bounds);
                let kind = clip.kind();
                self.dc_mut(hdc).expect("dc").clip = Some(r);
                Ok((kind as u64, None))
            }
            kind::BITMAP => {
                if dc.kind != DcKind::Memory {
                    return Err(0);
                }
                let stock = h == self.stock[STOCK_BITMAP as usize];
                let selected = self.bitmap(h).expect("a bitmap").selected;
                if !stock && selected.is_some_and(|s| s != di) {
                    return Err(0);
                }
                let old = dc.bitmap;
                if old == h {
                    return Ok((old, None));
                }
                let mut free = None;
                let mut answer = old;
                if let Some(ob) = self.bitmap_mut(old) {
                    ob.selected = None;
                    if ob.doomed {
                        free = self.destroy_bitmap(old);
                        // What the replacement gives back for a doomed
                        // bitmap is another valid handle (run r2,
                        // select-back-gives valid, not the bitmap).
                        answer = self.stock[STOCK_BITMAP as usize];
                    }
                }
                if !stock {
                    self.bitmap_mut(h).expect("bitmap").selected = Some(di);
                }
                self.dc_mut(hdc).expect("dc").bitmap = h;
                Ok((answer, free))
            }
            _ => Err(0),
        }
    }

    fn destroy_bitmap(&mut self, h: Handle) -> Free {
        let i = self.index(h)?;
        match self.release(i) {
            Some(Object::Bitmap(b)) => match b.store {
                Store::Guest { base, len } => Some((base, len)),
                Store::Owned(_) => None,
            },
            _ => None,
        }
    }

    /// DeleteObject: stock objects stay and answer TRUE; a selected bitmap
    /// goes when deselected; a selected brush goes now (run r1); a selected
    /// palette stays, and the answer is FALSE without an error (run C50).
    pub fn delete_object(&mut self, h: Handle) -> Result<Free, Failed> {
        let i = self.index(h).ok_or(0u32)?;
        if self.slots[i].stock {
            return Ok(None);
        }
        if matches!(self.slots[i].obj, Some(Object::Palette(_))) && self.palette_in_use(h) {
            return Err(0);
        }
        match self.slots[i].obj.as_mut() {
            Some(Object::Bitmap(b)) if b.selected.is_some() => {
                b.doomed = true;
                Ok(None)
            }
            Some(Object::Bitmap(_)) => Ok(self.destroy_bitmap(h)),
            Some(Object::Dc(_)) => self.delete_dc(h),
            // DeleteMetaFile and DeleteEnhMetaFile delete one (Learn).
            Some(Object::Meta { .. }) => Err(err::INVALID_HANDLE),
            _ => {
                self.release(i);
                Ok(None)
            }
        }
    }

    /// Whether a DC has the palette `h`. One in a window's cache does not: it
    /// is a new one when it is taken again, but for DCX_NORESETATTRS.
    fn palette_in_use(&self, h: Handle) -> bool {
        self.slots.iter().any(|s| match &s.obj {
            Some(Object::Dc(d)) => d.palette == h && !matches!(&d.kind, DcKind::Window(w) if w.cached && !w.keep),
            _ => false,
        })
    }

    /// DeleteDC (and DeleteObject of a DC): its bitmap is deselected (and
    /// goes if doomed). A window DC may be deleted too (run r1,
    /// deletedc-getdc), and is then no longer releasable.
    pub fn delete_dc(&mut self, hdc: Handle) -> Result<Free, Failed> {
        let Some(i) = self.index(hdc).filter(|_| self.live_dc(hdc).is_some()) else {
            // A DC handle that went answers no error code; anything else
            // ERROR_INVALID_HANDLE (run r1, deletedc-mem2-again and
            // deletedc-bitmap).
            let dc_shaped = hdc != 0 && hdc >> 32 == 0 && (hdc >> 16) & 0x7F == u64::from(kind::DC);
            return Err(if dc_shaped { 0 } else { err::INVALID_HANDLE });
        };
        self.drop_owned_rgn(hdc);
        let bm = self.dc(hdc).expect("dc").bitmap;
        let mut free = None;
        if let Some(b) = self.bitmap_mut(bm) {
            b.selected = None;
            if b.doomed {
                free = self.destroy_bitmap(bm);
            }
        }
        self.release(i);
        Ok(free)
    }

    /// ReleaseDC: a window or screen DC this thread got (run r1:
    /// releasedc-again 0 with no error, releasedc-memdc and another
    /// thread's DC ERROR_DC_NOT_FOUND). An own DC stays.
    /// (A released window DC goes to the window's cache.)
    pub fn release_dc(&mut self, hdc: Handle, tid: u32) -> Result<(), Failed> {
        if hdc == 0 {
            return Err(err::DC_NOT_FOUND);
        }
        let Some(dc) = self.live_dc(hdc) else { return Err(0) };
        match &dc.kind {
            DcKind::Memory | DcKind::Meta { .. } => Err(err::DC_NOT_FOUND),
            _ if dc.tid != tid => Err(err::DC_NOT_FOUND),
            DcKind::Window(w) if w.own => {
                self.drop_owned_rgn(hdc);
                Ok(())
            }
            DcKind::Window(_) => {
                self.drop_owned_rgn(hdc);
                if let Some(Dc { kind: DcKind::Window(w), clip, .. }) = self.dc_mut(hdc) {
                    w.cached = true;
                    w.vis = None;
                    if !w.keep {
                        *clip = None;
                    }
                }
                Ok(())
            }
            DcKind::Screen => {
                let i = self.index(hdc).expect("dc");
                self.release(i);
                Ok(())
            }
        }
    }

    /// Windows went: their DCs with them (run r1, fill-destroyed-window-dc:
    /// ERROR_INVALID_HANDLE; releasedc-destroyed 0 with no error).
    pub fn windows_destroyed(&mut self, hwnds: &[u64]) {
        let hwnds: std::collections::HashSet<u64> = hwnds.iter().copied().collect();
        let gone: Vec<usize> = self
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(&s.obj, Some(Object::Dc(d)) if matches!(&d.kind, DcKind::Window(w) if hwnds.contains(&w.hwnd))))
            .map(|(i, _)| i)
            .collect();
        for i in gone {
            let h = handle(i, &self.slots[i], kind::DC);
            self.drop_owned_rgn(h);
            self.release(i);
        }
    }

    /// The own DC of `hwnd`, if it has one.
    pub fn own_dc(&self, hwnd: u64) -> Option<Handle> {
        self.slots.iter().enumerate().find_map(|(i, s)| match &s.obj {
            Some(Object::Dc(d)) => match &d.kind {
                DcKind::Window(w) if w.hwnd == hwnd && w.own => Some(handle(i, s, kind::DC)),
                _ => None,
            },
            _ => None,
        })
    }

    // ------------------------------------------------------------ queries

    /// GetObjectW/A: the size it answers and the bytes to copy (at most
    /// `cb`). `buffer` false: a NULL buffer (the size alone).
    pub fn object_bytes(&self, h: Handle, cb: u32, buffer: bool, ansi: bool) -> Result<(u32, Vec<u8>), Failed> {
        let o = self.obj(h).ok_or(err::INVALID_PARAMETER)?;
        let cb = if buffer { cb } else { 0 };
        let full: Vec<u8> = match o {
            Object::Brush(br) => {
                let mut b = vec![0u8; LogBrush::SIZE];
                LogBrush { style: br.style, color: br.color, hatch: br.hatch }.write_to(&mut b);
                b
            }
            Object::Pen(p) if p.ext => {
                // EXTLOGPEN up to its style entries (D438): too small a
                // buffer gets nothing.
                let e = ExtLogPen {
                    pen_style: p.style,
                    width: p.width,
                    brush_style: p.brush_style,
                    color: p.color,
                    hatch: p.hatch,
                    num_entries: p.user.len() as u32,
                    style_entry: [0],
                };
                // The head, then every entry from `elpStyleEntry` on.
                let mut b = vec![0u8; ExtLogPen::SIZE];
                e.write_to(&mut b);
                b.truncate(offset_of!(ExtLogPen, style_entry));
                for e in &p.user {
                    b.extend_from_slice(&e.to_le_bytes());
                }
                if cb != 0 && (cb as usize) < b.len() {
                    return Ok((0, Vec::new()));
                }
                b
            }
            Object::Pen(p) => {
                let mut b = vec![0u8; LogPen::SIZE];
                let width = NtPoint { x: p.width as i32, y: 0 };
                LogPen { style: p.style, width, color: p.color }.write_to(&mut b);
                b
            }
            Object::Font { w, a } => {
                if cb == 0 {
                    return Ok((if ansi { 60 } else { 92 }, Vec::new()));
                }
                let src = if ansi { a } else { w };
                let n = cb.min(128) as usize;
                return Ok((n as u32, src[..n].to_vec()));
            }
            Object::Palette(e) => (e.len() as u16).to_le_bytes().to_vec(),
            Object::ColorSpace(_) => return Err(err::INSUFFICIENT_BUFFER),
            Object::Region(_) | Object::Dc(_) | Object::Meta { .. } => return Err(err::INVALID_HANDLE),
            Object::Bitmap(b) => return Ok(bitmap_object(b, cb)),
        };
        if cb == 0 {
            return Ok((full.len() as u32, Vec::new()));
        }
        // Brushes and pens answer their size and copy what fits (run r1,
        // brush-sizes: 16 for every buffer size).
        let n = (cb as usize).min(full.len());
        Ok((full.len() as u32, full[..n].to_vec()))
    }

    /// GetDeviceCaps, the same for memory, window and screen DCs (run r1:
    /// caps-mem equals caps-screen).
    pub fn caps(&self, hdc: Handle, index: i32, d: Display) -> Result<i32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        // A Windows metafile's DC answers TECHNOLOGY alone (Learn,
        // CreateMetaFile); that the others are 0 is inferred.
        if dc.kind == (DcKind::Meta { wmf: true }) {
            return Ok(if index == 2 { meta::DT_METAFILE } else { 0 });
        }
        // HORZSIZE/VERTSIZE: millimetres at 96 dpi, rounded (1024 x 768 is
        // 271 x 203).
        let mm = |px: i32| (px * 254 + 480) / 960;
        Ok(match index {
            0 => 0x4000,      // DRIVERVERSION
            2 => 1,           // TECHNOLOGY: DT_RASDISPLAY
            4 => mm(d.width), // HORZSIZE
            6 => mm(d.height),
            8 => d.width,            // HORZRES
            10 => d.height,          // VERTRES
            118 => d.desktop_width,  // DESKTOPHORZRES
            117 => d.desktop_height, // DESKTOPVERTRES
            12 => 32,                // BITSPIXEL
            14 => 1,                 // PLANES
            16 | 18 | 24 => -1,      // NUMBRUSHES, NUMPENS, NUMCOLORS
            40 | 42 => 36,           // ASPECTX, ASPECTY
            44 => 51,                // ASPECTXY
            36 => 1,                 // CLIPCAPS
            106 => 20,               // NUMRESERVED
            108 => 24,               // COLORRES
            116 => d.refresh,        // VREFRESH
            119 => 1,                // BLTALIGNMENT
            38 => 0x7E99,            // RASTERCAPS
            28 => 511,               // CURVECAPS
            30 => 254,               // LINECAPS
            32 => 255,               // POLYGONALCAPS
            34 => 0x7807,            // TEXTCAPS
            88 | 90 => d.dpi,        // LOGPIXELSX/Y
            _ => 0,
        })
    }

    pub(crate) fn dc_bounds(&self, dc: &Dc) -> Rect {
        match &dc.kind {
            DcKind::Memory => self.bitmap(dc.bitmap).map_or(Rect::default(), |b| b.layout.bounds()),
            _ => Rect::new(region::MIN_COORD, region::MIN_COORD, region::MAX_COORD, region::MAX_COORD),
        }
    }

    // ------------------------------------------------------------ drawing

    /// The clip of a DC on a surface of `bounds` (both in the DC's
    /// coordinates): the window's visible region and paint region, and the
    /// DC's clip region. On a surface it is never refused (D1310).
    pub(crate) fn clip_region(dc: &Dc, bounds: Rect) -> Result<Region, TooLarge> {
        let (vis, place) = match &dc.kind {
            DcKind::Window(w) => (&w.vis, &w.place_vis),
            _ => (&None, &None),
        };
        let mut r = Region::from_rect(bounds);
        for c in [vis, place, &dc.clip, &dc.more.meta].into_iter().flatten() {
            r = r.intersect_on(c, &r.bounds())?;
        }
        Ok(r)
    }

    /// The clip rectangles of a DC on a surface of `bounds`.
    fn clip_of(dc: &Dc, bounds: Rect) -> Result<Vec<Rect>, TooLarge> {
        Ok(Self::clip_region(dc, bounds)?.rects().to_vec())
    }

    /// Where shapes may draw on `dc`, in its coordinates, at most: what the
    /// rasterizer bounds its work by (D438).
    pub(crate) fn limit(&self, dc: &Dc) -> Rect {
        let clips = [&dc.clip, &dc.more.meta].into_iter().flatten();
        clips.fold(self.surface(dc), |r, c| r.intersect(&c.bounds()))
    }

    /// The part of `dc`'s surface that can be seen, whatever its clip.
    fn surface(&self, dc: &Dc) -> Rect {
        const FAR: i32 = 1 << 20;
        let mut r = match &dc.kind {
            DcKind::Memory => self.dc_bounds(dc),
            _ => Rect::new(-FAR, -FAR, FAR, FAR),
        };
        if let DcKind::Window(w) = &dc.kind {
            for v in [&w.vis, &w.place_vis].into_iter().flatten() {
                r = r.intersect(&v.bounds());
            }
        }
        r
    }

    /// What a blit onto `to` from `from` need not look beyond. The clip is not
    /// in it: source bits that cannot be read fail a call that would not
    /// have drawn them.
    pub(crate) fn reach(&self, to: &Dc, from: &Dc) -> Reach {
        const FAR: i32 = 1 << 20;
        let from = match from.kind {
            DcKind::Memory => self.dc_bounds(from),
            _ => Rect::new(-FAR, -FAR, FAR, FAR),
        };
        Reach { to: self.surface(to), from }
    }

    /// A COLORREF as RGB in `dc`: a PALETTEINDEX through its palette, an
    /// index past the end taking entry 0 (D438).
    pub(crate) fn rgb_in(&self, dc: &Dc, c: u32) -> u32 {
        if c >> 24 == 1 {
            let pal = self.palette_rgb(dc.palette).unwrap_or_else(|| DEFAULT_PALETTE.to_vec());
            return pal.get((c & 0xFFFF) as usize).copied().unwrap_or(pal[0]);
        }
        colorref_rgb(c)
    }

    /// What a brush object paints with in `dc`, its pattern placed at the
    /// DC's brush origin (device coordinates, Learn, SetBrushOrgEx).
    pub(crate) fn realize_brush(&self, dc: &Dc, b: &BrushObj) -> Brush {
        if b.dc_brush {
            return Brush::Solid(self.rgb_in(dc, dc.dc_brush_color));
        }
        match b.style {
            1 => Brush::Null,
            2 => {
                // The 8x8 hatches as Wine 11.22 draws them (gdi_draw): the
                // horizontal line on row 3, the vertical on column 4.
                let on = |x: u32, y: u32| match b.hatch {
                    0 => y == 3,
                    1 => x == 4,
                    2 => x == y,
                    3 => x + y == 7,
                    4 => y == 3 || x == 4,
                    _ => x == y || x + y == 7,
                };
                let fg = self.rgb_in(dc, b.color);
                let bg = (dc.bk_mode == 2).then(|| self.rgb_in(dc, dc.bk_color));
                let cells = (0..64).map(|i| if on(i % 8, i / 8) { Some(fg) } else { bg }).collect();
                Brush::Pattern(Arc::new(blit::Pattern { width: 8, height: 8, cells }), dc.brush_org)
            }
            3 | bits::BS_DIBPATTERN => match &b.pattern {
                Some(p) => {
                    let cells = if p.indices {
                        // As for a DIB drawn with DIB_PAL_COLORS: black past
                        // the palette's end.
                        let pal = self.palette_rgb(dc.palette).unwrap_or_else(|| DEFAULT_PALETTE.to_vec());
                        p.cells.iter().map(|&c| Some(pal.get(c as usize).copied().unwrap_or(0))).collect()
                    } else {
                        let (fg, bg) = (self.rgb_in(dc, dc.text_color), self.rgb_in(dc, dc.bk_color));
                        let rgb = |c| if p.mono { if c == 0 { fg } else { bg } } else { c };
                        p.cells.iter().map(|&c| Some(rgb(c))).collect()
                    };
                    Brush::Pattern(Arc::new(blit::Pattern { width: p.width, height: p.height, cells }), dc.brush_org)
                }
                None => Brush::Null,
            },
            _ => Brush::Solid(self.rgb_in(dc, b.color)),
        }
    }

    /// Draw on `hdc`'s surface: `src` gathers the source for the clipped
    /// destination area first (it is given the destination format).
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        area: Rect,
        r: u8,
        brush: Option<Brush>,
        src: Option<SourceFn>,
    ) -> Result<(), Failed> {
        self.draw_in(hdc, mem, frames, area, r, brush, src, None)
    }

    /// [`Gdi::draw`] within `shape` too (device coordinates): how shapes
    /// and lines are drawn (D438).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_in(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        area: Rect,
        r: u8,
        brush: Option<Brush>,
        src: Option<SourceFn>,
        shape: Option<&Region>,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        if dc.more.bounds_on {
            self.drawn(hdc, area);
        }
        let brush = brush.unwrap_or_else(|| self.realize_brush(&dc, &dc.brush_value));
        let within = |bounds: Rect| match shape {
            Some(s) => Ok(Self::clip_region(&dc, bounds)?.intersect_on(s, &bounds)?.rects().to_vec()),
            None => Self::clip_of(&dc, bounds),
        };
        match &dc.kind {
            DcKind::Screen if dc.more.info => Ok(()),
            DcKind::Screen => Err(err::NOT_SUPPORTED),
            DcKind::Meta { .. } => {
                self.cover(hdc, area);
                Ok(())
            }
            DcKind::Memory => {
                let b = self.bitmap(dc.bitmap).ok_or(err::INVALID_HANDLE)?;
                let clip = within(b.layout.bounds())?;
                let source = src.map(|f| f(self, &b.pixel, area)).transpose().map_err(|_| err::INVALID_PARAMETER)?;
                if let (Some(DrawSource::InGuest(copy)), Store::Guest { base, len }) = (&source, &b.store) {
                    let to = GuestBits { mem, base: *base, len: *len };
                    if let Some(drawn) = copy.draw(&to, &b.layout, area, &clip) {
                        return drawn.map(|_| ()).map_err(|_| err::INVALID_PARAMETER);
                    }
                }
                let mut gathered = source.map(|s| self.read_source(s)).transpose()?;
                let b = self.bitmap_mut(dc.bitmap).expect("bitmap");
                let (layout, pixel) = (b.layout, b.pixel.clone());
                let result = match &mut b.store {
                    Store::Owned(v) => {
                        let mut s = Surface { layout, pixel: &pixel, bits: v };
                        put(&mut s, area, &clip, r, &brush, gathered.as_mut())
                    }
                    Store::Guest { base, len } => {
                        let mut g = GuestBits { mem, base: *base, len: *len };
                        let mut s = Surface { layout, pixel: &pixel, bits: &mut g };
                        put(&mut s, area, &clip, r, &brush, gathered.as_mut())
                    }
                };
                self.recycle(gathered);
                result.map(|_| ()).map_err(|_| err::INVALID_PARAMETER)
            }
            DcKind::Window(w) => {
                let (ox, oy) = w.origin;
                // The source is gathered in the DC's coordinates and drawn
                // on the frame: it moves with the destination (a child's DC
                // has its origin in its top-level frame).
                let mut gathered = match src {
                    Some(f) => {
                        let source = f(self, &Pixel::Rgb32, area).map_err(|_| err::INVALID_PARAMETER)?;
                        let mut g = self.read_source(source)?;
                        match &mut g {
                            Gather::Vals(v) => v.area = v.area.offset(ox, oy),
                            Gather::Rows(rows) => rows.area = rows.area.offset(ox, oy),
                        }
                        Some(g)
                    }
                    None => None,
                };

                let target = if w.root != 0 { w.root } else { w.hwnd };
                let moved = brush.moved(ox, oy);
                let mut refused = None;
                let res = frames.frame(target, &mut |s: &mut Surface| {
                    // In the DC's coordinates, then onto the frame.
                    let clip: Vec<Rect> = match within(s.layout.bounds().offset(-ox, -oy)) {
                        Ok(c) => c.into_iter().map(|c| c.offset(ox, oy)).collect(),
                        Err(e) => {
                            refused = Some(e);
                            return Ok(Rect::default());
                        }
                    };
                    put(s, area.offset(ox, oy), &clip, r, &moved, gathered.as_mut())
                });
                self.recycle(gathered);
                if let Some(e) = refused {
                    return Err(e.into());
                }
                match res {
                    None => Err(err::INVALID_HANDLE),
                    Some(Err(_)) => Err(err::INVALID_PARAMETER),
                    Some(Ok(_)) => Ok(()),
                }
            }
        }
    }

    /// `source` read, if it is not yet: before anything is drawn.
    fn read_source(&self, source: DrawSource) -> Result<Gather, Failed> {
        match source {
            DrawSource::Read(g) => Ok(g),
            DrawSource::InGuest(copy) => {
                copy.read(self.take_copy_buf()).map(Gather::Rows).map_err(|_| err::INVALID_PARAMETER)
            }
        }
    }

    /// The copy buffer, for [`blit::gather_rows`] (D741).
    fn take_copy_buf(&self) -> Vec<u8> {
        std::mem::take(&mut *self.copy_buf.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Keep a same-format copy's buffer for the next one, unless it is
    /// larger than [`COPY_BUF_KEEP`].
    fn recycle(&mut self, g: Option<Gather>) {
        if let Some(Gather::Rows(rows)) = g
            && rows.bytes.len() <= COPY_BUF_KEEP
        {
            *self.copy_buf.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner) = rows.bytes;
        }
    }

    /// A source for a draw with ROP `r` from `src` through `plan`: a
    /// same-format SRCCOPY's bytes where [`blit::gather_rows`] applies,
    /// gathered values otherwise.
    fn gather_source(&self, r: u8, plan: &Plan, src: &Source, dst: &Pixel, area: Rect) -> Result<Gather, Fault> {
        if r == 0xCC
            && let Some(rows) = blit::gather_rows(plan, src, dst, area, || self.take_copy_buf())
        {
            return rows.map(Gather::Rows);
        }
        blit::gather(plan, src, dst, area).map(Gather::Vals)
    }

    /// [`Gdi::gather_source`] from a DC: a memory DC's bitmap, or a
    /// window's client (gathered as values). A same-format SRCCOPY from a
    /// DIB section stays in guest memory (D1063).
    #[allow(clippy::too_many_arguments)]
    fn gather_dc_source<'m>(
        &self,
        r: u8,
        hdc: Handle,
        mem: &'m dyn GuestMemory,
        frames: &dyn Frames,
        plan: &Plan,
        dst: &Pixel,
        area: Rect,
    ) -> Result<DrawSource<'m>, Fault> {
        let dc = self.dc(hdc).ok_or(Fault)?;
        let gathered = match (&dc.kind, self.bitmap(dc.bitmap)) {
            (DcKind::Memory, Some(b)) => match &b.store {
                Store::Owned(v) => {
                    self.gather_source(r, plan, &Source { layout: b.layout, pixel: &b.pixel, bits: v }, dst, area)
                }
                Store::Guest { base, len } => {
                    let g = GuestBits { mem, base: *base, len: *len };
                    if r == 0xCC
                        && let Some(part) = blit::copied_part(plan, &b.layout, &b.pixel, dst, area)
                    {
                        return Ok(DrawSource::InGuest(blit::GuestCopy { part, layout: b.layout, bits: g }));
                    }
                    self.gather_source(r, plan, &Source { layout: b.layout, pixel: &b.pixel, bits: &g }, dst, area)
                }
            },
            _ => self.gather_dc(hdc, mem, frames, plan, dst, area).map(Gather::Vals),
        };
        gathered.map(DrawSource::Read)
    }

    /// Read a DC's surface for a source: a memory DC's bitmap or a
    /// window's client.
    fn gather_dc(
        &self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        plan: &Plan,
        dst: &Pixel,
        area: Rect,
    ) -> Result<Gathered, Fault> {
        let dc = self.dc(hdc).ok_or(Fault)?;
        match &dc.kind {
            DcKind::Screen | DcKind::Meta { .. } => Err(Fault),
            DcKind::Memory => {
                let b = self.bitmap(dc.bitmap).ok_or(Fault)?;
                self.gather_bitmap(b, mem, plan, dst, area)
            }
            DcKind::Window(w) => {
                let mut out = None;
                let (ox, oy) = w.origin;
                let target = if w.root != 0 { w.root } else { w.hwnd };
                // The plan reads the DC's coordinates; the frame holds them
                // at the DC's origin.
                let moved = plan.source_moved(ox, oy);
                frames.frame(target, &mut |s: &mut Surface| {
                    let src = Source { layout: s.layout, pixel: s.pixel, bits: &*s.bits };
                    out = Some(blit::gather(&moved, &src, dst, area));
                    Ok(Rect::default())
                });
                out.ok_or(Fault)?
            }
        }
    }

    /// A copy of a bitmap's pixels, a DIB section's too, as those of a device
    /// bitmap of 1 bit (black 0, white 1) or 32 bits a pixel: its rows from
    /// the top. `None` without a bitmap, or with one whose memory is gone.
    pub fn device_copy(&self, mem: &dyn GuestMemory, bitmap: Handle, mono: bool) -> Option<Vec<u8>> {
        let b = self.bitmap(bitmap)?;
        let (width, height) = (b.layout.width, b.layout.height);
        let pixel = if mono { Pixel::Indexed { bpp: 1, table: vec![0, 0xFFFFFF] } } else { Pixel::Rgb32 };
        let layout = Layout { width, height, stride: ddb_stride(width, pixel.bpp())?, top_down: true };
        let plan = Plan::copy(0, 0, width as i32, height as i32, 0, 0);
        let area = plan.dest;
        let from = self.gather_bitmap(b, mem, &plan, &pixel, area).ok()?;
        let mut rows = vec![0u8; layout.size() as usize];
        let mut to = Surface { layout, pixel: &pixel, bits: &mut rows };
        blit::apply(&mut to, area, &[area], 0xCC, &Brush::Null, Some(&from)).ok()?;
        Some(rows)
    }

    fn gather_bitmap(
        &self,
        b: &Bitmap,
        mem: &dyn GuestMemory,
        plan: &Plan,
        dst: &Pixel,
        area: Rect,
    ) -> Result<Gathered, Fault> {
        match &b.store {
            Store::Owned(v) => blit::gather(plan, &Source { layout: b.layout, pixel: &b.pixel, bits: v }, dst, area),
            Store::Guest { base, len } => {
                let g = GuestBits { mem, base: *base, len: *len };
                blit::gather(plan, &Source { layout: b.layout, pixel: &b.pixel, bits: &g }, dst, area)
            }
        }
    }

    /// PatBlt: a ROP that reads a source fails without an error code
    /// (run r1, patblt-7); a negative extent covers the pixels before.
    #[allow(clippy::too_many_arguments)]
    pub fn pat_blt(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        rop_code: u32,
    ) -> Result<(), Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let r = rop::index(rop_code);
        if rop::uses_source(r) {
            return Err(0);
        }
        let area = Plan::copied(x, y, w, h);
        if dc.map.axis_aligned() {
            let area = Self::device_rect(dc, area);
            return self.draw(hdc, mem, frames, area, r, None, None);
        }
        self.draw_logical(hdc, mem, frames, &dc.clone(), area, r, None)
    }

    /// A logical rectangle on the device (D438): the rectangle its corners
    /// map to, normalized.
    pub(crate) fn device_rect(dc: &Dc, r: Rect) -> Rect {
        let (a, b) = dc.map.to_device(r.left, r.top);
        let (c, d) = dc.map.to_device(r.right, r.bottom);
        Rect::new(a, b, c, d).normalized()
    }

    /// A logical rectangle as a device area: a rotated or sheared mapping
    /// makes it a parallelogram (D438).
    pub(crate) fn device_area(&self, dc: &Dc, r: Rect) -> Region {
        if dc.map.axis_aligned() {
            return Region::from_rect(Self::device_rect(dc, r));
        }
        let corners: Vec<(f64, f64)> = [(r.left, r.top), (r.right, r.top), (r.right, r.bottom), (r.left, r.bottom)]
            .iter()
            .map(|&(x, y)| dc.map.to_device_f(f64::from(x), f64::from(y)))
            .collect();
        let mut rows = crate::raster::Rows::new();
        crate::raster::polygon(&[corners], false, self.limit(dc), &mut rows);
        crate::raster::region(&rows)
    }

    /// Fill a logical rectangle with a ROP that reads no source.
    #[allow(clippy::too_many_arguments)]
    fn draw_logical(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dc: &Dc,
        rect: Rect,
        r: u8,
        brush: Option<Brush>,
    ) -> Result<(), Failed> {
        if dc.map.axis_aligned() {
            return self.draw(hdc, mem, frames, Self::device_rect(dc, rect), r, brush, None);
        }
        let shape = self.device_area(dc, rect);
        self.draw_in(hdc, mem, frames, shape.bounds(), r, brush, None, Some(&shape))
    }

    /// FillRect: PATCOPY with `brush`, a brush handle or `COLOR_* + 1`; a
    /// handle that is not a brush draws nothing and answers TRUE (run r1,
    /// fill-garbage-brush).
    pub fn fill_rect(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        rect: Rect,
        brush: u64,
    ) -> Result<(), Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let b = if (1..=31).contains(&brush) {
            Brush::Solid(colorref_rgb(self.sys_colors[brush as usize - 1]))
        } else {
            match self.brush_of(brush) {
                Some(b) => self.realize_brush(&dc, &b),
                None => return Ok(()),
            }
        };
        self.draw_logical(hdc, mem, frames, &dc, rect.normalized(), 0xF0, Some(b))
    }

    /// BitBlt and StretchBlt.
    #[allow(clippy::too_many_arguments)]
    pub fn stretch_blt(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        dst: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        src: Handle,
        (sx, sy, sw, sh): (i32, i32, i32, i32),
        rop_code: u32,
        stretch: bool,
    ) -> Result<(), Failed> {
        let r = rop::index(rop_code);
        let plan = self.blt_plan(dst, (x, y, w, h), src, (sx, sy, sw, sh), r, stretch)?;
        if plan.dest.is_empty() {
            return Ok(());
        }
        if !rop::uses_source(r) {
            return self.draw(dst, mem, frames, plan.dest, r, None, None);
        }
        let f = |g: &Gdi, pixel: &Pixel, area: Rect| g.gather_dc_source(r, src, mem, frames, &plan, pixel, area);
        self.draw(dst, mem, frames, plan.dest, r, None, Some(&f))
    }

    /// Which source pixels a blit with ROP `r` takes, and where to.
    fn blt_plan(
        &self,
        dst: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        src: Handle,
        (sx, sy, sw, sh): (i32, i32, i32, i32),
        r: u8,
        stretch: bool,
    ) -> Result<Plan, Failed> {
        let dm = self.dc(dst).ok_or(err::INVALID_HANDLE)?;
        let (dmap, mode) = (dm.map, dm.stretch_mode as u8);
        if rop::uses_source(r) && !self.is_dc(src) {
            return Err(0);
        }
        let sm = self.dc(src).filter(|_| rop::uses_source(r));
        let smap = sm.map_or(Mapping::default(), |d| d.map);
        let reach = &self.reach(dm, sm.unwrap_or(dm));
        // Logical to device (D438): a translation keeps the call's own
        // rules; scaling maps both rectangles' corners, and extents that
        // then differ stretch.
        let plan = match (dmap.translation(), smap.translation()) {
            (Some((tx, ty)), Some((ux, uy))) => {
                let (x, y, sx, sy) =
                    (x.saturating_add(tx), y.saturating_add(ty), sx.saturating_add(ux), sy.saturating_add(uy));
                if stretch {
                    Plan::stretch_in(reach, (x, y, w, h), (sx, sy, sw, sh), true)
                } else {
                    Plan::copy_in(reach, (x, y, w, h), (sx, sy))
                }
            }
            _ => {
                let (dx0, dy0) = dmap.to_device(x, y);
                let (dx1, dy1) = dmap.to_device(x.saturating_add(w), y.saturating_add(h));
                let (sw, sh) = if stretch { (sw, sh) } else { (w, h) };
                let (sx0, sy0) = smap.to_device(sx, sy);
                let (sx1, sy1) = smap.to_device(sx.saturating_add(sw), sy.saturating_add(sh));
                let len = |a: i32, b: i32| b.saturating_sub(a);
                let (dw, dh, sw, sh) = (len(dx0, dx1), len(dy0, dy1), len(sx0, sx1), len(sy0, sy1));
                if !stretch && (dw, dh) == (sw, sh) {
                    Plan::copy_in(reach, (dx0, dy0, dw, dh), (sx0, sy0))
                } else {
                    Plan::stretch_in(reach, (dx0, dy0, dw, dh), (sx0, sy0, sw, sh), true)
                }
            }
        }
        .with_mode(mode);
        Ok(plan)
    }

    /// SetDIBitsToDevice: the value is the scan lines in the call (lines
    /// from `start` inside the DIB), as run r1's setdibits-* show.
    #[allow(clippy::too_many_arguments)]
    pub fn set_dibits(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        hdc: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        (xs, ys): (i32, i32),
        start: u32,
        lines: u32,
        bits: u64,
        info: u64,
        usage: u32,
    ) -> Result<u32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        // The destination origin is logical; the extents are the DIB's
        // pixels (Learn, SetDIBitsToDevice).
        let (x, y) = dc.map.to_device(x, y);
        if bits == 0 {
            return Err(0);
        }
        let palette = self.dc_palette(hdc).unwrap_or_else(|| DEFAULT_PALETTE.to_vec());
        let info = Info::read(mem, info).map_err(|_| 0u32)?;
        let (layout, pixel) = dib::transfer(&info, usage, &palette).ok_or(0u32)?;
        let to = self.surface(dc);
        let Some((plan, part, n)) = dib_scans(layout, to, (x, y, w, h), (xs, ys), start, lines) else {
            return Ok(0);
        };
        let bits_len = part.size();
        let g = GuestBits { mem, base: bits, len: bits_len };
        let f = |gdi: &Gdi, px: &Pixel, area: Rect| {
            let src = Source { layout: part, pixel: &pixel, bits: &g };
            gdi.gather_source(0xCC, &plan, &src, px, area).map(DrawSource::Read)
        };
        // Bits that cannot be read draw nothing and still count (run r3,
        // noaccess-setdibits 3 with no error).
        match self.draw(hdc, mem, frames, plan.dest, 0xCC, None, Some(&f)) {
            Ok(()) | Err(err::INVALID_PARAMETER) => Ok(n),
            Err(e) => Err(e),
        }
    }

    /// StretchDIBits: the value is the DIB's height (1 for a ROP without a
    /// source, run r1 stretchdib-14).
    #[allow(clippy::too_many_arguments)]
    pub fn stretch_dibits(
        &mut self,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        hdc: Handle,
        (x, y, w, h): (i32, i32, i32, i32),
        (xs, ys, ws, hs): (i32, i32, i32, i32),
        bits: u64,
        info: u64,
        usage: u32,
        rop_code: u32,
    ) -> Result<u32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let (map, mode, to) = (dc.map, dc.stretch_mode as u8, self.surface(dc));
        if bits == 0 || info == 0 {
            return Err(0);
        }
        let palette = self.dc_palette(hdc).unwrap_or_else(|| DEFAULT_PALETTE.to_vec());
        let info = Info::read(mem, info).map_err(|_| 0u32)?;
        let (layout, pixel) = dib::transfer(&info, usage, &palette).ok_or(0u32)?;
        if ws == 0 || hs == 0 || w == 0 || h == 0 {
            return Err(0);
        }
        // The destination's corners on the device (D438).
        let (x, y, w, h) = match map.translation() {
            Some((tx, ty)) => (x.saturating_add(tx), y.saturating_add(ty), w, h),
            None => {
                let (x0, y0) = map.to_device(x, y);
                let (x1, y1) = map.to_device(x.saturating_add(w), y.saturating_add(h));
                (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
            }
        };
        if w == 0 || h == 0 {
            return Ok(layout.height);
        }
        let r = rop::index(rop_code);
        // Source y counts from the bottom of the DIB, whatever its row
        // order (run r1, stretchdib-13).
        let top = (layout.height as i32).saturating_sub(ys).saturating_sub(hs);
        let reach = Reach { to, from: layout.bounds() };
        let plan = Plan::stretch_in(&reach, (x, y, w, h), (xs, top, ws, hs), false).with_mode(mode);
        if !rop::uses_source(r) {
            self.draw(hdc, mem, frames, plan.dest, r, None, None)?;
            return Ok(1);
        }
        let g = GuestBits { mem, base: bits, len: layout.size() };
        let f = |gdi: &Gdi, px: &Pixel, area: Rect| {
            gdi.gather_source(r, &plan, &Source { layout, pixel: &pixel, bits: &g }, px, area).map(DrawSource::Read)
        };
        // Unreadable bits: nothing drawn, the height answered (run r3,
        // noaccess-stretchdib).
        match self.draw(hdc, mem, frames, plan.dest, r, None, Some(&f)) {
            Ok(()) | Err(err::INVALID_PARAMETER) => Ok(layout.height),
            Err(e) => Err(e),
        }
    }

    /// GetDIBits. With `bits` NULL and biBitCount 0 it describes the bitmap
    /// (SDL's format query: 32 bpp BI_BITFIELDS, then the masks); with
    /// bits it converts scans `start..start+lines` to the requested format
    /// and returns how many (1 when none, run r2 getdibits-10 and -12).
    /// A DIB section of colours read at its own depth keeps its colours and
    /// their numbers (4 bits: native run 52106714478, m11_b_p15_picture; 1
    /// and 8 bits inferred from it). Other 4 and 8 bpp output is not in this
    /// subset (ERROR_NOT_SUPPORTED).
    #[allow(clippy::too_many_arguments)]
    pub fn get_dibits(
        &self,
        mem: &dyn GuestMemory,
        hdc: Handle,
        hbm: Handle,
        start: u32,
        lines: u32,
        bits: u64,
        info_at: u64,
    ) -> Result<u32, Failed> {
        if hdc == 0 || !self.is_dc(hdc) {
            return Err(err::INVALID_PARAMETER);
        }
        let b = self.bitmap(hbm).ok_or(0u32)?;
        let info = GuestPtr::<BitmapInfoHeader>::new(info_at);
        let hsize = mem.read_pod(guest_mem::field!(info, BitmapInfoHeader.size)).map_err(|_| 0u32)?;
        if hsize < BitmapInfoHeader::SIZE as u32 {
            return Err(0);
        }
        let mut head = mem.read_pod(info).map_err(|_| 0u32)?;
        let (bpp, compression) = (head.bit_count, head.compression);
        if bits == 0 {
            if bpp != 0 && (head.width <= 0 || head.height == 0) {
                return Err(err::INVALID_PARAMETER);
            }
            if bpp == 0 {
                // Describe the bitmap.
                let bbpp = b.pixel.bpp();
                // 32 bpp, DDB or DIB section, is described as BI_BITFIELDS
                // (run r3, getdibits-describe-*).
                let comp = if matches!(b.pixel, Pixel::Rgb32 | Pixel::Masks { .. }) { 3 } else { 0 };
                head.width = b.layout.width as i32;
                head.height = b.layout.height as i32;
                head.planes = 1;
                head.bit_count = bbpp as u16;
                head.compression = comp;
                head.size_image = dib_stride(b.layout.width, bbpp).unwrap_or(0) * b.layout.height;
                mem.write_pod(info, &head).map_err(|_| 0u32)?;
                return Ok(1);
            }
            if bpp == 32 && compression == 3 {
                let masks: [u32; 3] = [0xFF0000, 0xFF00, 0xFF];
                mem.write_pod(GuestPtr::new(info_at + u64::from(hsize)), &masks).map_err(|_| 0u32)?;
                return Ok(1);
            }
            return Ok(1);
        }
        let (width, height) = (head.width, head.height);
        if width <= 0 || height == 0 || height == i32::MIN {
            return Err(err::INVALID_PARAMETER);
        }
        let (out_pixel, table): (Pixel, Option<Vec<u32>>) = match (bpp, compression) {
            (1 | 4 | 8, _)
                if b.section.is_some()
                    && let Pixel::Indexed { bpp: own, table } = &b.pixel
                    && u16::from(*own) == bpp =>
            {
                let mut all = table.clone();
                all.resize(1 << bpp, 0);
                (b.pixel.clone(), Some(all))
            }
            (1, _) => (Pixel::Indexed { bpp: 1, table: vec![0, 0xFFFFFF] }, Some(vec![0, 0xFFFFFF])),

            (16, 3) | (32, 3) => {
                let m: [u32; 3] = mem.read_pod(GuestPtr::new(info_at + u64::from(hsize))).map_err(|_| 0u32)?;
                (Pixel::masks(bpp as u8, m), None)
            }
            (16, _) => (Pixel::masks(16, crate::format::MASKS_555), None),
            (24, _) => (Pixel::Rgb24, None),
            (32, _) => (Pixel::Rgb32, None),
            // Windows' colour matching into its default 4 and 8 bpp
            // tables is not the nearest entry (run r2, getdibits-17): not in
            // this subset (D335).
            (4 | 8, _) => return Err(err::NOT_SUPPORTED),
            _ => return Err(err::INVALID_PARAMETER),
        };
        let hh = height.unsigned_abs();
        let stride = dib_stride(width as u32, u32::from(bpp)).ok_or(err::INVALID_PARAMETER)?;
        head.size_image = stride.saturating_mul(hh);
        mem.write_pod(info, &head).map_err(|_| 0u32)?;
        if let Some(t) = table {
            let bytes: Vec<u8> = t.iter().flat_map(|c| c.to_le_bytes()).collect();
            mem.write(info_at + u64::from(hsize), &bytes).map_err(|_| 0u32)?;
        }
        if start >= hh || lines == 0 {
            return Ok(1);
        }
        let n = lines.min(hh - start);
        // The output DIB of `hh` rows lies over the bitmap's top rows; scan
        // s is image row hh-1-s, whatever the requested row order (run r2,
        // getdibits-13 and -15). The buffer holds scans start..start+n.
        let first_row = hh - start - n;
        let out_layout = Layout { width: width as u32, height: n, stride, top_down: height < 0 };
        let plan = Plan::copy(0, 0, width, n as i32, 0, first_row as i32);
        let area = plan.dest;
        let g = self.gather_bitmap(b, mem, &plan, &out_pixel, area).map_err(|_| 0u32)?;
        // Whole rows are written: padding and unused bits are zero (run r1,
        // getdibits-8).
        mem.write(bits, &vec![0u8; out_layout.size() as usize]).map_err(|_| 0u32)?;
        let mut gb = GuestBits { mem, base: bits, len: out_layout.size() };
        let mut s = Surface { layout: out_layout, pixel: &out_pixel, bits: &mut gb };
        blit::apply(&mut s, area, &[area], 0xCC, &Brush::Null, Some(&g)).map_err(|_| 0u32)?;
        Ok(n)
    }
}

/// SetDIBitsToDevice's (and SetDIBits') plan for scans `start..start +
/// lines` of a DIB laid out as `layout`: the plan, the layout of the scans
/// the buffer holds, and how many; `None` when there are none. Only the
/// destination in `to` is planned.
pub(crate) fn dib_scans(
    layout: Layout,
    to: Rect,
    (x, y, w, h): (i32, i32, i32, i32),
    (xs, ys): (i32, i32),
    start: u32,
    lines: u32,
) -> Option<(Plan, Layout, u32)> {
    let full = layout.height;
    if start >= full || lines == 0 {
        return None;
    }
    let n = lines.min(full - start);
    // The buffer holds scans start..start+n, counted from the bottom
    // whatever the row order (run r3, setdibits-td-start): image rows
    // full-start-n .. full-start, a DIB of n rows.
    let part = Layout { height: n, ..layout };
    let shift = (full - n - start) as i32;
    // Source y counts from the bottom of the DIB (run r1, setdibits-4).
    let top = (full as i32).saturating_sub(ys).saturating_sub(h);
    let mut plan = Plan::copy_in(&Reach { to, ..Reach::ALL }, (x, y, w, h), (xs, top));
    for v in plan.rows.coords_mut() {
        *v = v.saturating_sub(shift);
    }
    Some((plan, part, n))
}

fn ddb_pixel(bpp: u32) -> Pixel {
    match bpp {
        1 => Pixel::Mono,
        4 => Pixel::Indexed { bpp: 4, table: VGA_PALETTE.to_vec() },
        8 => {
            let mut t = vec![0u32; 256];
            t[..10].copy_from_slice(&DEFAULT_PALETTE[..10]);
            t[246..].copy_from_slice(&DEFAULT_PALETTE[10..]);
            Pixel::Indexed { bpp: 8, table: t }
        }
        16 => Pixel::masks(16, crate::format::MASKS_555),
        24 => Pixel::Rgb24,
        _ => Pixel::Rgb32,
    }
}

/// GetObject of a bitmap: BITMAP (32 bytes) or DIBSECTION (104) for a
/// section and a large enough buffer; a smaller buffer gets 0, a NULL
/// buffer the BITMAP size (run r1, *-sizes).
fn bitmap_object(b: &Bitmap, cb: u32) -> (u32, Vec<u8>) {
    let bpp = b.pixel.bpp();
    let wb = match &b.section {
        Some(_) => b.layout.stride,
        None => ddb_stride(b.layout.width, bpp).unwrap_or(0),
    };
    let bm = NtBitmap {
        width: b.layout.width as i32,
        height: b.layout.height as i32,
        width_bytes: wb as i32,
        planes: 1,
        bits_pixel: bpp as u16,
        bits: match b.store {
            Store::Guest { base, .. } => base,
            _ => 0,
        },
        ..NtBitmap::default()
    };
    let (bm_size, ds_size) = (NtBitmap::SIZE as u32, DibSection::SIZE as u32);
    if cb == 0 {
        return (bm_size, Vec::new());
    }
    if cb < bm_size {
        return (0, Vec::new());
    }
    match &b.section {
        // dshSection and dsOffset: CreateDIBSection's (Learn), 0 without
        // a file mapping.
        Some(s) if cb >= ds_size => {
            let ds = DibSection {
                bm,
                bmih: s.header,
                bitfields: s.masks,
                section: s.file.0,
                offset: s.file.1,
                ..DibSection::default()
            };
            (ds_size, guest_mem::to_bytes(&ds))
        }
        _ => (bm_size, guest_mem::to_bytes(&bm)),
    }
}

pub mod areas;
pub mod bits;
pub mod dc;
pub mod ext;
pub mod meta;
pub mod path;
pub mod shapes;
pub mod text;

#[cfg(test)]
mod p10_tests;
#[cfg(test)]
mod tests;
