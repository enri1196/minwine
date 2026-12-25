//! Fonts and text output (M9 Task 26, D385) behind the private window
//! bridge: font objects and the DC's text state are `gdi`'s; the process's
//! font engine (`crates/text`) realizes a DC's LOGFONT on the system's
//! fonts, measures and renders. The engine is never locked with `gdi`.

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::blit::Coverage;
use gdi::objects::text::state;
use gdi::rect::Rect;
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::LogFontW;
use nt_types::window::{gdi_ext, gdi_text as sel};
use text::{LogFont, Mask};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_HANDLE: u32 = 6;
const INVALID_PARAMETER: u32 = 87;
const NOT_SUPPORTED: u32 = 50;
const ETO_OPAQUE: u64 = 2;
const ETO_CLIPPED: u64 = 4;
const ETO_GLYPH_INDEX: u64 = 0x10;
/// TA_UPDATECP, the horizontal (TA_RIGHT, TA_CENTER) and vertical
/// (TA_BOTTOM, TA_BASELINE) alignment bits.
const TA_UPDATECP: u32 = 1;
const TA_HORIZONTAL: u32 = 6;
const TA_VERTICAL: u32 = 24;
/// The longest string measured or drawn at once.
const MAX_UNITS: usize = 1 << 16;
/// The largest font file AddFontResourceExW takes (larger: 0 fonts added).
pub(crate) const MAX_FONT_FILE: u64 = 256 << 20;
pub(crate) const FR_NOT_ENUM: u64 = 0x20;
const GGI_MARK_NONEXISTING_GLYPHS: u64 = 1;
const GDI_ERROR: u64 = 0xFFFF_FFFF;

/// Text drawn: where its cell is and what it covers.
pub(crate) struct Drawn {
    pub cov: Mask,
    pub cell: Rect,
}

impl<H: Host> Runtime<H> {
    /// A LOGFONTW realized on the system's fonts; with no font installed,
    /// the restriction `no-fonts` and ERROR_NOT_SUPPORTED.
    pub(crate) fn realize(&self, lf: &LogFontW) -> std::result::Result<text::Font, u32> {
        let f = lock(&self.fonts).realize(&LogFont::from(lf));
        f.ok_or_else(|| {
            self.restriction("no-fonts", "absent", "no font is installed: text is measured as empty and not drawn");
            NOT_SUPPORTED
        })
    }

    pub(crate) fn dc_font(&self, hdc: u64) -> std::result::Result<text::Font, u32> {
        let lf = lock(&self.gdi).dc_logfont(hdc)?;
        self.realize(&lf)
    }

    pub(crate) fn read_units(&self, at: u64, count: u64) -> std::result::Result<Vec<u16>, u32> {
        let n = count as usize;
        if n > MAX_UNITS {
            return Err(INVALID_PARAMETER);
        }
        if n == 0 {
            return Ok(Vec::new());
        }
        let b = self.mem.read_vec(at, 2 * n).map_err(|_| BAD_POINTER)?;
        Ok(b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
    }

    fn write_i32s(&self, at: u64, v: &[i32]) -> std::result::Result<(), u32> {
        let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)
    }

    /// `units` laid out from its cell's top-left: by the font, or one unit
    /// at a time at the advances `dx` gives (ExtTextOut's lpDx).
    fn render(&self, f: &text::Font, units: &[u16], dx: Option<&[i32]>) -> (i32, Mask) {
        let mut e = lock(&self.fonts);
        let Some(dx) = dx else {
            let (l, m) = e.render(f, units);
            return (l.width, m);
        };
        let mut mask = Mask::default();
        let mut pen = 0;
        let mut i = 0;
        while i < units.len() {
            // A surrogate pair is drawn together, at the first unit's place.
            let n = if (0xD800..0xDC00).contains(&units[i]) && i + 1 < units.len() { 2 } else { 1 };
            let (_, m) = e.render(f, &units[i..i + n]);
            mask.merge(&m, pen, 0);
            for k in 0..n {
                pen += dx.get(i + k).copied().unwrap_or(0);
            }
            i += n;
        }
        (pen, mask)
    }

    /// Lay `units` out in `hdc`'s font at (`x`, `y`) of the device by the
    /// DC's text alignment. The font's height and `dx` are logical: on a
    /// DC whose units are not pixels the font is realized as many times as
    /// high as a unit is, and what it draws is stretched when a unit is
    /// longer along the other axis (D1200).
    pub(crate) fn place_text(
        &self,
        hdc: u64,
        x: i32,
        y: i32,
        units: &[u16],
        dx: Option<&[i32]>,
    ) -> std::result::Result<Drawn, u32> {
        let align = lock(&self.gdi).text_state(hdc, state::TEXT_ALIGN, None)?;
        let (sx, sy) = lock(&self.gdi).dc_scales(hdc)?;
        let mut f = self.dc_font(hdc)?;
        let (width, cov) = if (sx, sy) == (1.0, 1.0) {
            self.render(&f, units, dx)
        } else {
            let mut lf = lock(&self.gdi).dc_logfont(hdc)?;
            let height = if lf.height == 0 { f.metrics.height } else { lf.height };
            let scaled = gdi::xform::round(f64::from(height) * sy);
            lf.height = if scaled == 0 { height.signum() } else { scaled };
            f = self.realize(&lf)?;
            let dx: Option<Vec<i32>> = dx.map(|dx| {
                let at = |sum: i64| gdi::xform::round(sum as f64 * sy);
                let mut sum = 0i64;
                dx.iter()
                    .map(|&d| {
                        let from = at(sum);
                        sum += i64::from(d);
                        at(sum) - from
                    })
                    .collect()
            });
            let (width, cov) = self.render(&f, units, dx.as_deref());
            if sx == sy { (width, cov) } else { (gdi::xform::round(f64::from(width) * sx / sy), cov.stretch(sx / sy)) }
        };
        let m = f.metrics;
        let left = match align & TA_HORIZONTAL {
            2 => x - width,
            6 => x - width / 2,
            _ => x,
        };
        let top = match align & TA_VERTICAL {
            8 => y - m.height,
            24 => y - m.ascent,
            _ => y,
        };
        if align & TA_UPDATECP != 0 {
            self.restriction("text-updatecp", "absent", "TA_UPDATECP is ignored: text is drawn at the given point");
        }
        Ok(Drawn { cov, cell: Rect::new(left, top, left + width, top + m.height) })
    }

    /// Draw `units` in `font`, not the DC's own, with the cell's top left at
    /// (`x`, `y`) of the device and inside `clip`: the parts of a window that
    /// the system draws, whose font the program never selected.
    pub(crate) fn draw_label(
        &self,
        hdc: u64,
        font: &text::Font,
        (x, y): (i32, i32),
        clip: Rect,
        units: &[u16],
    ) -> std::result::Result<(), u32> {
        let (_, cov) = self.render(font, units, None);
        let cov =
            Coverage { left: x + cov.left, top: y + cov.top, width: cov.width, height: cov.height, alpha: &cov.alpha };
        let f = self.rt_frames();
        lock(&self.gdi).draw_text(hdc, &*self.mem, &f, &cov, None, Some(clip))?;
        Ok(())
    }

    /// ExtTextOutW: the rectangle filled under ETO_OPAQUE, the cell's
    /// background under OPAQUE mode, the glyphs in the text colour, all
    /// within the rectangle under ETO_CLIPPED.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ext_text_out(
        &self,
        hdc: u64,
        x: i32,
        y: i32,
        options: u64,
        rect: Option<Rect>,
        units: &[u16],
        dx: Option<&[i32]>,
    ) -> R {
        let Some(in_path) = lock(&self.gdi).in_path(hdc) else { return Err(INVALID_HANDLE) };
        if options & ETO_GLYPH_INDEX != 0 {
            return Err(NOT_SUPPORTED);
        }
        if in_path {
            self.restriction(
                "gdi-text-path",
                "absent",
                "text drawn between BeginPath and EndPath: its outlines are not recorded and the call fails",
            );
            return Err(NOT_SUPPORTED);
        }
        // The point and the rectangle are logical (D438).
        let (x, y) = lock(&self.gdi).to_device(hdc, x, y)?;
        let rect = match rect {
            Some(r) => Some(lock(&self.gdi).rect_to_device(hdc, r)?),
            None => None,
        };
        let clip = rect.filter(|_| options & ETO_CLIPPED != 0);
        let f = self.rt_frames();
        let mem = &*self.mem;
        let empty = Coverage { left: 0, top: 0, width: 0, height: 0, alpha: &[] };
        if let Some(r) = rect.filter(|_| options & ETO_OPAQUE != 0) {
            lock(&self.gdi).draw_text(hdc, mem, &f, &empty, Some(r), clip)?;
        }
        if units.is_empty() {
            return Ok(1);
        }
        let d = self.place_text(hdc, x, y, units, dx)?;
        let mut g = lock(&self.gdi);
        let opaque = (g.text_state(hdc, state::BK_MODE, None)? == 2).then_some(d.cell);
        let cov = Coverage {
            left: d.cell.left + d.cov.left,
            top: d.cell.top + d.cov.top,
            width: d.cov.width,
            height: d.cov.height,
            alpha: &d.cov.alpha,
        };
        g.draw_text(hdc, mem, &f, &cov, opaque, clip)?;
        Ok(1)
    }

    pub(crate) fn text_op(&self, a: [u64; 12]) -> R {
        let hdc = a[1];
        if a[0] >= gdi_ext::text::CHAR_WIDTHS {
            return self.text_ext_op(a);
        }
        match a[0] {
            sel::CREATE_FONT => {
                let lf = self.mem.read_pod(GuestPtr::<LogFontW>::new(a[1])).map_err(|_| BAD_POINTER)?;
                lock(&self.gdi).create_font(&lf)
            }
            sel::STATE => {
                let set = (a[3] != 0).then_some(a[4] as u32);
                Ok(u64::from(lock(&self.gdi).text_state(hdc, a[2] as u32, set)?))
            }
            sel::METRICS => {
                if !lock(&self.gdi).is_dc(hdc) {
                    return Err(INVALID_HANDLE);
                }
                let m = self.dc_font(hdc)?.metrics;
                let b: Vec<u8> = if a[3] != 0 { m.to_a().to_vec() } else { m.to_w().to_vec() };
                self.mem.write(a[2], &b).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            sel::EXTENT => {
                if !lock(&self.gdi).is_dc(hdc) {
                    return Err(INVALID_HANDLE);
                }
                let units = self.read_units(a[2], a[3])?;
                let f = self.dc_font(hdc)?;
                let l = lock(&self.fonts).layout(&f, &units);
                let (max, fit, dx, size) = (a[4] as i64 as i32, a[5], a[6], a[7]);
                if fit != 0 && max >= 0 {
                    let n = l.extents.iter().take_while(|&&e| e <= max).count() as i32;
                    self.write_i32s(fit, &[n])?;
                }
                if dx != 0 && !l.extents.is_empty() {
                    self.write_i32s(dx, &l.extents)?;
                }
                if size != 0 {
                    self.write_i32s(size, &[l.width, f.metrics.height])?;
                }
                Ok(1)
            }
            sel::OUT => {
                let (x, y, options) = (a[2] as i64 as i32, a[3] as i64 as i32, a[4]);
                let rect = if a[5] != 0 {
                    let b = self.mem.read_vec(a[5], 16).map_err(|_| BAD_POINTER)?;
                    Some(Rect::from_bytes(b.as_slice().try_into().expect("16")))
                } else {
                    None
                };
                let units = self.read_units(a[6], a[7])?;
                let dx = if a[8] != 0 && !units.is_empty() {
                    let b = self.mem.read_vec(a[8], 4 * units.len()).map_err(|_| BAD_POINTER)?;
                    Some(b.as_chunks::<4>().0.iter().map(|&c| i32::from_le_bytes(c)).collect::<Vec<_>>())
                } else {
                    None
                };
                self.ext_text_out(hdc, x, y, options, rect, &units, dx.as_deref())
            }
            sel::ENUM => self.enum_fonts(a[1], a[2], a[3], (a[4] != 0).then_some(a[5] as u8)),
            sel::ADD_FONT => {
                if a[2] == 0 || a[2] > MAX_FONT_FILE {
                    return Ok(0);
                }
                let data = self.mem.read_vec(a[1], a[2] as usize).map_err(|_| BAD_POINTER)?;
                Ok(lock(&self.fonts).add_font(data, a[3] & FR_NOT_ENUM != 0) as u64)
            }
            sel::GLYPH_INDICES => {
                if !lock(&self.gdi).is_dc(hdc) {
                    return Err(INVALID_HANDLE);
                }
                let units = self.read_units(a[2], a[3])?;
                let f = self.dc_font(hdc)?;
                let Some(g) = lock(&self.fonts).glyph_indices(&f, &units, a[5] & GGI_MARK_NONEXISTING_GLYPHS != 0)
                else {
                    return Ok(GDI_ERROR);
                };
                let b: Vec<u8> = g.iter().flat_map(|v| v.to_le_bytes()).collect();
                self.mem.write(a[4], &b).map_err(|_| BAD_POINTER)?;
                Ok(g.len() as u64)
            }
            sel::GLYPH_OUTLINE => self.glyph_outline(a),
            sel::OUTLINE_METRICS => {
                if !lock(&self.gdi).is_dc(hdc) {
                    return Err(INVALID_HANDLE);
                }
                let f = self.dc_font(hdc)?;
                let Some(b) = lock(&self.fonts).outline_metrics(&f) else {
                    return Ok(0);
                };
                if a[3] == 0 {
                    return Ok(b.len() as u64);
                }
                // A smaller buffer gets the first bytes (Wine 11.22's answer).
                let n = b.len().min(a[2] as usize);
                self.mem.write(a[3], &b[..n]).map_err(|_| BAD_POINTER)?;
                Ok(n as u64)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// GetGlyphOutlineW (D439): GLYPHMETRICS written when `metrics*` is not
    /// NULL; for GGO_METRICS the value 1; for a buffer format the size
    /// needed with a NULL buffer or a zero size, else the bytes written.
    /// GDI_ERROR (no error code, as Wine 11.22) for an unknown format, a
    /// glyph index past the face's glyphs, a face without outlines, a
    /// buffer too small, or a buffer for a glyph with no bits.
    fn glyph_outline(&self, a: [u64; 12]) -> R {
        let (hdc, code, format, gm, size, buf) = (a[1], a[2] as u32, a[3] as u32, a[4], a[5], a[6]);
        if !lock(&self.gdi).is_dc(hdc) {
            return Err(INVALID_HANDLE);
        }
        let Some(req) = text::GlyphRequest::from_ggo(format) else {
            return Ok(GDI_ERROR);
        };
        let m = text::Mat2::from_fixed([a[7] as i32, a[8] as i32, a[9] as i32, a[10] as i32]);
        let f = self.dc_font(hdc)?;
        let Some(g) = lock(&self.fonts).glyph(&f, code, req, m) else {
            return Ok(GDI_ERROR);
        };
        if gm != 0 {
            self.mem.write(gm, &g.metrics.to_bytes()).map_err(|_| BAD_POINTER)?;
        }
        if req.format == text::GlyphFormat::Metrics {
            return Ok(1);
        }
        let need = g.data.len() as u64;
        if buf == 0 || size == 0 {
            return Ok(need);
        }
        if need == 0 || size < need {
            return Ok(GDI_ERROR);
        }
        self.mem.write(buf, &g.data).map_err(|_| BAD_POINTER)?;
        Ok(need)
    }

    /// EnumFontFamiliesW's records (`charset` `None`) or ExW's, as many as
    /// fit in `cap`; the number of fonts. An empty face name is the same as
    /// NULL (all families).
    fn enum_fonts(&self, face_at: u64, out: u64, cap: u64, charset: Option<u8>) -> R {
        let face = if face_at == 0 {
            None
        } else {
            let mut units = Vec::new();
            for i in 0..32u64 {
                let b = self.mem.read_vec(face_at + 2 * i, 2).map_err(|_| BAD_POINTER)?;
                match u16::from_le_bytes([b[0], b[1]]) {
                    0 => break,
                    c => units.push(c),
                }
            }
            (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
        };
        let fonts = lock(&self.fonts).enumerate(face.as_deref(), charset);
        let size = sel::ENUM_RECORD as usize;
        for (i, f) in fonts.iter().take(cap as usize).enumerate() {
            let mut b = Vec::with_capacity(size);
            b.extend_from_slice(&f.logfont_w());
            b.extend_from_slice(&f.metrics_w());
            self.mem.write(out + (i * size) as u64, &b).map_err(|_| BAD_POINTER)?;
        }
        Ok(fonts.len() as u64)
    }
}
