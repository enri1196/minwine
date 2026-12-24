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
use nt_types::abi::ExceptionRecord;
use nt_types::window as op;
use nt_types::window::swap::{OFF, PRESENTED, Unwaited, WAIT};
use nt_types::{Ptr, SPtr};

use crate::pixel_format::{Dc, invalid_dc, kind, wgl};
use crate::ptr;

/// The loaded `opengl32.dll`'s side.
static OPENGL: SpinLock<OpenGl> = SpinLock::new(OpenGl::new(0, 0, 0));

struct OpenGl {
    /// Its `wglSwapBuffers`: another one is another module, or the DLL loaded
    /// again elsewhere.
    swap: u64,
    /// `wglGetSwapIntervalEXT` and `wglSwapIntervalEXT` (0: it lacks one).
    get: u64,
    set: u64,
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
    const fn new(swap: u64, get: u64, set: u64) -> OpenGl {
        OpenGl { swap, get, set, unwaited: Unwaited::new(), paced: false }
    }

    fn value(&self) -> i32 {
        ptr::call0(self.get) as i32
    }

    fn pace(&mut self) -> Pace {
        if self.get == 0 {
            return Pace::Nothing;
        }
        match self.unwaited.interval(self.value()) {
            1 => Pace::Wait,
            0 if core::mem::take(&mut self.paced) => Pace::Off,
            _ => Pace::Nothing,
        }
    }

    fn begin(&mut self) -> bool {
        let (value, set) = (self.value(), self.set);
        self.unwaited.begin(value, |i| set_interval(set, i))
    }
}

fn set_interval(set: u64, interval: i32) {
    ptr::call1(set, interval as u32 as u64);
}

/// A swap [`OpenGl::begin`] answered true to is over, however it ended.
fn swapped() {
    OPENGL.with(|o| {
        let (get, set) = (o.get, o.set);
        o.unwaited.end(|| ptr::call0(get) as i32, |i| set_interval(set, i));
    });
}

/// By the program's swap interval. The two functions are looked up once per
/// module, which `swap` stands for.
fn pace(swap: u64) -> Pace {
    if let Some(pace) = OPENGL.with(|o| (o.swap == swap).then(|| o.pace())) {
        return pace;
    }
    // Outside the lock: the lookup is the loader's. Its error is not
    // SwapBuffers'.
    let error = ptr::last_error();
    let (get, set) = match wgl("wglGetProcAddress") {
        Ok(f) => (
            ptr::call1(f, c"wglGetSwapIntervalEXT".as_ptr() as u64),
            ptr::call1(f, c"wglSwapIntervalEXT".as_ptr() as u64),
        ),
        Err(_) => (0, 0),
    };
    ptr::set_last_error(error);
    let (get, set) = if get != 0 && set != 0 { (get, set) } else { (0, 0) };
    OPENGL.with(|o| {
        if o.swap != swap {
            *o = OpenGl::new(swap, get, set);
        }
        o.pace()
    })
}

/// [`op::PACE_SWAP`].
fn ask(hdc: u64, what: u64) -> bool {
    crate::call_e(op::PACE_SWAP, &[hdc, what]).0 != 0
}

/// `BOOL SwapBuffers(HDC hdc)`: `wglSwapBuffers`'s answer; FALSE with the
/// error when there is none. The rest is for a swap that failed (D1092).
#[unsafe(no_mangle)]
pub extern "system" fn SwapBuffers(hdc: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let f = match wgl("wglSwapBuffers") {
        Ok(f) => f,
        Err(e) => {
            ptr::set_last_error(e);
            return 0;
        }
    };
    let error = ptr::last_error();
    match swap(f, hdc) {
        0 => refused(hdc, error),
        r => r,
    }
}

/// What Windows answers where `opengl32.dll` said no: a memory DC has nothing
/// to swap, and a DC that is none, or of a window without a pixel format, is
/// an invalid handle. Any other refusal is `opengl32.dll`'s, with its error;
/// so is one of a DLL that has no `wglGetPixelFormat` to ask.
fn refused(hdc: u64, before: u32) -> u32 {
    let error = ptr::last_error();
    let (r, error) = match kind(hdc) {
        Dc::Memory => (1, before),
        Dc::Window if wgl("wglGetPixelFormat").map_or(true, |f| ptr::call1(f, hdc) as u32 != 0) => (0, error),
        _ => return invalid_dc() as u32,
    };
    ptr::set_last_error(error);
    r
}

fn swap(f: u64, hdc: u64) -> u32 {
    let paced = match pace(f) {
        Pace::Wait => ask(hdc, WAIT),
        Pace::Off => {
            ask(0, OFF);
            return ptr::call1(f, hdc) as u32;
        }
        Pace::Nothing => return ptr::call1(f, hdc) as u32,
    };
    if paced && OPENGL.with(OpenGl::begin) {
        let r = ptr::call1_finally(f, hdc) as u32;
        swapped();
        return r;
    }
    let r = ptr::call1(f, hdc) as u32;
    // What presents the window is what this OpenGL presents with.
    if !paced && r != 0 && ask(hdc, PRESENTED) {
        OPENGL.with(|o| o.paced = true);
    }
    r
}

/// An exception leaves the swap: its frame unwinds. x86 has one handler for
/// both passes, so the record says which this is (the x64 one is `@unwind`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) extern "system" fn unwound(record: Ptr, _frame: Ptr, _context: Ptr, _dc: Ptr) -> u32 {
    let record = ptr::GuestPtr::<ExceptionRecord>::new(nt_types::wide(record));
    if cfg!(target_arch = "x86")
        && guest_common::field!(record, ExceptionRecord.exception_flags).read() & ExceptionRecord::UNWIND == 0
    {
        return nt_types::abi::disposition::CONTINUE_SEARCH;
    }
    swapped();
    nt_types::abi::disposition::CONTINUE_SEARCH
}
