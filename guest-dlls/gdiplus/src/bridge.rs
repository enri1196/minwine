//! The host's drawing (`crates/gdiplus`), through the GDI bridge's `GP_*`
//! selectors: each function here is one of them, and the only place where its
//! arguments become the bridge's 64-bit slots.

use nt_types::abi::{PointF, RectF};
use nt_types::window::{self as op, GpBits, GpFamily, GpMeasure, GpPicture, GpString, GpTarget, gdi_dc as sel};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports::HeapBlock;
use crate::objects::{Argb, Image, Texture};
use crate::ptr::{self, GuestPtr, Pod};
use crate::status::Status;

/// One call: the value, or the status that the host's error stands for.
fn call(args: &[u64]) -> Result<u64, Status> {
    let mut request = op::WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::GDI_DC), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    match result.error {
        _ if status != NtStatus::SUCCESS => Err(Status::InvalidParameter),
        0 => Ok(result.value),
        error => Err(Status::from_win32(error)),
    }
}

/// An address in a slot, or in a structure that the host reads.
pub(crate) fn slot<T: Pod>(at: GuestPtr<T>) -> u64 {
    at.addr() // raw-address: the bridge's slots are 64-bit numbers
}

/// A float in a slot.
fn float(v: f32) -> u64 {
    u64::from(v.to_bits())
}

/// What a brush paints with: a colour, or a texture.
pub(crate) struct Paint {
    colour: Argb,
    texture: Option<(GpBits, Texture)>,
}

impl From<Argb> for Paint {
    fn from(colour: Argb) -> Paint {
        Paint { colour, texture: None }
    }
}

impl Paint {
    pub(crate) fn of_texture(bits: GpBits, texture: Texture) -> Paint {
        Paint { colour: Argb(0), texture: Some((bits, texture)) }
    }

    /// The colour, for a pen or a string that has it apart.
    pub(crate) fn colour(&self) -> Argb {
        self.colour
    }

    /// The call with `args`, and the texture in its last slots.
    fn call(&mut self, args: &[u64]) -> Result<(), Status> {
        let mut all = [0; 12];
        all[..args.len()].copy_from_slice(args);
        if let Some((bits, texture)) = &mut self.texture {
            all[9..].copy_from_slice(&[ptr::addr_of(bits), ptr::addr_of(&mut texture.matrix), texture.wrap.into()]);
        }
        call(&all).map(drop)
    }
}

/// A shape that is filled.
#[derive(Clone, Copy)]
pub(crate) enum Shape {
    Rectangle,
    Ellipse,
}

/// Fill the shape that `area` bounds, in world units.
pub(crate) fn fill(target: GuestPtr<GpTarget>, shape: Shape, mut paint: Paint, area: RectF) -> Result<(), Status> {
    let selector = match shape {
        Shape::Rectangle => sel::GP_FILL,
        Shape::Ellipse => sel::GP_ELLIPSE,
    };
    paint.call(&[
        selector,
        slot(target),
        u64::from(paint.colour.0),
        float(area.x),
        float(area.y),
        float(area.width),
        float(area.height),
    ])
}

/// What a pen draws along, in world units.
#[derive(Clone, Copy)]
pub(crate) enum Path {
    /// From the first point to the second.
    Line((f32, f32), (f32, f32)),
    /// A rectangle's outline.
    Frame(RectF),
}

/// A pen's width (D746): in world units, transformed with what it draws, or in
/// device pixels.
#[derive(Clone, Copy)]
pub(crate) enum Width {
    World(f32),
    Device(f32),
}

/// Draw along `path`.
pub(crate) fn stroke(target: GuestPtr<GpTarget>, path: Path, colour: Argb, width: Width) -> Result<(), Status> {
    let (selector, place) = match path {
        Path::Line((x1, y1), (x2, y2)) => (sel::GP_LINE, [x1, y1, x2, y2]),
        Path::Frame(r) => (sel::GP_FRAME, [r.x, r.y, r.width, r.height]),
    };
    let (width, world) = match width {
        Width::World(w) => (w, 1),
        Width::Device(w) => (w, 0),
    };
    let [a, b, c, d] = place.map(float);
    call(&[selector, slot(target), u64::from(colour.0), float(width), a, b, c, d, world]).map(drop)
}

/// Draw a string.
pub(crate) fn string(target: GuestPtr<GpTarget>, string: &mut GpString, mut paint: Paint) -> Result<(), Status> {
    paint.call(&[sel::GP_STRING, slot(target), ptr::addr_of(string)])
}

/// Encode `image` as PNG into `out`, a block of `capacity` bytes, if it fits:
/// its length.
pub(crate) fn png(image: &Image, out: &HeapBlock, capacity: u64) -> Result<u64, Status> {
    call(&[
        sel::GP_PNG,
        slot(image.rows),
        image.stride as u64,
        u64::from(image.width),
        u64::from(image.height),
        u64::from(image.format.0),
        slot(out.ptr::<u8>()),
        capacity,
    ])
}

/// Fill the polygon through `count` points by the winding or the alternate
/// rule.
pub(crate) fn polygon(
    target: GuestPtr<GpTarget>,
    mut paint: Paint,
    points: GuestPtr<PointF>,
    count: u32,
    winding: bool,
) -> Result<(), Status> {
    let args = [sel::GP_POLYGON, slot(target), paint.colour.0.into(), slot(points), count.into(), u64::from(winding)];
    paint.call(&args)
}

/// The room that a string takes.
pub(crate) fn measure(target: GuestPtr<GpTarget>, string: &mut GpString) -> Result<GpMeasure, Status> {
    let mut out = GpMeasure::default();
    call(&[sel::GP_MEASURE, slot(target), ptr::addr_of(string), ptr::addr_of(&mut out)])?;
    Ok(out)
}

/// The font family of a name, `units` long.
pub(crate) fn family(name: GuestPtr<u16>, units: usize) -> Result<Option<GpFamily>, Status> {
    let mut out = GpFamily::default();
    let found = call(&[sel::GP_FAMILY, slot(name), units as u64, ptr::addr_of(&mut out)])?;
    Ok((found != 0).then_some(out))
}

/// Add a font file for the process alone: how many families it has, whose
/// names go to `names`, at most `room` of them.
pub(crate) fn add_font(file: GuestPtr<u8>, len: u64, names: GuestPtr<[u16; 32]>, room: u32) -> Result<u32, Status> {
    call(&[sel::GP_ADD_FONT, slot(file), len, slot(names), room.into()]).map(|n| n as u32)
}

/// Decode a picture file, which the host holds until [`take`].
pub(crate) fn decode(file: GuestPtr<u8>, len: u64) -> Result<GpPicture, Status> {
    let mut out = GpPicture::default();
    call(&[sel::GP_DECODE, slot(file), len, ptr::addr_of(&mut out)])?;
    Ok(out)
}

/// The rows and colours of a decoded picture; without `rows` it is dropped.
pub(crate) fn take(token: u64, rows: GuestPtr<u8>, stride: i64, palette: GuestPtr<u32>) -> Result<(), Status> {
    call(&[sel::GP_TAKE, token, slot(rows), stride as u64, slot(palette)]).map(drop)
}

/// Copy pixels into another format.
pub(crate) fn convert(mut from: GpBits, mut to: GpBits) -> Result<(), Status> {
    call(&[sel::GP_CONVERT, ptr::addr_of(&mut from), ptr::addr_of(&mut to)]).map(drop)
}

/// Draw the part `source` of `image` into `to`.
pub(crate) fn image(target: GuestPtr<GpTarget>, mut image: GpBits, source: RectF, to: RectF) -> Result<(), Status> {
    let mut rects = [source, to];
    call(&[sel::GP_IMAGE, slot(target), ptr::addr_of(&mut image), ptr::addr_of(&mut rects)]).map(drop)
}
