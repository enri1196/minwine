//! Images as one-bit masks (D1314): what GrayString and DrawState's grayed,
//! disabled and one-colour images are made of. A memory DC holds the image in
//! black on white; its black pixels then take a brush's colour on the target
//! and its white ones leave the target alone.

use crate::old::call_e;
use crate::old::ptr;
use nt_types::window::{self as op, gdi_dc, gdi_text as t};

const OBJ_FONT: u64 = 6;
const SRCCOPY: u64 = 0x00CC_0020;
const WHITENESS: u64 = 0x00FF_0062;
/// DPo: the brush or'd into the destination.
const PATTERN_OR: u64 = 0x00FA_0089;
/// PSDPxax: the brush where the source is black, else the destination.
const BRUSH_THROUGH_BLACK: u64 = 0x00B8_074A;
const WHITE: u64 = 0x00FF_FFFF;
/// The largest side of a mask: GDI's own coordinates end at 2^27.
const MAX_SIDE: i32 = 0x4000;

fn s(v: i32) -> u64 {
    i64::from(v) as u64
}

pub(crate) fn delete(object: u64) {
    let mut free = op::FreeBits::default();
    call_e(op::GDI_DELETE, &[object, ptr::addr_of(&mut free)]);
}

/// `object` selected into `hdc`: the one before.
pub(crate) fn select(hdc: u64, object: u64) -> u64 {
    let mut free = op::FreeBits::default();
    call_e(op::GDI_SELECT, &[hdc, object, ptr::addr_of(&mut free)]).0
}

/// A memory DC with a bitmap of its own, both gone with this value.
pub(crate) struct Canvas {
    pub hdc: u64,
    bitmap: u64,
    old: u64,
    size: (i32, i32),
}

impl Canvas {
    /// A white canvas compatible with `hdc` and with its font: one bit deep,
    /// or as deep as `hdc`. `None` for no size, a size past [`MAX_SIDE`], or
    /// without memory.
    pub(crate) fn new(hdc: u64, size: (i32, i32), mono: bool) -> Option<Canvas> {
        if !(1..=MAX_SIDE).contains(&size.0) || !(1..=MAX_SIDE).contains(&size.1) {
            return None;
        }
        let (w, h) = (s(size.0), s(size.1));
        let mem = call_e(op::GDI_CREATE_DC, &[hdc]).0;
        if mem == 0 {
            return None;
        }
        let bitmap = if mono {
            call_e(op::GDI_CREATE_BITMAP, &[w, h, 1, 1, 0]).0
        } else {
            call_e(op::GDI_COMPAT_BITMAP, &[hdc, w, h]).0
        };
        let old = if bitmap == 0 { 0 } else { select(mem, bitmap) };
        let c = Canvas { hdc: mem, bitmap, old, size };
        if old == 0 {
            return None;
        }
        let font = call_e(op::GDI_DC, &[gdi_dc::CURRENT_OBJECT, hdc, OBJ_FONT]).0;
        if font != 0 {
            select(mem, font);
        }
        call_e(op::GDI_PATBLT, &[mem, 0, 0, w, h, WHITENESS]);
        Some(c)
    }

    /// This canvas's image in one bit: white stays white, every other
    /// colour is black.
    pub(crate) fn into_mono(self) -> Option<Canvas> {
        let m = Canvas::new(self.hdc, self.size, true)?;
        // A colour source's pixels of its DC's background colour become
        // white, the others black.
        call_e(op::GDI_TEXT, &[t::STATE, self.hdc, 1, 1, WHITE]);
        let (w, h) = (s(self.size.0), s(self.size.1));
        let ok = call_e(op::GDI_BLT, &[m.hdc, 0, 0, w, h, self.hdc, 0, 0, w, h, SRCCOPY, 0]).0;
        (ok != 0).then_some(m)
    }

    /// Every second pixel white.
    pub(crate) fn dither(&self) -> bool {
        // CreateBitmap's rows are of two bytes.
        let mut rows = [0u16; 8];
        for (i, r) in rows.iter_mut().enumerate() {
            *r = if i & 1 == 0 { 0x5555 } else { 0xAAAA };
        }
        let bits = call_e(op::GDI_CREATE_BITMAP, &[8, 8, 1, 1, ptr::addr_of(&mut rows)]).0;
        if bits == 0 {
            return false;
        }
        let brush = call_e(op::GDI_DC, &[gdi_dc::PATTERN, bits]).0;
        let old = if brush == 0 { 0 } else { select(self.hdc, brush) };
        let (w, h) = (s(self.size.0), s(self.size.1));
        let ok = old != 0 && call_e(op::GDI_PATBLT, &[self.hdc, 0, 0, w, h, PATTERN_OR]).0 != 0;
        if old != 0 {
            select(self.hdc, old);
        }
        if brush != 0 {
            delete(brush);
        }
        delete(bits);
        ok
    }

    /// The black pixels of this one-bit canvas in `brush` at `x`, `y` of
    /// `hdc`; the rest of `hdc` stays.
    pub(crate) fn stamp(&self, hdc: u64, x: i32, y: i32, brush: u64) -> bool {
        let old = select(hdc, brush);
        if old == 0 {
            return false;
        }
        let set = |which: u64, v: u64| call_e(op::GDI_TEXT, &[t::STATE, hdc, which, 1, v]).0;
        let (text, back) = (set(0, 0), set(1, WHITE));
        let (w, h) = (s(self.size.0), s(self.size.1));
        let ok = call_e(op::GDI_BLT, &[hdc, s(x), s(y), w, h, self.hdc, 0, 0, w, h, BRUSH_THROUGH_BLACK, 0]).0;
        set(0, text);
        set(1, back);
        select(hdc, old);
        ok != 0
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        if self.old != 0 {
            select(self.hdc, self.old);
        }
        let mut free = op::FreeBits::default();
        call_e(op::GDI_DELETE_DC, &[self.hdc, ptr::addr_of(&mut free)]);
        if self.bitmap != 0 {
            delete(self.bitmap);
        }
    }
}
