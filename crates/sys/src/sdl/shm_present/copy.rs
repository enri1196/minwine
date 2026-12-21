//! The wl_shm presenter's copy (D1028): a region of a window's buffer
//! written from the frame through a [`Mapping`], in safe Rust over the
//! mapped bytes. Pixels are 32-bit little-endian words (`0xAARRGGBB`), the
//! layout of both the frame and `wl_shm`'s ARGB8888 and XRGB8888.

use super::plan::{Mapping, Rect};

/// Opaque black, the `fit` borders' colour in either format (D342, D443).
pub(crate) const BLACK: [u8; 4] = [0, 0, 0, 0xFF];

/// A window buffer: `width` x `height` pixels, rows `width * 4` bytes
/// apart.
pub(crate) struct Target<'a> {
    pub bytes: &'a mut [u8],
    pub width: i32,
    pub height: i32,
}

/// A frame: `width` x `height` pixels, rows `width * 4` bytes apart.
#[derive(Clone, Copy)]
pub(crate) struct Source<'a> {
    pub pixels: &'a [u8],
    pub width: u32,
    pub height: u32,
}

/// Write `region` of `t` from `s` through `m`: image pixels from the frame,
/// border pixels opaque black. With `force_alpha` every image pixel's alpha
/// byte is `0xFF` (an opaque frame in a buffer with alpha: what SDL's
/// XRGB-to-ARGB blit did); else the frame's bytes are copied as they are
/// (premultiplied alpha kept). The region is clipped to the buffer; `t` and
/// `s` must have the sizes `m` was made for, with all their bytes.
pub(crate) fn render(t: &mut Target<'_>, s: Source<'_>, m: &Mapping, region: Rect, force_alpha: bool) {
    let region = region.intersect(&Rect::full(t.width, t.height));
    if region.is_empty() {
        return;
    }
    let stride = t.width as usize * 4;
    let src_stride = s.width as usize * 4;
    let image = m.image();
    // The region's columns inside the image, and the frame column of each.
    let cols = Rect { y0: 0, y1: 1, ..region }.intersect(&Rect { y0: 0, y1: 1, ..image });
    let columns: Vec<usize> = if cols.is_empty() || m.one_to_one() {
        Vec::new()
    } else {
        (cols.x0..cols.x1).map(|x| m.source_x(x) as usize * 4).collect()
    };
    let mut last_row: Option<i32> = None;
    for y in region.y0..region.y1 {
        let row = y as usize * stride;
        let in_image = y >= image.y0 && y < image.y1 && !cols.is_empty();
        // Borders of this row: the region outside the image's columns, or
        // all of it on a row outside the image.
        let (bx0, bx1) = if in_image { (cols.x0, cols.x1) } else { (region.x1, region.x1) };
        fill(&mut t.bytes[row..row + stride], region.x0, bx0.max(region.x0), BLACK);
        fill(&mut t.bytes[row..row + stride], bx1.min(region.x1).max(region.x0), region.x1, BLACK);
        if !in_image {
            continue;
        }
        let sy = m.source_y(y);
        let (a, b) = (cols.x0 as usize * 4, cols.x1 as usize * 4);
        if m.one_to_one() {
            let from = sy as usize * src_stride + (cols.x0 - image.x0) as usize * 4;
            let dst = &mut t.bytes[row + a..row + b];
            dst.copy_from_slice(&s.pixels[from..from + (b - a)]);
            if force_alpha {
                opaque(dst);
            }
            continue;
        }
        // A row showing the same frame row as the row above, written just
        // before: copied from it.
        if let Some(prev) = last_row.filter(|&p| p == y - 1 && m.source_y(p) == sy) {
            let up = prev as usize * stride;
            t.bytes.copy_within(up + a..up + b, row + a);
            last_row = Some(y);
            continue;
        }
        let line = &s.pixels[sy as usize * src_stride..sy as usize * src_stride + src_stride];
        let dst = &mut t.bytes[row + a..row + b];
        for (px, &sx) in dst.as_chunks_mut::<4>().0.iter_mut().zip(&columns) {
            px.copy_from_slice(&line[sx..sx + 4]);
        }
        if force_alpha {
            opaque(dst);
        }
        last_row = Some(y);
    }
}

/// Columns `[x0, x1)` of one buffer row set to `px`.
fn fill(row: &mut [u8], x0: i32, x1: i32, px: [u8; 4]) {
    if x1 <= x0 {
        return;
    }
    for p in row[x0 as usize * 4..x1 as usize * 4].as_chunks_mut::<4>().0 {
        *p = px;
    }
}

/// Every pixel's alpha byte set to `0xFF`.
fn opaque(pixels: &mut [u8]) {
    for p in pixels.as_chunks_mut::<4>().0 {
        p[3] = 0xFF;
    }
}
