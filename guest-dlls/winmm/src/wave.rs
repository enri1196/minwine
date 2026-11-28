//! The 23 waveOut functions, answering as Windows does with no wave device
//! (D510 items 1 and 3). The device slice gives [`count`] the active render
//! endpoints and [`no_stream`] a table of streams over mmdevapi (D500,
//! D504); every answer here stays the one for an ID past the count, a
//! handle that is not a stream, or a header the checks refuse. Status
//! `partial`.

use mm::code::{MMSYSERR_ERROR, MMSYSERR_INVALHANDLE, WAVERR_UNPREPARED};
use mm::mme::{self as m, WAVEHDR_SIZE};
use mm::text::Family;

use crate::mme;

/// The wave output devices: none until the device slice (r1
/// `wave-numdevs 0` is Windows' answer without one).
pub fn count() -> u32 {
    0
}

/// A call on a handle: no stream exists before the device slice, so every
/// handle is invalid (r1 `wave-handle-<null|bogus>-* 5`).
pub fn no_stream(_h: u64) -> u32 {
    MMSYSERR_INVALHANDLE
}

/// The answer for a device ID, or a value that is not a stream handle where
/// the function also takes an ID: `MMSYSERR_BADDEVICEID` with no device
/// (r1 `wave-caps-*`, `wave-open-*`, `wave-getvolume-id-*`,
/// `wave-handle-*-<getvolume|setvolume|message> 2`). A device that exists
/// is the device slice's; until then [`count`] names none.
fn device(id: u64) -> u32 {
    m::device(id, count()).err().unwrap_or(MMSYSERR_ERROR)
}

/// `waveOutGetDevCapsA`/`W(uDeviceID, pwoc, cbwoc)`: a size of 0, then
/// NULL, then the device (D510 item 1; MIDI's order, to check for wave).
pub fn dev_caps(id: u64, caps: u64, size: u32) -> u32 {
    m::caps_check(caps == 0, size).unwrap_or_else(|| device(id))
}

/// `waveOutOpen(phwo, uDeviceID, pwfx, dwCallback, dwInstance, fdwOpen)`:
/// NULL pointers, then the device; a failure writes NULL to `phwo`.
pub fn open(out: u64, id: u32, format: u64, flags: u32) -> u32 {
    let r = m::wave_open_check(out == 0, format == 0, flags);
    mme::null_out(out);
    r.unwrap_or_else(|| device(u64::from(id)))
}

/// `waveOutWrite(hwo, pwh, cbwh)`: the header first (r1
/// `wave-handle-*-write 34`), then the handle.
pub fn write(h: u64, hdr: u64, size: u32) -> u32 {
    m::send_check(mme::header(hdr, size, WAVEHDR_SIZE), WAVERR_UNPREPARED).unwrap_or_else(|| no_stream(h))
}

/// `waveOutUnprepareHeader(hwo, pwh, cbwh)`: a header that is not prepared
/// answers success first (r1 `wave-handle-*-unprepare 0`), then the handle.
pub fn unprepare(h: u64, hdr: u64, size: u32) -> u32 {
    m::wave_unprepare_check(mme::header(hdr, size, WAVEHDR_SIZE)).unwrap_or_else(|| no_stream(h))
}

/// `waveOutGetVolume`, `waveOutSetVolume` and `waveOutMessage` take a
/// stream handle or a device ID: not a stream, so an ID (D510 item 1).
pub fn handle_or_device(h: u64) -> u32 {
    device(h)
}

/// `waveOutGetErrorTextW` (`wide`) and `waveOutGetErrorTextA`.
pub fn error_text(code: u32, buffer: u64, size: u32, wide: bool) -> u32 {
    mme::error_text(Family::Wave, code, buffer, size, wide)
}
