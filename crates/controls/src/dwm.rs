//! dwmapi with desktop composition always on (D437): which
//! DWMWINDOWATTRIBUTE values DwmSetWindowAttribute takes on the Windows
//! version minwine reports (10.0.19045, D9), their sizes and values, and
//! what each does under minwine, where the compositor draws the window
//! frame (D341).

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
/// for a BOOL, which takes any value) and effect.
struct Attr {
    id: u32,
    name: &'static str,
    max: Option<u32>,
    effect: Effect,
}

const FRAME: Effect = Effect::Restriction("dwm-frame-rendering");
const PREVIEW: Effect = Effect::Restriction("dwm-taskbar-preview");

const fn attr(id: u32, name: &'static str, max: Option<u32>, effect: Effect) -> Attr {
    Attr { id, name, max, effect }
}

/// The attributes 10.0.19045 lets DwmSetWindowAttribute set. Windows 11's
/// (33 and up), DWMWA_USE_HOSTBACKDROPBRUSH (17, Windows 11) and the gaps
/// are not settable there.
const SETTABLE: [Attr; 14] = [
    attr(2, "DWMWA_NCRENDERING_POLICY", Some(2), FRAME),
    attr(3, "DWMWA_TRANSITIONS_FORCEDISABLED", None, Effect::Restriction("dwm-transitions")),
    attr(4, "DWMWA_ALLOW_NCPAINT", None, FRAME),
    attr(6, "DWMWA_NONCLIENT_RTL_LAYOUT", None, FRAME),
    attr(7, "DWMWA_FORCE_ICONIC_REPRESENTATION", None, PREVIEW),
    attr(8, "DWMWA_FLIP3D_POLICY", Some(2), Effect::None),
    attr(10, "DWMWA_HAS_ICONIC_BITMAP", None, PREVIEW),
    attr(11, "DWMWA_DISALLOW_PEEK", None, PREVIEW),
    attr(12, "DWMWA_EXCLUDED_FROM_PEEK", None, PREVIEW),
    attr(13, "DWMWA_CLOAK", None, Effect::NotImplemented),
    attr(15, "DWMWA_FREEZE_REPRESENTATION", None, PREVIEW),
    attr(16, "DWMWA_PASSIVE_UPDATE_MODE", None, Effect::NotImplemented),
    // 19 is Windows 10 1809 to 1909's number for 20, still taken by 22H2.
    attr(19, "DWMWA_USE_IMMERSIVE_DARK_MODE_BEFORE_20H1", None, FRAME),
    attr(20, "DWMWA_USE_IMMERSIVE_DARK_MODE", None, FRAME),
];

fn find(id: u32) -> Option<&'static Attr> {
    SETTABLE.iter().find(|a| a.id == id)
}

/// DwmSetWindowAttribute's answer for attribute `id` with `size` bytes at
/// a pointer that is not NULL whose first DWORD `value` reads (called only
/// when `size` is 4): the effect to apply, or `None` for E_INVALIDARG (an
/// attribute that cannot be set, a size other than 4, a value out of
/// range). Every settable attribute is a BOOL or a DWORD enumeration.
pub fn set_attribute(id: u32, size: u32, value: impl FnOnce() -> u32) -> Option<Effect> {
    let a = find(id)?;
    if size != 4 {
        return None;
    }
    let v = value();
    if a.max.is_some_and(|m| v > m) {
        return None;
    }
    Some(if v == 0 { Effect::None } else { a.effect })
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

/// DwmGetColorizationColor's answer: Windows 10's default accent colour
/// (0xAARRGGBB, the default "ColorizationColor" of a new profile), not an
/// opaque blend.
pub const COLORIZATION: (u32, bool) = (0xC400_78D7, false);
