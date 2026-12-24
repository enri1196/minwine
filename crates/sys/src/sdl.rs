//! SDL3 probes through the pinned `sdl3-sys` bindings (M9 Task 02, D225, D227).
//!
//! Always compiled, against the pinned SDL 3.4.20 build (`docs/dependencies.md`
//! §5, D228). The version call is always safe. A driver probe
//! sets the video or audio hint to the driver under test, so a missing backend
//! fails instead of falling back, then initialises that subsystem, reads the
//! driver name and quits. The probes open a window or a device only through
//! the library's own init path; they create nothing else.

use std::ffi::CStr;

use sdl3_sys::audio::SDL_GetCurrentAudioDriver;
use sdl3_sys::error::SDL_GetError;
use sdl3_sys::hints::{SDL_HINT_AUDIO_DRIVER, SDL_HINT_VIDEO_DRIVER, SDL_SetHint};
use sdl3_sys::init::{SDL_INIT_AUDIO, SDL_INIT_VIDEO, SDL_InitSubSystem, SDL_QuitSubSystem};
use sdl3_sys::version::{SDL_GetRevision, SDL_GetVersion};
use sdl3_sys::video::SDL_GetCurrentVideoDriver;

/// The linked SDL version as `major.minor.micro`, decoded from `SDL_GetVersion`.
pub fn version() -> String {
    let v = SDL_GetVersion();
    format!("{}.{}.{}", v / 1_000_000, (v / 1_000) % 1_000, v % 1_000)
}

/// The SDL source revision string of the linked library.
pub fn revision() -> String {
    c_string(SDL_GetRevision())
}

/// Copy a C string returned by SDL into an owned `String`.
fn c_string(p: *const std::ffi::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: `p` is non-null and points to a NUL-terminated string that SDL
    // keeps valid for at least the duration of this call.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// The last SDL error message.
fn last_error() -> String {
    c_string(SDL_GetError())
}

/// SDL's handlers for SIGINT and SIGTERM stay out (D427): it would turn them
/// into SDL_EVENT_QUIT, which nobody acts on, and the process would ignore
/// them once video runs. Set before any subsystem starts.
fn default_signals() -> Result<(), String> {
    // SAFETY: static valid C strings, copied by SDL.
    if unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_NO_SIGNAL_HANDLERS, c"1".as_ptr()) } {
        Ok(())
    } else {
        Err(format!("SDL_SetHint failed: {}", last_error()))
    }
}

/// SDL's pointer policy for minwine (M9 Task 28, D429): relative mode starts
/// only when minwine asks (no warp emulation), and the click that focuses a
/// window is delivered, as on Windows.
fn mouse_hints() -> Result<(), String> {
    use sdl3_sys::hints::{SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE, SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH};
    for (hint, value) in [(SDL_HINT_MOUSE_EMULATE_WARP_WITH_RELATIVE, c"0"), (SDL_HINT_MOUSE_FOCUS_CLICKTHROUGH, c"1")]
    {
        // SAFETY: static valid C strings, copied by SDL.
        if !unsafe { SDL_SetHint(hint, value.as_ptr()) } {
            return Err(format!("SDL_SetHint failed: {}", last_error()));
        }
    }
    Ok(())
}

/// Initialise one subsystem with `driver` forced by its hint, read the driver
/// name back, then quit the subsystem. The hint is set before init, so a
/// missing driver is an error rather than a fallback to another one.
fn probe(
    hint: *const std::ffi::c_char,
    driver: &CStr,
    flags: sdl3_sys::init::SDL_InitFlags,
    current: unsafe extern "C" fn() -> *const std::ffi::c_char,
) -> Result<String, String> {
    // SAFETY: `hint` is a static NUL-terminated name and `driver` is a live
    // NUL-terminated string for the duration of the call.
    if !unsafe { SDL_SetHint(hint, driver.as_ptr()) } {
        return Err(format!("SDL_SetHint failed: {}", last_error()));
    }
    default_signals()?;
    // SAFETY: plain subsystem initialisation with a valid flag set; no
    // pointer arguments.
    if !unsafe { SDL_InitSubSystem(flags) } {
        return Err(last_error());
    }
    // SAFETY: the subsystem was just initialised; the driver-name query takes
    // no arguments and returns a static string or null.
    let name = c_string(unsafe { current() });
    // SAFETY: quitting the subsystem this function initialised.
    unsafe { SDL_QuitSubSystem(flags) };
    Ok(name)
}

/// Probe the Wayland video driver: `Ok(driver name)` if SDL initialises video
/// through it.
pub fn probe_video_wayland() -> Result<String, String> {
    probe(SDL_HINT_VIDEO_DRIVER, c"wayland", SDL_INIT_VIDEO, SDL_GetCurrentVideoDriver)
}

/// Probe the PipeWire audio driver: `Ok(driver name)` if SDL initialises audio
/// through it.
pub fn probe_audio_pipewire() -> Result<String, String> {
    probe(SDL_HINT_AUDIO_DRIVER, c"pipewire", SDL_INIT_AUDIO, SDL_GetCurrentAudioDriver)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_string_has_three_numeric_parts() {
        let v = version();
        let parts: Vec<&str> = v.split('.').collect();
        assert_eq!(parts.len(), 3, "{v}");
        assert!(parts.iter().all(|p| p.parse::<u32>().is_ok()), "{v}");
    }
}

pub mod audio;
mod bars;
mod drawn;
mod frame_pace;
mod gamepad;
mod output_order;
mod present_gate;
mod shm_present;
mod xwayland;
pub use drawn::FifoFrame;
pub use frame_pace::{fifo_frame, look, next_frame, undrawn};
pub use gamepad::{JoystickInfo, JoystickState, MAPPINGS, PadEvent, PadInfo, PadPower, PadState, RUMBLE_MS, TestStep};
pub use present_gate::{Presenting, presenting};
pub use shm_present::Presented;

static OWNER_TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Process-main-thread SDL ownership. Never Send/Sync: native objects and
/// event pumping remain on the thread that created this token.
#[derive(Debug)]
pub struct Owner {
    tid: u32,
    video: bool,
    windows: std::collections::BTreeMap<u64, *mut sdl3_sys::video::SDL_Window>,
    /// Popup windows and their parents (M9 Task 26, D386): SDL destroys a
    /// popup with its parent.
    popups: std::collections::BTreeMap<u64, u64>,
    /// SDL cursors made for the process's cursor objects (M9 Task 26, D369).
    cursors: std::collections::BTreeMap<u64, *mut sdl3_sys::mouse::SDL_Cursor>,
    events: Vec<WindowEvent>,
    /// The first keymap was reported (M9 Task 27, D413: SDL installs it
    /// during video initialization without an event).
    keymap_sent: bool,
    /// The screen saver may run (D436): Windows' default, until a thread
    /// keeps the display on with SetThreadExecutionState.
    screen_saver: bool,
    /// The gamepad part (M9 Task 29, D454), once started.
    gamepad: Option<gamepad::Part>,
    /// The audio part (M9 Task 31, D467), once started.
    audio: Option<audio::Part>,
    /// Windows a Vulkan surface holds (M10, D754 "Exclusive presentation"):
    /// GDI's frame is never presented on them (D1031 suspends their buffers).
    wsi: std::collections::BTreeSet<u64>,
    /// Windows a Vulkan surface holds that were asked to be destroyed:
    /// hidden, destroyed at their release (D761).
    wsi_doomed: std::collections::BTreeSet<u64>,
    /// GDI frames on Wayland, in minwine's own `wl_shm` buffers (D1031).
    shm: shm_present::Presenter<shm_present::wayland::Wayland>,
    /// The black around the pictures of smaller modes (D1228).
    bars: bars::Bars,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Owner {
    /// Establish ownership without initializing SDL or contacting a display.
    pub fn new() -> Result<Self, String> {
        let tid = crate::thread::gettid();
        if tid != std::process::id() {
            return Err("SDL owner must be the original process main thread".into());
        }
        if OWNER_TAKEN
            .compare_exchange(false, true, std::sync::atomic::Ordering::AcqRel, std::sync::atomic::Ordering::Acquire)
            .is_err()
        {
            return Err("SDL main-thread owner already exists".into());
        }
        Ok(Self {
            tid,
            video: false,
            windows: Default::default(),
            popups: Default::default(),
            cursors: Default::default(),
            events: Vec::new(),
            keymap_sent: false,
            screen_saver: true,
            gamepad: None,
            audio: None,
            wsi: Default::default(),
            wsi_doomed: Default::default(),
            shm: Default::default(),
            bars: Default::default(),
            _thread: std::marker::PhantomData,
        })
    }

    pub fn initialize_video(&mut self) -> Result<String, String> {
        if self.video {
            // SAFETY: this token initialized video on the current thread.
            return Ok(c_string(unsafe { SDL_GetCurrentVideoDriver() }));
        }
        // SAFETY: only the process-main owner initializes SDL for this run.
        unsafe { sdl3_sys::main::SDL_SetMainReady() };
        // SAFETY: static valid C strings, consumed synchronously by SDL.
        if !unsafe { SDL_SetHint(SDL_HINT_VIDEO_DRIVER, c"wayland".as_ptr()) } {
            return Err(last_error());
        }
        default_signals()?;
        mouse_hints()?;
        // A smaller mode's picture keeps its aspect on the output (D342, D1205).
        // SAFETY: static valid strings, copied by SDL.
        if !unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_VIDEO_WAYLAND_MODE_SCALING, c"aspect".as_ptr()) } {
            return Err(last_error());
        }
        // SDL inhibits the screen saver at video initialization unless told
        // otherwise; Windows lets it run until a program asks (D436).
        // SAFETY: static valid strings, copied by SDL.
        if !unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_VIDEO_ALLOW_SCREENSAVER, c"1".as_ptr()) } {
            return Err(last_error());
        }
        // SAFETY: process-main thread, no pointer arguments; video is on demand.
        if !unsafe { SDL_InitSubSystem(SDL_INIT_VIDEO) } {
            return Err(last_error());
        }
        self.video = true;
        if !self.screen_saver {
            // A screen saver that stays on does not stop video: the result
            // is not a reason to fail the window that needed it.
            // SAFETY: video was initialized on this owner thread.
            let _ = unsafe { sdl3_sys::video::SDL_DisableScreenSaver() };
        }
        // SAFETY: video was initialized and this is its owner thread.
        let driver = c_string(unsafe { SDL_GetCurrentVideoDriver() });
        if driver != "wayland" {
            self.shutdown();
            return Err(format!("required Wayland SDL driver, got {driver}"));
        }
        Ok(driver)
    }

    /// Hidden SDL window of `width` by `height` logical units. Only opaque
    /// owned IDs leave sys. `high_density` asks for a buffer in output
    /// pixels (DPI-aware Windows windows, M9 Task 25, D340); without it the
    /// buffer is in logical units and the compositor scales it.
    /// `transparent` gives the buffer an alpha channel (a layered window,
    /// M9 Task 46, D443: SDL_WINDOW_TRANSPARENT, fixed at creation).
    pub fn create_window(
        &mut self,
        id: u64,
        title: &str,
        width: i32,
        height: i32,
        high_density: bool,
        transparent: bool,
    ) -> Result<(), String> {
        self.initialize_video()?;
        if self.windows.contains_key(&id) || width <= 0 || height <= 0 {
            return Err("invalid window request".into());
        }
        let title = std::ffi::CString::new(title).map_err(|_| "NUL in title")?;
        let mut flags = sdl3_sys::video::SDL_WINDOW_HIDDEN | sdl3_sys::video::SDL_WINDOW_RESIZABLE;
        if high_density {
            flags |= sdl3_sys::video::SDL_WINDOW_HIGH_PIXEL_DENSITY;
        }
        if transparent {
            flags |= sdl3_sys::video::SDL_WINDOW_TRANSPARENT;
        }
        // SAFETY: owner thread, valid title copied synchronously; no guest pointer.
        let p = unsafe { sdl3_sys::video::SDL_CreateWindow(title.as_ptr(), width, height, flags) };
        if p.is_null() {
            return Err(last_error());
        }
        self.windows.insert(id, p);
        Ok(())
    }
    /// A hidden popup window of `parent` (a popup menu, or a tooltip with
    /// `tooltip`) at `r` = (x, y, width, height), the position from the
    /// parent's origin in logical units (M9 Task 26, D370, D386). Over the
    /// picture of a smaller mode it opens at the same place of the picture,
    /// in its own size (D1228).
    pub fn create_popup(
        &mut self,
        id: u64,
        parent: u64,
        r: (i32, i32, i32, i32),
        tooltip: bool,
        high_density: bool,
    ) -> Result<(), String> {
        self.initialize_video()?;
        let (x, y, width, height) = r;
        if self.windows.contains_key(&id) || width <= 0 || height <= 0 {
            return Err("invalid window request".into());
        }
        let parent_p = *self.windows.get(&parent).ok_or("unknown parent window")?;
        let (x, y) = match self.shown_in_mode(parent_p) {
            Some((mode, p)) => {
                let ((x, y), corner) = (p.place((x, y), mode), self.bars.corner(parent));
                (x + corner.0, y + corner.1)
            }
            None => (x, y),
        };
        // Not focusable: the parent toplevel keeps SDL's keyboard focus, so
        // showing a menu is no focus change for the owner (D386).
        let mut flags = sdl3_sys::video::SDL_WINDOW_HIDDEN
            | sdl3_sys::video::SDL_WINDOW_NOT_FOCUSABLE
            | if tooltip { sdl3_sys::video::SDL_WINDOW_TOOLTIP } else { sdl3_sys::video::SDL_WINDOW_POPUP_MENU };
        if high_density {
            flags |= sdl3_sys::video::SDL_WINDOW_HIGH_PIXEL_DENSITY;
        }
        // SAFETY: owner thread; `parent_p` is a live window of this owner.
        let p = unsafe { sdl3_sys::video::SDL_CreatePopupWindow(parent_p, x, y, width, height, flags) };
        if p.is_null() {
            return Err(last_error());
        }
        self.windows.insert(id, p);
        self.popups.insert(id, parent);
        Ok(())
    }
    /// Show or hide. Showing presents nothing itself: the platform owner
    /// presents the window's frame right after (M9 Task 24, D337). A show
    /// activates the window only when Windows' show does (M9 Task 26,
    /// D367: SDL's ACTIVATE_WHEN_SHOWN hint, set for this show).
    pub fn show_window(&mut self, id: u64, show: bool, activate: bool) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        let hidden = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) }.0 & sdl3_sys::video::SDL_WINDOW_HIDDEN.0 != 0;
        // SDL does nothing for a window that is as asked already.
        let changes = || (hidden == show).then(|| present_gate::changing(id));
        if show {
            let v = if activate { c"1" } else { c"0" };
            // SAFETY: static NUL-terminated hint name and value; SDL copies them.
            if !unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN, v.as_ptr()) } {
                return Err(last_error());
            }
            // SDL detaches the buffer at a show: the next commit is whole
            // (D1031).
            self.shm.reset(id);
            frame_pace::cancel(id);
            let changing = changes();
            if changing.is_some() {
                frame_pace::visibility(id, true);
            }
            // SAFETY: live SDL window, current original-main owner.
            if unsafe { sdl3_sys::video::SDL_ShowWindow(p) } { Ok(()) } else { Err(last_error()) }
        } else {
            // A hidden window keeps one free buffer (D1031).
            self.shm.hide(id);
            self.bars.hide(id);
            frame_pace::cancel(id);
            let changing = changes();
            if changing.is_some() {
                frame_pace::visibility(id, false);
            }
            // SAFETY: live SDL window, current original-main owner.
            if unsafe { sdl3_sys::video::SDL_HideWindow(p) } { Ok(()) } else { Err(last_error()) }
        }
    }
    /// Window `id`'s opacity at the compositor, 0.0 to 1.0 (M9 Task 46,
    /// D443). SDL's Wayland driver applies it with wp_alpha_modifier_v1
    /// and fails when the compositor lacks that protocol.
    pub fn set_opacity(&mut self, id: u64, opacity: f32) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        if unsafe { sdl3_sys::video::SDL_SetWindowOpacity(p, opacity.clamp(0.0, 1.0)) } {
            Ok(())
        } else {
            Err(last_error())
        }
    }

    /// Show rectangle `r` (left, top, right, bottom) of a frame (`width` x
    /// `height`, 32 bpp XRGB, or premultiplied ARGB with `alpha` (a layered
    /// or shaped window, D443), top-down) on window `id`. The frame goes into
    /// one of minwine's own `wl_shm` buffers, attached and committed on the
    /// window's `wl_surface` (D1031; SDL is built without a window
    /// framebuffer renderer, D1033). A window of another pixel size than the frame gets the frame
    /// scaled by nearest pixels: stretched to it, or with `fit` (a fullscreen
    /// window of an emulated mode, D342) at the largest size that keeps its
    /// aspect, centred on black. A hidden window, or one a Vulkan surface
    /// holds, presents nothing; with every buffer still the compositor's, or
    /// before the compositor drew the window's last commit (its frame
    /// callback, at most 50 ms, D1034), the present is deferred.
    #[allow(clippy::too_many_arguments)]
    pub fn present(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        pixels: &[u8],
        r: [i32; 4],
        fit: bool,
        alpha: bool,
    ) -> Result<Presented, String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // A Vulkan surface owns the window's pixels (D754).
        if self.wsi.contains(&id) {
            return Ok(Presented::Skipped);
        }
        // SAFETY: live SDL window owned by this token, on its thread.
        let flags = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) };
        let need = width as usize * height as usize * 4;
        if flags.0 & sdl3_sys::video::SDL_WINDOW_HIDDEN.0 != 0 || width == 0 || height == 0 || pixels.len() < need {
            return Ok(Presented::Skipped);
        }
        let (mut pw, mut ph) = (0, 0);
        // SAFETY: live window on the owner thread; two writable integers.
        if !unsafe { sdl3_sys::video::SDL_GetWindowSizeInPixels(p, &mut pw, &mut ph) } {
            return Err(last_error());
        }
        // SAFETY: as above; the properties live as long as the window.
        let props = unsafe { sdl3_sys::video::SDL_GetWindowProperties(p) };
        // SAFETY: a valid properties id and SDL's static property name.
        let surface = unsafe {
            sdl3_sys::properties::SDL_GetPointerProperty(
                props,
                sdl3_sys::video::SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER,
                std::ptr::null_mut(),
            )
        };
        let Some(surface) = std::ptr::NonNull::new(surface) else {
            return Err("the window has no Wayland surface".into());
        };
        let target = shm_present::Surface {
            ptr: surface,
            width: pw,
            height: ph,
            transparent: flags.0 & sdl3_sys::video::SDL_WINDOW_TRANSPARENT.0 != 0,
        };
        let source = shm_present::copy::Source { pixels, width, height };
        let frame = shm_present::Frame { source, dirty: r, fit, alpha };
        let open = || {
            // SAFETY: video is initialized on this owner thread (a window
            // exists).
            let global = unsafe { sdl3_sys::properties::SDL_GetGlobalProperties() };
            // SAFETY: SDL's global properties and its static property name.
            let display = unsafe {
                sdl3_sys::properties::SDL_GetPointerProperty(
                    global,
                    sdl3_sys::video::SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER,
                    std::ptr::null_mut(),
                )
            };
            let display = std::ptr::NonNull::new(display).ok_or("wl_shm presenter: SDL has no wl_display")?;
            // SAFETY: SDL's live wl_display; `shutdown` tears the presenter
            // down before SDL's video quits and disconnects it.
            unsafe { shm_present::wayland::Wayland::open(display) }
        };
        // SAFETY: SDL's live wl_surface of window `id` on that display;
        // `destroy_window` forgets the window before `SDL_DestroyWindow`,
        // and `shutdown` tears the presenter down before video quits.
        unsafe { self.shm.present(id, open, target, frame, std::time::Instant::now()) }
    }

    /// Window `id`'s last commit is not drawn yet and SDL's 50 ms are not
    /// over (D1034): [`Owner::present`] would be deferred now. Never blocks.
    pub fn waiting(&mut self, id: u64) -> bool {
        self.shm.waiting(id, std::time::Instant::now())
    }

    /// Resize window `id` to `width` by `height` logical units (the
    /// compositor answers with a resize event, M9 Task 25, D341).
    pub fn set_size(&mut self, id: u64, width: i32, height: i32) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        if unsafe { sdl3_sys::video::SDL_SetWindowSize(p, width.max(1), height.max(1)) } {
            self.place_picture(id, None);
            Ok(())
        } else {
            Err(last_error())
        }
    }

    /// Ask the compositor to raise and focus window `id` (M9 Task 26, D367):
    /// SDL asks with an xdg-activation token carrying the last input serial;
    /// the compositor may refuse without telling, and a grant shows as a
    /// focus event.
    pub fn raise_window(&mut self, id: u64) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        if unsafe { sdl3_sys::video::SDL_RaiseWindow(p) } { Ok(()) } else { Err(last_error()) }
    }

    /// Ask for the user's attention for window `id` (D367: Windows flashes
    /// the taskbar button of a window refused the foreground); SDL's Wayland
    /// backend asks with an xdg-activation token without a serial, which
    /// compositors show as urgency.
    pub fn flash_window(&mut self, id: u64) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        if unsafe { sdl3_sys::video::SDL_FlashWindow(p, sdl3_sys::video::SDL_FLASH_UNTIL_FOCUSED) } {
            Ok(())
        } else {
            Err(last_error())
        }
    }

    /// Text input on or off for window `id` (M9 Task 27, D410, D418).
    pub fn text_input(&mut self, id: u64, on: bool) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let ok = if on {
            // SAFETY: live SDL window, current original-main owner.
            unsafe { sdl3_sys::keyboard::SDL_StartTextInput(p) }
        } else {
            // SAFETY: as above.
            unsafe { sdl3_sys::keyboard::SDL_StopTextInput(p) }
        };
        if ok { Ok(()) } else { Err(last_error()) }
    }

    /// The input method's area in window `id`'s coordinates (D418).
    pub fn text_area(&mut self, id: u64, rect: (i32, i32, i32, i32), cursor: i32) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let r = sdl3_sys::rect::SDL_Rect { x: rect.0, y: rect.1, w: rect.2, h: rect.3 };
        // SAFETY: live SDL window, current original-main owner; `r` outlives the call.
        if unsafe { sdl3_sys::keyboard::SDL_SetTextInputArea(p, &r, cursor) } { Ok(()) } else { Err(last_error()) }
    }

    /// Drop the input method's composition in window `id` (D418).
    pub fn clear_composition(&mut self, id: u64) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        if unsafe { sdl3_sys::keyboard::SDL_ClearComposition(p) } { Ok(()) } else { Err(last_error()) }
    }

    /// Make cursor object `key` current (M9 Task 26, D369), its SDL cursor
    /// made at its first use and kept: a system cursor of the desktop's
    /// theme (`system`, an `SDL_SystemCursor` value), else a colour cursor
    /// of `width` x `height` ARGB pixels (top-down, 0xAARRGGBB) with its hot
    /// spot. The cursor shows over the process's own surfaces only.
    pub fn set_cursor(
        &mut self,
        key: u64,
        system: Option<i32>,
        width: i32,
        height: i32,
        hot: (i32, i32),
        argb: &[u8],
    ) -> Result<(), String> {
        use sdl3_sys::mouse as m;
        let c = match self.cursors.get(&key) {
            Some(c) => *c,
            None => {
                let c = match system {
                    // SAFETY: a valid SDL_SystemCursor value; current owner.
                    Some(s) => unsafe { m::SDL_CreateSystemCursor(m::SDL_SystemCursor(s)) },
                    None => {
                        if width <= 0 || height <= 0 || argb.len() < (4 * width * height) as usize {
                            return Err("cursor image size".into());
                        }
                        let mut pixels = argb.to_vec();
                        // SAFETY: `pixels` outlives the surface, which SDL
                        // copies into the cursor before it is destroyed.
                        let surf = unsafe {
                            sdl3_sys::surface::SDL_CreateSurfaceFrom(
                                width,
                                height,
                                sdl3_sys::pixels::SDL_PIXELFORMAT_ARGB8888,
                                pixels.as_mut_ptr().cast(),
                                4 * width,
                            )
                        };
                        if surf.is_null() {
                            return Err(last_error());
                        }
                        // SAFETY: a live surface; the cursor copies it.
                        let c = unsafe { m::SDL_CreateColorCursor(surf, hot.0, hot.1) };
                        // SAFETY: the surface made above, no longer used.
                        unsafe { sdl3_sys::surface::SDL_DestroySurface(surf) };
                        c
                    }
                };
                if c.is_null() {
                    return Err(last_error());
                }
                self.cursors.insert(key, c);
                c
            }
        };
        // SAFETY: a live SDL cursor this owner made.
        if unsafe { m::SDL_SetCursor(c) } { Ok(()) } else { Err(last_error()) }
    }

    /// Show or hide the cursor over the process's surfaces (ShowCursor's
    /// count, D369).
    pub fn show_cursor(&mut self, show: bool) -> Result<(), String> {
        let ok = if show {
            // SAFETY: current original-main owner.
            unsafe { sdl3_sys::mouse::SDL_ShowCursor() }
        } else {
            // SAFETY: current original-main owner.
            unsafe { sdl3_sys::mouse::SDL_HideCursor() }
        };
        if ok { Ok(()) } else { Err(last_error()) }
    }

    /// Warp the pointer to (`x`, `y`) of window `id`, its logical units in
    /// fixed point (M9 Task 28, D432: `wp_pointer_warp_v1` on the surface
    /// the pointer is over; SDL reports the motion).
    pub fn warp_mouse(&mut self, id: u64, x: i32, y: i32) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let f = |v: i32| (f64::from(v) / f64::from(FIXED_ONE)) as f32;
        // SAFETY: live SDL window, current original-main owner.
        unsafe { sdl3_sys::mouse::SDL_WarpMouseInWindow(p, f(x), f(y)) };
        Ok(())
    }

    /// Confine the pointer to `rect` (x, y, width, height in window `id`'s
    /// logical units), or end the confinement (D432: pointer constraints,
    /// made by SDL only while the window has the keyboard focus).
    pub fn mouse_rect(&mut self, id: u64, rect: Option<(i32, i32, i32, i32)>) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let r = rect.map(|(x, y, w, h)| sdl3_sys::rect::SDL_Rect { x, y, w, h });
        let at = r.as_ref().map_or(std::ptr::null(), |r| r as *const _);
        // SAFETY: live SDL window, current original-main owner; `r` outlives the call.
        if unsafe { sdl3_sys::video::SDL_SetWindowMouseRect(p, at) } { Ok(()) } else { Err(last_error()) }
    }

    /// Let the screen saver run, or inhibit it (and the display's idle
    /// blanking) while a guest thread keeps the display on (D436). Before
    /// video is initialized the choice is kept and applied then.
    pub fn set_screen_saver(&mut self, allow: bool) -> Result<(), String> {
        self.screen_saver = allow;
        if !self.video {
            return Ok(());
        }
        let ok = if allow {
            // SAFETY: video is initialized on this owner thread.
            unsafe { sdl3_sys::video::SDL_EnableScreenSaver() }
        } else {
            // SAFETY: video is initialized on this owner thread.
            unsafe { sdl3_sys::video::SDL_DisableScreenSaver() }
        };
        if ok { Ok(()) } else { Err(last_error()) }
    }

    /// SDL relative mouse mode on or off for window `id` (D432).
    pub fn relative_mouse(&mut self, id: u64, on: bool) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current original-main owner.
        if unsafe { sdl3_sys::mouse::SDL_SetWindowRelativeMouseMode(p, on) } { Ok(()) } else { Err(last_error()) }
    }

    /// Free the SDL cursor of a destroyed cursor object.
    pub fn free_cursor(&mut self, key: u64) {
        if let Some(c) = self.cursors.remove(&key) {
            // SAFETY: a cursor this owner made; SDL keeps the current cursor
            // valid by falling back to its default when it is destroyed.
            unsafe { sdl3_sys::mouse::SDL_DestroyCursor(c) };
        }
    }

    /// Offer the selection with these MIME types (M9 Task 26, D368). SDL
    /// asks the clipboard provider for the bytes on this thread when a peer
    /// reads; the provider answers from a snapshot and never runs guest code.
    pub fn offer_clipboard(&mut self, mimes: &[String]) -> Result<(), String> {
        let mimes: Vec<std::ffi::CString> =
            mimes.iter().filter_map(|m| std::ffi::CString::new(m.as_str()).ok()).collect();
        let ptrs: Vec<*const std::ffi::c_char> = mimes.iter().map(|m| m.as_ptr()).collect();
        let offer = Box::into_raw(Box::new(Offer { _mimes: mimes, last: Vec::new() }));
        // SAFETY: the callbacks match SDL's types; `offer` stays alive until
        // SDL calls the cleanup callback (or the call fails, below); the MIME
        // strings are copied by SDL.
        let ok = unsafe {
            sdl3_sys::clipboard::SDL_SetClipboardData(
                Some(clipboard_data),
                Some(clipboard_cleanup),
                offer.cast(),
                ptrs.as_ptr(),
                ptrs.len(),
            )
        };
        if !ok {
            // SAFETY: SDL did not take `offer`.
            drop(unsafe { Box::from_raw(offer) });
            return Err(last_error());
        }
        Ok(())
    }

    /// Another client's selection for `mime` (SDL reads the peer's pipe,
    /// bounded by its own timeout).
    pub fn clipboard_data(&mut self, mime: &str) -> Result<Vec<u8>, String> {
        let m = std::ffi::CString::new(mime).map_err(|_| "NUL in MIME type")?;
        let mut size = 0usize;
        // SAFETY: a valid C string and size pointer; current owner.
        let p = unsafe { sdl3_sys::clipboard::SDL_GetClipboardData(m.as_ptr(), &mut size) };
        if p.is_null() {
            return Err(last_error());
        }
        // SAFETY: SDL returned `size` readable bytes it allocated.
        let v = unsafe { std::slice::from_raw_parts(p.cast::<u8>(), size) }.to_vec();
        // SAFETY: memory SDL allocated for the caller.
        unsafe { sdl3_sys::stdinc::SDL_free(p) };
        Ok(v)
    }

    /// The process's app identity (M9 Task 26, D375): SDL reads the app id
    /// when it makes each toplevel, so this comes before the first window;
    /// the name and version are SDL's app metadata.
    pub fn set_identity(&mut self, app_id: &str, name: &str, version: &str) -> Result<(), String> {
        let c = |s: &str| std::ffi::CString::new(s.replace('\0', "")).map_err(|_| "NUL in identity".to_string());
        let (id, name, version) = (c(app_id)?, c(name)?, c(version)?);
        // SAFETY: valid C strings, copied by SDL before the calls return;
        // current original-main owner.
        let ok = unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_APP_ID, id.as_ptr()) }
            && unsafe {
                sdl3_sys::init::SDL_SetAppMetadata(
                    name.as_ptr(),
                    if version.is_empty() { std::ptr::null() } else { version.as_ptr() },
                    id.as_ptr(),
                )
            };
        if ok { Ok(()) } else { Err(last_error()) }
    }

    /// Window `id`'s icon (D375): `images` as (width, height, ARGB pixels
    /// top-down, 0xAARRGGBB little-endian), the smallest first; the others
    /// are SDL's alternate images for higher scales. SDL keeps a copy and
    /// gives it to the toplevel when it is shown; without the compositor's
    /// `xdg-toplevel-icon-v1` it fails with an error naming the protocol.
    pub fn set_window_icon(&mut self, id: u64, images: &[(i32, i32, Vec<u8>)]) -> Result<(), String> {
        use sdl3_sys::surface as sf;
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let mut pixels: Vec<Vec<u8>> = Vec::new();
        let mut surfaces = Vec::new();
        for (w, h, argb) in images {
            if *w <= 0 || *h <= 0 || argb.len() < (4 * w * h) as usize {
                continue;
            }
            pixels.push(argb.clone());
            let buf = pixels.last_mut().expect("pushed");
            // SAFETY: `buf` outlives the surface, destroyed below before
            // `pixels` drops; SDL copies the icon when it is set.
            let s = unsafe {
                sf::SDL_CreateSurfaceFrom(
                    *w,
                    *h,
                    sdl3_sys::pixels::SDL_PIXELFORMAT_ARGB8888,
                    buf.as_mut_ptr().cast(),
                    4 * w,
                )
            };
            if !s.is_null() {
                surfaces.push(s);
            }
        }
        let Some(&main) = surfaces.first() else { return Err("no icon image".into()) };
        for &alt in &surfaces[1..] {
            // SAFETY: live surfaces this call made; SDL takes a reference.
            unsafe { sf::SDL_AddSurfaceAlternateImage(main, alt) };
        }
        // SAFETY: live SDL window and surface, current original-main owner.
        let ok = unsafe { sdl3_sys::video::SDL_SetWindowIcon(p, main) };
        let err = if ok { None } else { Some(last_error()) };
        for s in surfaces {
            // SAFETY: surfaces this call made, no longer used here.
            unsafe { sf::SDL_DestroySurface(s) };
        }
        drop(pixels);
        err.map_or(Ok(()), Err)
    }

    /// Window `id`'s title (a window's text, D344); text after a NUL is
    /// left out.
    pub fn set_title(&mut self, id: u64, title: &str) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let title = std::ffi::CString::new(title.split('\0').next().unwrap_or("")).map_err(|_| "NUL in title")?;
        // SAFETY: live SDL window, current original-main owner; the title is
        // copied by SDL before the call returns.
        if unsafe { sdl3_sys::video::SDL_SetWindowTitle(p, title.as_ptr()) } { Ok(()) } else { Err(last_error()) }
    }

    /// Compositor fullscreen on or off: the desktop mode, never a display
    /// mode change (D342), on display `display` when it is not 0 (D824).
    /// SDL takes the fullscreen output from a pending display, which a
    /// position centred on that display sets (Wayland cannot move a
    /// toplevel, so the position itself is refused, and a fullscreen
    /// window is moved to the display); the window then fullscreens there
    /// (`xdg_toplevel.set_fullscreen` with that output).
    ///
    /// `mode` is the size of the mode the program set there, when it is not
    /// the output's own (D1205): the window becomes that size and the
    /// compositor scales it to the output (SDL's `wp_viewport`); the output's
    /// mode never changes. A last [`WindowEvent::Size`] tells the window's
    /// size, which SDL does not report when it stays the same.
    pub fn set_fullscreen(&mut self, id: u64, on: bool, display: u32, mode: Option<(i32, i32)>) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let mode = if on { mode.and_then(|size| fullscreen_mode(p, display, size)) } else { None };
        // SAFETY: live SDL window, current owner.
        let flags = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) };
        if on && flags & sdl3_sys::video::SDL_WINDOW_FULLSCREEN != 0 {
            // A window already fullscreen on another display leaves
            // fullscreen first: SDL takes a second fullscreen request as
            // done, so the window would stay where it is (D1020).
            // SAFETY: as above.
            let now = unsafe { sdl3_sys::video::SDL_GetDisplayForWindow(p) };
            let elsewhere = display != 0 && now != display;
            // So does one shown in a mode of another shape: a compositor may
            // answer the smaller picture with a configure of that size, which
            // SDL would fit the next mode into (sway 1.12, D1205).
            // SAFETY: as above.
            let shown = unsafe { sdl3_sys::video::SDL_GetWindowFullscreenMode(p) };
            // SAFETY: SDL's mode of the window or null, read at once.
            let shown = unsafe { shown.as_ref() }.map(|m| (m.w, m.h));
            let reshaped = shown.is_some_and(|s| mode.as_ref().is_none_or(|m| !same_shape(s, (m.w, m.h))));
            if elsewhere || reshaped {
                self.place_picture(id, Some(None));
                // SAFETY: as above.
                unsafe { sdl3_sys::video::SDL_SetWindowFullscreen(p, false) };
                // The compositor applies the change before the next one, or
                // SDL folds the two into none.
                // SAFETY: as above.
                unsafe { sdl3_sys::video::SDL_SyncWindow(p) };
            }
        }
        // SAFETY: live SDL window, current owner; the mode is copied, and NULL
        // is the desktop mode.
        unsafe {
            sdl3_sys::video::SDL_SetWindowFullscreenMode(p, mode.as_ref().map_or(std::ptr::null(), std::ptr::from_ref))
        };
        if on && display != 0 {
            let at = (sdl3_sys::video::SDL_WINDOWPOS_CENTERED_MASK | (display & 0xFFFF)) as i32;
            // SAFETY: as above. The result is not looked at: a toplevel's
            // position is refused on Wayland, after the pending display is set.
            unsafe { sdl3_sys::video::SDL_SetWindowPosition(p, at, at) };
        }
        // SAFETY: as above.
        if !unsafe { sdl3_sys::video::SDL_SetWindowFullscreen(p, on) } {
            return Err(last_error());
        }
        if let Some(mode) = &mode {
            // Asked after the request and before the compositor's answer: a
            // commit in between already belongs to the fullscreen window, whose
            // size is the output's (sway answers another one with that size).
            let picture = output_size(p, display).map(|output| bars::Picture::new(output, (mode.w, mode.h)));
            self.place_picture(id, Some(picture));
            if let Ok((_, _, lw, lh, pw, ph)) = self.window_place(id) {
                self.events.push(WindowEvent::Size(id, lw, lh, pw, ph));
            }
        } else {
            if self.bars.corner(id) != (0, 0) {
                // Until the compositor's answer the window has the output's
                // size: a frame of it would be larger than the picture was,
                // which sway takes for the size a floating window wants.
                // SAFETY: as above.
                unsafe { sdl3_sys::video::SDL_SyncWindow(p) };
            }
            self.place_picture(id, None);
        }
        Ok(())
    }

    /// The mode window `p` is fullscreen in and its picture on the output;
    /// `None` for a window that shows its own size.
    fn shown_in_mode(&self, p: *mut sdl3_sys::video::SDL_Window) -> Option<((i32, i32), bars::Picture)> {
        // SAFETY: live SDL window, current owner.
        let flags = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) };
        if flags & sdl3_sys::video::SDL_WINDOW_FULLSCREEN == 0 {
            return None;
        }
        // SAFETY: as above.
        let mode = unsafe { sdl3_sys::video::SDL_GetWindowFullscreenMode(p) };
        // SAFETY: SDL's mode of the window or null, read at once.
        let mode = unsafe { mode.as_ref() }.map(|m| (m.w, m.h))?;
        Some((mode, bars::Picture::new(output_size(p, 0)?, mode)))
    }

    /// Put window `id`'s picture in the middle of the output, on black, when
    /// it is a smaller mode's of another shape (D1228); after each change of
    /// its size or state, or with `asked` for a state just asked for: a
    /// mode's picture, or the window's own size.
    fn place_picture(&mut self, id: u64, asked: Option<Option<bars::Picture>>) {
        let Some(&p) = self.windows.get(&id) else { return };
        if self.popups.contains_key(&id) {
            return;
        }
        let picture = asked.unwrap_or_else(|| self.shown_in_mode(p).map(|(_, picture)| picture));
        // SAFETY: as above; the properties live as long as the window.
        let props = unsafe { sdl3_sys::video::SDL_GetWindowProperties(p) };
        let pointer = |name: *const std::ffi::c_char| {
            // SAFETY: a valid properties id and SDL's static property name.
            std::ptr::NonNull::new(unsafe {
                sdl3_sys::properties::SDL_GetPointerProperty(props, name, std::ptr::null_mut())
            })
        };
        let (Some(display), Some(surface)) = (
            pointer(sdl3_sys::video::SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER),
            pointer(sdl3_sys::video::SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER),
        ) else {
            // Another video driver.
            return;
        };
        // SAFETY: SDL's live objects of the window; `destroy_window` and
        // `shutdown` tell the bars before SDL destroys them.
        if let Err(e) = unsafe { self.bars.show(id, bars::Objects { display, surface }, picture) } {
            self.events.push(WindowEvent::Error(id, e));
        }
    }

    /// Decorations on or off (D824): a Windows window without a caption
    /// gets no title bar or border from the compositor.
    pub fn set_bordered(&mut self, id: u64, on: bool) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current owner.
        if unsafe { sdl3_sys::video::SDL_SetWindowBordered(p, on) } { Ok(()) } else { Err(last_error()) }
    }

    /// Ask the compositor to minimize (1), maximize (2) or restore (0).
    pub fn set_state(&mut self, id: u64, state: u32) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        let ok = match state {
            // SAFETY: live SDL window, current owner.
            1 => unsafe { sdl3_sys::video::SDL_MinimizeWindow(p) },
            // SAFETY: as above.
            2 => unsafe { sdl3_sys::video::SDL_MaximizeWindow(p) },
            // SAFETY: as above.
            _ => unsafe { sdl3_sys::video::SDL_RestoreWindow(p) },
        };
        if ok { Ok(()) } else { Err(last_error()) }
    }

    /// Window `id`'s state: 1 minimized, 2 maximized, 4 fullscreen.
    pub fn window_state(&mut self, id: u64) -> Result<u32, String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current owner.
        let f = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) };
        use sdl3_sys::video::{SDL_WINDOW_FULLSCREEN, SDL_WINDOW_MAXIMIZED, SDL_WINDOW_MINIMIZED};
        Ok(u32::from(f.0 & SDL_WINDOW_MINIMIZED.0 != 0)
            | (u32::from(f.0 & SDL_WINDOW_MAXIMIZED.0 != 0) << 1)
            | (u32::from(f.0 & SDL_WINDOW_FULLSCREEN.0 != 0) << 2))
    }

    /// Where window `id` is: its display, that display's scale in
    /// thousandths, its logical and its pixel size.
    pub fn window_place(&mut self, id: u64) -> Result<(u32, u32, i32, i32, i32, i32), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window, current owner.
        let d = unsafe { sdl3_sys::video::SDL_GetDisplayForWindow(p) };
        // SAFETY: as above.
        let scale = unsafe { sdl3_sys::video::SDL_GetWindowDisplayScale(p) };
        let (mut w, mut h, mut pw, mut ph) = (0, 0, 0, 0);
        // SAFETY: live window, valid int outputs.
        unsafe { sdl3_sys::video::SDL_GetWindowSize(p, &mut w, &mut h) };
        // SAFETY: as above.
        unsafe { sdl3_sys::video::SDL_GetWindowSizeInPixels(p, &mut pw, &mut ph) };
        Ok((d.0, (f64::from(scale) * 1000.0).round().max(1.0) as u32, w, h, pw, ph))
    }

    /// The refresh rate of window `id`'s display, in thousandths of a hertz; 0
    /// when SDL does not know it.
    fn window_refresh(&self, id: u64) -> u32 {
        let Some(&p) = self.windows.get(&id) else { return 0 };
        // SAFETY: live SDL window, current owner.
        let d = unsafe { sdl3_sys::video::SDL_GetDisplayForWindow(p) };
        // SAFETY: SDL refuses an id it does not know; the mode is SDL's, read
        // at once.
        let mode = unsafe { sdl3_sys::video::SDL_GetDesktopDisplayMode(d) };
        // SAFETY: null, or a mode SDL keeps for the display's lifetime.
        unsafe { mode.as_ref() }.map_or(0, |m| (f64::from(m.refresh_rate) * 1000.0).round() as u32)
    }

    /// Every display SDL knows: logical position and size, usable part,
    /// pixel size, scale, refresh rate, name, primary (M9 Task 25, D340).
    pub fn displays(&mut self) -> Result<Vec<DisplayInfo>, String> {
        self.initialize_video()?;
        let mut n = 0;
        // SAFETY: video is initialized on this owner thread; SDL allocates the array.
        let list = unsafe { sdl3_sys::video::SDL_GetDisplays(&mut n) };
        if list.is_null() {
            return Err(last_error());
        }
        // SAFETY: as above, no arguments.
        let primary = unsafe { sdl3_sys::video::SDL_GetPrimaryDisplay() };
        let mut out = Vec::new();
        // SAFETY: SDL returned `n` initialized ids at `list`, freed below.
        let ids = unsafe { std::slice::from_raw_parts(list, n.max(0) as usize) }.to_vec();
        for id in ids {
            let mut b = sdl3_sys::rect::SDL_Rect { x: 0, y: 0, w: 0, h: 0 };
            let mut u = b;
            // SAFETY: valid display id and output rectangle.
            let ok = unsafe { sdl3_sys::video::SDL_GetDisplayBounds(id, &mut b) };
            // SAFETY: as above.
            let usable = unsafe { sdl3_sys::video::SDL_GetDisplayUsableBounds(id, &mut u) };
            if !ok {
                continue;
            }
            // SAFETY: valid display id; the mode is SDL's, read at once.
            let mode = unsafe { sdl3_sys::video::SDL_GetDesktopDisplayMode(id) };
            let (density, refresh) = if mode.is_null() {
                (1.0f32, 0.0f32)
            } else {
                // SAFETY: non-null mode SDL keeps for the display's lifetime.
                let m = unsafe { &*mode };
                // While a fullscreen window has a mode of its own, SDL's
                // bounds are that mode's (D1205); the output is as before.
                if (u.x, u.y, u.w, u.h) == (b.x, b.y, b.w, b.h) {
                    (u.w, u.h) = (m.w, m.h);
                }
                (b.w, b.h) = (m.w, m.h);
                (m.pixel_density, m.refresh_rate)
            };
            let density = if density > 0.0 { density } else { 1.0 };
            // SAFETY: valid display id; SDL owns the string.
            let name = c_string(unsafe { sdl3_sys::video::SDL_GetDisplayName(id) });
            out.push(DisplayInfo {
                id: id.0,
                name,
                x: b.x,
                y: b.y,
                w: b.w,
                h: b.h,
                usable: if usable { [u.x, u.y, u.w, u.h] } else { [b.x, b.y, b.w, b.h] },
                pixels: (
                    (f64::from(b.w) * f64::from(density)).round() as i32,
                    (f64::from(b.h) * f64::from(density)).round() as i32,
                ),
                scale_milli: (f64::from(density) * 1000.0).round() as u32,
                refresh_mhz: (f64::from(refresh) * 1000.0).round() as u32,
                primary: id == primary,
                compositor_primary: false,
            });
        }
        // SAFETY: the array SDL allocated above.
        unsafe { sdl3_sys::stdinc::SDL_free(list.cast()) };
        // The primary KWin announces (D947), else XWayland's RandR primary
        // (D950), read on this owner thread.
        let display = self.wayland_display().unwrap_or(0) as *mut std::ffi::c_void;
        let announced = output_order::query(display);
        let outputs = announced.as_ref().map_or(&[][..], |a| &a.outputs[..]);
        let found = {
            let shown: Vec<(&str, i32, i32)> = out.iter().map(|d| (d.name.as_str(), d.x, d.y)).collect();
            announced
                .as_ref()
                .and_then(|a| a.order.as_ref()?.first())
                .and_then(|p| output_order::primary_index(&shown, outputs, p))
                .or_else(|| xwayland::primary_index(&shown, outputs, &xwayland::query()?))
        };
        if let Some(i) = found {
            out[i].compositor_primary = true;
        }
        Ok(out)
    }

    /// The primary display's desktop mode: width, height and refresh rate.
    pub fn display(&mut self) -> Result<(i32, i32, i32), String> {
        self.initialize_video()?;
        // SAFETY: video is initialized on this owner thread.
        let id = unsafe { sdl3_sys::video::SDL_GetPrimaryDisplay() };
        // SAFETY: as above; the mode pointer is SDL's, read at once.
        let mode = unsafe { sdl3_sys::video::SDL_GetDesktopDisplayMode(id) };
        if mode.is_null() {
            return Err(last_error());
        }
        // SAFETY: non-null mode SDL keeps for the display's lifetime.
        let m = unsafe { &*mode };
        Ok((m.w, m.h, m.refresh_rate.round() as i32))
    }

    pub fn destroy_window(&mut self, id: u64) {
        // A window a Vulkan surface holds keeps its wl_surface, which the
        // driver uses, until its release (D761): hidden now, destroyed by
        // `wsi_release`.
        if self.wsi.contains(&id) {
            let _ = self.show_window(id, false, false);
            self.wsi_doomed.insert(id);
            return;
        }
        // SDL destroys the window's popups with it: forget them first.
        let mut gone = vec![id];
        let mut i = 0;
        while i < gone.len() {
            let parent = gone[i];
            let kids: Vec<u64> = self.popups.iter().filter(|(_, p)| **p == parent).map(|(k, _)| *k).collect();
            for k in kids {
                self.popups.remove(&k);
                if k != id {
                    self.windows.remove(&k);
                }
                gone.push(k);
            }
            i += 1;
        }
        self.popups.remove(&id);
        self.wsi.remove(&id);
        // The presenter lets go of the surfaces before SDL destroys them
        // (D1031); presents that failed after the reported one are counted.
        for k in &gone {
            if let Some(m) = self.shm.forget(*k) {
                self.events.push(WindowEvent::Error(*k, m));
            }
            self.bars.forget(*k);
        }
        if let Some(p) = self.windows.remove(&id) {
            // SAFETY: uniquely owned live window removed before destruction.
            unsafe { sdl3_sys::video::SDL_DestroyWindow(p) };
        }
    }
    /// Give window `id` to a Vulkan surface (M10, D754 "Acquire"): GDI's
    /// frame is no longer presented (the wl_shm presenter's buffers for it
    /// are suspended, D1031), and the window's Wayland objects and size are
    /// returned for `vkCreateWaylandSurfaceKHR`. Asking again for a window
    /// already given answers the same.
    pub fn wsi_acquire(&mut self, id: u64) -> Result<WsiWindow, String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        if self.popups.contains_key(&id) {
            return Err("a popup window has no surface of its own".into());
        }
        if self.wsi_doomed.contains(&id) {
            return Err("the window is being destroyed".into());
        }
        // SAFETY: live SDL window owned by this token, on its thread; the
        // properties live as long as the window.
        let props = unsafe { sdl3_sys::video::SDL_GetWindowProperties(p) };
        let pointer = |name: *const std::ffi::c_char| {
            // SAFETY: a valid properties id and SDL's static property name.
            let p = unsafe { sdl3_sys::properties::SDL_GetPointerProperty(props, name, std::ptr::null_mut()) };
            p as u64
        };
        let display = pointer(sdl3_sys::video::SDL_PROP_WINDOW_WAYLAND_DISPLAY_POINTER);
        let surface = pointer(sdl3_sys::video::SDL_PROP_WINDOW_WAYLAND_SURFACE_POINTER);
        if display == 0 || surface == 0 {
            return Err("the window has no Wayland surface".into());
        }
        self.wsi.insert(id);
        // SAFETY: live SDL window owned by this token, on its thread.
        let hidden = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) }.0 & sdl3_sys::video::SDL_WINDOW_HIDDEN.0 != 0;
        let refresh = self.window_refresh(id);
        // No commit of ours until the release (D754, D1031).
        self.shm.suspend(id);
        // SAFETY: SDL's live wl_display and window `id`'s live wl_surface.
        // `wsi_release` closes the pacing before SDL destroys the surface,
        // which waits for it (D761), and `shutdown` before video quits.
        unsafe { frame_pace::open(id, display, surface, hidden, refresh) };
        Ok(WsiWindow { display, surface, size: self.wsi_size(p) })
    }

    /// Window `id`'s drawable size, scale and minimized state, as a Vulkan
    /// surface sees them (D754 "Size and scale").
    pub fn wsi_size_of(&mut self, id: u64) -> Result<WsiSize, String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        Ok(self.wsi_size(p))
    }

    fn wsi_size(&self, p: *mut sdl3_sys::video::SDL_Window) -> WsiSize {
        let (mut w, mut h) = (0, 0);
        // SAFETY: live SDL window on its owner thread, two valid outputs.
        unsafe { sdl3_sys::video::SDL_GetWindowSizeInPixels(p, &mut w, &mut h) };
        // SAFETY: as above.
        let scale = unsafe { sdl3_sys::video::SDL_GetWindowDisplayScale(p) };
        // SAFETY: as above.
        let flags = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) };
        WsiSize {
            width: w.max(0) as u32,
            height: h.max(0) as u32,
            scale_milli: (scale.max(0.0) * 1000.0).round() as u32,
            minimized: flags.0 & sdl3_sys::video::SDL_WINDOW_MINIMIZED.0 != 0,
        }
    }

    /// Give window `id` back to GDI (D754 "Release"): the platform owner
    /// presents its frame again. With `destroy` the window was destroyed
    /// while held, and its native destruction happens now; so it does for a
    /// window whose destruction waited for this release.
    pub fn wsi_release(&mut self, id: u64, destroy: bool) {
        self.wsi.remove(&id);
        frame_pace::close(id);
        let doomed = self.wsi_doomed.remove(&id);
        if destroy || doomed {
            self.destroy_window(id);
        } else {
            // GDI's again: the runtime presents the whole frame next (D1031).
            self.shm.resume(id);
        }
    }

    /// SDL's own `wl_display` (`SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER`),
    /// for Vulkan's presentation support; 0 without video.
    pub fn wayland_display(&mut self) -> Result<u64, String> {
        self.initialize_video()?;
        // SAFETY: video was initialized on this owner thread.
        let global = unsafe { sdl3_sys::properties::SDL_GetGlobalProperties() };
        // SAFETY: SDL's global properties and its static property name.
        let p = unsafe {
            sdl3_sys::properties::SDL_GetPointerProperty(
                global,
                sdl3_sys::video::SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER,
                std::ptr::null_mut(),
            )
        };
        Ok(p as u64)
    }

    pub fn drain_window_events(&mut self) -> Vec<WindowEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn pump(&mut self) {
        debug_assert_eq!(self.tid, crate::thread::gettid());
        // Gamepads (D454) and audio (D467) are pumped with or without video.
        if self.video || self.gamepad.is_some() || self.audio.is_some() {
            let mut displays = false;
            if self.video && !self.keymap_sent {
                self.keymap_sent = true;
                self.events.push(WindowEvent::Keymap(keymap()));
            }
            // The poll's last event was a key-down: a text event right after
            // it is that key's text (D406).
            let mut after_key_down = false;
            loop {
                let mut event = std::mem::MaybeUninit::<sdl3_sys::events::SDL_Event>::uninit();
                // SAFETY: valid writable event storage; only this owner consumes SDL events.
                if !unsafe { sdl3_sys::events::SDL_PollEvent(event.as_mut_ptr()) } {
                    break;
                }
                // SAFETY: SDL_PollEvent returned true and initialized this event.
                let event = unsafe { event.assume_init() };
                // SAFETY: the event type is the common initial field of every union variant.
                let kind = unsafe { event.r#type };
                use sdl3_sys::events::*;
                if self.gamepad_event(kind, &event) || self.audio_event(kind, &event) {
                    continue;
                }
                let key_down = std::mem::replace(&mut after_key_down, false);
                if kind == SDL_EVENT_KEY_DOWN.0 || kind == SDL_EVENT_KEY_UP.0 {
                    // SAFETY: the type above identifies an SDL_KeyboardEvent.
                    let k = unsafe { event.key };
                    after_key_down = k.down;
                    self.events.push(WindowEvent::Key {
                        id: self.window_of(k.windowID),
                        raw: k.raw,
                        scancode: k.scancode.0 as u32,
                        key: k.key.0,
                        mods: k.r#mod.0,
                        down: k.down,
                        repeat: k.repeat,
                        // SDL_ResetKeyboard's key-ups when the focus leaves
                        // (D406): no time, no keyboard, no raw code.
                        reset: !k.down && k.timestamp == 0 && k.which == 0 && k.raw == 0,
                    });
                    continue;
                }
                if kind == SDL_EVENT_TEXT_INPUT.0 {
                    // SAFETY: the type above identifies an SDL_TextInputEvent.
                    let t = unsafe { event.text };
                    self.events.push(WindowEvent::Text {
                        id: self.window_of(t.windowID),
                        text: owned_text(t.text),
                        from_key: key_down,
                    });
                    continue;
                }
                if kind == SDL_EVENT_TEXT_EDITING.0 {
                    // SAFETY: the type above identifies an SDL_TextEditingEvent.
                    let t = unsafe { event.edit };
                    self.events.push(WindowEvent::Editing {
                        id: self.window_of(t.windowID),
                        text: owned_text(t.text),
                        start: t.start,
                        length: t.length,
                    });
                    continue;
                }
                if kind == SDL_EVENT_KEYMAP_CHANGED.0 {
                    self.events.push(WindowEvent::Keymap(keymap()));
                    continue;
                }
                if kind == SDL_EVENT_KEYBOARD_ADDED.0 || kind == SDL_EVENT_KEYBOARD_REMOVED.0 {
                    // SAFETY: video is initialized and this is its owner thread.
                    let present =
                        kind == SDL_EVENT_KEYBOARD_ADDED.0 || unsafe { sdl3_sys::keyboard::SDL_HasKeyboard() };
                    self.events.push(WindowEvent::Keyboard(present));
                    continue;
                }
                if kind == SDL_EVENT_WINDOW_SHOWN.0 {
                    // SDL shows popups by itself after their parent's commit:
                    // their next commit is whole (D1031).
                    // SAFETY: the type above identifies an SDL_WindowEvent.
                    let w = unsafe { event.window };
                    let id = self.window_of(w.windowID);
                    self.shm.reset(id);
                    continue;
                }
                if let Some(e) = self.pointer_event(kind, &event) {
                    self.events.push(e);
                    continue;
                }
                if (SDL_EVENT_DISPLAY_FIRST.0..=SDL_EVENT_DISPLAY_LAST.0).contains(&kind) {
                    displays = true;
                    continue;
                }
                if kind == SDL_EVENT_CLIPBOARD_UPDATE.0 {
                    // SAFETY: the type above identifies an SDL_ClipboardEvent.
                    let c = unsafe { event.clipboard };
                    let mut mimes = Vec::new();
                    for i in 0..c.num_mime_types.max(0) as usize {
                        // SAFETY: SDL gives an array of num_mime_types
                        // entries, alive until the next event poll.
                        let at = unsafe { c.mime_types.add(i) };
                        // SAFETY: `at` is inside that array.
                        let m = unsafe { *at };
                        if !m.is_null() {
                            // SAFETY: a NUL-terminated string from SDL.
                            mimes.push(unsafe { std::ffi::CStr::from_ptr(m) }.to_string_lossy().into_owned());
                        }
                    }
                    self.events.push(WindowEvent::Clipboard { own: c.owner, mimes });
                    continue;
                }
                if kind == SDL_EVENT_WINDOW_ENTER_FULLSCREEN.0 || kind == SDL_EVENT_WINDOW_LEAVE_FULLSCREEN.0 {
                    // SAFETY: the type above identifies an SDL_WindowEvent.
                    let w = unsafe { event.window };
                    self.place_picture(self.window_of(w.windowID), None);
                    continue;
                }
                if kind == SDL_EVENT_WINDOW_CLOSE_REQUESTED.0
                    || kind == SDL_EVENT_WINDOW_EXPOSED.0
                    || kind == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED.0
                    || kind == SDL_EVENT_WINDOW_RESIZED.0
                    || kind == SDL_EVENT_WINDOW_DISPLAY_CHANGED.0
                    || kind == SDL_EVENT_WINDOW_DISPLAY_SCALE_CHANGED.0
                    || kind == SDL_EVENT_WINDOW_MINIMIZED.0
                    || kind == SDL_EVENT_WINDOW_MAXIMIZED.0
                    || kind == SDL_EVENT_WINDOW_RESTORED.0
                    || kind == SDL_EVENT_WINDOW_FOCUS_GAINED.0
                    || kind == SDL_EVENT_WINDOW_FOCUS_LOST.0
                {
                    // SAFETY: the type above identifies an SDL_WindowEvent variant.
                    let w = unsafe { event.window };
                    let id = self.window_of(w.windowID);
                    if id != 0 {
                        if kind == SDL_EVENT_WINDOW_EXPOSED.0 || kind == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED.0 {
                            self.shm.reset(id);
                            frame_pace::cancel(id);
                        }
                        if kind == SDL_EVENT_WINDOW_CLOSE_REQUESTED.0 {
                            self.events.push(WindowEvent::Close(id));
                        } else if kind == SDL_EVENT_WINDOW_RESIZED.0 || kind == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED.0 {
                            if let Ok((_, _, lw, lh, pw, ph)) = self.window_place(id) {
                                self.events.push(WindowEvent::Size(id, lw, lh, pw, ph));
                            }
                            self.place_picture(id, None);
                            if kind == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED.0 {
                                self.events.push(WindowEvent::Exposed(id));
                            }
                        } else if kind == SDL_EVENT_WINDOW_DISPLAY_CHANGED.0
                            || kind == SDL_EVENT_WINDOW_DISPLAY_SCALE_CHANGED.0
                        {
                            frame_pace::refresh(id, self.window_refresh(id));
                            if let Ok((d, scale, ..)) = self.window_place(id) {
                                self.events.push(WindowEvent::Display(id, d, scale));
                            }
                        } else if kind == SDL_EVENT_WINDOW_MINIMIZED.0 {
                            self.events.push(WindowEvent::State(id, 1));
                        } else if kind == SDL_EVENT_WINDOW_MAXIMIZED.0 {
                            self.events.push(WindowEvent::State(id, 2));
                        } else if kind == SDL_EVENT_WINDOW_RESTORED.0 {
                            self.events.push(WindowEvent::State(id, 0));
                        } else if kind == SDL_EVENT_WINDOW_FOCUS_GAINED.0 {
                            self.events.push(WindowEvent::Focus(id, true));
                            // The locks as the compositor has them now: one
                            // changed while another client had the keyboard
                            // shows only here (D419).
                            // SAFETY: video is initialized and this is its owner thread.
                            let mods = unsafe { sdl3_sys::keyboard::SDL_GetModState() };
                            self.events.push(WindowEvent::Locks(mods.0 & LOCKS));
                        } else if kind == SDL_EVENT_WINDOW_FOCUS_LOST.0 {
                            self.events.push(WindowEvent::Focus(id, false));
                        } else {
                            // Exposed: the platform presents the window's
                            // frame again.
                            self.events.push(WindowEvent::Exposed(id));
                        }
                    }
                }
            }
            // The releases this pump read for the presenter's queue (D1031);
            // a broken connection is reported by each window's next present.
            let _ = self.shm.dispatch();
            self.bars.dispatch();
            self.gamepads_polled();
            self.audio_polled();
            // The display list as it is now, read here on the owner thread.
            if displays {
                for &id in &self.wsi {
                    frame_pace::refresh(id, self.window_refresh(id));
                }
                if let Ok(list) = self.displays() {
                    self.events.push(WindowEvent::Displays(list));
                }
            }
        }
    }

    /// SDL's pointer events as owned values (M9 Task 28, D429); `None` for
    /// any other event.
    fn pointer_event(&self, kind: u32, event: &sdl3_sys::events::SDL_Event) -> Option<WindowEvent> {
        use sdl3_sys::events::*;
        if kind == SDL_EVENT_MOUSE_MOTION.0 {
            // SAFETY: the type above identifies an SDL_MouseMotionEvent.
            let m = unsafe { event.motion };
            let id = self.window_of(m.windowID);
            // Only in relative mode are the deltas the relative pointer's
            // unaccelerated ones (D429).
            let relative = self.windows.get(&id).is_some_and(|p| {
                // SAFETY: a live SDL window of this owner, on its thread.
                unsafe { sdl3_sys::mouse::SDL_GetWindowRelativeMouseMode(*p) }
            });
            return Some(WindowEvent::PointerMotion {
                id,
                x: fixed(m.x),
                y: fixed(m.y),
                dx: fixed(m.xrel),
                dy: fixed(m.yrel),
                relative,
                source: source(m.which),
            });
        }
        if kind == SDL_EVENT_MOUSE_BUTTON_DOWN.0 || kind == SDL_EVENT_MOUSE_BUTTON_UP.0 {
            // SAFETY: the type above identifies an SDL_MouseButtonEvent.
            let b = unsafe { event.button };
            // SDL's 1 to 5 are left, middle, right, X1, X2; Windows' order
            // is left, right, middle, X1, X2.
            let button = match b.button {
                1 => 0,
                2 => 2,
                3 => 1,
                4 => 3,
                5 => 4,
                _ => return Some(WindowEvent::PointerIgnored),
            };
            return Some(WindowEvent::PointerButton {
                id: self.window_of(b.windowID),
                button,
                down: b.down,
                x: fixed(b.x),
                y: fixed(b.y),
                source: source(b.which),
            });
        }
        if kind == SDL_EVENT_MOUSE_WHEEL.0 {
            // SAFETY: the type above identifies an SDL_MouseWheelEvent.
            let w = unsafe { event.wheel };
            let milli = |v: f32| (f64::from(v) * 1000.0).round() as i32;
            return Some(WindowEvent::PointerWheel {
                id: self.window_of(w.windowID),
                x: fixed(w.mouse_x),
                y: fixed(w.mouse_y),
                wheel_x: milli(w.x),
                wheel_y: milli(w.y),
            });
        }
        if kind == SDL_EVENT_WINDOW_MOUSE_ENTER.0 || kind == SDL_EVENT_WINDOW_MOUSE_LEAVE.0 {
            // SAFETY: the type above identifies an SDL_WindowEvent.
            let w = unsafe { event.window };
            return Some(WindowEvent::PointerFocus {
                id: self.window_of(w.windowID),
                inside: kind == SDL_EVENT_WINDOW_MOUSE_ENTER.0,
            });
        }
        if kind == SDL_EVENT_MOUSE_ADDED.0 || kind == SDL_EVENT_MOUSE_REMOVED.0 {
            // SAFETY: video is initialized and this is its owner thread.
            let present = kind == SDL_EVENT_MOUSE_ADDED.0 || unsafe { sdl3_sys::mouse::SDL_HasMouse() };
            return Some(WindowEvent::Pointers(present));
        }
        None
    }

    /// The id of the window SDL calls `sdl_id`, 0 for none of this owner's.
    fn window_of(&self, sdl_id: sdl3_sys::video::SDL_WindowID) -> u64 {
        self.windows
            .iter()
            .find_map(|(id, p)| {
                // SAFETY: live SDL window owned by this token.
                (unsafe { sdl3_sys::video::SDL_GetWindowID(*p) } == sdl_id).then_some(*id)
            })
            .unwrap_or(0)
    }

    pub fn shutdown(&mut self) {
        frame_pace::close_all();
        let ids: Vec<_> = self.windows.keys().copied().collect();
        for id in ids {
            self.destroy_window(id);
        }
        let keys: Vec<_> = self.cursors.keys().copied().collect();
        for k in keys {
            self.free_cursor(k);
        }
        self.events.clear();
        // Before SDL disconnects the display (D1031).
        let _ = self.shm.teardown();
        self.bars.teardown();
        if self.video {
            // SAFETY: quit exactly the subsystem this owner initialized.
            unsafe { SDL_QuitSubSystem(SDL_INIT_VIDEO) };
            self.video = false;
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.shutdown();
        self.stop_gamepads();
        // The platform closed its streams first (D232 ObjectsDestroyed,
        // D469); `stop_audio` stays safe if one is left.
        self.stop_audio();
        OWNER_TAKEN.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Answers a peer's read of this process's selection: the bytes for a MIME
/// type, from the runtime's snapshot (M9 Task 26, D368).
pub type ClipboardProvider = std::sync::Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

static CLIPBOARD_PROVIDER: std::sync::Mutex<Option<ClipboardProvider>> = std::sync::Mutex::new(None);

/// Install the process's clipboard provider.
pub fn set_clipboard_provider(p: ClipboardProvider) {
    *CLIPBOARD_PROVIDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(p);
}

/// One offer's state: its MIME strings and the last answer, which SDL
/// reads until the next callback or the cleanup.
struct Offer {
    _mimes: Vec<std::ffi::CString>,
    last: Vec<u8>,
}

unsafe extern "C" fn clipboard_data(
    userdata: *mut std::ffi::c_void,
    mime: *const std::ffi::c_char,
    size: *mut usize,
) -> *const std::ffi::c_void {
    // SAFETY: `userdata` is the Offer given to SDL_SetClipboardData, alive
    // until the cleanup; SDL calls this on the owner thread only.
    let offer = unsafe { &mut *userdata.cast::<Offer>() };
    let mime = if mime.is_null() {
        String::new()
    } else {
        // SAFETY: SDL passes a valid NUL-terminated C string.
        unsafe { std::ffi::CStr::from_ptr(mime) }.to_string_lossy().into_owned()
    };
    let provider = CLIPBOARD_PROVIDER.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let bytes = provider.and_then(|p| p(&mime));
    match bytes {
        Some(v) => {
            offer.last = v;
            // SAFETY: SDL's out pointer.
            unsafe { *size = offer.last.len() };
            offer.last.as_ptr().cast()
        }
        None => {
            // SAFETY: SDL's out pointer.
            unsafe { *size = 0 };
            std::ptr::null()
        }
    }
}

unsafe extern "C" fn clipboard_cleanup(userdata: *mut std::ffi::c_void) {
    // SAFETY: the Offer boxed in offer_clipboard; SDL calls this once.
    drop(unsafe { Box::from_raw(userdata.cast::<Offer>()) });
}

/// An SDL event's UTF-8 text, owned; empty for none.
fn owned_text(p: *const std::ffi::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated string from SDL, alive until the next poll.
    unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// SDL's current keymap for the character keys (D407, D413): per USB HID
/// usage, the keycodes at no modifier, Shift and AltGr. Called on the
/// owner thread with video initialized.
fn keymap() -> Vec<(u16, [u32; 3])> {
    use sdl3_sys::keycode::{SDL_KMOD_MODE, SDL_KMOD_NONE, SDL_KMOD_SHIFT};
    // The HID usages of the letters, digits, punctuation keys and the ISO
    // key (the keyboard crate's `scan::HID_CHARACTER_KEYS`; `sys` stays
    // independent of it).
    let usages = (4u16..=39).chain(45..=49).chain(51..=56).chain([100]);
    usages
        .map(|u| {
            let at = |m| {
                // SAFETY: video is initialized on this owner thread; SDL
                // reads its current keymap and returns a value.
                unsafe {
                    sdl3_sys::keyboard::SDL_GetKeyFromScancode(sdl3_sys::scancode::SDL_Scancode(i32::from(u)), m, false)
                }
                .0
            };
            (u, [at(SDL_KMOD_NONE), at(SDL_KMOD_SHIFT), at(SDL_KMOD_MODE)])
        })
        .collect()
}

/// Owned platform input; never contains an SDL or Wayland address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowEvent {
    Close(u64),
    /// A new size: logical width and height, then pixels.
    Size(u64, i32, i32, i32, i32),
    /// Present the window's frame again (handled by the platform owner).
    Exposed(u64),
    Error(u64, String),
    /// The window is on display `.1` (an SDL display id) at scale `.2`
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
    /// A key went down or up (M9 Task 27, D406): the window SDL gave it to
    /// (0 for none), the evdev code, SDL's scancode and keycode, the
    /// modifier bits, SDL's repeat flag, and `reset` for SDL's own key-ups
    /// when the keyboard focus leaves.
    Key {
        id: u64,
        raw: u16,
        scancode: u32,
        key: u32,
        mods: u16,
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
    /// The keymap now (D407, D413): (USB HID usage, keycodes at no
    /// modifier, Shift and AltGr).
    Keymap(Vec<(u16, [u32; 3])>),
    /// A keyboard is present (false when the last one went, D406).
    Keyboard(bool),
    /// SDL's lock bits when a surface gained the keyboard focus (D419):
    /// SDL_KMOD_NUM, SDL_KMOD_CAPS, SDL_KMOD_SCROLL.
    Locks(u16),
    /// The pointer moved (M9 Task 28, D429): the window SDL gave it to (0
    /// for none), the point in its logical units and SDL's deltas, fixed
    /// point with [`FIXED_ONE`] per unit; `relative` when the window is in
    /// SDL relative mode, whose deltas alone are unaccelerated.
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
    /// right and away from the user positive, as SDL reports them.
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

/// The logical size of `display` (0: window `p`'s own) in its own mode.
fn output_size(p: *mut sdl3_sys::video::SDL_Window, display: u32) -> Option<(i32, i32)> {
    let display = if display != 0 {
        sdl3_sys::video::SDL_DisplayID(display)
    } else {
        // SAFETY: live SDL window, current owner.
        unsafe { sdl3_sys::video::SDL_GetDisplayForWindow(p) }
    };
    // SAFETY: SDL refuses an id it does not know; the mode is SDL's, read at
    // once.
    let mode = unsafe { sdl3_sys::video::SDL_GetDesktopDisplayMode(display) };
    // SAFETY: null, or a mode SDL keeps for the display's lifetime.
    unsafe { mode.as_ref() }.map(|m| (m.w, m.h))
}

/// SDL's fullscreen mode for a program's mode of `size` on `display` (0: the
/// window's own); `None` when SDL lists none, which leaves the desktop mode.
fn fullscreen_mode(
    p: *mut sdl3_sys::video::SDL_Window,
    display: u32,
    size: (i32, i32),
) -> Option<sdl3_sys::video::SDL_DisplayMode> {
    let display = if display != 0 {
        sdl3_sys::video::SDL_DisplayID(display)
    } else {
        // SAFETY: live SDL window, current owner.
        unsafe { sdl3_sys::video::SDL_GetDisplayForWindow(p) }
    };
    let mut n = 0;
    // SAFETY: video is initialized on this owner thread; SDL allocates the array.
    let list = unsafe { sdl3_sys::video::SDL_GetFullscreenDisplayModes(display, &mut n) };
    if list.is_null() {
        return None;
    }
    // SAFETY: SDL returned `n` mode pointers at `list`, freed below.
    let at = unsafe { std::slice::from_raw_parts(list, n.max(0) as usize) };
    let mut modes: Vec<_> = at
        .iter()
        .map(|&m| {
            // SAFETY: a mode SDL keeps until the display's list changes, which
            // happens only on this thread.
            unsafe { m.read() }
        })
        .collect();
    // SAFETY: the array SDL allocated above.
    unsafe { sdl3_sys::stdinc::SDL_free(list.cast()) };
    let sizes: Vec<_> = modes.iter().map(|m| (m.w, m.h)).collect();
    closest_mode(&sizes, size).map(|i| modes.swap_remove(i))
}

/// The mode of `sizes` that shows a picture of `want` (D1205): its own size,
/// else the largest one of the closest shape, whose scaled part of the output
/// the picture fills.
fn closest_mode(sizes: &[(i32, i32)], want: (i32, i32)) -> Option<usize> {
    if let Some(i) = sizes.iter().position(|s| *s == want) {
        return Some(i);
    }
    let best = sizes.iter().map(|&s| apart(s, want)).min_by(f64::total_cmp)?;
    let near = |s: (i32, i32)| apart(s, want) <= best + SHAPE;
    (0..sizes.len()).filter(|&i| near(sizes[i])).max_by_key(|&i| i64::from(sizes[i].0) * i64::from(sizes[i].1))
}

/// 1366x768 is 16:9 but for a pixel: shapes this near are the same.
const SHAPE: f64 = 0.002;

/// How far apart the shapes of two sizes are, the same either way round.
fn apart(a: (i32, i32), b: (i32, i32)) -> f64 {
    let shape = |(w, h): (i32, i32)| f64::from(w.max(1)) / f64::from(h.max(1));
    (shape(a) / shape(b)).ln().abs()
}

fn same_shape(a: (i32, i32), b: (i32, i32)) -> bool {
    apart(a, b) <= SHAPE
}

#[cfg(test)]
mod mode_tests {
    use super::{closest_mode, same_shape};

    #[test]
    fn a_pixel_does_not_change_a_shape() {
        assert!(same_shape((1920, 1080), (1366, 768)));
        assert!(same_shape((1440, 1080), (800, 600)));
        assert!(!same_shape((1440, 1080), (1920, 1080)));
        assert!(!same_shape((1280, 1024), (1440, 1080)));
    }

    #[test]
    fn a_mode_is_its_own_size_or_the_largest_of_its_shape() {
        let modes = [(1920, 1080), (1680, 1050), (1600, 900), (1440, 1080), (1280, 1024), (1280, 720), (640, 480)];
        let pick = |w, h| closest_mode(&modes, (w, h)).map(|i| modes[i]);
        assert_eq!(pick(1280, 720), Some((1280, 720)));
        assert_eq!(pick(640, 480), Some((640, 480)));
        assert_eq!(pick(1366, 768), Some((1920, 1080)));
        assert_eq!(pick(1360, 768), Some((1920, 1080)));
        assert_eq!(pick(1024, 768), Some((1440, 1080)));
        assert_eq!(pick(1600, 1024), Some((1680, 1050)));
        assert_eq!(closest_mode(&[], (640, 480)), None);
    }
}

/// A window's drawable size as a Vulkan surface sees it (D754).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WsiSize {
    /// `SDL_GetWindowSizeInPixels`.
    pub width: u32,
    pub height: u32,
    /// `SDL_GetWindowDisplayScale`, in thousandths.
    pub scale_milli: u32,
    pub minimized: bool,
}

/// One unit of the pointer's fixed-point values (D429).
pub const FIXED_ONE: i32 = 256;

/// SDL's `source` of a pointer event: 0 a mouse, 1 synthesized from touch,
/// 2 from a pen (D429's extra information).
pub const SOURCE_MOUSE: u8 = 0;
pub const SOURCE_TOUCH: u8 = 1;
pub const SOURCE_PEN: u8 = 2;

fn fixed(v: f32) -> i32 {
    (f64::from(v) * f64::from(FIXED_ONE)).round() as i32
}

fn source(which: sdl3_sys::mouse::SDL_MouseID) -> u8 {
    if which == sdl3_sys::touch::SDL_TOUCH_MOUSEID {
        SOURCE_TOUCH
    } else if which == sdl3_sys::pen::SDL_PEN_MOUSEID {
        SOURCE_PEN
    } else {
        SOURCE_MOUSE
    }
}

/// SDL's modifier bits of the three locks (D419).
pub const LOCKS: u16 = 0x1000 | 0x2000 | 0x8000;

/// One display as SDL describes it (owned, no SDL pointer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayInfo {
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
    /// SDL's `primary` is only its guess.
    pub compositor_primary: bool,
}
