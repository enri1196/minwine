//! Fonts and text output (M9 Task 26, D385) behind the private window
//! bridge: font objects and the DC's text state are `gdi`'s; the process's
//! font engine (`crates/text`) realizes a DC's LOGFONT on the system's
//! fonts, measures and renders. The engine is never locked with `gdi`.

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::blit::Coverage;
use gdi::objects::dc::point;
use gdi::objects::path::Path;
use gdi::objects::text::state;
use gdi::rect::Rect;
use gdi::xform::round;
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::LogFontW;
use nt_types::window::{gdi_ext, gdi_text as sel};
use text::{Curve, Figure, Layout, LogFont, MAX_PEN, Mask, Outline, TextMetrics};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_HANDLE: u32 = 6;
const INVALID_PARAMETER: u32 = 87;
const NOT_SUPPORTED: u32 = 50;
const NOT_ENOUGH_MEMORY: u32 = 8;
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
/// The most of a title that is drawn.
const MAX_TITLE: usize = 512;
/// The largest font file AddFontResourceExW takes (larger: 0 fonts added).
pub(crate) const MAX_FONT_FILE: u64 = 256 << 20;
pub(crate) const FR_NOT_ENUM: u64 = 0x20;
const GGI_MARK_NONEXISTING_GLYPHS: u64 = 1;
const GDI_ERROR: u64 = 0xFFFF_FFFF;

/// Text drawn: where its cell is and what it covers.
pub(crate) struct Drawn {
    pub cov: Mask,
    pub cell: Rect,
    /// Its advance in logical units.
    pub advance: i32,
}

/// A DC's font as its text is measured and drawn. The font's height, the
/// DC's spacing and lpDx are logical: on a DC whose units are not pixels the
/// font is realized as many times as high as a unit is (D1200).
pub(crate) struct DeviceFont {
    pub font: text::Font,
    /// The cell's height in logical units.
    pub height: i32,
    /// The font's pixels in a logical unit along the text.
    scale: f64,
    /// How much wider the text is on the device than the font makes it, on
    /// a DC in GM_ADVANCED whose units are longer along one axis.
    stretch: f64,
}

/// `v` rounded, halves upwards (native run 51923981536, D1404): what a division
/// makes a hair less than a half is one.
fn halves_up(v: f64) -> i32 {
    const HAIR: f64 = 1e-6;
    round((v + 0.5 + HAIR).floor())
}

impl DeviceFont {
    fn pixels(&self, logical: i64) -> i32 {
        round(logical as f64 * self.scale)
    }

    pub fn logical(&self, pixels: f64) -> f64 {
        pixels / self.scale
    }

    /// `pixels` in logical units, rounded.
    pub fn units(&self, pixels: i32) -> i32 {
        self.rounded(f64::from(pixels))
    }

    /// `pixels` in logical units, rounded.
    pub fn rounded(&self, pixels: f64) -> i32 {
        halves_up(self.logical(pixels))
    }

    /// `pixels` along the text on the device.
    fn wide(&self, pixels: i32) -> i32 {
        round(f64::from(pixels) * self.stretch)
    }

    /// lpDx's advances in the font's pixels, each from where the one before
    /// ends once rounded.
    fn advances(&self, dx: &[i32]) -> Vec<i32> {
        let mut sum = 0i64;
        let one = |&d: &i32| {
            let from = self.pixels(sum);
            sum += i64::from(d);
            self.pixels(sum).saturating_sub(from)
        };
        dx.iter().map(one).collect()
    }
}

/// The pieces that are drawn one by one at lpDx's advances, as (first unit,
/// units, pen): a surrogate pair is drawn together, at its first unit's
/// place. And where the pen ends. SetTextCharacterExtra's `extra` adds to each
/// advance, whatever that makes of it (native run 51923981536, D1404).
fn pieces(units: &[u16], dx: &[i32], extra: i32) -> (Vec<(usize, usize, i32)>, i32) {
    let (mut out, mut pen, mut i) = (Vec::new(), 0i32, 0);
    while i < units.len() {
        let n = if (0xD800..0xDC00).contains(&units[i]) && i + 1 < units.len() { 2 } else { 1 };
        out.push((i, n, pen));
        let after = |pen: i32, &d: &i32| pen.saturating_add(d.saturating_add(extra)).clamp(-MAX_PEN, MAX_PEN);
        pen = dx.iter().skip(i).take(n).fold(pen, after);
        i += n;
    }
    (out, pen)
}

/// Under TA_UPDATECP text drawn moves the current position by its advance
/// (Learn, SetTextAlign): to where the text ends, or where it begins under
/// TA_RIGHT; under TA_CENTER it stays (both inferred, as Wine 11.23 does).
fn text_moves(g: &mut gdi::objects::Gdi, hdc: u64, advance: i32) -> std::result::Result<(), u32> {
    let align = g.text_state(hdc, state::TEXT_ALIGN, None)?;
    let by = match align & TA_HORIZONTAL {
        _ if align & TA_UPDATECP == 0 => return Ok(()),
        2 => advance.saturating_neg(),
        6 => return Ok(()),
        _ => advance,
    };
    let (x, y) = g.get_dc_point(hdc, point::MOVE_TO)?;
    g.move_to(hdc, x.saturating_add(by), y).map(drop)
}

/// The error of GetTextExtentPoint32 and GetCharWidth32 for a font that could
/// not be had: without a DC ERROR_INVALID_PARAMETER (native run 51923981536,
/// D1404).
pub(crate) fn no_dc_for_widths(e: u32) -> u32 {
    if e == INVALID_HANDLE { INVALID_PARAMETER } else { e }
}

/// A title in the caption's font for minwine's own title bar (D1652), whose em
/// is `em` pixels high. One wider than `room` ends in dots.
pub(crate) fn title(e: &mut text::Engine, title: &str, em: u32, room: u32) -> Option<sys::window::TitleText> {
    let caption = display::metrics::Font { height: -i32::try_from(em).ok()? };
    let f = e.realize(&LogFont::from(&caption.log_font_w()))?;
    let room = i32::try_from(room).ok()?;
    let mut units: Vec<u16> = title.encode_utf16().take(MAX_TITLE).collect();
    let whole = e.layout(&f, &units);
    if whole.width > room {
        const DOTS: u16 = 0x2026;
        let left = room - e.layout(&f, &[DOTS]).width;
        let mut n = whole.extents.partition_point(|&x| x <= left);
        if units.get(n).is_some_and(|u| (0xDC00..0xE000).contains(u)) {
            n = n.saturating_sub(1);
        }
        units.truncate(n);
        units.push(DOTS);
    }
    let (layout, mask) = e.render(&f, &units);
    let (width, height) = (layout.width.min(room).max(0), f.metrics.height.max(0));
    let mut alpha = vec![0u8; width as usize * height as usize];
    for y in 0..mask.height {
        for x in 0..mask.width {
            let (to_x, to_y) = (mask.left + x, mask.top + y);
            if (0..width).contains(&to_x) && (0..height).contains(&to_y) {
                alpha[(to_y * width + to_x) as usize] = mask.alpha[(y * mask.width + x) as usize];
            }
        }
    }
    Some(sys::window::TitleText { width: width as u32, height: height as u32, alpha })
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

    /// The font of `hdc` for its mapping, with its spacing. Text in it is not
    /// kerned: only DrawText's and GetCharacterPlacement's is (native run
    /// 51923981536, D1404).
    pub(crate) fn device_font(&self, hdc: u64) -> std::result::Result<DeviceFont, u32> {
        let mut f = self.kerned_font(hdc)?;
        f.font.kerned = false;
        Ok(f)
    }

    /// As [`Runtime::device_font`], kerned when the face has such kerning.
    fn kerned_font(&self, hdc: u64) -> std::result::Result<DeviceFont, u32> {
        let (mut lf, (sx, sy, advanced), (extra, (more, breaks))) = {
            let g = lock(&self.gdi);
            (g.dc_logfont(hdc)?, g.dc_scales(hdc)?, g.text_spacing(hdc)?)
        };
        let mut font = self.realize(&lf)?;
        // On the device the part above the baseline and the one below it are
        // whole pixels each, though the size is not: 6 and 2 of a font 16
        // units high at 0.4 (run 52106714478; the rule is inferred).
        let part = |v: i32| round(f64::from(v) * sy);
        let height = part(font.metrics.ascent).saturating_add(part(font.metrics.descent)).max(1);
        if sy != 1.0 {
            let h = if lf.height == 0 { font.metrics.height } else { lf.height };
            let scaled = round(f64::from(h) * sy);
            lf.height = if scaled == 0 { h.signum() } else { scaled };
            font = self.realize(&lf)?;
        }
        // In GM_COMPATIBLE the glyphs keep the shape of their height, and how
        // wide a logical unit is only measures them (run 52106714478 refutes
        // widths that follow the unit).
        let scale = if advanced { sy } else { sx };
        let height = halves_up(f64::from(height) / sy);
        let mut f = DeviceFont { font, height, scale, stretch: sx / scale };
        f.font.spacing.extra = f.pixels(extra.into());
        f.font.spacing.justify = (f.pixels(more.into()), breaks);
        Ok(f)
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

    pub(crate) fn write_i32s(&self, at: u64, v: &[i32]) -> std::result::Result<(), u32> {
        let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)
    }

    /// `units` laid out from its cell's top-left: by the font, or one unit
    /// at a time at the advances `dx` gives (ExtTextOut's lpDx), to which the
    /// DC's character extra adds, but not SetTextJustification's space
    /// (inferred): how far the pen goes, and what the text covers.
    fn render(&self, f: &text::Font, units: &[u16], dx: Option<&[i32]>) -> (i32, Mask) {
        let mut e = lock(&self.fonts);
        let Some(dx) = dx else {
            let (l, m) = e.render(f, units);
            return (l.drawn, m);
        };
        let mut mask = Mask::default();
        let (pieces, width) = pieces(units, dx, f.spacing.extra);
        for (i, n, pen) in pieces {
            mask.merge(&e.render(f, &units[i..i + n]).1, pen, 0);
        }
        (width, mask)
    }

    /// As [`Runtime::render`], the outlines.
    fn outline(&self, f: &text::Font, units: &[u16], dx: Option<&[i32]>) -> (i32, Outline) {
        let mut e = lock(&self.fonts);
        let Some(dx) = dx else {
            let (l, o) = e.outline(f, units);
            return (l.drawn, o);
        };
        let mut all = Outline::default();
        let (pieces, width) = pieces(units, dx, f.spacing.extra);
        for (i, n, pen) in pieces {
            let o = e.outline(f, &units[i..i + n]).1;
            let by = |f: &Figure| f.placed(1.0, f64::from(pen), 0.0);
            all.glyphs.extend(o.glyphs.iter().map(by));
            all.lines.extend(o.lines.iter().map(by));
        }
        (width, all)
    }

    /// The cell of text `width` device pixels wide at (`x`, `y`) of the
    /// device, by the DC's text alignment.
    fn text_cell(&self, hdc: u64, (x, y): (i32, i32), width: i32, m: &TextMetrics) -> std::result::Result<Rect, u32> {
        let align = lock(&self.gdi).text_state(hdc, state::TEXT_ALIGN, None)?;
        let left = match align & TA_HORIZONTAL {
            2 => x.saturating_sub(width),
            6 => x.saturating_sub(width / 2),
            _ => x,
        };
        let top = match align & TA_VERTICAL {
            8 => y.saturating_sub(m.height),
            24 => y.saturating_sub(m.ascent),
            _ => y,
        };
        Ok(Rect::new(left, top, left.saturating_add(width), top.saturating_add(m.height)))
    }

    /// Lay `units` out in `hdc`'s font at `at` of the device. What the font
    /// draws is stretched when a unit is longer along one axis (D1200).
    pub(crate) fn place_text(
        &self,
        hdc: u64,
        at: (i32, i32),
        units: &[u16],
        dx: Option<&[i32]>,
        kerned: bool,
    ) -> std::result::Result<Drawn, u32> {
        let f = if kerned { self.kerned_font(hdc)? } else { self.device_font(hdc)? };
        if f.font.size > text::MAX_DRAWN {
            self.restriction("font-size", "partial", "text in a font this large is not drawn: ERROR_NOT_ENOUGH_MEMORY");
            return Err(NOT_ENOUGH_MEMORY);
        }
        let dx = dx.map(|dx| f.advances(dx));
        let (width, cov) = self.render(&f.font, units, dx.as_deref());
        let cov = if f.stretch == 1.0 { cov } else { cov.stretch(f.stretch) };
        let cell = self.text_cell(hdc, at, f.wide(width), &f.font.metrics)?;
        Ok(Drawn { cov, cell, advance: f.units(width) })
    }

    /// Text in an open path (Learn, BeginPath and TextOut), as native run
    /// 51923981536 has it (D1404): a rectangle, `opaque` or, in the background
    /// mode OPAQUE, that of the text's cell; the outlines of the glyphs; the
    /// underline and the strikeout as rectangles.
    fn text_to_path(
        &self,
        hdc: u64,
        at: (i32, i32),
        units: &[u16],
        dx: Option<&[i32]>,
        opaque: Option<Rect>,
        kerned: bool,
    ) -> R {
        let mut path = Path::default();
        let mut add = |figure: Figure| {
            path.move_to(figure.start);
            for c in figure.curves {
                match c {
                    Curve::Line(p) => path.line_to(p),
                    Curve::Bezier(a, b, p) => path.curve_to(a, b, p),
                }
            }
            path.close();
        };
        if let Some(r) = opaque {
            add(Figure::rect(r.left, r.top, r.right, r.bottom));
        }
        let mut advance = 0;
        if !units.is_empty() {
            let f = if kerned { self.kerned_font(hdc)? } else { self.device_font(hdc)? };
            let dx = dx.map(|dx| f.advances(dx));
            let (width, o) = self.outline(&f.font, units, dx.as_deref());
            let cell = self.text_cell(hdc, at, f.wide(width), &f.font.metrics)?;
            if opaque.is_none() && lock(&self.gdi).text_state(hdc, state::BK_MODE, None)? == 2 {
                add(Figure::rect(cell.left, cell.top, cell.right, cell.bottom));
            }
            let placed = |figure: &Figure| figure.placed(f.stretch, cell.left.into(), cell.top.into());
            o.glyphs.iter().chain(&o.lines).map(placed).for_each(&mut add);
            advance = f.units(width);
        }
        let mut g = lock(&self.gdi);
        let done = g.to_path(hdc, &path, false)?;
        text_moves(&mut g, hdc, advance)?;
        Ok(done.into())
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
    /// within the rectangle under ETO_CLIPPED. In an open path ETO_OPAQUE's
    /// rectangle and the text are recorded, but no text that would be clipped
    /// (native run 51923981536, D1404).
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
        // The point and the rectangle are logical (D438); under TA_UPDATECP
        // the point is the current position (Learn, SetTextAlign).
        let at = {
            let mut g = lock(&self.gdi);
            let own = g.text_state(hdc, state::TEXT_ALIGN, None)? & TA_UPDATECP != 0;
            let (x, y) = if own { g.get_dc_point(hdc, point::MOVE_TO)? } else { (x, y) };
            g.to_device(hdc, x, y)?
        };
        let kerned = options & sel::KERNED != 0;
        let rect = match rect {
            Some(r) => Some(lock(&self.gdi).rect_to_device(hdc, r)?),
            None => None,
        };
        let clip = rect.filter(|_| options & ETO_CLIPPED != 0);
        if in_path {
            let units = if clip.is_some() { &[] } else { units };
            let opaque = rect.filter(|_| options & ETO_OPAQUE != 0);
            return if units.is_empty() && opaque.is_none() {
                Ok(1)
            } else {
                self.text_to_path(hdc, at, units, dx, opaque, kerned)
            };
        }
        let f = self.rt_frames();
        let mem = &*self.mem;
        let empty = Coverage { left: 0, top: 0, width: 0, height: 0, alpha: &[] };
        if let Some(r) = rect.filter(|_| options & ETO_OPAQUE != 0) {
            lock(&self.gdi).draw_text(hdc, mem, &f, &empty, Some(r), clip)?;
        }
        if units.is_empty() {
            return Ok(1);
        }
        let d = self.place_text(hdc, at, units, dx, kerned)?;
        let mut g = lock(&self.gdi);
        let opaque = (g.text_state(hdc, state::BK_MODE, None)? == 2).then_some(d.cell);
        let cov = Coverage {
            left: d.cell.left.saturating_add(d.cov.left),
            top: d.cell.top.saturating_add(d.cov.top),
            width: d.cov.width,
            height: d.cov.height,
            alpha: &d.cov.alpha,
        };
        g.draw_text(hdc, mem, &f, &cov, opaque, clip)?;
        text_moves(&mut g, hdc, d.advance)?;
        Ok(1)
    }

    /// GetTextExtentExPoint's answers for `l`: how many characters end
    /// within `max` (not negative) at `fit`, their ends at `dx` (all without
    /// `fit`), the size of the text at `size`, 0 by 0 for none; each when it is
    /// not NULL. (Native run 51923981536, D1404.)
    pub(crate) fn write_extents(&self, f: &DeviceFont, l: &Layout, [max, fit, dx, size]: [u64; 4]) -> R {
        let max = max as i64 as i32;
        let ends = || l.extents.iter().map(|&e| f.units(e));
        let mut fits = l.extents.len();
        if fit != 0 && max >= 0 {
            fits = ends().take_while(|&e| e <= max).count();
            self.write_i32s(fit, &[fits as i32])?;
        }
        if dx != 0 && fits != 0 {
            self.write_i32s(dx, &ends().take(fits).collect::<Vec<_>>())?;
        }
        if size != 0 {
            let height = if l.extents.is_empty() { 0 } else { f.height };
            self.write_i32s(size, &[f.units(l.width), height])?;
        }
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
                let f = if a[8] != 0 { self.kerned_font(hdc) } else { self.device_font(hdc) };
                let f = f.map_err(no_dc_for_widths)?;
                let units = self.read_units(a[2], a[3])?;
                let l = lock(&self.fonts).layout(&f.font, &units);
                self.write_extents(&f, &l, [a[4], a[5], a[6], a[7]])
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
