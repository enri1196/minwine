//! What the MIDI and waveOut halves share: the error texts written into
//! the caller's buffer, a header's classification, the out-handle write and
//! the window test (D510). The answers are `crates/winmm`'s (`mme`, `text`).

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::hwnd::Hwnd;
use mm::code::MMSYSERR_NOERROR;
use mm::mme::{self as m, Header};
use mm::text::{self, ERROR_TEXT_OK, Family, Write};

use crate::base;
use crate::ptr::{GuestFn, GuestPtr, Pod};
use crate::strings::Str;

/// The `MMRESULT` of a call that answers nothing else.
pub fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(MMSYSERR_NOERROR)
}

/// `*GetErrorText*(code, buffer, size)`: `size` in characters for the W
/// forms, in bytes for the ANSI ones (the texts are ASCII, so the same
/// characters, r1 `errtext-wave-a-* same-as-w`).
pub fn error_text(family: Family, code: u32, buffer: Str, size: u32) -> u32 {
    match text::error_text(family, code, buffer.is_null(), size) {
        Ok(Write::Nothing) => ERROR_TEXT_OK,
        Ok(Write::Text { text, units }) => {
            let bytes = &text.as_bytes()[..units];
            // One character at a time, with the NUL.
            for (i, &b) in bytes.iter().chain(&[0]).enumerate() {
                buffer.set_ascii(i, b);
            }
            ERROR_TEXT_OK
        }
        Err(e) => e,
    }
}

/// The caller's `WAVEHDR` or `MIDIHDR` at `hdr` (`min` its size, `flags`
/// its `dwFlags`), read only when it can be.
pub fn header<H>(hdr: GuestPtr<H>, size: u32, min: u32, flags: GuestPtr<u32>) -> Header {
    m::header(hdr.is_null(), size, min, || flags.read())
}

/// A failed open writes NULL to a non-NULL out-handle (r1 `midi-open-numdevs
/// 2 null`, `wave-open-numdevs 2 null`, `midi-stream-open-numdevs 2 null`).
pub fn null_out<H: Pod + Default>(out: GuestPtr<H>) {
    if !out.is_null() {
        out.write(H::default());
    }
}

/// user32's `IsWindow`, found once (0 until then, 1 when user32 has none).
static IS_WINDOW: AtomicU64 = AtomicU64::new(0);

/// Is `hwnd` a window? user32 is loaded on first need (D500 item 7); without
/// it, nothing is a window.
pub fn is_window(hwnd: Hwnd) -> bool {
    type IsWindow = extern "system" fn(Hwnd) -> u32;
    let mut f = IS_WINDOW.load(Ordering::Acquire);
    if f == 0 {
        f = match base::proc("user32.dll", c"IsWindow") {
            0 => 1,
            found => found,
        };
        IS_WINDOW.store(f, Ordering::Release);
    }
    f != 1 && GuestFn::<IsWindow>::new(f).call((hwnd,)) != 0
}
