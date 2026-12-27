//! The rest of gdi32's DC functions behind the window bridge (P10, D1310):
//! transforms, regions and clipping, paths and curves, a DC's further values,
//! palettes, bitmap bits and dimensions, DIB pattern brushes, parallelogram
//! blits, the fonts a process adds and what their files hold, and the widths
//! and kerning of a DC's font.
//! The logic is the `gdi` crate's; this reads and writes the guest's
//! structures.

use crate::text::{FR_NOT_ENUM, MAX_FONT_FILE, no_dc_for_widths};
use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::objects::err;
use gdi::objects::meta::{COLOR_SPACE_SIZE, ColorSpaceBytes};
use gdi::rect::Rect;
use gdi::xform::Matrix;
use guest_mem::{GuestMemoryExt, GuestPtr, Plain};
use nt_types::abi::{self, Abc, AbcFloat, ColorAdjustment, GlyphSetHead, KerningPair, RgnDataHeader, XForm};
use nt_types::window::{PatternHead, gdi_dc, gdi_ext as sel};

type R = std::result::Result<u64, u32>;
type Res<T> = std::result::Result<T, u32>;

const OK: u64 = gdi_dc::OK;
/// The most polygons, points or rectangles taken at once.
const MAX_ITEMS: u64 = 1 << 20;
/// The most bytes SetBitmapBits takes at once.
const MAX_BITS: u32 = 1 << 30;

fn i(v: u64) -> i32 {
    v as i32
}

impl<H: Host> Runtime<H> {
    fn ext_vec(&self, at: u64, size: u64) -> Res<Vec<u8>> {
        if size == 0 {
            return Ok(Vec::new());
        }
        self.mem.read_vec(at, size as usize).map_err(|_| err::NOACCESS)
    }

    fn ext_write(&self, at: u64, b: &[u8]) -> Res<()> {
        if b.is_empty() {
            return Ok(());
        }
        self.mem.write(at, b).map_err(|_| err::NOACCESS)
    }

    /// The polygons of `n` counts at `counts`, their points one after
    /// another at `points`. A count below `least` is
    /// ERROR_INVALID_PARAMETER.
    fn read_polygons(&self, points: u64, counts: u64, n: u64, least: i32) -> Res<Vec<Vec<(i32, i32)>>> {
        let n = u64::from(n as u32);
        if n == 0 || n > MAX_ITEMS {
            return Err(err::INVALID_PARAMETER);
        }
        let b = self.ext_vec(counts, 4 * n)?;
        let mut counts = Vec::with_capacity(n as usize);
        let mut total = 0u64;
        for c in b.as_chunks::<4>().0 {
            let c = i32::from_le_bytes(*c);
            if c < least {
                return Err(err::INVALID_PARAMETER);
            }
            total += c as u64;
            counts.push(c as usize);
        }
        // `read_points` refuses more than it takes at once.
        let pts = self.read_points(points, total)?;
        let mut rest = &pts[..];
        Ok(counts
            .into_iter()
            .map(|c| {
                let (a, b) = rest.split_at(c);
                rest = b;
                a.to_vec()
            })
            .collect())
    }

    fn ext_xform(&self, at: u64) -> Res<Matrix> {
        let x = self.mem.read_pod(GuestPtr::<XForm>::new(at)).map_err(|_| err::NOACCESS)?;
        Ok(Matrix::from_floats([x.m11, x.m12, x.m21, x.m22, x.dx, x.dy]))
    }

    fn write_xform(&self, at: u64, m: &Matrix) -> Res<()> {
        let [m11, m12, m21, m22, dx, dy] = [m.m11, m.m12, m.m21, m.m22, m.dx, m.dy].map(|v| v as f32);
        self.mem.write_pod(GuestPtr::new(at), &XForm { m11, m12, m21, m22, dx, dy }).map_err(|_| err::NOACCESS)
    }

    /// GetRegionData (Learn): without a buffer the size; a buffer too small,
    /// or one that cannot be written, is 0 with ERROR_INVALID_PARAMETER (run
    /// 51923981536); else the data is written and the bytes used are the value.
    fn region_data(&self, hrgn: u64, size: u32, at: u64) -> R {
        let data = lock(&self.gdi).region_data(hrgn)?;
        if at != 0 {
            if (size as usize) < data.len() {
                return Err(err::INVALID_PARAMETER);
            }
            self.ext_write(at, &data).map_err(|_| err::INVALID_PARAMETER)?;
        }
        Ok(data.len() as u64)
    }

    /// ExtCreateRegion: an RGNDATA of rectangles within `size` bytes. Fewer
    /// than a header's are ERROR_INVALID_PARAMETER; a header of another size
    /// or more rectangles than there are bytes for fail without an error code,
    /// and its type is not looked at (run 51923981536).
    fn ext_region(&self, xform: u64, size: u32, at: u64) -> R {
        let head = RgnDataHeader::SIZE;
        if at == 0 || (size as usize) < head {
            return Err(err::INVALID_PARAMETER);
        }
        let h = self.mem.read_pod(GuestPtr::<RgnDataHeader>::new(at)).map_err(|_| err::NOACCESS)?;
        let bytes = u64::from(h.count) * abi::Rect::SIZE as u64;
        if h.size as usize != head || bytes > u64::from(size) - head as u64 {
            return Err(0);
        }
        // Before the copy is made.
        if u64::from(h.count) > MAX_ITEMS {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let b = self.ext_vec(at + head as u64, bytes)?;
        let rects: Vec<Rect> = b.as_chunks::<16>().0.iter().map(Rect::from_bytes).collect();
        let m = if xform == 0 { None } else { Some(self.ext_xform(xform)?) };
        lock(&self.gdi).ext_create_region(m, &rects)
    }

    /// GetPath: the points and types; -1 with ERROR_INVALID_PARAMETER when
    /// they are more than `count`.
    fn get_path(&self, hdc: u64, points: u64, types: u64, count: i32) -> R {
        let (pts, kinds) = lock(&self.gdi).path_points(hdc)?;
        if count != 0 {
            if count < 0 || (count as usize) < pts.len() {
                return Err(err::INVALID_PARAMETER);
            }
            self.write_points(points, &pts)?;
            self.ext_write(types, &kinds)?;
        }
        Ok(OK | pts.len() as u64)
    }

    fn path_op(&self, hdc: u64, op: u64, mode: i32) -> R {
        use sel::path as p;
        let mem = &*self.mem;
        let f = self.rt_frames();
        let mut g = lock(&self.gdi);
        let done = match op {
            p::BEGIN => g.begin_path(hdc),
            p::END => g.end_path(hdc),
            p::ABORT => g.abort_path(hdc),
            p::CLOSE_FIGURE => g.close_figure(hdc),
            p::FLATTEN => g.flatten_path(hdc),
            p::WIDEN => g.widen_path(hdc),
            p::STROKE => g.draw_closed_path(hdc, mem, &f, true, false),
            p::FILL => g.draw_closed_path(hdc, mem, &f, false, true),
            p::STROKE_AND_FILL => g.draw_closed_path(hdc, mem, &f, true, true),
            p::TO_REGION => return g.path_to_region(hdc),
            p::SELECT_CLIP => g.select_clip_path(hdc, mode),
            _ => Err(err::INVALID_PARAMETER),
        };
        done.map(|()| 1)
    }

    /// GetBoundsRect and SetBoundsRect.
    fn bounds_op(&self, hdc: u64, set: bool, rect: u64, flags: u32) -> R {
        if set {
            let r = match rect {
                0 => None,
                at => Some(Rect::from(self.mem.read_pod(GuestPtr::<abi::Rect>::new(at)).map_err(|_| err::NOACCESS)?)),
            };
            return lock(&self.gdi).set_bounds(hdc, r, flags).map(u64::from);
        }
        let (r, state) = lock(&self.gdi).get_bounds(hdc, flags)?;
        self.ext_write(rect, &r.to_bytes())?;
        Ok(u64::from(state))
    }

    /// SetColorAdjustment keeps the values; stretching in HALFTONE does not
    /// apply them, which a restriction line says.
    fn color_adjust_op(&self, hdc: u64, at: u64, set: bool) -> R {
        if !set {
            let a = lock(&self.gdi).color_adjustment(hdc, None)?;
            self.mem.write_pod(GuestPtr::new(at), &a).map_err(|_| err::NOACCESS)?;
            return Ok(1);
        }
        let a = self.mem.read_pod(GuestPtr::<ColorAdjustment>::new(at)).map_err(|_| err::NOACCESS)?;
        let mut g = lock(&self.gdi);
        let old = g.color_adjustment(hdc, None)?;
        g.color_adjustment(hdc, Some(a))?;
        drop(g);
        if a != old {
            self.restriction(
                "gdi-color-adjustment",
                "absent",
                "SetColorAdjustment asked; the values are kept and reported but HALFTONE stretching does not apply them",
            );
        }
        Ok(1)
    }

    /// The selectors from `LP_TO_DP` on.
    pub(crate) fn gdi_ext_op(&self, a: [u64; 12]) -> R {
        let mem = &*self.mem;
        let h = a[1];
        let rect = |k: usize| Rect::new(i(a[k]), i(a[k + 1]), i(a[k + 2]), i(a[k + 3]));
        match a[0] {
            sel::LP_TO_DP => {
                let pts = self.read_points(a[2], a[3])?;
                let out = lock(&self.gdi).lp_to_dp(h, &pts)?;
                self.write_points(a[2], &out).map(|()| 1)
            }
            sel::MODIFY_WORLD => {
                /// MWT_IDENTITY, which ignores the XFORM.
                const IDENTITY: u32 = 1;
                let mode = a[2] as u32;
                let m = if mode == IDENTITY || a[3] == 0 { None } else { Some(self.ext_xform(a[3])?) };
                lock(&self.gdi).modify_world(h, mode, m).map(|()| 1)
            }
            sel::GET_TRANSFORM => {
                let m = lock(&self.gdi).get_transform(h, a[2])?;
                self.write_xform(a[3], &m).map(|()| 1)
            }
            sel::COMBINE_XFORM => {
                let (x, y) = (self.ext_xform(a[2])?, self.ext_xform(a[3])?);
                self.write_xform(a[1], &x.then(&y)).map(|()| 1)
            }
            sel::POLY_RGN => {
                let polys = self.read_polygons(a[1], a[2], a[3], 0)?;
                lock(&self.gdi).create_poly_rgn(&polys, i(a[4]))
            }
            sel::SET_RECT_RGN => lock(&self.gdi).set_rect_rgn(h, rect(2)).map(|()| 1),
            sel::OFFSET_RGN => lock(&self.gdi).offset_rgn(h, i(a[2]), i(a[3])).map(|k| k as u64),
            // No region is FALSE without an error code (run 51923981536).
            sel::EQUAL_RGN => {
                let g = lock(&self.gdi);
                match (g.region(a[1]), g.region(a[2])) {
                    (Some(x), Some(y)) => Ok(u64::from(x.rects() == y.rects())),
                    _ => Err(0),
                }
            }
            sel::RECT_IN_RGN => {
                let g = lock(&self.gdi);
                let r = g.region(h).ok_or(err::INVALID_HANDLE)?;
                // One without an area is in the region that is around it (run
                // 51923981536).
                let w = rect(2).normalized();
                let over = |p: &Rect| w.left < p.right && w.right > p.left && w.top < p.bottom && w.bottom > p.top;
                Ok(u64::from(r.rects().iter().any(over)))
            }
            sel::RGN_DATA => self.region_data(h, a[2] as u32, a[3]),
            sel::EXT_RGN => self.ext_region(a[1], a[2] as u32, a[3]),
            sel::OFFSET_CLIP => lock(&self.gdi).offset_clip(h, i(a[2]), i(a[3])).map(|k| k as u64),
            sel::RANDOM_RGN => {
                /// GetRandomRgn's SYSRGN.
                const SYSRGN: i32 = 4;
                if i(a[3]) == SYSRGN {
                    let (origin, f, screen) = (self.dc_origin(h)?, self.rt_frames(), self.screen_rect());
                    return lock(&self.gdi).system_region(h, a[2], origin, &f, screen).map(|()| OK | 1);
                }
                lock(&self.gdi).random_region(h, a[2], i(a[3])).map(|some| OK | u64::from(some))
            }
            sel::SET_META => lock(&self.gdi).set_meta(h).map(|k| k as u64),
            sel::NEAREST_COLOR => lock(&self.gdi).nearest_color(h, a[2] as u32).map(|v| OK | u64::from(v)),
            sel::BOUNDS => self.bounds_op(h, a[2] != 0, a[3], a[4] as u32),
            sel::COLOR_ADJUST => self.color_adjust_op(h, a[2], a[3] != 0),
            sel::VALUE if a[2] == sel::VALUE_JUSTIFY && a[3] != 0 => {
                lock(&self.gdi).set_justification(h, i(a[4]), i(a[5])).map(|()| OK | 1)
            }
            sel::VALUE => {
                let set = (a[3] != 0).then_some(a[4] as u32);
                lock(&self.gdi).dc_value(h, a[2], set).map(|v| OK | u64::from(v))
            }
            sel::PATH => self.path_op(h, a[2], i(a[3])),
            sel::GET_PATH => self.get_path(h, a[2], a[3], i(a[4])),
            sel::BEZIER => {
                let pts = self.read_points(a[2], u64::from(a[3] as u32))?;
                let f = self.rt_frames();
                lock(&self.gdi).poly_bezier(h, mem, &f, &pts, a[4] != 0).map(|()| 1)
            }
            sel::POLYLINE_TO => {
                let pts = self.read_points(a[2], u64::from(a[3] as u32))?;
                let f = self.rt_frames();
                lock(&self.gdi).polyline_to(h, mem, &f, &pts).map(|()| 1)
            }
            sel::POLY_DRAW => {
                let n = u64::from(a[4] as u32);
                let pts = self.read_points(a[2], n)?;
                let types = self.ext_vec(a[3], n)?;
                let f = self.rt_frames();
                lock(&self.gdi).poly_draw(h, mem, &f, &pts, &types).map(|()| 1)
            }
            sel::POLY_POLY => {
                let polys = self.read_polygons(a[2], a[3], a[4], 2)?;
                let f = self.rt_frames();
                lock(&self.gdi).poly_poly(h, mem, &f, &polys, a[5] != 0).map(|()| 1)
            }
            sel::ARC_TO => {
                let f = self.rt_frames();
                let (from, to) = ((i(a[6]), i(a[7])), (i(a[8]), i(a[9])));
                lock(&self.gdi).arc_to(h, mem, &f, rect(2), from, to).map(|()| 1)
            }
            sel::ANGLE_ARC => {
                let f = self.rt_frames();
                let (start, sweep) = (f32::from_bits(a[5] as u32), f32::from_bits(a[6] as u32));
                lock(&self.gdi).angle_arc(h, mem, &f, (i(a[2]), i(a[3])), a[4] as u32, start, sweep).map(|()| 1)
            }
            sel::SET_PALETTE => {
                let n = u64::from(a[3] as u32).min(u64::from(u16::MAX));
                let b = self.ext_vec(a[4], 4 * n)?;
                lock(&self.gdi).set_palette(h, a[2] as u32, b.as_chunks::<4>().0, a[5] != 0).map(u64::from)
            }
            sel::RESIZE_PALETTE => lock(&self.gdi).resize_palette(h, a[2] as u32).map(|()| 1),
            sel::NEAREST_INDEX => lock(&self.gdi).nearest_index(h, a[2] as u32).map(|v| OK | u64::from(v)),
            sel::SET_BITMAP_BITS => {
                // Only what the bitmap holds is read.
                let size = {
                    let g = lock(&self.gdi);
                    g.bitmap(h).ok_or(err::INVALID_HANDLE)?;
                    g.bitmap_bits(mem, h, None)?.0
                };
                let b = self.ext_vec(a[3], u64::from((a[2] as u32).min(size).min(MAX_BITS)))?;
                lock(&self.gdi).put_bitmap_bits(mem, h, &b).map(u64::from)
            }
            sel::BITMAP_DIMENSION => {
                let set = (a[2] != 0).then_some((i(a[3]), i(a[4])));
                let old = lock(&self.gdi).bitmap_dimension(h, set)?;
                self.write_dc_point(a[5], old)?;
                Ok(1)
            }
            sel::DIB_PATTERN => {
                let bits = (a[2] != 0).then_some(a[2]);
                lock(&self.gdi).create_dib_brush(mem, a[1], bits, a[3] as u32)
            }
            sel::PLG_BLT => {
                let p = self.read_points(a[2], 3)?;
                let f = self.rt_frames();
                let src = (i(a[4]), i(a[5]), i(a[6]), i(a[7]));
                let mask = (i(a[9]), i(a[10]));
                lock(&self.gdi).plg_blt(mem, &f, h, [p[0], p[1], p[2]], a[3], src, a[8], mask).map(|()| 1)
            }
            sel::META_DC..=sel::DELETE_COLOR_SPACE => self.meta_op(a),
            _ => Err(err::INVALID_PARAMETER),
        }
    }

    /// Metafiles' DCs and handles, pattern brushes' pixels and colour spaces
    /// (P11, D1312).
    fn meta_op(&self, a: [u64; 12]) -> R {
        use sel::meta_file as f;
        let h = a[1];
        match a[0] {
            sel::META_DC => lock(&self.gdi).create_meta_dc(a[1] != 0, self.tid()),
            sel::META_FILE => {
                let enh = a[2] != 0;
                let mut g = lock(&self.gdi);
                match a[1] {
                    f::CREATE => g.create_metafile(enh, a[3]),
                    f::GET => g.metafile(a[3], enh),
                    f::DELETE => g.delete_metafile(a[3], enh),
                    _ => Err(err::INVALID_PARAMETER),
                }
            }
            sel::META_COVER => {
                let pts = self.read_points(a[2], a[3])?;
                let mut g = lock(&self.gdi);
                g.cover_points(h, &pts)?;
                if a[4] == 0 {
                    return Ok(1);
                }
                let r = g.covered(h)?;
                drop(g);
                self.ext_write(a[4], &r.to_bytes())?;
                Ok(if r.is_empty() { 2 } else { 1 })
            }
            sel::BRUSH_PATTERN => {
                let p = lock(&self.gdi).brush_pattern(h)?;
                let size = PatternHead::SIZE + 4 * p.cells.len();
                if a[3] >= size as u64 {
                    let head = PatternHead {
                        width: p.width,
                        height: p.height,
                        mono: u32::from(p.mono),
                        indices: u32::from(p.indices),
                    };
                    let mut b = vec![0u8; PatternHead::SIZE];
                    head.write_to(&mut b);
                    b.extend(p.cells.iter().flat_map(|c| c.to_le_bytes()));
                    self.ext_write(a[2], &b)?;
                }
                Ok(size as u64)
            }
            sel::COLOR_SPACE => {
                let b = self.ext_vec(h, COLOR_SPACE_SIZE as u64)?;
                let b: &ColorSpaceBytes = b.as_slice().try_into().map_err(|_| err::INVALID_PARAMETER)?;
                lock(&self.gdi).create_color_space(b)
            }
            sel::SELECT_COLOR_SPACE => lock(&self.gdi).select_color_space(h, a[2]),
            sel::COLOR_SPACE_DATA => {
                let b = *lock(&self.gdi).color_space(h)?;
                if a[2] == 0 || a[3] < COLOR_SPACE_SIZE as u64 {
                    return Err(err::INVALID_PARAMETER);
                }
                self.ext_write(a[2], &b).map(|()| 1)
            }
            _ => lock(&self.gdi).delete_color_space(h).map(|()| 1),
        }
    }

    /// The DC's realized font; ERROR_INVALID_HANDLE without a DC.
    fn ext_font(&self, hdc: u64) -> Res<text::Font> {
        if !lock(&self.gdi).is_dc(hdc) {
            return Err(err::INVALID_HANDLE);
        }
        self.dc_font(hdc)
    }

    /// GetFontData: without a buffer the bytes from `offset` to the end;
    /// else those copied, as many as fit. A table the face lacks, or an
    /// offset at or past its end (Learn: "greater than or equal to the size
    /// of the table"), fails.
    fn font_data(&self, hdc: u64, table: u32, offset: u32, at: u64, size: u32) -> R {
        let f = self.ext_font(hdc)?;
        let part = lock(&self.fonts).font_data(&f, table, |b| {
            let b = b.get(offset as usize..).filter(|b| !b.is_empty())?;
            Some(if at == 0 || size == 0 {
                (b.len(), Vec::new())
            } else {
                (0, b[..b.len().min(size as usize)].to_vec())
            })
        });
        let (len, b) = part.flatten().ok_or(0u32)?;
        self.ext_write(at, &b)?;
        Ok(OK | len.max(b.len()) as u64)
    }

    /// GetFontUnicodeRanges: the GLYPHSET's size, and the GLYPHSET.
    fn unicode_ranges(&self, hdc: u64, at: u64) -> R {
        let f = self.ext_font(hdc)?;
        let r = lock(&self.fonts).unicode_ranges(&f).ok_or(0u32)?;
        let size = GlyphSetHead::SIZE + 4 * r.runs.len();
        if at != 0 {
            let head = GlyphSetHead {
                size: size as u32,
                // GS_8BIT_INDICES.
                accel: u32::from(r.bytes),
                glyphs: r.characters,
                ranges: r.runs.len() as u32,
            };
            let mut b = vec![0u8; GlyphSetHead::SIZE];
            head.write_to(&mut b);
            b.extend(r.runs.iter().flat_map(|(first, n)| [first.to_le_bytes(), n.to_le_bytes()]).flatten());
            self.ext_write(at, &b)?;
        }
        Ok(size as u64)
    }

    /// GetTextFaceW: without a buffer the units there are, the NUL too;
    /// else those copied, the last of them a NUL.
    fn text_face(&self, hdc: u64, at: u64, capacity: i32) -> R {
        let mut name: Vec<u16> = self.ext_font(hdc)?.family.encode_utf16().chain([0]).collect();
        if at != 0 {
            if capacity <= 0 {
                return Err(err::INVALID_PARAMETER);
            }
            name.truncate(capacity as usize);
            *name.last_mut().expect("one unit") = 0;
            let b: Vec<u8> = name.iter().flat_map(|c| c.to_le_bytes()).collect();
            self.ext_write(at, &b)?;
        }
        Ok(name.len() as u64)
    }

    /// The character and ABC width functions: `[first, count, codes*, out*,
    /// kind]`. A character the font lacks is as wide as the default
    /// character (Learn, GetCharWidth32). The DC's spacing is not part of a
    /// width. A face without outlines has no ABC widths (Learn: only TrueType
    /// fonts have them), but GetCharABCWidthsFloat works for any font (Learn):
    /// there the whole advance is B. Native run 51923981536 (D1404): the
    /// values are those of the glyph that is drawn, GetCharWidthFloat's a
    /// sixteenth of the advance; the ABC functions take numbers past 0xFFFF,
    /// here (inferred) their low 16 bits.
    fn char_widths(&self, hdc: u64, [first, count, codes, out, kind]: [u64; 5]) -> R {
        use sel::text as t;
        let units = if codes != 0 {
            self.read_units(codes, count)?
        } else {
            let past = first.saturating_add(count) > 0x1_0000;
            if count > 0x1_0000 || past && kind & t::WIDTH_ABC == 0 {
                return Err(err::INVALID_PARAMETER);
            }
            (first..first + count).map(|c| c as u16).collect()
        };
        let f = self.device_font(hdc).map_err(no_dc_for_widths)?;
        let mut e = lock(&self.fonts);
        let glyphs = if kind & t::WIDTH_GLYPHS != 0 {
            units
        } else {
            e.glyph_indices(&f.font, &units, false).ok_or(err::NOT_SUPPORTED)?
        };
        let m = e.metrics(&f.font, &glyphs).ok_or(err::NOT_SUPPORTED)?;
        let float = |v: i64| f.logical(v as f64) as f32;
        let b: Vec<u8> = match (kind & t::WIDTH_ABC != 0, kind & t::WIDTH_FLOAT != 0) {
            (false, false) => m.iter().flat_map(|m| f.units(m.advance).to_le_bytes()).collect(),
            (false, true) => m.iter().flat_map(|m| (float(m.advance.into()) / 16.0).to_le_bytes()).collect(),
            (true, float_abc) => {
                let boxes = match e.black_boxes(&f.font, &glyphs) {
                    Some(b) => b,
                    None if float_abc => m.iter().map(|m| (0, m.advance)).collect(),
                    None => return Err(err::NOT_SUPPORTED),
                };
                let mut b = Vec::new();
                for (m, (left, width)) in m.iter().zip(boxes) {
                    if float_abc {
                        let c = i64::from(m.advance) - i64::from(left) - i64::from(width);
                        let abc = AbcFloat { a: float(left.into()), b: float(width.into()), c: float(c) };
                        let mut one = [0u8; AbcFloat::SIZE];
                        abc.write_to(&mut one);
                        b.extend(one);
                    } else {
                        let (a, width) = (f.units(left), f.units(width));
                        let abc =
                            Abc { a, b: width as u32, c: f.units(m.advance).saturating_sub(a).saturating_sub(width) };
                        let mut one = [0u8; Abc::SIZE];
                        abc.write_to(&mut one);
                        b.extend(one);
                    }
                }
                b
            }
        };
        drop(e);
        self.ext_write(out, &b)?;
        Ok(1)
    }

    /// GetKerningPairsW: without a buffer how many pairs there are; else those
    /// copied, the first ones when it has not room for all (native run
    /// 51923981536, D1404: Learn has an error); no room at all is an error.
    fn kerning_pairs(&self, hdc: u64, count: u32, at: u64) -> R {
        let f = self.device_font(hdc)?;
        let mut pairs = lock(&self.fonts).kerning(&f.font);
        if at != 0 {
            if count == 0 {
                return Err(err::INVALID_PARAMETER);
            }
            pairs.truncate(count as usize);
            let mut b = vec![0u8; KerningPair::SIZE * pairs.len()];
            for (c, p) in b.as_chunks_mut::<{ KerningPair::SIZE }>().0.iter_mut().zip(&pairs) {
                let amount = f.rounded(p.amount);
                KerningPair { first: p.first, second: p.second, amount }.write_to(c);
            }
            self.ext_write(at, &b)?;
        }
        Ok(pairs.len() as u64)
    }

    fn font_file(&self, at: u64, size: u64) -> Res<Option<Vec<u8>>> {
        if size == 0 || size > MAX_FONT_FILE {
            return Ok(None);
        }
        self.ext_vec(at, size).map(Some)
    }

    /// GDI_TEXT's selectors from `CHAR_WIDTHS` on.
    pub(crate) fn text_ext_op(&self, a: [u64; 12]) -> R {
        use sel::text as t;
        let hdc = a[1];
        match a[0] {
            t::CHAR_WIDTHS => self.char_widths(hdc, [a[2], a[3], a[4], a[5], a[6]]),
            t::KERNING => self.kerning_pairs(hdc, a[2] as u32, a[3]),
            t::EXTENT_GLYPHS => {
                let glyphs = self.read_units(a[2], a[3])?;
                let f = self.device_font(hdc)?;
                let l = lock(&self.fonts).glyph_layout(&f.font, &glyphs).ok_or(err::NOT_SUPPORTED)?;
                self.write_extents(&f, &l, [a[4], a[5], a[6], a[7]])
            }
            t::WIDTH_INFO => {
                let f = self.device_font(hdc)?;
                let info = lock(&self.fonts).width_info(&f.font).ok_or(err::NOT_SUPPORTED)?;
                self.write_i32s(a[2], &info.map(|v| f.units(v))).map(|()| 1)
            }
            t::FONT_DATA => self.font_data(hdc, a[2] as u32, a[3] as u32, a[4], a[5] as u32),
            t::UNICODE_RANGES => self.unicode_ranges(hdc, a[2]),
            t::FACE => self.text_face(hdc, a[2], i(a[3])),
            t::CHARSET => {
                let f = self.ext_font(hdc)?;
                if a[2] != 0 {
                    let s = lock(&self.fonts).signature(&f).ok_or(0u32)?;
                    let b: Vec<u8> = s.iter().flat_map(|v| v.to_le_bytes()).collect();
                    self.ext_write(a[2], &b)?;
                }
                Ok(OK | u64::from(f.metrics.charset))
            }
            t::ADD_MEMORY => {
                let Some(data) = self.font_file(a[1], u64::from(a[2] as u32))? else { return Err(0) };
                let (handle, n) = lock(&self.fonts).add_memory(data).ok_or(0u32)?;
                if a[3] != 0
                    && let Err(e) = self.ext_write(a[3], &(n as u32).to_le_bytes())
                {
                    // Without its handle nobody could remove it.
                    lock(&self.fonts).remove_memory(handle);
                    return Err(e);
                }
                Ok(u64::from(handle))
            }
            t::REMOVE_MEMORY => {
                let handle = u32::try_from(a[1]).unwrap_or(0);
                Ok(u64::from(lock(&self.fonts).remove_memory(handle)))
            }
            t::ADD_FILE => {
                let name = String::from_utf16_lossy(&self.read_units(a[1], a[2])?);
                let Some(data) = self.font_file(a[4], a[5])? else { return Ok(0) };
                let hide = a[3] & FR_NOT_ENUM != 0;
                Ok(lock(&self.fonts).add_file(&name, a[3] as u32, data, hide) as u64)
            }
            t::REMOVE_FILE => {
                let name = String::from_utf16_lossy(&self.read_units(a[1], a[2])?);
                Ok(u64::from(lock(&self.fonts).remove_file(&name, a[3] as u32)))
            }
            _ => Err(err::INVALID_PARAMETER),
        }
    }
}
