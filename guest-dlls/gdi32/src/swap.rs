//! SwapBuffers (D905, D1089): `opengl32.dll`'s `wglSwapBuffers`, at the pace
//! of the display.
//!
//! An OpenGL over Vulkan may present without waiting and time a swap
//! interval of 1 with sleeps of its own (Mesa's does), which do not match
//! the display. So before a swap at interval 1 the runtime waits until the
//! compositor drew the window's last frame ([`op::PACE_SWAP`]), and
//! `opengl32.dll`'s interval is 0 for the length of the swap. A swap at
//! interval 0 asks the runtime nothing, but for the first one after such.
//!
//! Nothing of it happens without `WGL_EXT_swap_control`, on a window no
//! Vulkan swapchain presents, or for a program that calls `wglSwapBuffers`
//! of `opengl32.dll` itself. Other intervals are the OpenGL's business.

use guest_common::sync::SpinLock;
use nt_types::window as op;
use nt_types::window::swap::{OFF, PRESENTED, Unwaited, WAIT};

use crate::bridge::{Win32, fail, host, last, set_last};
use crate::handle::HDc;
use crate::pixel_format::{Dc, Get, kind, wgl};
use crate::ptr::{GuestFn, GuestPtr, keeping};

/// `wglSwapBuffers`, `wglGetProcAddress`, `wglGetSwapIntervalEXT` and
/// `wglSwapIntervalEXT`.
type Swap = extern "system" fn(HDc) -> u32;
type Find = extern "system" fn(GuestPtr<u8>) -> GuestPtr<u8>;
type GetInterval = extern "system" fn() -> i32;
type SetInterval = extern "system" fn(i32) -> u32;

/// The two functions of `WGL_EXT_swap_control`.
#[derive(Clone, Copy)]
struct Interval {
    get: GuestFn<GetInterval>,
    set: GuestFn<SetInterval>,
}

impl Interval {
    /// Its error is not SwapBuffers'.
    fn find() -> Option<Interval> {
        let error = last();
        let find = |name: &'static core::ffi::CStr| {
            let at = wgl::<Find>("wglGetProcAddress").ok()?.call((crate::ptr::start_of(name.to_bytes_with_nul()),));
            (!at.is_null()).then(|| at.addr())
        };
        let found = find(c"wglGetSwapIntervalEXT")
            .and_then(|get| Some(Interval { get: GuestFn::new(get), set: GuestFn::new(find(c"wglSwapIntervalEXT")?) }));
        set_last(error);
        found
    }

    fn get(self) -> i32 {
        self.get.call(())
    }

    fn set(self, to: i32) {
        self.set.call((to,));
    }
}

/// The loaded `opengl32.dll`'s side.
static OPENGL: SpinLock<OpenGl> = SpinLock::new(OpenGl::new(None, None));

struct OpenGl {
    /// Its `wglSwapBuffers`: another one is another module, or the DLL loaded
    /// again elsewhere.
    swap: Option<GuestFn<Swap>>,
    /// `None` when it lacks them.
    interval: Option<Interval>,
    unwaited: Unwaited,
    /// The runtime paces swaps, until it hears of an interval of 0.
    paced: bool,
}

/// What a swap needs besides `wglSwapBuffers`.
enum Pace {
    Nothing,
    /// The interval is 1.
    Wait,
    /// It is 0, for the first time since the runtime paced one.
    Off,
}

impl OpenGl {
    const fn new(swap: Option<GuestFn<Swap>>, interval: Option<Interval>) -> OpenGl {
        OpenGl { swap, interval, unwaited: Unwaited::new(), paced: false }
    }

    /// `f` while nobody else has it. `f` calls the OpenGL, whose exception does not
    /// leave it taken.
    fn with<R>(f: impl FnOnce(&mut OpenGl) -> R) -> R {
        keeping(OPENGL.lock(), |o| f(o)).1
    }

    fn is(&self, swap: GuestFn<Swap>) -> bool {
        self.swap.is_some_and(|s| s.addr() == swap.addr())
    }

    fn pace(&mut self) -> Pace {
        let Some(interval) = self.interval else { return Pace::Nothing };
        match self.unwaited.interval(interval.get()) {
            1 => Pace::Wait,
            0 if core::mem::take(&mut self.paced) => Pace::Off,
            _ => Pace::Nothing,
        }
    }
}

/// A swap for which the OpenGL's own wait is off. It is over with this, however it
/// ends.
struct Unpaced;

impl Unpaced {
    fn begin() -> Option<Unpaced> {
        OpenGl::with(|o| {
            let i = o.interval?;
            o.unwaited.begin(i.get(), |to| i.set(to)).then_some(Unpaced)
        })
    }
}

impl Drop for Unpaced {
    fn drop(&mut self) {
        OpenGl::with(|o| {
            if let Some(i) = o.interval {
                o.unwaited.end(|| i.get(), |to| i.set(to));
            }
        });
    }
}

/// By the program's swap interval. The two functions are looked up once per
/// module, which `swap` stands for.
fn pace(swap: GuestFn<Swap>) -> Pace {
    if let Some(pace) = OpenGl::with(|o| o.is(swap).then(|| o.pace())) {
        return pace;
    }
    // Outside the lock: the lookup is the loader's.
    let interval = Interval::find();
    OpenGl::with(|o| {
        if !o.is(swap) {
            *o = OpenGl::new(Some(swap), interval);
        }
        o.pace()
    })
}

/// [`op::PACE_SWAP`].
fn ask(hdc: HDc, what: u64) -> bool {
    host(op::PACE_SWAP, (hdc, what)).value()
}

/// `BOOL SwapBuffers(HDC hdc)`: `wglSwapBuffers`'s answer; FALSE with the
/// error when there is none. The rest is for a swap that failed (D1092).
#[unsafe(no_mangle)]
pub extern "system" fn SwapBuffers(hdc: HDc) -> u32 {
    let f = match wgl::<Swap>("wglSwapBuffers") {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    let error = last();
    match swap(f, hdc) {
        0 => refused(hdc, error),
        r => r,
    }
}

/// What Windows answers where `opengl32.dll` said no: a memory DC has nothing
/// to swap, and a DC that is none, or of a window without a pixel format, is
/// an invalid handle. Any other refusal is `opengl32.dll`'s, with its error;
/// so is one of a DLL that has no `wglGetPixelFormat` to ask.
fn refused(hdc: HDc, before: Win32) -> u32 {
    let error = last();
    let (r, error) = match kind(hdc) {
        Dc::Memory => (1, before),
        Dc::Window if wgl::<Get>("wglGetPixelFormat").map_or(true, |f| f.call((hdc,)) != 0) => (0, error),
        _ => (0, Win32::INVALID_HANDLE),
    };
    set_last(error);
    r
}

fn swap(f: GuestFn<Swap>, hdc: HDc) -> u32 {
    let paced = match pace(f) {
        Pace::Wait => ask(hdc, WAIT),
        Pace::Off => {
            ask(HDc::NULL, OFF);
            return f.call((hdc,));
        }
        Pace::Nothing => return f.call((hdc,)),
    };
    if paced && let Some(unpaced) = Unpaced::begin() {
        return keeping(unpaced, |_| f.call((hdc,))).1;
    }
    let r = f.call((hdc,));
    // What presents the window is what this OpenGL presents with.
    if !paced && r != 0 && ask(hdc, PRESENTED) {
        OPENGL.with(|o| o.paced = true);
    }
    r
}
