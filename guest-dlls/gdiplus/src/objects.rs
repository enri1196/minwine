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
use nt_types::window::GpTarget;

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
        let new = GuestPtr::<Block<T>>::new(block.into_raw());
        new.write(Block { tag: T::TAG, object });
        Ok(Gp(new))
    }

    /// Free the object, which [`get`](Self::get) found.
    pub fn destroy(self) {
        field!(self.0, Block<T>.tag).write(0);
        drop(HeapBlock::from_raw(self.0.addr()));
    }
}

/// A colour: alpha, red, green and blue, from the top byte down.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argb(pub(crate) u32);

/// `Unit` (Learn).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit(u32);

impl Unit {
    pub const WORLD: Unit = Unit(0);
    pub const DISPLAY: Unit = Unit(1);
    const PIXEL: Unit = Unit(2);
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
    const RGB24: PixelFormat = PixelFormat(0x0002_1808);
    pub const RGB32: PixelFormat = PixelFormat(0x0002_2009);
    const ARGB32: PixelFormat = PixelFormat(0x0026_200A);
    const PARGB32: PixelFormat = PixelFormat(0x000E_200B);

    /// The bytes per pixel, of the formats minwine's bitmaps take (D744).
    pub fn bytes(self) -> Option<u32> {
        match self {
            PixelFormat::RGB24 => Some(3),
            PixelFormat::RGB32 | PixelFormat::ARGB32 | PixelFormat::PARGB32 => Some(4),
            _ => None,
        }
    }
}

/// A graphics: the target and state the host draws with (its world transform
/// included, D746), its resolution, and its page unit and compositing quality
/// (kept, not used).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Graphics {
    pub target: GpTarget,
    pub dpi: f32,
    pub unit: Unit,
    pub quality: u32,
}

impl Object for Graphics {
    const TAG: u32 = 0x4750_4701;
}

impl Gp<Graphics> {
    /// What the graphics draws into, and how.
    pub fn target(self) -> Result<GuestPtr<GpTarget>, Status> {
        Ok(field!(self.get()?, Graphics.target))
    }
}

/// A bitmap: its format and size, its rows (`stride` signed, from the first
/// one), and the block GDI+ allocated for them, NULL for a program's buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Image {
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub stride: i64,
    pub rows: GuestPtr<u8>,
    pub own: GuestPtr<u8>,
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
        let rows = GuestPtr::new(block.addr());
        let image = Gp::create(Image { format, width, height, stride, rows, own: rows })?;
        block.into_raw();
        Ok(image)
    }
}

/// A solid fill.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub colour: Argb,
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

/// A font: the LOGFONTW it was made from.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub logfont: LogFontW,
}

impl Object for Font {
    const TAG: u32 = 0x4750_4705;
}

/// A string format; `generic` 1 for GDI+'s generic default, which is never
/// freed.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub flags: u32,
    pub align: u32,
    pub line_align: u32,
    pub trimming: u32,
    pub generic: u32,
}

impl Object for Format {
    const TAG: u32 = 0x4750_4706;
}

impl Format {
    /// GDI+'s generic default format (Learn, `StringFormat::GenericDefault`):
    /// no flags, Near and Near, trimming Character.
    pub const GENERIC: Format = Format { flags: 0, align: 0, line_align: 0, trimming: 1, generic: 1 };
}
