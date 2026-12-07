//! GDI+'s objects (D744 §2): process-heap blocks whose first word is a tag
//! naming their kind. A GDI+ pointer is the block's address. A NULL pointer
//! or one whose tag is another kind's is `InvalidParameter` (inferred); a
//! freed object's tag is cleared first.

use core::mem::size_of;

use nt_types::abi::LogFontW;
use nt_types::window::GpTarget;

use crate::imports::HeapBlock;
use crate::ptr::{self, GuestPtr, Pod};

pub const TAG_GRAPHICS: u32 = 0x4750_4701;
pub const TAG_IMAGE: u32 = 0x4750_4702;
pub const TAG_BRUSH: u32 = 0x4750_4703;
pub const TAG_PEN: u32 = 0x4750_4704;
pub const TAG_FONT: u32 = 0x4750_4705;
pub const TAG_FORMAT: u32 = 0x4750_4706;

/// A graphics: its page unit, its resolution, its compositing quality
/// (kept, not used), and the target and state the host draws with (its
/// world transform included, D746).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Graphics {
    pub tag: u32,
    pub unit: u32,
    pub dpi: f32,
    pub quality: u32,
    pub target: GpTarget,
}

/// A bitmap: its format and size, its rows (`stride` signed, from
/// `scan0`), and the block GDI+ allocated for them (0 for a caller's
/// buffer).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Image {
    pub tag: u32,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub stride: i64,
    pub scan0: u64,
    pub owned: u64,
}

/// A solid fill.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub tag: u32,
    pub argb: u32,
}

/// A pen: its colour, width and unit (a `Unit` value).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub tag: u32,
    pub argb: u32,
    pub width: f32,
    pub unit: u32,
}

/// A font: the LOGFONTW it was made from.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Font {
    pub tag: u32,
    pub _pad: u32,
    pub logfont: LogFontW,
}

/// A string format; `generic` 1 for GDI+'s generic default, which is never
/// freed.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Format {
    pub tag: u32,
    pub flags: u32,
    pub align: u32,
    pub line_align: u32,
    pub trimming: u32,
    pub generic: u32,
}

const _: () = {
    assert!(size_of::<Graphics>() == 96);
    assert!(size_of::<Image>() == 40);
    assert!(size_of::<Brush>() == 8);
    assert!(size_of::<Pen>() == 16);
    assert!(size_of::<Font>() == 100);
    assert!(size_of::<Format>() == 24);
};

/// A new object holding `v`; `None` without memory.
pub fn create<T: Pod>(v: T) -> Option<u64> {
    let b = HeapBlock::new(size_of::<T>() as u64)?;
    GuestPtr::<T>::new(b.addr()).write(v);
    Some(b.into_raw())
}

/// The object at `p` if it is of kind `tag`.
pub fn get<T: Pod>(p: u64, tag: u32) -> Option<GuestPtr<T>> {
    (p != 0 && ptr::read_u32(p) == tag).then(|| GuestPtr::new(p))
}

/// Free the object at `p` (its tag cleared first).
pub fn destroy(p: u64) {
    ptr::write_u32(p, 0);
    drop(HeapBlock::from_raw(p));
}
