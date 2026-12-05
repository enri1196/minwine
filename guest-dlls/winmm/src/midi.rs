//! The 19 midiOut and midiStream functions D499 item 3 gives Task 33,
//! answering as Windows does with no MIDI device (D510 items 1 and 2): no
//! device, so no open succeeds and no handle exists. Status `partial`.

use guest_common::field;
use mm::code::{MIDIERR_UNPREPARED, MMSYSERR_ERROR, MMSYSERR_INVALHANDLE};
use mm::mme::{self as m, MIDI_DEVICES, MIDIHDR_SIZE};
use mm::text::Family;
use nt_types::abi::MidiHdr;

use crate::mme;
use crate::ptr::{GuestPtr, read_u32};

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
pub fn dev_caps(id: u64, caps: u64, size: u32) -> u32 {
    m::caps_check(caps == 0, size).unwrap_or_else(|| device(id))
}

/// `midiOutOpen(phmo, uDeviceID, dwCallback, dwInstance, fdwOpen)`.
pub fn open(out: u64, id: u32, callback: u64, flags: u32) -> u32 {
    let r = m::midi_open_check(out == 0, flags, || mme::is_window(callback));
    mme::null_out(out);
    r.unwrap_or_else(|| device(u64::from(id)))
}

/// `midiStreamOpen(phms, puDeviceID, cMidi, dwCallback, dwInstance,
/// fdwOpen)`. `*puDeviceID` is left as it was: Windows changes it, to a
/// value the runs did not print (D510 item 2, to check).
pub fn stream_open(out: u64, id_ptr: u64, c_midi: u32, callback: u64, flags: u32) -> u32 {
    let r = m::midi_stream_open_check(out == 0, id_ptr == 0, c_midi, flags, || mme::is_window(callback));
    mme::null_out(out);
    r.unwrap_or_else(|| device(u64::from(read_u32(id_ptr))))
}

/// `midiOutLongMsg(hmo, pmh, cbmh)`: the header first (r1
/// `midi-handle-*-long 64`), then the handle.
pub fn long_msg(hdr: u64, size: u32) -> u32 {
    let flags = field!(GuestPtr::<MidiHdr>::new(hdr), MidiHdr.flags);
    m::send_check(mme::header(hdr, size, MIDIHDR_SIZE, flags), MIDIERR_UNPREPARED).unwrap_or_else(no_handle)
}

/// `midiOutSetVolume(hmo, dwVolume)`: not a handle, so a device ID (NULL is
/// device 0, r1 `midi-handle-bogus-setvolume 2`, `midi-setvolume-id-*`).
pub fn set_volume(h: u64) -> u32 {
    device(h)
}

/// `midiOutGetErrorTextW`.
pub fn error_text(code: u32, buffer: u64, size: u32) -> u32 {
    mme::error_text(Family::Midi, code, buffer, size, true)
}

/// The answer for a device ID: with no MIDI device, `MMSYSERR_BADDEVICEID`
/// for every ID, the mapper included (D510 item 2). Were one ever named,
/// the answer would be the runner's for a device that cannot open (r1
/// `midi-open-0 1`), never a success.
fn device(id: u64) -> u32 {
    m::device(id, MIDI_DEVICES).err().unwrap_or(MMSYSERR_ERROR)
}
