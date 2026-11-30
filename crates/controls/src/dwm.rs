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

/// One settable attribute: its value, name, largest valid value (`None`
/// for a BOOL or a colour, which take any value), the default value, which
/// asks for nothing, and the effect of any other value.
struct Attr {
    id: u32,
    name: &'static str,
    max: Option<u32>,
    default: u32,
    effect: Effect,
}

const FRAME: Effect = Effect::Restriction("dwm-frame-rendering");
const PREVIEW: Effect = Effect::Restriction("dwm-taskbar-preview");
const BACKDROP: Effect = Effect::Restriction("dwm-backdrop");
/// `DWMWA_COLOR_DEFAULT`: the colour attributes' default.
const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;

const fn attr(id: u32, name: &'static str, max: Option<u32>, effect: Effect) -> Attr {
    Attr { id, name, max, default: 0, effect }
}

const fn color(id: u32, name: &'static str) -> Attr {
    Attr { id, name, max: None, default: COLOR_DEFAULT, effect: FRAME }
}

/// The attributes 10.0.26100 lets DwmSetWindowAttribute set: those r1
/// answers S_OK for a zero DWORD (`dwm-attribute <id> ... set4-zero=0x0`).
/// 8 (FLIP3D_POLICY) and 15 (FREEZE_REPRESENTATION), settable on Windows
/// 10 as D437 read it, answer E_INVALIDARG there. The ranges of the
/// enumerations are the SDK's (`dwmapi.h`), not observed.
const SETTABLE: [Attr; 19] = [
    attr(2, "DWMWA_NCRENDERING_POLICY", Some(2), FRAME),
    attr(3, "DWMWA_TRANSITIONS_FORCEDISABLED", None, Effect::Restriction("dwm-transitions")),
    attr(4, "DWMWA_ALLOW_NCPAINT", None, FRAME),
    attr(6, "DWMWA_NONCLIENT_RTL_LAYOUT", None, FRAME),
    attr(7, "DWMWA_FORCE_ICONIC_REPRESENTATION", None, PREVIEW),
    attr(10, "DWMWA_HAS_ICONIC_BITMAP", None, PREVIEW),
    attr(11, "DWMWA_DISALLOW_PEEK", None, PREVIEW),
    attr(12, "DWMWA_EXCLUDED_FROM_PEEK", None, PREVIEW),
    attr(13, "DWMWA_CLOAK", None, Effect::NotImplemented),
    attr(16, "DWMWA_PASSIVE_UPDATE_MODE", None, Effect::NotImplemented),
    attr(17, "DWMWA_USE_HOSTBACKDROPBRUSH", None, BACKDROP),
    // 19 is Windows 10 1809 to 1909's number for 20, still taken by 24H2.
    attr(19, "DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1", None, FRAME),
    attr(20, "DWMWA_USE_IMMERSIVE_DARK_MODE", None, FRAME),
    attr(33, "DWMWA_WINDOW_CORNER_PREFERENCE", Some(3), FRAME),
    color(34, "DWMWA_BORDER_COLOR"),
    color(35, "DWMWA_CAPTION_COLOR"),
    color(36, "DWMWA_TEXT_COLOR"),
    attr(38, "DWMWA_SYSTEMBACKDROP_TYPE", Some(4), BACKDROP),
    // r1 takes a zero DWORD for 39; the SDK minwine builds with names no
    // attribute 39, so any other value fails visibly.
    attr(39, "DWMWA_39", None, Effect::NotImplemented),
];

/// Attributes r1 refuses with `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`
/// for a DWORD (`dwm-attribute 5`, `9` and `40 ... set4-zero=0x8007007a`),
/// with the size below which that is the answer: a RECT for
/// CAPTION_BUTTON_BOUNDS and EXTENDED_FRAME_BOUNDS, and for 40 more than
/// the 4 bytes r1 tried (its size is not known).
const SIZED: [(u32, u32); 3] = [(5, 16), (9, 16), (40, 5)];

fn find(id: u32) -> Option<&'static Attr> {
    SETTABLE.iter().find(|a| a.id == id)
}

/// Why DwmSetWindowAttribute refuses an attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// E_INVALIDARG: an attribute that cannot be set, a size other than 4,
    /// a value out of range.
    InvalidArg,
    /// `HRESULT_FROM_WIN32(ERROR_INSUFFICIENT_BUFFER)`: a buffer smaller
    /// than the attribute ([`SIZED`]).
    TooSmall,
}

/// DwmSetWindowAttribute's answer for attribute `id` with `size` bytes at
/// a pointer that is not NULL whose first DWORD `value` reads (called only
/// when `size` is 4): the effect to apply, or the refusal. Every settable
/// attribute is a BOOL, a DWORD enumeration or a COLORREF.
pub fn set_attribute(id: u32, size: u32, value: impl FnOnce() -> u32) -> Result<Effect, Refusal> {
    if SIZED.iter().any(|&(i, min)| i == id && size < min) {
        return Err(Refusal::TooSmall);
    }
    let a = find(id).ok_or(Refusal::InvalidArg)?;
    if size != 4 {
        return Err(Refusal::InvalidArg);
    }
    let v = value();
    if a.max.is_some_and(|m| v > m) {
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
