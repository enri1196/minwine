//! Fonts and the DC's text state (M9 Task 26, D385). Fonts are LOGFONTs
//! here; the runtime realizes them on the system's fonts (`crates/text`)
//! and hands back coverage to draw.

use nt_types::abi::{LogFontA, LogFontW, Plain};

use super::*;
use crate::blit::{self, Coverage};

/// [`Gdi::text_state`]'s values.
pub mod state {
    pub const TEXT_COLOR: u32 = 0;
    pub const BK_COLOR: u32 = 1;
    pub const BK_MODE: u32 = 2;
    pub const TEXT_ALIGN: u32 = 3;
}

/// Work on a surface: its clip rectangles in surface coordinates and the
/// offset from DC to surface coordinates.
pub type SurfaceFn<'a> = &'a mut dyn FnMut(&mut Surface, &[Rect], (i32, i32)) -> Result<Rect, Fault>;

/// SetBkMode's modes.
const TRANSPARENT: u32 = 1;
const OPAQUE: u32 = 2;

impl Gdi {
    /// CreateFontIndirectW: the LOGFONTW as given; GetObjectA's copy has
    /// the face as ASCII (other characters as `?`).
    pub fn create_font(&mut self, lw: &LogFontW) -> Result<Handle, Failed> {
        let mut la = LogFontA {
            height: lw.height,
            width: lw.width,
            escapement: lw.escapement,
            orientation: lw.orientation,
            weight: lw.weight,
            italic: lw.italic,
            underline: lw.underline,
            strike_out: lw.strike_out,
            char_set: lw.char_set,
            out_precision: lw.out_precision,
            clip_precision: lw.clip_precision,
            quality: lw.quality,
            pitch_and_family: lw.pitch_and_family,
            face_name: [0; 32],
        };
        for (d, &c) in la.face_name.iter_mut().zip(&lw.face_name[..31]).take_while(|(_, c)| **c != 0) {
            *d = if c < 0x80 { c as u8 } else { b'?' };
        }
        // Each answer is the structure, then zeros to 128 bytes.
        let mut w = [0u8; 128];
        lw.write_to(&mut w);
        let mut a = [0u8; 128];
        la.write_to(&mut a);
        self.add(Object::Font { w: Box::new(w), a: Box::new(a) })
    }

    /// The LOGFONTW of a font object: the start of GetObjectW's answer
    /// (the stock fonts' answers go on past it with r2's bytes).
    pub fn logfont(&self, h: Handle) -> Option<LogFontW> {
        match self.obj(h) {
            Some(Object::Font { w, .. }) => Some(LogFontW::read_from(w.as_slice()).expect("128 bytes")),
            _ => None,
        }
    }

    /// The LOGFONTW of the font selected in `hdc`.
    pub fn dc_logfont(&self, hdc: Handle) -> Result<LogFontW, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        self.logfont(dc.font).or_else(|| self.logfont(self.stock[13])).ok_or(err::INVALID_HANDLE)
    }

    /// Get (`set` None) or set one value of the DC's text state; the value
    /// is the previous one. A bad DC is ERROR_INVALID_HANDLE (the caller
    /// answers CLR_INVALID or 0); a mode other than TRANSPARENT or OPAQUE
    /// is ERROR_INVALID_PARAMETER.
    pub fn text_state(&mut self, hdc: Handle, which: u32, set: Option<u32>) -> Result<u32, Failed> {
        if which == state::BK_MODE && set.is_some_and(|m| m != TRANSPARENT && m != OPAQUE) {
            return Err(err::INVALID_PARAMETER);
        }
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        let slot = match which {
            state::TEXT_COLOR => &mut dc.text_color,
            state::BK_COLOR => &mut dc.bk_color,
            state::BK_MODE => &mut dc.bk_mode,
            state::TEXT_ALIGN => &mut dc.text_align,
            _ => return Err(err::INVALID_PARAMETER),
        };
        let old = *slot;
        if let Some(v) = set {
            *slot = v;
        }
        Ok(old)
    }

    /// Run `f` on `hdc`'s surface with its clip rectangles in surface
    /// coordinates and the offset from DC to surface coordinates.
    pub fn on_surface(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        f: SurfaceFn,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        match &dc.kind {
            DcKind::Screen if dc.more.info => Ok(()),
            DcKind::Screen | DcKind::Meta { .. } => Err(err::NOT_SUPPORTED),
            DcKind::Memory => {
                let b = self.bitmap(dc.bitmap).ok_or(err::INVALID_HANDLE)?;
                let clip = Self::clip_of(&dc, b.layout.bounds())?;
                let b = self.bitmap_mut(dc.bitmap).expect("bitmap");
                let (layout, pixel) = (b.layout, b.pixel.clone());
                let result = match &mut b.store {
                    Store::Owned(v) => f(&mut Surface { layout, pixel: &pixel, bits: v }, &clip, (0, 0)),
                    Store::Guest { base, len } => {
                        let mut g = GuestBits { mem, base: *base, len: *len };
                        f(&mut Surface { layout, pixel: &pixel, bits: &mut g }, &clip, (0, 0))
                    }
                };
                let changed = result.map_err(|_| err::INVALID_PARAMETER)?;
                if dc.more.bounds_on {
                    self.drawn(hdc, changed);
                }
                Ok(())
            }
            DcKind::Window(w) => {
                let (ox, oy) = w.origin;
                let target = if w.root != 0 { w.root } else { w.hwnd };
                let mut refused = None;
                let res = frames.frame(target, &mut |s: &mut Surface| {
                    let clip: Vec<Rect> = match Self::clip_of(&dc, s.layout.bounds().offset(-ox, -oy)) {
                        Ok(c) => c.into_iter().map(|c| c.offset(ox, oy)).collect(),
                        Err(e) => {
                            refused = Some(e);
                            return Ok(Rect::default());
                        }
                    };
                    f(s, &clip, (ox, oy))
                });
                if let Some(e) = refused {
                    return Err(e.into());
                }
                match res {
                    None => Err(err::INVALID_HANDLE),
                    Some(Err(_)) => Err(err::INVALID_PARAMETER),
                    Some(Ok(changed)) => {
                        if dc.more.bounds_on {
                            self.drawn(hdc, changed.offset(-ox, -oy));
                        }
                        Ok(())
                    }
                }
            }
        }
    }

    /// ExtTextOut's drawing: `opaque` filled with the background colour
    /// first, then the text colour through `cov`; both within `clip` when
    /// given (ETO_CLIPPED), all in DC coordinates.
    pub fn draw_text(
        &mut self,
        hdc: Handle,
        mem: &dyn GuestMemory,
        frames: &dyn Frames,
        cov: &Coverage,
        opaque: Option<Rect>,
        clip: Option<Rect>,
    ) -> Result<(), Failed> {
        let dc = self.live_dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let (text, bk) = (self.rgb_in(dc, dc.text_color), self.rgb_in(dc, dc.bk_color));
        if let Some(r) = opaque {
            let r = match clip {
                Some(c) => r.normalized().intersect(&c.normalized()),
                None => r.normalized(),
            };
            if !r.is_empty() {
                self.draw(hdc, mem, frames, r, 0xF0, Some(Brush::Solid(bk)), None)?;
            }
        }
        if cov.width <= 0 || cov.height <= 0 {
            return Ok(());
        }
        let extra = clip.map(|c| c.normalized());
        if matches!(self.dc(hdc).map(|d| &d.kind), Some(DcKind::Meta { .. })) {
            let r =
                Rect::new(cov.left, cov.top, cov.left.saturating_add(cov.width), cov.top.saturating_add(cov.height));
            self.cover(hdc, extra.map_or(r, |c| r.intersect(&c)));
            return Ok(());
        }
        self.on_surface(hdc, mem, frames, &mut |s, clips, (ox, oy)| {
            let clips: Vec<Rect> = match extra {
                Some(e) => clips.iter().map(|c| c.intersect(&e.offset(ox, oy))).filter(|c| !c.is_empty()).collect(),
                None => clips.to_vec(),
            };
            let moved = Coverage { left: cov.left + ox, top: cov.top + oy, ..*cov };
            blit::blend(s, &moved, &clips, text)
        })
    }
}
