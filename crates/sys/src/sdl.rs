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

static OWNER_TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Process-main-thread SDL ownership. Never Send/Sync: native objects and
/// event pumping remain on the thread that created this token.
#[derive(Debug)]
pub struct Owner {
    tid: u32,
    video: bool,
    windows: std::collections::BTreeMap<u64, *mut sdl3_sys::video::SDL_Window>,
    events: Vec<WindowEvent>,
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
            events: Vec::new(),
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
        // SAFETY: static valid strings, copied by SDL; fixes its surface renderer (D237).
        if !unsafe { SDL_SetHint(sdl3_sys::hints::SDL_HINT_FRAMEBUFFER_ACCELERATION, c"opengles2".as_ptr()) } {
            return Err(last_error());
        }
        // SAFETY: process-main thread, no pointer arguments; video is on demand.
        if !unsafe { SDL_InitSubSystem(SDL_INIT_VIDEO) } {
            return Err(last_error());
        }
        self.video = true;
        // SAFETY: video was initialized and this is its owner thread.
        let driver = c_string(unsafe { SDL_GetCurrentVideoDriver() });
        if driver != "wayland" {
            self.shutdown();
            return Err(format!("required Wayland SDL driver, got {driver}"));
        }
        Ok(driver)
    }

    /// Hidden SDL window. Only opaque owned IDs leave sys.
    pub fn create_window(&mut self, id: u64, title: &str, width: i32, height: i32) -> Result<(), String> {
        self.initialize_video()?;
        if self.windows.contains_key(&id) || width <= 0 || height <= 0 {
            return Err("invalid window request".into());
        }
        let title = std::ffi::CString::new(title).map_err(|_| "NUL in title")?;
        // SAFETY: owner thread, valid title copied synchronously; no guest pointer.
        let p = unsafe {
            sdl3_sys::video::SDL_CreateWindow(
                title.as_ptr(),
                width,
                height,
                sdl3_sys::video::SDL_WINDOW_HIDDEN | sdl3_sys::video::SDL_WINDOW_RESIZABLE,
            )
        };
        if p.is_null() {
            return Err(last_error());
        }
        self.windows.insert(id, p);
        Ok(())
    }
    pub fn show_window(&mut self, id: u64, show: bool) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        if show {
            // SAFETY: live SDL window, current original-main owner.
            if !unsafe { sdl3_sys::video::SDL_ShowWindow(p) } {
                return Err(last_error());
            }
            self.clear_window(id)
        } else {
            // SAFETY: live SDL window, current original-main owner.
            if unsafe { sdl3_sys::video::SDL_HideWindow(p) } { Ok(()) } else { Err(last_error()) }
        }
    }
    fn clear_window(&mut self, id: u64) -> Result<(), String> {
        let p = *self.windows.get(&id).ok_or("unknown native window")?;
        // SAFETY: live SDL window; surface remains SDL-owned and is not retained.
        let surface = unsafe { sdl3_sys::video::SDL_GetWindowSurface(p) };
        if surface.is_null() {
            return Err(last_error());
        }
        // SAFETY: valid SDL surface, null rectangle means whole surface.
        if !unsafe { sdl3_sys::surface::SDL_FillSurfaceRect(surface, std::ptr::null(), 0xff303030) } {
            return Err(last_error());
        }
        // SAFETY: valid live window and freshly filled SDL surface on owner thread.
        if !unsafe { sdl3_sys::video::SDL_UpdateWindowSurface(p) } {
            return Err(last_error());
        }
        Ok(())
    }
    pub fn destroy_window(&mut self, id: u64) {
        if let Some(p) = self.windows.remove(&id) {
            // SAFETY: uniquely owned live window removed before destruction.
            unsafe { sdl3_sys::video::SDL_DestroyWindow(p) };
        }
    }
    pub fn drain_window_events(&mut self) -> Vec<WindowEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn pump(&mut self) {
        debug_assert_eq!(self.tid, crate::thread::gettid());
        if self.video {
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
                if kind == SDL_EVENT_WINDOW_CLOSE_REQUESTED.0
                    || kind == SDL_EVENT_WINDOW_EXPOSED.0
                    || kind == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED.0
                    || kind == SDL_EVENT_WINDOW_RESIZED.0
                {
                    // SAFETY: the type above identifies an SDL_WindowEvent variant.
                    let w = unsafe { event.window };
                    let id = self.windows.iter().find_map(|(id, p)| {
                        // SAFETY: live SDL window owned by this token.
                        (unsafe { sdl3_sys::video::SDL_GetWindowID(*p) } == w.windowID).then_some(*id)
                    });
                    if let Some(id) = id {
                        if kind == SDL_EVENT_WINDOW_CLOSE_REQUESTED.0 {
                            self.events.push(WindowEvent::Close(id));
                        } else {
                            let p = self.windows[&id];
                            // SAFETY: live SDL window on the owner; hidden windows have no presentable role.
                            let flags = unsafe { sdl3_sys::video::SDL_GetWindowFlags(p) };
                            if flags.0 & sdl3_sys::video::SDL_WINDOW_HIDDEN.0 == 0
                                && let Err(e) = self.clear_window(id)
                            {
                                self.events.push(WindowEvent::Error(id, e));
                            }
                            if kind == SDL_EVENT_WINDOW_RESIZED.0 {
                                self.events.push(WindowEvent::Size(id, w.data1, w.data2));
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        let ids: Vec<_> = self.windows.keys().copied().collect();
        for id in ids {
            self.destroy_window(id);
        }
        self.events.clear();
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
        OWNER_TAKEN.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Owned platform input; never contains an SDL or Wayland address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowEvent {
    Close(u64),
    Size(u64, i32, i32),
    Error(u64, String),
}
