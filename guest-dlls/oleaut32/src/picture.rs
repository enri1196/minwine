//! The standard picture object (D1320): `IPicture`, its properties through
//! `IDispatch` as `IPictureDisp`, picture files, and those who listen.
//!
//! Bitmaps, icons, cursors and GIF images are read. JPEG and PNG images and
//! metafiles are not: `CTL_E_INVALIDPICTURE`, as what is no picture has.

use automation::font::{HIMETRIC, himetric};
use automation::image::{self, Gif, Kind};
use com::guid::of;
use com::hr;
use com::variant::{Val, vt};
use guest_common::interface;
use guest_common::object::{Answer, Class, Com, FALSE, OK, Shared, check, code, create, query, write_guid};
use guest_common::ptr::{self, GuestPtr, addr_of, write_u16, write_u32, write_u64};
use guest_common::sync::SpinLock;
use nt_types::abi::{
    Bitmap, BitmapInfoHeader, IConnectionPointContainerVtbl, IDispatchVtbl, IPersistStreamVtbl, IPictureVtbl,
    IPropertyNotifySinkVtbl, IStreamVtbl, IconInfo, PictDesc, Variant,
};
use nt_types::{Ptr, SPtr, narrow, wide, wide_s};

use crate::base::{self, HEAP, Vector, append, clear, copied, hand_out, place, read_some, write_all, zeroed};
use crate::connect::{IID_ICONNECTIONPOINTCONTAINER, Listeners, container};
use crate::font::{IID_IDISPATCH, IID_IPERSISTSTREAM, IID_IPROPERTYNOTIFYSINK, screen_dpi};
use crate::imports::{self as k, ProcessHeap};
use crate::late::{gdi32, user32};
use crate::members::{Member, Members, What, argument, dispatch};
use crate::variant::Held;

use com::guid::CLSID_STDPICTURE;
const IID_IPICTURE: [u8; 16] = in_olectl(0x7BF8_0980);
const IID_IPICTUREDISP: [u8; 16] = in_olectl(0x7BF8_0981);

const fn in_olectl(d1: u32) -> [u8; 16] {
    of(d1, 0xBF32, 0x101A, [0x8B, 0xBB, 0x00, 0xAA, 0x00, 0x30, 0x0C, 0xAB])
}

const HANDLE: i32 = 0;
const HPAL: i32 = 2;
const TYPE: i32 = 3;
const WIDTH: i32 = 4;
const HEIGHT: i32 = 5;
const RENDER: i32 = 6;
/// More than one property.
const ALL: i32 = -1;

const PICTYPE_UNINITIALIZED: i16 = -1;
const PICTYPE_NONE: i16 = 0;
const PICTYPE_BITMAP: i16 = 1;
const PICTYPE_METAFILE: i16 = 2;
const PICTYPE_ICON: i16 = 3;
const PICTYPE_ENHMETAFILE: i16 = 4;

const PICTURE_SCALABLE: u32 = 1;
const PICTURE_TRANSPARENT: u32 = 2;

const CTL_E_FILENOTFOUND: u32 = 0x800A_0035;
const CTL_E_INVALIDPROPERTYVALUE: u32 = 0x800A_017C;
const CTL_E_INVALIDPICTURE: u32 = 0x800A_01E1;
const DISP_E_PARAMNOTFOUND: u32 = 0x8002_0004;

/// The first of a `StdPicture`'s bytes ([MS-OFORMS] 2.4.13).
const PREAMBLE: u32 = 0x746C;

/// What a picture shows.
#[derive(Clone, Copy)]
struct Image {
    kind: i16,
    handle: u64,
    palette: u64,
    /// In pixels, and in hundredths of a millimetre.
    pixels: [i32; 2],
    size: [i32; 2],
}

impl Image {
    fn blank(kind: i16) -> Image {
        Image { kind, handle: 0, palette: 0, pixels: [0; 2], size: [0; 2] }
    }

    fn of(kind: i16, handle: u64, palette: u64) -> Image {
        let pixels = match kind {
            PICTYPE_BITMAP => bitmap_size(handle),
            PICTYPE_ICON => icon_size(handle),
            _ => [0; 2],
        };
        let dpi = screen_dpi();
        Image { kind, handle, palette, pixels, size: pixels.map(|p| himetric(p, dpi)) }
    }

    fn destroy(&self) {
        if self.handle != 0 {
            match self.kind {
                PICTYPE_BITMAP => _ = gdi32::DeleteObject(narrow(self.handle)),
                PICTYPE_ICON => _ = user32::DestroyIcon(self.handle as SPtr),
                _ => {}
            }
        }
        if self.palette != 0 {
            gdi32::DeleteObject(narrow(self.palette));
        }
    }
}

fn bitmap_info(bitmap: u64) -> Option<Bitmap> {
    let mut b = Bitmap::default();
    let n = size_of::<Bitmap>() as i32;
    (bitmap != 0 && gdi32::GetObjectW(narrow(bitmap), n, narrow(addr_of(&mut b))) == Some(n)).then_some(b)
}

fn bitmap_size(bitmap: u64) -> [i32; 2] {
    bitmap_info(bitmap).map_or([0; 2], |b| [b.width, b.height])
}

/// An icon's bitmaps, which are the caller's.
struct IconParts(IconInfo);
impl IconParts {
    fn of(icon: u64) -> Option<IconParts> {
        let mut i = IconInfo::default();
        (icon != 0 && user32::GetIconInfo(icon as SPtr, narrow(addr_of(&mut i))).unwrap_or(0) != 0)
            .then_some(IconParts(i))
    }
    fn mask(&self) -> u64 {
        wide_s(self.0.mask)
    }
    fn colour(&self) -> u64 {
        wide_s(self.0.color)
    }
    /// One without colours has both masks in one bitmap.
    fn size(&self) -> [i32; 2] {
        let [w, h] = bitmap_size(self.mask());
        [w, if self.colour() == 0 { h / 2 } else { h }]
    }
}
impl Drop for IconParts {
    fn drop(&mut self) {
        for h in [self.mask(), self.colour()] {
            if h != 0 {
                gdi32::DeleteObject(narrow(h));
            }
        }
    }
}

fn icon_size(icon: u64) -> [i32; 2] {
    IconParts::of(icon).map_or([0; 2], |i| i.size())
}

/// A memory device context.
struct Dc(Ptr);
impl Dc {
    fn new() -> Result<Dc, u32> {
        gdi32::CreateCompatibleDC(0).filter(|&d| d != 0).map(Dc).ok_or(hr::E_OUTOFMEMORY)
    }
}
impl Drop for Dc {
    fn drop(&mut self) {
        gdi32::DeleteDC(self.0);
    }
}

struct State {
    image: Image,
    /// Whether the object destroys the image's handles.
    own: bool,
    keep: bool,
    /// The file it was loaded from, while it is kept.
    file: Vector<u8>,
    /// Where a bitmap is selected, and what was before it.
    dc: u64,
    before: u64,
    dirty: bool,
}

/// A picture object.
pub struct Picture {
    state: SpinLock<State>,
    points: [Shared<Listeners>; 1],
}

impl Class for Picture {
    type Heads = [Ptr; 4];
    type Heap = ProcessHeap;
    fn heads() -> [Ptr; 4] {
        [PictureVt::vtable(), DispVt::vtable(), StreamVt::vtable(), PointsVt::vtable()]
    }
    fn find(&self, iid: &[u8; 16]) -> Option<usize> {
        match *iid {
            IID_IPICTURE => Some(0),
            IID_IPICTUREDISP | IID_IDISPATCH => Some(1),
            // IPersist is not to be had, as the font has it (native run r2).
            IID_IPERSISTSTREAM => Some(2),
            IID_ICONNECTIONPOINTCONTAINER => Some(3),
            _ => None,
        }
    }
    fn end(&self) {
        let _ = self.select(0);
        self.set(Image::blank(PICTYPE_UNINITIALIZED), false, Vector::new_in(HEAP));
    }
}

fn make(image: Image, own: bool, file: Vector<u8>, keep: bool) -> Result<Shared<Picture>, u32> {
    let state = State { image, own, keep, file, dc: 0, before: 0, dirty: false };
    create(Picture { state: SpinLock::new(state), points: [Listeners::of(IID_IPROPERTYNOTIFYSINK)?] })
}

/// A picture that shows nothing yet.
pub fn blank() -> Result<Com, u32> {
    Ok(make(Image::blank(PICTYPE_UNINITIALIZED), false, Vector::new_in(HEAP), true)?.into_interface(0))
}

impl Picture {
    fn image(&self) -> Image {
        self.state.with(|s| s.image)
    }

    fn set(&self, image: Image, own: bool, file: Vector<u8>) {
        let old = self.state.with(|s| {
            let was = (s.image, s.own);
            (s.image, s.own) = (image, own);
            // The old file is freed after the lock.
            (was, core::mem::replace(&mut s.file, file))
        });
        if let (image, true) = old.0 {
            image.destroy();
        }
    }

    fn changed(&self, id: i32) {
        self.points[0].each(|sink| {
            let _ = guest_common::invoke!(sink, IPropertyNotifySinkVtbl.on_changed(id));
        });
    }

    /// Select the bitmap into `dc`, or into none; where it was.
    fn select(&self, dc: u64) -> Result<u64, u32> {
        let (image, old, before) = self.state.with(|s| (s.image, s.dc, s.before));
        if image.kind != PICTYPE_BITMAP {
            return Err(hr::E_FAIL);
        }
        if old != 0 {
            gdi32::SelectObject(narrow(old), narrow(before));
        }
        let before = if dc == 0 { 0 } else { wide(gdi32::SelectObject(narrow(dc), narrow(image.handle)).unwrap_or(0)) };
        let failed = dc != 0 && before == 0;
        self.state.with(|s| (s.dc, s.before) = (if failed { 0 } else { dc }, before));
        if failed { Err(hr::E_INVALIDARG) } else { Ok(old) }
    }

    fn put_palette(&self, palette: u64) -> Answer {
        let old = self.state.with(|s| {
            if s.image.kind != PICTYPE_BITMAP {
                return Err(hr::E_FAIL);
            }
            let old = core::mem::replace(&mut s.image.palette, palette);
            Ok(if s.own && old != palette { old } else { 0 })
        })?;
        if old != 0 {
            gdi32::DeleteObject(narrow(old));
        }
        self.changed(HPAL);
        OK
    }

    /// Draw a part, in hundredths of a millimetre from the bottom left, in a
    /// rectangle of `dc`.
    fn render(&self, dc: u64, to: [i32; 4], from: [i32; 4]) -> Answer {
        let [x, y, cx, cy] = to;
        let [sx, sy, sw, sh] = from;
        if cx == 0 || cy == 0 || sw == 0 || sh == 0 {
            return Err(CTL_E_INVALIDPROPERTYVALUE);
        }
        let image = self.image();
        let done = match image.kind {
            PICTYPE_UNINITIALIZED | PICTYPE_NONE => 1,
            _ if image.handle == 0 => 1,
            PICTYPE_BITMAP => {
                let scale = |n: i32, i: usize| {
                    let (size, pixels) = (i64::from(image.size[i].max(1)), i64::from(image.pixels[i]));
                    let n = 2 * i64::from(n) * pixels;
                    ((n + n.signum() * size) / (2 * size)) as i32
                };
                // The bitmap can be in one device context at a time.
                let home = self.select(0)?;
                let memory = Dc::new()?;
                let old = gdi32::SelectObject(memory.0, narrow(image.handle)).unwrap_or(0);
                let palette = (image.palette != 0).then(|| {
                    let old = gdi32::SelectPalette(narrow(dc), narrow(image.palette), 0).unwrap_or(0);
                    gdi32::RealizePalette(narrow(dc));
                    old
                });
                const SRCCOPY: u32 = 0x00CC_0020;
                const COLORONCOLOR: i32 = 3;
                let mode = gdi32::SetStretchBltMode(narrow(dc), COLORONCOLOR).unwrap_or(0);
                let top = image.pixels[1].wrapping_sub(scale(sy, 1));
                let (w, h) = (scale(sw, 0), scale(sh, 1).wrapping_neg());
                let r = gdi32::StretchBlt(narrow(dc), x, y, cx, cy, memory.0, scale(sx, 0), top, w, h, SRCCOPY);
                gdi32::SetStretchBltMode(narrow(dc), mode);
                if let Some(old) = palette {
                    gdi32::SelectPalette(narrow(dc), old, 0);
                }
                gdi32::SelectObject(memory.0, old);
                drop(memory);
                if home != 0 {
                    self.select(home)?;
                }
                r.unwrap_or(0)
            }
            PICTYPE_ICON => {
                const DI_NORMAL: u32 = 3;
                user32::DrawIconEx(dc as SPtr, x, y, image.handle as SPtr, cx, cy, 0, 0, DI_NORMAL).unwrap_or(0)
            }
            // Metafiles cannot be made or drawn yet.
            _ => 0,
        };
        if done == 0 { Err(hr::E_FAIL) } else { OK }
    }

    /// The bytes of the picture's file: the one that was loaded, if it is kept.
    fn file(&self) -> Result<Vector<u8>, u32> {
        let file = self.state.with(|s| copied(&s.file))?;
        if file.is_empty() { self.remade() } else { Ok(file) }
    }

    /// A file made of the picture's handle.
    fn remade(&self) -> Result<Vector<u8>, u32> {
        let image = self.image();
        match image.kind {
            PICTYPE_NONE => Ok(Vector::new_in(HEAP)),
            PICTYPE_BITMAP => {
                let home = self.select(0)?;
                let r = bitmap_file(image.handle);
                if home != 0 {
                    self.select(home)?;
                }
                r
            }
            PICTYPE_ICON => icon_file(image.handle),
            _ => Err(hr::E_FAIL),
        }
    }

    fn load(&self, b: Vector<u8>, want: &Want) -> Answer {
        let image = if b.is_empty() { Image::blank(PICTYPE_NONE) } else { decode(&b, want)? };
        let keep = self.state.with(|s| s.keep);
        let _ = self.select(0);
        self.set(image, true, if keep { b } else { Vector::new_in(HEAP) });
        self.changed(ALL);
        OK
    }
}

// ------------------------------------------------------------ files

/// The size and depth to choose an icon by; 0 is the system's.
#[derive(Default)]
struct Want {
    size: [u32; 2],
    flags: u32,
}

/// The image in a file. What is none is an "invalid picture" (native run r2;
/// for a damaged one it is inferred).
fn decode(b: &[u8], want: &Want) -> Result<Image, u32> {
    image_of(b, want).map_err(|e| if e == hr::E_FAIL { CTL_E_INVALIDPICTURE } else { e })
}

fn image_of(b: &[u8], want: &Want) -> Result<Image, u32> {
    match image::kind(b) {
        Some(Kind::Bitmap) => bitmap_of(&ole_core::dib::from_file(&HEAP, b).map_err(|_| hr::E_FAIL)?),
        Some(Kind::Gif) => {
            let gif = Gif::parse(b).ok_or(hr::E_FAIL)?;
            let mut dib = zeroed(gif.dib_size() as usize)?;
            gif.dib(&mut dib);
            bitmap_of(&dib)
        }
        Some(kind @ (Kind::Icon | Kind::Cursor)) => icon_of(b, kind == Kind::Icon, want),
        Some(Kind::Other) | None => Err(hr::E_FAIL),
    }
}

/// A bitmap that keeps the file's pixels as they are.
fn bitmap_of(dib: &[u8]) -> Result<Image, u32> {
    let info = ole_core::dib::Dib::parse(dib).map_err(|_| hr::E_FAIL)?;
    let head = narrow(dib.as_ptr() as u64);
    let bits = &dib[info.bits..];
    let dc = Dc::new()?;
    let mut at: Ptr = 0;
    let mut h = 0;
    if info.plain {
        h = gdi32::CreateDIBSection(dc.0, head, 0, narrow(addr_of(&mut at)), 0, 0).unwrap_or(0);
        if let Some(b) = (at != 0).then(|| bitmap_info(wide(h))).flatten() {
            let n = (b.width_bytes as usize).saturating_mul(b.height as usize).min(bits.len());
            ptr::GuestSlice::<u8>::new(GuestPtr::new(wide(at)), n).copy_from(&bits[..n]);
        }
    }
    if h == 0 {
        const CBM_INIT: u32 = 4;
        let screen = user32::GetDC(0).unwrap_or(0);
        let bits = narrow(bits.as_ptr() as u64);
        h = gdi32::CreateDIBitmap(narrow(wide_s(screen)), head, CBM_INIT, bits, head, 0).unwrap_or(0);
        user32::ReleaseDC(0, screen);
    }
    if h == 0 {
        return Err(hr::E_FAIL);
    }
    Ok(Image::of(PICTYPE_BITMAP, wide(h), 0))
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
    let e = image::choose(file, side(0), side(1), depth).ok_or(hr::E_FAIL)?;
    // A cursor's resource has its hot spot before the image.
    let mut b = Vector::new_in(HEAP);
    if !icon {
        append(&mut b, &(u32::from(e.hot[0]) | u32::from(e.hot[1]) << 16).to_le_bytes())?;
    }
    append(&mut b, e.image)?;
    const VERSION: u32 = 0x0003_0000;
    let at = narrow(b.as_mut_ptr() as u64);
    let h = user32::CreateIconFromResourceEx(at, b.len() as u32, icon.into(), VERSION, 0, 0, 0);
    let h = wide_s(h.filter(|&h| h != 0).ok_or(hr::E_FAIL)?);
    Ok(Image::of(PICTYPE_ICON, h, 0))
}

const HEAD: usize = size_of::<BitmapInfoHeader>();

/// The rows of a bitmap at a depth, after a `BITMAPINFOHEADER` and the
/// colours.
fn dib_of(bitmap: u64, depth: u16) -> Result<Vector<u8>, u32> {
    let [w, h] = bitmap_size(bitmap);
    if w <= 0 || h <= 0 {
        return Err(hr::E_FAIL);
    }
    let colours = if depth <= 8 { 4usize << depth } else { 0 };
    let bits = (w as u64 * u64::from(depth)).div_ceil(32) * 4 * h as u64;
    let len = usize::try_from(bits).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut b = zeroed(len.checked_add(HEAD + colours).ok_or(hr::E_OUTOFMEMORY)?)?;
    let at = b.as_mut_ptr() as u64;
    let head = BitmapInfoHeader {
        size: HEAD as u32,
        width: w,
        height: h,
        planes: 1,
        bit_count: depth,
        ..BitmapInfoHeader::default()
    };
    GuestPtr::<BitmapInfoHeader>::new(at).write(head);
    let dc = Dc::new()?;
    let rows = narrow(at + (HEAD + colours) as u64);
    let n = gdi32::GetDIBits(dc.0, narrow(bitmap), 0, h as u32, rows, narrow(at), 0);
    if n.unwrap_or(0) == 0 {
        return Err(hr::E_FAIL);
    }
    // What the call may leave out: the size of the rows.
    let head = BitmapInfoHeader { compression: 0, size_image: bits as u32, ..head };
    GuestPtr::<BitmapInfoHeader>::new(at).write(head);
    Ok(b)
}

fn bitmap_file(bitmap: u64) -> Result<Vector<u8>, u32> {
    let depth = match bitmap_info(bitmap).ok_or(hr::E_FAIL)?.bits_pixel {
        n @ (1 | 4 | 8 | 32) => n,
        _ => 24,
    };
    ole_core::dib::to_file(&HEAP, &dib_of(bitmap, depth)?).map_err(|_| hr::E_FAIL)
}

/// An icon file of one image: the colours, then the mask.
fn icon_file(icon: u64) -> Result<Vector<u8>, u32> {
    let parts = IconParts::of(icon).ok_or(hr::E_FAIL)?;
    let [w, h] = parts.size();
    let mask = dib_of(parts.mask(), 1)?;
    const MASK: usize = HEAD + 8;
    let (depth, colours, rest) = if parts.colour() == 0 {
        // Its last rows, the colours, are first already.
        (1, mask, None)
    } else {
        let all = dib_of(parts.colour(), 32)?;
        let transparent = all[HEAD..].as_chunks::<4>().0.iter().any(|&[.., a]| a != 0);
        let depth = if transparent { 32 } else { 24 };
        (depth, if transparent { all } else { dib_of(parts.colour(), 24)? }, Some(mask))
    };
    let image = &colours[HEAD..];
    let rest = rest.as_deref().map_or(&[][..], |m| &m[MASK..]);
    let hot = (parts.0.icon == 0).then_some([parts.0.x_hotspot as u16, parts.0.y_hotspot as u16]);
    let head = image::icon_head([w as u32, h as u32], depth, hot, (image.len() + rest.len()) as u32);
    let mut out = Vector::new_in(HEAP);
    append(&mut out, &head)?;
    append(&mut out, image)?;
    append(&mut out, rest)?;
    Ok(out)
}

/// At most `n` bytes of a stream, whose number the stream says itself.
fn read_part(stream: u64, mut n: usize) -> Result<Vector<u8>, u32> {
    const STEP: usize = 1 << 16;
    let mut v = Vector::new_in(HEAP);
    while n != 0 {
        let (at, step) = (v.len(), n.min(STEP));
        v.try_reserve(step).map_err(|_| hr::E_OUTOFMEMORY)?;
        v.resize(at + step, 0);
        let got = read_some(stream, &mut v[at..])?;
        v.truncate(at + got);
        if got < step {
            break;
        }
        n -= step;
    }
    Ok(v)
}

/// A picture's file from a stream: a `StdPicture`, or the file itself, of at
/// most `most` bytes.
fn from_stream(stream: u64, most: usize) -> Result<Vector<u8>, u32> {
    let mut b = read_part(stream, most.min(8))?;
    if let &[a, b, c, d, e, f, g, h] = b.as_slice()
        && u32::from_le_bytes([a, b, c, d]) == PREAMBLE
    {
        let n = u32::from_le_bytes([e, f, g, h]) as usize;
        let file = read_part(stream, n.min(most - 8))?;
        return if file.len() == n { Ok(file) } else { Err(hr::E_FAIL) };
    }
    if b.is_empty() {
        return Err(hr::E_FAIL);
    }
    append(&mut b, &read_part(stream, most.saturating_sub(8))?)?;
    Ok(b)
}

/// The whole of a file; `None` without one.
fn read_file(path: &[u16]) -> Option<Vector<u8>> {
    const GENERIC_READ: u32 = 0x8000_0000;
    const OPEN_EXISTING: u32 = 3;
    const FILE_SHARE_READ: u32 = 1;
    let path = base::with_nul(path).ok()?;
    let h = k::CreateFileW(path.as_ptr() as u64, GENERIC_READ, FILE_SHARE_READ, 0, OPEN_EXISTING, 0, 0);
    if h == u64::MAX || h == u64::from(u32::MAX) {
        return None;
    }
    let mut size = 0u64;
    let sized = k::GetFileSizeEx(h, addr_of(&mut size)) != 0;
    let read = || {
        let mut b = zeroed(usize::try_from(size).ok()?).ok()?;
        let mut n = 0;
        while n < b.len() {
            let mut got = 0u32;
            let want = u32::try_from(b.len() - n).unwrap_or(1 << 30);
            if k::ReadFile(h, b[n..].as_mut_ptr() as u64, want, addr_of(&mut got), 0) == 0 || got == 0 {
                break;
            }
            n += got as usize;
        }
        b.truncate(n);
        Some(b)
    };
    let b = if sized { read() } else { None };
    k::CloseHandle(h);
    b
}

// ------------------------------------------------------------ interfaces

interface! {
    PictureVt: IPictureVtbl for Picture[0] {
        fn get_handle(s, out: P) {
            write_u32(place(out)?, s.image().handle as u32);
            OK
        }
        fn get_palette(s, out: P) {
            let (out, i) = (place(out)?, s.image());
            write_u32(out, i.palette as u32);
            match i.kind {
                PICTYPE_UNINITIALIZED => Err(hr::E_FAIL),
                _ if i.palette == 0 => FALSE,
                _ => OK,
            }
        }
        fn get_type(s, out: P) {
            write_u16(place(out)?, s.image().kind as u16);
            OK
        }
        fn get_width(s, out: P) {
            write_u32(place(out)?, s.image().size[0] as u32);
            OK
        }
        fn get_height(s, out: P) {
            write_u32(place(out)?, s.image().size[1] as u32);
            OK
        }
        fn render(
            s, dc: P, x: i32, y: i32, cx: i32, cy: i32, sx: i32, sy: i32, sw: i32, sh: i32, bounds: P,
        ) {
            s.render(dc, [x, y, cx, cy], [sx, sy, sw, sh])
        }
        fn set_palette(s, palette: u32) { s.put_palette(palette.into()) }
        fn get_cur_dc(s, out: P) {
            ptr::write_ptr(place(out)?, s.state.with(|s| s.dc));
            OK
        }
        fn select_picture(s, dc: P, old: P, bitmap: P) {
            let was = s.select(dc)?;
            if old != 0 {
                ptr::write_ptr(old, was);
            }
            // Learn: "the GDI handle of the picture". It is not that (native run
            // r2; 0 is inferred).
            if bitmap != 0 {
                write_u32(bitmap, 0);
            }
            OK
        }
        fn get_keep_original_format(s, out: P) {
            write_u32(place(out)?, s.state.with(|s| s.keep).into());
            OK
        }
        fn put_keep_original_format(s, keep: u32) {
            let gone = s.state.with(|s| {
                s.keep = keep != 0;
                if s.keep { Vector::new_in(HEAP) } else { core::mem::replace(&mut s.file, Vector::new_in(HEAP)) }
            });
            drop(gone);
            OK
        }
        fn picture_changed(s) {
            let old = s.image();
            if old.kind == PICTYPE_UNINITIALIZED {
                return Err(hr::E_FAIL);
            }
            // The file is not what the bitmap shows any more.
            let new = Image::of(old.kind, old.handle, old.palette);
            let gone = s.state.with(|s| {
                if matches!(old.kind, PICTYPE_BITMAP | PICTYPE_ICON) {
                    s.image = new;
                }
                s.dirty = true;
                core::mem::replace(&mut s.file, Vector::new_in(HEAP))
            });
            drop(gone);
            s.changed(HANDLE);
            OK
        }
        fn save_as_file(s, stream: P, copy: u32, size: P) {
            if stream == 0 {
                return Err(hr::E_INVALIDARG);
            }
            if s.image().kind == PICTYPE_UNINITIALIZED {
                return Err(hr::E_FAIL);
            }
            // `fSaveMemCopy`: the picture as it is in memory, even if its file is
            // kept (native run r2).
            let file = if copy != 0 { s.remade()? } else { s.file()? };
            write_all(stream, &file)?;
            if size != 0 {
                write_u32(size, file.len() as u32);
            }
            OK
        }
        fn get_attributes(s, out: P) {
            let bits = match s.image().kind {
                PICTYPE_ICON => PICTURE_TRANSPARENT,
                PICTYPE_METAFILE | PICTYPE_ENHMETAFILE => PICTURE_SCALABLE | PICTURE_TRANSPARENT,
                _ => 0,
            };
            write_u32(place(out)?, bits);
            OK
        }
    }
}

const fn property(name: &'static str, id: i32, t: u16, put: bool) -> Member {
    Member { name, id, what: What::Property(t, put) }
}

impl Members for Picture {
    const MEMBERS: &'static [Member] = &[
        property("Handle", HANDLE, vt::I4, false),
        property("hPal", HPAL, vt::I4, true),
        property("Type", TYPE, vt::I2, false),
        property("Width", WIDTH, vt::I4, false),
        property("Height", HEIGHT, vt::I4, false),
        Member { name: "Render", id: RENDER, what: What::Method(10) },
    ];

    fn get(&self, id: i32) -> Result<Held, u32> {
        let i = self.image();
        Ok(Held::of(match id {
            HANDLE => Val::Int(i64::from(i.handle as i32).into(), vt::I4),
            HPAL => Val::Int(i64::from(i.palette as i32).into(), vt::I4),
            TYPE => Val::Int(i.kind.into(), vt::I2),
            WIDTH => Val::Int(i.size[0].into(), vt::I4),
            _ => Val::Int(i.size[1].into(), vt::I4),
        }))
    }

    fn put(&self, _id: i32, v: Held) -> Answer {
        match v.val()? {
            Val::Int(n, _) => self.put_palette((n as u32).into()),
            _ => Err(hr::DISP_E_TYPEMISMATCH),
        }
    }

    fn call(&self, _id: i32, args: &mut dyn Iterator<Item = u64>, lcid: u32) -> Answer {
        let mut n = [0i32; 9];
        for (n, a) in n.iter_mut().zip(args) {
            if let Val::Int(v, _) = argument(a, vt::I4, lcid)?.val()? {
                *n = v as i32;
            }
        }
        let [dc, x, y, cx, cy, sx, sy, sw, sh] = n;
        self.render((dc as u32).into(), [x, y, cx, cy], [sx, sy, sw, sh])
    }
}

dispatch!(DispVt for Picture[1]);
container!(PointsVt for Picture[3]);

interface! {
    StreamVt: IPersistStreamVtbl for Picture[2] {
        fn get_class_id(s, out: P) {
            write_guid(place(out)?, &CLSID_STDPICTURE);
            OK
        }
        fn is_dirty(s) { Ok(s.state.with(|s| !s.dirty).into()) }
        fn load(s, stream: P) {
            let b = from_stream(place(stream)?, usize::MAX)?;
            s.load(b, &Want::default())
        }
        fn save(s, stream: P, clear_dirty: u32) {
            let (stream, file) = (place(stream)?, s.file()?);
            let [[a, b, c, d], [e, f, g, h]] = [PREAMBLE, file.len() as u32].map(u32::to_le_bytes);
            write_all(stream, &[a, b, c, d, e, f, g, h])?;
            write_all(stream, &file)?;
            if clear_dirty != 0 {
                s.state.with(|s| s.dirty = false);
            }
            OK
        }
        fn get_size_max(s, out: P) {
            let out = place(out)?;
            write_u64(out, 8 + s.file()?.len() as u64);
            OK
        }
    }
}

// ------------------------------------------------------------ functions

/// `WINOLECTLAPI OleCreatePictureIndirect(LPPICTDESC lpPictDesc, REFIID riid,
/// BOOL fOwn, LPVOID *lplpvObj)`
pub extern "system" fn OleCreatePictureIndirect(desc: Ptr, iid: Ptr, own: u32, out: Ptr) -> u32 {
    code((|| {
        let out = clear(wide(out))?;
        if iid == 0 {
            return Err(hr::E_POINTER);
        }
        if desc == 0 {
            return hand_out(blank()?, wide(iid), out);
        }
        let d = GuestPtr::<PictDesc>::new(wide(desc)).read();
        let handle = wide(d.handle);
        let image = match i16::try_from(d.kind as i32) {
            Ok(PICTYPE_NONE) => Image::blank(PICTYPE_NONE),
            Ok(PICTYPE_BITMAP) => {
                // The palette is where a metafile's extents are.
                let high = if size_of::<Ptr>() == 8 { d.height as u32 } else { 0 };
                Image::of(PICTYPE_BITMAP, handle, u64::from(d.width as u32) | u64::from(high) << 32)
            }
            Ok(PICTYPE_METAFILE) => {
                const TWIPS: i32 = 1440;
                let size = [d.width, d.height].map(|n| (i64::from(n) * i64::from(HIMETRIC) / i64::from(TWIPS)) as i32);
                Image { handle, size, ..Image::blank(PICTYPE_METAFILE) }
            }
            Ok(PICTYPE_ICON) => Image::of(PICTYPE_ICON, handle, 0),
            Ok(PICTYPE_ENHMETAFILE) => Image { handle, ..Image::blank(PICTYPE_ENHMETAFILE) },
            _ => return Err(hr::E_UNEXPECTED),
        };
        // Without the interface the handles stay the caller's.
        let p = make(image, false, Vector::new_in(HEAP), true)?;
        let state = p.clone();
        hand_out(p.into_interface(0), wide(iid), out)?;
        state.state.with(|s| s.own = own != 0);
        OK
    })())
}

fn load(b: Vector<u8>, want: &Want, run_mode: bool, iid: &[u8; 16]) -> Result<Com, u32> {
    let p = make(Image::blank(PICTYPE_UNINITIALIZED), false, Vector::new_in(HEAP), !run_mode)?;
    p.load(b, want)?;
    p.into_interface(0).query(iid)
}

/// `WINOLECTLAPI OleLoadPictureEx(LPSTREAM lpstream, LONG lSize, BOOL
/// fRunmode, REFIID riid, DWORD xSizeDesired, DWORD ySizeDesired, DWORD
/// dwFlags, LPVOID *lplpvObj)`
pub extern "system" fn OleLoadPictureEx(
    stream: Ptr,
    size: i32,
    run_mode: u32,
    iid: Ptr,
    width: u32,
    height: u32,
    flags: u32,
    out: Ptr,
) -> u32 {
    code((|| {
        let out = clear(wide(out))?;
        let (stream, iid) = (place(wide(stream))?, place(wide(iid))?);
        let most = match size {
            0 => usize::MAX,
            n => usize::try_from(n).map_err(|_| hr::E_INVALIDARG)?,
        };
        let want = Want { size: [width, height], flags };
        let iid = guest_common::object::read_guid(iid);
        load(from_stream(stream, most)?, &want, run_mode != 0, &iid)?.give(out);
        OK
    })())
}

/// `WINOLECTLAPI OleLoadPicture(LPSTREAM lpstream, LONG lSize, BOOL fRunmode,
/// REFIID riid, LPVOID *lplpvObj)`
pub extern "system" fn OleLoadPicture(stream: Ptr, size: i32, run_mode: u32, iid: Ptr, out: Ptr) -> u32 {
    OleLoadPictureEx(stream, size, run_mode, iid, 0, 0, 0, out)
}

/// `WINOLECTLAPI OleLoadPictureFileEx(VARIANT varFileName, DWORD
/// xSizeDesired, DWORD ySizeDesired, DWORD dwFlags, LPDISPATCH
/// *lplpdispPicture)`
pub extern "system" fn OleLoadPictureFileEx(name: Variant, width: u32, height: u32, flags: u32, out: Ptr) -> u32 {
    let mut name = name;
    code((|| {
        let out = clear(wide(out))?;
        // Learn: DISP_E_PARAMNOTFOUND for a name that is not valid.
        let name = Held::copy(addr_of(&mut name)).ok().and_then(Held::into_text).ok_or(DISP_E_PARAMNOTFOUND)?;
        let file = read_file(&base::text(name.addr())?).ok_or(CTL_E_FILENOTFOUND)?;
        let want = Want { size: [width, height], flags };
        let picture =
            if file.is_empty() { Err(CTL_E_INVALIDPICTURE) } else { load(file, &want, false, &IID_IPICTUREDISP) };
        picture?.give(out);
        OK
    })())
}

/// `WINOLECTLAPI OleLoadPictureFile(VARIANT varFileName, LPDISPATCH
/// *lplpdispPicture)`
pub extern "system" fn OleLoadPictureFile(name: Variant, out: Ptr) -> u32 {
    OleLoadPictureFileEx(name, 0, 0, 0, out)
}

/// `WINOLECTLAPI OleLoadPicturePath(LPOLESTR szURLorPath, LPUNKNOWN
/// punkCaller, DWORD dwReserved, OLE_COLOR clrReserved, REFIID riid, LPVOID
/// *ppvRet)`: a path or a `file:` URL. Others fail with `E_FAIL`, "unable to
/// load picture stream", as there is no urlmon to load them.
pub extern "system" fn OleLoadPicturePath(
    path: Ptr,
    _caller: Ptr,
    _reserved: u32,
    _color: u32,
    iid: Ptr,
    out: Ptr,
) -> u32 {
    code((|| {
        let out = clear(wide(out))?;
        if path == 0 || iid == 0 {
            return Err(hr::E_INVALIDARG);
        }
        let text = base::text(wide(path))?;
        let file = read_file(&local_path(&text)?).filter(|f| !f.is_empty()).ok_or(hr::E_FAIL)?;
        let iid = guest_common::object::read_guid(wide(iid));
        load(file, &Want::default(), false, &iid)?.give(out);
        OK
    })())
}

/// The path of a `file:` URL, or `text` itself.
fn local_path(text: &[u16]) -> Result<Vector<u16>, u32> {
    let is_file = text.len() > 5 && text.iter().zip("file:".bytes()).all(|(&c, b)| c | 0x20 == b.into());
    if !is_file {
        return copied(text);
    }
    let rest = &text[5..];
    // file:///C:/a and file:C:/a; after two slashes alone is a server.
    let slashes = rest.iter().take_while(|&&c| c == 0x2F || c == 0x5C).count();
    let mut rest = if slashes == 2 && rest.get(3) != Some(&0x3A) { rest } else { &rest[slashes..] };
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
pub extern "system" fn OleSavePictureFile(picture: Ptr, name: Ptr) -> u32 {
    code((|| {
        if picture == 0 {
            return Err(CTL_E_INVALIDPROPERTYVALUE);
        }
        if name == 0 {
            return Err(CTL_E_FILENOTFOUND);
        }
        let picture = query(wide(picture), &IID_IPICTURE)?;
        let stream = guest_common::object::received(|p| check(k::CreateStreamOnHGlobal(0, 1, p)))?;
        guest_common::invoke!(picture.addr(), IPictureVtbl.save_as_file(stream.addr(), 1u32, 0u64))?;
        guest_common::invoke!(stream.addr(), IStreamVtbl.seek(guest_common::ptr::Arg64(0), 0u32, 0u64))?;
        let file = base::read_rest(stream.addr())?;
        write_file(wide(name), &file)
    })())
}

fn write_file(path: u64, b: &[u8]) -> Answer {
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const CREATE_ALWAYS: u32 = 2;
    let h = k::CreateFileW(path, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0);
    if h == u64::MAX || h == u64::from(u32::MAX) {
        return Err(CTL_E_FILENOTFOUND);
    }
    let mut rest = b;
    let mut answer = OK;
    while !rest.is_empty() {
        let n = u32::try_from(rest.len()).unwrap_or(1 << 30);
        let mut done = 0u32;
        if k::WriteFile(h, rest.as_ptr() as u64, n, addr_of(&mut done), 0) == 0 || done == 0 {
            answer = Err(hr::STG_E_MEDIUMFULL);
            break;
        }
        rest = &rest[(done as usize).min(rest.len())..];
    }
    k::CloseHandle(h);
    answer
}
