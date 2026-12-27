//! Image lists (D372, D398): a list's images and mask are DIB sections
//! comctl32 owns (32 bits per pixel, and 1 bit per pixel under ILC_MASK),
//! top-down, laid out by `controls::imagelist` (one row in version 5, one
//! column in version 6). Bitmaps and icons come in through BitBlt and
//! DrawIconEx; masks and transparent pixels are worked on in the
//! sections' memory. A list is reached through [`Lists`], which only their lock
//! gives (D1348).

use controls::imagelist as rules;
use controls::theme::Rect;
use core::mem::size_of;
use guest_common::field;
use guest_common::handles::HandleTable;
use guest_common::ptr::{self, GuestPtr};
use guest_common::sync::RwLock;
use nt_types::abi::{Bitmap, BitmapInfo2, BitmapInfoHeader, IconInfo, ImageInfo, Point};

use crate::block::Slot;
use crate::draw::{COLOR_WINDOW, MemoryDc, WindowDc, to_abi};
use crate::handle::{HBitmap, HBrush, HDc, HIcon, HImageList, Handle, Hwnd, Own};
use crate::imports::{self as im, HeapBlock, SrwLocks};
use crate::window::Window;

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
/// [`List`]'s fields, each in 8 bytes (signed ones sign-extended), 104 bytes
/// as before (D688 rule 3: a program sees the block's size). Read and saved
/// whole: under the image lists' lock once the handle is out.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ListBlock {
    magic: u64,
    cx: Slot<i32>,
    cy: Slot<i32>,
    flags: u32,
    /// The background colour (CLR_NONE: none).
    bk: u32,
    count: Slot<usize>,
    cap: Slot<usize>,
    grow: Slot<usize>,
    image: Slot<HBitmap>,
    image_bits: Slot<GuestPtr<u32>>,
    mask: Slot<HBitmap>,
    mask_bits: Slot<GuestPtr<u8>>,
    v6: Slot<bool>,
    initial: Slot<usize>,
}

const _: () = assert!(size_of::<ListBlock>() == 104);

/// A list's bitmap and its pixels' memory.
#[derive(Clone, Copy)]
struct Section<T> {
    bitmap: HBitmap,
    bits: GuestPtr<T>,
}

/// A list's state, read from and saved to its block.
#[derive(Clone, Copy)]
struct List {
    cx: i32,
    cy: i32,
    flags: u32,
    bk: u32,
    count: usize,
    cap: usize,
    grow: usize,
    image: Section<u32>,
    mask: Option<Section<u8>>,
    v6: bool,
    initial: usize,
}

impl From<ListBlock> for List {
    fn from(b: ListBlock) -> List {
        let mask = Section { bitmap: b.mask.get(), bits: b.mask_bits.get() };
        List {
            cx: b.cx.get(),
            cy: b.cy.get(),
            flags: b.flags,
            bk: b.bk,
            count: b.count.get(),
            cap: b.cap.get(),
            grow: b.grow.get(),
            image: Section { bitmap: b.image.get(), bits: b.image_bits.get() },
            mask: (!mask.bitmap.is_null()).then_some(mask),
            v6: b.v6.get(),
            initial: b.initial.get(),
        }
    }
}

impl From<&List> for ListBlock {
    fn from(l: &List) -> ListBlock {
        let mask = l.mask.unwrap_or(Section { bitmap: HBitmap::NULL, bits: GuestPtr::null() });
        ListBlock {
            magic: MAGIC,
            cx: Slot::new(l.cx),
            cy: Slot::new(l.cy),
            flags: l.flags,
            bk: l.bk,
            count: Slot::new(l.count),
            cap: Slot::new(l.cap),
            grow: Slot::new(l.grow),
            image: Slot::new(l.image.bitmap),
            image_bits: Slot::new(l.image.bits),
            mask: Slot::new(mask.bitmap),
            mask_bits: Slot::new(mask.bits),
            v6: Slot::new(l.v6),
            initial: Slot::new(l.initial),
        }
    }
}

/// One bit of a mask.
#[derive(Clone, Copy)]
struct MaskBit {
    at: GuestPtr<u8>,
    bit: u8,
}

impl MaskBit {
    fn get(self) -> bool {
        self.at.read() & self.bit != 0
    }

    fn set(self, on: bool) {
        let b = self.at.read();
        self.at.write(if on { b | self.bit } else { b & !self.bit });
    }
}

impl List {
    /// A new list's state, with its bitmaps; `None` without memory for them.
    fn new(cx: i32, cy: i32, flags: u32, initial: i32, grow: i32) -> Option<List> {
        let initial = initial.max(1) as usize;
        let v6 = crate::v6();
        let (image, mask) = bitmaps(initial, cx, cy, v6, flags)?;
        let grow = grow.max(1) as usize;
        Some(List { cx, cy, flags, bk: CLR_NONE, count: 0, cap: initial, grow, image, mask, v6, initial })
    }

    fn width(&self) -> i32 {
        rules::bitmap_size(self.cap, self.cx, self.cy, self.v6).0
    }

    /// Image `i`'s corner in the bitmaps.
    fn cell(&self, i: usize) -> (i32, i32) {
        rules::cell(i, self.cx, self.cy, self.v6)
    }

    fn pixel(&self, x: i32, y: i32) -> GuestPtr<u32> {
        self.image.bits.add(y as usize * self.width() as usize + x as usize)
    }

    fn mask_bit(&self, mask: Section<u8>, x: i32, y: i32) -> MaskBit {
        let stride = rules::mono_stride(self.width()) as usize;
        MaskBit { at: mask.bits.add(y as usize * stride + (x as usize >> 3)), bit: 0x80 >> (x & 7) }
    }

    /// Every pixel of the `n` images from `first` on.
    fn pixels(&self, first: usize, n: usize) -> impl Iterator<Item = (i32, i32)> {
        let l = *self;
        (first..first + n).flat_map(move |i| {
            let (x0, y0) = l.cell(i);
            (y0..y0 + l.cy).flat_map(move |y| (x0..x0 + l.cx).map(move |x| (x, y)))
        })
    }

    /// Its place for image `i` of the program's, if there is one.
    fn valid(&self, i: i32) -> Option<usize> {
        rules::valid(i, self.count).then_some(i as usize)
    }

    /// Room for `adding` more images.
    fn reserve(&mut self, adding: usize) -> bool {
        let cap = rules::grown(self.cap, self.count, adding, self.grow);
        if cap == self.cap {
            return true;
        }
        let Some((image, mask)) = bitmaps(cap, self.cx, self.cy, self.v6, self.flags) else { return false };
        let new = List { cap, image, mask, ..*self };
        (0..self.count).for_each(|i| self.copy_cell(i, &new, i));
        self.delete_bitmaps();
        *self = new;
        true
    }

    /// Image `i` onto image `to` of `other`, whose images are as large.
    fn copy_cell(&self, i: usize, other: &List, to: usize) {
        let ((sx, sy), (dx, dy)) = (self.cell(i), other.cell(to));
        for y in 0..self.cy {
            ptr::copy(other.pixel(dx, dy + y).addr(), self.pixel(sx, sy + y).addr(), 4 * self.cx as u64);
            if let (Some(from), Some(into)) = (self.mask, other.mask) {
                for x in 0..self.cx {
                    let on = self.mask_bit(from, sx + x, sy + y).get();
                    other.mask_bit(into, dx + x, dy + y).set(on);
                }
            }
        }
    }

    fn delete_bitmaps(&self) {
        im::DeleteObject(self.image.bitmap.into());
        if let Some(m) = self.mask {
            im::DeleteObject(m.bitmap.into());
        }
    }

    /// The images after a mask: black where it is set, as Windows keeps them
    /// for its SRCAND and SRCPAINT drawing.
    fn blacken(&self, first: usize, n: usize) {
        let Some(mask) = self.mask else { return };
        for (x, y) in self.pixels(first, n) {
            if self.mask_bit(mask, x, y).get() {
                self.pixel(x, y).write(0);
            }
        }
    }

    /// `image`'s images (and `mask`'s, if there is one) appended at `at`: the
    /// bitmap's width in images, each copied into its cell.
    fn put_bitmaps(&self, at: usize, n: usize, image: HBitmap, mask: HBitmap) {
        let put = |from: HBitmap, into: HBitmap| {
            let _ = with_dc(from, |src| {
                with_dc(into, |dst| {
                    for k in 0..n {
                        let (x, y) = self.cell(at + k);
                        im::BitBlt(dst, x, y, self.cx, self.cy, src, k as i32 * self.cx, 0, SRCCOPY);
                    }
                })
            });
        };
        put(image, self.image.bitmap);
        if let Some(m) = self.mask
            && !mask.is_null()
        {
            put(mask, m.bitmap);
        }
    }

    /// Image `i` onto `dc` at (`x`, `y`), over the list's background colour if
    /// it has one. A bad index is FALSE with no error (run r3
    /// `cc-il-draw-bad 0 12345`).
    fn draw(&self, i: usize, dc: HDc, x: i32, y: i32, style: u32) -> bool {
        self.draw_part(i, dc, Rect { l: x, t: y, r: x + self.cx, b: y + self.cy }, self.bk, style)
    }

    /// Image `i`'s top left onto `dc`, as much as fits in `r`: through
    /// its mask (SRCAND, then SRCPAINT) unless ILD_IMAGE, the mask alone under
    /// ILD_MASK; `bk` fills behind a masked image unless it is CLR_NONE or the
    /// style ILD_TRANSPARENT. The blending and overlay styles are not applied.
    fn draw_part(&self, i: usize, dc: HDc, r: Rect, bk: u32, style: u32) -> bool {
        let (sx, sy) = self.cell(i);
        let blt = |from: HBitmap, rop: u32| {
            with_dc(from, |src| im::BitBlt(dc, r.l, r.t, r.width(), r.height(), src, sx, sy, rop)) == Some(1)
        };
        if let Some(mask) = self.mask {
            if bk != CLR_NONE && style & (ILD_TRANSPARENT | ILD_IMAGE | ILD_MASK) == 0 {
                dc.fill_rgb(r, bk & 0xFF_FFFF);
            }
            if style & ILD_IMAGE == 0 {
                if style & ILD_MASK != 0 {
                    return blt(mask.bitmap, SRCCOPY);
                }
                return blt(mask.bitmap, SRCAND) && blt(self.image.bitmap, SRCPAINT);
            }
        }
        blt(self.image.bitmap, SRCCOPY)
    }

    /// An icon of image `i`, its hot spot at its centre; NULL without memory.
    fn icon(&self, i: usize) -> HIcon {
        let (x, y) = self.cell(i);
        let new = |bpp| {
            let b = im::CreateBitmap(self.cx, self.cy, 1, bpp, GuestPtr::null());
            (!b.is_null()).then(|| Own::new(b))
        };
        let (color, mask) = (new(32), new(1));
        let (Some(color), Some(mask)) = (color, mask) else { return HIcon::NULL };
        let copy = |to: &Own<HBitmap>, from: HBitmap| {
            let _ = with_dc(to.get(), |d| with_dc(from, |s| im::BitBlt(d, 0, 0, self.cx, self.cy, s, x, y, SRCCOPY)));
        };
        copy(&color, self.image.bitmap);
        match self.mask {
            Some(m) => copy(&mask, m.bitmap),
            None => {
                let _ = with_dc(mask.get(), |d| im::PatBlt(d, 0, 0, self.cx, self.cy, BLACKNESS));
            }
        }
        let (mask, color) = (mask.get().raw(), color.get().raw());
        im::CreateIconIndirect(GuestPtr::of(&mut IconInfo { icon: 1, mask, color, ..IconInfo::default() }))
    }
}

/// A top-down DIB section, `bpp` 32 or 1 (black and white palette).
fn section<T>(w: i32, h: i32, bpp: u16) -> Option<Section<T>> {
    let mono = bpp == 1;
    let mut bmi = BitmapInfo2 {
        header: BitmapInfoHeader {
            size: size_of::<BitmapInfoHeader>() as u32,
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
    let mut bits = GuestPtr::<u8>::null();
    let info = GuestPtr::of(&mut bmi).cast();
    let bitmap = im::CreateDIBSection(HDc::NULL, info, 0, GuestPtr::of(&mut bits), Handle::NULL, 0);
    if bitmap.is_null() || bits.is_null() {
        if !bitmap.is_null() {
            im::DeleteObject(bitmap.into());
        }
        return None;
    }
    Some(Section { bitmap, bits: bits.cast() })
}

/// The bitmaps for `cap` images: theirs, and their masks' under ILC_MASK.
fn bitmaps(cap: usize, cx: i32, cy: i32, v6: bool, flags: u32) -> Option<(Section<u32>, Option<Section<u8>>)> {
    let (w, h) = rules::bitmap_size(cap, cx, cy, v6);
    let image = section(w, h, 32)?;
    if flags & ILC_MASK == 0 {
        return Some((image, None));
    }
    let Some(mask) = section(w, h, 1) else {
        im::DeleteObject(image.bitmap.into());
        return None;
    };
    Some((image, Some(mask)))
}

/// Run `f` with `bitmap` selected into a new memory DC.
fn with_dc<R>(bitmap: HBitmap, f: impl FnOnce(HDc) -> R) -> Option<R> {
    let dc = MemoryDc::like(HDc::NULL).checked()?;
    let selected = dc.select(bitmap);
    selected.is_new().then(|| f(*dc))
}

/// A bitmap's width (GetObject's BITMAP).
fn width_of(bitmap: HBitmap) -> Option<i32> {
    let mut bm = Bitmap::default();
    let got = im::GetObjectW(bitmap.into(), size_of::<Bitmap>() as i32, GuestPtr::of(&mut bm).cast());
    (got != 0).then_some(bm.width)
}

// ------------------------------------------------------------ the lists

/// The live image lists, owned by the table, each one's handle its block's
/// address: a stale or foreign handle finds nothing.
static TABLE: HandleTable<HeapBlock, 1024, HImageList> = HandleTable::new();

/// The image lists and the drag image, which only their lock gives. A list's
/// bitmap can be selected in one device context at a time, so whoever draws
/// with it holds the lock alone.
static LISTS: RwLock<Lists, SrwLocks> = RwLock::new(Lists { drag: None });

struct Lists {
    drag: Option<Drag>,
}

impl Lists {
    fn block(h: HImageList) -> GuestPtr<ListBlock> {
        GuestPtr::new(h.wide())
    }

    fn get(&self, h: HImageList) -> Option<List> {
        TABLE.contains(h).then(|| Self::block(h).read().into())
    }

    fn save(&mut self, h: HImageList, l: &List) {
        Self::block(h).write(l.into());
    }

    /// Change the list `h` with `f`, which answers `None` only while it has
    /// changed nothing.
    fn change<R>(&mut self, h: HImageList, f: impl FnOnce(&mut List) -> Option<R>) -> Option<R> {
        let mut l = self.get(h)?;
        let r = f(&mut l)?;
        self.save(h, &l);
        Some(r)
    }

    /// The list `h` goes, and its bitmaps.
    fn destroy(&mut self, h: HImageList) -> bool {
        let Some(l) = self.get(h) else { return false };
        let Some(block) = TABLE.remove(h) else { return false };
        l.delete_bitmaps();
        field!(Self::block(h), ListBlock.magic).write(0);
        drop(block);
        true
    }
}

/// A new list; NULL without memory.
fn create(cx: i32, cy: i32, flags: u32, initial: i32, grow: i32) -> HImageList {
    if cx <= 0 || cy <= 0 {
        return HImageList::NULL;
    }
    let Some(block) = HeapBlock::new_zeroed(size_of::<ListBlock>() as u64) else { return HImageList::NULL };
    let Some(l) = List::new(cx, cy, flags, initial, grow) else { return HImageList::NULL };
    GuestPtr::<ListBlock>::new(block.addr()).write((&l).into());
    // The table's, its address the program's HIMAGELIST, until
    // `ImageList_Destroy`.
    TABLE.insert(block).unwrap_or_else(|_| {
        l.delete_bitmaps();
        HImageList::NULL
    })
}

/// What the controls do with a list the program gave them, or none.
impl HImageList {
    /// Its images' size, (0, 0) without a list.
    pub(crate) fn image_size(self) -> (i32, i32) {
        let lists = LISTS.read();
        lists.get(self).map_or((0, 0), |l| (l.cx, l.cy))
    }

    pub(crate) fn count(self) -> i32 {
        let lists = LISTS.read();
        lists.get(self).map_or(0, |l| l.count as i32)
    }

    /// Image `i` at (`x`, `y`), over what is there. ILD_TRANSPARENT.
    pub(crate) fn draw(self, i: i32, dc: HDc, x: i32, y: i32) {
        self.draw_styled(i, dc, x, y, ILD_TRANSPARENT);
    }

    /// Image `i` at (`x`, `y`), drawn as the `ILD_*` flags `style` say.
    pub(crate) fn draw_styled(self, i: i32, dc: HDc, x: i32, y: i32, style: u32) -> bool {
        let lists = LISTS.write();
        lists.get(self).is_some_and(|l| l.valid(i).is_some_and(|i| l.draw(i, dc, x, y, style)))
    }

    /// The state images of the check-box styles: `blank` empty images, then an
    /// unchecked and a checked box of the font's size, as DrawFrameControl
    /// draws them (Learn, TVS_CHECKBOXES).
    pub(crate) fn check_boxes(blank: i32) -> HImageList {
        const SIDE: i32 = 16;
        // ILC_COLOR32.
        let list = create(SIDE, SIDE, 0x20, blank + 2, 0);
        let width = SIDE * (blank + 2);
        let (dc, bitmap) = {
            let screen = WindowDc::of(Hwnd::NULL);
            (MemoryDc::like(*screen), Own::new(im::CreateCompatibleBitmap(*screen, width, SIDE)))
        };
        {
            let _bitmap = dc.select(bitmap.get());
            dc.fill(Rect { l: 0, t: 0, r: width, b: SIDE }, COLOR_WINDOW);
            for checked in 0..2 {
                let l = SIDE * (blank + checked);
                // DFC_BUTTON, DFCS_BUTTONCHECK | DFCS_FLAT, DFCS_CHECKED.
                let state = 0x4000 | if checked == 1 { 0x400 } else { 0 };
                dc.frame_control(Rect { l: l + 2, t: 2, r: l + 15, b: 15 }, 4, state);
            }
        }
        drop(dc);
        ImageList_Add(list, bitmap.get(), HBitmap::NULL);
        list
    }

    /// The control that made it is done with it.
    pub(crate) fn destroy(self) {
        ImageList_Destroy(self);
    }
}

// ------------------------------------------------------------ exports

/// `HIMAGELIST ImageList_Create(int cx, int cy, UINT flags, int cInitial,
/// int cGrow)`: a zero size is NULL (run r3 `cc-il-create-zero-size 0`).
/// The bitmaps are 32 bits per pixel whatever ILC_COLOR* asks.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Create(cx: i32, cy: i32, flags: u32, initial: i32, grow: i32) -> HImageList {
    crate::note_activated_context();
    create(cx, cy, flags, initial, grow)
}

/// `BOOL ImageList_Destroy(HIMAGELIST)`: NULL or a stale list is FALSE (run
/// r3 `cc-il-destroy-null 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Destroy(h: HImageList) -> u32 {
    let mut lists = LISTS.write();
    lists.destroy(h).into()
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetImageCount(h: HImageList) -> i32 {
    h.count()
}

/// `int ImageList_Add(HIMAGELIST, HBITMAP image, HBITMAP mask)`: as many
/// images as the bitmap is wide; the first one's index, -1 on failure.
/// Windows ends it with ERROR_INVALID_HANDLE (run r3
/// `cc-il-add-two-wide 0 6`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Add(h: HImageList, image: HBitmap, mask: HBitmap) -> i32 {
    let mut lists = LISTS.write();
    let at = lists.change(h, |l| {
        let (at, n) = append(l, image, mask)?;
        if !mask.is_null() {
            l.blacken(at, n);
        }
        Some(at as i32)
    });
    if at.is_some() {
        ptr::set_last_error(ERROR_INVALID_HANDLE);
    }
    at.unwrap_or(-1)
}

/// The bitmap's images at the end of `l`: the first one's index and how many;
/// `None` for no bitmap or without memory.
fn append(l: &mut List, image: HBitmap, mask: HBitmap) -> Option<(usize, usize)> {
    let n = rules::images_in(width_of(image)?, l.cx);
    if n == 0 || !l.reserve(n) {
        return None;
    }
    let at = l.count;
    l.put_bitmaps(at, n, image, mask);
    l.count += n;
    Some((at, n))
}

/// `int ImageList_AddMasked(HIMAGELIST, HBITMAP, COLORREF key)`: the mask
/// is where the image is the key colour (CLR_DEFAULT: its top-left
/// pixel's), and those pixels become black. The caller's error stays (run
/// r3 `cc-il-addmasked 2 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_AddMasked(h: HImageList, image: HBitmap, key: u32) -> i32 {
    let mut lists = LISTS.write();
    let at = lists.change(h, |l| {
        let (at, n) = append(l, image, HBitmap::NULL)?;
        if let Some(mask) = l.mask {
            let (x0, y0) = l.cell(at);
            let key = if key == CLR_DEFAULT {
                let p = l.pixel(x0, y0).read() & 0xFF_FFFF;
                ((p & 0xFF) << 16) | (p & 0xFF00) | (p >> 16)
            } else {
                key
            };
            for (x, y) in l.pixels(at, n) {
                let m = rules::masked(l.pixel(x, y).read(), key);
                l.mask_bit(mask, x, y).set(m);
                if m {
                    l.pixel(x, y).write(0);
                }
            }
        }
        Some(at as i32)
    });
    at.unwrap_or(-1)
}

/// `int ImageList_ReplaceIcon(HIMAGELIST, int i, HICON)`: -1 appends; the
/// index, or -1 for an index out of range. Windows ends every call with
/// ERROR_INVALID_HANDLE (run r3 `cc-il-replaceicon-* 4 6`, `0 6`, `-1 6`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_ReplaceIcon(h: HImageList, i: i32, icon: HIcon) -> i32 {
    let mut lists = LISTS.write();
    let at = lists.change(h, |l| {
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        let (at, append) = rules::replace_target(i, l.count)?;
        if append && !l.reserve(1) {
            return None;
        }
        let (x, y) = l.cell(at);
        let flags = if l.mask.is_some() { DI_IMAGE } else { DI_IMAGE | DI_MASK };
        let draw = |dc: HDc, flags: u32| im::DrawIconEx(dc, x, y, icon, l.cx, l.cy, 0, HBrush::NULL, flags);
        let _ = with_dc(l.image.bitmap, |dc| {
            im::PatBlt(dc, x, y, l.cx, l.cy, BLACKNESS);
            draw(dc, flags);
        });
        if let Some(mask) = l.mask {
            let _ = with_dc(mask.bitmap, |dc| draw(dc, DI_MASK));
            l.blacken(at, 1);
        }
        if append {
            l.count += 1;
        }
        ptr::set_last_error(ERROR_INVALID_HANDLE);
        Some(at as i32)
    });
    at.unwrap_or(-1)
}

/// `BOOL ImageList_Remove(HIMAGELIST, int i)`: -1 removes them all; the
/// images after `i` move down.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Remove(h: HImageList, i: i32) -> u32 {
    let mut lists = LISTS.write();
    let done = lists.change(h, |l| {
        if i == -1 {
            l.count = 0;
            return Some(());
        }
        let i = l.valid(i)?;
        (i..l.count - 1).for_each(|k| l.copy_cell(k + 1, l, k));
        l.count -= 1;
        Some(())
    });
    done.is_some().into()
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetIconSize(h: HImageList, cx: GuestPtr<i32>, cy: GuestPtr<i32>) -> u32 {
    let lists = LISTS.read();
    let Some(l) = lists.get(h) else { return 0 };
    if cx.is_null() || cy.is_null() {
        return 0;
    }
    cx.write(l.cx);
    cy.write(l.cy);
    1
}

/// `BOOL ImageList_SetIconSize(HIMAGELIST, int cx, int cy)`: the list is
/// emptied (run r3 `cc-il-count-after-seticonsize 0`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_SetIconSize(h: HImageList, cx: i32, cy: i32) -> u32 {
    let mut lists = LISTS.write();
    let done = lists.change(h, |l| {
        if cx <= 0 || cy <= 0 {
            return None;
        }
        let (image, mask) = bitmaps(l.initial, cx, cy, l.v6, l.flags)?;
        l.delete_bitmaps();
        *l = List { cx, cy, count: 0, cap: l.initial, image, mask, ..*l };
        Some(())
    });
    done.is_some().into()
}

/// `BOOL ImageList_GetImageInfo(HIMAGELIST, int i, IMAGEINFO *)`: the
/// list's own bitmaps and the image's rectangle in them.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetImageInfo(h: HImageList, i: i32, info: GuestPtr<ImageInfo>) -> u32 {
    let lists = LISTS.read();
    let Some(l) = lists.get(h) else { return 0 };
    let Some(i) = l.valid(i).filter(|_| !info.is_null()) else { return 0 };
    let (x, y) = l.cell(i);
    // All 40 bytes, the unused fields 0, as before.
    info.write(ImageInfo {
        image: l.image.bitmap.raw(),
        mask: l.mask.map_or(HBitmap::NULL, |m| m.bitmap).raw(),
        rc_image: to_abi(Rect { l: x, t: y, r: x + l.cx, b: y + l.cy }),
        ..ImageInfo::default()
    });
    1
}

/// `HICON ImageList_GetIcon(HIMAGELIST, int i, UINT flags)`: an icon of the
/// image's size with its mask, hot spot at its centre (run r3
/// `cc-il-geticon-info`: 16x16x1 mask, 16x16x32 colour, hot 8,8).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetIcon(h: HImageList, i: i32, _flags: u32) -> HIcon {
    let lists = LISTS.write();
    lists.get(h).and_then(|l| Some(l.icon(l.valid(i)?))).unwrap_or(HIcon::NULL)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_Draw(h: HImageList, i: i32, dc: HDc, x: i32, y: i32, style: u32) -> u32 {
    h.draw_styled(i, dc, x, y, style).into()
}

/// `BOOL ImageList_DrawEx(HIMAGELIST, int i, HDC, int x, int y, int dx, int
/// dy, COLORREF rgbBk, COLORREF rgbFg, UINT style)`: `dx` and `dy` 0 are the
/// whole image; `rgbBk` CLR_DEFAULT is the list's own colour (Learn).
/// `rgbFg` belongs to the blending styles, which are not applied.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn ImageList_DrawEx(
    h: HImageList,
    i: i32,
    dc: HDc,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
    bk: u32,
    _fg: u32,
    style: u32,
) -> u32 {
    let lists = LISTS.write();
    let Some(l) = lists.get(h) else { return 0 };
    let Some(i) = l.valid(i) else { return 0 };
    let part = |d: i32, whole: i32| if d <= 0 { whole } else { d.min(whole) };
    let bk = if bk == CLR_DEFAULT { l.bk } else { bk };
    l.draw_part(i, dc, Rect { l: x, t: y, r: x + part(dx, l.cx), b: y + part(dy, l.cy) }, bk, style).into()
}

/// `COLORREF ImageList_SetBkColor(HIMAGELIST, COLORREF)`: the colour
/// before, CLR_NONE for none or a bad list.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_SetBkColor(h: HImageList, color: u32) -> u32 {
    let mut lists = LISTS.write();
    lists.change(h, |l| Some(core::mem::replace(&mut l.bk, color))).unwrap_or(CLR_NONE)
}

#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetBkColor(h: HImageList) -> u32 {
    let lists = LISTS.read();
    lists.get(h).map_or(CLR_NONE, |l| l.bk)
}

/// `BOOL ImageList_SetImageCount(HIMAGELIST, UINT)`: images past the new
/// count go; new ones hold nothing in particular (Learn), black here.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_SetImageCount(h: HImageList, count: u32) -> u32 {
    let mut lists = LISTS.write();
    let done = lists.change(h, |l| {
        let count = count as usize;
        let more = count.saturating_sub(l.count);
        if count > MAX_IMAGES || (more > 0 && !l.reserve(more)) {
            return None;
        }
        l.count = count;
        Some(())
    });
    done.is_some().into()
}

// ------------------------------------------------------------ drag images

/// The process's drag image (D372), under the image lists' lock.
struct Drag {
    /// The one-image list copied at BeginDrag.
    list: HImageList,
    /// Its hot spot.
    hot: (i32, i32),
    /// Its place in the window's coordinates, kept from one window to the
    /// next.
    pos: (i32, i32),
    entered: Option<Entered>,
}

/// The window a drag image is in.
struct Entered {
    window: Hwnd,
    dc: WindowDc,
    /// The pixels under the image while it shows, in a bitmap of their own.
    saved: Saved,
    shown: bool,
}

/// A bitmap in a memory device context, both deleted when dropped.
struct Saved {
    dc: MemoryDc,
    _bitmap: Own<HBitmap>,
}

impl Drag {
    /// Where the image's corner is.
    fn corner(&self) -> (i32, i32) {
        (self.pos.0 - self.hot.0, self.pos.1 - self.hot.1)
    }

    /// Show the image, `l`'s, in the window it is in.
    fn show(&mut self, l: &List) {
        let (x, y) = self.corner();
        let Some(e) = self.entered.as_mut().filter(|e| !e.shown) else { return };
        im::BitBlt(*e.saved.dc, 0, 0, l.cx, l.cy, *e.dc, x, y, SRCCOPY);
        l.draw(0, *e.dc, x, y, 0);
        e.shown = true;
    }

    /// Put the pixels under it back.
    fn hide(&mut self, l: &List) {
        let (x, y) = self.corner();
        let Some(e) = self.entered.as_mut().filter(|e| e.shown) else { return };
        im::BitBlt(*e.dc, x, y, l.cx, l.cy, *e.saved.dc, 0, 0, SRCCOPY);
        e.shown = false;
    }
}

impl Lists {
    /// The drag image and its list, while there is a drag.
    fn dragged(&mut self) -> Option<(&mut Drag, List)> {
        let l = self.get(self.drag.as_ref()?.list)?;
        Some((self.drag.as_mut()?, l))
    }

    /// Out of the window the drag image is in.
    fn leave_window(&mut self) {
        if let Some((drag, l)) = self.dragged() {
            drag.hide(&l);
        }
        if let Some(drag) = &mut self.drag {
            drag.entered = None;
        }
    }

    /// The drag image goes.
    fn end_drag(&mut self) {
        self.leave_window();
        if let Some(drag) = self.drag.take() {
            self.destroy(drag.list);
        }
    }
}

/// `BOOL ImageList_BeginDrag(HIMAGELIST, int i, int dxHotspot, int
/// dyHotspot)`: image `i` copied as the drag image.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_BeginDrag(h: HImageList, i: i32, dx: i32, dy: i32) -> u32 {
    let mut lists = LISTS.write();
    let Some(l) = lists.get(h) else { return 0 };
    let Some(i) = l.valid(i) else { return 0 };
    lists.end_drag();
    let list = create(l.cx, l.cy, l.flags, 1, 1);
    let copied = lists.change(list, |copy| {
        l.copy_cell(i, copy, 0);
        copy.count = 1;
        Some(())
    });
    if copied.is_none() {
        return 0;
    }
    lists.drag = Some(Drag { list, hot: (dx, dy), pos: (0, 0), entered: None });
    1
}

/// `BOOL ImageList_DragEnter(HWND, int x, int y)`: the drag image shown in
/// the window at (`x`, `y`) of its window rectangle. Drawing on the screen
/// (no window) is not supported: FALSE with ERROR_NOT_SUPPORTED.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragEnter(window: Hwnd, x: i32, y: i32) -> u32 {
    let mut lists = LISTS.write();
    if lists.dragged().is_none() {
        return 0;
    }
    if window.is_null() || !window.exists() {
        ptr::set_last_error(50);
        return 0;
    }
    lists.leave_window();
    let Some((drag, l)) = lists.dragged() else { return 0 };
    let dc = WindowDc::whole(window);
    if dc.is_null() {
        return 0;
    }
    let bitmap = Own::new(im::CreateCompatibleBitmap(*dc, l.cx, l.cy));
    let Some(memory) = MemoryDc::like(*dc).checked().filter(|_| !bitmap.get().is_null()) else { return 0 };
    memory.keep(bitmap.get());
    let saved = Saved { dc: memory, _bitmap: bitmap };
    drag.entered = Some(Entered { window, dc, saved, shown: false });
    drag.pos = (x, y);
    drag.show(&l);
    1
}

/// `BOOL ImageList_DragLeave(HWND)`: the window's drag image hidden and its
/// DC released. FALSE for a window the drag is not in (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragLeave(window: Hwnd) -> u32 {
    let mut lists = LISTS.write();
    if !lists.drag.as_ref().is_some_and(|d| d.entered.as_ref().is_some_and(|e| e.window == window)) {
        return 0;
    }
    lists.leave_window();
    1
}

/// `HIMAGELIST ImageList_GetDragImage(POINT *place, POINT *hotspot)`: the
/// drag image's own list, NULL without a drag.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_GetDragImage(place: GuestPtr<Point>, hotspot: GuestPtr<Point>) -> HImageList {
    let lists = LISTS.read();
    let Some(drag) = &lists.drag else { return HImageList::NULL };
    for (out, (x, y)) in [(place, drag.pos), (hotspot, drag.hot)] {
        if !out.is_null() {
            out.write(Point { x, y });
        }
    }
    drag.list
}

/// `BOOL ImageList_DragMove(int x, int y)`: FALSE with no drag (run r3
/// `cc-il-dragmove-after-end 0 12345`).
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragMove(x: i32, y: i32) -> u32 {
    let mut lists = LISTS.write();
    let Some((drag, l)) = lists.dragged() else { return 0 };
    let shown = drag.entered.as_ref().is_some_and(|e| e.shown);
    drag.hide(&l);
    drag.pos = (x, y);
    if shown {
        drag.show(&l);
    }
    1
}

/// `BOOL ImageList_DragShowNolock(BOOL)`: shows or hides the drag image.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_DragShowNolock(show: u32) -> u32 {
    let mut lists = LISTS.write();
    let Some((drag, l)) = lists.dragged() else { return 0 };
    if show != 0 {
        drag.show(&l);
    } else {
        drag.hide(&l);
    }
    1
}

/// `void ImageList_EndDrag(void)`: the drag image hidden and dropped.
#[unsafe(no_mangle)]
pub extern "system" fn ImageList_EndDrag() {
    let mut lists = LISTS.write();
    lists.end_drag();
}
