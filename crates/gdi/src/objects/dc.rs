//! A DC's state, mapping and clipping, regions, palettes, colour tables,
//! single pixels, SetDIBits and the display DC (D438).

use super::*;

/// [`Gdi::dc_state`]'s values.
pub mod state {
    /// SetROP2: R2_BLACK (1) to R2_WHITE (16).
    pub const ROP2: u32 = 0;
    /// SetStretchBltMode: BLACKONWHITE (1) to HALFTONE (4).
    pub const STRETCH_MODE: u32 = 1;
    /// SetPolyFillMode: ALTERNATE (1) or WINDING (2).
    pub const POLY_FILL: u32 = 2;
    /// SetGraphicsMode: GM_COMPATIBLE (1) or GM_ADVANCED (2).
    pub const GRAPHICS_MODE: u32 = 3;
    /// SetLayout.
    pub const LAYOUT: u32 = 4;
    /// SetDCBrushColor.
    pub const DC_BRUSH_COLOR: u32 = 5;
    /// The DC pen colour (DC_PEN draws with it).
    pub const DC_PEN_COLOR: u32 = 6;
    /// SetMapMode.
    pub const MAP_MODE: u32 = 7;
}

/// [`Gdi::dc_point`]'s points.
pub mod point {
    pub const VIEWPORT_ORG: u32 = 0;
    pub const WINDOW_ORG: u32 = 1;
    pub const OFFSET_WINDOW_ORG: u32 = 2;
    pub const BRUSH_ORG: u32 = 3;
    pub const MOVE_TO: u32 = 4;
    pub const OFFSET_VIEWPORT_ORG: u32 = 5;
}

/// What [`Gdi::dc_extent`] does: `Scale` by (numerators, denominators).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extent {
    Get,
    Set(i32, i32),
    Scale((i32, i32), (i32, i32)),
}

/// CombineRgn's and ExtSelectClipRgn's modes.
pub const RGN_AND: i32 = 1;
pub const RGN_OR: i32 = 2;
pub const RGN_XOR: i32 = 3;
pub const RGN_DIFF: i32 = 4;
pub const RGN_COPY: i32 = 5;

/// LAYOUT_RTL.
pub const LAYOUT_RTL: u32 = 1;

/// `a` and `b` by a RGN_* mode, RGN_COPY giving `a`;
/// ERROR_INVALID_PARAMETER for another mode, ERROR_NOT_ENOUGH_MEMORY past
/// [`region::MAX_RECTS`].
fn combine(a: &Region, b: &Region, mode: i32) -> Result<Region, Failed> {
    Ok(match mode {
        RGN_AND => a.intersect(b)?,
        RGN_OR => a.union(b)?,
        RGN_XOR => a.xor(b)?,
        RGN_DIFF => a.subtract(b)?,
        RGN_COPY => a.clone(),
        _ => return Err(err::INVALID_PARAMETER),
    })
}

impl Gdi {
    /// Get (`set` None) or set one value of the DC's state; the value is
    /// the previous one. An unknown mode is ERROR_INVALID_PARAMETER; going
    /// back to GM_COMPATIBLE with a world transform other than the identity
    /// fails without an error code (Learn, SetGraphicsMode).
    pub fn dc_state(&mut self, hdc: Handle, which: u32, set: Option<u32>, d: Display) -> Result<u32, Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        let range = |lo: u32, hi: u32| set.is_none_or(|v| (lo..=hi).contains(&v));
        let slot: &mut i32 = match which {
            state::ROP2 if range(1, 16) => &mut dc.rop2,
            state::STRETCH_MODE if range(1, 4) => &mut dc.stretch_mode,
            // Any mode is taken (run 51923981536: 0 is); all but WINDING fill
            // as ALTERNATE.
            state::POLY_FILL => &mut dc.poly_fill,
            state::GRAPHICS_MODE if !range(1, 2) => return Err(0),
            state::GRAPHICS_MODE => {
                if set == Some(1) && dc.map.world != xform::Matrix::IDENTITY {
                    return Err(0);
                }
                &mut dc.graphics_mode
            }
            state::LAYOUT => {
                let old = dc.layout;
                if let Some(v) = set {
                    dc.layout = v;
                }
                return Ok(old);
            }
            state::DC_BRUSH_COLOR | state::DC_PEN_COLOR => {
                let c = if which == state::DC_BRUSH_COLOR { &mut dc.dc_brush_color } else { &mut dc.dc_pen_color };
                let old = *c;
                if let Some(v) = set {
                    *c = v;
                }
                return Ok(old);
            }
            state::MAP_MODE => {
                let old = dc.map.mode as u32;
                if let Some(v) = set {
                    let mm = |px: i32| (px * 254 + 480) / 960;
                    let dev = xform::DeviceSize { px: (d.width, d.height), mm: (mm(d.width), mm(d.height)) };
                    if !dc.map.set_mode(v as i32, dev) {
                        return Err(0);
                    }
                }
                return Ok(old);
            }
            _ => return Err(err::INVALID_PARAMETER),
        };
        let old = *slot as u32;
        if let Some(v) = set {
            *slot = v as i32;
        }
        Ok(old)
    }

    /// Set one of the DC's points (SetViewportOrgEx, SetWindowOrgEx,
    /// OffsetWindowOrgEx, OffsetViewportOrgEx, SetBrushOrgEx, MoveToEx); the
    /// previous one.
    pub fn dc_point(&mut self, hdc: Handle, which: u32, x: i32, y: i32) -> Result<(i32, i32), Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        let slot = match which {
            point::VIEWPORT_ORG | point::OFFSET_VIEWPORT_ORG => &mut dc.map.viewport_org,
            point::WINDOW_ORG | point::OFFSET_WINDOW_ORG => &mut dc.map.window_org,
            point::BRUSH_ORG => &mut dc.brush_org,
            point::MOVE_TO => &mut dc.cur,
            _ => return Err(err::INVALID_PARAMETER),
        };
        let old = *slot;
        let offset = matches!(which, point::OFFSET_WINDOW_ORG | point::OFFSET_VIEWPORT_ORG);
        *slot = if offset { (old.0.saturating_add(x), old.1.saturating_add(y)) } else { (x, y) };
        Ok(old)
    }

    /// The window's (`window`) or the viewport's extent: read (`Get`), set
    /// (SetWindowExtEx, SetViewportExtEx) or scaled (ScaleWindowExtEx,
    /// ScaleViewportExtEx); the previous one (D1200).
    pub fn dc_extent(&mut self, hdc: Handle, window: bool, how: Extent) -> Result<(i32, i32), Failed> {
        let map = &mut self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.map;
        match how {
            Extent::Get => map.extent(window, None),
            Extent::Set(x, y) => map.extent(window, Some((x, y))),
            Extent::Scale(num, den) => map.scale_extent(window, num, den),
        }
        .ok_or(err::INVALID_PARAMETER)
    }

    /// How many device pixels a logical unit of `hdc` is along each axis, and
    /// whether text is as wide as the transform makes it: in GM_COMPATIBLE only
    /// its height is scaled (Learn, SetGraphicsMode).
    pub fn dc_scales(&self, hdc: Handle) -> Result<(f64, f64, bool), Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let (x, y) = dc.map.scales();
        Ok((x, y, dc.graphics_mode == xform::GM_ADVANCED))
    }

    /// GetObjectType: the `OBJ_*` value of a live object's handle.
    pub fn object_type(&self, h: Handle) -> Result<u32, Failed> {
        let o = self.obj(h).ok_or(err::INVALID_HANDLE)?;
        Ok(match o.kind() {
            kind::PEN => 1,
            kind::BRUSH => 2,
            kind::DC if matches!(o, Object::Dc(d) if d.kind == DcKind::Memory) => 10,
            kind::DC => 3,
            kind::PALETTE => 5,
            kind::FONT => 6,
            kind::BITMAP => 7,
            kind::REGION => 8,
            kind::EXTPEN => 11,
            kind::METADC => 4,
            kind::METAFILE => 9,
            kind::ENHMETADC => 12,
            kind::ENHMETAFILE => 13,
            _ => 14,
        })
    }

    /// GetCurrentObject: the selected object of the type `OBJ_*`; the
    /// types a DC has one of (Learn).
    pub fn current_object(&self, hdc: Handle, kind: u32) -> Result<Handle, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        Ok(match kind {
            1 => dc.pen,
            2 => dc.brush,
            5 => dc.palette,
            6 => dc.font,
            7 => dc.bitmap,
            14 => dc.more.color_space.unwrap_or(self.stock[20]),
            _ => return Err(err::INVALID_PARAMETER),
        })
    }

    /// SetWorldTransform: only in GM_ADVANCED, and only an invertible
    /// transform (Learn); both refusals set no error code (D438).
    pub fn set_world(&mut self, hdc: Handle, m: xform::Matrix) -> Result<(), Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        if dc.graphics_mode != xform::GM_ADVANCED || m.invert().is_none() {
            return Err(0);
        }
        dc.map.world = m;
        dc.more.had_world |= m != xform::Matrix::IDENTITY;
        Ok(())
    }

    /// DPtoLP: each device point to logical; a mapping that cannot be
    /// inverted fails.
    pub fn dp_to_lp(&self, hdc: Handle, pts: &[(i32, i32)]) -> Result<Vec<(i32, i32)>, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        pts.iter().map(|&(x, y)| dc.map.to_logical(x, y).ok_or(0u32)).collect()
    }

    /// The logical point `(x, y)` of `hdc` on its device.
    pub fn to_device(&self, hdc: Handle, x: i32, y: i32) -> Result<(i32, i32), Failed> {
        Ok(self.dc(hdc).ok_or(err::INVALID_HANDLE)?.map.to_device(x, y))
    }

    /// A logical rectangle of `hdc` on its device, normalized (ExtTextOut's
    /// rectangle, D438).
    pub fn rect_to_device(&self, hdc: Handle, r: Rect) -> Result<Rect, Failed> {
        Ok(Self::device_rect(self.dc(hdc).ok_or(err::INVALID_HANDLE)?, r))
    }

    // ------------------------------------------------------------ SaveDC, RestoreDC

    /// SaveDC: the new number of saved states.
    pub fn save_dc(&mut self, hdc: Handle) -> Result<u32, Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        let mut copy = dc.clone();
        copy.saved = Vec::new();
        dc.saved.push(copy);
        Ok(dc.saved.len() as u32)
    }

    /// RestoreDC: `level` > 0 is the state SaveDC numbered so, < 0 counts
    /// back from the last; that state comes back and it and the ones after
    /// are dropped. Another level fails without an error code. The bitmap
    /// of a memory DC is selected back when it still can be.
    pub fn restore_dc(&mut self, hdc: Handle, level: i32) -> Result<Free, Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        let n = dc.saved.len() as i64;
        let i = if level < 0 { n + i64::from(level) } else { i64::from(level) - 1 };
        if level == 0 || i < 0 || i >= n {
            return Err(0);
        }
        let mut s = dc.saved[i as usize].clone();
        dc.saved.truncate(i as usize);
        s.saved = std::mem::take(&mut dc.saved);
        s.kind = dc.kind.clone();
        s.tid = dc.tid;
        let (want, have) = (s.bitmap, dc.bitmap);
        s.bitmap = have;
        *dc = s;
        if want != have && self.bitmap(want).is_some() {
            return Ok(self.select(hdc, want).map(|(_, f)| f).unwrap_or(None));
        }
        Ok(None)
    }

    // ------------------------------------------------------------ regions and clipping

    /// CombineRgn: the region type of the result; ERROR (0) with
    /// ERROR_INVALID_PARAMETER for a mode and ERROR_INVALID_HANDLE for a
    /// region that is not one (run 51923981536; RGN_COPY reads no second
    /// region). A result past
    /// [`region::MAX_RECTS`] is ERROR_NOT_ENOUGH_MEMORY and leaves the
    /// destination as it was (D1310).
    pub fn combine_rgn(&mut self, dst: Handle, a: Handle, b: Handle, mode: i32) -> Result<i32, Failed> {
        if !(RGN_AND..=RGN_COPY).contains(&mode) {
            return Err(err::INVALID_PARAMETER);
        }
        self.region(dst).ok_or(err::INVALID_HANDLE)?;
        let ra = self.region(a).ok_or(err::INVALID_HANDLE)?.clone();
        let rb = if mode == RGN_COPY { Region::new() } else { self.region(b).ok_or(err::INVALID_HANDLE)?.clone() };
        let r = combine(&ra, &rb, mode)?;
        let kind = r.kind();
        self.set_region(dst, r);
        Ok(kind)
    }

    /// CreateRoundRectRgn, and CreateEllipticRgn with corners as large as the
    /// rectangle ([`path::round_figure`]).
    #[allow(clippy::too_many_arguments)]
    pub fn create_round_rgn(&mut self, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> Result<Handle, Failed> {
        let rc = Rect::new(l, t, r, b).normalized();
        // The range of a region's coordinates, as CreateRectRgn's (D1310).
        if !ext::fits_rect(&rc) {
            return Err(err::INVALID_PARAMETER);
        }
        let figure = path::round_figure(&rc, (w, h))?;
        let r = ext::polygons(std::iter::once(figure.as_slice()), true, rc)?;
        self.add(Object::Region(r))
    }

    /// The whole device area a DC's clip combines with when it has no clip
    /// region: a memory DC's bitmap, else unbounded (the window's visible
    /// region bounds it when drawing).
    fn whole(&self, dc: &Dc) -> Region {
        Region::from_rect(self.dc_bounds(dc))
    }

    /// The type of `dc`'s clip as drawing sees it.
    fn clip_kind(&self, dc: &Dc) -> Result<i32, Failed> {
        Ok(Self::clip_region(dc, self.dc_bounds(dc))?.kind())
    }

    /// Give `hdc` the clip `new`: its type. One that cannot be drawn within
    /// (past [`region::MAX_RECTS`] with the visible region) leaves the clip
    /// as it was.
    fn put_clip(&mut self, hdc: Handle, mut dc: Dc, new: Option<Region>) -> Result<i32, Failed> {
        dc.clip = new;
        let kind = self.clip_kind(&dc)?;
        self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.clip = dc.clip;
        Ok(kind)
    }

    /// ExtSelectClipRgn (SelectClipRgn is RGN_COPY): the region is copied
    /// (device units); NULL with RGN_COPY removes the clip. The value is
    /// the new clip's type; ERROR (0) with no error code for another mode
    /// with NULL or a handle that is not a region, with
    /// ERROR_INVALID_PARAMETER for an unknown mode (run 51923981536).
    /// ERROR_NOT_ENOUGH_MEMORY as for CombineRgn, the clip staying as it was.
    pub fn select_clip(&mut self, hdc: Handle, hrgn: Handle, mode: i32) -> Result<i32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        if !(RGN_AND..=RGN_COPY).contains(&mode) {
            return Err(err::INVALID_PARAMETER);
        }
        if hrgn == 0 {
            if mode != RGN_COPY {
                return Err(0);
            }
            return self.put_clip(hdc, dc, None);
        }
        let r = self.region(hrgn).ok_or(0u32)?.clone();
        let current = dc.clip.clone().unwrap_or_else(|| self.whole(&dc));
        let new = if mode == RGN_COPY { r } else { combine(&current, &r, mode)? };
        self.put_clip(hdc, dc, Some(new))
    }

    /// IntersectClipRect and ExcludeClipRect (logical units), or
    /// [`Gdi::select_clip`]'s failure. The value is COMPLEXREGION also for a
    /// clip of one rectangle, whose type OffsetClipRgn and GetClipBox then
    /// give (run 51923981536); that an empty one is NULLREGION is inferred.
    pub fn clip_rect(&mut self, hdc: Handle, r: Rect, exclude: bool) -> Result<i32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let area = self.device_area(&dc, r.normalized());
        let current = dc.clip.clone().unwrap_or_else(|| self.whole(&dc));
        let new = if exclude { current.subtract(&area)? } else { current.intersect(&area)? };
        Ok(match self.put_clip(hdc, dc, Some(new))? {
            region::SIMPLEREGION => region::COMPLEXREGION,
            kind => kind,
        })
    }

    /// The surface a DC draws on, in its coordinates: a memory DC's bitmap,
    /// a window's frame from the DC's origin, the screen.
    fn surface_bounds(&self, dc: &Dc, frames: &dyn Frames, screen: Rect) -> Rect {
        match &dc.kind {
            DcKind::Memory => self.dc_bounds(dc),
            DcKind::Screen => screen,
            DcKind::Meta { .. } => self.limit(dc),
            DcKind::Window(w) => {
                let target = if w.root != 0 { w.root } else { w.hwnd };
                let mut b = None;
                frames.frame(target, &mut |s: &mut Surface| {
                    b = Some(s.layout.bounds().offset(-w.origin.0, -w.origin.1));
                    Ok(Rect::default())
                });
                b.unwrap_or_else(|| self.dc_bounds(dc))
            }
        }
    }

    /// [`Gdi::limit`], and for a window DC without a visible region, whose
    /// size is only the frame's, within the frame: a drawing far larger than
    /// the window would otherwise be made in full, and be refused past
    /// [`region::MAX_RECTS`] rectangles. The frame is looked up only for a
    /// drawing whose extent, `shape`, has more pixels than that.
    pub(super) fn limit_on(&self, dc: &Dc, frames: &dyn Frames, shape: Rect) -> Rect {
        let r = self.limit(dc);
        let s = shape.intersect(&r);
        match &dc.kind {
            DcKind::Window(w)
                if w.vis.is_none()
                    && w.place_vis.is_none()
                    && s.width() as usize * s.height() as usize > region::MAX_RECTS =>
            {
                r.intersect(&self.surface_bounds(dc, frames, r))
            }
            _ => r,
        }
    }

    /// The area drawing on `hdc` reaches, in device units.
    pub(crate) fn visible(&self, dc: &Dc, frames: &dyn Frames, screen: Rect) -> Result<Region, TooLarge> {
        Self::clip_region(dc, self.surface_bounds(dc, frames, screen))
    }

    /// GetClipBox: the type of the drawable area and its bounds in logical
    /// units.
    pub fn clip_box(&self, hdc: Handle, frames: &dyn Frames, screen: Rect) -> Result<(i32, Rect), Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let v = self.visible(dc, frames, screen)?;
        let b = v.bounds();
        let lp = |x, y| dc.map.to_logical(x, y).unwrap_or((x, y));
        let (a, c) = (lp(b.left, b.top), lp(b.right, b.bottom));
        let r = if v.is_empty() { Rect::default() } else { Rect::new(a.0, a.1, c.0, c.1).normalized() };
        Ok((v.kind(), r))
    }

    /// GetClipRgn: 1 with the clip region copied into `hrgn` (device
    /// units), 0 without one; a region handle that is not one fails.
    pub fn get_clip(&mut self, hdc: Handle, hrgn: Handle) -> Result<i32, Failed> {
        let clip = self.dc(hdc).ok_or(0u32)?.clip.clone();
        self.region(hrgn).ok_or(0u32)?;
        match clip {
            Some(c) => {
                self.set_region(hrgn, c);
                Ok(1)
            }
            None => Ok(0),
        }
    }

    /// RectVisible: whether any of the logical rectangle can be drawn.
    pub fn rect_visible(&self, hdc: Handle, r: Rect, frames: &dyn Frames, screen: Rect) -> Result<bool, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let area = self.device_area(dc, r.normalized());
        let v = self.visible(dc, frames, screen)?;
        Ok(!v.intersect_on(&area, &v.bounds())?.is_empty())
    }

    /// PtVisible: whether the logical point is in the area drawing reaches.
    pub fn point_visible(
        &self,
        hdc: Handle,
        x: i32,
        y: i32,
        frames: &dyn Frames,
        screen: Rect,
    ) -> Result<bool, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let (x, y) = dc.map.to_device(x, y);
        Ok(self.visible(dc, frames, screen)?.contains(x, y))
    }

    // ------------------------------------------------------------ palettes

    /// CreatePalette: LOGPALETTE's entries, any number (palVersion is not
    /// checked; Wine 11.22 the same).
    pub fn create_palette(&mut self, entries: Vec<[u8; 4]>) -> Result<Handle, Failed> {
        self.add(Object::Palette(entries))
    }

    /// SelectPalette: the previous palette; DIB_PAL_COLORS and
    /// PALETTEINDEX colours of the DC go through the new one.
    pub fn select_palette(&mut self, hdc: Handle, hpal: Handle) -> Result<Handle, Failed> {
        self.dc(hdc).ok_or(0u32)?;
        if !matches!(self.obj(hpal), Some(Object::Palette(_))) {
            return Err(0);
        }
        Ok(std::mem::replace(&mut self.dc_mut(hdc).expect("dc").palette, hpal))
    }

    /// RealizePalette on a device without a system palette (RASTERCAPS
    /// lacks RC_PALETTE): no system palette entry changes, so 0 (D438).
    pub fn realize_palette(&self, hdc: Handle) -> Result<u32, Failed> {
        self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        Ok(0)
    }

    // ------------------------------------------------------------ colour tables

    /// GetDIBColorTable (`set` None) and SetDIBColorTable: entries `start
    /// ..` of the colour table of the DIB section selected in `hdc` (1, 4
    /// or 8 bpp), as RGBQUADs; the value is how many. Anything else is 0.
    pub fn color_table(
        &mut self,
        hdc: Handle,
        start: u32,
        count: u32,
        set: Option<&[u32]>,
    ) -> Result<Vec<u32>, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let hbm = dc.bitmap;
        let Some(b) = self.bitmap_mut(hbm).filter(|b| b.section.is_some()) else { return Err(0) };
        let Pixel::Indexed { table, .. } = &mut b.pixel else { return Err(0) };
        let len = table.len() as u32;
        if start >= len {
            return Err(0);
        }
        let n = count.min(len - start) as usize;
        let s = start as usize;
        if let Some(v) = set {
            let n = n.min(v.len());
            for (d, q) in table[s..s + n].iter_mut().zip(v) {
                *d = q & 0xFFFFFF;
            }
            return Ok(v[..n].to_vec());
        }
        Ok(table[s..s + n].to_vec())
    }

    // ------------------------------------------------------------ pixels

    /// GetPixel (`set` None) and SetPixel: the pixel's colour as a COLORREF
    /// (for SetPixel the colour it took). A pixel outside the drawable
    /// area fails (CLR_INVALID and -1, Learn).
    pub fn pixel(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        x: i32,
        y: i32,
        set: Option<u32>,
    ) -> Result<u32, Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let (dx, dy) = dc.map.to_device(x, y);
        let rgb = set.map(|c| self.rgb_in(&dc, c));
        let mut out = None;
        self.on_surface(hdc, mem, frames, &mut |s, clip, (ox, oy)| {
            let (px, py) = (dx.saturating_add(ox), dy.saturating_add(oy));
            if !clip.iter().any(|c| c.contains(px, py)) || !s.layout.bounds().contains(px, py) {
                return Ok(Rect::default());
            }
            let bpp = s.pixel.bpp();
            let raw = match rgb {
                Some(c) => {
                    let raw = s.pixel.encode(c);
                    crate::format::write_row(s.bits, &s.layout, bpp, py as u32, px as u32, &[raw])?;
                    raw
                }
                None => crate::format::read_row(s.bits, &s.layout, bpp, py as u32, px as u32, px as u32 + 1)?[0],
            };
            out = Some(colorref_rgb(s.pixel.decode(raw)));
            Ok(if rgb.is_some() { Rect::new(px, py, px + 1, py + 1) } else { Rect::default() })
        })?;
        out.ok_or(0)
    }

    // ------------------------------------------------------------ SetDIBits

    /// SetDIBits: scans `start..start + lines` of the DIB into bitmap
    /// `hbm`, as SetDIBitsToDevice draws them at the bitmap's origin (rows
    /// from the top, as GetDIBits reads them); the value is the scans set.
    #[allow(clippy::too_many_arguments)]
    pub fn set_bitmap_dibits(
        &mut self,
        mem: &dyn GuestMemory,
        hdc: Handle,
        hbm: Handle,
        start: u32,
        lines: u32,
        bits: u64,
        info: u64,
        usage: u32,
    ) -> Result<u32, Failed> {
        let to = self.bitmap(hbm).ok_or(0u32)?.layout.bounds();
        if bits == 0 {
            return Err(0);
        }
        let palette = self.dc_palette(hdc).unwrap_or_else(|| DEFAULT_PALETTE.to_vec());
        let info = Info::read(mem, info).map_err(|_| 0u32)?;
        let (layout, pixel) = dib::transfer(&info, usage, &palette).ok_or(0u32)?;
        let (w, h) = (layout.width as i32, layout.height as i32);
        let Some((plan, part, n)) = dib_scans(layout, to, (0, 0, w, h), (0, 0), start, lines) else { return Ok(0) };
        let g = GuestBits { mem, base: bits, len: part.size() };
        let b = self.bitmap(hbm).expect("checked");
        let dst = b.pixel.clone();
        let Ok(gathered) = blit::gather(&plan, &Source { layout: part, pixel: &pixel, bits: &g }, &dst, plan.dest)
        else {
            // Unreadable bits change nothing and still count (as
            // SetDIBitsToDevice, run r3 noaccess-setdibits).
            return Ok(n);
        };
        let b = self.bitmap_mut(hbm).expect("checked");
        let (bl, area) = (b.layout, plan.dest);
        let clip = [bl.bounds()];
        let _ = match &mut b.store {
            Store::Owned(v) => blit::apply(
                &mut Surface { layout: bl, pixel: &dst, bits: v },
                area,
                &clip,
                0xCC,
                &Brush::Null,
                Some(&gathered),
            ),
            Store::Guest { base, len } => {
                let mut gb = GuestBits { mem, base: *base, len: *len };
                blit::apply(
                    &mut Surface { layout: bl, pixel: &dst, bits: &mut gb },
                    area,
                    &clip,
                    0xCC,
                    &Brush::Null,
                    Some(&gathered),
                )
            }
        };
        Ok(n)
    }

    // ------------------------------------------------------------ the display DC

    /// CreateDCW for the display: a DC of the screen, as GetDC(NULL)'s but
    /// deleted with DeleteDC (the runtime checks the names); `info` for
    /// CreateICW's, on which PatBlt succeeds and SetPixel fails, both without
    /// an error code (run 51923981536; for the other functions and a PatBlt
    /// of any pixels inferred).
    pub fn create_display_dc(&mut self, tid: u32, info: bool) -> Result<Handle, Failed> {
        let mut dc = self.new_dc(DcKind::Screen, tid);
        dc.more.info = info;
        self.add(Object::Dc(Box::new(dc)))
    }

    /// Whether `hdc` is a DC of the display (a screen or window DC).
    pub fn is_display_dc(&self, hdc: Handle) -> bool {
        self.dc(hdc).is_some_and(|d| !matches!(d.kind, DcKind::Memory | DcKind::Meta { .. }))
    }
}
