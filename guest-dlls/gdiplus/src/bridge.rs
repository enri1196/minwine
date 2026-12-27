//! The host's drawing (`crates/gdiplus`), through the GDI bridge's `GP_*`
//! selectors: each function here is one of them, and the only place where its
//! arguments become the bridge's 64-bit slots.

use nt_types::abi::RectF;
use nt_types::window::{self as op, GpString, GpTarget, gdi_dc as sel};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports::HeapBlock;
use crate::objects::{Argb, Image};
use crate::ptr::{self, GuestPtr};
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

/// A float in a slot.
fn float(v: f32) -> u64 {
    u64::from(v.to_bits())
}

/// A shape that is filled.
#[derive(Clone, Copy)]
pub(crate) enum Shape {
    Rectangle,
    Ellipse,
}

/// Fill the shape that `area` bounds, in world units.
pub(crate) fn fill(target: GuestPtr<GpTarget>, shape: Shape, colour: Argb, area: RectF) -> Result<(), Status> {
    let selector = match shape {
        Shape::Rectangle => sel::GP_FILL,
        Shape::Ellipse => sel::GP_ELLIPSE,
    };
    call(&[
        selector,
        target.addr(),
        u64::from(colour.0),
        float(area.x),
        float(area.y),
        float(area.width),
        float(area.height),
    ])
    .map(drop)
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
    call(&[selector, target.addr(), u64::from(colour.0), float(width), a, b, c, d, world]).map(drop)
}

/// Draw a string.
pub(crate) fn string(target: GuestPtr<GpTarget>, string: &mut GpString) -> Result<(), Status> {
    call(&[sel::GP_STRING, target.addr(), ptr::addr_of(string)]).map(drop)
}

/// Encode `image` as PNG into `out`, a block of `capacity` bytes, if it fits:
/// its length.
pub(crate) fn png(image: &Image, out: &HeapBlock, capacity: u64) -> Result<u64, Status> {
    call(&[
        sel::GP_PNG,
        image.rows.addr(),
        image.stride as u64,
        u64::from(image.width),
        u64::from(image.height),
        u64::from(image.format.0),
        out.addr(),
        capacity,
    ])
}
