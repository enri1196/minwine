//! Brushes (D744, D1623): a solid fill, and a texture, which is an image of
//! its own laid over the world.

use guest_common::field;
use nt_types::abi::GpRect;

use crate::bridge::Paint;
use crate::image::{new_at, part_of};
use crate::matrix::{IDENTITY, Matrix, multiplied};
use crate::objects::{Argb, Brush, Image, ImageAttributes, MatrixObject, Texture};
use crate::ptr::GuestPtr;
use crate::status::Status;
use crate::{Gp, need_start, up_to};

/// `BrushType` (Learn).
const SOLID: u32 = 0;
const TEXTURE: u32 = 2;

impl Gp<Brush> {
    /// What the host paints with.
    pub(crate) fn paint(self) -> Result<Paint, Status> {
        let brush = self.get()?.read();
        if brush.image.is_null() {
            return Ok(brush.colour.into());
        }
        Ok(Paint::of_texture(brush.image.get()?.read().bits(), brush.texture))
    }

    /// The brush, if it is a solid fill. Another is `InvalidParameter`
    /// (inferred), as an object of another kind is.
    fn solid(self) -> Result<GuestPtr<Brush>, Status> {
        let brush = self.get()?;
        if brush.read().image.is_null() { Ok(brush) } else { Err(Status::InvalidParameter) }
    }

    /// The brush, if it is a texture.
    fn texture(self) -> Result<GuestPtr<Brush>, Status> {
        let brush = self.get()?;
        if brush.read().image.is_null() { Err(Status::InvalidParameter) } else { Ok(brush) }
    }

    fn lay(self, change: impl FnOnce(Texture) -> Result<Texture, Status>) -> Result<(), Status> {
        let at = field!(self.texture()?, Brush.texture);
        at.write(change(at.read())?);
        Ok(())
    }

    fn transform(self, m: [f32; 6], order: u32) -> Result<(), Status> {
        self.lay(|t| Ok(Texture { matrix: multiplied(Matrix::of(t.matrix), m, order)?, ..t }))
    }
}

/// A new brush at `out` that has `image`, which goes with it.
fn textured(image: Gp<Image>, texture: Texture, out: GuestPtr<Gp<Brush>>) -> Result<(), Status> {
    let made = new_at(out, Brush { image, texture, ..Brush::solid(Argb(0)) });
    if made.is_err() {
        crate::GdipDisposeImage(image);
    }
    made
}

/// A texture of the part `area` of `image`, all of it for `None`, in the
/// colours of `attributes`.
fn texture_of(
    image: Gp<Image>,
    wrap: u32,
    attributes: Gp<ImageAttributes>,
    area: Option<GpRect>,
    out: GuestPtr<Gp<Brush>>,
) -> Result<(), Status> {
    let from = image.get()?.read();
    if out.is_null() {
        return Err(Status::InvalidParameter);
    }
    need_start()?;
    let mut wrap = up_to(4, wrap)?;
    let mut own = part_of(&from, area.unwrap_or(from.whole()), from.format)?;
    if !attributes.is_null() {
        let changed = attributes.applied(&own.get()?.read());
        crate::GdipDisposeImage(own);
        own = changed?;
        wrap = attributes.get()?.read().wrap;
    }
    textured(own, Texture { matrix: IDENTITY, wrap }, out)
}

/// Whole pixels of an area; GDI+ takes no part of one (inferred).
fn whole(x: f32, y: f32, width: f32, height: f32) -> GpRect {
    GpRect { x: x as i32, y: y as i32, width: width as i32, height: height as i32 }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateSolidFill(colour: Argb, brush: GuestPtr<Gp<Brush>>) -> Status {
    Status::of(|| {
        if brush.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        new_at(brush, Brush::solid(colour))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetSolidFillColor(brush: Gp<Brush>, colour: Argb) -> Status {
    Status::of(|| {
        field!(brush.solid()?, Brush.colour).write(colour);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetSolidFillColor(brush: Gp<Brush>, colour: GuestPtr<Argb>) -> Status {
    Status::of(|| {
        let brush = brush.solid()?;
        if colour.is_null() {
            return Err(Status::InvalidParameter);
        }
        colour.write(brush.read().colour);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetBrushType(brush: Gp<Brush>, kind: GuestPtr<u32>) -> Status {
    Status::of(|| {
        let brush = brush.get()?.read();
        if kind.is_null() {
            return Err(Status::InvalidParameter);
        }
        kind.write(if brush.image.is_null() { SOLID } else { TEXTURE });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneBrush(brush: Gp<Brush>, copy: GuestPtr<Gp<Brush>>) -> Status {
    Status::of(|| {
        let brush = brush.get()?.read();
        if copy.is_null() {
            return Err(Status::InvalidParameter);
        }
        if brush.image.is_null() {
            return new_at(copy, brush);
        }
        let image = brush.image.get()?.read();
        textured(part_of(&image, image.whole(), image.format)?, brush.texture, copy)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteBrush(brush: Gp<Brush>) -> Status {
    Status::of(|| {
        let image = brush.get()?.read().image;
        if !image.is_null() {
            crate::GdipDisposeImage(image);
        }
        brush.destroy();
        Ok(())
    })
}

// ------------------------------------------------------------ textures

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateTexture(image: Gp<Image>, wrap: u32, texture: GuestPtr<Gp<Brush>>) -> Status {
    Status::of(|| texture_of(image, wrap, Gp::from_block(GuestPtr::null()), None, texture))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateTexture2(
    image: Gp<Image>,
    wrap: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    texture: GuestPtr<Gp<Brush>>,
) -> Status {
    Status::of(|| texture_of(image, wrap, Gp::from_block(GuestPtr::null()), Some(whole(x, y, width, height)), texture))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateTexture2I(
    image: Gp<Image>,
    wrap: u32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    texture: GuestPtr<Gp<Brush>>,
) -> Status {
    let area = GpRect { x, y, width, height };
    Status::of(|| texture_of(image, wrap, Gp::from_block(GuestPtr::null()), Some(area), texture))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateTextureIA(
    image: Gp<Image>,
    attributes: Gp<ImageAttributes>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    texture: GuestPtr<Gp<Brush>>,
) -> Status {
    Status::of(|| texture_of(image, 0, attributes, Some(whole(x, y, width, height)), texture))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateTextureIAI(
    image: Gp<Image>,
    attributes: Gp<ImageAttributes>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    texture: GuestPtr<Gp<Brush>>,
) -> Status {
    Status::of(|| texture_of(image, 0, attributes, Some(GpRect { x, y, width, height }), texture))
}

/// A copy of the texture's image, which the program disposes of.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetTextureImage(brush: Gp<Brush>, image: GuestPtr<Gp<Image>>) -> Status {
    Status::of(|| {
        let own = brush.texture()?.read().image.get()?.read();
        if image.is_null() {
            return Err(Status::InvalidParameter);
        }
        image.write(part_of(&own, own.whole(), own.format)?);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetTextureWrapMode(brush: Gp<Brush>, wrap: GuestPtr<u32>) -> Status {
    Status::of(|| {
        let brush = brush.texture()?.read();
        if wrap.is_null() {
            return Err(Status::InvalidParameter);
        }
        wrap.write(brush.texture.wrap);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetTextureWrapMode(brush: Gp<Brush>, wrap: u32) -> Status {
    Status::of(|| brush.lay(|t| Ok(Texture { wrap: up_to(4, wrap)?, ..t })))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetTextureTransform(brush: Gp<Brush>, matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| {
        let m = brush.texture()?.read().texture.matrix;
        matrix.get()?.write(MatrixObject { m });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetTextureTransform(brush: Gp<Brush>, matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| {
        let matrix = Matrix::of(matrix.get()?.read().m).elements()?;
        brush.lay(|t| Ok(Texture { matrix, ..t }))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipResetTextureTransform(brush: Gp<Brush>) -> Status {
    Status::of(|| brush.lay(|t| Ok(Texture { matrix: IDENTITY, ..t })))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipMultiplyTextureTransform(brush: Gp<Brush>, matrix: Gp<MatrixObject>, order: u32) -> Status {
    Status::of(|| brush.transform(matrix.get()?.read().m, order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateTextureTransform(brush: Gp<Brush>, dx: f32, dy: f32, order: u32) -> Status {
    Status::of(|| brush.transform([1.0, 0.0, 0.0, 1.0, dx, dy], order))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipScaleTextureTransform(brush: Gp<Brush>, sx: f32, sy: f32, order: u32) -> Status {
    Status::of(|| brush.transform([sx, 0.0, 0.0, sy, 0.0, 0.0], order))
}
