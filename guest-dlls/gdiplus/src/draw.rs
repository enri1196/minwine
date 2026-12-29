//! Tier B's drawing (D744 §4) and D746's: rectangles, ellipses, lines, pen
//! rectangles and strings, sent to the host with the graphics' `GpTarget`
//! (its DC or bitmap and its state, its world transform included).
//! The pixels are `crates/gdiplus`'s.

use guest_common::field;
use nt_types::abi::{LogFontW, Point, PointF, RectF};
use nt_types::window::{GpString, GpTarget};

use crate::bridge::{self, Path, Shape, Width};
use crate::imports::HeapBlock;
use crate::objects::{Argb, Brush, Font, Format, Gp, Graphics, Pen, Unit};
use crate::ptr::{self, GuestPtr};
use crate::status::Status;

/// A rectangle of whole world units.
fn rect(x: i32, y: i32, width: i32, height: i32) -> RectF {
    RectF { x: x as f32, y: y as f32, width: width as f32, height: height as f32 }
}

impl Gp<Graphics> {
    fn fill(self, brush: Gp<Brush>, shape: Shape, area: RectF) -> Result<(), Status> {
        let target = self.target()?;
        let paint = brush.paint()?;
        if area.width <= 0.0 || area.height <= 0.0 {
            return Ok(());
        }
        bridge::fill(target, shape, paint, area)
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
        bridge::stroke(self.target()?, path, pen.colour, width)
    }

    /// Draw a rectangle's outline.
    fn outline(self, pen: Gp<Pen>, r: RectF) -> Result<(), Status> {
        if r.width < 0.0 || r.height < 0.0 {
            // Nothing to draw, but the objects are looked at first.
            return self.target().and(pen.get().map(drop));
        }
        self.stroke(pen, Path::Frame(r))
    }
}

/// All of the bitmap or the device context, within the clip, whatever the
/// transforms: its pixels become `colour`.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGraphicsClear(graphics: Gp<Graphics>, colour: Argb) -> Status {
    Status::of(|| {
        let mut all = GpTarget {
            // SourceCopy, and no anti-aliasing.
            compositing: 1,
            smoothing: 0,
            pixel_offset: 0,
            scale: 1.0,
            m11: 1.0,
            m12: 0.0,
            m21: 0.0,
            m22: 1.0,
            dx: 0.0,
            dy: 0.0,
            ..graphics.target()?.read()
        };
        const FAR: f32 = 4_194_304.0;
        let area = RectF { x: -FAR, y: -FAR, width: 2.0 * FAR, height: 2.0 * FAR };
        bridge::fill(GuestPtr::of(&mut all), Shape::Rectangle, colour.into(), area)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillRectangle(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Status {
    Status::of(|| graphics.fill(brush, Shape::Rectangle, RectF { x, y, width, height }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillEllipse(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Status {
    Status::of(|| graphics.fill(brush, Shape::Ellipse, RectF { x, y, width, height }))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawLine(
    graphics: Gp<Graphics>,
    pen: Gp<Pen>,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
) -> Status {
    Status::of(|| graphics.stroke(pen, Path::Line((x1, y1), (x2, y2))))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawRectangle(
    graphics: Gp<Graphics>,
    pen: Gp<Pen>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Status {
    Status::of(|| graphics.outline(pen, RectF { x, y, width, height }))
}

// ------------------------------------------------------------ polygons

/// The most points of a polygon.
const MOST_POINTS: i32 = 1 << 20;

/// `FillMode` (Learn).
const ALTERNATE: u32 = 0;
const WINDING: u32 = 1;

impl Gp<Graphics> {
    /// Fill the polygon through `count` points. One of fewer than three has
    /// nothing inside (inferred).
    fn polygon(self, brush: Gp<Brush>, points: GuestPtr<PointF>, count: i32, mode: u32) -> Result<(), Status> {
        let target = self.target()?;
        let paint = brush.paint()?;
        if points.is_null() || !(1..=MOST_POINTS).contains(&count) || mode > WINDING {
            return Err(Status::InvalidParameter);
        }
        if count < 3 {
            return Ok(());
        }
        bridge::polygon(target, paint, points, count as u32, mode == WINDING)
    }

    /// As [`polygon`](Self::polygon), through points of whole units.
    fn polygon_i(self, brush: Gp<Brush>, points: GuestPtr<Point>, count: i32, mode: u32) -> Result<(), Status> {
        if points.is_null() || !(1..=MOST_POINTS).contains(&count) {
            return self.polygon(brush, GuestPtr::null(), count, mode);
        }
        let block = HeapBlock::new(8 * count as u64).ok_or(Status::OutOfMemory)?;
        for i in 0..count as usize {
            let p = points.add(i).read();
            block.ptr::<PointF>().add(i).write(PointF { x: p.x as f32, y: p.y as f32 });
        }
        self.polygon(brush, block.ptr(), count, mode)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillPolygon(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    points: GuestPtr<PointF>,
    count: i32,
    mode: u32,
) -> Status {
    Status::of(|| graphics.polygon(brush, points, count, mode))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillPolygonI(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    points: GuestPtr<Point>,
    count: i32,
    mode: u32,
) -> Status {
    Status::of(|| graphics.polygon_i(brush, points, count, mode))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillPolygon2(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    points: GuestPtr<PointF>,
    count: i32,
) -> Status {
    Status::of(|| graphics.polygon(brush, points, count, ALTERNATE))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillPolygon2I(
    graphics: Gp<Graphics>,
    brush: Gp<Brush>,
    points: GuestPtr<Point>,
    count: i32,
) -> Status {
    Status::of(|| graphics.polygon_i(brush, points, count, ALTERNATE))
}

// ------------------------------------------------------------ whole units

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
    Status::of(|| graphics.outline(pen, rect(x, y, width, height)))
}

/// A string of the program's, in its font and format, for the host.
struct Text {
    string: GpString,
    /// What `string` points to.
    logfont: LogFontW,
}

impl Text {
    fn new(
        graphics: Gp<Graphics>,
        string: GuestPtr<u16>,
        length: i32,
        font: Gp<Font>,
        layout: GuestPtr<RectF>,
        format: Gp<Format>,
        colour: Argb,
    ) -> Result<Text, Status> {
        graphics.target()?;
        let font = font.get()?.read();
        if string.is_null() || layout.is_null() || length < -1 {
            return Err(Status::InvalidParameter);
        }
        // A NULL format is the generic default's settings (inferred).
        let format = if format.is_null() { Format::GENERIC } else { format.get()?.read() };
        // -1 is a string that ends with a NUL.
        let length = u64::try_from(length).unwrap_or_else(|_| ptr::wide_str(string).len() as u64);
        let area = layout.read();
        // A font of world units grows with the page's; another has its pixels.
        let in_pixels = u32::from(font.unit != Unit::WORLD);
        let string = GpString {
            text: bridge::slot(string),
            length,
            logfont: 0,
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
            flags: format.flags,
            align: format.align,
            line_align: format.line_align,
            trimming: format.trimming,
            argb: colour.0,
            options: format.tight | format.hotkey << 1 | in_pixels << 3,
        };
        Ok(Text { string, logfont: font.drawn(field!(graphics.get()?, Graphics.dpi).read()) })
    }

    /// The string with the address of its font.
    fn whole(&mut self) -> &mut GpString {
        self.string.logfont = ptr::addr_of(&mut self.logfont);
        &mut self.string
    }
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
        let paint = brush.paint()?;
        let mut text = Text::new(graphics, string, length, font, layout, format, paint.colour())?;
        bridge::string(target, text.whole(), paint)
    })
}

/// The bounds of a string in `layout`, how many of its units there is room for
/// and in how many lines.
#[unsafe(no_mangle)]
pub extern "system" fn GdipMeasureString(
    graphics: Gp<Graphics>,
    string: GuestPtr<u16>,
    length: i32,
    font: Gp<Font>,
    layout: GuestPtr<RectF>,
    format: Gp<Format>,
    bounds: GuestPtr<RectF>,
    fitted: GuestPtr<i32>,
    lines: GuestPtr<i32>,
) -> Status {
    Status::of(|| {
        let target = graphics.target()?;
        let mut text = Text::new(graphics, string, length, font, layout, format, Argb(0))?;
        if bounds.is_null() {
            return Err(Status::InvalidParameter);
        }
        let m = bridge::measure(target, text.whole())?;
        bounds.write(RectF { x: m.x, y: m.y, width: m.width, height: m.height });
        if !fitted.is_null() {
            fitted.write(m.units as i32);
        }
        if !lines.is_null() {
            lines.write(m.lines as i32);
        }
        Ok(())
    })
}
