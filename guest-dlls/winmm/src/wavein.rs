//! The 16 waveIn functions with no wave input device (D1189): minwine
//! records from no capture endpoint, so no device exists, no open succeeds
//! and there is no handle. The answers are the ones native runs show Windows
//! giving for waveOut without a device (D510); for waveIn they are inferred.

use guest_common::field;
use mm::code::{MMSYSERR_BADDEVICEID, MMSYSERR_INVALHANDLE, WAVERR_UNPREPARED};
use mm::mme::{self as m, Header, WAVEHDR_SIZE};
use nt_types::abi::WaveHdr;

use crate::ptr::GuestPtr;
use crate::{base, mme};

/// `waveInGetNumDevs`: none.
pub fn num_devs() -> u32 {
    base::once(16384, &[b"restriction winmm-wavein absent: no sound is recorded; waveIn has no device (D1189)"]);
    0
}

/// Every call on a handle: none exists.
pub fn no_handle() -> u32 {
    MMSYSERR_INVALHANDLE
}

/// Every device ID, the mapper's included.
pub fn no_device() -> u32 {
    MMSYSERR_BADDEVICEID
}

/// `waveInGetDevCapsA`/`W`: a size of 0, then NULL, then the device.
pub fn dev_caps(caps: u64, size: u32) -> u32 {
    m::caps_check(caps == 0, size).unwrap_or_else(no_device)
}

/// `waveInOpen(phwi, uDeviceID, pwfx, dwCallback, dwInstance, fdwOpen)`.
pub fn open(out: u64, format: u64, flags: u32) -> u32 {
    let r = m::wave_open_check(out == 0, format == 0, flags);
    mme::null_out(out);
    r.unwrap_or_else(no_device)
}

fn header(hdr: u64, size: u32) -> Header {
    mme::header(hdr, size, WAVEHDR_SIZE, field!(GuestPtr::<WaveHdr>::new(hdr), WaveHdr.flags))
}

/// `waveInAddBuffer`: the header first, as `waveOutWrite`.
pub fn add_buffer(hdr: u64, size: u32) -> u32 {
    m::send_check(header(hdr, size), WAVERR_UNPREPARED).unwrap_or_else(no_handle)
}

/// `waveInUnprepareHeader`: a header that is not prepared is done.
pub fn unprepare(hdr: u64, size: u32) -> u32 {
    m::wave_unprepare_check(header(hdr, size)).unwrap_or_else(no_handle)
}
