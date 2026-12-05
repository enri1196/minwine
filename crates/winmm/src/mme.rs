//! The midiOut, midiStream and waveOut answers that need no device: the
//! order of the checks, device IDs, headers and the opens' argument checks
//! (D510 items 1 to 3), as native runs r1 to r3 of `m9_winmm_probe` show
//! Windows answering. The guest DLL reads the guest's structures, keeps the
//! handles and asks this module what to answer; a device ID or a handle that
//! names nothing ends in the answers here.

use core::mem::size_of;

use nt_types::abi::{MidiHdr, WaveHdr};

use crate::code::{MMSYSERR_BADDEVICEID, MMSYSERR_INVALPARAM, MMSYSERR_NOERROR};

/// `WAVE_MAPPER` and `MIDI_MAPPER`: `(UINT)-1`.
pub const MAPPER: u32 = u32::MAX;
/// `WAVE_FORMAT_QUERY`.
pub const WAVE_FORMAT_QUERY: u32 = 0x1;
/// `CALLBACK_TYPEMASK`.
pub const CALLBACK_TYPEMASK: u32 = 0x7_0000;
/// `CALLBACK_WINDOW`.
pub const CALLBACK_WINDOW: u32 = 0x1_0000;
/// `WHDR_PREPARED` and `MHDR_PREPARED`.
pub const HDR_PREPARED: u32 = 0x2;
/// `sizeof(WAVEHDR)` on x64: [`WaveHdr`]'s 48.
pub const WAVEHDR_SIZE: u32 = size_of::<WaveHdr>() as u32;
/// `sizeof(MIDIHDR)` on x64, as the SDK packs `mmsystem.h` (to 1):
/// [`MidiHdr`]'s 112. Windows accepted 112 (r1 `midi-handle-*-long 64`).
pub const MIDIHDR_SIZE: u32 = size_of::<MidiHdr>() as u32;

/// MIDI output devices: none, ever (D499 item 3, D510 item 2).
pub const MIDI_DEVICES: u32 = 0;

/// What a device ID names, among `count` devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// `WAVE_MAPPER` or `MIDI_MAPPER`, with at least one device.
    Mapper,
    /// Device `0` to `count - 1`.
    Index(u32),
}

/// A device ID, as a `UINT_PTR` that is not a handle (or a `UINT`, zero
/// extended): `MMSYSERR_BADDEVICEID` for an ID past the count, and for the
/// mapper with no device (r1 `wave-caps-mapper 2`, `wave-open-mapper 2`,
/// `wave-getvolume-id-*`; D510 items 2 and 3). A NULL handle passed where a
/// function also takes an ID is device 0 (r1 `wave-handle-null-getvolume
/// 2`).
pub fn device(id: u64, count: u32) -> Result<Device, u32> {
    if id == u64::from(MAPPER) {
        return if count > 0 { Ok(Device::Mapper) } else { Err(MMSYSERR_BADDEVICEID) };
    }
    if id < u64::from(count) { Ok(Device::Index(id as u32)) } else { Err(MMSYSERR_BADDEVICEID) }
}

/// `*GetDevCaps*(id, caps, size)`'s steps before the device: a size of 0
/// answers `MMSYSERR_NOERROR` and copies nothing (documented; r1
/// `midi-caps-w-size0-numdevs 0`), then a NULL structure is
/// `MMSYSERR_INVALPARAM` (r1 `midi-caps-w-null-numdevs 11`). `None`: go on
/// to the device.
pub fn caps_check(null: bool, size: u32) -> Option<u32> {
    if size == 0 {
        Some(MMSYSERR_NOERROR)
    } else if null {
        Some(MMSYSERR_INVALPARAM)
    } else {
        None
    }
}

/// A caller's `WAVEHDR` or `MIDIHDR`, as far as the checks before the handle
/// need it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    /// A NULL pointer or a size below the structure's: not observed, minwine
    /// answers `MMSYSERR_INVALPARAM` (D510 item 1, to check).
    Invalid,
    /// `dwFlags` without `WHDR_PREPARED`/`MHDR_PREPARED`.
    Unprepared,
    Prepared,
}

/// Classify a header: `flags` reads its `dwFlags` and is called only for a
/// pointer that is not NULL with a size of at least `min`.
pub fn header(null: bool, size: u32, min: u32, flags: impl FnOnce() -> u32) -> Header {
    if null || size < min {
        Header::Invalid
    } else if flags() & HDR_PREPARED == 0 {
        Header::Unprepared
    } else {
        Header::Prepared
    }
}

/// `midiOutLongMsg` and `waveOutWrite` check the header before the handle:
/// an unprepared one answers `unprepared` (`MIDIERR_UNPREPARED`,
/// `WAVERR_UNPREPARED`) whatever the handle (r1 `midi-handle-null-long 64`,
/// `wave-handle-bogus-write 34`). `None`: go on to the handle.
pub fn send_check(h: Header, unprepared: u32) -> Option<u32> {
    match h {
        Header::Invalid => Some(MMSYSERR_INVALPARAM),
        Header::Unprepared => Some(unprepared),
        Header::Prepared => None,
    }
}

/// `waveOutUnprepareHeader` of a header that is not prepared answers
/// `MMSYSERR_NOERROR` before looking at the handle (documented; r1
/// `wave-handle-null-unprepare 0`). `None`: go on to the handle.
pub fn wave_unprepare_check(h: Header) -> Option<u32> {
    match h {
        Header::Invalid => Some(MMSYSERR_INVALPARAM),
        Header::Unprepared => Some(MMSYSERR_NOERROR),
        Header::Prepared => None,
    }
}

/// `waveOutOpen(phwo, id, pwfx, cb, inst, flags)`'s steps before the device:
/// a NULL format, or a NULL `phwo` without `WAVE_FORMAT_QUERY`, is
/// `MMSYSERR_INVALPARAM` (r1 `wave-open-null-format 11`,
/// `wave-open-null-handle 11`). The flags are not checked before the device
/// (r1 `wave-open-flag-0x80000000 2`). `None`: go on to the device.
pub fn wave_open_check(out_null: bool, format_null: bool, flags: u32) -> Option<u32> {
    if format_null || (out_null && flags & WAVE_FORMAT_QUERY == 0) { Some(MMSYSERR_INVALPARAM) } else { None }
}

/// Is the callback a window (`CALLBACK_WINDOW`)? Then the caller asks
/// user32 whether `dwCallback` is one.
pub fn window_callback(flags: u32) -> bool {
    flags & CALLBACK_TYPEMASK == CALLBACK_WINDOW
}

/// `midiOutOpen(phmo, id, cb, inst, flags)`'s steps before the device: a
/// NULL `phmo` (r1 `midi-open-null-handle 11`), then a window callback that
/// is not a window (r1 `midi-open-bad-window 11`, with an ID out of range),
/// are `MMSYSERR_INVALPARAM`. An unknown callback type is not refused here
/// (r1 `midi-open-bad-flag 2`). `is_window` is called only for a window
/// callback. `None`: go on to the device.
pub fn midi_open_check(out_null: bool, flags: u32, is_window: impl FnOnce() -> bool) -> Option<u32> {
    if out_null || (window_callback(flags) && !is_window()) { Some(MMSYSERR_INVALPARAM) } else { None }
}

/// `midiStreamOpen(phms, puDeviceID, cMidi, cb, inst, flags)`'s steps before
/// the device: a NULL `puDeviceID` and a `cMidi` other than 1 (r1
/// `midi-stream-open-null-id 11`, `-cmidi0 11`, `-cmidi2 11`), a NULL `phms`
/// (documented, not observed) and a window callback that is not a window
/// (as `midiOutOpen`, not observed for streams) are `MMSYSERR_INVALPARAM`.
/// `None`: go on to the device.
pub fn midi_stream_open_check(
    out_null: bool,
    id_null: bool,
    c_midi: u32,
    flags: u32,
    is_window: impl FnOnce() -> bool,
) -> Option<u32> {
    if id_null || c_midi != 1 || out_null || (window_callback(flags) && !is_window()) {
        Some(MMSYSERR_INVALPARAM)
    } else {
        None
    }
}
