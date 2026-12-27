//! The 19 midiOut and midiStream functions D499 item 3 gives Task 33,
//! answering as Windows does with no MIDI device (D510 items 1 and 2): no
//! device, so no open succeeds and no handle exists. Status `partial`.

use guest_common::field;
use guest_common::hwnd::Hwnd;
use mm::code::{MIDIERR_UNPREPARED, MMSYSERR_ERROR, MMSYSERR_INVALHANDLE};
use mm::mme::{self as m, MIDI_DEVICES, MIDIHDR_SIZE};
use mm::text::Family;
use nt_types::abi::MidiHdr;

use crate::handle::{HMidiOut, HMidiStream};
use crate::mme;
use crate::ptr::GuestPtr;
use crate::strings::Str;

/// Every call on a handle: none exists (r1 `midi-handle-<null|bogus>-*
/// 5`).
pub fn no_handle() -> u32 {
    MMSYSERR_INVALHANDLE
}

/// `midiOutGetNumDevs`: 0 (D499).
pub fn num_devs() -> u32 {
    MIDI_DEVICES
}

/// `midiOutGetDevCapsA`/`W(uDeviceID, pmoc, cbmoc)`: a size of 0, then
/// NULL, then the device, which never exists.
pub fn dev_caps(id: u64, caps: GuestPtr<u8>, size: u32) -> u32 {
    m::caps_check(caps.is_null(), size).unwrap_or_else(|| device(id))
}

/// `midiOutOpen(phmo, uDeviceID, dwCallback, dwInstance, fdwOpen)`. The
/// callback is asked about only when `flags` says that it is a window.
pub fn open(out: GuestPtr<HMidiOut>, id: u32, callback: u64, flags: u32) -> u32 {
    let r = m::midi_open_check(out.is_null(), flags, || mme::is_window(Hwnd::from_wide(callback)));
    mme::null_out(out);
    r.unwrap_or_else(|| device(u64::from(id)))
}

/// `midiStreamOpen(phms, puDeviceID, cMidi, dwCallback, dwInstance,
/// fdwOpen)`. `*puDeviceID` is left as it was: Windows changes it, to a
/// value the runs did not print (D510 item 2, to check).
pub fn stream_open(out: GuestPtr<HMidiStream>, id: GuestPtr<u32>, c_midi: u32, callback: u64, flags: u32) -> u32 {
    let window = || mme::is_window(Hwnd::from_wide(callback));
    let r = m::midi_stream_open_check(out.is_null(), id.is_null(), c_midi, flags, window);
    mme::null_out(out);
    r.unwrap_or_else(|| device(u64::from(id.read())))
}

/// `midiOutLongMsg(hmo, pmh, cbmh)`: the header first (r1
/// `midi-handle-*-long 64`), then the handle.
pub fn long_msg(hdr: GuestPtr<MidiHdr>, size: u32) -> u32 {
    let flags = field!(hdr, MidiHdr.flags);
    m::send_check(mme::header(hdr, size, MIDIHDR_SIZE, flags), MIDIERR_UNPREPARED).unwrap_or_else(no_handle)
}

/// `midiOutSetVolume(hmo, dwVolume)`: not a handle, so a device ID (NULL is
/// device 0, r1 `midi-handle-bogus-setvolume 2`, `midi-setvolume-id-*`).
pub fn set_volume(h: HMidiOut) -> u32 {
    device(h.wide())
}

/// `midiOutGetErrorTextW`.
pub fn error_text(code: u32, buffer: GuestPtr<u16>, size: u32) -> u32 {
    mme::error_text(Family::Midi, code, Str::Wide(buffer), size)
}

/// The answer for a device ID: with no MIDI device, `MMSYSERR_BADDEVICEID`
/// for every ID, the mapper included (D510 item 2). Were one ever named,
/// the answer would be the runner's for a device that cannot open (r1
/// `midi-open-0 1`), never a success.
fn device(id: u64) -> u32 {
    m::device(id, MIDI_DEVICES).err().unwrap_or(MMSYSERR_ERROR)
}
