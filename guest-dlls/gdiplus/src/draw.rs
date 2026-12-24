//! Tier B's drawing (D744 §4) and D746's: rectangles, ellipses, lines, pen
//! rectangles and strings, sent to the host with the graphics' `GpTarget`
//! (its DC or bitmap and its state, its world transform included).
//! The pixels are `crates/gdiplus`'s.

use nt_types::Ptr;
use nt_types::abi::RectF;
use nt_types::window::{GpString, gdi_dc as sel};

use crate::objects::{self, Brush, Font, Format, Graphics, Pen};
use crate::objects::{TAG_BRUSH, TAG_FONT, TAG_FORMAT, TAG_GRAPHICS, TAG_PEN};
use crate::ptr::{self, GuestPtr};
use crate::status::*;
use crate::{bridge, status_of, unit_scale};
use guest_common::field;

/// A float in a bridge slot.
fn fl(v: f32) -> u64 {
    u64::from(v.to_bits())
}

/// The graphics' target block's address and the brush's colour.
fn target_and_colour(graphics: u64, brush: u64) -> Option<(u64, GuestPtr<Graphics>, u32)> {
    let g = objects::get::<Graphics>(graphics, TAG_GRAPHICS)?;
    let b = objects::get::<Brush>(brush, TAG_BRUSH)?;
    Some((field!(g, Graphics.target).addr(), g, field!(b, Brush.argb).read()))
}

fn send(args: &[u64]) -> u32 {
    status_of(bridge(args).1)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillRectangleI(graphics: Ptr, brush: Ptr, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    let brush = nt_types::wide(brush);
    let Some((target, _, argb)) = target_and_colour(graphics, brush) else { return INVALID_PARAMETER };
    if w <= 0 || h <= 0 {
        return OK;
    }
    send(&[sel::GP_FILL, target, u64::from(argb), fl(x as f32), fl(y as f32), fl(w as f32), fl(h as f32)])
}

/// The graphics' target block and the pen's colour, width slot and
/// `world` flag (D746): a World pen's width in world units, transformed
/// with the geometry on the host; any other unit's converted to device
/// pixels by the graphics' resolution here (D744).
fn target_and_pen(graphics: u64, pen: u64) -> Option<(u64, u32, u64, u64)> {
    let g = objects::get::<Graphics>(graphics, TAG_GRAPHICS)?;
    let p = objects::get::<Pen>(pen, TAG_PEN)?;
    let (gr, pn) = (g.read(), p.read());
    let (width, world) = match pn.unit {
        0 => (pn.width, 1),
        u => (pn.width * unit_scale(u, gr.dpi).unwrap_or(1.0), 0),
    };
    Some((field!(g, Graphics.target).addr(), pn.argb, fl(width), world))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawLineI(graphics: Ptr, pen: Ptr, x1: i32, y1: i32, x2: i32, y2: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    let pen = nt_types::wide(pen);
    let Some((target, argb, width, world)) = target_and_pen(graphics, pen) else { return INVALID_PARAMETER };
    send(&[
        sel::GP_LINE,
        target,
        u64::from(argb),
        width,
        fl(x1 as f32),
        fl(y1 as f32),
        fl(x2 as f32),
        fl(y2 as f32),
        world,
    ])
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipFillEllipseI(graphics: Ptr, brush: Ptr, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    let brush = nt_types::wide(brush);
    let Some((target, _, argb)) = target_and_colour(graphics, brush) else { return INVALID_PARAMETER };
    if w <= 0 || h <= 0 {
        return OK;
    }
    send(&[sel::GP_ELLIPSE, target, u64::from(argb), fl(x as f32), fl(y as f32), fl(w as f32), fl(h as f32)])
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawRectangleI(graphics: Ptr, pen: Ptr, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let graphics = nt_types::wide(graphics);
    let pen = nt_types::wide(pen);
    let Some((target, argb, width, world)) = target_and_pen(graphics, pen) else { return INVALID_PARAMETER };
    if w < 0 || h < 0 {
        return OK;
    }
    send(&[
        sel::GP_FRAME,
        target,
        u64::from(argb),
        width,
        fl(x as f32),
        fl(y as f32),
        fl(w as f32),
        fl(h as f32),
        world,
    ])
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDrawString(
    graphics: Ptr,
    string: Ptr,
    length: i32,
    font: Ptr,
    layout: Ptr,
    format: Ptr,
    brush: Ptr,
) -> u32 {
    let graphics = nt_types::wide(graphics);
    let string = nt_types::wide(string);
    let font = nt_types::wide(font);
    let layout = nt_types::wide(layout);
    let format = nt_types::wide(format);
    let brush = nt_types::wide(brush);
    let Some((target, _, argb)) = target_and_colour(graphics, brush) else { return INVALID_PARAMETER };
    let Some(f) = objects::get::<Font>(font, TAG_FONT) else { return INVALID_PARAMETER };
    if string == 0 || layout == 0 || length < -1 {
        return INVALID_PARAMETER;
    }
    // A NULL format is the generic default's settings (inferred).
    let fmt = if format == 0 {
        Format { tag: TAG_FORMAT, flags: 0, align: 0, line_align: 0, trimming: 1, generic: 1 }
    } else {
        match objects::get::<Format>(format, TAG_FORMAT) {
            Some(p) => p.read(),
            None => return INVALID_PARAMETER,
        }
    };
    let n = if length == -1 { ptr::wcslen(string) as u64 } else { length as u64 };
    let r: RectF = GuestPtr::new(layout).read();
    let mut s = GpString {
        text: string,
        length: n,
        logfont: field!(f, Font.logfont).addr(),
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
        flags: fmt.flags,
        align: fmt.align,
        line_align: fmt.line_align,
        trimming: fmt.trimming,
        argb,
        _pad0: 0,
    };
    send(&[sel::GP_STRING, target, ptr::addr_of(&mut s)])
}
