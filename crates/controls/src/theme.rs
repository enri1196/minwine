//! uxtheme with visual styles off (D437): the checks of the buffered
//! animation. Since D438 a buffer is the target rectangle's size and its DC
//! uses the target's coordinates through its viewport origin, and
//! DrawThemeParentBackground has the parent paint straight into the
//! child's DC with its origin moved, so nothing here computes areas.

use core::mem::size_of;

use nt_types::abi::{BpAnimationParams, BpPaintParams};

/// `sizeof(BP_ANIMATIONPARAMS)`: cbSize, dwFlags, style, dwDuration.
pub const ANIMATION_PARAMS_SIZE: u32 = size_of::<BpAnimationParams>() as u32;
/// `sizeof(BP_PAINTPARAMS)` on x64: cbSize, dwFlags, prcExclude,
/// pBlendFunction.
pub const PAINT_PARAMS_SIZE: u32 = size_of::<BpPaintParams>() as u32;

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
    /// A target rectangle wider or higher than a bitmap's size can say
    /// (D1357).
    TooLarge,
}

/// What the caller read of BeginBufferedAnimation's arguments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimationArgs {
    pub target: Option<Rect>,
    pub format: u32,
    /// `cbSize` of BP_PAINTPARAMS when one is passed (its excluded
    /// rectangle and blend function are the caller's to keep).
    pub paint: Option<u32>,
    /// `cbSize` and `dwDuration` of BP_ANIMATIONPARAMS when one is passed.
    pub animation: Option<(u32, u32)>,
}

/// The buffer BeginBufferedAnimation makes: its format and its size, the
/// target rectangle's (its DC's viewport origin puts the rectangle's
/// top-left at the buffer's, D438); and whether an animation was asked (a
/// nonzero duration), which minwine does not play: the final state is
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
    if a.paint.is_some_and(|size| size != PAINT_PARAMS_SIZE) {
        return Err(Refusal::BadArgument);
    }
    if target.is_empty() {
        return Err(Refusal::Empty);
    }
    // Not `width()` and `height()`, which are negative for one this large.
    let (Some(width), Some(height)) = (target.r.checked_sub(target.l), target.b.checked_sub(target.t)) else {
        return Err(Refusal::TooLarge);
    };
    Ok(AnimationBuffer { format, width, height, target, animated: duration != 0 })
}
