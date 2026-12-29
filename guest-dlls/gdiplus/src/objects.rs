//! GDI+'s objects (D744 §2, D1356). Each is a process-heap block whose first
//! word is a tag naming its kind. The program has the block's address, a
//! [`Gp`], and [`Gp::get`] says whether it is an object of the kind that a
//! function takes: a NULL pointer or another kind's is `InvalidParameter`
//! (inferred). A freed object's tag is cleared first.
//!
//! Learn leaves it to the program that two threads do not use one object at
//! once. minwine goes a little further: a setting is one word, stored by
//! itself, so that setting one never undoes another (D1356).

use core::mem::size_of;

use guest_common::field;
use nt_types::abi::LogFontW;
use nt_types::window::{GpBits, GpFamily, GpTarget};

use crate::bridge;
use crate::handle::{HBitmap, HDc, HRgn, Hwnd};
use crate::imports::HeapBlock;
use crate::ptr::{GuestPtr, Pod};
use crate::status::Status;

/// A kind of GDI+ object.
pub trait Object: Pod {
    const TAG: u32;
}

/// An object's block.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Block<T> {
    tag: u32,
    object: T,
}

/// A pointer to a `T` as the program passes it: what it points to is not known
/// before [`get`](Self::get).
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct Gp<T: Object>(GuestPtr<Block<T>>);

impl<T: Object> Gp<T> {
    /// The pointer that a word of the DLL's own holds.
    pub const fn from_block(block: GuestPtr<Block<T>>) -> Gp<T> {
        Gp(block)
    }

    pub const fn block(self) -> GuestPtr<Block<T>> {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0.is_null()
    }

    /// The object, if there is one of this kind.
    pub fn get(self) -> Result<GuestPtr<T>, Status> {
        if self.is_null() || field!(self.0, Block<T>.tag).read() != T::TAG {
            return Err(Status::InvalidParameter);
        }
        Ok(field!(self.0, Block<T>.object))
    }

    /// A new object. The program, or the caller, destroys it.
    pub fn create(object: T) -> Result<Gp<T>, Status> {
        let block = HeapBlock::new(size_of::<Block<T>>() as u64).ok_or(Status::OutOfMemory)?;
        let new = block.into_ptr::<Block<T>>();
        new.write(Block { tag: T::TAG, object });
        Ok(Gp(new))
    }

    /// Free the object, which [`get`](Self::get) found.
    pub fn destroy(self) {
        field!(self.0, Block<T>.tag).write(0);
        drop(HeapBlock::from_ptr(self.0));
    }
}

/// A colour: alpha, red, green and blue, from the top byte down.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argb(pub(crate) u32);

/// `Unit` (Learn).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit(pub(crate) u32);

impl Unit {
    pub const WORLD: Unit = Unit(0);
    pub const DISPLAY: Unit = Unit(1);
    pub const PIXEL: Unit = Unit(2);
    const POINT: Unit = Unit(3);
    const INCH: Unit = Unit(4);
    const DOCUMENT: Unit = Unit(5);
    const MILLIMETER: Unit = Unit(6);

    /// Device pixels per unit at `dpi`; `None` for World, and for a number
    /// that is no unit.
    pub fn pixels(self, dpi: f32) -> Option<f32> {
        match self {
            Unit::DISPLAY | Unit::PIXEL => Some(1.0),
            Unit::POINT => Some(dpi / 72.0),
            Unit::INCH => Some(dpi),
            Unit::DOCUMENT => Some(dpi / 300.0),
            Unit::MILLIMETER => Some(dpi / 25.4),
            _ => None,
        }
    }

    /// Whether a pen's width can be in it: any but Display.
    pub fn measures_pens(self) -> bool {
        self.0 <= Unit::MILLIMETER.0 && self != Unit::DISPLAY
    }
}

/// `PixelFormat` (Learn).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelFormat(pub(crate) u32);

impl PixelFormat {
    pub const RGB32: PixelFormat = PixelFormat(0x0002_2009);
    pub const ARGB32: PixelFormat = PixelFormat(0x0026_200A);
    pub const PARGB32: PixelFormat = PixelFormat(0x000E_200B);

    /// The formats that minwine's bitmaps take (D744, D1623): the indexed
    /// ones, 555, 565, 1555, 24 bits and the three of 32.
    pub fn is_known(self) -> bool {
        const OTHERS: [u32; 7] =
            [0x0003_0101, 0x0003_0402, 0x0003_0803, 0x0002_1005, 0x0002_1006, 0x0006_1007, 0x0002_1808];
        matches!(self, PixelFormat::RGB32 | PixelFormat::ARGB32 | PixelFormat::PARGB32) || OTHERS.contains(&self.0)
    }

    /// The bits per pixel, the second byte of the number (Learn, "Image Pixel
    /// Format Constants").
    pub const fn bits(self) -> u32 {
        self.0 >> 8 & 0xFF
    }

    pub const fn is_indexed(self) -> bool {
        self.0 & 0x0001_0000 != 0
    }

    pub const fn has_alpha(self) -> bool {
        self.0 & 0x0004_0000 != 0
    }

    /// The bytes of a row of `width` pixels, a multiple of four.
    pub const fn stride(self, width: u32) -> i64 {
        (width as i64 * self.bits() as i64 + 31) / 32 * 4
    }

    /// Whether the host draws into it.
    pub fn is_drawn(self) -> bool {
        self.is_known() && self.bits() >= 24
    }
}

/// A graphics: the target and state the host draws with (its world transform
/// included, D746), its resolution, its page unit and scale, and its
/// compositing quality (kept, not used); the settings that were saved; the
/// device context that is out, with the bitmap behind it, and the window whose
/// one it draws into (D1623).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Graphics {
    pub target: GpTarget,
    pub dpi: f32,
    pub unit: Unit,
    pub page_scale: f32,
    pub quality: u32,
    pub states: u32,
    pub saved: GuestPtr<Saved>,
    pub out: HDc,
    pub behind: HBitmap,
    pub window: Hwnd,
    pub of_window: u32,
}

/// A graphics' settings as `GdipSaveGraphics` found them, a process-heap block:
/// their clip is a region of their own.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Saved {
    pub next: GuestPtr<Saved>,
    pub id: u32,
    pub unit: Unit,
    pub page_scale: f32,
    pub quality: u32,
    pub target: GpTarget,
}

impl Object for Graphics {
    const TAG: u32 = 0x4750_4701;
}

impl Gp<Graphics> {
    /// What the graphics draws into, and how. While its device context is out
    /// it is busy (Learn, `GdipGetDC`).
    pub fn target(self) -> Result<GuestPtr<GpTarget>, Status> {
        let graphics = self.get()?;
        if !field!(graphics, Graphics.out).read().is_null() {
            return Err(Status::ObjectBusy);
        }
        Ok(field!(graphics, Graphics.target))
    }
}

/// A bitmap: its format and size, its rows (`stride` signed, from the first
/// one), and the block GDI+ allocated for them, NULL for a program's buffer;
/// `Data1` of its ImageFormat, its resolution, an indexed one's colours (a
/// process-heap block of them), and the pixels locked (D1623).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Image {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub stride: i64,
    pub rows: GuestPtr<u8>,
    pub own: GuestPtr<u8>,
    pub kind: u32,
    pub dpi: [f32; 2],
    pub palette: GuestPtr<u32>,
    pub colours: u32,
    pub palette_flags: u32,
    pub lock: Lock,
}

/// The part of a bitmap that `GdipBitmapLockBits` gave the program: `mode` 0
/// for none.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Lock {
    pub mode: u32,
    pub x: u32,
    pub y: u32,
    /// The copy that the program has, NULL for the bitmap's own rows or a
    /// buffer of the program's.
    pub copy: GuestPtr<u8>,
}

impl Lock {
    pub const NONE: Lock = Lock { mode: 0, x: 0, y: 0, copy: GuestPtr::null() };
}

impl Object for Image {
    const TAG: u32 = 0x4750_4702;
}

impl Image {
    /// A bitmap object whose rows are `block`, which goes with it.
    pub fn owning(
        block: HeapBlock,
        format: PixelFormat,
        width: u32,
        height: u32,
        stride: i64,
    ) -> Result<Gp<Image>, Status> {
        let rows = block.ptr();
        let image = Gp::create(Image { own: rows, ..Image::over(rows, format, width, height, stride) })?;
        block.into_raw();
        Ok(image)
    }

    /// A bitmap whose rows are the program's, made in memory (`MemoryBMP`).
    pub const fn over(rows: GuestPtr<u8>, format: PixelFormat, width: u32, height: u32, stride: i64) -> Image {
        Image {
            format,
            width,
            height,
            stride,
            rows,
            own: GuestPtr::null(),
            kind: 0xB96B_3CAA,
            dpi: [96.0; 2],
            palette: GuestPtr::null(),
            colours: 0,
            palette_flags: 0,
            lock: Lock::NONE,
        }
    }

    /// Its pixels for the host.
    pub fn bits(&self) -> GpBits {
        GpBits {
            bits: bridge::slot(self.rows),
            stride: self.stride,
            width: self.width,
            height: self.height,
            format: self.format.0,
            palette: bridge::slot(self.palette),
            colours: self.colours,
            ..GpBits::default()
        }
    }
}

/// A solid fill, or a texture with an image of its own (D1623).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub colour: Argb,
    /// NULL for a solid fill.
    pub image: Gp<Image>,
    pub texture: Texture,
}

/// How a texture lies: its matrix, from its pixels to world units, and its
/// `WrapMode`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Texture {
    pub matrix: [f32; 6],
    pub wrap: u32,
}

impl Brush {
    pub const fn solid(colour: Argb) -> Brush {
        let texture = Texture { matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], wrap: 0 };
        Brush { colour, image: Gp::from_block(GuestPtr::null()), texture }
    }
}

impl Object for Brush {
    const TAG: u32 = 0x4750_4703;
}

/// A pen: its colour, and its width in a unit.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub colour: Argb,
    pub width: f32,
    pub unit: Unit,
}

impl Object for Pen {
    const TAG: u32 = 0x4750_4704;
}

/// A font: the LOGFONTW that draws it, in pixels, and its family, style
/// (`FontStyle`), and size in a unit (D1623).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub logfont: LogFontW,
    pub family: GpFamily,
    pub style: u32,
    pub size: f32,
    pub unit: Unit,
}

impl Object for Font {
    const TAG: u32 = 0x4750_4705;
}

/// A font family. `kept` is 1 for one that its collection holds, which only
/// that frees.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Family {
    pub family: GpFamily,
    pub kept: u32,
}

impl Object for Family {
    const TAG: u32 = 0x4750_4707;
}

/// A private font collection: a process-heap block of `count` families.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Collection {
    pub families: GuestPtr<Gp<Family>>,
    pub count: u32,
}

impl Object for Collection {
    const TAG: u32 = 0x4750_4708;
}

/// What changes an image's colours while it is drawn: whether there are keys
/// and which, and whether there is a matrix.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ImageAttributes {
    pub keyed: u32,
    pub low: Argb,
    pub high: Argb,
    pub adjusted: u32,
    pub matrix: [[f32; 5]; 5],
    /// The `WrapMode` of a texture made with it.
    pub wrap: u32,
}

impl Object for ImageAttributes {
    const TAG: u32 = 0x4750_470B;
}

/// A matrix: m11, m12, m21, m22, dx, dy.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct MatrixObject {
    pub m: [f32; 6],
}

impl Object for MatrixObject {
    const TAG: u32 = 0x4750_4709;
}

/// A region, held by GDI in whole units (D1623).
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub rgn: HRgn,
}

impl Object for Region {
    const TAG: u32 = 0x4750_470A;
}

/// A string format; `generic` 1 for GDI+'s generic ones, which are never freed.
/// `tight` is 1 for those made from the typographic one: their lines have no
/// margins (Learn, `StringFormat::GenericTypographic`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub flags: u32,
    pub align: u32,
    pub line_align: u32,
    pub trimming: u32,
    pub generic: u32,
    pub hotkey: u32,
    pub tight: u32,
    pub language: u32,
}

impl Object for Format {
    const TAG: u32 = 0x4750_4706;
}

impl Format {
    /// GDI+'s generic default format (Learn, `StringFormat::GenericDefault`):
    /// no flags, Near and Near, trimming Character.
    pub const GENERIC: Format =
        Format { flags: 0, align: 0, line_align: 0, trimming: 1, generic: 1, hotkey: 0, tight: 0, language: 0 };
    /// The generic typographic one: NoFitBlackBox, LineLimit and NoClip, no
    /// trimming.
    pub const TYPOGRAPHIC: Format = Format { flags: 0x6004, trimming: 0, tight: 1, ..Format::GENERIC };
}
