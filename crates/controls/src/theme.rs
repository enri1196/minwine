//! uxtheme with visual styles off (D437): the checks of the buffered
//! animation and the area DrawThemeParentBackground has the parent paint.
//!
//! minwine has no GDI coordinate transforms yet (no SetViewportOrgEx), so
//! a buffer whose DC must use the target's coordinates covers the target's
//! coordinates from the DC's origin, and the parent paints into a buffer in
//! its own client coordinates from its origin.

/// `sizeof(BP_ANIMATIONPARAMS)`: cbSize, dwFlags, style, dwDuration.
pub const ANIMATION_PARAMS_SIZE: u32 = 16;
/// `sizeof(BP_PAINTPARAMS)` on x64: cbSize, dwFlags, prcExclude,
/// pBlendFunction.
pub const PAINT_PARAMS_SIZE: u32 = 24;

/// A RECT.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn is_empty(&self) -> bool {
        self.l >= self.r || self.t >= self.b
    }

    pub fn width(&self) -> i32 {
        self.r - self.l
    }

    pub fn height(&self) -> i32 {
        self.b - self.t
    }
}

/// BP_BUFFERFORMAT.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// BPBF_COMPATIBLEBITMAP: a bitmap compatible with the target DC.
    Compatible,
    /// BPBF_DIB: a bottom-up 32-bit DIB section.
    Dib,
    /// BPBF_TOPDOWNDIB: a top-down 32-bit DIB section.
    TopDownDib,
    /// BPBF_TOPDOWNMONODIB: a top-down 1-bit DIB section.
    TopDownMonoDib,
}

impl Format {
    pub fn from_raw(v: u32) -> Option<Format> {
        match v {
            0 => Some(Format::Compatible),
            1 => Some(Format::Dib),
            2 => Some(Format::TopDownDib),
            3 => Some(Format::TopDownMonoDib),
            _ => None,
        }
    }
}

/// Why BeginBufferedAnimation answers NULL, the documented failure the
/// caller handles by painting the target directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A missing target rectangle or animation parameters, a wrong
    /// `cbSize`, an unknown format.
    BadArgument,
    /// An empty target rectangle.
    Empty,
    /// The target rectangle reaches left of or above the DC's origin:
    /// without DC origins the buffer cannot use the target's coordinates
    /// there.
    BeforeOrigin,
    /// BP_PAINTPARAMS asks for a blend function or an excluded rectangle,
    /// which the final copy cannot apply (no AlphaBlend, no clipping
    /// regions yet).
    Unsupported,
}

/// What the caller read of BeginBufferedAnimation's arguments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimationArgs {
    pub target: Option<Rect>,
    pub format: u32,
    /// `cbSize`, `prcExclude` and `pBlendFunction` of BP_PAINTPARAMS when
    /// one is passed.
    pub paint: Option<(u32, u64, u64)>,
    /// `cbSize` and `dwDuration` of BP_ANIMATIONPARAMS when one is passed.
    pub animation: Option<(u32, u32)>,
}

/// The buffer BeginBufferedAnimation makes: its format and its size,
/// which covers the target's coordinates from the DC's origin to the
/// target rectangle's right and bottom; and whether an animation was asked
/// (a nonzero duration), which minwine does not play: the final state is
/// drawn at once, as with a zero duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationBuffer {
    pub format: Format,
    pub width: i32,
    pub height: i32,
    pub target: Rect,
    pub animated: bool,
}

pub fn animation_buffer(a: &AnimationArgs) -> Result<AnimationBuffer, Refusal> {
    let target = a.target.ok_or(Refusal::BadArgument)?;
    let (size, duration) = a.animation.ok_or(Refusal::BadArgument)?;
    if size != ANIMATION_PARAMS_SIZE {
        return Err(Refusal::BadArgument);
    }
    let format = Format::from_raw(a.format).ok_or(Refusal::BadArgument)?;
    if let Some((size, exclude, blend)) = a.paint {
        if size != PAINT_PARAMS_SIZE {
            return Err(Refusal::BadArgument);
        }
        if exclude != 0 || blend != 0 {
            return Err(Refusal::Unsupported);
        }
    }
    if target.is_empty() {
        return Err(Refusal::Empty);
    }
    if target.l < 0 || target.t < 0 {
        return Err(Refusal::BeforeOrigin);
    }
    Ok(AnimationBuffer { format, width: target.r, height: target.b, target, animated: duration != 0 })
}

/// DrawThemeParentBackground's copy: `area` is the part of the child to
/// draw, in the child's client coordinates (the argument, or the client
/// rectangle), and (`ox`, `oy`) the child's client origin in the parent's
/// client coordinates. The parent paints into a buffer in its own
/// coordinates from its origin, so only the part of `area` at parent
/// coordinates of 0 and more is drawn. Returns that part in the child's
/// coordinates and in the parent's, or `None` when nothing is left.
pub fn parent_area(area: Rect, ox: i32, oy: i32) -> Option<(Rect, Rect)> {
    let child = Rect { l: area.l.max(-ox), t: area.t.max(-oy), r: area.r, b: area.b };
    if child.is_empty() {
        return None;
    }
    let parent = Rect { l: child.l + ox, t: child.t + oy, r: child.r + ox, b: child.b + oy };
    Some((child, parent))
}
