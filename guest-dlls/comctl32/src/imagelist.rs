//! Image lists (D372, D398): a list's images and mask are DIB sections
//! comctl32 owns (32 bits per pixel, and 1 bit per pixel under ILC_MASK),
//! top-down, laid out by `controls::imagelist` (one row in version 5, one
//! column in version 6). Bitmaps and icons come in through BitBlt and
//! DrawIconEx; masks and transparent pixels are worked on in the
//! sections' memory.

use crate::imports::{self as im, HeapBlock};
use controls::imagelist as rules;
use core::sync::atomic::{AtomicU64, Ordering};
use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::abi::{Bitmap, BitmapInfo2, BitmapInfoHeader, IconInfo, ImageInfo, Point, Rect};
use nt_types::{Ptr, SPtr};

const MAGIC: u64 = u64::from_le_bytes(*b"MWIMLIST");
const ILC_MASK: u32 = 0x1;
const SRCCOPY: u32 = 0x00CC_0020;
const SRCAND: u32 = 0x0088_00C6;
const SRCPAINT: u32 = 0x00EE_0086;
const BLACKNESS: u32 = 0x0000_0042;
const DI_MASK: u32 = 1;
const DI_IMAGE: u32 = 2;
const ILD_MASK: u32 = 0x10;
const ILD_IMAGE: u32 = 0x20;
const ILD_TRANSPARENT: u32 = 0x1;
const CLR_DEFAULT: u32 = 0xFF00_0000;
const CLR_NONE: u32 = 0xFFFF_FFFF;
const ERROR_INVALID_HANDLE: u32 = 6;
/// The most images `ImageList_SetImageCount` makes room for.
const MAX_IMAGES: usize = 0x7FFF;

/// A list's block, its address the program's HIMAGELIST: the magic, then
/// [`List`]'s fields, each widened to a `u64` (signed ones sign-extended),
/// 104 bytes as before (D688 rule 3: a program sees the block's size). Read
/// and saved whole: under the image lists' lock once the handle is out.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ListBlock {
    magic: u64,
    cx: u64,
    cy: u64,
    flags: u32,
    /// The background colour (CLR_NONE: none).
    bk: u32,
    count: u64,
    cap: u64,
    grow: u64,
    image: u64,
    image_bits: u64,
    mask: u64,
    mask_bits: u64,
    v6: u64,
    initial: u64,
}

const _: () = assert!(core::mem::size_of::<ListBlock>() == 104);

/// A list's state, read from and saved to its block.
#[derive(Clone, Copy, Default)]
struct List {
    cx: i32,
    cy: i32,
    flags: u32,
    bk: u32,
    count: usize,
    cap: usize,
    grow: usize,
    image: u64,
    image_bits: u64,
    mask: u64,
    mask_bits: u64,
    v6: bool,
    initial: usize,
}

impl List {
    fn read(h: u64) -> Option<List> {
        if !crate::live(h, MAGIC) {
            return None;
        }
        let b = GuestPtr::<ListBlock>::new(h).read();
        Some(List {
            cx: b.cx as i32,
            cy: b.cy as i32,
            flags: b.flags,
            bk: b.bk,
            count: b.count as usize,
            cap: b.cap as usize,
            grow: b.grow as usize,
            image: b.image,
            image_bits: b.image_bits,
            mask: b.mask,
            mask_bits: b.mask_bits,
            v6: b.v6 != 0,
            initial: b.initial as usize,
        })
    }

    fn save(&self, h: u64) {
        GuestPtr::<ListBlock>::new(h).write(ListBlock {
            magic: MAGIC,
            cx: self.cx as u64,
            cy: self.cy as u64,
            flags: self.flags,
            bk: self.bk,
            count: self.count as u64,
            cap: self.cap as u64,
            grow: self.grow as u64,
            image: self.image,
            image_bits: self.image_bits,
            mask: self.mask,
            mask_bits: self.mask_bits,
            v6: u64::from(self.v6),
            initial: self.initial as u64,
        });
    }

    fn width(&self) -> i32 {
        rules::bitmap_size(self.cap, self.cx, self.cy, self.v6).0
    }

    fn cell(&self, i: usize) -> (i32, i32) {
        rules::cell(i, self.cx, self.cy, self.v6)
    }

    fn has_mask(&self) -> bool {
        self.mask != 0
    }

    fn pixel(&self, x: i32, y: i32) -> u64 {
        self.image_bits + 4 * (y as u64 * self.width() as u64 + x as u64)
    }

    fn mask_byte(&self, x: i32, y: i32) -> (u64, u8) {
        let stride = rules::mono_stride(self.width()) as u64;
        (self.mask_bits + y as u64 * stride + (x as u64 >> 3), 0x80 >> (x & 7))
    }

    fn mask_bit(&self, x: i32, y: i32) -> bool {
        let (at, bit) = self.mask_byte(x, y);
        ptr::read_u8(at) & bit != 0
    }

    fn set_mask_bit(&self, x: i32, y: i32, on: bool) {
        let (at, bit) = self.mask_byte(x, y);
        let b = ptr::read_u8(at);
        ptr::write_u8(at, if on { b | bit } else { b & !bit });
    }
}

/// A top-down DIB section, `bpp` 32 or 1 (black and white palette).
fn section(w: i32, h: i32, bpp: u16) -> Option<(u64, u64)> {
    let mono = bpp == 1;
    let mut bmi = BitmapInfo2 {
        header: BitmapInfoHeader {
            size: core::mem::size_of::<BitmapInfoHeader>() as u32,
            width: w,
            height: -h,
            planes: 1,
            bit_count: bpp,
            clr_used: if mono { 2 } else { 0 },
            ..BitmapInfoHeader::default()
        },
        // Black and white.
        colors: [0, if mono { 0x00FF_FFFF } else { 0 }],
    };
    let mut bits = 0u64;
    let h = im::CreateDIBSection(0, ptr::addr_of(&mut bmi), 0, ptr::addr_of(&mut bits), 0, 0);
    if h == 0 || bits == 0 {
        if h != 0 {
            im::DeleteObject(h);
        }
        return None;
    }
    Some((h, bits))
}

/// New bitmaps for `l.cap` images; the images below `keep` copied from
/// `old`, which is then deleted.
fn rebuild(l: &mut List, old: Option<List>, keep: usize) -> bool {
    let (w, h) = rules::bitmap_size(l.cap, l.cx, l.cy, l.v6);
    let Some((image, image_bits)) = section(w, h, 32) else { return false };
    let mask = if l.flags & ILC_MASK != 0 {
        match section(w, h, 1) {
            Some(m) => Some(m),
            None => {
                im::DeleteObject(image);
                return false;
            }
        }
    } else {
        None
    };
    let new = List { image, image_bits, mask: mask.map_or(0, |m| m.0), mask_bits: mask.map_or(0, |m| m.1), ..*l };
    if let Some(o) = old {
        for i in 0..keep.min(o.count) {
            copy_cell(&o, i, &new, i);
        }
        im::DeleteObject(o.image);
        if o.mask != 0 {
            im::DeleteObject(o.mask);
        }
    }
    *l = new;
    true
}

/// Image `si` of `s` onto image `di` of `d` (same image size).
fn copy_cell(s: &List, si: usize, d: &List, di: usize) {
    let ((sx, sy), (dx, dy)) = (s.cell(si), d.cell(di));
    for y in 0..s.cy {
        ptr::copy(d.pixel(dx, dy + y), s.pixel(sx, sy + y), 4 * s.cx as u64);
        if s.has_mask() && d.has_mask() {
            for x in 0..s.cx {
                d.set_mask_bit(dx + x, dy + y, s.mask_bit(sx + x, sy + y));
            }
        }
    }
}

/// Room for `adding` more images.
fn reserve(l: &mut List, adding: usize) -> bool {
    let cap = rules::grown(l.cap, l.count, adding, l.grow);
    if cap == l.cap {
        return true;
    }
    let old = *l;
    l.cap = cap;
    if rebuild(l, Some(old), old.count) {
        true
    } else {
        *l = old;
        false
    }
}

/// Run `f` with `bitmap` selected into a new memory DC.
fn with_dc<R>(bitmap: u64, f: impl FnOnce(u64) -> R) -> Option<R> {
    let dc = im::CreateCompatibleDC(0);
    if dc == 0 {
        return None;
    }
    let old = im::SelectObject(dc, bitmap);
    if old == 0 {
        im::DeleteDC(dc);
        return None;
    }
    let r = f(dc);
    im::SelectObject(dc, old);
    im::DeleteDC(dc);
    Some(r)
}

/// The images after a mask: black where it is set, as Windows keeps them
/// for its SRCAND and SRCPAINT drawing.
fn blacken(l: &List, first: usize, n: usize) {
    if !l.has_mask() {
        return;
    }
    for i in first..first + n {
        let (cx0, cy0) = l.cell(i);
        for y in cy0..cy0 + l.cy {
            for x in cx0..cx0 + l.cx {
                if l.mask_bit(x, y) {
                    ptr::write_u32(l.pixel(x, y), 0);
                }
            }
        }
    }
}

/// A bitmap's width and height (GetObject's BITMAP).
fn size_of(bitmap: u64) -> Option<(i32, i32)> {
    let mut bm = Bitmap::default();
    if im::GetObjectW(bitmap, core::mem::size_of::<Bitmap>() as i32, ptr::addr_of(&mut bm)) == 0 {
        return None;
    }
    Some((bm.width, bm.height))
}

/// `image`'s images (and `mask`'s) appended at `at`: the bitmap's width in
/// images, each copied into its cell.
fn put_bitmaps(l: &List, at: usize, n: usize, image: u64, mask: u64) {
    let _ = with_dc(image, |src| {
        with_dc(l.image, |dst| {
            for k in 0..n {
                let (x, y) = l.cell(at + k);
                im::BitBlt(dst, x, y, l.cx, l.cy, src, k as i32 * l.cx, 0, SRCCOPY);
            }
        })
    });
    if l.has_mask() && mask != 0 {
        let _ = with_dc(mask, |src| {
            with_dc(l.mask, |dst| {
                for k in 0..n {
                    let (x, y) = l.cell(at + k);
                    im::BitBlt(dst, x, y, l.cx, l.cy, src, k as i32 * l.cx, 0, SRCCOPY);
                }
            })
        });
    }
}

// ------------------------------------------------------------ exports

/// `HIMAGELIST ImageList_Create(int cx, int cy, UINT flags, int cInitial,
/// int cGrow)`: a zero size is NULL (run r3 `cc-il-create-zero-size 0`).
/// The bitmaps are 32 bits per pixel whatever ILC_COLOR* asks.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Create(cx: i32, cy: i32, flags: u32, initial: i32, grow: i32) -> u64 {
    crate::note_activated_context();
    if cx <= 0 || cy <= 0 {
        return 0;
    }
    let Some(block) = HeapBlock::new_zeroed(core::mem::size_of::<ListBlock>() as u64) else { return 0 };
    let initial = initial.max(1) as usize;
    let mut l = List {
        cx,
        cy,
        flags,
        bk: CLR_NONE,
        count: 0,
        cap: initial,
        grow: grow.max(1) as usize,
        v6: crate::v6(),
        initial,
        ..List::default()
    };
    if !rebuild(&mut l, None, 0) {
        return 0;
    }
    l.save(block.addr());
    // The table's, its address the program's HIMAGELIST, until
    // `ImageList_Destroy`.
    match crate::LIVE.insert(block) {
        Ok(h) => h,
        Err(_) => {
            destroy_bitmaps(&l);
            0
        }
    }
}

fn destroy_bitmaps(l: &List) {
    im::DeleteObject(l.image);
    if l.mask != 0 {
        im::DeleteObject(l.mask);
    }
}

/// `BOOL ImageList_Destroy(HIMAGELIST)`: NULL or a stale list is FALSE (run
/// r3 `cc-il-destroy-null 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Destroy(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        let Some(block) = crate::LIVE.remove(h) else { return 0 };
        destroy_bitmaps(&l);
        field!(GuestPtr::<ListBlock>::new(h), ListBlock.magic).write(0);
        drop(block);
        1
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetImageCount(h: Ptr) -> i32 {
    let h = nt_types::wide(h);
    crate::locked(|| List::read(h).map_or(0, |l| l.count as i32))
}

/// `int ImageList_Add(HIMAGELIST, HBITMAP image, HBITMAP mask)`: as many
/// images as the bitmap is wide; the first one's index, -1 on failure.
/// Windows ends it with ERROR_INVALID_HANDLE (run r3
/// `cc-il-add-two-wide 0 6`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Add(h: Ptr, image: SPtr, mask: SPtr) -> i32 {
    let h = nt_types::wide(h);
    let image = nt_types::wide_s(image);
    let mask = nt_types::wide_s(mask);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return -1 };
        let Some((w, _)) = size_of(image) else { return -1 };
        let n = rules::images_in(w, l.cx);
        if n == 0 || !reserve(&mut l, n) {
            return -1;
        }
        let at = l.count;
        put_bitmaps(&l, at, n, image, mask);
        if mask != 0 {
            blacken(&l, at, n);
        }
        l.count += n;
        l.save(h);
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        at as i32
    })
}

/// `int ImageList_AddMasked(HIMAGELIST, HBITMAP, COLORREF key)`: the mask
/// is where the image is the key colour (CLR_DEFAULT: its top-left
/// pixel's), and those pixels become black. The caller's error stays (run
/// r3 `cc-il-addmasked 2 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_AddMasked(h: Ptr, image: SPtr, key: u32) -> i32 {
    let h = nt_types::wide(h);
    let image = nt_types::wide_s(image);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return -1 };
        let Some((w, _)) = size_of(image) else { return -1 };
        let n = rules::images_in(w, l.cx);
        if n == 0 || !reserve(&mut l, n) {
            return -1;
        }
        let at = l.count;
        put_bitmaps(&l, at, n, image, 0);
        if l.has_mask() {
            let (x0, y0) = l.cell(at);
            let key = if key == CLR_DEFAULT {
                let p = ptr::read_u32(l.pixel(x0, y0)) & 0xFF_FFFF;
                ((p & 0xFF) << 16) | (p & 0xFF00) | (p >> 16)
            } else {
                key
            };
            for i in at..at + n {
                let (cx0, cy0) = l.cell(i);
                for y in cy0..cy0 + l.cy {
                    for x in cx0..cx0 + l.cx {
                        let m = rules::masked(ptr::read_u32(l.pixel(x, y)), key);
                        l.set_mask_bit(x, y, m);
                        if m {
                            ptr::write_u32(l.pixel(x, y), 0);
                        }
                    }
                }
            }
        }
        l.count += n;
        l.save(h);
        at as i32
    })
}

/// `int ImageList_ReplaceIcon(HIMAGELIST, int i, HICON)`: -1 appends; the
/// index, or -1 for an index out of range. Windows ends every call with
/// ERROR_INVALID_HANDLE (run r3 `cc-il-replaceicon-* 4 6`, `0 6`, `-1 6`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_ReplaceIcon(h: Ptr, i: i32, icon: SPtr) -> i32 {
    let h = nt_types::wide(h);
    let icon = nt_types::wide_s(icon);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return -1 };
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        let Some((at, append)) = rules::replace_target(i, l.count) else { return -1 };
        if append && !reserve(&mut l, 1) {
            return -1;
        }
        let (x, y) = l.cell(at);
        let flags = if l.has_mask() { DI_IMAGE } else { DI_IMAGE | DI_MASK };
        let _ = with_dc(l.image, |dc| {
            im::PatBlt(dc, x, y, l.cx, l.cy, BLACKNESS);
            im::DrawIconEx(dc, x, y, icon, l.cx, l.cy, 0, 0, flags);
        });
        if l.has_mask() {
            let _ = with_dc(l.mask, |dc| im::DrawIconEx(dc, x, y, icon, l.cx, l.cy, 0, 0, DI_MASK));
            blacken(&l, at, 1);
        }
        if append {
            l.count += 1;
        }
        l.save(h);
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        at as i32
    })
}

/// `BOOL ImageList_Remove(HIMAGELIST, int i)`: -1 removes them all; the
/// images after `i` move down.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Remove(h: Ptr, i: i32) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return 0 };
        if i == -1 {
            l.count = 0;
        } else if rules::valid(i, l.count) {
            for k in i as usize..l.count - 1 {
                copy_cell(&l, k + 1, &l, k);
            }
            l.count -= 1;
        } else {
            return 0;
        }
        l.save(h);
        1
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetIconSize(h: Ptr, cx: Ptr, cy: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let cx = nt_types::wide(cx);
    let cy = nt_types::wide(cy);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        if cx == 0 || cy == 0 {
            return 0;
        }
        ptr::write_u32(cx, l.cx as u32);
        ptr::write_u32(cy, l.cy as u32);
        1
    })
}

/// `BOOL ImageList_SetIconSize(HIMAGELIST, int cx, int cy)`: the list is
/// emptied (run r3 `cc-il-count-after-seticonsize 0`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_SetIconSize(h: Ptr, cx: i32, cy: i32) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return 0 };
        if cx <= 0 || cy <= 0 {
            return 0;
        }
        let old = l;
        l.cx = cx;
        l.cy = cy;
        l.count = 0;
        l.cap = l.initial;
        if !rebuild(&mut l, None, 0) {
            return 0;
        }
        destroy_bitmaps(&old);
        l.save(h);
        1
    })
}

/// `BOOL ImageList_GetImageInfo(HIMAGELIST, int i, IMAGEINFO *)`: the
/// list's own bitmaps and the image's rectangle in them.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetImageInfo(h: Ptr, i: i32, info: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let info = nt_types::wide(info);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        if !rules::valid(i, l.count) || info == 0 {
            return 0;
        }
        let (x, y) = l.cell(i as usize);
        // All 40 bytes, the unused fields 0, as before.
        GuestPtr::<ImageInfo>::new(info).write(ImageInfo {
            image: nt_types::narrow(l.image),
            mask: nt_types::narrow(l.mask),
            rc_image: Rect { left: x, top: y, right: x + l.cx, bottom: y + l.cy },
            ..ImageInfo::default()
        });
        1
    })
}

/// `HICON ImageList_GetIcon(HIMAGELIST, int i, UINT flags)`: an icon of the
/// image's size with its mask, hot spot at its centre (run r3
/// `cc-il-geticon-info`: 16x16x1 mask, 16x16x32 colour, hot 8,8).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetIcon(h: Ptr, i: i32, _flags: u32) -> u64 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        if !rules::valid(i, l.count) {
            return 0;
        }
        icon_of(&l, i as usize)
    })
}

fn icon_of(l: &List, i: usize) -> u64 {
    let (x, y) = l.cell(i);
    let color = im::CreateBitmap(l.cx, l.cy, 1, 32, 0);
    let mask = im::CreateBitmap(l.cx, l.cy, 1, 1, 0);
    let mut icon = 0;
    if color != 0 && mask != 0 {
        let _ = with_dc(color, |d| with_dc(l.image, |s| im::BitBlt(d, 0, 0, l.cx, l.cy, s, x, y, SRCCOPY)));
        let _ = with_dc(mask, |d| {
            if l.has_mask() {
                with_dc(l.mask, |s| im::BitBlt(d, 0, 0, l.cx, l.cy, s, x, y, SRCCOPY));
            } else {
                im::PatBlt(d, 0, 0, l.cx, l.cy, BLACKNESS);
            }
        });
        let mut ii =
            IconInfo { icon: 1, mask: nt_types::narrow(mask), color: nt_types::narrow(color), ..IconInfo::default() };
        icon = im::CreateIconIndirect(ptr::addr_of(&mut ii));
    }
    for b in [color, mask] {
        if b != 0 {
            im::DeleteObject(b);
        }
    }
    icon
}

/// Image `i` onto `hdc` at (`x`, `y`), over the list's background colour if
/// it has one. A bad index is FALSE with no error (run r3
/// `cc-il-draw-bad 0 12345`).
fn draw(l: &List, i: usize, hdc: u64, x: i32, y: i32, style: u32) -> bool {
    draw_part(l, i, hdc, (x, y, l.cx, l.cy), l.bk, style)
}

/// The top-left `cx` by `cy` of image `i` onto `hdc` at (`x`, `y`): through
/// its mask (SRCAND, then SRCPAINT) unless ILD_IMAGE, the mask alone under
/// ILD_MASK; `bk` fills behind a masked image unless it is CLR_NONE or the
/// style ILD_TRANSPARENT. The blending and overlay styles are not applied.
fn draw_part(l: &List, i: usize, hdc: u64, (x, y, cx, cy): (i32, i32, i32, i32), bk: u32, style: u32) -> bool {
    let (sx, sy) = l.cell(i);
    if bk != CLR_NONE && l.has_mask() && style & (ILD_TRANSPARENT | ILD_IMAGE | ILD_MASK) == 0 {
        let brush = im::CreateSolidBrush(bk & 0xFF_FFFF);
        let mut r = Rect { left: x, top: y, right: x + cx, bottom: y + cy };
        im::FillRect(hdc, ptr::addr_of(&mut r), brush);
        im::DeleteObject(brush);
    }
    if l.has_mask() && style & ILD_IMAGE == 0 {
        let ok = with_dc(l.mask, |m| {
            im::BitBlt(hdc, x, y, cx, cy, m, sx, sy, if style & ILD_MASK != 0 { SRCCOPY } else { SRCAND })
        });
        if ok != Some(1) {
            return false;
        }
        if style & ILD_MASK != 0 {
            return true;
        }
        return with_dc(l.image, |s| im::BitBlt(hdc, x, y, cx, cy, s, sx, sy, SRCPAINT)) == Some(1);
    }
    with_dc(l.image, |s| im::BitBlt(hdc, x, y, cx, cy, s, sx, sy, SRCCOPY)) == Some(1)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Draw(h: Ptr, i: i32, hdc: SPtr, x: i32, y: i32, style: u32) -> u32 {
    let h = nt_types::wide(h);
    let hdc = nt_types::wide_s(hdc);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        if !rules::valid(i, l.count) {
            return 0;
        }
        u32::from(draw(&l, i as usize, hdc, x, y, style))
    })
}

/// `BOOL ImageList_DrawEx(HIMAGELIST, int i, HDC, int x, int y, int dx, int
/// dy, COLORREF rgbBk, COLORREF rgbFg, UINT style)`: `dx` and `dy` 0 are the
/// whole image; `rgbBk` CLR_DEFAULT is the list's own colour (Learn).
/// `rgbFg` belongs to the blending styles, which are not applied.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ImageList_DrawEx(
    h: Ptr,
    i: i32,
    hdc: SPtr,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
    bk: u32,
    _fg: u32,
    style: u32,
) -> u32 {
    let h = nt_types::wide(h);
    let hdc = nt_types::wide_s(hdc);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        if !rules::valid(i, l.count) {
            return 0;
        }
        let part = |d: i32, whole: i32| if d <= 0 { whole } else { d.min(whole) };
        let bk = if bk == CLR_DEFAULT { l.bk } else { bk };
        u32::from(draw_part(&l, i as usize, hdc, (x, y, part(dx, l.cx), part(dy, l.cy)), bk, style))
    })
}

/// `COLORREF ImageList_SetBkColor(HIMAGELIST, COLORREF)`: the colour
/// before, CLR_NONE for none or a bad list.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_SetBkColor(h: Ptr, color: u32) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return CLR_NONE };
        let old = l.bk;
        l.bk = color;
        l.save(h);
        old
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetBkColor(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| List::read(h).map_or(CLR_NONE, |l| l.bk))
}

/// `BOOL ImageList_SetImageCount(HIMAGELIST, UINT)`: images past the new
/// count go; new ones hold nothing in particular (Learn), black here.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_SetImageCount(h: Ptr, count: u32) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(mut l) = List::read(h) else { return 0 };
        let count = count as usize;
        let more = count.saturating_sub(l.count);
        if count > MAX_IMAGES || (more > 0 && !reserve(&mut l, more)) {
            return 0;
        }
        l.count = count;
        l.save(h);
        1
    })
}

// ------------------------------------------------------------ drag images

/// The process's drag image (D372), minwine's own statics (no program
/// sees them), used only under the image lists' lock.
struct Drag {
    /// The one-image list copied at BeginDrag.
    list: AtomicU64,
    /// Its hot spot ([`pack`]ed).
    hot: AtomicU64,
    /// The window it was entered for, and the DC on it.
    hwnd: AtomicU64,
    dc: AtomicU64,
    /// Its place in window coordinates ([`pack`]ed).
    pos: AtomicU64,
    /// Shown (1) or not (0).
    shown: AtomicU64,
    /// The saved pixels under it while shown, and their DC.
    saved: AtomicU64,
    saved_dc: AtomicU64,
    /// Entered (1) or not (0).
    entered: AtomicU64,
}

static DRAG: Drag = Drag {
    list: AtomicU64::new(0),
    hot: AtomicU64::new(0),
    hwnd: AtomicU64::new(0),
    dc: AtomicU64::new(0),
    pos: AtomicU64::new(0),
    shown: AtomicU64::new(0),
    saved: AtomicU64::new(0),
    saved_dc: AtomicU64::new(0),
    entered: AtomicU64::new(0),
};

fn dget(k: &AtomicU64) -> u64 {
    k.load(Ordering::Relaxed)
}

fn dset(k: &AtomicU64, v: u64) {
    k.store(v, Ordering::Relaxed);
}

fn pair(v: u64) -> (i32, i32) {
    (v as u32 as i32, (v >> 32) as u32 as i32)
}

fn pack(x: i32, y: i32) -> u64 {
    u64::from(x as u32) | (u64::from(y as u32) << 32)
}

/// Where the drag image's corner is.
fn corner() -> (i32, i32) {
    let ((x, y), (hx, hy)) = (pair(dget(&DRAG.pos)), pair(dget(&DRAG.hot)));
    (x - hx, y - hy)
}

fn show_drag() {
    let Some(l) = List::read(dget(&DRAG.list)) else { return };
    let dc = dget(&DRAG.dc);
    if dc == 0 || dget(&DRAG.shown) != 0 {
        return;
    }
    let (x, y) = corner();
    let saved_dc = dget(&DRAG.saved_dc);
    im::BitBlt(saved_dc, 0, 0, l.cx, l.cy, dc, x, y, SRCCOPY);
    draw(&l, 0, dc, x, y, 0);
    dset(&DRAG.shown, 1);
}

fn hide_drag() {
    let Some(l) = List::read(dget(&DRAG.list)) else { return };
    let dc = dget(&DRAG.dc);
    if dc == 0 || dget(&DRAG.shown) == 0 {
        return;
    }
    let (x, y) = corner();
    im::BitBlt(dc, x, y, l.cx, l.cy, dget(&DRAG.saved_dc), 0, 0, SRCCOPY);
    dset(&DRAG.shown, 0);
}

fn leave_drag() {
    hide_drag();
    let dc = dget(&DRAG.dc);
    if dc != 0 {
        im::ReleaseDC(dget(&DRAG.hwnd), dc);
    }
    let sdc = dget(&DRAG.saved_dc);
    if sdc != 0 {
        im::DeleteDC(sdc);
    }
    let saved = dget(&DRAG.saved);
    if saved != 0 {
        im::DeleteObject(saved);
    }
    for k in [&DRAG.dc, &DRAG.hwnd, &DRAG.saved, &DRAG.saved_dc, &DRAG.entered] {
        dset(k, 0);
    }
}

/// `BOOL ImageList_BeginDrag(HIMAGELIST, int i, int dxHotspot, int
/// dyHotspot)`: image `i` copied as the drag image.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_BeginDrag(h: Ptr, i: i32, dx: i32, dy: i32) -> u32 {
    let h = nt_types::wide(h);
    crate::locked(|| {
        let Some(l) = List::read(h) else { return 0 };
        if !rules::valid(i, l.count) {
            return 0;
        }
        end_drag();
        let copy = ImageList_Create(l.cx, l.cy, l.flags, 1, 1);
        let Some(mut c) = List::read(copy) else { return 0 };
        copy_cell(&l, i as usize, &c, 0);
        c.count = 1;
        c.save(copy);
        dset(&DRAG.list, copy);
        dset(&DRAG.hot, pack(dx, dy));
        1
    })
}

/// `BOOL ImageList_DragEnter(HWND, int x, int y)`: the drag image shown in
/// the window at (`x`, `y`) of its window rectangle. Drawing on the screen
/// (no window) is not supported: FALSE with ERROR_NOT_SUPPORTED.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragEnter(hwnd: SPtr, x: i32, y: i32) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    crate::locked(|| {
        let Some(l) = List::read(dget(&DRAG.list)) else { return 0 };
        if hwnd == 0 || im::IsWindow(hwnd) == 0 {
            ptr::set_last_error(50);
            return 0;
        }
        leave_drag();
        let dc = im::GetWindowDC(hwnd);
        if dc == 0 {
            return 0;
        }
        let saved = im::CreateCompatibleBitmap(dc, l.cx, l.cy);
        let sdc = im::CreateCompatibleDC(dc);
        if saved == 0 || sdc == 0 {
            if saved != 0 {
                im::DeleteObject(saved);
            }
            if sdc != 0 {
                im::DeleteDC(sdc);
            }
            im::ReleaseDC(hwnd, dc);
            return 0;
        }
        im::SelectObject(sdc, saved);
        dset(&DRAG.hwnd, hwnd);
        dset(&DRAG.dc, dc);
        dset(&DRAG.saved, saved);
        dset(&DRAG.saved_dc, sdc);
        dset(&DRAG.pos, pack(x, y));
        dset(&DRAG.entered, 1);
        show_drag();
        1
    })
}

/// `BOOL ImageList_DragLeave(HWND)`: the window's drag image hidden and its
/// DC released. FALSE for a window the drag is not in (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragLeave(hwnd: SPtr) -> u32 {
    let hwnd = nt_types::wide_s(hwnd);
    crate::locked(|| {
        if dget(&DRAG.entered) == 0 || dget(&DRAG.hwnd) != hwnd {
            return 0;
        }
        leave_drag();
        1
    })
}

/// `HIMAGELIST ImageList_GetDragImage(POINT *place, POINT *hotspot)`: the
/// drag image's own list, NULL without a drag.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetDragImage(place: Ptr, hotspot: Ptr) -> u64 {
    crate::locked(|| {
        let list = dget(&DRAG.list);
        if list != 0 {
            for (out, v) in [(place, &DRAG.pos), (hotspot, &DRAG.hot)] {
                if out != 0 {
                    let (x, y) = pair(dget(v));
                    GuestPtr::<Point>::new(nt_types::wide(out)).write(Point { x, y });
                }
            }
        }
        list
    })
}

/// `BOOL ImageList_DragMove(int x, int y)`: FALSE with no drag (run r3
/// `cc-il-dragmove-after-end 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragMove(x: i32, y: i32) -> u32 {
    crate::locked(|| {
        if List::read(dget(&DRAG.list)).is_none() {
            return 0;
        }
        let shown = dget(&DRAG.shown) != 0;
        hide_drag();
        dset(&DRAG.pos, pack(x, y));
        if shown {
            show_drag();
        }
        1
    })
}

/// `BOOL ImageList_DragShowNolock(BOOL)`: shows or hides the drag image.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragShowNolock(show: u32) -> u32 {
    crate::locked(|| {
        if List::read(dget(&DRAG.list)).is_none() {
            return 0;
        }
        if show != 0 && dget(&DRAG.entered) != 0 {
            show_drag();
        } else {
            hide_drag();
        }
        1
    })
}

fn end_drag() {
    leave_drag();
    let copy = dget(&DRAG.list);
    dset(&DRAG.list, 0);
    if let Some(l) = List::read(copy)
        && let Some(block) = crate::LIVE.remove(copy)
    {
        destroy_bitmaps(&l);
        field!(GuestPtr::<ListBlock>::new(copy), ListBlock.magic).write(0);
        drop(block);
    }
}

/// `void ImageList_EndDrag(void)`: the drag image hidden and dropped.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_EndDrag() {
    crate::locked(end_drag);
}
