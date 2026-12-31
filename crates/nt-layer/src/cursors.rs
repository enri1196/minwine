//! M9 Task 26 (D369): cursors and icons, the process's USER objects of
//! those kinds, and the system cursors and icons minwine draws itself.
//!
//! An object holds Windows' two planes in device-bitmap layout (rows
//! word-aligned, top-down): a 1-bpp mask (AND above XOR for a monochrome
//! image, so twice the height) and, for a colour image, a 32-bpp colour
//! plane (0x00RRGGBB, black where the mask is set; 0xAARRGGBB, straight
//! alpha, for an image with per-pixel alpha, D441). The system images are
//! drawn here from simple shapes with Windows' sizes, kinds and hot spots
//! (run r3 of `m9_focus_probe`) and minwine's own pixels: nothing is taken
//! from Windows, Wine or ReactOS (D1).

use nt_types::abi::{BitmapCoreHeader, BitmapInfoHeader, Plain};
use std::collections::HashMap;

use crate::marks::Mark;

pub mod png;

pub const INVALID_CURSOR: u32 = 1402;
pub const INVALID_ICON: u32 = 1414;
pub const RESOURCE_DATA_NOT_FOUND: u32 = 1812;
pub const RESOURCE_TYPE_NOT_FOUND: u32 = 1813;
pub const RESOURCE_NAME_NOT_FOUND: u32 = 1814;

/// The system cursors (IDC_*) and icons (IDI_*).
pub const SYSTEM_CURSORS: [u32; 14] =
    [32512, 32513, 32514, 32515, 32516, 32642, 32643, 32644, 32645, 32646, 32648, 32649, 32650, 32651];
pub const SYSTEM_ICONS: [u32; 7] = [32512, 32513, 32514, 32515, 32516, 32517, 32518];

/// A cursor or icon image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub icon: bool,
    pub hot: (i32, i32),
    pub width: i32,
    /// The image's height (the mask is twice this without a colour plane).
    pub height: i32,
    pub mask: Vec<u8>,
    pub color: Option<Vec<u8>>,
    /// The colour plane's top bytes are per-pixel alpha (a 32-bpp
    /// resource image with alpha, or a PNG image, D441): drawn blended,
    /// the mask aside.
    pub alpha: bool,
}

/// Bytes per row of a 1-bpp and a 32-bpp device bitmap.
pub fn mono_stride(w: i32) -> usize {
    (w.max(0) as usize).div_ceil(16) * 2
}

impl Image {
    pub fn mask_height(&self) -> i32 {
        if self.color.is_some() { self.height } else { 2 * self.height }
    }

    fn mask_bit(&self, x: i32, y: i32) -> bool {
        let s = mono_stride(self.width);
        self.mask.get(y as usize * s + (x as usize >> 3)).is_some_and(|b| b & (0x80 >> (x & 7)) != 0)
    }

    fn color_at(&self, x: i32, y: i32) -> u32 {
        let i = 4 * (y as usize * self.width as usize + x as usize);
        self.color.as_ref().and_then(|c| c.get(i..i + 4)).map_or(0, |b| u32::from_le_bytes(b.try_into().expect("4")))
    }

    /// The image as ARGB pixels (top-down, 0xAARRGGBB little-endian,
    /// straight alpha) for a native cursor (D369): a monochrome image's
    /// AND/XOR pairs are transparent (1, 0), black (0, 0), white (0, 1),
    /// and the inverting (1, 1), which Wayland has no way to show, black.
    /// An image with alpha keeps it (D441).
    pub fn argb(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 * (self.width * self.height) as usize);
        for y in 0..self.height {
            for x in 0..self.width {
                let v = if self.alpha {
                    self.color_at(x, y)
                } else if self.color.is_some() {
                    if self.mask_bit(x, y) { 0 } else { 0xFF00_0000 | self.color_at(x, y) }
                } else {
                    match (self.mask_bit(x, y), self.mask_bit(x, y + self.height)) {
                        (true, false) => 0,
                        (false, true) => 0xFFFF_FFFF,
                        _ => 0xFF00_0000,
                    }
                };
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    /// Nothing of it can be seen.
    fn blank(&self) -> bool {
        self.argb().as_chunks::<4>().0.iter().all(|p| p[3] == 0)
    }

    /// The image at another size (nearest pixels, the hot spot scaled):
    /// CopyImage and LoadImage at a size (run r3 icon-info-copy16).
    pub fn scaled(&self, w: i32, h: i32) -> Image {
        let (w, h) = (if w > 0 { w } else { self.width }, if h > 0 { h } else { self.height });
        if (w, h) == (self.width, self.height) {
            return self.clone();
        }
        let sx = |x: i32| x * self.width / w;
        let sy = |y: i32| y * self.height / h;
        let mut out = Canvas::new(w, h, self.color.is_some());
        for y in 0..h {
            for x in 0..w {
                if self.color.is_some() {
                    out.set(x, y, !self.mask_bit(sx(x), sy(y)), self.color_at(sx(x), sy(y)));
                } else {
                    let and = self.mask_bit(sx(x), sy(y));
                    let xor = self.mask_bit(sx(x), sy(y) + self.height);
                    out.set_mono(x, y, and, xor);
                }
            }
        }
        let hot = (self.hot.0 * w / self.width.max(1), self.hot.1 * h / self.height.max(1));
        Image { alpha: self.alpha, ..out.image(self.icon, hot) }
    }

    /// The colour plane premultiplied by its alpha (B, G, R, A bytes), as
    /// GdiAlphaBlend's AC_SRC_ALPHA takes it; `None` without alpha.
    pub fn premultiplied(&self) -> Option<Vec<u8>> {
        if !self.alpha {
            return None;
        }
        let c = self.color.as_ref()?;
        let mut out = Vec::with_capacity(c.len());
        for p in c.as_chunks::<4>().0 {
            let a = u32::from(p[3]);
            let m = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
            out.extend_from_slice(&[m(p[0]), m(p[1]), m(p[2]), p[3]]);
        }
        Some(out)
    }
}

/// The resource an image was loaded from (GetIconInfoEx, D1314).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// The module's base; 0 for a system image.
    pub module: u64,
    /// An integer resource's id, else 0.
    pub id: u16,
    /// The resource's name when it has no id.
    pub name: Vec<u16>,
}

#[derive(Debug)]
struct Object {
    image: Image,
    /// [`Image::blank`], which is asked for at every look at the message queue.
    blank: bool,
    origin: Option<Origin>,
    /// Shared (LR_SHARED, the system's): destroying it leaves it alive.
    shared: bool,
    /// Destroyed while it was the current cursor: it goes when it stops
    /// being current.
    doomed: bool,
}

#[derive(Debug, Default)]
struct Slot {
    generation: u32,
    value: Option<Object>,
}

/// The process's cursors and icons, the current cursor and the cursor's
/// display count.
#[derive(Debug, Default)]
pub struct Cursors {
    slots: Vec<Slot>,
    /// A WoW64 process's handles ([`Mark`]).
    wow64: bool,
    system: HashMap<(bool, u32), u64>,
    /// System cursors that SetSystemCursor changed.
    replaced: Vec<u64>,
    /// SetCursor's cursor (0: none).
    pub current: u64,
    /// ShowCursor's display count (0 with a mouse, D369).
    pub show_count: i32,
    /// What the native cursor shows now: the object and whether it is
    /// visible (None before the first change).
    pub native: Option<(u64, bool)>,
    /// SetCursor was called: from then on a null current cursor is no
    /// cursor (before it the pointer keeps the desktop's, D369).
    pub chosen: bool,
}

const MARK: Mark = Mark { wide: 0x4d55, narrow: 2 };

impl Cursors {
    /// The process runs 32-bit code: its handles fit 32 bits ([`Mark`]).
    pub fn set_wow64(&mut self) {
        self.wow64 = true;
    }

    /// Add an object.
    pub fn create(&mut self, image: Image, shared: bool) -> Result<u64, u32> {
        let i = self.slots.iter().position(|s| s.value.is_none()).unwrap_or(self.slots.len());
        if i == self.slots.len() {
            if i >= 65535 {
                return Err(8);
            }
            self.slots.push(Slot { generation: 1, value: None });
        }
        let s = &mut self.slots[i];
        let blank = image.blank();
        s.value = Some(Object { image, blank, origin: None, shared, doomed: false });
        Ok(MARK.handle(self.wow64, i, s.generation))
    }

    fn index(&self, h: u64) -> Option<usize> {
        let i = MARK.slot(self.wow64, h)?;
        let s = self.slots.get(i)?;
        (s.value.is_some() && MARK.handle(self.wow64, i, s.generation) == h).then_some(i)
    }

    /// The image of a cursor or icon (ERROR_INVALID_CURSOR_HANDLE).
    pub fn get(&self, h: u64) -> Result<&Image, u32> {
        let i = self.index(h).ok_or(INVALID_CURSOR)?;
        Ok(&self.slots[i].value.as_ref().expect("live").image)
    }

    /// The cursors and icons of the program, without the system's: now, and at
    /// most (D1314).
    pub fn tally(&self) -> (usize, usize) {
        let own = |n: usize| n - self.system.len().min(n);
        (own(self.slots.iter().filter(|s| s.value.is_some()).count()), own(self.slots.len()))
    }

    pub fn origin(&self, h: u64) -> Result<Option<&Origin>, u32> {
        let i = self.index(h).ok_or(INVALID_CURSOR)?;
        Ok(self.slots[i].value.as_ref().and_then(|o| o.origin.as_ref()))
    }

    pub fn set_origin(&mut self, h: u64, origin: Origin) -> Result<(), u32> {
        let i = self.index(h).ok_or(INVALID_CURSOR)?;
        if let Some(o) = self.slots[i].value.as_mut() {
            o.origin = Some(origin);
        }
        Ok(())
    }

    /// SetSystemCursor (Learn, D1314): the system cursor `id` takes the image
    /// of `h`, which is destroyed; its handle.
    pub fn replace_system(&mut self, id: u32, h: u64) -> Result<u64, u32> {
        let image = self.get(h)?.clone();
        let to = self.system(false, id)?;
        if to == h {
            return Ok(to);
        }
        let i = self.index(to).ok_or(INVALID_CURSOR)?;
        if let Some(o) = self.slots[i].value.as_mut() {
            o.blank = image.blank();
            o.image = Image { icon: false, ..image };
        }
        if !self.replaced.contains(&to) {
            self.replaced.push(to);
        }
        if self.native.is_some_and(|(shown, _)| shown == to) {
            self.native = None;
        }
        self.destroy(h)?;
        Ok(to)
    }

    pub fn is_shared(&self, h: u64) -> bool {
        self.index(h).is_some_and(|i| self.slots[i].value.as_ref().is_some_and(|o| o.shared))
    }

    /// DestroyCursor and DestroyIcon (D369, run r3 cur-destroy-*): a
    /// shared object answers TRUE and stays; the current cursor answers
    /// FALSE and stays; an own object goes.
    pub fn destroy(&mut self, h: u64) -> Result<bool, u32> {
        let i = self.index(h).ok_or(INVALID_CURSOR)?;
        if self.slots[i].value.as_ref().is_some_and(|o| o.shared) {
            return Ok(true);
        }
        if h == self.current {
            if let Some(o) = self.slots[i].value.as_mut() {
                o.doomed = true;
            }
            return Ok(false);
        }
        self.free(i);
        Ok(true)
    }

    fn free(&mut self, i: usize) {
        let s = &mut self.slots[i];
        s.value = None;
        s.generation = s.generation.wrapping_add(1).max(1);
    }

    /// SetCursor: the previous cursor; a bad handle keeps the current one.
    /// A previous cursor destroyed while current goes now and is answered
    /// as NULL (run r3 cur-destroy-current 0, then cur-set-null 0).
    pub fn set(&mut self, h: u64) -> Result<u64, u32> {
        if h != 0 {
            self.get(h)?;
        }
        self.chosen = true;
        let old = std::mem::replace(&mut self.current, h);
        if old != h
            && let Some(i) = self.index(old)
            && self.slots[i].value.as_ref().is_some_and(|o| o.doomed)
        {
            self.free(i);
            return Ok(0);
        }
        Ok(old)
    }

    /// ShowCursor: the new display count.
    pub fn show(&mut self, show: bool) -> i32 {
        self.show_count += if show { 1 } else { -1 };
        self.show_count
    }

    /// The cursor is hidden over the process's surfaces: ShowCursor's count
    /// below 0, SetCursor(NULL) (D369), or a cursor of which nothing can be
    /// seen (D1653); relative mode's second case (D432).
    pub fn hidden(&self) -> bool {
        let blank = || self.index(self.current).and_then(|i| self.slots[i].value.as_ref()).is_some_and(|o| o.blank);
        self.show_count < 0 || (self.chosen && (self.current == 0 || blank()))
    }

    /// The system cursor id of a shared system cursor object that still has
    /// its own image.
    pub fn system_id(&self, h: u64) -> Option<u32> {
        if self.replaced.contains(&h) {
            return None;
        }
        self.system.iter().find(|((icon, _), v)| !icon && **v == h).map(|((_, id), _)| *id)
    }

    /// LoadCursor(NULL, id) and LoadIcon(NULL, id): the shared system
    /// object, made at its first need (run r3 cur-arrow-again same).
    pub fn system(&mut self, icon: bool, id: u32) -> Result<u64, u32> {
        if let Some(h) = self.system.get(&(icon, id)) {
            return Ok(*h);
        }
        let image = if icon { system_icon(id) } else { system_cursor(id) }.ok_or(if icon {
            RESOURCE_TYPE_NOT_FOUND
        } else {
            RESOURCE_NAME_NOT_FOUND
        })?;
        let h = self.create(image, true)?;
        self.set_origin(h, Origin { id: id as u16, ..Origin::default() })?;
        self.system.insert((icon, id), h);
        Ok(h)
    }
}

// ------------------------------------------------------------ drawing

/// A small canvas for the system images.
struct Canvas {
    w: i32,
    h: i32,
    color: Option<Vec<u8>>,
    /// AND plane (and XOR plane below it for a monochrome image).
    mask: Vec<u8>,
}

const BLACK: u32 = 0x000000;
const WHITE: u32 = 0xFFFFFF;

impl Canvas {
    fn new(w: i32, h: i32, color: bool) -> Canvas {
        let s = mono_stride(w);
        let rows = if color { h } else { 2 * h };
        let mut mask = vec![0u8; s * rows as usize];
        // Transparent: AND set everywhere (the XOR plane stays clear).
        for b in mask.iter_mut().take(s * h as usize) {
            *b = 0xFF;
        }
        Canvas { w, h, color: color.then(|| vec![0u8; 4 * (w * h) as usize]), mask }
    }

    fn bit(&mut self, x: i32, y: i32, on: bool) {
        let s = mono_stride(self.w);
        let i = y as usize * s + (x as usize >> 3);
        if on {
            self.mask[i] |= 0x80 >> (x & 7);
        } else {
            self.mask[i] &= !(0x80 >> (x & 7));
        }
    }

    /// A colour pixel: opaque (mask clear, colour) or transparent.
    fn set(&mut self, x: i32, y: i32, opaque: bool, c: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        self.bit(x, y, !opaque);
        let i = 4 * (y * self.w + x) as usize;
        if let Some(col) = self.color.as_mut() {
            col[i..i + 4].copy_from_slice(&(if opaque { c } else { 0 }).to_le_bytes());
        }
    }

    /// A monochrome pixel: AND and XOR bits.
    fn set_mono(&mut self, x: i32, y: i32, and: bool, xor: bool) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        self.bit(x, y, and);
        let h = self.h;
        self.bit(x, y + h, xor);
    }

    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u32) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.set(x, y, true, c);
            }
        }
    }

    fn disc(&mut self, cx: i32, cy: i32, r: i32, c: u32) {
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r {
                    self.set(x, y, true, c);
                }
            }
        }
    }

    fn line(&mut self, (x0, y0): (i32, i32), (x1, y1): (i32, i32), t: i32, c: u32) {
        let n = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for k in 0..=n {
            let (x, y) = (x0 + (x1 - x0) * k / n, y0 + (y1 - y0) * k / n);
            self.rect(x - t / 2, y - t / 2, x - t / 2 + t, y - t / 2 + t, c);
        }
    }

    /// A filled polygon, outlined in black (even-odd at pixel centres).
    fn polygon(&mut self, pts: &[(i32, i32)], fill: u32) {
        let (y0, y1) = (pts.iter().map(|p| p.1).min().unwrap_or(0), pts.iter().map(|p| p.1).max().unwrap_or(0));
        for y in y0..=y1 {
            for x in 0..self.w {
                let (px, py) = (2 * x + 1, 2 * y + 1);
                let mut inside = false;
                for k in 0..pts.len() {
                    let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
                    let (ax, ay, bx, by) = (2 * a.0, 2 * a.1, 2 * b.0, 2 * b.1);
                    if (ay > py) != (by > py) && px < ax + (py - ay) * (bx - ax) / (by - ay) {
                        inside = !inside;
                    }
                }
                if inside {
                    self.set(x, y, true, fill);
                }
            }
        }
        for k in 0..pts.len() {
            self.line(pts[k], pts[(k + 1) % pts.len()], 1, BLACK);
        }
    }

    fn image(self, icon: bool, hot: (i32, i32)) -> Image {
        Image { icon, hot, width: self.w, height: self.h, mask: self.mask, color: self.color, alpha: false }
    }
}

/// minwine's arrow shape, its tip at (0, 0).
fn arrow(c: &mut Canvas, dx: i32, dy: i32) {
    let p = [(0, 0), (0, 17), (4, 13), (7, 20), (10, 19), (7, 12), (12, 12)];
    let pts: Vec<(i32, i32)> = p.iter().map(|(x, y)| (x + dx, y + dy)).collect();
    c.polygon(&pts, WHITE);
}

/// A double-headed arrow from `a` to `b`.
fn double_arrow(c: &mut Canvas, a: (i32, i32), b: (i32, i32)) {
    c.line(a, b, 3, BLACK);
    c.line(a, b, 1, WHITE);
    for (p, q) in [(a, b), (b, a)] {
        let (dx, dy) = ((q.0 - p.0).signum(), (q.1 - p.1).signum());
        let (nx, ny) = (-dy, dx);
        c.polygon(
            &[p, (p.0 + 5 * dx + 4 * nx, p.1 + 5 * dy + 4 * ny), (p.0 + 5 * dx - 4 * nx, p.1 + 5 * dy - 4 * ny)],
            WHITE,
        );
    }
}

/// The system cursors (D369): the I-beam is monochrome (inverting), the
/// others 32 x 32 colour images; the arrow's hot spot is (0, 0), the
/// I-beam's (8, 9) (run r3 cur-info-*).
pub fn system_cursor(id: u32) -> Option<Image> {
    if id == 32513 {
        let mut c = Canvas::new(32, 32, false);
        for y in 1..18 {
            c.set_mono(8, y, true, true);
        }
        for x in 5..12 {
            if x != 8 {
                c.set_mono(x, 0, true, true);
                c.set_mono(x, 18, true, true);
            }
        }
        return Some(c.image(false, (8, 9)));
    }
    let mut c = Canvas::new(32, 32, true);
    let hot = match id {
        32512 => {
            arrow(&mut c, 0, 0);
            (0, 0)
        }
        32514 => {
            c.disc(16, 16, 10, BLACK);
            c.disc(16, 16, 8, 0x2D7DD2);
            c.rect(15, 9, 17, 17, WHITE);
            c.rect(15, 15, 22, 17, WHITE);
            (16, 16)
        }
        32515 => {
            c.rect(15, 4, 17, 29, BLACK);
            c.rect(4, 15, 29, 17, BLACK);
            (16, 16)
        }
        32516 => {
            c.polygon(&[(16, 1), (24, 10), (19, 10), (19, 30), (13, 30), (13, 10), (8, 10)], WHITE);
            (16, 1)
        }
        32642 => {
            double_arrow(&mut c, (7, 7), (25, 25));
            (16, 16)
        }
        32643 => {
            double_arrow(&mut c, (25, 7), (7, 25));
            (16, 16)
        }
        32644 => {
            double_arrow(&mut c, (4, 16), (28, 16));
            (16, 16)
        }
        32645 => {
            double_arrow(&mut c, (16, 4), (16, 28));
            (16, 16)
        }
        32646 => {
            double_arrow(&mut c, (4, 16), (28, 16));
            double_arrow(&mut c, (16, 4), (16, 28));
            (16, 16)
        }
        32648 => {
            c.disc(16, 16, 11, BLACK);
            c.disc(16, 16, 8, 0xD03030);
            c.disc(16, 16, 5, WHITE);
            c.line((10, 22), (22, 10), 3, 0xD03030);
            (16, 16)
        }
        32649 => {
            c.polygon(&[(9, 2), (13, 2), (13, 12), (24, 13), (24, 24), (20, 29), (11, 29), (5, 18), (9, 16)], WHITE);
            (11, 2)
        }
        32650 => {
            arrow(&mut c, 0, 0);
            c.disc(22, 22, 6, BLACK);
            c.disc(22, 22, 4, 0x2D7DD2);
            (0, 0)
        }
        32651 => {
            arrow(&mut c, 0, 0);
            c.disc(22, 12, 6, BLACK);
            c.disc(22, 12, 4, 0x2D7DD2);
            c.rect(21, 17, 24, 22, BLACK);
            (0, 0)
        }
        _ => return None,
    };
    Some(c.image(false, hot))
}

/// The system icons (D369): 32 x 32 colour images with the hot spot at
/// their centre (run r3 icon-info-application).
pub fn system_icon(id: u32) -> Option<Image> {
    let mut c = Canvas::new(32, 32, true);
    match id {
        // IDI_APPLICATION: a window.
        32512 => {
            c.rect(3, 5, 29, 27, BLACK);
            c.rect(4, 6, 28, 10, 0x2D7DD2);
            c.rect(4, 10, 28, 26, WHITE);
        }
        // IDI_HAND (error): a red disc with a cross.
        32513 => {
            c.disc(16, 16, 14, 0xC42B1C);
            c.line((10, 10), (22, 22), 3, WHITE);
            c.line((22, 10), (10, 22), 3, WHITE);
        }
        // IDI_QUESTION: a blue disc with a question mark.
        32514 => {
            c.disc(16, 16, 14, 0x2D7DD2);
            c.rect(12, 8, 20, 11, WHITE);
            c.rect(18, 10, 21, 16, WHITE);
            c.rect(15, 15, 19, 18, WHITE);
            c.rect(15, 21, 18, 24, WHITE);
        }
        // IDI_EXCLAMATION: a yellow triangle with a bar.
        32515 => {
            c.polygon(&[(16, 2), (30, 29), (2, 29)], 0xF2C200);
            c.rect(15, 11, 18, 21, BLACK);
            c.rect(15, 23, 18, 26, BLACK);
        }
        // IDI_ASTERISK (information): a blue disc with an i.
        32516 => {
            c.disc(16, 16, 14, 0x2D7DD2);
            c.rect(15, 8, 18, 11, WHITE);
            c.rect(15, 13, 18, 24, WHITE);
        }
        // IDI_WINLOGO: four squares.
        32517 => {
            c.rect(4, 4, 15, 15, 0x2D7DD2);
            c.rect(17, 4, 28, 15, 0x2D7DD2);
            c.rect(4, 17, 15, 28, 0x2D7DD2);
            c.rect(17, 17, 28, 28, 0x2D7DD2);
        }
        // IDI_SHIELD: a shield.
        32518 => {
            c.polygon(&[(16, 2), (28, 6), (27, 18), (16, 30), (5, 18), (4, 6)], 0x2D7DD2);
        }
        _ => return None,
    }
    Some(c.image(true, (16, 16)))
}

/// A monochrome cursor or icon from CreateCursor's or CreateIcon's AND and
/// XOR planes (rows word-aligned).
pub fn from_planes(icon: bool, hot: (i32, i32), w: i32, h: i32, and: &[u8], xor: &[u8]) -> Image {
    let s = mono_stride(w);
    let n = s * h as usize;
    let mut mask = vec![0u8; 2 * n];
    mask[..n.min(and.len())].copy_from_slice(&and[..n.min(and.len())]);
    mask[n..n + n.min(xor.len())].copy_from_slice(&xor[..n.min(xor.len())]);
    Image { icon, hot, width: w, height: h, mask, color: None, alpha: false }
}

/// An icon or cursor image as resources hold it (RT_ICON, RT_CURSOR, the
/// images of an .ico file): a cursor's begins with its hot spot (two
/// u16); then a BITMAPINFOHEADER whose height covers the image and its AND
/// mask, the palette, the image's rows and the mask's rows, both bottom-up
/// and DWORD-aligned. A 1-bpp image is monochrome (its rows are the XOR
/// plane); a 32-bpp one whose mask is clear takes its mask from alpha
/// (alpha 0 is masked), and one with any alpha keeps it (D441). The
/// image may instead be a whole PNG file ([`png`]): an image with alpha,
/// masked where alpha is 0. `None` for data too short, in another format
/// or a PNG that does not decode.
pub fn from_resource(data: &[u8], icon: bool) -> Option<Image> {
    let (hot, d) = if icon {
        ((0, 0), data)
    } else {
        let [hx, hy] = <[u16; 2]>::read_from(data)?;
        ((i32::from(hx), i32::from(hy)), data.get(<[u16; 2]>::SIZE..)?)
    };
    if png::is_png(d) {
        let p = png::decode(d)?;
        let (w, h) = (p.width as i32, p.height as i32);
        let mut c = Canvas::new(w, h, true);
        for y in 0..h {
            for x in 0..w {
                let i = 4 * (y * w + x) as usize;
                let v = u32::from_le_bytes(p.bgra[i..i + 4].try_into().expect("4"));
                c.set(x, y, v >> 24 != 0, v);
            }
        }
        let hot = if icon { (w / 2, h / 2) } else { hot };
        return Some(Image { alpha: true, ..c.image(icon, hot) });
    }
    let u32_at = |i: usize| d.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().expect("4")));
    let head = DibHeader::parse(d)?;
    if head.size < BitmapInfoHeader::SIZE {
        return None;
    }
    let DibHeader { size: hsize, width: w, height: h2, bpp, compression, used, .. } = head;
    if w <= 0 || h2 <= 1 || w > 256 || h2 > 512 || compression != 0 {
        return None;
    }
    let h = h2 / 2;
    let colors = match bpp {
        1 | 4 | 8 => {
            if used != 0 {
                used
            } else {
                1 << bpp
            }
        }
        24 | 32 => 0,
        _ => return None,
    };
    let pal_at = hsize;
    let row = |bits: usize| ((w as usize * bits).div_ceil(32)) * 4;
    let img_at = pal_at + 4 * colors;
    let img_row = row(usize::from(bpp));
    let mask_at = img_at + img_row * h as usize;
    let mask_row = row(1);
    if d.len() < mask_at + mask_row * h as usize {
        return None;
    }
    let pal = |i: usize| u32_at(pal_at + 4 * i).unwrap_or(0) & 0xFF_FFFF;
    let and_bit = |x: i32, y: i32| {
        let r = mask_at + mask_row * (h - 1 - y) as usize;
        d[r + (x as usize >> 3)] & (0x80 >> (x & 7)) != 0
    };
    let pixel = |x: i32, y: i32| -> (u32, u8) {
        let r = img_at + img_row * (h - 1 - y) as usize;
        let x = x as usize;
        match bpp {
            1 => (pal(usize::from((d[r + (x >> 3)] >> (7 - (x & 7))) & 1)), 0),
            4 => (pal(usize::from((d[r + (x >> 1)] >> if x & 1 == 0 { 4 } else { 0 }) & 15)), 0),
            8 => (pal(usize::from(d[r + x])), 0),
            24 => (u32::from(d[r + 3 * x]) | u32::from(d[r + 3 * x + 1]) << 8 | u32::from(d[r + 3 * x + 2]) << 16, 0),
            _ => {
                let v = u32::from_le_bytes(d[r + 4 * x..r + 4 * x + 4].try_into().expect("4"));
                (v & 0xFF_FFFF, (v >> 24) as u8)
            }
        }
    };
    if bpp == 1 {
        // Monochrome: AND from the mask, XOR from the image (white set).
        let mut c = Canvas::new(w, h, false);
        for y in 0..h {
            for x in 0..w {
                c.set_mono(x, y, and_bit(x, y), pixel(x, y).0 != 0);
            }
        }
        let hot = if icon { (w / 2, h / 2) } else { hot };
        return Some(c.image(icon, hot));
    }
    let mask_clear = (0..h).all(|y| (0..w).all(|x| !and_bit(x, y)));
    let has_alpha = bpp == 32 && (0..h).any(|y| (0..w).any(|x| pixel(x, y).1 != 0));
    let mut c = Canvas::new(w, h, true);
    for y in 0..h {
        for x in 0..w {
            let (rgb, alpha) = pixel(x, y);
            let transparent = if bpp == 32 && mask_clear { alpha == 0 } else { and_bit(x, y) };
            let v = if has_alpha { rgb | u32::from(alpha) << 24 } else { rgb };
            c.set(x, y, !transparent, v);
        }
    }
    let hot = if icon { (w / 2, h / 2) } else { hot };
    Some(Image { alpha: has_alpha, ..c.image(icon, hot) })
}

/// A DIB's header as [`from_resource`] and [`decode_dib`] read it (D688
/// rule 12: their one parser): a BITMAPCOREHEADER, or a BITMAPINFOHEADER or
/// a later header that begins with one (only its fields are read). gdi's
/// `dib::Info` reads the same [`BitmapInfoHeader`] from guest memory for
/// CreateDIBSection and the DIB transfers, which refuse a core header (run
/// r1, dib-hdr-12).
struct DibHeader {
    /// The header's size: the palette follows it.
    size: usize,
    width: i32,
    height: i32,
    bpp: u16,
    /// 0 in a core header.
    compression: u32,
    /// `biClrUsed`; 0 in a core header.
    used: usize,
    /// A palette entry's bytes: an RGBTRIPLE's 3 after a core header, an
    /// RGBQUAD's 4 after the others.
    entry: usize,
}

impl DibHeader {
    /// `None` for data too short, or a size that is neither a core
    /// header's nor at least a BITMAPINFOHEADER's.
    fn parse(d: &[u8]) -> Option<DibHeader> {
        let size = u32::read_from(d)? as usize;
        if size == BitmapCoreHeader::SIZE {
            let h = BitmapCoreHeader::read_from(d)?;
            let (width, height) = (i32::from(h.width), i32::from(h.height));
            Some(DibHeader { size, width, height, bpp: h.bit_count, compression: 0, used: 0, entry: 3 })
        } else if size >= BitmapInfoHeader::SIZE {
            let h = BitmapInfoHeader::read_from(d)?;
            Some(DibHeader {
                size,
                width: h.width,
                height: h.height,
                bpp: h.bit_count,
                compression: h.compression,
                used: h.clr_used as usize,
                entry: 4,
            })
        } else {
            None
        }
    }
}

/// A packed DIB (an RT_BITMAP resource: BITMAPCOREHEADER or
/// BITMAPINFOHEADER, palette, rows bottom-up unless the height is
/// negative, DWORD-aligned) as 32-bpp device-bitmap rows (0x00RRGGBB,
/// top-down): width, height, bytes. `None` for another format (compressed
/// rows, BI_BITFIELDS) or data too short.
pub fn decode_dib(d: &[u8]) -> Option<(i32, i32, Vec<u8>)> {
    let DibHeader { size: hsize, width: w, height: h, bpp, compression, used, entry } = DibHeader::parse(d)?;
    let (top_down, h) = if h < 0 { (true, -h) } else { (false, h) };
    if w <= 0 || h <= 0 || w > 4096 || h > 4096 || compression != 0 {
        return None;
    }
    let colors = match bpp {
        1 | 4 | 8 => {
            if used != 0 {
                used
            } else {
                1 << bpp
            }
        }
        16 | 24 | 32 => 0,
        _ => return None,
    };
    let pal_at = hsize;
    let bits_at = pal_at + entry * colors;
    let stride = (w as usize * usize::from(bpp)).div_ceil(32) * 4;
    if d.len() < bits_at + stride * h as usize {
        return None;
    }
    let pal = |i: usize| -> u32 {
        let o = pal_at + entry * i;
        d.get(o..o + 3).map_or(0, |b| u32::from(b[0]) | u32::from(b[1]) << 8 | u32::from(b[2]) << 16)
    };
    let mut out = Vec::with_capacity(4 * (w * h) as usize);
    for y in 0..h {
        let src_y = if top_down { y } else { h - 1 - y } as usize;
        let r = bits_at + stride * src_y;
        for x in 0..w as usize {
            let v = match bpp {
                1 => pal(usize::from((d[r + (x >> 3)] >> (7 - (x & 7))) & 1)),
                4 => pal(usize::from((d[r + (x >> 1)] >> if x & 1 == 0 { 4 } else { 0 }) & 15)),
                8 => pal(usize::from(d[r + x])),
                16 => {
                    let p = u32::from(u16::from_le_bytes([d[r + 2 * x], d[r + 2 * x + 1]]));
                    let c5 = |v: u32| (v << 3) | (v >> 2);
                    c5(p & 31) | c5((p >> 5) & 31) << 8 | c5((p >> 10) & 31) << 16
                }
                24 => u32::from(d[r + 3 * x]) | u32::from(d[r + 3 * x + 1]) << 8 | u32::from(d[r + 3 * x + 2]) << 16,
                _ => u32::from_le_bytes(d[r + 4 * x..r + 4 * x + 4].try_into().expect("4")) & 0xFF_FFFF,
            };
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    Some((w, h, out))
}

/// The system bitmaps LoadBitmap(NULL, OBM_*) gives (D369): minwine's own
/// images at classic sizes, as 32-bpp rows (width, height, bytes). The
/// check marks and arrows Windows draws its controls with; others `None`.
pub fn system_bitmap(id: u32) -> Option<(i32, i32, Vec<u8>)> {
    const FACE: u32 = 0xF0F0F0;
    let (w, h) = match id {
        32759 => (52, 39),
        32760 | 32739 => (13, 13),
        32738 | 32750..=32754 | 32766 => (16, 16),
        _ => return None,
    };
    let mut px = vec![FACE; (w * h) as usize];
    let mut set = |x: i32, y: i32, c: u32| {
        if x >= 0 && y >= 0 && x < w && y < h {
            px[(y * w + x) as usize] = c;
        }
    };
    // A small filled triangle pointing in a direction, centred.
    let tri = |set: &mut dyn FnMut(i32, i32, u32), dir: i32| {
        for k in 0..4 {
            for t in -k..=k {
                let (x, y) = match dir {
                    0 => (8 + t, 6 + k),
                    1 => (8 + t, 9 - k),
                    2 => (6 + k, 8 + t),
                    _ => (9 - k, 8 + t),
                };
                set(x, y, 0);
            }
        }
    };
    match id {
        // OBM_CHECK and OBM_MNARROW: a check mark, a menu arrow.
        32760 => {
            for (x, y) in [(3, 6), (4, 7), (5, 8), (6, 7), (7, 6), (8, 5), (9, 4)] {
                set(x, y, 0);
                set(x, y + 1, 0);
            }
        }
        32739 => tri(&mut set, 2),
        // OBM_CHECKBOXES: four columns of states, three rows of kinds.
        32759 => {
            for r in 0..3 {
                for col in 0..4 {
                    let (ox, oy) = (col * 13, r * 13);
                    for i in 1..12 {
                        for (x, y) in [(i, 1), (i, 11), (1, i), (11, i)] {
                            set(ox + x, oy + y, 0x808080);
                        }
                    }
                    if col % 2 == 1 {
                        for (x, y) in [(3, 6), (4, 7), (5, 8), (6, 7), (7, 6), (8, 5), (9, 4)] {
                            set(ox + x, oy + y, 0);
                        }
                    }
                }
            }
        }
        // OBM_COMBO, OBM_DNARROW: down; OBM_UPARROW: up; OBM_LFARROW,
        // OBM_RGARROW: left, right; OBM_CLOSE: a cross; OBM_SIZE: grip.
        32738 | 32752 => tri(&mut set, 0),
        32753 => tri(&mut set, 1),
        32750 => tri(&mut set, 3),
        32751 => tri(&mut set, 2),
        32754 => {
            for i in 4..12 {
                set(i, i, 0);
                set(15 - i, i, 0);
            }
        }
        _ => {
            for i in 0..4 {
                for k in 0..=i {
                    set(15 - 3 * i + k, 15 - k, 0x808080);
                }
            }
        }
    }
    let bytes = px.iter().flat_map(|v| v.to_le_bytes()).collect();
    Some((w, h, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D369, run r3 cur-*, icon-*: shared system objects, sizes and hot
    /// spots, lifetime, SetCursor and ShowCursor.
    /// D369, D432: the cursor is hidden by a count below 0 or by
    /// SetCursor(NULL), not by the null cursor before any SetCursor.
    #[test]
    fn a_count_below_zero_or_a_null_cursor_hides_it() {
        let mut c = Cursors::default();
        assert!(!c.hidden(), "no SetCursor yet: the desktop's cursor");
        assert_eq!(c.show(false), -1);
        assert!(c.hidden());
        assert_eq!(c.show(true), 0);
        assert!(!c.hidden());
        let arrow = c.system(false, 32512).unwrap();
        c.set(arrow).unwrap();
        assert!(!c.hidden());
        c.set(0).unwrap();
        assert!(c.hidden());
        // A bad handle changes nothing.
        let mut d = Cursors::default();
        assert_eq!(d.set(0x1234_5678), Err(INVALID_CURSOR));
        assert!(!d.chosen && !d.hidden());
        c.set(arrow).unwrap();
        assert!(!c.hidden(), "shown again");
    }

    /// D1653: SDL3 hides the cursor with an image of nothing.
    #[test]
    fn a_cursor_of_nothing_hides_it() {
        let mut c = Cursors::default();
        let nothing = from_planes(false, (0, 0), 32, 32, &[0xFF; 128], &[0; 128]);
        let dot = from_planes(false, (0, 0), 32, 32, &[0xFF; 128], &[1; 128]);
        let (nothing, dot) = (c.create(nothing, false).unwrap(), c.create(dot, false).unwrap());
        c.set(nothing).unwrap();
        assert!(c.hidden());
        c.set(dot).unwrap();
        assert!(!c.hidden(), "inverting pixels are to be seen");
        let arrow = c.system(false, 32512).unwrap();
        c.set(arrow).unwrap();
        assert!(!c.hidden());
        c.replace_system(32512, nothing).unwrap();
        assert!(c.hidden());
    }

    #[test]
    fn cursors_and_icons_follow_run_r3() {
        let mut c = Cursors::default();
        let arrow = c.system(false, 32512).unwrap();
        assert_eq!(c.system(false, 32512), Ok(arrow));
        let mut seen = vec![arrow];
        for id in SYSTEM_CURSORS {
            let h = c.system(false, id).unwrap();
            if !seen.contains(&h) {
                seen.push(h);
            }
        }
        assert_eq!(seen.len(), 14, "distinct system cursors");
        assert_eq!(c.system(false, 12345), Err(RESOURCE_NAME_NOT_FOUND));
        assert_eq!(c.system(true, 12345), Err(RESOURCE_TYPE_NOT_FOUND));
        for id in SYSTEM_ICONS {
            assert!(c.system(true, id).is_ok());
        }
        let a = c.get(arrow).unwrap().clone();
        assert_eq!((a.icon, a.hot, a.width, a.mask_height(), a.color.is_some()), (false, (0, 0), 32, 32, true));
        let ibeam = c.system(false, 32513).unwrap();
        let ib = c.get(ibeam).unwrap().clone();
        assert_eq!((ib.hot, ib.mask_height(), ib.color.is_some()), ((8, 9), 64, false));
        let app = c.system(true, 32512).unwrap();
        let ai = c.get(app).unwrap().clone();
        assert_eq!((ai.icon, ai.hot), (true, (16, 16)));
        let small = ai.scaled(16, 16);
        assert_eq!((small.width, small.hot), (16, (8, 8)));
        // Lifetime.
        assert_eq!(c.destroy(arrow), Ok(true));
        assert!(c.get(arrow).is_ok());
        let own = c.create(small, false).unwrap();
        assert_eq!(c.destroy(own), Ok(true));
        assert_eq!(c.destroy(own), Err(INVALID_CURSOR));
        assert_eq!(c.destroy(0x1234_5678), Err(INVALID_CURSOR));
        let mine = c.create(from_planes(false, (3, 5), 32, 32, &[0xFF; 128], &[0x0F; 128]), false).unwrap();
        assert_eq!(c.set(mine), Ok(0));
        assert_eq!(c.set(0x1234_5678), Err(INVALID_CURSOR));
        assert_eq!(c.current, mine);
        assert_eq!(c.destroy(mine), Ok(false), "the current cursor stays");
        assert!(c.get(mine).is_ok());
        assert_eq!(c.set(0), Ok(0), "then goes when replaced");
        assert!(c.get(mine).is_err());
        // A resource image: 16 x 16, 32 bpp, opaque alpha, clear mask
        // (run r3 icon-info-from-resource, before CreateIconFromResource's
        // default size).
        let mut res = vec![0u8; 40 + 1024 + 64];
        res[0] = 40;
        res[4] = 16;
        res[8] = 32;
        res[12] = 1;
        res[14] = 32;
        for i in 0..1024 {
            res[40 + i] = if i % 4 == 3 { 0xFF } else { 0x80 };
        }
        let img = from_resource(&res, true).unwrap();
        assert_eq!((img.width, img.height, img.hot, img.color.is_some()), (16, 16, (8, 8), true));
        assert_eq!(img.scaled(32, 32).hot, (16, 16));
        assert!(from_resource(&res[..20], true).is_none());
        // A 2 x 2 bottom-up 24-bpp DIB; the system check mark.
        let mut dib = vec![0u8; 40 + 16];
        dib[0] = 40;
        dib[4] = 2;
        dib[8] = 2;
        dib[12] = 1;
        dib[14] = 24;
        dib[40..43].copy_from_slice(&[0, 0, 255]);
        let (w, h, px) = decode_dib(&dib).unwrap();
        assert_eq!((w, h, &px[8..12]), (2, 2, &[0, 0, 255, 0][..]), "row 0 is the DIB's last row");
        assert!(system_bitmap(32760).is_some() && system_bitmap(1).is_none());
        // ShowCursor counts from 0 (run r3 cur-show-*).
        assert_eq!([c.show(false), c.show(false), c.show(true), c.show(true), c.show(true)], [-1, -2, -1, 0, 1]);
    }

    /// The headers' fields each reader uses, by hand (`wingdi.h`): a
    /// BITMAPINFOHEADER's `biClrUsed` at 32 sizes the palette, a nonzero
    /// `biCompression` at 16 is refused, and a BITMAPCOREHEADER (12 bytes,
    /// `bcWidth` 4, `bcHeight` 6, `bcBitCount` 10) has RGBTRIPLE entries.
    #[test]
    fn dib_headers_by_hand() {
        let info = |w: i32, h: i32, bpp: u16, used: u32| {
            let mut b = vec![0u8; 40];
            b[0] = 40;
            b[4..8].copy_from_slice(&w.to_le_bytes());
            b[8..12].copy_from_slice(&h.to_le_bytes());
            b[12] = 1;
            b[14..16].copy_from_slice(&bpp.to_le_bytes());
            b[32..36].copy_from_slice(&used.to_le_bytes());
            b
        };
        // A 2 x 2 4-bpp icon with a two-entry palette (blue, red): the
        // image rows start right after the two entries.
        let mut res = info(2, 4, 4, 2);
        res.extend_from_slice(&[0xFF, 0, 0, 0, 0, 0, 0xFF, 0]);
        // Rows bottom-up: the last row 1 0, the first 0 1; the mask clear
        // but for the first row's second pixel.
        res.extend_from_slice(&[0x10, 0, 0, 0, 0x01, 0, 0, 0]);
        res.extend_from_slice(&[0, 0, 0, 0, 0x40, 0, 0, 0]);
        let img = from_resource(&res, true).unwrap();
        let px = |x: usize, y: usize| {
            let i = 4 * (2 * y + x);
            u32::from_le_bytes(img.color.as_ref().unwrap()[i..i + 4].try_into().unwrap())
        };
        assert_eq!((img.width, img.height, img.alpha), (2, 2, false));
        assert_eq!([px(0, 0), px(1, 0), px(0, 1), px(1, 1)], [0xFF, 0, 0xFF_0000, 0xFF]);
        assert!(from_resource(&res[..res.len() - 1], true).is_none(), "the mask's last byte");
        let mut used0 = res.clone();
        used0[32] = 0;
        assert!(from_resource(&used0, true).is_none(), "16 entries do not fit");
        let mut packed = res.clone();
        packed[16] = 2;
        assert!(from_resource(&packed, true).is_none(), "BI_RLE4");

        // The same pixels as an 8-bpp DIB with its two entries: bottom-up.
        let mut dib = info(2, 2, 8, 2);
        dib.extend_from_slice(&[0xFF, 0, 0, 0, 0, 0, 0xFF, 0]);
        dib.extend_from_slice(&[1, 0, 0, 0, 0, 1, 0, 0]);
        let (w, h, px) = decode_dib(&dib).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(px, [0xFF, 0, 0, 0, 0, 0, 0xFF, 0, 0, 0, 0xFF, 0, 0xFF, 0, 0, 0]);
        let mut used0 = dib.clone();
        used0[32] = 0;
        assert!(decode_dib(&used0).is_none(), "256 entries do not fit");
        let mut packed = dib.clone();
        packed[16] = 1;
        assert!(decode_dib(&packed).is_none(), "BI_RLE8");
        // Top-down when the height is negative.
        let mut down = dib.clone();
        down[8..12].copy_from_slice(&(-2i32).to_le_bytes());
        assert_eq!(decode_dib(&down).unwrap().2[..4], [0, 0, 0xFF, 0]);

        // A BITMAPCOREHEADER: 3 x 2, 1 bpp, RGBTRIPLE entries (black,
        // green), rows bottom-up.
        let mut core = vec![12, 0, 0, 0, 3, 0, 2, 0, 1, 0, 1, 0];
        core.extend_from_slice(&[0, 0, 0, 0, 0xFF, 0]);
        core.extend_from_slice(&[0xA0, 0, 0, 0, 0x40, 0, 0, 0]);
        let (w, h, px) = decode_dib(&core).unwrap();
        assert_eq!((w, h), (3, 2));
        let green = [0u8, 0xFF, 0, 0];
        assert_eq!(px[..12], [[0; 4], green, [0; 4]].concat()[..]);
        assert_eq!(px[12..], [green, [0; 4], green].concat()[..]);
        assert!(decode_dib(&core[..core.len() - 1]).is_none());
        let mut c24 = vec![12, 0, 0, 0, 1, 0, 1, 0, 1, 0, 24, 0];
        c24.extend_from_slice(&[1, 2, 3, 0]);
        assert_eq!(decode_dib(&c24).unwrap(), (1, 1, vec![1, 2, 3, 0]));
        assert!(decode_dib(&[12, 0, 0, 0, 1, 0, 1, 0, 1, 0, 24]).is_none(), "a short header");
        assert!(decode_dib(&info(1, 1, 24, 0)[..39]).is_none(), "a short header");
        assert!(decode_dib(&[20, 0, 0, 0, 1, 0, 1, 0, 1, 0, 24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }

    #[test]
    fn origins_and_replaced_system_cursors() {
        let mut c = Cursors::default();
        let arrow = c.system(false, 32512).unwrap();
        assert_eq!(c.origin(arrow).unwrap(), Some(&Origin { module: 0, id: 32512, name: Vec::new() }));
        assert_eq!(c.system_id(arrow), Some(32512));

        let image = Image { hot: (3, 5), ..system_icon(32513).unwrap() };
        assert_eq!(c.tally(), (0, 0), "the system's do not count");
        let own = c.create(image.clone(), false).unwrap();
        assert_eq!(c.tally(), (1, 1));
        assert_eq!(c.origin(own).unwrap(), None);
        let from = Origin { module: 0x1_4000_0000, id: 0, name: "BOX".encode_utf16().collect() };
        c.set_origin(own, from.clone()).unwrap();
        assert_eq!(c.origin(own).unwrap(), Some(&from));

        c.native = Some((arrow, true));
        assert_eq!(c.replace_system(1, own), Err(RESOURCE_NAME_NOT_FOUND));
        assert!(c.get(own).is_ok(), "a refused cursor stays");
        assert_eq!(c.replace_system(32512, own), Ok(arrow));
        assert_eq!(c.get(arrow).unwrap(), &Image { icon: false, ..image });
        assert_eq!((c.native, c.system_id(arrow)), (None, None), "it is drawn from its image now");
        assert_eq!(c.get(own), Err(INVALID_CURSOR), "the given cursor is destroyed");
        assert_eq!(c.tally(), (0, 1));
        assert_eq!(c.replace_system(32512, own), Err(INVALID_CURSOR));
        assert_eq!(c.replace_system(32512, arrow), Ok(arrow));
        assert_eq!(c.origin(own), Err(INVALID_CURSOR));
        assert_eq!(c.set_origin(own, from), Err(INVALID_CURSOR));
    }
}
