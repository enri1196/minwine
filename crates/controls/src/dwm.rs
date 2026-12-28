//! dwmapi with desktop composition always on (D437): which
//! DWMWINDOWATTRIBUTE values DwmSetWindowAttribute takes on the Windows
//! version minwine reports (10.0.26100, D587; native run r1 of
//! `m9_version_probe`, `dwm-attribute` lines, D599), their sizes and
//! values, and what each does under minwine, where the compositor draws
//! the window frame (D341).

/// What a settable attribute does under minwine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing, as on Windows 10 (Flip3D is gone since Windows 8), or the
    /// default value, which asks for nothing.
    None,
    /// A D376 restriction row: what Windows' DWM would do has no
    /// counterpart, because the compositor draws the frame and offers no
    /// such control. The row id.
    Restriction(&'static str),
    /// Not implemented: a value other than the default fails visibly with
    /// E_NOTIMPL.
    NotImplemented,
}

/// Which values an attribute takes, and of how many bytes (native runs D40,
/// D45 and D46, D1506). The value is the first 4 bytes.
#[derive(Clone, Copy)]
enum Takes {
    /// Every value, of 4 bytes or more, also where the SDK has an
    /// enumeration.
    Any,
    /// Every value, of 4 bytes.
    Word,
    /// Up to this one, of 4 bytes or more.
    UpTo(u32),
    /// A `COLORREF` or `DWMWA_COLOR_DEFAULT`, of 4 bytes; `none` for
    /// `DWMWA_COLOR_NONE` as well.
    Color { none: bool },
    /// 0, of 8 bytes or more.
    Zeros,
}

impl Takes {
    fn size(self, size: u32) -> bool {
        match self {
            Takes::Any | Takes::UpTo(_) => size >= 4,
            Takes::Word | Takes::Color { .. } => size == 4,
            Takes::Zeros => size >= 8,
        }
    }

    fn value(self, v: u32) -> bool {
        match self {
            Takes::Any | Takes::Word => true,
            Takes::UpTo(most) => v <= most,
            Takes::Color { none } => v <= 0xFF_FFFF || v == COLOR_DEFAULT || none && v == COLOR_NONE,
            Takes::Zeros => v == 0,
        }
    }
}

/// One settable attribute: its value, name, what it takes, the default
/// value, which asks for nothing, and the effect of any other value.
struct Attr {
    id: u32,
    name: &'static str,
    takes: Takes,
    default: u32,
    effect: Effect,
}

const FRAME: Effect = Effect::Restriction("dwm-frame-rendering");
const PREVIEW: Effect = Effect::Restriction("dwm-taskbar-preview");
const BACKDROP: Effect = Effect::Restriction("dwm-backdrop");
/// `DWMWA_COLOR_DEFAULT`: the colour attributes' default.
const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
/// `DWMWA_COLOR_NONE`.
const COLOR_NONE: u32 = 0xFFFF_FFFE;

const fn attr(id: u32, name: &'static str, takes: Takes, effect: Effect) -> Attr {
    Attr { id, name, takes, default: 0, effect }
}

const fn color(id: u32, name: &'static str, none: bool) -> Attr {
    Attr { id, name, takes: Takes::Color { none }, default: COLOR_DEFAULT, effect: FRAME }
}

/// The attributes 10.0.26100 lets DwmSetWindowAttribute set: those r1
/// answers S_OK for a zero DWORD (`dwm-attribute <id> ... set4-zero=0x0`).
/// 8 (FLIP3D_POLICY) and 15 (FREEZE_REPRESENTATION), settable on Windows
/// 10 as D437 read it, answer E_INVALIDARG there.
const SETTABLE: [Attr; 20] = [
    attr(2, "DWMWA_NCRENDERING_POLICY", Takes::Any, FRAME),
    attr(3, "DWMWA_TRANSITIONS_FORCEDISABLED", Takes::Any, Effect::Restriction("dwm-transitions")),
    attr(4, "DWMWA_ALLOW_NCPAINT", Takes::Any, FRAME),
    attr(6, "DWMWA_NONCLIENT_RTL_LAYOUT", Takes::Any, FRAME),
    attr(7, "DWMWA_FORCE_ICONIC_REPRESENTATION", Takes::Any, PREVIEW),
    attr(10, "DWMWA_HAS_ICONIC_BITMAP", Takes::Any, PREVIEW),
    attr(11, "DWMWA_DISALLOW_PEEK", Takes::Any, PREVIEW),
    attr(12, "DWMWA_EXCLUDED_FROM_PEEK", Takes::Any, PREVIEW),
    attr(13, "DWMWA_CLOAK", Takes::Any, Effect::NotImplemented),
    attr(16, "DWMWA_PASSIVE_UPDATE_MODE", Takes::Any, Effect::NotImplemented),
    attr(17, "DWMWA_USE_HOSTBACKDROPBRUSH", Takes::Word, BACKDROP),
    // 19 is Windows 10 1809 to 1909's number for 20, still taken by 24H2.
    attr(19, "DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1", Takes::Any, FRAME),
    attr(20, "DWMWA_USE_IMMERSIVE_DARK_MODE", Takes::Any, FRAME),
    attr(33, "DWMWA_WINDOW_CORNER_PREFERENCE", Takes::UpTo(4), FRAME),
    color(34, "DWMWA_BORDER_COLOR", true),
    color(35, "DWMWA_CAPTION_COLOR", true),
    color(36, "DWMWA_TEXT_COLOR", false),
    attr(38, "DWMWA_SYSTEMBACKDROP_TYPE", Takes::Any, BACKDROP),
    // The SDK minwine builds with names neither of these: a value of 39 that
    // asks for something fails visibly, and 40 has none.
    attr(39, "DWMWA_39", Takes::Any, Effect::NotImplemented),
    attr(40, "DWMWA_40", Takes::Zeros, Effect::None),
];

/// The attributes that are longer than a DWORD, with their size: fewer
/// bytes, from 4 on, are `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`. A
/// RECT for CAPTION_BUTTON_BOUNDS and EXTENDED_FRAME_BOUNDS.
const LONGER: [(u32, u32); 3] = [(5, 16), (9, 16), (40, 8)];

fn find(id: u32) -> Option<&'static Attr> {
    SETTABLE.iter().find(|a| a.id == id)
}

/// Why DwmSetWindowAttribute refuses an attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// E_INVALIDARG: an attribute that cannot be set, or a size or a value
    /// that it does not take.
    InvalidArg,
    /// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`: a buffer smaller
    /// than the attribute ([`LONGER`]).
    TooSmall,
}

/// DwmSetWindowAttribute's answer for attribute `id` with `size` bytes at
/// a pointer that is not NULL whose first DWORD `value` reads (called only
/// for a size that the attribute takes): the effect to apply, or the
/// refusal.
pub fn set_attribute(id: u32, size: u32, value: impl FnOnce() -> u32) -> Result<Effect, Refusal> {
    if LONGER.iter().any(|&(i, whole)| i == id && (4..whole).contains(&size)) {
        return Err(Refusal::TooSmall);
    }
    let a = find(id).filter(|a| a.takes.size(size)).ok_or(Refusal::InvalidArg)?;
    let v = value();
    if !a.takes.value(v) {
        return Err(Refusal::InvalidArg);
    }
    Ok(if v == a.default { Effect::None } else { a.effect })
}

/// The attribute's name for diagnostics (`None` when it cannot be set).
pub fn name(id: u32) -> Option<&'static str> {
    find(id).map(|a| a.name)
}

/// DwmExtendFrameIntoClientArea: margins other than zero ask for the frame
/// to be drawn into the client area; the compositor draws the frame outside
/// the window's surface, so that is a restriction.
pub fn extends_frame(margins: [i32; 4]) -> bool {
    margins != [0; 4]
}

/// DwmGetColorizationColor's answer (0xAARRGGBB): 10.0.26100's default,
/// 0xE3006FC4 with an opaque blend, as the client run and Server 2025's r1
/// both answer (`dwm-colorization-color hr=0x0 color=0xe3006fc4 opaque=1`,
/// D606). It is the default theme's colour, not a build constant: a user
/// who picks another accent or theme changes it on Windows; minwine has no
/// theme to change, so it keeps the default.
pub const COLORIZATION: (u32, bool) = (0xE300_6FC4, true);
