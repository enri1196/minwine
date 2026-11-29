//! The texts of `waveOutGetErrorText*` and `midiOutGetErrorTextW`, and
//! their answers (D510 items 1 and 4).
//!
//! The 33 texts are Windows' own, from native run r1 of `m9_winmm_probe`
//! (`docs/m9-evidence/task33-winmm-probe-r1-windows/`, lines
//! `errtext-wave-w-<code>` and `errtext-midi-w-<code>`; identical in r2 and
//! r3), never from Wine (D1).

use crate::code::{MIDIERR_BASE, MMSYSERR_BADERRNUM, MMSYSERR_INVALPARAM, MMSYSERR_NOERROR, WAVERR_BASE};

/// `MAXERRORLENGTH`: every text is shorter.
pub const MAXERRORLENGTH: usize = 256;

/// `MMSYSERR_NOERROR` (0) to 20: both families' (`errtext-*-w-0` to `-20`).
const MMSYSERR: [&str; 21] = [
    // 0
    "The specified command was carried out.",
    // 1
    "Undefined external error.",
    // 2
    "A device ID has been used that is out of range for your system.",
    // 3
    "The driver was not enabled.",
    // 4
    "The specified device is already in use.  Wait until it is free, and then try again.",
    // 5
    "The specified device handle is invalid.",
    // 6
    "There is no driver installed on your system.",
    // 7
    "There is not enough memory available for this task.  Quit one or more applications to increase available memory, and then try again.",
    // 8
    "This function is not supported.  Use the Capabilities function to determine which functions and messages the driver supports.",
    // 9
    "An error number was specified that is not defined in the system.",
    // 10
    "An invalid flag was passed to a system function.",
    // 11
    "An invalid parameter was passed to a system function.",
    // 12
    "Handle being used simultaneously on another thread (eg callback).",
    // 13
    "Specified alias not found in WIN.INI.",
    // 14
    "The registry database is corrupt.",
    // 15
    "The specified registry key was not found.",
    // 16
    "The registry could not be opened or could not be read.",
    // 17
    "The registry could not be written to.",
    // 18
    "The specified registry key could not be deleted.",
    // 19
    "The specified registry key value could not be found.",
    // 20
    "The driver did not generate a valid OPEN callback.",
];

/// `WAVERR_BASE` (32) to 35: waveOut's only (`errtext-wave-w-32` to `-35`).
const WAVERR: [&str; 4] = [
    // 32
    "The specified format is not supported or cannot be translated.  Use the Capabilities function to determine the supported formats.",
    // 33
    "Cannot perform this operation while media data is still playing.  Reset the device, or wait until the data is finished playing.",
    // 34
    "The wave header was not prepared.  Use the Prepare function to prepare the header, and then try again.",
    // 35
    "Cannot open the device without using the WAVE_ALLOWSYNC flag.  Use the flag, and then try again.",
];

/// `MIDIERR_BASE` (64) to 71: MIDI's only (`errtext-midi-w-64` to `-71`).
const MIDIERR: [&str; 8] = [
    // 64
    "The MIDI header was not prepared.  Use the Prepare function to prepare the header, and then try again.",
    // 65
    "Cannot perform this operation while media data is still playing.  Reset the device, or wait until the data is finished playing.",
    // 66
    "A MIDI map was not found.  There may be a problem with the driver, or the MIDIMAP.CFG file may be corrupt or missing.",
    // 67
    "The port is transmitting data to the device.  Wait until the data has been transmitted, and then try again.",
    // 68
    "The current MIDI Mapper setup refers to a MIDI device that is not installed on the system.  Use MIDI Mapper to edit the setup.",
    // 69
    "The current MIDI setup is damaged.  Copy the original MIDIMAP.CFG file to the Windows SYSTEM directory, and then try again.",
    // 70
    "A MIDI call was made which is invalid with the current open mode. Reopen the device with the correct mode.",
    // 71
    "Driver condition - do not callback this input event",
];

/// Which function asks: the two families share `MMSYSERR`'s texts and have
/// their own beyond it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `waveOutGetErrorTextW`/`A`.
    Wave,
    /// `midiOutGetErrorTextW`.
    Midi,
}

/// The text of `code` for `family`, or `None` when it has none:
/// `MMSYSERR` 21 and up, `WAVERR` 36 and up, `MIDIERR` 72 and up, and a
/// family's codes asked through the other (r1 `errtext-*-w-<code> 9`).
pub fn text(family: Family, code: u32) -> Option<&'static str> {
    let at = |table: &'static [&'static str], base: u32| code.checked_sub(base).and_then(|i| table.get(i as usize));
    match family {
        Family::Wave => at(&MMSYSERR, 0).or_else(|| at(&WAVERR, WAVERR_BASE)).copied(),
        Family::Midi => at(&MMSYSERR, 0).or_else(|| at(&MIDIERR, MIDIERR_BASE)).copied(),
    }
}

/// What an error-text call writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// Nothing: a size of 0.
    Nothing,
    /// The first `units` characters of `text`, then a NUL: the text cut to
    /// the size less one (r1 `errtext-size-1` empty, `errtext-size-5 A de`).
    Text { text: &'static str, units: usize },
}

/// `waveOutGetErrorText*(code, buffer, size)` and `midiOutGetErrorTextW`:
/// what to write, or the error. A size of 0 writes nothing and answers
/// `MMSYSERR_NOERROR` (documented; r1 `errtext-size-0 0 untouched`); then
/// a NULL buffer is `MMSYSERR_INVALPARAM` (r1 `errtext-null 11`,
/// `errtext-midi-null 11`); then a code with no text `MMSYSERR_BADERRNUM`,
/// writing nothing (what Windows writes then is to check, D510 item 1).
/// `size` counts characters, bytes for the ANSI form (the texts are ASCII).
pub fn error_text(family: Family, code: u32, null: bool, size: u32) -> Result<Write, u32> {
    if size == 0 {
        return Ok(Write::Nothing);
    }
    if null {
        return Err(MMSYSERR_INVALPARAM);
    }
    let text = text(family, code).ok_or(MMSYSERR_BADERRNUM)?;
    Ok(Write::Text { text, units: text.len().min(size as usize - 1) })
}

/// What the call returns after [`error_text`] gave something to write.
pub const ERROR_TEXT_OK: u32 = MMSYSERR_NOERROR;
