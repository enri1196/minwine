//! What a window backend tells the rest of minwine: events, displays and what
//! became of a frame. Nothing here depends on the backend.

/// What happened to the windows, their input and the displays. The data is
/// owned: no address of the backend's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowEvent {
    Close(u64),
    /// A new size: logical width and height, then pixels.
    Size(u64, i32, i32, i32, i32),
    /// Present the window's frame again (handled by the platform owner).
    Exposed(u64),
    Error(u64, String),
    /// A line for the log.
    Report(String),
    /// The window is on display `.1` ([`DisplayInfo::id`]) at scale `.2`
    /// (thousandths).
    Display(u64, u32, u32),
    /// The compositor restored (0), minimized (1) or maximized (2) it.
    State(u64, u32),
    /// A display was added, removed, moved or changed: the list now.
    Displays(Vec<DisplayInfo>),
    /// The window got (true) or lost the keyboard focus (`wl_keyboard`
    /// enter and leave, M9 Task 26, D367).
    Focus(u64, bool),
    /// The selection changed (M9 Task 26, D368): `own` when this process
    /// set it, and the MIME types it offers.
    Clipboard {
        own: bool,
        mimes: Vec<String>,
    },
    /// A key went down or up (M9 Task 27, D406): the window with the
    /// keyboard focus (0 for none), the evdev code, the modifiers with
    /// it, whether it repeats, and `reset` for the key-ups the
    /// backend makes when the keyboard focus leaves.
    Key {
        id: u64,
        raw: u16,
        mods: Mods,
        down: bool,
        repeat: bool,
        reset: bool,
    },
    /// Text input (D407, D410); `from_key` when it directly followed a
    /// key-down in the same poll.
    Text {
        id: u64,
        text: String,
        from_key: bool,
    },
    /// The input method's composition (D410): its text and the selection
    /// in code points.
    Editing {
        id: u64,
        text: String,
        start: i32,
        length: i32,
    },
    /// The keymap now (D407, D413): each character key's USB HID usage
    /// and what it types at no modifier, Shift and AltGr. A level the key
    /// lacks has a lower level's character, and a dead key none or its US
    /// one.
    Keymap(Vec<(u16, [Option<char>; 3])>),
    /// A keyboard is present (false when the last one went, D406).
    Keyboard(bool),
    /// The locks when a surface gained the keyboard focus (D419).
    Locks(Mods),
    /// The pointer moved (M9 Task 28, D429): the window under it (0 for
    /// none), the point in its logical units and how far it moved, fixed
    /// point with [`FIXED_ONE`] per unit; `relative` when the window holds
    /// the pointer, and only then is the way unaccelerated.
    PointerMotion {
        id: u64,
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
        relative: bool,
        source: u8,
    },
    /// A button went down or up: Windows' order (0 left, 1 right, 2
    /// middle, 3 X1, 4 X2) and the point.
    PointerButton {
        id: u64,
        button: u8,
        down: bool,
        x: i32,
        y: i32,
        source: u8,
    },
    /// The wheel: the point, then the turns in thousandths of a notch,
    /// right and away from the user positive.
    PointerWheel {
        id: u64,
        x: i32,
        y: i32,
        wheel_x: i32,
        wheel_y: i32,
    },
    /// The pointer entered (true) or left one of the process's surfaces.
    PointerFocus {
        id: u64,
        inside: bool,
    },
    /// A mouse is present (false when the last one went).
    Pointers(bool),
    /// A pointer event minwine does not translate (a sixth button).
    PointerIgnored,
}

/// Answers another program's read of this process's selection: the bytes for a
/// MIME type, from the runtime's snapshot (D368).
pub type ClipboardProvider = std::sync::Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

static CLIPBOARD_PROVIDER: std::sync::Mutex<Option<ClipboardProvider>> = std::sync::Mutex::new(None);

/// Install the process's clipboard provider.
pub fn set_clipboard_provider(p: ClipboardProvider) {
    *CLIPBOARD_PROVIDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(p);
}

/// What the program copied, as `mime`.
pub(crate) fn clipboard_bytes(mime: &str) -> Option<Vec<u8>> {
    let provider = CLIPBOARD_PROVIDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    provider?(mime)
}

/// The modifiers and locks the key path reads (D406, D419), as the compositor
/// has them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// Either Shift is down.
    pub shift: bool,
    pub caps: bool,
    pub num: bool,
    pub scroll: bool,
}

/// A cursor of the desktop's theme (D369).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Arrow,
    Text,
    Wait,
    Crosshair,
    /// The arrow with a sign that something runs.
    Progress,
    /// Top left to bottom right.
    ResizeNwse,
    /// Top right to bottom left.
    ResizeNesw,
    ResizeWe,
    ResizeNs,
    Move,
    NotAllowed,
    /// The hand over a link.
    Hand,
}

/// A window given to a Vulkan surface (D754): its Wayland objects, as
/// addresses the host's driver takes, and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WsiWindow {
    /// The window's `wl_display`.
    pub display: u64,
    /// The window's own `wl_surface`.
    pub surface: u64,
    pub size: WsiSize,
}

/// A window's drawable size as a Vulkan surface sees it (D754).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WsiSize {
    /// In pixels.
    pub width: u32,
    pub height: u32,
    /// The display's scale, in thousandths.
    pub scale_milli: u32,
    pub minimized: bool,
}

/// A window's title as coverage (0 to 255), row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleText {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

/// Draws a title for minwine's own title bar (D1652): the title, the em's
/// height and the most pixels it may be wide.
#[derive(Clone)]
pub struct Titler(pub std::sync::Arc<TitlerFn>);

pub type TitlerFn = dyn Fn(&str, u32, u32) -> Option<TitleText> + Send + Sync;

impl std::fmt::Debug for Titler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Titler")
    }
}

/// Wakes the thread that owns the windows: it has something to look at.
#[derive(Clone)]
pub struct Ring(pub std::sync::Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for Ring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ring")
    }
}

/// One unit of the pointer's fixed-point values (D429).
pub const FIXED_ONE: i32 = 256;

/// The `source` of a pointer event: a mouse, touch or a pen (D429's extra information).
pub const SOURCE_MOUSE: u8 = 0;
pub const SOURCE_TOUCH: u8 = 1;
pub const SOURCE_PEN: u8 = 2;

/// One display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
    /// The backend's own number; not 0.
    pub id: u32,
    pub name: String,
    /// Logical position and size (Wayland: xdg-output's).
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// The usable logical rectangle: x, y, w, h.
    pub usable: [i32; 4],
    /// The pixel size.
    pub pixels: (i32, i32),
    pub scale_milli: u32,
    pub refresh_mhz: u32,
    pub primary: bool,
    /// The compositor announces this output as the user's primary (KDE's
    /// `kde_output_order_v1`, D947, else XWayland's RandR primary, D950);
    /// `primary` is only the backend's guess.
    pub compositor_primary: bool,
}

/// What a present did (D1031).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presented {
    /// The frame is committed.
    Shown,
    /// Nothing to show: the window is hidden, held by Vulkan, empty, or its
    /// presents keep failing after the first failure was reported.
    Skipped,
    /// Every buffer of the window is still the compositor's, or the
    /// compositor has not drawn the window's last commit yet (its frame
    /// callback, D1034): present again after the next pump (the frame's
    /// dirty rectangle stays dirty).
    Deferred,
}
