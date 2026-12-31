//! Owned SDL commands and window frames. Windows policy and HWND validation
//! live in nt-layer.
use std::sync::{Arc, Mutex};
pub use sys::window::{
    ClipboardProvider, CursorShape, DisplayInfo, FIXED_ONE, Mods, Presented, SOURCE_PEN, SOURCE_TOUCH, WindowEvent,
    WsiSize, WsiWindow, set_clipboard_provider,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// A hidden window of `width` by `height` logical units; with
    /// `high_density` its buffer is in output pixels (M9 Task 25, D340);
    /// with `transparent` its buffer has an alpha channel (a layered
    /// window, M9 Task 46, D443).
    Create {
        id: u64,
        title: String,
        width: i32,
        height: i32,
        high_density: bool,
        transparent: bool,
    },
    /// The window's opacity at the compositor (SetLayeredWindowAttributes'
    /// LWA_ALPHA, D443): SDL_SetWindowOpacity, through
    /// wp_alpha_modifier_v1; an error when the compositor lacks it.
    Opacity {
        id: u64,
        alpha: u8,
    },
    /// A hidden popup window (M9 Task 26, D370, D386): a popup menu, or a
    /// tooltip with `tooltip`, at (`x`, `y`) logical units from `parent`'s
    /// origin; the compositor may slide or flip it.
    Popup {
        id: u64,
        parent: u64,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        tooltip: bool,
        high_density: bool,
    },
    /// A new logical size (the compositor answers with a size event).
    Resize {
        id: u64,
        width: i32,
        height: i32,
    },
    /// Compositor fullscreen on or off (D342), on SDL display `display`
    /// (D824: the monitor the window covers; 0 for SDL's own choice), in the
    /// size of the mode the program set there, if any (D1205).
    Fullscreen {
        id: u64,
        on: bool,
        display: u32,
        mode: Option<(i32, i32)>,
    },
    /// Decorations on or off (D824): SDL_SetWindowBordered.
    Decorated {
        id: u64,
        on: bool,
    },
    /// Restore (0), minimize (1) or maximize (2).
    State {
        id: u64,
        state: u32,
    },
    /// Where the window is: display, scale, logical and pixel size and
    /// state (1 minimized, 2 maximized, 4 fullscreen): seven little-endian
    /// 32-bit values.
    Place {
        id: u64,
    },
    /// Every display ([`decode_displays`]).
    Displays,
    /// Show or hide; a show activates the window only with `activate`
    /// (M9 Task 26, D367).
    Show {
        id: u64,
        visible: bool,
        activate: bool,
    },
    /// Ask the compositor to raise and focus the window (D367).
    Raise {
        id: u64,
    },
    /// Ask for the user's attention (D367's foreground lock).
    Attention {
        id: u64,
    },
    /// Make cursor object `key` the cursor (D369): a system cursor
    /// (`system`) or an ARGB image.
    Cursor {
        key: u64,
        system: Option<CursorShape>,
        width: i32,
        height: i32,
        hot: (i32, i32),
        argb: Vec<u8>,
    },
    /// Show or hide the cursor (ShowCursor's count).
    ShowCursor {
        show: bool,
    },
    /// A cursor object went: its SDL cursor too.
    FreeCursor {
        key: u64,
    },
    /// Offer the selection with these MIME types (D368).
    ClipboardOffer {
        mimes: Vec<String>,
    },
    /// Another client's selection for a MIME type: the payload.
    ClipboardGet {
        mime: String,
    },
    Destroy {
        id: u64,
    },
    /// The window's title (its window text, M9 Task 04 follow-up, D344).
    Title {
        id: u64,
        title: String,
    },
    /// The primary display's desktop size and refresh rate, for
    /// GetDeviceCaps (Task 25 owns monitor topology).
    Display,
    /// The process's app id, display name and version, before its first
    /// toplevel (M9 Task 26, D375).
    Identity {
        app_id: String,
        name: String,
        version: String,
    },
    /// Window `id`'s icon: (width, height, ARGB) images, smallest first
    /// (D375).
    Icon {
        id: u64,
        images: Vec<(i32, i32, Vec<u8>)>,
    },
    /// Text input on or off for window `id` (M9 Task 27, D410, D418).
    TextInput {
        id: u64,
        on: bool,
    },
    /// Where the input method shows its candidates, in window `id`'s
    /// logical units; `cursor` is the offset within the area (D418).
    TextArea {
        id: u64,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        cursor: i32,
    },
    /// Drop the input method's composition (ImmNotifyIME, D418).
    ClearComposition {
        id: u64,
    },
    /// Warp the pointer within window `id` (M9 Task 28, D432): its logical
    /// units, fixed point (`sys::sdl::FIXED_ONE`).
    Warp {
        id: u64,
        x: i32,
        y: i32,
    },
    /// Confine the pointer to (x, y, width, height) of window `id`'s
    /// logical units, or end it (`None`, D432).
    MouseRect {
        id: u64,
        rect: Option<(i32, i32, i32, i32)>,
    },
    /// SDL relative mouse mode for window `id` (D432).
    RelativeMouse {
        id: u64,
        on: bool,
    },
    /// Let the screen saver run, or inhibit it while a guest thread keeps
    /// the display on (SetThreadExecutionState, D436).
    ScreenSaver {
        allow: bool,
    },
    /// Give window `id` to a Vulkan surface (M10, D754 "Acquire"): its
    /// framebuffer goes, its frame is no longer presented; the answer is
    /// [`encode_wsi`]'s.
    WsiAcquire {
        id: u64,
    },
    /// Window `id`'s size as a Vulkan surface sees it ([`encode_wsi_size`]).
    WsiSize {
        id: u64,
    },
    /// Give window `id` back to GDI (D754 "Release"); with `destroy`, the
    /// window was destroyed while held and goes now.
    WsiRelease {
        id: u64,
        destroy: bool,
    },
    /// SDL's global `wl_display`, as a little-endian `u64` (0 for none).
    WaylandDisplay,
}
impl Command {
    /// The window the command acts on (a popup's own window, not its
    /// parent); `None` for a command of the whole session.
    pub fn window(&self) -> Option<u64> {
        match self {
            Self::Create { id, .. }
            | Self::Opacity { id, .. }
            | Self::Popup { id, .. }
            | Self::Resize { id, .. }
            | Self::Fullscreen { id, .. }
            | Self::Decorated { id, .. }
            | Self::State { id, .. }
            | Self::Place { id }
            | Self::Show { id, .. }
            | Self::Raise { id }
            | Self::Attention { id }
            | Self::Destroy { id }
            | Self::Title { id, .. }
            | Self::Icon { id, .. }
            | Self::TextInput { id, .. }
            | Self::TextArea { id, .. }
            | Self::ClearComposition { id }
            | Self::Warp { id, .. }
            | Self::MouseRect { id, .. }
            | Self::RelativeMouse { id, .. }
            | Self::WsiAcquire { id }
            | Self::WsiSize { id }
            | Self::WsiRelease { id, .. } => Some(*id),
            Self::Displays
            | Self::Cursor { .. }
            | Self::ShowCursor { .. }
            | Self::FreeCursor { .. }
            | Self::ClipboardOffer { .. }
            | Self::ClipboardGet { .. }
            | Self::Display
            | Self::Identity { .. }
            | Self::ScreenSaver { .. }
            | Self::WaylandDisplay => None,
        }
    }

    /// The command for minwine's own windows, as far as they are built.
    pub(crate) fn run_own(self, own: &mut sys::wayland::Owner) -> Result<Vec<u8>, String> {
        match self {
            Self::Displays => return Ok(encode_displays(&own.displays()?)),
            Self::Display => {
                let (w, h, hz) = own.display()?;
                return Ok([w, h, hz].iter().flat_map(|v| v.to_le_bytes()).collect());
            }
            Self::Create { id, title, width, height, high_density, transparent } => {
                own.create_window(id, &title, width, height, high_density, transparent)?;
                return Ok(own.initialize_video()?.into_bytes());
            }
            Self::Popup { id, parent, x, y, width, height, tooltip, high_density } => {
                own.create_popup(id, parent, (x, y, width, height), tooltip, high_density)?;
                return Ok(own.initialize_video()?.into_bytes());
            }
            Self::Show { id, visible, activate } => {
                return own.show_window(id, visible, activate).map(|()| Vec::new());
            }
            Self::Raise { id } => return own.raise_window(id).map(|()| Vec::new()),
            Self::Attention { id } => return own.flash_window(id).map(|()| Vec::new()),
            Self::Resize { id, width, height } => return own.set_size(id, width, height).map(|()| Vec::new()),
            Self::Fullscreen { id, on, display, mode } => {
                return own.set_fullscreen(id, on, display, mode).map(|()| Vec::new());
            }
            Self::Decorated { id, on } => return own.set_bordered(id, on).map(|()| Vec::new()),
            Self::State { id, state } => return own.set_state(id, state).map(|()| Vec::new()),
            Self::Title { id, title } => return own.set_title(id, &title).map(|()| Vec::new()),
            Self::Identity { app_id, name: _, version: _ } => return own.set_identity(&app_id).map(|()| Vec::new()),
            Self::Place { id } => {
                return Ok(own.window_place(id)?.iter().flat_map(|v| v.to_le_bytes()).collect());
            }
            Self::Destroy { id } => {
                own.destroy_window(id);
                return Ok(Vec::new());
            }
            Self::WsiAcquire { id } => return own.wsi_acquire(id).map(|w| encode_wsi(&w)),
            Self::WsiSize { id } => return own.wsi_size_of(id).map(|s| encode_wsi_size(&s)),
            Self::WsiRelease { id, destroy } => {
                own.wsi_release(id, destroy);
                return Ok(Vec::new());
            }
            Self::Cursor { key, system, width, height, hot, argb } => {
                return own.set_cursor(key, system, width, height, hot, &argb).map(|()| Vec::new());
            }
            Self::ShowCursor { show } => return own.show_cursor(show).map(|()| Vec::new()),
            Self::FreeCursor { key } => {
                own.free_cursor(key);
                return Ok(Vec::new());
            }
            Self::Opacity { id, alpha } => return own.set_opacity(id, alpha).map(|()| Vec::new()),
            Self::Icon { id, images } => return own.set_window_icon(id, &images).map(|()| Vec::new()),
            Self::ScreenSaver { allow } => return own.set_screen_saver(allow).map(|()| Vec::new()),
            Self::Warp { id, x, y } => return own.warp_mouse(id, x, y).map(|()| Vec::new()),
            Self::MouseRect { id, rect } => return own.mouse_rect(id, rect).map(|()| Vec::new()),
            Self::RelativeMouse { id, on } => return own.relative_mouse(id, on).map(|()| Vec::new()),
            Self::ClipboardOffer { mimes } => return own.offer_clipboard(&mimes).map(|()| Vec::new()),
            Self::TextInput { id, on } => return own.text_input(id, on).map(|()| Vec::new()),
            // The place is a rectangle, and D418's cursor in it is always 0.
            Self::TextArea { id, x, y, width, height, cursor: _ } => {
                return own.text_area(id, (x, y, width, height)).map(|()| Vec::new());
            }
            Self::ClearComposition { id } => return own.clear_composition(id).map(|()| Vec::new()),
            Self::WaylandDisplay => return own.wayland_display().map(|d| d.to_le_bytes().to_vec()),
            _ => {}
        }
        let name = format!("{self:?}");
        Err(own.refuse(name.split([' ', '{']).next().unwrap_or_default()))
    }

    pub(crate) fn run(self, owner: &mut sys::sdl::Owner) -> Result<Vec<u8>, String> {
        let create = matches!(self, Self::Create { .. } | Self::Popup { .. });
        match self {
            Self::Create { id, title, width, height, high_density, transparent } => {
                owner.create_window(id, &title, width, height, high_density, transparent)?
            }
            Self::Opacity { id, alpha } => owner.set_opacity(id, f32::from(alpha) / 255.0)?,
            Self::Popup { id, parent, x, y, width, height, tooltip, high_density } => {
                owner.create_popup(id, parent, (x, y, width, height), tooltip, high_density)?
            }
            Self::Resize { id, width, height } => owner.set_size(id, width, height)?,
            Self::Fullscreen { id, on, display, mode } => owner.set_fullscreen(id, on, display, mode)?,
            Self::Decorated { id, on } => owner.set_bordered(id, on)?,
            Self::State { id, state } => owner.set_state(id, state)?,
            Self::Place { id } => {
                let (d, scale, w, h, pw, ph) = owner.window_place(id)?;
                let st = owner.window_state(id)? as i32;
                return Ok([d as i32, scale as i32, w, h, pw, ph, st].iter().flat_map(|v| v.to_le_bytes()).collect());
            }
            Self::Displays => return Ok(encode_displays(&owner.displays()?)),
            Self::Show { id, visible, activate } => owner.show_window(id, visible, activate)?,
            Self::Raise { id } => owner.raise_window(id)?,
            Self::Attention { id } => owner.flash_window(id)?,
            Self::Cursor { key, system, width, height, hot, argb } => {
                owner.set_cursor(key, system, width, height, hot, &argb)?
            }
            Self::ShowCursor { show } => owner.show_cursor(show)?,
            Self::FreeCursor { key } => owner.free_cursor(key),
            Self::ClipboardOffer { mimes } => owner.offer_clipboard(&mimes)?,
            Self::ClipboardGet { mime } => return owner.clipboard_data(&mime),
            Self::Destroy { id } => owner.destroy_window(id),
            Self::Title { id, title } => owner.set_title(id, &title)?,
            Self::Identity { app_id, name, version } => owner.set_identity(&app_id, &name, &version)?,
            Self::Icon { id, images } => owner.set_window_icon(id, &images)?,
            Self::TextInput { id, on } => owner.text_input(id, on)?,
            Self::TextArea { id, x, y, width, height, cursor } => owner.text_area(id, (x, y, width, height), cursor)?,
            Self::ClearComposition { id } => owner.clear_composition(id)?,
            Self::Warp { id, x, y } => owner.warp_mouse(id, x, y)?,
            Self::MouseRect { id, rect } => owner.mouse_rect(id, rect)?,
            Self::RelativeMouse { id, on } => owner.relative_mouse(id, on)?,
            Self::ScreenSaver { allow } => owner.set_screen_saver(allow)?,
            Self::WsiAcquire { id } => return owner.wsi_acquire(id).map(|w| encode_wsi(&w)),
            Self::WsiSize { id } => return owner.wsi_size_of(id).map(|s| encode_wsi_size(&s)),
            Self::WsiRelease { id, destroy } => owner.wsi_release(id, destroy),
            Self::WaylandDisplay => return owner.wayland_display().map(|d| d.to_le_bytes().to_vec()),
            Self::Display => {
                let (w, h, hz) = owner.display()?;
                return Ok([w, h, hz].iter().flat_map(|v| v.to_le_bytes()).collect());
            }
        }
        Ok(if create { owner.initialize_video()?.into_bytes() } else { Vec::new() })
    }
}

/// A Vulkan surface's window ([`Command::WsiAcquire`]) as bytes: six
/// little-endian `u64` values, the `wl_display`, the `wl_surface`, then
/// [`encode_wsi_size`]'s four.
pub fn encode_wsi(w: &WsiWindow) -> Vec<u8> {
    let mut b: Vec<u8> = [w.display, w.surface].iter().flat_map(|v| v.to_le_bytes()).collect();
    b.extend(encode_wsi_size(&w.size));
    b
}

/// The inverse of [`encode_wsi`]; `None` for a short answer.
pub fn decode_wsi(b: &[u8]) -> Option<WsiWindow> {
    let v = words(b);
    let size = decode_wsi_size(b.get(2 * size_of::<u64>()..)?)?;
    Some(WsiWindow { display: *v.first()?, surface: *v.get(1)?, size })
}

/// A window's size for a Vulkan surface as bytes: width, height, scale in
/// thousandths and minimized (0 or 1), each a little-endian `u64`.
pub fn encode_wsi_size(s: &WsiSize) -> Vec<u8> {
    [u64::from(s.width), u64::from(s.height), u64::from(s.scale_milli), u64::from(s.minimized)]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}

/// The inverse of [`encode_wsi_size`]; `None` for a short answer.
pub fn decode_wsi_size(b: &[u8]) -> Option<WsiSize> {
    let v = words(b);
    let field = |i: usize| v.get(i).map(|&x| x as u32);
    Some(WsiSize { width: field(0)?, height: field(1)?, scale_milli: field(2)?, minimized: *v.get(3)? != 0 })
}

/// `b` as little-endian `u64` words (a short tail is dropped).
fn words(b: &[u8]) -> Vec<u64> {
    b.as_chunks::<{ size_of::<u64>() }>().0.iter().map(|c| u64::from_le_bytes(*c)).collect()
}

/// The display list as bytes: per display, 13 little-endian 32-bit
/// values (id, x, y, w, h, usable x, y, w, h, pixel w, h, scale, refresh),
/// one byte of flags (bit 0 SDL's primary, bit 1 the compositor's, D947),
/// the name's length as one byte and its UTF-8.
pub fn encode_displays(list: &[DisplayInfo]) -> Vec<u8> {
    let mut b = Vec::new();
    for d in list {
        let u = d.usable;
        for v in [
            d.id as i32,
            d.x,
            d.y,
            d.w,
            d.h,
            u[0],
            u[1],
            u[2],
            u[3],
            d.pixels.0,
            d.pixels.1,
            d.scale_milli as i32,
            d.refresh_mhz as i32,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.push(u8::from(d.primary) | u8::from(d.compositor_primary) << 1);
        let name = &d.name.as_bytes()[..d.name.len().min(200)];
        b.push(name.len() as u8);
        b.extend_from_slice(name);
    }
    b
}

/// The inverse of [`encode_displays`]; a short record ends the list.
pub fn decode_displays(mut b: &[u8]) -> Vec<DisplayInfo> {
    let mut out = Vec::new();
    while b.len() >= 54 {
        let v = |i: usize| i32::from_le_bytes(b[4 * i..4 * i + 4].try_into().expect("4 bytes"));
        let n = b[53] as usize;
        if b.len() < 54 + n {
            break;
        }
        out.push(DisplayInfo {
            id: v(0) as u32,
            name: String::from_utf8_lossy(&b[54..54 + n]).into_owned(),
            x: v(1),
            y: v(2),
            w: v(3),
            h: v(4),
            usable: [v(5), v(6), v(7), v(8)],
            pixels: (v(9), v(10)),
            scale_milli: v(11) as u32,
            refresh_mhz: v(12) as u32,
            primary: b[52] & 1 != 0,
            compositor_primary: b[52] & 2 != 0,
        });
        b = &b[54 + n..];
    }
    out
}

/// A window's client pixels (M9 Task 24, D337): 32 bpp, 0x00RRGGBB little
/// endian, top-down rows of `width * 4` bytes. GDI writes it on the
/// drawing thread; the original-main owner reads it to present. Only GDI
/// writes a frame: a window has one render owner, and M10's swapchains
/// will take a window instead of sharing this frame.
#[derive(Debug, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// What changed since the last present: left, top, right, bottom.
    pub dirty: Option<[i32; 4]>,
    /// When the frame became dirty: the owner presents a frame dirty this
    /// long even when no finished redraw asked (M9 Task 27, D426).
    pub dirty_since: Option<std::time::Instant>,
    /// Keep the aspect when the surface's size differs (a fullscreen
    /// window of an emulated display mode, M9 Task 25, D342).
    pub fit: bool,
    /// What of the frame is transparent at the compositor (a layered or
    /// shaped window with an alpha channel, M9 Task 46, D443).
    pub shape: Option<Shape>,
    /// Told that the frame is dirty now: the owner may be asleep.
    pub(crate) ring: Option<sys::window::Ring>,
}

/// A layered or shaped window's buffer transparency (D443).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Pixels of this colour (0x00RRGGBB) are transparent (LWA_COLORKEY).
    pub key: Option<u32>,
    /// Only the pixels in these rectangles of the frame show (the window
    /// region: left, top, right, bottom).
    pub region: Option<Vec<[i32; 4]>>,
    /// A constant alpha the buffer carries, premultiplied (LWA_ALPHA when
    /// the compositor cannot apply it); 255 for none.
    pub alpha: u8,
    /// A picture shown instead of the frame's pixels (UpdateLayeredWindow,
    /// D1314).
    pub picture: Option<Picture>,
}

/// Premultiplied ARGB in top-down rows, its top left at `at` of the frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub at: (i32, i32),
    pub width: u32,
    pub height: u32,
    pub argb: Arc<Vec<u8>>,
}

impl Picture {
    /// The picture in a transparent `w` x `h` frame.
    fn frame(&self, w: usize, h: usize) -> Vec<u8> {
        let mut out = vec![0u8; w * h * 4];
        let left = self.at.0.clamp(0, w as i32) as usize;
        let right = self.at.0.saturating_add_unsigned(self.width).clamp(0, w as i32) as usize;
        for y in 0..h {
            let sy = y as i64 - i64::from(self.at.1);
            if !(0..i64::from(self.height)).contains(&sy) || left >= right {
                continue;
            }
            let sx = (left as i64 - i64::from(self.at.0)) as usize;
            let from = (sy as usize * self.width as usize + sx) * 4;
            let n = (right - left) * 4;
            if let Some(row) = self.argb.get(from..from + n) {
                out[(y * w + left) * 4..][..n].copy_from_slice(row);
            }
        }
        out
    }
}

impl Shape {
    /// The frame as premultiplied ARGB: transparent pixels are 0, the rest
    /// carry `alpha`.
    pub fn argb(&self, f: &Frame) -> Vec<u8> {
        let (w, h) = (f.width as usize, f.height as usize);
        let mut out = self.picture.as_ref().map_or_else(|| f.pixels.clone(), |p| p.frame(w, h));
        let mut shown = vec![self.region.is_none(); w * h];
        if let Some(rects) = &self.region {
            for r in rects {
                let (l, t) = (r[0].clamp(0, w as i32) as usize, r[1].clamp(0, h as i32) as usize);
                let (rr, b) = (r[2].clamp(0, w as i32) as usize, r[3].clamp(0, h as i32) as usize);
                for y in t..b {
                    shown[y * w + l..y * w + rr.max(l)].fill(true);
                }
            }
        }
        let a = u32::from(self.alpha);
        for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let rgb = u32::from_le_bytes([px[0], px[1], px[2], 0]);
            if !shown[i] || self.key == Some(rgb) {
                px.copy_from_slice(&[0, 0, 0, 0]);
            } else if self.picture.is_some() {
                for c in px {
                    *c = ((u32::from(*c) * a + 127) / 255) as u8;
                }
            } else if a == 255 {
                px[3] = 255;
            } else {
                for c in &mut px[..3] {
                    *c = ((u32::from(*c) * a + 127) / 255) as u8;
                }
                px[3] = a as u8;
            }
        }
        out
    }
}

pub type SharedFrame = Arc<Mutex<Frame>>;

/// How many times a frame was marked dirty in this host process (D426).
static MARKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// [`Frame::mark`]'s count so far: while it stays the same, no frame
/// became dirty or dirtier, so a finished redraw that already asked for
/// every frame dirty at the last count need not look again.
pub fn marks() -> u64 {
    MARKS.load(std::sync::atomic::Ordering::Acquire)
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Frame {
        Frame::sized(width, height, vec![0; width as usize * height as usize * 4])
    }

    fn sized(width: u32, height: u32, pixels: Vec<u8>) -> Frame {
        Frame { width, height, pixels, dirty: None, dirty_since: None, fit: false, shape: None, ring: None }
    }

    /// A new size: the old pixels stay at the top left, the rest is black.
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        let mut p = vec![0u8; width as usize * height as usize * 4];
        let (cw, ch) = (width.min(self.width) as usize * 4, height.min(self.height) as usize);
        for y in 0..ch {
            let src = y * self.width as usize * 4;
            let dst = y * width as usize * 4;
            p[dst..dst + cw].copy_from_slice(&self.pixels[src..src + cw]);
        }
        *self =
            Frame { shape: self.shape.take(), ring: self.ring.take(), fit: self.fit, ..Frame::sized(width, height, p) };
        self.mark_all();
    }

    pub fn mark(&mut self, r: [i32; 4]) {
        let r = [r[0].max(0), r[1].max(0), r[2].min(self.width as i32), r[3].min(self.height as i32)];
        if r[0] >= r[2] || r[1] >= r[3] {
            return;
        }
        let clean = self.dirty.is_none();
        self.dirty = Some(match self.dirty {
            None => {
                self.dirty_since = Some(std::time::Instant::now());
                r
            }
            Some(d) => [d[0].min(r[0]), d[1].min(r[1]), d[2].max(r[2]), d[3].max(r[3])],
        });
        // After the mark: a reader that sees the count and then locks the
        // frame sees the mark too.
        MARKS.fetch_add(1, std::sync::atomic::Ordering::Release);
        if let Some(ring) = self.ring.as_ref().filter(|_| clean) {
            (ring.0)();
        }
    }

    pub fn mark_all(&mut self) {
        self.mark([0, 0, self.width as i32, self.height as i32]);
    }

    /// Presented: nothing is dirty.
    pub fn clean(&mut self) {
        self.dirty = None;
        self.dirty_since = None;
    }

    /// A present that waited for a buffer (D1031): rectangle `r` is dirty
    /// again, and the frame dirty since `since` at the latest, so D426's
    /// bound still counts from the first mark.
    pub fn defer(&mut self, r: [i32; 4], since: Option<std::time::Instant>) {
        self.mark(r);
        if let Some(s) = since
            && self.dirty.is_some()
        {
            self.dirty_since = Some(self.dirty_since.map_or(s, |d| d.min(s)));
        }
    }

    /// Dirty for `age` or longer (D426's bound).
    pub fn stale(&self, age: std::time::Duration) -> bool {
        self.dirty.is_some() && self.dirty_since.is_some_and(|t| t.elapsed() >= age)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsi_answers_round_trip() {
        let size = WsiSize { width: 1280, height: 720, scale_milli: 1500, minimized: true };
        let w = WsiWindow { display: 0x5555_0000_1000, surface: 0x5555_0000_2000, size };
        assert_eq!(decode_wsi(&encode_wsi(&w)), Some(w));
        assert_eq!(decode_wsi_size(&encode_wsi_size(&size)), Some(size));
        assert_eq!(decode_wsi(&encode_wsi(&w)[..40]), None, "short");
        assert_eq!(Command::WsiRelease { id: 9, destroy: true }.window(), Some(9));
        assert_eq!(Command::WaylandDisplay.window(), None);
    }

    /// The display list round trips, with both primary flags (D947).
    #[test]
    fn display_lists_round_trip() {
        let d = |id: u32, name: &str, x: i32, primary: bool, compositor_primary: bool| DisplayInfo {
            id,
            name: name.into(),
            x,
            y: 0,
            w: 2560,
            h: 1440,
            usable: [x, 0, 2560, 1400],
            pixels: (2560, 1440),
            scale_milli: 1000,
            refresh_mhz: 59_951,
            primary,
            compositor_primary,
        };
        let list =
            vec![d(3, "Gigabyte GBT274E", 2160, false, true), d(4, "Dell", 0, true, false), d(5, "", 9, true, true)];
        let b = encode_displays(&list);
        assert_eq!(decode_displays(&b), list);
        assert_eq!(b[52], 2, "the compositor's primary is bit 1");
        assert_eq!(decode_displays(&b[..b.len() - 1]), list[..2], "a short record ends the list");
    }

    #[test]
    fn resizing_keeps_the_top_left_and_marks_everything() {
        let mut f = Frame::new(2, 2);
        f.pixels.copy_from_slice(&[1; 16]);
        f.resize(3, 1);
        assert_eq!(f.pixels, [1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0]);
        assert_eq!(f.dirty, Some([0, 0, 3, 1]));
        f.dirty = None;
        f.mark([-4, 0, 1, 9]);
        f.mark([2, 0, 3, 1]);
        assert_eq!(f.dirty, Some([0, 0, 3, 1]));
        f.dirty = None;
        f.mark([5, 5, 6, 6]);
        assert_eq!(f.dirty, None);
    }

    /// D443: a shape makes keyed and out-of-region pixels transparent and
    /// premultiplies a constant alpha.
    #[test]
    fn shapes_make_premultiplied_argb() {
        let mut f = Frame::new(2, 2);
        // B, G, R, X: (0,0) red, (1,0) the key, (0,1) and (1,1) grey 200.
        f.pixels.copy_from_slice(&[0, 0, 255, 0, 1, 2, 3, 0, 200, 200, 200, 0, 200, 200, 200, 0]);
        let s =
            Shape { key: Some(0x03_0201), region: Some(vec![[0, 0, 2, 1], [0, 1, 1, 2]]), alpha: 255, picture: None };
        assert_eq!(s.argb(&f), [0, 0, 255, 255, 0, 0, 0, 0, 200, 200, 200, 255, 0, 0, 0, 0]);
        let s = Shape { key: None, region: None, alpha: 128, picture: None };
        assert_eq!(&s.argb(&f)[..4], &[0, 0, 128, 128]);
        // D1314: a picture replaces the frame's pixels, wherever it lies.
        let picture =
            |at, width, height, argb: &[u8]| Some(Picture { at, width, height, argb: Arc::new(argb.to_vec()) });
        let two = [10, 20, 30, 40, 50, 60, 70, 80];
        let s = Shape { key: None, region: None, alpha: 255, picture: picture((-1, 1), 2, 1, &two) };
        assert_eq!(s.argb(&f), [0, 0, 0, 0, 0, 0, 0, 0, 50, 60, 70, 80, 0, 0, 0, 0]);
        let s = Shape { key: None, region: Some(vec![[0, 0, 1, 1]]), alpha: 51, picture: picture((0, 0), 2, 1, &two) };
        assert_eq!(s.argb(&f), [2, 4, 6, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for (at, w, h) in [((5, 5), 2, 1), ((i32::MAX, i32::MIN), 2, 1), ((0, 0), 2, 9)] {
            let s = Shape { key: None, region: None, alpha: 255, picture: picture(at, w, h, &two[..4]) };
            assert_eq!(s.argb(&f), [0; 16]);
        }
    }

    /// D426: a frame knows since when it is dirty; a present cleans it.
    #[test]
    fn a_dirty_frame_knows_since_when() {
        let mut f = Frame::new(4, 4);
        assert!(!f.stale(std::time::Duration::ZERO));
        f.mark([0, 0, 1, 1]);
        let since = f.dirty_since.expect("dirty");
        f.mark([1, 1, 2, 2]);
        assert_eq!(f.dirty_since, Some(since), "the first mark's time");
        assert!(f.stale(std::time::Duration::ZERO));
        assert!(!f.stale(std::time::Duration::from_secs(3600)));
        f.clean();
        assert_eq!((f.dirty, f.dirty_since), (None, None));
    }

    /// D1031: a deferred present's rectangle is dirty again, joined with
    /// what was drawn since, and the frame is dirty since the first mark.
    #[test]
    fn a_deferred_present_stays_dirty_since_its_first_mark() {
        let mut f = Frame::new(8, 8);
        f.mark([0, 0, 2, 2]);
        let (r, since) = (f.dirty.unwrap(), f.dirty_since);
        f.clean();
        std::thread::sleep(std::time::Duration::from_millis(2));
        f.mark([5, 5, 6, 6]);
        f.defer(r, since);
        assert_eq!(f.dirty, Some([0, 0, 6, 6]));
        assert_eq!(f.dirty_since, since, "the first mark's time");
        // Nothing drawn since: the rectangle alone, its own time.
        let mut g = Frame::new(8, 8);
        g.defer([1, 1, 3, 3], since);
        assert_eq!((g.dirty, g.dirty_since), (Some([1, 1, 3, 3]), since));
    }
}
