//! Bitmaps for metafiles (P11, D1312): what a DC shows as a DIB for a record,
//! a mask, a pattern brush's pixels, and a DIB as a bitmap to draw from.

use crate::imports::ProcessHeap;
use crate::ptr::{self, GuestPtr};
use crate::{call_e, raw, s};
use alloc::vec::Vec;
use metafile::dib::{DIB_PAL_COLORS, DIB_RGB_COLORS, Dib};
use metafile::op::P;
use nt_types::abi::Bitmap;
use nt_types::narrow;
use nt_types::window::{self as op, PatternHead, gdi_dc as d, gdi_ext as x};

pub type List<T> = Vec<T, ProcessHeap>;
pub type Bytes = List<u8>;

pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
pub const ERROR_INVALID_PARAMETER: u32 = 87;
pub const SRCCOPY: u32 = metafile::emf::SRCCOPY;
/// The largest side a picture is taken with.
const MAX_SIDE: i32 = 1 << 15;
/// The most pixels one has: a gigabyte.
const MAX_PIXELS: i64 = 1 << 28;

pub fn list<T>() -> List<T> {
    Vec::new_in(ProcessHeap::new())
}

/// `n` zero bytes; `None` without memory.
pub fn zeroed(n: usize) -> Option<Bytes> {
    let mut b = list();
    b.try_reserve_exact(n).ok()?;
    b.resize(n, 0);
    Some(b)
}

/// `b` copied.
pub fn owned(b: &[u8]) -> Option<Bytes> {
    let mut v = list();
    append(&mut v, b).then_some(v)
}

/// `b` after what `v` has; false without memory.
pub fn append(v: &mut Bytes, b: &[u8]) -> bool {
    let fits = v.try_reserve(b.len()).is_ok();
    if fits {
        v.extend_from_slice(b);
    }
    fits
}

pub fn push<T>(v: &mut List<T>, item: T) -> bool {
    let fits = v.try_reserve(1).is_ok();
    if fits {
        v.push(item);
    }
    fits
}

/// A BITMAPINFO of an uncompressed bitmap whose rows go up; one of one bit a
/// pixel has the colours `table`, as RGBQUADs.
fn info(w: i32, h: i32, bpp: u32, table: [u32; 2]) -> [u32; 12] {
    [40, w as u32, h as u32, 1 | bpp << 16, 0, 0, 0, 0, 0, 0, table[0], table[1]]
}

/// A row's length in a DIB.
fn stride(w: i32, bpp: u32) -> usize {
    (w as usize * bpp as usize).div_ceil(32) * 4
}

fn as_bytes(info: &[u32; 12]) -> [u8; 48] {
    let mut b = [0; 48];
    for (d, v) in b.as_chunks_mut::<4>().0.iter_mut().zip(info) {
        *d = v.to_le_bytes();
    }
    b
}

/// A DIB section selected into a memory DC of its own.
#[derive(Debug)]
pub struct Canvas {
    pub hdc: u64,
    bitmap: u64,
    before: u64,
    bits: u64,
    w: i32,
    h: i32,
    bpp: u32,
}

impl Canvas {
    /// `w` by `h` pixels of 32 bits, or of one bit with black for 0 and white
    /// for 1.
    pub fn new(w: i32, h: i32, mono: bool) -> Option<Canvas> {
        let sides = (1..=MAX_SIDE).contains(&w) && (1..=MAX_SIDE).contains(&h);
        if !sides || i64::from(w) * i64::from(h) > MAX_PIXELS {
            return None;
        }
        let bpp = if mono { 1 } else { 32 };
        let mut info = info(w, h, bpp, [0, 0xFF_FFFF]);
        let mut bits = 0u64;
        let out = narrow(ptr::addr_of(&mut bits));
        let none = narrow(0);
        let bitmap = crate::CreateDIBSection(none, narrow(ptr::addr_of(&mut info)), 0, out, none, 0);
        let hdc = if bitmap != 0 { crate::CreateCompatibleDC(none) } else { 0 };
        let mut c = Canvas { hdc, bitmap, before: 0, bits, w, h, bpp };
        if hdc == 0 {
            return None;
        }
        c.before = crate::SelectObject(narrow(hdc), narrow(bitmap));
        Some(c)
    }

    fn len(&self) -> usize {
        stride(self.w, self.bpp) * self.h as usize
    }

    pub fn bits(&self) -> &[u8] {
        ptr::bytes(self.bits, self.len())
    }

    /// The rows `b`, which has as many bytes; `top_down`: from the top.
    pub fn set(&mut self, b: &[u8], top_down: bool) {
        let row = stride(self.w, self.bpp);
        for (y, line) in b.chunks_exact(row).take(self.h as usize).enumerate() {
            let y = if top_down { self.h as usize - 1 - y } else { y };
            ptr::copy(self.bits + (y * row) as u64, line.as_ptr() as u64, row as u64);
        }
    }

    /// All pixels to the byte `v`.
    pub fn fill(&mut self, v: u8) {
        ptr::fill(self.bits, self.len() as u64, v);
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        if self.hdc != 0 {
            if self.before != 0 {
                crate::SelectObject(narrow(self.hdc), narrow(self.before));
            }
            crate::DeleteDC(narrow(self.hdc));
        }
        if self.bitmap != 0 {
            crate::DeleteObject(narrow(self.bitmap));
        }
    }
}

/// Pixels with the header a record has for them.
#[derive(Debug)]
pub struct Picture {
    info: [u8; 48],
    bits: Canvas,
    pub w: i32,
    pub h: i32,
}

impl Picture {
    pub fn dib(&self) -> Option<Dib<'_>> {
        Dib::new(&self.info, self.bits.bits(), DIB_RGB_COLORS)
    }

    /// What `c` holds.
    pub fn of(c: Canvas) -> Picture {
        Picture { info: as_bytes(&info(c.w, c.h, c.bpp, [0, 0xFF_FFFF])), w: c.w, h: c.h, bits: c }
    }
}

/// The transform `which` of `hdc`: eM11, eM12, eM21, eM22, eDx, eDy.
pub fn transform(hdc: u64, which: u64) -> Option<[f32; 6]> {
    let mut m = [0f32; 6];
    let (ok, _) = raw(op::GDI_DC, &[x::GET_TRANSFORM, hdc, which, ptr::addr_of(&mut m)]);
    (ok != 0).then_some(m)
}

/// The nearest integer; what is far outside the range of one is its end.
pub fn round(v: f64) -> i32 {
    (if v < 0.0 { v - 0.5 } else { v + 0.5 }) as i32
}

fn bitmap(h: u64) -> Option<Bitmap> {
    let mut b = Bitmap::default();
    let (n, _) = raw(op::GDI_OBJECT, &[h, size_of::<Bitmap>() as u64, ptr::addr_of(&mut b), 0]);
    (n != 0).then_some(b)
}

/// COLORREF to RGBQUAD.
fn quad(color: u32) -> u32 {
    color.swap_bytes() >> 8
}

/// The rectangle of `src` from the logical point `from` on, `size` logical
/// units large, in the source's own pixels. A monochrome bitmap keeps its one
/// bit a pixel: `colors` are the target DC's text and background colours,
/// which its 0s and 1s become.
pub fn grab(src: u64, from: P, size: P, colors: [u32; 2]) -> Result<Picture, u32> {
    let m = transform(src, x::WORLD_TO_DEVICE).filter(|_| !crate::record::is_meta(src)).ok_or(ERROR_INVALID_HANDLE)?;
    // Learn: a rotated or sheared source is an error.
    if m[1] != 0.0 || m[2] != 0.0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let side = |len: i32, scale: f32| round(f64::from(len) * f64::from(scale)).saturating_abs().max(1);
    let (w, h) = (side(size.0, m[0]), side(size.1, m[3]));
    let (selected, _) = raw(op::GDI_DC, &[d::CURRENT_OBJECT, src, 7]);
    let mono = bitmap(selected).is_some_and(|b| b.planes == 1 && b.bits_pixel == 1);
    let c = Canvas::new(w, h, mono).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
    let args = [c.hdc, 0, 0, s(w), s(h), src, s(from.0), s(from.1), s(size.0), s(size.1), u64::from(SRCCOPY), 1];
    /// COLORONCOLOR: no pixel is mixed from others.
    const COLORONCOLOR: i32 = 3;
    crate::dc::SetStretchBltMode(narrow(c.hdc), COLORONCOLOR);
    let (ok, e) = call_e(op::GDI_BLT, &args);
    if ok == 0 {
        return Err(e);
    }
    let mut p = Picture::of(c);
    if mono {
        p.info = as_bytes(&info(w, h, 1, colors.map(quad)));
    }
    Ok(p)
}

/// The monochrome bitmap of a MaskBlt or PlgBlt as a DIB: black for 0.
#[derive(Debug)]
pub struct Mask {
    info: [u8; 48],
    bits: Bytes,
}

impl Mask {
    pub fn new(h: u64) -> Result<Mask, u32> {
        let b = bitmap(h).ok_or(ERROR_INVALID_HANDLE)?;
        if b.planes != 1 || b.bits_pixel != 1 {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let c = Canvas::new(1, 1, true).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let len = stride(b.width, 1) * b.height as usize;
        let mut bits = zeroed(len).ok_or(ERROR_NOT_ENOUGH_MEMORY)?;
        let mut head = info(b.width, b.height, 1, [0, 0xFF_FFFF]);
        let (to, about) = (bits.as_mut_ptr() as u64, ptr::addr_of(&mut head));
        let (n, e) = raw(op::GDI_GET_DIBITS, &[c.hdc, h, 0, b.height as u64, to, about, 0]);
        if n == 0 {
            return Err(e);
        }
        Ok(Mask { info: as_bytes(&info(b.width, b.height, 1, [0, 0xFF_FFFF])), bits })
    }

    pub fn dib(&self) -> Option<Dib<'_>> {
        Dib::new(&self.info, &self.bits, DIB_RGB_COLORS)
    }
}

/// A pattern brush's pixels as a DIB.
#[derive(Debug)]
pub struct Pattern {
    info: Bytes,
    bits: Bytes,
    usage: u32,
    /// Its 0s and 1s are the DC's text and background colours.
    pub mono: bool,
}

impl Pattern {
    /// Those of `brush`; `None` for another object, and without memory.
    pub fn of(brush: u64) -> Option<Pattern> {
        let (n, _) = raw(op::GDI_DC, &[x::BRUSH_PATTERN, brush, 0, 0]);
        let mut b = zeroed(n as usize).filter(|b| b.len() > size_of::<PatternHead>())?;
        let at = b.as_mut_ptr() as u64;
        if raw(op::GDI_DC, &[x::BRUSH_PATTERN, brush, at, n]).0 != n {
            return None;
        }
        let head = GuestPtr::<PatternHead>::new(at).read();
        let (w, h) = (head.width as i32, head.height as i32);
        let mono = head.mono != 0;
        // A palette's indices, 8 bits each with a table of words that names
        // them; colours in 32 bits.
        let (bpp, usage) = match (mono, head.indices != 0) {
            (true, _) => (1, DIB_RGB_COLORS),
            (_, true) => (8, DIB_PAL_COLORS),
            _ => (32, DIB_RGB_COLORS),
        };
        let used = if bpp == 8 { 40 } else { 48 };
        let mut about = owned(&as_bytes(&info(w, h, bpp, [0, 0xFF_FFFF]))[..used])?;
        if bpp == 8 {
            for i in 0..256u16 {
                append(&mut about, &i.to_le_bytes()).then_some(())?;
            }
        }
        let row = stride(w, bpp);
        let mut bits = zeroed(row * h as usize)?;
        let cells = b[size_of::<PatternHead>()..].as_chunks::<4>().0;
        for (i, c) in cells.iter().enumerate().take(w as usize * h as usize) {
            let (px, y) = (i % w as usize, i / w as usize);
            let line = &mut bits[(h as usize - 1 - y) * row..][..row];
            match bpp {
                1 => line[px / 8] |= (c[0] & 1) << (7 - px % 8),
                8 => line[px] = c[0],
                _ => line[4 * px..4 * px + 4].copy_from_slice(c),
            }
        }
        Some(Pattern { info: about, bits, usage, mono })
    }

    pub fn dib(&self) -> Option<Dib<'_>> {
        Dib::new(&self.info, &self.bits, self.usage)
    }
}

/// `d` as a monochrome bitmap: each bit is as the DIB has it.
pub fn mono_bitmap(d: &Dib) -> u64 {
    let Some(row) = d.stride().filter(|_| d.bpp == 1) else { return 0 };
    let (row, h) = (row as usize, d.height as usize);
    let to = (d.width as usize).div_ceil(16) * 2;
    let Some(mut bits) = to.checked_mul(h).and_then(zeroed) else { return 0 };
    for (y, line) in bits.chunks_exact_mut(to).enumerate() {
        let y = if d.top_down { y } else { h - 1 - y };
        line.copy_from_slice(&d.bits[y * row..][..to]);
    }
    crate::CreateBitmap(d.width as i32, d.height as i32, 1, 1, narrow(bits.as_mut_ptr() as u64))
}
