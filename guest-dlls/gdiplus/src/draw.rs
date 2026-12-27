//! Tier B's drawing (D744 §4) and D746's: rectangles, ellipses, lines, pen
//! rectangles and strings, sent to the host with the graphics' `GpTarget`
//! (its DC or bitmap and its state, its world transform included).
//! The pixels are `crates/gdiplus`'s.

use guest_common::field;
use nt_types::abi::RectF;
use nt_types::window::GpString;

use crate::bridge::{self, Path, Shape, Width};
use crate::objects::{Brush, Font, Format, Gp, Graphics, Pen, Unit};
use crate::ptr::{self, GuestPtr};
use crate::status::Status;

/// A rectangle of whole world units.
fn rect(x: i32, y: i32, width: i32, height: i32) -> RectF {
    RectF { x: x as f32, y: y as f32, width: width as f32, height: height as f32 }
}

impl Gp<Graphics> {
    fn fill(self, brush: Gp<Brush>, shape: Shape, area: RectF) -> Result<(), Status> {
        let target = self.target()?;
        let colour = brush.get()?.read().colour;
        if area.width <= 0.0 || area.height <= 0.0 {
            return Ok(());
        }
        bridge::fill(target, shape, colour, area)
    }

    /// A World pen's width is in world units, transformed with the path on
    /// the host (D746); any other unit's is converted to device pixels by the
    /// graphics' resolution here (D744).
    fn stroke(self, pen: Gp<Pen>, path: Path) -> Result<(), Status> {
        let graphics = self.get()?;
        let pen = pen.get()?.read();
        let width = match pen.unit {
            Unit::WORLD => Width::World(pen.width),
            unit => Width::Device(pen.width * unit.pixels(field!(graphics, Graphics.dpi).read()).unwrap_or(1.0)),
        };
        bridge::stroke(field!(graphics, Graphics.target), path, pen.colour, width)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillRectangleI(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Status {
    Status::of(|| graphics.fill(brush, Shape::Rectangle, rect(x, y, width, height)))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillEllipseI(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Status {
    Status::of(|| graphics.fill(brush, Shape::Ellipse, rect(x, y, width, height)))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawLineI(
    graphics: Gp<Graphics>,
    pen: Gp<Pen>,
    x1: i32,
    y1: i32,
    x2: i32,
    y2: i32,
) -> Status {
    Status::of(|| graphics.stroke(pen, Path::Line((x1 as f32, y1 as f32), (x2 as f32, y2 as f32))))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawRectangleI(
    graphics: Gp<Graphics>,
    pen: Gp<Pen>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Status {
    Status::of(|| {
        if width < 0 || height < 0 {
            // Nothing to draw, but the objects are looked at first.
            return graphics.get().and(pen.get().map(drop));
        }
        graphics.stroke(pen, Path::Frame(rect(x, y, width, height)))
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawString(
    graphics: Gp<Graphics>,
    string: GuestPtr<u16>,
    length: i32,
    font: Gp<Font>,
    layout: GuestPtr<RectF>,
    format: Gp<Format>,
    brush: Gp<Brush>,
) -> Status {
    Status::of(|| {
        let target = graphics.target()?;
        let colour = brush.get()?.read().colour;
        let font = font.get()?;
        if string.is_null() || layout.is_null() || length < -1 {
            return Err(Status::InvalidParameter);
        }
        // A NULL format is the generic default's settings (inferred).
        let format = if format.is_null() { Format::GENERIC } else { format.get()?.read() };
        // -1 is a string that ends with a NUL.
        let length = u64::try_from(length).unwrap_or_else(|_| ptr::wide_str(string).len() as u64);
        let area = layout.read();
        let mut s = GpString {
            text: string.addr(),
            length,
            logfont: field!(font, Font.logfont).addr(),
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            flags: format.flags,
            align: format.align,
            line_align: format.line_align,
            trimming: format.trimming,
            argb: colour.0,
            _pad0: 0,
        };
        bridge::string(target, &mut s)
    })
}
