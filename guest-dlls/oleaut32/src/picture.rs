//! The standard picture object (D1320, D1491): `IPicture`, its properties through
//! `IDispatch` as `IPictureDisp`, picture files, and those who listen.
//!
//! Bitmaps, icons, cursors, GIF and JPEG images and metafiles are read. PNG images
//! are not, as on Windows: `CTL_E_INVALIDPICTURE`, as what is no picture has.

use automation::font::{HIMETRIC, himetric};
use automation::image::{self, Gif, Kind};
use automation::jpeg::{Jpeg, Refused};
use com::guid::CLSID_STDPICTURE;
use com::hr;
use com::variant::{Val, vt};
use core::sync::atomic::{AtomicBool, Ordering};
use guest_common::com::{
    BStr, Com, Guid, IConnectionPointContainer, IDispatch, IPersist, IPersistStream, IPicture, IPictureDisp, IStream,
    IUnknown, Identified, received, stream_seek,
};
use guest_common::object::{Answer, Class, Implements, OK, Shared, Table, Weak, check, code, create};
use guest_common::ptr::{GuestPtr, GuestSlice, start_of, start_of_mut};
use guest_common::sync::SpinLock;
use guest_common::{class, implement};
use nt_types::abi::{Bitmap, BitmapInfoHeader, IconInfo, PictDesc, Point, Rect, Variant};
use nt_types::{Ptr, wide};
use ole_core::picture as metafile;

use crate::base::{self, HEAP, Vector, append, cleared, push, read_part, read_text, there, touch, write_all, zeroed};
use crate::connect::{self, Listeners, Owner, container};
use crate::font::screen_dpi;
use crate::handle::{
    Freed, HBitmap, HBrush, HDc, HEnhMetafile, HGdiObj, HGlobal, HIcon, HMetafile, HPalette, Handle, Hwnd, Owned,
    Selected, memory_dc, ole_handle,
};
use crate::imports::{self as k, ProcessHeap, RwLock};
use crate::late::{gdi32, user32};
use crate::members::{Arguments, Member, Members, What, dispatch};
use crate::spare::Spare;
use crate::system::File;
use crate::variant::Held;

/// A picture's members: their `DISPID`s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Property {
    Handle = 0,
    Palette = 2,
    Type = 3,
    Width = 4,
    Height = 5,
    Render = 6,
}

impl From<Property> for i32 {
    fn from(p: Property) -> i32 {
        p as i32
    }
}

/// More than one property (`DISPID_UNKNOWN`).
const ALL: i32 = -1;

/// `PICTYPE_…` (`olectl.h`).
mod pic_type {
    pub const UNINITIALIZED: i16 = -1;
    pub const NONE: i16 = 0;
    pub const BITMAP: i16 = 1;
    pub const METAFILE: i16 = 2;
    pub const ICON: i16 = 3;
    pub const ENHMETAFILE: i16 = 4;
}

const PICTURE_SCALABLE: u32 = 1;
const PICTURE_TRANSPARENT: u32 = 2;

const CTL_E_FILENOTFOUND: u32 = 0x800A_0035;
const CTL_E_INVALIDPROPERTYVALUE: u32 = 0x800A_017C;
const CTL_E_INVALIDPICTURE: u32 = 0x800A_01E1;
const INET_E_RESOURCE_NOT_FOUND: u32 = 0x800C_0005;
const INET_E_UNKNOWN_PROTOCOL: u32 = 0x800C_000D;

/// The first of a `StdPicture`'s bytes ([MS-OFORMS] 2.4.13).
const PREAMBLE: u32 = 0x746C;

// ------------------------------------------------------------ what is shown

/// What a picture shows, by the handle that a program can have of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    /// Nothing yet.
    Uninitialized,
    None,
    Bitmap(HBitmap),
    Icon(HIcon),
    Metafile(HMetafile),
    Enhanced(HEnhMetafile),
}

impl Shown {
    fn kind(self) -> i16 {
        match self {
            Shown::Uninitialized => pic_type::UNINITIALIZED,
            Shown::None => pic_type::NONE,
            Shown::Bitmap(_) => pic_type::BITMAP,
            Shown::Icon(_) => pic_type::ICON,
            Shown::Metafile(_) => pic_type::METAFILE,
            Shown::Enhanced(_) => pic_type::ENHMETAFILE,
        }
    }

    fn handle(self) -> u32 {
        match self {
            Shown::Uninitialized | Shown::None => 0,
            Shown::Bitmap(h) => ole_handle(h),
            Shown::Icon(h) => ole_handle(h),
            Shown::Metafile(h) => ole_handle(h),
            Shown::Enhanced(h) => ole_handle(h),
        }
    }

    fn destroy(self) {
        match self {
            Shown::Uninitialized | Shown::None => {}
            Shown::Bitmap(h) => drop(Owned::new(h)),
            Shown::Icon(h) => drop(Owned::new(h)),
            Shown::Metafile(h) => drop(Owned::new(h)),
            Shown::Enhanced(h) => drop(Owned::new(h)),
        }
    }
}

/// A handle that a picture shows. Whoever draws it has a reference, so that what the
/// picture owns is destroyed after its last use.
struct Kept {
    shown: Shown,
    /// It is the picture's, and so are the palettes (native run D25).
    own: AtomicBool,
    /// Every palette that it had: they all go at the end, and none before (native run
    /// D27).
    palettes: RwLock<Vector<HPalette>>,
}

impl Kept {
    fn had(&self, palette: HPalette) -> Result<(), u32> {
        let mut all = self.palettes.write();
        if palette.is_null() || all.contains(&palette) { Ok(()) } else { push(&mut all, palette) }
    }
}

class! { Kept in ProcessHeap { IUnknown }
    fn end(&self) {
        if self.own.load(Ordering::Acquire) {
            self.shown.destroy();
            self.palettes.read().iter().for_each(|&p| drop(Owned::new(p)));
        }
    }
}

/// How many units of a program's metafile are in an inch.
const TWIPS: u16 = 1440;

/// A width and a height.
type Extent = [i32; 2];

/// How large what is shown is.
#[derive(Clone, Copy, Debug, Default)]
struct Extents {
    pixels: Extent,
    /// In hundredths of a millimetre.
    size: Extent,
}

impl Extents {
    fn of_pixels(pixels: Extent) -> Extents {
        let dpi = screen_dpi();
        Extents { pixels, size: pixels.map(|p| himetric(p, dpi)) }
    }

    /// Those of a metafile, which has no pixels.
    fn of_metafile(size: [u32; 2]) -> Extents {
        Extents { pixels: [0; 2], size: size.map(|n| i32::try_from(n).unwrap_or(i32::MAX)) }
    }

    fn of(shown: Shown) -> Extents {
        match shown {
            Shown::Bitmap(h) => Extents::of_pixels(bitmap_size(h)),
            Shown::Icon(h) => Extents::of_pixels(IconParts::of(h).map_or([0; 2], |i| i.size())),
            Shown::Enhanced(h) => {
                let size = enhanced_bits(h).ok().and_then(|b| metafile::frame(&b).ok());
                size.map_or_else(Extents::default, Extents::of_metafile)
            }
            _ => Extents::default(),
        }
    }
}

/// What a picture shows at one moment.
#[derive(Clone)]
struct Image {
    kept: Shared<Kept>,
    extents: Extents,
    /// The one that is used: the program can choose another.
    palette: HPalette,
}

impl Image {
    fn new(shown: Shown, palette: HPalette, own: bool, extents: Extents) -> Result<Image, u32> {
        let palettes = RwLock::new(Vector::new_in(HEAP));
        let kept = create(Kept { shown, own: AtomicBool::new(false), palettes })?;
        kept.had(palette)?;
        kept.own.store(own, Ordering::Release);
        Ok(Image { kept, extents, palette })
    }

    fn blank(shown: Shown) -> Result<Image, u32> {
        Image::new(shown, HPalette::NULL, false, Extents::default())
    }

    /// What was made of a file: the picture's own.
    fn made<H: Freed>(h: Owned<H>, shown: fn(H) -> Shown, extents: Option<Extents>) -> Result<Image, u32> {
        let extents = extents.unwrap_or_else(|| Extents::of(shown(h.get())));
        // Without memory for the object `h` is still here to be destroyed.
        let image = Image::new(shown(h.get()), HPalette::NULL, false, extents)?;
        image.kept.own.store(true, Ordering::Release);
        let _ = h.into_handle();
        Ok(image)
    }

    fn shown(&self) -> Shown {
        self.kept.shown
    }

    fn is_same(&self, other: &Image) -> bool {
        core::ptr::eq(&raw const *self.kept, &raw const *other.kept)
    }
}

fn bitmap_info(bitmap: HBitmap) -> Option<Bitmap> {
    let mut b = Bitmap::default();
    let n = size_of::<Bitmap>() as u32;
    (!bitmap.is_null() && gdi32::GetObjectW(bitmap, n, GuestPtr::of(&mut b)) == Some(n)).then_some(b)
}

fn bitmap_size(bitmap: HBitmap) -> Extent {
    bitmap_info(bitmap).map_or([0; 2], |b| [b.width, b.height])
}

/// An icon's bitmaps, which `GetIconInfo` makes for its caller.
struct IconParts {
    mask: Option<Owned<HBitmap>>,
    colour: Option<Owned<HBitmap>>,
}

impl IconParts {
    fn of(icon: HIcon) -> Option<IconParts> {
        let mut i = IconInfo::default();
        user32::GetIconInfo(icon, GuestPtr::of(&mut i)).filter(|&done| done != 0)?;
        let [mask, colour] = [i.mask, i.color].map(|h| Owned::new(HBitmap::new(h as Ptr)));
        Some(IconParts { mask, colour })
    }

    /// One without colours has both masks in one bitmap.
    fn size(&self) -> Extent {
        let [w, h] = self.mask.as_ref().map_or([0; 2], |m| bitmap_size(m.get()));
        [w, if self.colour.is_none() { h / 2 } else { h }]
    }
}

// ------------------------------------------------------------ the object

/// Which bytes of a picture a program wants to have saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// The file that it was loaded from.
    Loaded,
    /// One of what is in memory.
    Memory,
    /// The file while there is one.
    Best,
}

/// The bytes of a picture's file, which nobody changes.
struct Bytes(Vector<u8>);

class! { Bytes in ProcessHeap { IUnknown } }

/// Whether the file of a picture is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keep {
    /// That of the next load is.
    Next,
    /// The program asked for it when there was nothing yet: it hears that it is
    /// (native run D27).
    Asked,
    /// None is any more.
    Never,
}

struct State {
    image: Image,
    keep: Keep,
    /// The file it was loaded from, while it is kept.
    file: Option<Shared<Bytes>>,
}

/// Where a program has a picture's bitmap selected, and what was there before.
struct Selection {
    dc: HDc,
    before: HGdiObj,
}

impl Selection {
    fn enter(dc: HDc, bitmap: HBitmap) -> Selection {
        // One that is no device context is the picture's all the same (native run
        // D24).
        let before = gdi32::SelectObject(dc, bitmap.into()).unwrap_or(HGdiObj::NULL);
        Selection { dc, before }
    }

    fn leave(&self) {
        if !self.before.is_null() {
            gdi32::SelectObject(self.dc, self.before);
        }
    }
}

/// A picture object.
///
/// `selected` is held while GDI works with the bitmap, which can be in one device
/// context at a time: it is taken out of the program's meanwhile, and put back.
/// Nothing of the program's is called or read under it, and no lock of the
/// loader's is taken ([`gdi32::ready`]). `state` is taken inside it, never the
/// other way round.
pub struct Picture {
    state: SpinLock<State>,
    selected: RwLock<Option<Selection>>,
    points: [Shared<Listeners>; 1],
}

/// By hand: `IPersist` is not to be had, as the font has it (native runs r2 and
/// D24).
impl Class for Picture {
    type Heads = [Ptr; 4];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 4] {
        [
            <Picture as Table<IPicture>>::vtable(),
            <Picture as Table<IPictureDisp>>::vtable(),
            <Picture as Table<IPersistStream>>::vtable(),
            <Picture as Table<IConnectionPointContainer>>::vtable(),
        ]
    }
    fn find(&self, iid: &Guid) -> Option<usize> {
        match *iid {
            IPicture::IID => Some(<Picture as Implements<IPicture>>::PLACE),
            IPictureDisp::IID | IDispatch::IID => Some(<Picture as Implements<IPictureDisp>>::PLACE),
            IPersistStream::IID => Some(<Picture as Implements<IPersistStream>>::PLACE),
            IConnectionPointContainer::IID => Some(<Picture as Implements<IConnectionPointContainer>>::PLACE),
            _ => None,
        }
    }
    fn end(&self) {
        self.points.iter().for_each(|p| p.close());
        // Its bitmap leaves the program's device context (native run D24).
        if let Some(selection) = self.selected.write().take() {
            selection.leave();
        }
    }
}

impl Implements<IPicture> for Picture {
    const PLACE: usize = 0;
}
impl Implements<IPictureDisp> for Picture {
    const PLACE: usize = 1;
}
impl Implements<IPersistStream> for Picture {
    const PLACE: usize = 2;
}
impl Implements<IConnectionPointContainer> for Picture {
    const PLACE: usize = 3;
}

fn make(image: Image, keep: Keep) -> Result<Shared<Picture>, u32> {
    gdi32::ready();
    let points = [Listeners::of(connect::Kind::Properties, Owner::Picture(Weak::new()))?];
    let state = SpinLock::new(State { image, keep, file: None });
    let picture = create(Picture { state, selected: RwLock::new(None), points })?;
    for p in &picture.points {
        if let Owner::Picture(owner) = p.owner() {
            owner.set(&picture);
        }
    }
    Ok(picture)
}

/// A picture that shows nothing yet.
pub fn blank() -> Result<Com<IUnknown>, u32> {
    Ok(make(Image::blank(Shown::Uninitialized)?, Keep::Next)?.into_com::<IPicture>().into_base())
}

/// `IPicture::Render`'s rectangles, each its left, its top, its width and its
/// height: `to` in a device context's units, `from` in the picture's hundredths of
/// a millimetre from its bottom left.
#[derive(Clone, Copy, Debug)]
struct Drawing {
    to: [i32; 4],
    from: [i32; 4],
}

fn clamped(n: i64) -> i32 {
    n.clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

/// `n / of`, where a half goes away from 0.
fn rounded(n: i64, of: i64) -> i64 {
    let half = of.abs() / 2;
    (n + if n < 0 { -half } else { half }) / of
}

impl Drawing {
    /// The rectangle of the bitmap's pixels, from its top left.
    fn pixels(&self, e: &Extents) -> [i32; 4] {
        let scale = |n: i32, i: usize| {
            let (size, pixels) = (i64::from(e.size[i].max(1)), i64::from(e.pixels[i]));
            let n = 2 * i64::from(n) * pixels;
            ((n + n.signum() * size) / (2 * size)) as i32
        };
        let [x, y, width, height] = self.from;
        [scale(x, 0), e.pixels[1].wrapping_sub(scale(y, 1)), scale(width, 0), scale(height, 1).wrapping_neg()]
    }

    /// Where the whole picture is when this part of it goes to its place, and
    /// whether the part is the whole.
    fn whole(&self, size: Extent) -> (Rect, bool) {
        let ([x, y, cx, cy], [sx, sy, sw, sh]) = (self.to.map(i64::from), self.from.map(i64::from));
        let [width, height] = size.map(i64::from);
        // From the top, as the device context has it.
        let (sy, sh) = (height - sy, -sh);
        let (left, top) = (x - rounded(sx * cx, sw), y - rounded(sy * cy, sh));
        let (right, bottom) = (left + rounded(width * cx, sw), top + rounded(height * cy, sh));
        let [left, top, right, bottom] = [left, top, right, bottom].map(clamped);
        (Rect { left, top, right, bottom }, (sx, sy, sw, sh) == (0, 0, width, height))
    }

    fn target(&self) -> Rect {
        let [left, top, width, height] = self.to;
        Rect { left, top, right: left.wrapping_add(width), bottom: top.wrapping_add(height) }
    }
}

impl Picture {
    fn image(&self) -> Image {
        self.state.with(|s| s.image.clone())
    }

    fn shown(&self) -> Shown {
        self.state.with(|s| s.image.shown())
    }

    /// Run `f` with what is shown. A bitmap is selected nowhere meanwhile.
    fn with_image<R>(&self, f: impl FnOnce(&Image) -> R) -> R {
        let image = self.image();
        if !matches!(image.shown(), Shown::Bitmap(_)) {
            return f(&image);
        }
        drop(image);
        let mut selected = self.selected.write();
        // It is the one that is selected: a load takes the lock too.
        let image = self.image();
        let Shown::Bitmap(bitmap) = image.shown() else {
            drop(selected);
            return f(&image);
        };
        if let Some(selection) = &*selected {
            selection.leave();
        }
        let r = f(&image);
        if let Some(selection) = &mut *selected {
            *selection = Selection::enter(selection.dc, bitmap);
        }
        r
    }

    /// Show another image, and in the device context where the program has the old
    /// one, if it is a bitmap (native run D24).
    fn show(&self, image: Image, file: Vector<u8>) -> Result<(), u32> {
        let file = create(Bytes(file))?;
        let (shown, mut file, mut new) = (image.shown(), Some(file), Some(image));
        let mut selected = self.selected.write();
        let was = selected.take();
        if let Some(selection) = &was {
            selection.leave();
        }
        self.state.with(|s| {
            if let Some(new) = &mut new {
                core::mem::swap(&mut s.image, new);
            }
            if s.keep == Keep::Never {
                file = None;
            }
            core::mem::swap(&mut s.file, &mut file);
        });
        if let (Some(selection), Shown::Bitmap(bitmap)) = (was, shown) {
            *selected = Some(Selection::enter(selection.dc, bitmap));
        }
        drop(selected);
        // The old image and its file go here.
        Ok(())
    }

    /// Select the bitmap into `dc`, or into none: where it was, and what `dc` had
    /// before.
    fn select(&self, dc: HDc) -> Result<(HDc, HGdiObj), u32> {
        let mut selected = self.selected.write();
        let Shown::Bitmap(bitmap) = self.shown() else { return Err(hr::E_FAIL) };
        let was = selected.take();
        if let Some(selection) = &was {
            selection.leave();
        }
        if !dc.is_null() {
            *selected = Some(Selection::enter(dc, bitmap));
        }
        let before = selected.as_ref().map_or(HGdiObj::NULL, |s| s.before);
        Ok((was.map_or(HDc::NULL, |s| s.dc), before))
    }

    /// Nobody hears of it (native run D24).
    fn put_palette(&self, palette: u32) -> Answer {
        let (image, palette) = (self.image(), HPalette::from_wide(palette.into()));
        if !matches!(image.shown(), Shown::Bitmap(_)) {
            return Err(hr::E_FAIL);
        }
        image.kept.had(palette)?;
        self.state.with(|s| {
            // A picture that was loaded meanwhile has none of the old one's.
            if s.image.is_same(&image) {
                s.image.palette = palette;
            }
        });
        OK
    }

    fn render(&self, dc: HDc, how: Drawing) -> Answer {
        let ([_, _, cx, cy], [_, _, sw, sh]) = (how.to, how.from);
        if [cx, cy, sw, sh].contains(&0) {
            return Err(CTL_E_INVALIDPROPERTYVALUE);
        }
        self.with_image(|image| {
            let done = match image.shown() {
                Shown::Uninitialized | Shown::None => Some(1),
                _ if image.shown().handle() == 0 => Some(1),
                Shown::Bitmap(bitmap) => draw_bitmap(dc, bitmap, image, &how)?,
                Shown::Icon(_) | Shown::Metafile(_) | Shown::Enhanced(_) => draw_whole(dc, image, &how),
            };
            if done.is_none_or(|done| done == 0) { Err(hr::E_FAIL) } else { OK }
        })
    }

    /// Write the picture's file to a stream. How long it was; before it goes what
    /// `head` makes of that.
    fn write<const N: usize>(
        &self,
        stream: GuestPtr<IStream>,
        form: Form,
        head: impl FnOnce(u32) -> [u8; N],
    ) -> Result<u32, u32> {
        let kept = self.state.with(|s| s.file.clone()).filter(|_| form != Form::Memory);
        let remade;
        let file = match &kept {
            Some(file) => &file.0,
            None if form == Form::Loaded => return Err(hr::E_FAIL),
            None => {
                remade = self.with_image(file_of)?;
                &remade
            }
        };
        let n = u32::try_from(file.len()).map_err(|_| hr::E_OUTOFMEMORY)?;
        write_all(stream.base(), &head(n))?;
        write_all(stream.base(), file)?;
        Ok(n)
    }

    /// Nobody hears of a new picture (native run D24).
    fn load(&self, file: Vector<u8>, want: &Want) -> Answer {
        let image = if file.is_empty() {
            // The size stays that of the old one (native run D27).
            Image { extents: self.image().extents, ..Image::blank(Shown::None)? }
        } else {
            decode(&file, want)?
        };
        self.show(image, file)?;
        OK
    }

    /// The program drew into the bitmap: its size is asked for again. The file that
    /// is kept stays as it was (native run D25). A picture of nothing yet can change
    /// too (native run D26).
    fn changed(&self) -> Answer {
        let image = self.image();
        let new = match image.shown() {
            shown @ (Shown::Bitmap(_) | Shown::Icon(_)) => Extents::of(shown),
            _ => image.extents,
        };
        self.state.with(|s| {
            // Not that of another picture, which was loaded meanwhile.
            if s.image.is_same(&image) {
                s.image.extents = new;
            }
        });
        self.points.iter().for_each(|p| p.changed(ALL, ""));
        OK
    }
}

fn draw_bitmap(dc: HDc, bitmap: HBitmap, image: &Image, how: &Drawing) -> Result<Option<u32>, u32> {
    const SRCCOPY: u32 = 0x00CC_0020;
    const COLORONCOLOR: i32 = 3;
    let memory = memory_dc()?;
    let _selected = Selected::new(memory.get(), bitmap)?;
    let palette = (!image.palette.is_null()).then(|| {
        let old = gdi32::SelectPalette(dc, image.palette, 0);
        gdi32::RealizePalette(dc);
        old.unwrap_or(HPalette::NULL)
    });
    let mode = gdi32::SetStretchBltMode(dc, COLORONCOLOR).unwrap_or(0);
    let ([x, y, cx, cy], [sx, sy, sw, sh]) = (how.to, how.pixels(&image.extents));
    let done = gdi32::StretchBlt(dc, x, y, cx, cy, memory.get(), sx, sy, sw, sh, SRCCOPY);
    gdi32::SetStretchBltMode(dc, mode);
    if let Some(old) = palette {
        gdi32::SelectPalette(dc, old, 0);
    }
    Ok(done)
}

/// What a device context was set to, which it is again when this drops.
struct Saved(HDc);

impl Saved {
    fn of(dc: HDc) -> Option<Saved> {
        gdi32::SaveDC(dc).filter(|&n| n != 0).map(|_| Saved(dc))
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        const LAST: i32 = -1;
        gdi32::RestoreDC(self.0, LAST);
    }
}

/// Draw an icon or a metafile, all of it and only the part that is asked for is
/// seen; `None` when GDI cannot.
fn draw_whole(dc: HDc, image: &Image, how: &Drawing) -> Option<u32> {
    let _saved = Saved::of(dc)?;
    let (mut to, is_whole) = how.whole(image.extents.size);
    if !is_whole {
        let Rect { left, top, right, bottom } = how.target();
        gdi32::IntersectClipRect(dc, left, top, right, bottom)?;
    }
    match image.shown() {
        // Without a size it would have its own.
        Shown::Icon(_) if to.left == to.right || to.top == to.bottom => Some(1),
        Shown::Icon(h) => {
            const DI_NORMAL: u32 = 3;
            let (cx, cy) = (to.right.wrapping_sub(to.left), to.bottom.wrapping_sub(to.top));
            user32::DrawIconEx(dc, to.left, to.top, h, cx, cy, 0, HBrush::NULL, DI_NORMAL)
        }
        Shown::Metafile(h) => play(dc, h, image.extents.size, to),
        Shown::Enhanced(h) => gdi32::PlayEnhMetaFile(dc, h, GuestPtr::of(&mut to)),
        _ => None,
    }
}

/// Play a Windows metafile whose picture has the size `size`: its viewport is the
/// rectangle, and its window, until it sets one, that size (as ole32's
/// `metafile.rs`).
fn play(dc: HDc, h: HMetafile, size: Extent, to: Rect) -> Option<u32> {
    const MM_ANISOTROPIC: i32 = 8;
    let mut corners = [Point { x: to.left, y: to.top }, Point { x: to.right, y: to.bottom }];
    gdi32::LPtoDP(dc, start_of_mut(&mut corners), 2).filter(|&done| done != 0)?;
    let [from, to] = corners;
    let (width, height) = (to.x.wrapping_sub(from.x), to.y.wrapping_sub(from.y));
    let own = |size: i32, room: i32| if size == 0 { room.wrapping_abs().max(1) } else { size.wrapping_abs() };
    gdi32::SetMapMode(dc, MM_ANISOTROPIC)?;
    gdi32::SetWindowOrgEx(dc, 0, 0, GuestPtr::null())?;
    gdi32::SetWindowExtEx(dc, own(size[0], width), own(size[1], height), GuestPtr::null())?;
    gdi32::SetViewportOrgEx(dc, from.x, from.y, GuestPtr::null())?;
    gdi32::SetViewportExtEx(dc, width, height, GuestPtr::null())?;
    gdi32::PlayMetaFile(dc, h)
}

// ------------------------------------------------------------ files

/// The size and depth to choose an icon by; 0 is the system's.
#[derive(Clone, Copy, Debug, Default)]
struct Want {
    size: [u32; 2],
    flags: u32,
}

/// The image in a file. The errors are Windows' for the same files (native runs
/// r2, D12 and D24).
fn decode(b: &[u8], want: &Want) -> Result<Image, u32> {
    match image::kind(b) {
        Some(Kind::Bitmap) => {
            let bits = b.get(10..14).and_then(|n| n.try_into().ok()).map_or(0, u32::from_le_bytes);
            if bits as usize > b.len() {
                return Err(hr::E_INVALIDARG);
            }
            let dib = ole_core::dib::from_file(&HEAP, b).map_err(|_| CTL_E_INVALIDPICTURE)?;
            bitmap_of(&dib, CTL_E_INVALIDPICTURE)
        }
        Some(Kind::Gif) => {
            let gif = Gif::parse(b).ok_or(CTL_E_INVALIDPICTURE)?;
            let mut dib = zeroed(gif.dib_size() as usize)?;
            gif.dib(&mut dib);
            bitmap_of(&dib, CTL_E_INVALIDPICTURE)
        }
        Some(Kind::Jpeg) => bitmap_of(&dib_of_jpeg(b)?, hr::E_FAIL),
        Some(kind @ (Kind::Icon | Kind::Cursor)) => icon_of(b, kind == Kind::Icon, want),
        Some(Kind::Placeable) => {
            let (data, size) = metafile::from_placeable(b).map_err(|_| hr::E_FAIL)?;
            let h = gdi32::SetMetaFileBitsEx(data.len() as u32, start_of(data));
            Image::made(Owned::made(h, hr::E_FAIL)?, Shown::Metafile, Some(Extents::of_metafile(size)))
        }
        Some(Kind::Enhanced) => {
            let size = metafile::frame(b).map_err(|_| hr::E_FAIL)?;
            let h = gdi32::SetEnhMetaFileBits(b.len() as u32, start_of(b));
            Image::made(Owned::made(h, hr::E_FAIL)?, Shown::Enhanced, Some(Extents::of_metafile(size)))
        }
        Some(Kind::Metafile) => Err(hr::E_FAIL),
        Some(Kind::Png) | None => Err(CTL_E_INVALIDPICTURE),
    }
}

/// A JPEG file's image, with Windows' answers to a file that has none (native
/// runs D12 and D24). `b` is this DLL's own copy of the file (D1490).
fn dib_of_jpeg(b: &[u8]) -> Result<Vector<u8>, u32> {
    let refused = |why| match why {
        Refused::Memory => hr::E_OUTOFMEMORY,
        Refused::Short => hr::E_UNEXPECTED,
        Refused::Colours | Refused::Damaged => hr::E_FAIL,
    };
    let _spare = Spare::new().ok_or(hr::E_OUTOFMEMORY)?;
    let jpeg = Jpeg::parse(b).map_err(refused)?;
    let mut dib = zeroed(jpeg.dib_size() as usize)?;
    jpeg.dib(&mut dib).map_err(refused)?;
    Ok(dib)
}

/// The screen's device context.
struct Screen(HDc);

impl Screen {
    fn new() -> Screen {
        Screen(user32::GetDC(Hwnd::NULL).unwrap_or(HDc::NULL))
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        user32::ReleaseDC(Hwnd::NULL, self.0);
    }
}

/// A bitmap that keeps the file's pixels as they are; `error` when they are no
/// bitmap's.
fn bitmap_of(dib: &[u8], error: u32) -> Result<Image, u32> {
    let info = ole_core::dib::Dib::parse(dib).map_err(|_| error)?;
    let head = start_of(dib).cast::<BitmapInfoHeader>();
    let bits = &dib[info.bits..];
    let mut made = None;
    if info.plain {
        let (dc, mut at) = (memory_dc()?, GuestPtr::<u8>::null());
        made = gdi32::CreateDIBSection(dc.get(), head, 0, GuestPtr::of(&mut at), Handle::NULL, 0).and_then(Owned::new);
        if let Some(b) = made.as_ref().filter(|_| !at.is_null()).and_then(|h| bitmap_info(h.get())) {
            let n = (b.width_bytes as usize).saturating_mul(b.height as usize).min(bits.len());
            GuestSlice::new(at, n).copy_from(&bits[..n]);
        }
    }
    if made.is_none() {
        const CBM_INIT: u32 = 4;
        let screen = Screen::new();
        made = gdi32::CreateDIBitmap(screen.0, head, CBM_INIT, start_of(bits), head, 0).and_then(Owned::new);
    }
    Image::made(made.ok_or(error)?, Shown::Bitmap, None)
}

fn icon_of(file: &[u8], icon: bool, want: &Want) -> Result<Image, u32> {
    const LP_MONOCHROME: u32 = 1;
    const LP_VGACOLOR: u32 = 2;
    const LP_COLOR: u32 = 4;
    let depth = match want.flags {
        LP_MONOCHROME => 1,
        LP_VGACOLOR => 4,
        LP_COLOR => 8,
        _ => 32,
    };
    const SM_CXICON: i32 = 11;
    let side = |i: usize| match want.size[i] {
        0 => user32::GetSystemMetrics(SM_CXICON + i as i32).map_or(32, |n| n as u32),
        n => n,
    };
    let e = image::choose(file, side(0), side(1), depth).ok_or(hr::E_UNEXPECTED)?;
    // A cursor's resource has its hot spot before the image.
    let mut b = Vector::new_in(HEAP);
    if !icon {
        append(&mut b, &(u32::from(e.hot[0]) | u32::from(e.hot[1]) << 16).to_le_bytes())?;
    }
    append(&mut b, e.image)?;
    const VERSION: u32 = 0x0003_0000;
    let h = user32::CreateIconFromResourceEx(start_of(&b), b.len() as u32, icon.into(), VERSION, 0, 0, 0);
    Image::made(Owned::made(h, hr::E_UNEXPECTED)?, Shown::Icon, None)
}

/// A file made of what is shown, whose bitmap is selected nowhere.
fn file_of(image: &Image) -> Result<Vector<u8>, u32> {
    match image.shown() {
        // It has no bytes in a stream either way (native run D26).
        Shown::Uninitialized | Shown::None => Ok(Vector::new_in(HEAP)),
        Shown::Bitmap(bitmap) => bitmap_file(bitmap),
        Shown::Icon(icon) => icon_file(icon),
        Shown::Metafile(h) => {
            let data = filled(|n, out| gdi32::GetMetaFileBitsEx(h, n, out))?;
            // Native run D26 has 1440 units to an inch.
            let size = image.extents.size.map(i32::cast_unsigned);
            metafile::to_placeable(&HEAP, &data, size, TWIPS).map_err(|_| hr::E_FAIL)
        }
        Shown::Enhanced(h) => enhanced_bits(h),
    }
}

/// What gdi32's `get` puts into a buffer: it says how much without one.
fn filled(get: impl Fn(u32, GuestPtr<u8>) -> Option<u32>) -> Result<Vector<u8>, u32> {
    let n = get(0, GuestPtr::null()).filter(|&n| n != 0).ok_or(hr::E_FAIL)?;
    let mut b = zeroed(n as usize)?;
    if get(n, start_of_mut(&mut b)) == Some(n) { Ok(b) } else { Err(hr::E_FAIL) }
}

fn enhanced_bits(h: HEnhMetafile) -> Result<Vector<u8>, u32> {
    filled(|n, out| gdi32::GetEnhMetaFileBits(h, n, out))
}

const HEAD: usize = size_of::<BitmapInfoHeader>();

/// The rows of a bitmap at a depth, after a `BITMAPINFOHEADER` and the
/// colours.
fn dib_of(bitmap: HBitmap, depth: u16) -> Result<Vector<u8>, u32> {
    let [w, h] = bitmap_size(bitmap);
    if w <= 0 || h <= 0 {
        return Err(hr::E_FAIL);
    }
    let colours = if depth <= 8 { 4usize << depth } else { 0 };
    let bits = (w as u64 * u64::from(depth)).div_ceil(32) * 4 * h as u64;
    let len = usize::try_from(bits).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut b = zeroed(len.checked_add(HEAD + colours).ok_or(hr::E_OUTOFMEMORY)?)?;
    let head = BitmapInfoHeader {
        size: HEAD as u32,
        width: w,
        height: h,
        planes: 1,
        bit_count: depth,
        ..BitmapInfoHeader::default()
    };
    // GDI writes the colours after it.
    let at = start_of_mut(&mut b);
    let info = at.cast::<BitmapInfoHeader>();
    info.write(head);
    let dc = memory_dc()?;
    if gdi32::GetDIBits(dc.get(), bitmap, 0, h as u32, at.add(HEAD + colours), info, 0).unwrap_or(0) == 0 {
        return Err(hr::E_FAIL);
    }
    // What the call may leave out: the size of the rows.
    info.write(BitmapInfoHeader { compression: 0, size_image: bits as u32, ..head });
    Ok(b)
}

fn bitmap_file(bitmap: HBitmap) -> Result<Vector<u8>, u32> {
    let depth = match bitmap_info(bitmap).ok_or(hr::E_FAIL)?.bits_pixel {
        n @ (1 | 4 | 8 | 32) => n,
        _ => 24,
    };
    ole_core::dib::to_file(&HEAP, &dib_of(bitmap, depth)?).map_err(|_| hr::E_FAIL)
}

/// An icon file of one image: the colours, then the mask. A cursor's is one too
/// (native run D25). Windows' has 16 colours; this has all that there are.
fn icon_file(icon: HIcon) -> Result<Vector<u8>, u32> {
    let parts = IconParts::of(icon).ok_or(hr::E_FAIL)?;
    let [w, h] = parts.size();
    let mask = dib_of(parts.mask.as_ref().ok_or(hr::E_FAIL)?.get(), 1)?;
    const MASK: usize = HEAD + 8;
    let (depth, colours, rest) = match &parts.colour {
        // Its last rows, the colours, are first already.
        None => (1, mask, None),
        Some(colour) => {
            let all = dib_of(colour.get(), 32)?;
            let transparent = all[HEAD..].as_chunks::<4>().0.iter().any(|&[.., a]| a != 0);
            let depth = if transparent { 32 } else { 24 };
            (depth, if transparent { all } else { dib_of(colour.get(), 24)? }, Some(mask))
        }
    };
    let image = &colours[HEAD..];
    let rest = rest.as_deref().map_or(&[][..], |m| &m[MASK..]);
    let head = image::icon_head([w as u32, h as u32], depth, (image.len() + rest.len()) as u32);
    let mut out = Vector::new_in(HEAP);
    append(&mut out, &head)?;
    append(&mut out, image)?;
    append(&mut out, rest)?;
    Ok(out)
}

/// A picture's file from a stream: a `StdPicture`, or the file itself, of at
/// most `most` bytes. A `StdPicture` of nothing is empty.
fn from_stream(stream: GuestPtr<IStream>, most: usize) -> Result<Vector<u8>, u32> {
    let stream = stream.base();
    let mut b = read_part(stream, most.min(8))?;
    if let &[a, b, c, d, e, f, g, h] = b.as_slice()
        && u32::from_le_bytes([a, b, c, d]) == PREAMBLE
    {
        let n = u32::from_le_bytes([e, f, g, h]) as usize;
        let file = read_part(stream, n.min(most - 8))?;
        return if file.len() == n { Ok(file) } else { Err(hr::E_UNEXPECTED) };
    }
    if b.is_empty() {
        return Err(CTL_E_INVALIDPICTURE);
    }
    append(&mut b, &read_part(stream, most.saturating_sub(8))?)?;
    Ok(b)
}

/// The whole of a file; `missing` without one, and `CTL_E_INVALIDPICTURE` for one
/// that is empty.
fn read_file(path: &[u16], missing: u32) -> Result<Vector<u8>, u32> {
    let file = File::existing(path).ok_or(missing)?;
    let size = file.size().and_then(|n| usize::try_from(n).ok()).ok_or(missing)?;
    file.read(size).map_err(|_| missing).and_then(|b| if b.is_empty() { Err(CTL_E_INVALIDPICTURE) } else { Ok(b) })
}

// ------------------------------------------------------------ interfaces

implement! {
    IPicture for Picture {
        fn get_handle(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.shown().handle());
            OK
        }
        fn get_palette(s: Uncounted, out: GuestPtr<u32>) {
            let (shown, palette) = s.state.with(|s| (s.image.shown(), s.image.palette));
            there(out)?.write(ole_handle(palette));
            if matches!(shown, Shown::Bitmap(_)) { OK } else { Err(hr::E_FAIL) }
        }
        fn get_type(s: Uncounted, out: GuestPtr<i16>) {
            there(out)?.write(s.shown().kind());
            OK
        }
        fn get_width(s: Uncounted, out: GuestPtr<i32>) {
            there(out)?.write(s.state.with(|s| s.image.extents.size[0]));
            OK
        }
        fn get_height(s: Uncounted, out: GuestPtr<i32>) {
            there(out)?.write(s.state.with(|s| s.image.extents.size[1]));
            OK
        }
        fn render(
            s, dc: HDc, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32,
            from_height: i32, bounds: GuestPtr<Rect>,
        ) {
            s.render(dc, Drawing { to: [x, y, width, height], from: [from_x, from_y, from_width, from_height] })
        }
        fn set_palette(s: Uncounted, palette: u32) { s.put_palette(palette) }
        fn get_cur_dc(s: Uncounted, out: GuestPtr<HDc>) {
            let dc = s.selected.read().as_ref().map_or(HDc::NULL, |s| s.dc);
            there(out)?.write(dc);
            OK
        }
        fn select_picture(s: Uncounted, dc: HDc, old: GuestPtr<HDc>, bitmap: GuestPtr<u32>) {
            if !old.is_null() {
                touch(old);
            }
            if !bitmap.is_null() {
                touch(bitmap);
            }
            let (was, before) = s.select(dc)?;
            if !old.is_null() {
                old.write(was);
            }
            // Learn: "the GDI handle of the picture". It is the bitmap that was
            // there before (native run D24).
            if !bitmap.is_null() {
                bitmap.write(ole_handle(before));
            }
            OK
        }
        fn get_keep_original_format(s: Uncounted, out: GuestPtr<u32>) {
            there(out)?.write(s.state.with(|s| s.file.is_some() || s.keep == Keep::Asked).into());
            OK
        }
        /// A file that is gone, or was never there, does not come back (native run
        /// D26).
        fn put_keep_original_format(s: Uncounted, keep: u32) {
            if keep != 0 {
                return s.state.with(|s| match s.keep {
                    _ if s.file.is_some() => OK,
                    Keep::Next | Keep::Asked if s.image.shown() == Shown::Uninitialized => {
                        s.keep = Keep::Asked;
                        OK
                    }
                    _ => Err(hr::E_FAIL),
                });
            }
            let gone = s.state.with(|s| {
                s.keep = Keep::Never;
                s.file.take()
            });
            drop(gone);
            OK
        }
        fn picture_changed(s) { s.changed() }
        fn save_as_file(s: Uncounted, stream: GuestPtr<IStream>, copy: u32, size: GuestPtr<i32>) {
            if stream.is_null() {
                return Err(hr::E_INVALIDARG);
            }
            if !size.is_null() {
                touch(size);
            }
            // The stream is the program's code: from here on the picture stays.
            let s = s.shared();
            // Nothing is written then, nor said (native runs D26 and D27).
            if matches!(s.shown(), Shown::Uninitialized | Shown::None) {
                return OK;
            }
            // Without the file that was loaded there is nothing to save, if the program
            // does not want a copy of the memory (native run D25).
            let n = s.write(stream, if copy == 0 { Form::Loaded } else { Form::Memory }, |_| [])?;
            if !size.is_null() {
                size.write(n as i32);
            }
            OK
        }
        fn get_attributes(s: Uncounted, out: GuestPtr<u32>) {
            let bits = match s.shown() {
                Shown::Icon(_) => PICTURE_TRANSPARENT,
                Shown::Metafile(_) | Shown::Enhanced(_) => PICTURE_SCALABLE | PICTURE_TRANSPARENT,
                _ => 0,
            };
            there(out)?.write(bits);
            OK
        }
    }
}

const fn property(name: &'static str, id: Property, t: u16, put: bool) -> Member<Property> {
    Member { name, id, what: What::Property(t, put) }
}

impl Members for Picture {
    type Id = Property;
    const MEMBERS: &'static [Member<Property>] = &[
        property("Handle", Property::Handle, vt::I4, false),
        property("hPal", Property::Palette, vt::I4, true),
        property("Type", Property::Type, vt::I2, false),
        property("Width", Property::Width, vt::I4, false),
        property("Height", Property::Height, vt::I4, false),
        Member { name: "Render", id: Property::Render, what: What::Method(10) },
    ];

    fn get(&self, id: Property) -> Result<Held, u32> {
        let i = self.image();
        let long = |n: i32| Val::Int(n.into(), vt::I4);
        Ok(Held::of(match id {
            Property::Handle => long(i.shown().handle() as i32),
            Property::Palette => long(ole_handle(i.palette) as i32),
            Property::Type => Val::Int(i.shown().kind().into(), vt::I2),
            Property::Width => long(i.extents.size[0]),
            Property::Height => long(i.extents.size[1]),
            Property::Render => return Err(hr::DISP_E_MEMBERNOTFOUND),
        }))
    }

    fn put(&self, id: Property, v: Held) -> Answer {
        match (id, v.val()?) {
            (Property::Palette, Val::Int(n, _)) => self.put_palette(n as u32),
            (Property::Palette, _) => Err(hr::DISP_E_TYPEMISMATCH),
            _ => Err(hr::DISP_E_MEMBERNOTFOUND),
        }
    }

    /// `Render`. The last argument, the bounds of a metafile, is not used.
    fn call(&self, _id: Property, mut args: Arguments) -> Answer {
        let mut next = || match args.next(vt::I4)?.val()? {
            Val::Int(n, _) => Ok(n as i32),
            _ => Err(hr::DISP_E_TYPEMISMATCH),
        };
        let dc = HDc::from_wide((next()? as u32).into());
        let to = [next()?, next()?, next()?, next()?];
        let from = [next()?, next()?, next()?, next()?];
        self.render(dc, Drawing { to, from })
    }
}

dispatch!(IPictureDisp for Picture);
container!(Picture);

implement! {
    /// The picture in a stream. It always says that it was changed since (native
    /// run D24).
    IPersistStream for Picture {
        IPersist {
            fn get_class_id(s: Uncounted, out: GuestPtr<Guid>) {
                there(out)?.write(CLSID_STDPICTURE);
                OK
            }
        }
        IPersistStream {
            fn is_dirty(s: Uncounted) { OK }
            fn load_from(s, stream: GuestPtr<IStream>) {
                s.load(from_stream(there(stream)?, usize::MAX)?, &Want::default())
            }
            fn save(s, stream: GuestPtr<IStream>, clear_dirty: u32) {
                s.write(there(stream)?, Form::Best, |n| {
                    let [[a, b, c, d], [e, f, g, h]] = [PREAMBLE, n].map(u32::to_le_bytes);
                    [a, b, c, d, e, f, g, h]
                })?;
                OK
            }
            fn get_size_max(s: Uncounted, out: GuestPtr<u64>) {
                let out = there(out)?;
                let kept = s.state.with(|s| s.file.clone());
                let file = kept.map_or_else(|| s.with_image(file_of).map(|b| b.len()), |file| Ok(file.0.len()))?;
                out.write(8 + file as u64);
                OK
            }
        }
    }
}

// ------------------------------------------------------------ functions

/// `WINOLECTLAPI OleCreatePictureIndirect(LPPICTDESC lpPictDesc, REFIID riid,
/// BOOL fOwn, LPVOID *lplpvObj)`
pub extern "system" fn OleCreatePictureIndirect(
    desc: GuestPtr<PictDesc>,
    iid: GuestPtr<Guid>,
    own: u32,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        cleared(out)?;
        let iid = there(iid)?.read();
        if desc.is_null() {
            blank()?.ptr().query_as(&iid)?.give(out);
            return OK;
        }
        let d = desc.read();
        let (handle, mut palette) = (wide(d.handle), HPalette::NULL);
        let shown = match i16::try_from(d.kind as i32) {
            Ok(pic_type::NONE) => Shown::None,
            Ok(pic_type::BITMAP) => {
                // The palette is where a metafile's extents are.
                let high = if size_of::<Ptr>() == 8 { d.height as u32 } else { 0 };
                palette = HPalette::from_wide(u64::from(d.width as u32) | u64::from(high) << 32);
                Shown::Bitmap(HBitmap::from_wide(handle))
            }
            Ok(pic_type::METAFILE) => Shown::Metafile(HMetafile::from_wide(handle)),
            Ok(pic_type::ICON) => Shown::Icon(HIcon::from_wide(handle)),
            Ok(pic_type::ENHMETAFILE) => Shown::Enhanced(HEnhMetafile::from_wide(handle)),
            _ => return Err(hr::E_UNEXPECTED),
        };
        let extents = match shown {
            Shown::Metafile(_) => {
                let himetric = |n: i32| clamped(i64::from(n) * i64::from(HIMETRIC) / i64::from(TWIPS));
                Extents { pixels: [0; 2], size: [d.width, d.height].map(himetric) }
            }
            _ => Extents::of(shown),
        };
        // An own handle goes with the picture, also when that has no such interface.
        // There is no file to keep (native run D25).
        let image = Image::new(shown, palette, own != 0, extents)?;
        make(image, Keep::Never)?.as_ptr::<IPicture>().query_as(&iid)?.give(out);
        OK
    })())
}

fn load(file: Vector<u8>, want: &Want, run_mode: bool, iid: &Guid) -> Result<Com<IUnknown>, u32> {
    let p = make(Image::blank(Shown::Uninitialized)?, if run_mode { Keep::Never } else { Keep::Next })?;
    p.load(file, want)?;
    p.as_ptr::<IPicture>().query_as(iid)
}

/// `WINOLECTLAPI OleLoadPictureEx(LPSTREAM lpstream, LONG lSize, BOOL
/// fRunmode, REFIID riid, DWORD xSizeDesired, DWORD ySizeDesired, DWORD
/// dwFlags, LPVOID *lplpvObj)`
pub extern "system" fn OleLoadPictureEx(
    stream: GuestPtr<IStream>,
    size: i32,
    run_mode: u32,
    iid: GuestPtr<Guid>,
    width: u32,
    height: u32,
    flags: u32,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        cleared(out)?;
        let (stream, iid) = (there(stream)?, there(iid)?.read());
        let most = match size {
            0 => usize::MAX,
            // Native run D24.
            n => usize::try_from(n).map_err(|_| hr::E_FAIL)?,
        };
        let want = Want { size: [width, height], flags };
        load(from_stream(stream, most)?, &want, run_mode != 0, &iid)?.give(out);
        OK
    })())
}

/// `WINOLECTLAPI OleLoadPicture(LPSTREAM lpstream, LONG lSize, BOOL fRunmode,
/// REFIID riid, LPVOID *lplpvObj)`
pub extern "system" fn OleLoadPicture(
    stream: GuestPtr<IStream>,
    size: i32,
    run_mode: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    OleLoadPictureEx(stream, size, run_mode, iid, 0, 0, 0, out)
}

/// `WINOLECTLAPI OleLoadPictureFileEx(VARIANT varFileName, DWORD
/// xSizeDesired, DWORD ySizeDesired, DWORD dwFlags, LPDISPATCH
/// *lplpdispPicture)`
pub extern "system" fn OleLoadPictureFileEx(
    name: Variant,
    width: u32,
    height: u32,
    flags: u32,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        touch(there(out)?);
        let name = Held::copy(GuestPtr::of(&mut { name }))?;
        // No name, or an argument that the program left out, is a picture of nothing
        // (native run D25).
        let path = if matches!(name.vt(), vt::EMPTY | vt::ERROR) {
            Vector::new_in(HEAP)
        } else {
            // Learn has DISP_E_PARAMNOTFOUND for a name that is not valid; Windows
            // answers this (native run D24).
            read_text(name.into_text().ok_or(hr::DISP_E_TYPEMISMATCH)?.ptr().cast())?
        };
        // Without the file `out` is as it was (native run D25).
        let file = if path.is_empty() { Vector::new_in(HEAP) } else { read_file(&path, CTL_E_FILENOTFOUND)? };
        cleared(out)?;
        load(file, &Want { size: [width, height], flags }, false, &IPictureDisp::IID)?.give(out);
        OK
    })())
}

/// `WINOLECTLAPI OleLoadPictureFile(VARIANT varFileName, LPDISPATCH
/// *lplpdispPicture)`
pub extern "system" fn OleLoadPictureFile(name: Variant, out: GuestPtr<GuestPtr<IUnknown>>) -> u32 {
    OleLoadPictureFileEx(name, 0, 0, 0, out)
}

/// `WINOLECTLAPI OleLoadPicturePath(LPOLESTR szURLorPath, LPUNKNOWN
/// punkCaller, DWORD dwReserved, OLE_COLOR clrReserved, REFIID riid, LPVOID
/// *ppvRet)`: a path or a `file:` URL. Others are not found, as there is no urlmon
/// to load them.
pub extern "system" fn OleLoadPicturePath(
    path: GuestPtr<u16>,
    _caller: GuestPtr<IUnknown>,
    _reserved: u32,
    _color: u32,
    iid: GuestPtr<Guid>,
    out: GuestPtr<GuestPtr<IUnknown>>,
) -> u32 {
    code((|| {
        cleared(out)?;
        if path.is_null() || iid.is_null() {
            return Err(hr::E_INVALIDARG);
        }
        let iid = iid.read();
        let file = read_path(&read_text(path)?)?;
        load(file, &Want::default(), false, &iid)?.give(out);
        OK
    })())
}

/// The file at a full path or a `file:` URL. The answers are native run D25's.
fn read_path(text: &[u16]) -> Result<Vector<u8>, u32> {
    const COLON: u16 = b':' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let is_url = text.len() > 5 && text.iter().zip("file:".bytes()).all(|(&c, b)| c | 0x20 == b.into());
    if is_url {
        let rest = &text[5..];
        // file:///C:/a and file:C:/a; after two slashes alone is a server.
        let slashes = rest.iter().take_while(|&&c| c == 0x2F || c == 0x5C).count();
        let path = if slashes == 2 && rest.get(3) != Some(&COLON) { rest } else { &rest[slashes..] };
        return read_file(&unescaped(path)?, INET_E_RESOURCE_NOT_FOUND);
    }
    if !text.contains(&COLON) && !text.starts_with(&[BACKSLASH; 2]) {
        return Err(INET_E_UNKNOWN_PROTOCOL);
    }
    // Windows reads a path as a URL, too. A file that really has such a name is
    // found all the same.
    read_file(text, INET_E_RESOURCE_NOT_FOUND).or_else(|e| {
        let more = e == INET_E_RESOURCE_NOT_FOUND && text.contains(&b'%'.into());
        if more { read_file(&unescaped(text)?, e) } else { Err(e) }
    })
}

/// The path that a URL has, where `%20` is a space.
fn unescaped(mut rest: &[u16]) -> Result<Vector<u16>, u32> {
    let digit = |c: u16| char::from_u32(c.into()).and_then(|c| c.to_digit(16));
    let mut out = Vector::new_in(HEAP);
    while let Some((&c, after)) = rest.split_first() {
        rest = after;
        let c = match (c, after) {
            (0x25, &[a, b, ..]) if digit(a).is_some() && digit(b).is_some() => {
                rest = &after[2..];
                (16 * digit(a).unwrap_or(0) + digit(b).unwrap_or(0)) as u16
            }
            (0x2F, _) => 0x5C,
            _ => c,
        };
        base::push(&mut out, c)?;
    }
    Ok(out)
}

/// `WINOLECTLAPI OleSavePictureFile(LPDISPATCH lpdispPicture, BSTR
/// bstrFileName)`
pub extern "system" fn OleSavePictureFile(picture: GuestPtr<IDispatch>, name: GuestPtr<BStr>) -> u32 {
    code((|| {
        if picture.is_null() {
            return Err(CTL_E_INVALIDPROPERTYVALUE);
        }
        if name.is_null() {
            return Err(CTL_E_FILENOTFOUND);
        }
        let name = read_text(name.cast())?;
        let picture = picture.query::<IPicture>()?;
        let stream = received(|out| k::CreateStreamOnHGlobal(HGlobal::NULL, 1, out))?;
        check(picture.ptr().save_as_file(stream.ptr(), 1, GuestPtr::null()))?;
        check(stream.ptr().seek(0, stream_seek::SET, GuestPtr::null()))?;
        let file = read_part(stream.ptr().base(), usize::MAX)?;
        File::new(&name, 0).ok_or(CTL_E_FILENOTFOUND)?.write(&file)?;
        OK
    })())
}
