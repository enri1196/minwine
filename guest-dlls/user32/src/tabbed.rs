//! TabbedTextOut, GetTabbedTextExtent and GrayString (D1314), over the text
//! output and the masks of the host's GDI.

use crate::old::draw::{GetSysColorBrush, metrics, plain_extent};
use crate::old::imports::{self as k, HeapBlock};
use crate::old::mask::Canvas;
use crate::old::ptr::{self, GuestPtr};
use crate::old::{call_e, proc};
use nt_types::abi::{Point, Rect};
use nt_types::window::{self as op, gdi_dc, gdi_text as t};
use nt_types::{Ptr, SPtr};

const TAB: u16 = 9;
const TA_UPDATECP: u64 = 1;
const OPAQUE: u64 = 2;
const ETO_OPAQUE: u64 = 2;
const COLOR_WINDOWTEXT: i32 = 8;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ERROR_INVALID_PARAMETER: u32 = 87;

fn s(v: i32) -> u64 {
    i64::from(v) as u64
}

fn fail(e: u32) -> u32 {
    ptr::set_last_error(e);
    0
}

/// A DC's text state `which`: 1 the background colour, 2 its mode, 3 the
/// alignment.
fn state(hdc: u64, which: u64) -> u64 {
    call_e(op::GDI_TEXT, &[t::STATE, hdc, which, 0, 0]).0
}

/// `n` bytes at `src` in UTF-16, NUL-terminated, and the units there are.
pub(crate) fn counted_a_to_w(src: u64, n: i32) -> Option<(HeapBlock, i32)> {
    let units = if n > 0 { k::MultiByteToWideChar(0, 0, src, n, 0, 0).max(0) } else { 0 };
    let b = proc::buf(2 * (units as u64 + 1))?;
    if units > 0 {
        k::MultiByteToWideChar(0, 0, src, n, b.addr(), units);
    }
    Some((b, units))
}

/// The tab stops a call gave.
struct Stops {
    at: GuestPtr<i32>,
    count: usize,
    origin: i32,
}

/// The `n` units at `text` laid out from `x`: each piece between tabs goes
/// to `draw` with its x, its first unit and its units, after the x where the
/// piece before it ended. The width, or `None` for no DC.
fn lay_out(
    hdc: u64,
    text: u64,
    n: usize,
    x: i32,
    stops: &Stops,
    mut draw: impl FnMut(i32, i32, u64, usize),
) -> Option<(i32, i32)> {
    let m = metrics(hdc)?;
    let units = GuestPtr::<u16>::new(text);
    let mut pen = x;
    let mut end = x;
    let mut i = 0;
    while i < n {
        if units.add(i).read() == TAB {
            let from = pen.saturating_sub(stops.origin);
            let to = controls::tabbed::next(from, stops.count, |i| stops.at.add(i).read(), m.ave);
            pen = stops.origin.saturating_add(to);
            i += 1;
            continue;
        }
        let first = i;
        while i < n && units.add(i).read() != TAB {
            i += 1;
        }
        let at = units.add(first).addr();
        draw(end, pen, at, i - first);
        pen = pen.saturating_add(plain_extent(hdc, at, i - first));
        end = pen;
    }
    if pen != end {
        draw(end, pen, text, 0);
    }
    Some((pen.saturating_sub(x), m.height))
}

/// The size of a string, its width in the low word and its height in the
/// high one.
fn dimensions((w, h): (i32, i32)) -> u32 {
    (w as u32 & 0xFFFF) | (h as u32) << 16
}

/// The caller's array of positions: none for a NULL one (Learn names the
/// two together).
fn stops(count: i32, at: u64, origin: i32) -> Stops {
    let count = if at == 0 { 0 } else { count.max(0) as usize };
    Stops { at: GuestPtr::new(at), count, origin }
}

fn text_extent(hdc: u64, text: u64, n: i32, count: i32, at: u64) -> u32 {
    if n < 0 || (text == 0 && n != 0) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if n == 0 {
        return 0;
    }
    lay_out(hdc, text, n as usize, 0, &stops(count, at, 0), |_, _, _, _| ()).map_or(0, dimensions)
}

#[allow(clippy::too_many_arguments)]
fn text_out(hdc: u64, x: i32, y: i32, text: u64, n: i32, count: i32, at: u64, origin: i32) -> u32 {
    if n < 0 || (text == 0 && n != 0) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if n == 0 {
        return 0;
    }
    // Learn: with TA_UPDATECP the text starts at the current position and
    // moves it; the rest of the alignment is ignored.
    let align = state(hdc, 3);
    let current = align & TA_UPDATECP != 0;
    let mut p = Point { x, y };
    if current {
        call_e(op::GDI_DC, &[gdi_dc::GET_POINT, hdc, 4, ptr::addr_of(&mut p)]);
        p = GuestPtr::of(&mut p).read();
    }
    if align != 0 {
        call_e(op::GDI_TEXT, &[t::STATE, hdc, 3, 1, 0]);
    }
    let opaque = state(hdc, 2) == OPAQUE;
    let height = metrics(hdc).map_or(0, |m| m.height);
    let size = lay_out(hdc, text, n as usize, p.x, &stops(count, at, origin), |end, x, units, n| {
        // The width of a tab belongs to the string: opaque text covers it.
        if opaque && x > end {
            let mut gap = Rect { left: end, top: p.y, right: x, bottom: p.y.saturating_add(height) };
            call_e(op::GDI_TEXT, &[t::OUT, hdc, s(end), s(p.y), ETO_OPAQUE, ptr::addr_of(&mut gap), 0, 0, 0]);
        }
        if n != 0 {
            call_e(op::GDI_TEXT, &[t::OUT, hdc, s(x), s(p.y), 0, 0, units, n as u64, 0]);
        }
    });
    if align != 0 {
        call_e(op::GDI_TEXT, &[t::STATE, hdc, 3, 1, align]);
    }
    let Some(size) = size else { return 0 };
    if current {
        call_e(op::GDI_DC, &[gdi_dc::POINT, hdc, 4, s(p.x.saturating_add(size.0)), s(p.y), 0]);
    }
    dimensions(size)
}

/// `DWORD GetTabbedTextExtentW(HDC hdc, LPCWSTR lpString, int chCount, int
/// nTabPositions, const INT *lpnTabStopPositions)`: the size of a string
/// with tabs, the stops measured from its start. 0 for a count below zero or
/// a bad DC (Learn), and for an empty string.
#[unsafe(no_mangle)]
pub extern "system" fn GetTabbedTextExtentW(hdc: SPtr, text: Ptr, n: i32, count: i32, at: Ptr) -> u32 {
    text_extent(nt_types::wide_s(hdc), nt_types::wide(text), n, count, nt_types::wide(at))
}

#[unsafe(no_mangle)]
pub extern "system" fn GetTabbedTextExtentA(hdc: SPtr, text: Ptr, n: i32, count: i32, at: Ptr) -> u32 {
    let (hdc, text, at) = (nt_types::wide_s(hdc), nt_types::wide(text), nt_types::wide(at));
    if n <= 0 || text == 0 {
        return text_extent(hdc, text, n, count, at);
    }
    let Some((w, n)) = counted_a_to_w(text, n) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    text_extent(hdc, w.addr(), n, count, at)
}

/// `LONG TabbedTextOutW(HDC hdc, int x, int y, LPCWSTR lpString, int chCount,
/// int nTabPositions, const INT *lpnTabStopPositions, int nTabOrigin)`: the
/// string drawn with its tabs measured from `nTabOrigin`; its size as
/// GetTabbedTextExtent gives it.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TabbedTextOutW(
    hdc: SPtr,
    x: i32,
    y: i32,
    text: Ptr,
    n: i32,
    count: i32,
    at: Ptr,
    origin: i32,
) -> u32 {
    text_out(nt_types::wide_s(hdc), x, y, nt_types::wide(text), n, count, nt_types::wide(at), origin)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn TabbedTextOutA(
    hdc: SPtr,
    x: i32,
    y: i32,
    text: Ptr,
    n: i32,
    count: i32,
    at: Ptr,
    origin: i32,
) -> u32 {
    let (hdc, text, at) = (nt_types::wide_s(hdc), nt_types::wide(text), nt_types::wide(at));
    if n <= 0 || text == 0 {
        return text_out(hdc, x, y, text, n, count, at, origin);
    }
    let Some((w, n)) = counted_a_to_w(text, n) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    text_out(hdc, x, y, w.addr(), n, count, at, origin)
}

/// What GrayString draws: a string in UTF-16, or what the program's
/// procedure draws of its data.
enum Image {
    Text { units: u64, n: i32 },
    Program { f: u64, data: u64, n: i32 },
}

/// GrayString's work. The image goes black on white into a one-bit bitmap,
/// loses every second pixel, and what is left takes the brush's colour at
/// `at`, given in device coordinates (Learn).
fn gray(hdc: u64, brush: u64, image: Image, at: (i32, i32), size: (i32, i32)) -> u32 {
    let (mut w, mut h) = size;
    if (w == 0 || h == 0)
        && let Image::Text { units, n } = image
    {
        if w == 0 {
            w = plain_extent(hdc, units, n as usize);
        }
        if h == 0 {
            h = metrics(hdc).map_or(0, |m| m.height);
        }
    }
    let Some(c) = Canvas::new(hdc, (w, h), true) else { return fail(ERROR_NOT_ENOUGH_MEMORY) };
    let (drawn, plain) = match image {
        Image::Text { units, n } => {
            (call_e(op::GDI_TEXT, &[t::OUT, c.hdc, 0, 0, 0, 0, units, n as u64, 0]).0 as u32 != 0, false)
        }
        // Learn: with a count of -1, a procedure that answers FALSE has drawn
        // an image to show as it is.
        Image::Program { f, data, n } => (ptr::call3(f, c.hdc, data, s(n)) as u32 != 0, n == -1),
    };
    if !drawn && !plain {
        return 0;
    }
    if drawn && !c.dither() {
        return fail(ERROR_NOT_ENOUGH_MEMORY);
    }
    let brush = if brush == 0 { GetSysColorBrush(COLOR_WINDOWTEXT) } else { brush };
    let mut p = Point { x: at.0, y: at.1 };
    call_e(op::GDI_DC, &[gdi_dc::DP_TO_LP, hdc, ptr::addr_of(&mut p), 1]);
    let p = GuestPtr::of(&mut p).read();
    u32::from(c.stamp(hdc, p.x, p.y, brush))
}

/// `BOOL GrayStringW(HDC hDC, HBRUSH hBrush, GRAYSTRINGPROC lpOutputFunc,
/// LPARAM lpData, int nCount, int X, int Y, int nWidth, int nHeight)`: text,
/// or what the procedure draws, grayed. A count, width or height of zero is
/// the string's at `lpData`, also with a procedure (Learn).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GrayStringW(
    hdc: SPtr,
    brush: SPtr,
    f: Ptr,
    data: SPtr,
    n: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> u32 {
    gray_string(
        nt_types::wide_s(hdc),
        nt_types::wide_s(brush),
        nt_types::wide(f),
        nt_types::wide_s(data),
        n,
        (x, y),
        (w, h),
        false,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn GrayStringA(
    hdc: SPtr,
    brush: SPtr,
    f: Ptr,
    data: SPtr,
    n: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> u32 {
    gray_string(
        nt_types::wide_s(hdc),
        nt_types::wide_s(brush),
        nt_types::wide(f),
        nt_types::wide_s(data),
        n,
        (x, y),
        (w, h),
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn gray_string(hdc: u64, brush: u64, f: u64, data: u64, n: i32, at: (i32, i32), size: (i32, i32), ansi: bool) -> u32 {
    // A width or height of zero is the string's: a procedure's data is taken
    // for one, as Learn says of nCount, X and Y.
    let measured = size.0 == 0 || size.1 == 0;
    if data == 0 && (f == 0 || measured || n == 0) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let n = match n {
        0 if ansi => ptr::strlen(data) as i32,
        0 => ptr::wcslen(data) as i32,
        n => n,
    };
    let wide = if ansi && (f == 0 || measured) {
        match counted_a_to_w(data, n.max(0)) {
            Some(w) => Some(w),
            None => return fail(ERROR_NOT_ENOUGH_MEMORY),
        }
    } else {
        None
    };
    let (units, count) = wide.as_ref().map_or((data, n.max(0)), |(b, n)| (b.addr(), *n));
    if f == 0 {
        if n < 0 {
            return fail(ERROR_INVALID_PARAMETER);
        }
        return gray(hdc, brush, Image::Text { units, n: count }, at, size);
    }
    let w = if size.0 == 0 { plain_extent(hdc, units, count as usize) } else { size.0 };
    let h = if size.1 == 0 { metrics(hdc).map_or(0, |m| m.height) } else { size.1 };
    gray(hdc, brush, Image::Program { f, data, n }, at, (w, h))
}
