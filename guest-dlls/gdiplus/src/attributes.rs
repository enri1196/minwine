//! `ImageAttributes` (Learn), what changes an image's colours while it is
//! drawn (D1623): colour keys and a colour matrix, for bitmaps. The colours are
//! changed on a copy of the pixels, which the host then draws.

use nt_types::abi::GpRect;

use crate::image::{new_at, part_of};
use crate::objects::{Argb, Image, ImageAttributes, PixelFormat};
use crate::ptr::GuestPtr;
use crate::status::Status;
use crate::{Gp, LIMIT_WRAP, limit, need_start, up_to};

/// `ColorAdjustType` (Learn): what a setting is for. Here only those for every
/// kind and for bitmaps are kept: nothing else is drawn with attributes.
const DEFAULT: u32 = 0;
const BITMAP: u32 = 1;
const ANY: u32 = 6;

impl ImageAttributes {
    const NONE: ImageAttributes =
        ImageAttributes { keyed: 0, low: Argb(0), high: Argb(0), adjusted: 0, matrix: [[0.0; 5]; 5], wrap: 0 };

    /// `argb` as it is drawn: a colour within the keys, each of its parts, is
    /// clear.
    fn colour(&self, argb: u32) -> u32 {
        let argb = if self.adjusted != 0 { self.through_matrix(argb) } else { argb };
        let parts = |c: u32| [c >> 16 & 0xFF, c >> 8 & 0xFF, c & 0xFF];
        let within = parts(argb).into_iter().zip(parts(self.low.0)).zip(parts(self.high.0));
        if self.keyed != 0 && within.into_iter().all(|((v, low), high)| (low..=high).contains(&v)) {
            return 0;
        }
        argb
    }

    /// The row (red, green, blue, alpha, 1) times the matrix.
    fn through_matrix(&self, argb: u32) -> u32 {
        let part = |at: u32| (argb >> at & 0xFF) as f32 / 255.0;
        let row = [part(16), part(8), part(0), part(24), 1.0];
        let [red, green, blue, alpha] = [0, 1, 2, 3].map(|column| {
            let v: f32 = row.iter().zip(&self.matrix).map(|(v, r)| v * r[column]).sum();
            (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
        });
        alpha << 24 | red << 16 | green << 8 | blue
    }
}

impl Gp<ImageAttributes> {
    /// A copy of `image` in the colours that it is drawn in.
    pub(crate) fn applied(self, image: &Image) -> Result<Gp<Image>, Status> {
        let attributes = self.get()?.read();
        let area = GpRect { x: 0, y: 0, width: image.width as i32, height: image.height as i32 };
        let new = part_of(image, area, PixelFormat::ARGB32)?;
        let pixels = new.get()?.read().rows.cast::<u32>();
        for i in 0..image.width as usize * image.height as usize {
            let at = pixels.add(i);
            at.write(attributes.colour(at.read()));
        }
        Ok(new)
    }

    fn change(self, kind: u32, change: impl FnOnce(&mut ImageAttributes)) -> Result<(), Status> {
        let at = self.get()?;
        up_to(ANY, kind)?;
        if kind == DEFAULT || kind == BITMAP {
            let mut attributes = at.read();
            change(&mut attributes);
            at.write(attributes);
        }
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateImageAttributes(attributes: GuestPtr<Gp<ImageAttributes>>) -> Status {
    Status::of(|| {
        if attributes.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        attributes.write(Gp::create(ImageAttributes::NONE)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneImageAttributes(
    attributes: Gp<ImageAttributes>,
    copy: GuestPtr<Gp<ImageAttributes>>,
) -> Status {
    Status::of(|| {
        let attributes = attributes.get()?.read();
        new_at(copy, attributes)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDisposeImageAttributes(attributes: Gp<ImageAttributes>) -> Status {
    Status::of(|| attributes.get().map(|_| attributes.destroy()))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetImageAttributesColorKeys(
    attributes: Gp<ImageAttributes>,
    kind: u32,
    enable: i32,
    low: Argb,
    high: Argb,
) -> Status {
    Status::of(|| attributes.change(kind, |a| (a.keyed, a.low, a.high) = (u32::from(enable != 0), low, high)))
}

/// `flags` are a `ColorMatrixFlags`: whether grays are left alone (1) or have
/// `gray` (2), which are not there.
#[unsafe(no_mangle)]
pub extern "system" fn GdipSetImageAttributesColorMatrix(
    attributes: Gp<ImageAttributes>,
    kind: u32,
    enable: i32,
    matrix: GuestPtr<[[f32; 5]; 5]>,
    _gray: GuestPtr<[[f32; 5]; 5]>,
    flags: u32,
) -> Status {
    Status::of(|| {
        attributes.get()?;
        if enable != 0 && matrix.is_null() {
            return Err(Status::InvalidParameter);
        }
        if up_to(2, flags)? != 0 && enable != 0 {
            limit(
                crate::LIMIT_GRAYS,
                b"limit gdiplus-gray-matrix: a color matrix with its own rule for grays is not there (D1623)",
            );
            return Err(Status::NotImplemented);
        }
        attributes.change(kind, |a| {
            a.adjusted = u32::from(enable != 0);
            if enable != 0 {
                a.matrix = matrix.read();
            }
        })
    })
}

/// `wrap` is a `WrapMode`, what is outside the image. Here it is the image's
/// edge, whatever the mode, which shows only when the source is larger than
/// the image. A texture made with the attributes is tiled as it says.
#[unsafe(no_mangle)]
pub extern "system" fn GdipSetImageAttributesWrapMode(
    attributes: Gp<ImageAttributes>,
    wrap: u32,
    _colour: Argb,
    _clamp: i32,
) -> Status {
    Status::of(|| {
        let at = attributes.get()?;
        guest_common::field!(at, ImageAttributes.wrap).write(up_to(4, wrap)?);
        if wrap == 0 {
            limit(LIMIT_WRAP, b"limit gdiplus-wrap-modes: an image drawn from outside its edges is not tiled (D1623)");
        }
        Ok(())
    })
}
