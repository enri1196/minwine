//! What the MIDI and waveOut halves share: the error texts written into
//! the caller's buffer, a header's classification, the out-handle write and
//! the window test (D510). The answers are `crates/winmm`'s (`mme`, `text`).

use core::sync::atomic::{AtomicU64, Ordering};

use mm::mme::{self as m, Header};
use mm::text::{self, ERROR_TEXT_OK, Family, Write};

use crate::imports as k;
use crate::ptr::{GuestPtr, GuestSlice, call1, write_ptr};

/// `*GetErrorText*(code, buffer, size)`: `wide` for the W forms (`size` in
/// characters), else the ANSI form (`size` in bytes; the texts are ASCII,
/// so the same characters, r1 `errtext-wave-a-* same-as-w`).
pub fn error_text(family: Family, code: u32, buffer: u64, size: u32, wide: bool) -> u32 {
    match text::error_text(family, code, buffer == 0, size) {
        Ok(Write::Nothing) => ERROR_TEXT_OK,
        Ok(Write::Text { text, units }) => {
            let bytes = &text.as_bytes()[..units];
            // One character at a time, with the NUL.
            let (wbuf, abuf) = (
                GuestSlice::new(GuestPtr::<u16>::new(buffer), units + 1),
                GuestSlice::new(GuestPtr::<u8>::new(buffer), units + 1),
            );
            for (i, &b) in bytes.iter().chain(core::iter::once(&0)).enumerate() {
                if wide {
                    wbuf.set(i, u16::from(b));
                } else {
                    abuf.set(i, b);
                }
            }
            ERROR_TEXT_OK
        }
        Err(e) => e,
    }
}

/// The caller's `WAVEHDR` or `MIDIHDR` at `hdr` (`min` its size, `flags`
/// its `dwFlags`), read only when it can be.
pub fn header(hdr: u64, size: u32, min: u32, flags: GuestPtr<u32>) -> Header {
    m::header(hdr == 0, size, min, || flags.read())
}

/// A failed open writes NULL to a non-NULL out-handle (r1 `midi-open-numdevs
/// 2 null`, `wave-open-numdevs 2 null`, `midi-stream-open-numdevs 2 null`).
pub fn null_out(out: u64) {
    if out != 0 {
        write_ptr(out, 0);
    }
}

/// user32's `IsWindow`, found once (0 until then, 1 when user32 has none).
static IS_WINDOW: AtomicU64 = AtomicU64::new(0);

/// Is `hwnd` a window? user32 is loaded on first need (D500 item 7); without
/// it, nothing is a window.
pub fn is_window(hwnd: u64) -> bool {
    let mut f = IS_WINDOW.load(Ordering::Acquire);
    if f == 0 {
        let name: [u16; 11] = [
            b'u' as u16,
            b's' as u16,
            b'e' as u16,
            b'r' as u16,
            b'3' as u16,
            b'2' as u16,
            b'.' as u16,
            b'd' as u16,
            b'l' as u16,
            b'l' as u16,
            0,
        ];
        let module = k::LoadLibraryW(name.as_ptr() as u64);
        let found = if module == 0 { 0 } else { k::GetProcAddress(module, c"IsWindow".as_ptr() as u64) };
        f = if found == 0 { 1 } else { found };
        IS_WINDOW.store(f, Ordering::Release);
    }
    f != 1 && call1(f, hwnd) as u32 != 0
}
