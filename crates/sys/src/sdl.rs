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
        Ok(Self { tid, video: false, _thread: std::marker::PhantomData })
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

    pub fn pump(&mut self) {
        debug_assert_eq!(self.tid, crate::thread::gettid());
        if self.video {
            // SAFETY: this non-Send token owns initialized video on main.
            unsafe { sdl3_sys::events::SDL_PumpEvents() };
        }
    }

    pub fn shutdown(&mut self) {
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
