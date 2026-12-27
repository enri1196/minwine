//! Metafiles' DCs and handles, pattern brushes' pixels, and logical colour
//! spaces (P11, D1312). gdi32 writes and plays the records; the DC it
//! records on is here, a DC without a surface: it keeps the state every
//! query answers from, the open path, and what drawing covers, which is what
//! a record's bounds and the metafile's header are made of.

use super::*;

/// GetDeviceCaps(TECHNOLOGY)'s DT_METAFILE.
pub(super) const DT_METAFILE: i32 = 5;

/// sizeof(LOGCOLORSPACEW).
pub const COLOR_SPACE_SIZE: usize = 588;
pub type ColorSpaceBytes = [u8; COLOR_SPACE_SIZE];

/// LCS_SIGNATURE ('PSOC'), lcsVersion and LCS_sRGB.
const SIGNATURE: u32 = 0x5053_4F43;
const VERSION: u32 = 0x400;
const LCS_SRGB: u32 = 0x7352_4742;
const LCS_GM_IMAGES: u32 = 4;

/// The stock colour space: sRGB. That GetLogColorSpace shows it with the
/// images intent and no file is inferred.
pub(super) fn srgb() -> ColorSpaceBytes {
    let mut b = [0; COLOR_SPACE_SIZE];
    for (at, v) in [SIGNATURE, VERSION, COLOR_SPACE_SIZE as u32, LCS_SRGB, LCS_GM_IMAGES].into_iter().enumerate() {
        b[4 * at..4 * at + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

impl Gdi {
    /// CreateEnhMetaFile's or CreateMetaFile's DC.
    pub fn create_meta_dc(&mut self, wmf: bool, tid: u32) -> Result<Handle, Failed> {
        let dc = self.new_dc(DcKind::Meta { wmf }, tid);
        self.add(Object::Dc(Box::new(dc)))
    }

    /// A handle for the metafile whose bits gdi32 keeps at `data`.
    pub fn create_metafile(&mut self, enh: bool, data: u64) -> Result<Handle, Failed> {
        self.add(Object::Meta { enh, data })
    }

    /// Where the bits of metafile `h` are.
    pub fn metafile(&self, h: Handle, enh: bool) -> Result<u64, Failed> {
        match self.obj(h) {
            Some(Object::Meta { enh: e, data }) if *e == enh => Ok(*data),
            _ => Err(err::INVALID_HANDLE),
        }
    }

    /// DeleteEnhMetaFile and DeleteMetaFile: where the bits are, which gdi32
    /// frees.
    pub fn delete_metafile(&mut self, h: Handle, enh: bool) -> Result<u64, Failed> {
        let data = self.metafile(h, enh)?;
        let i = self.index(h).ok_or(err::INVALID_HANDLE)?;
        self.release(i);
        Ok(data)
    }

    /// Drawing on a metafile's DC covered `area` (device units), within its
    /// clip.
    pub(crate) fn cover(&mut self, hdc: Handle, area: Rect) {
        let Some(dc) = self.dc(hdc) else { return };
        let area = area.intersect(&self.limit(dc));
        if let Some(dc) = self.dc_mut(hdc).filter(|_| !area.is_empty()) {
            dc.more.cover = dc.more.cover.union(&area);
        }
    }

    /// The rectangle around the logical points `pts`, the pixels on its right
    /// and bottom edges included, joins what is covered.
    pub fn cover_points(&mut self, hdc: Handle, pts: &[(i32, i32)]) -> Result<(), Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let dev = pts.iter().map(|&(x, y)| dc.map.to_device(x, y));
        let around = |a: Option<Rect>, (x, y): (i32, i32)| {
            let r = a.unwrap_or(Rect::new(x, y, x, y));
            Some(Rect::new(r.left.min(x), r.top.min(y), r.right.max(x), r.bottom.max(y)))
        };
        if let Some(r) = dev.fold(None, around) {
            self.cover(hdc, Rect::new(r.left, r.top, r.right.saturating_add(1), r.bottom.saturating_add(1)));
        }
        Ok(())
    }

    /// What drawing on `hdc` covered since the last call.
    pub fn covered(&mut self, hdc: Handle) -> Result<Rect, Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        Ok(std::mem::take(&mut dc.more.cover))
    }

    /// A pattern brush's pixels, copied when it was created.
    pub fn brush_pattern(&self, h: Handle) -> Result<Arc<PatternBits>, Failed> {
        match self.obj(h) {
            Some(Object::Brush(BrushObj { pattern: Some(p), .. })) => Ok(p.clone()),
            _ => Err(err::INVALID_HANDLE),
        }
    }

    // ------------------------------------------------------------ colour spaces

    /// CreateColorSpaceW of a LOGCOLORSPACEW gdi32 checked.
    pub fn create_color_space(&mut self, b: &ColorSpaceBytes) -> Result<Handle, Failed> {
        self.add(Object::ColorSpace(Box::new(*b)))
    }

    pub fn color_space(&self, h: Handle) -> Result<&ColorSpaceBytes, Failed> {
        match self.obj(h) {
            Some(Object::ColorSpace(b)) => Ok(b),
            _ => Err(err::INVALID_HANDLE),
        }
    }

    /// SetColorSpace: the DC's colour space before.
    pub fn select_color_space(&mut self, hdc: Handle, h: Handle) -> Result<Handle, Failed> {
        self.color_space(h)?;
        let stock = self.stock[20];
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        Ok(dc.more.color_space.replace(h).unwrap_or(stock))
    }

    /// DeleteColorSpace: a stock one stays, as any stock object.
    pub fn delete_color_space(&mut self, h: Handle) -> Result<(), Failed> {
        self.color_space(h)?;
        self.delete_object(h).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::super::shapes::{Shape, ps};
    use super::*;
    use guest_mem::VecMemory;

    fn mem() -> VecMemory {
        VecMemory::new()
    }

    #[test]
    fn a_metafile_dc_keeps_state_and_covers() {
        let (mut g, m) = (Gdi::new(), mem());
        let before = g.live();
        let hdc = g.create_meta_dc(false, 1).unwrap();
        assert_eq!((hdc >> 16) & 0xFF, u64::from(kind::ENHMETADC));
        assert_eq!(g.object_type(hdc), Ok(12));
        g.pat_blt(hdc, &m, &NoFrames, 10, 20, 30, 40, 0x00F0_0021).unwrap();
        assert_eq!(g.covered(hdc), Ok(Rect::new(10, 20, 40, 60)));
        assert_eq!(g.covered(hdc), Ok(Rect::default()));
        // Clipped, and through the mapping.
        g.clip_rect(hdc, Rect::new(0, 0, 25, 100), false).unwrap();
        g.dc_point(hdc, dc::point::VIEWPORT_ORG, 5, 0).unwrap();
        g.pat_blt(hdc, &m, &NoFrames, 10, 20, 30, 40, 0x00F0_0021).unwrap();
        assert_eq!(g.covered(hdc), Ok(Rect::new(15, 20, 25, 60)));
        g.cover_points(hdc, &[(1, 2), (3, 1)]).unwrap();
        assert_eq!(g.covered(hdc), Ok(Rect::new(6, 1, 9, 3)));
        // No surface: nothing to select a bitmap into or to read.
        let bm = g.create_bitmap(4, 4, 1, 32, None).unwrap();
        assert_eq!(g.select(hdc, bm), Err(0));
        assert_eq!(g.release_dc(hdc, 1), Err(err::DC_NOT_FOUND));
        assert_eq!(g.delete_object(bm), Ok(None));
        g.delete_dc(hdc).unwrap();
        assert_eq!(g.live(), before);
    }

    #[test]
    fn a_metafile_dc_covers_figures_by_their_points() {
        const FAR: i32 = 1 << 20;
        let (mut g, m) = (Gdi::new(), mem());
        let hdc = g.create_meta_dc(false, 1).unwrap();
        // The thin black pen is as wide as its pixels, the fill as its centres.
        g.poly(hdc, &m, &NoFrames, &[(2, 3), (12, 3), (12, 9), (2, 9)], true).unwrap();
        assert_eq!(g.covered(hdc), Ok(Rect::new(2, 3, 13, 10)));
        g.shape(hdc, &m, &NoFrames, Rect::new(10, 20, 31, 41), Shape::Ellipse).unwrap();
        assert_eq!(g.covered(hdc), Ok(Rect::new(10, 20, 31, 41)));
        let wide = g.ext_create_pen(ps::GEOMETRIC | ps::ENDCAP_FLAT, 4, (0, 0, 0), None).unwrap();
        g.select(hdc, wide).unwrap();
        g.poly(hdc, &m, &NoFrames, &[(10, 10), (30, 10)], false).unwrap();
        assert_eq!(g.covered(hdc), Ok(Rect::new(10, 8, 30, 12)));
        // Round caps and joins, on a pen wider than any surface too.
        for w in [4, 0x7FFF_FFFE] {
            let round = g.ext_create_pen(ps::GEOMETRIC, w, (0, 0, 0), None).unwrap();
            g.select(hdc, round).unwrap();
            g.poly(hdc, &m, &NoFrames, &[(10, 10), (30, 10), (20, 0)], false).unwrap();
            let all = Rect::new(-FAR, -FAR, FAR, FAR);
            assert_eq!(g.covered(hdc), Ok(if w == 4 { Rect::new(8, -2, 32, 12) } else { all }));
        }
        // A map's size in 0.01 mm costs what its points do.
        g.select(hdc, wide).unwrap();
        g.poly(hdc, &m, &NoFrames, &[(-900_000, 0), (900_000, 5), (0, 900_000)], true).unwrap();
        let r = g.covered(hdc).unwrap();
        assert!(r.left <= -900_000 && r.right >= 900_000 && r.bottom >= 900_000 && r.bottom < 900_020, "{r:?}");
    }

    #[test]
    fn a_wmf_dc_answers_its_technology_alone() {
        let mut g = Gdi::new();
        let hdc = g.create_meta_dc(true, 1).unwrap();
        let d = Display::plain(1024, 768, 60);
        assert_eq!((g.object_type(hdc), g.caps(hdc, 2, d), g.caps(hdc, 8, d)), (Ok(4), Ok(5), Ok(0)));
        let enh = g.create_meta_dc(false, 1).unwrap();
        assert_eq!((g.caps(enh, 2, d), g.caps(enh, 8, d)), (Ok(1), Ok(1024)));
    }

    #[test]
    fn metafile_handles_name_their_bits() {
        let mut g = Gdi::new();
        let (e, w) = (g.create_metafile(true, 0x1234).unwrap(), g.create_metafile(false, 0x5678).unwrap());
        assert_eq!((g.object_type(e), g.object_type(w)), (Ok(13), Ok(9)));
        assert_eq!((g.metafile(e, true), g.metafile(w, false)), (Ok(0x1234), Ok(0x5678)));
        for bad in [0, 0xFFFF_FFFF_FFFF, w, g.stock(0)] {
            assert_eq!(g.metafile(bad, true), Err(err::INVALID_HANDLE));
            assert_eq!(g.delete_metafile(bad, true), Err(err::INVALID_HANDLE));
        }
        assert_eq!(g.delete_object(e), Err(err::INVALID_HANDLE));
        assert_eq!(g.delete_metafile(e, true), Ok(0x1234));
        assert_eq!(g.delete_metafile(e, true), Err(err::INVALID_HANDLE));
    }

    #[test]
    fn color_spaces_are_objects_of_a_dc() {
        let mut g = Gdi::new();
        let mut b = srgb();
        b[16] = 1;
        let cs = g.create_color_space(&b).unwrap();
        assert_eq!((g.object_type(cs), g.color_space(cs)), (Ok(14), Ok(&b)));
        let hdc = g.create_compatible_dc(0, 1).unwrap();
        assert_eq!(g.current_object(hdc, 14), Ok(g.stock(20)));
        assert_eq!(g.select_color_space(hdc, cs), Ok(g.stock(20)));
        assert_eq!(g.select_color_space(hdc, g.stock(0)), Err(err::INVALID_HANDLE));
        assert_eq!(g.select_color_space(0, cs), Err(err::INVALID_HANDLE));
        assert_eq!(g.current_object(hdc, 14), Ok(cs));
        assert_eq!(g.delete_color_space(hdc), Err(err::INVALID_HANDLE));
        assert_eq!(g.delete_color_space(cs), Ok(()));
        assert_eq!(g.color_space(cs), Err(err::INVALID_HANDLE));
        assert_eq!(g.delete_color_space(g.stock(20)), Ok(()));
        assert!(g.color_space(g.stock(20)).is_ok());
    }
}
