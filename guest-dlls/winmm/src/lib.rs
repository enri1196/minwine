//! Our winmm.dll (M9 Task 33, D499 to D518, D1189): the time functions,
//! `mmsystemGetVersion`, D499's 19 midiOut and midiStream functions, the
//! 23 waveOut functions and the five PlaySound functions: MIDI answering as
//! Windows does without a device (D510), waveOut over our mmdevapi.dll
//! (D500, D513, D514), PlaySound and sndPlaySound over that waveOut (D518),
//! the multimedia files, and waveIn and `mciSendCommand` answering without a
//! device (D1189).
//!
//! - [`time`]: `timeGetTime`, `timeGetSystemTime`, `timeGetDevCaps`, the
//!   period requests and `mmsystemGetVersion` (D502 items 2 to 4, D505
//!   items 5 and 6, D509);
//! - [`timer`]: `timeSetEvent`, `timeKillEvent` and the timer thread (D502
//!   item 1, D505 items 3 and 4, D509);
//! - [`midi`]: midiOut and midiStream with no MIDI device (D510 item 2);
//! - [`wave`]: waveOut: the devices, the streams, the headers' queue and
//!   the callbacks (D513, D514);
//! - [`sound`]: PlaySound and sndPlaySound, one sound at a time (D518);
//! - [`mmio`]: the multimedia files: disk files, memory files, the
//!   program's I/O procedures, RIFF chunks (D1189);
//! - [`wavein`], [`mci`]: waveIn and `mciSendCommand` with no device (D1189);
//! - [`worker`]: the worker thread that makes every COM call (D513 item 2);
//! - [`com`]: the COM client of mmdevapi (D500, D513);
//! - [`mme`]: what those two share: texts, headers, the window test;
//! - [`handle`], [`strings`]: the handles, and the strings of the A and W
//!   functions, as types (D1338);
//! - [`base`]: the clock, the address waits and the log.
//!
//! Every export has Windows' ordinal (`exports.def`, D510 item 5).
//!
//! The logic that can be tested on the host is in `crates/winmm`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

use guest_common::handle::Handle;
use nt_types::Ptr;
use nt_types::abi::{MidiHdr, MmCkInfo, MmTime, MmioInfo, TimeCaps, WaveFormatEx, WaveHdr, WaveOutCapsA, WaveOutCapsW};

use handle::{HMidiOut, HMidiStream, HMmio, HModule, HWaveIn, HWaveOut};
use ptr::GuestPtr;
use strings::Str;

guest_common::explicit_allocators_only!();

// guest-build's `-export:name,@N` directives: Windows' ordinals (D510
// item 5).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod base;
pub mod com;
pub mod handle;
mod imports;
pub mod mci;
pub mod midi;
pub mod mme;
pub mod mmio;
pub mod ptr;
pub mod sound;
pub mod strings;
pub mod time;
pub mod timer;
pub mod wave;
pub mod wavein;
pub mod worker;

guest_common::dll_entry!();

// Export each function at its `exports.def` ordinal, Windows' (D510 item
// 5): an assembly label that jumps to the Rust function, which
// guest-build's `-export:name,@N` directive exports, as mmdevapi's (D507)
// and dinput8's (D460). A `#[no_mangle]` function would be exported by
// rustc's own list, without the ordinal.
guest_common::own_entry! {
    timeGetTime,
    timeGetSystemTime,
    timeGetDevCaps,
    timeBeginPeriod,
    timeEndPeriod,
    timeSetEvent,
    timeKillEvent,
    mmsystemGetVersion,
    midiOutGetNumDevs,
    midiOutGetDevCapsW,
    midiOutGetDevCapsA,
    midiOutGetErrorTextW,
    midiOutOpen,
    midiOutClose,
    midiOutShortMsg,
    midiOutLongMsg,
    midiOutPrepareHeader,
    midiOutUnprepareHeader,
    midiOutReset,
    midiOutSetVolume,
    midiStreamOpen,
    midiStreamClose,
    midiStreamOut,
    midiStreamPause,
    midiStreamRestart,
    midiStreamStop,
    midiStreamProperty,
    waveOutGetNumDevs,
    waveOutGetDevCapsW,
    waveOutGetDevCapsA,
    waveOutGetErrorTextW,
    waveOutGetErrorTextA,
    waveOutOpen,
    waveOutClose,
    waveOutPrepareHeader,
    waveOutUnprepareHeader,
    waveOutWrite,
    waveOutPause,
    waveOutRestart,
    waveOutReset,
    waveOutBreakLoop,
    waveOutGetPosition,
    waveOutGetPitch,
    waveOutSetPitch,
    waveOutGetPlaybackRate,
    waveOutSetPlaybackRate,
    waveOutGetVolume,
    waveOutSetVolume,
    waveOutGetID,
    waveOutMessage,
    PlaySound,
    PlaySoundA,
    PlaySoundW,
    sndPlaySoundA,
    sndPlaySoundW,
    waveInGetNumDevs,
    waveInGetDevCapsA,
    waveInGetDevCapsW,
    waveInGetErrorTextA,
    waveInGetErrorTextW,
    waveInOpen,
    waveInClose,
    waveInPrepareHeader,
    waveInUnprepareHeader,
    waveInAddBuffer,
    waveInStart,
    waveInStop,
    waveInReset,
    waveInGetPosition,
    waveInGetID,
    waveInMessage,
    mciSendCommandA,
    mciSendCommandW,
    mmioOpenA,
    mmioOpenW,
    mmioClose,
    mmioRead,
    mmioWrite,
    mmioSeek,
    mmioFlush,
    mmioGetInfo,
    mmioSetInfo,
    mmioSetBuffer,
    mmioAdvance,
    mmioSendMessage,
    mmioInstallIOProcA,
    mmioInstallIOProcW,
    mmioRenameA,
    mmioRenameW,
    mmioStringToFOURCCA,
    mmioStringToFOURCCW,
    mmioDescend,
    mmioAscend,
    mmioCreateChunk,
}

/// `DWORD timeGetTime(void)`.
pub extern "system" fn timeGetTime() -> u32 {
    time::get_time()
}

/// `MMRESULT timeGetSystemTime(LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn timeGetSystemTime(mmt: GuestPtr<MmTime>, size: u32) -> u32 {
    time::get_system_time(mmt, size)
}

/// `MMRESULT timeGetDevCaps(LPTIMECAPS ptc, UINT cbtc)`.
pub extern "system" fn timeGetDevCaps(caps: GuestPtr<TimeCaps>, size: u32) -> u32 {
    time::get_dev_caps(caps, size)
}

/// `MMRESULT timeBeginPeriod(UINT uPeriod)`.
pub extern "system" fn timeBeginPeriod(period: u32) -> u32 {
    time::period(true, period)
}

/// `MMRESULT timeEndPeriod(UINT uPeriod)`.
pub extern "system" fn timeEndPeriod(period: u32) -> u32 {
    time::period(false, period)
}

/// `MMRESULT timeSetEvent(UINT uDelay, UINT uResolution, LPTIMECALLBACK
/// lpTimeProc, DWORD_PTR dwUser, UINT fuEvent)`: the event's ID or NULL.
pub extern "system" fn timeSetEvent(delay: u32, resolution: u32, proc: Ptr, user: Ptr, flags: u32) -> u32 {
    timer::set_event(delay, resolution, nt_types::wide(proc), nt_types::wide(user), flags)
}

/// `MMRESULT timeKillEvent(UINT uTimerID)`.
pub extern "system" fn timeKillEvent(id: u32) -> u32 {
    timer::kill_event(id)
}

/// `UINT mmsystemGetVersion(void)`.
pub extern "system" fn mmsystemGetVersion() -> u32 {
    time::version()
}

// ------------------------------------------------------------ midiOut, midiStream (D510 item 2)

/// `UINT midiOutGetNumDevs(void)`.
pub extern "system" fn midiOutGetNumDevs() -> u32 {
    midi::num_devs()
}

/// `MMRESULT midiOutGetDevCapsW(UINT_PTR uDeviceID, LPMIDIOUTCAPSW pmoc,
/// UINT cbmoc)`.
pub extern "system" fn midiOutGetDevCapsW(id: Ptr, caps: GuestPtr<u8>, size: u32) -> u32 {
    midi::dev_caps(nt_types::wide(id), caps, size)
}

/// `MMRESULT midiOutGetDevCapsA(UINT_PTR uDeviceID, LPMIDIOUTCAPSA pmoc,
/// UINT cbmoc)`.
pub extern "system" fn midiOutGetDevCapsA(id: Ptr, caps: GuestPtr<u8>, size: u32) -> u32 {
    midi::dev_caps(nt_types::wide(id), caps, size)
}

/// `MMRESULT midiOutGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn midiOutGetErrorTextW(code: u32, text: GuestPtr<u16>, size: u32) -> u32 {
    midi::error_text(code, text, size)
}

/// `MMRESULT midiOutOpen(LPHMIDIOUT phmo, UINT uDeviceID, DWORD_PTR
/// dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn midiOutOpen(out: GuestPtr<HMidiOut>, id: u32, callback: Ptr, _instance: Ptr, flags: u32) -> u32 {
    midi::open(out, id, nt_types::wide(callback), flags)
}

/// `MMRESULT midiOutClose(HMIDIOUT hmo)`.
pub extern "system" fn midiOutClose(_h: HMidiOut) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutShortMsg(HMIDIOUT hmo, DWORD dwMsg)`.
pub extern "system" fn midiOutShortMsg(_h: HMidiOut, _msg: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutLongMsg(HMIDIOUT hmo, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiOutLongMsg(_h: HMidiOut, hdr: GuestPtr<MidiHdr>, size: u32) -> u32 {
    midi::long_msg(hdr, size)
}

/// `MMRESULT midiOutPrepareHeader(HMIDIOUT hmo, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiOutPrepareHeader(_h: HMidiOut, _hdr: GuestPtr<MidiHdr>, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutUnprepareHeader(HMIDIOUT hmo, LPMIDIHDR pmh, UINT
/// cbmh)`.
pub extern "system" fn midiOutUnprepareHeader(_h: HMidiOut, _hdr: GuestPtr<MidiHdr>, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutReset(HMIDIOUT hmo)`.
pub extern "system" fn midiOutReset(_h: HMidiOut) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutSetVolume(HMIDIOUT hmo, DWORD dwVolume)`.
pub extern "system" fn midiOutSetVolume(h: HMidiOut, _volume: u32) -> u32 {
    midi::set_volume(h)
}

/// `MMRESULT midiStreamOpen(LPHMIDISTRM phms, LPUINT puDeviceID, DWORD
/// cMidi, DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn midiStreamOpen(
    out: GuestPtr<HMidiStream>,
    id: GuestPtr<u32>,
    c_midi: u32,
    callback: Ptr,
    _instance: Ptr,
    flags: u32,
) -> u32 {
    midi::stream_open(out, id, c_midi, nt_types::wide(callback), flags)
}

/// `MMRESULT midiStreamClose(HMIDISTRM hms)`.
pub extern "system" fn midiStreamClose(_h: HMidiStream) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamOut(HMIDISTRM hms, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiStreamOut(_h: HMidiStream, _hdr: GuestPtr<MidiHdr>, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamPause(HMIDISTRM hms)`.
pub extern "system" fn midiStreamPause(_h: HMidiStream) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamRestart(HMIDISTRM hms)`.
pub extern "system" fn midiStreamRestart(_h: HMidiStream) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamStop(HMIDISTRM hms)`.
pub extern "system" fn midiStreamStop(_h: HMidiStream) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamProperty(HMIDISTRM hms, LPBYTE lppropdata, DWORD
/// dwProperty)`.
pub extern "system" fn midiStreamProperty(_h: HMidiStream, _data: GuestPtr<u8>, _property: u32) -> u32 {
    midi::no_handle()
}

// ------------------------------------------------------------ waveOut (D510 item 3, D513, D514)

/// `UINT waveOutGetNumDevs(void)`.
pub extern "system" fn waveOutGetNumDevs() -> u32 {
    wave::count()
}

/// `MMRESULT waveOutGetDevCapsW(UINT_PTR uDeviceID, LPWAVEOUTCAPSW pwoc,
/// UINT cbwoc)`.
pub extern "system" fn waveOutGetDevCapsW(id: HWaveOut, caps: GuestPtr<WaveOutCapsW>, size: u32) -> u32 {
    wave::dev_caps(id, caps.cast(), size, true)
}

/// `MMRESULT waveOutGetDevCapsA(UINT_PTR uDeviceID, LPWAVEOUTCAPSA pwoc,
/// UINT cbwoc)`.
pub extern "system" fn waveOutGetDevCapsA(id: HWaveOut, caps: GuestPtr<WaveOutCapsA>, size: u32) -> u32 {
    wave::dev_caps(id, caps.cast(), size, false)
}

/// `MMRESULT waveOutGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveOutGetErrorTextW(code: u32, text: GuestPtr<u16>, size: u32) -> u32 {
    wave::error_text(code, Str::Wide(text), size)
}

/// `MMRESULT waveOutGetErrorTextA(MMRESULT mmrError, LPSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveOutGetErrorTextA(code: u32, text: GuestPtr<u8>, size: u32) -> u32 {
    wave::error_text(code, Str::Ansi(text), size)
}

/// `MMRESULT waveOutOpen(LPHWAVEOUT phwo, UINT uDeviceID, LPCWAVEFORMATEX
/// pwfx, DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn waveOutOpen(
    out: GuestPtr<HWaveOut>,
    id: u32,
    format: GuestPtr<WaveFormatEx>,
    callback: Ptr,
    instance: Ptr,
    flags: u32,
) -> u32 {
    wave::open(out, id, format, nt_types::wide(callback), instance, flags)
}

/// `MMRESULT waveOutClose(HWAVEOUT hwo)`.
pub extern "system" fn waveOutClose(h: HWaveOut) -> u32 {
    wave::close(h)
}

/// `MMRESULT waveOutPrepareHeader(HWAVEOUT hwo, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveOutPrepareHeader(h: HWaveOut, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    wave::prepare(h, hdr, size)
}

/// `MMRESULT waveOutUnprepareHeader(HWAVEOUT hwo, LPWAVEHDR pwh, UINT
/// cbwh)`.
pub extern "system" fn waveOutUnprepareHeader(h: HWaveOut, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    wave::unprepare(h, hdr, size)
}

/// `MMRESULT waveOutWrite(HWAVEOUT hwo, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveOutWrite(h: HWaveOut, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    wave::write(h, hdr, size)
}

/// `MMRESULT waveOutPause(HWAVEOUT hwo)`.
pub extern "system" fn waveOutPause(h: HWaveOut) -> u32 {
    wave::pause(h)
}

/// `MMRESULT waveOutRestart(HWAVEOUT hwo)`.
pub extern "system" fn waveOutRestart(h: HWaveOut) -> u32 {
    wave::restart(h)
}

/// `MMRESULT waveOutReset(HWAVEOUT hwo)`.
pub extern "system" fn waveOutReset(h: HWaveOut) -> u32 {
    wave::reset(h)
}

/// `MMRESULT waveOutBreakLoop(HWAVEOUT hwo)`.
pub extern "system" fn waveOutBreakLoop(h: HWaveOut) -> u32 {
    wave::break_loop(h)
}

/// `MMRESULT waveOutGetPosition(HWAVEOUT hwo, LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn waveOutGetPosition(h: HWaveOut, mmt: GuestPtr<MmTime>, size: u32) -> u32 {
    wave::position(h, mmt, size)
}

/// `MMRESULT waveOutGetPitch(HWAVEOUT hwo, LPDWORD pdwPitch)`.
pub extern "system" fn waveOutGetPitch(h: HWaveOut, _pitch: GuestPtr<u32>) -> u32 {
    wave::pitch(h)
}

/// `MMRESULT waveOutSetPitch(HWAVEOUT hwo, DWORD dwPitch)`.
pub extern "system" fn waveOutSetPitch(h: HWaveOut, _pitch: u32) -> u32 {
    wave::pitch(h)
}

/// `MMRESULT waveOutGetPlaybackRate(HWAVEOUT hwo, LPDWORD pdwRate)`.
pub extern "system" fn waveOutGetPlaybackRate(h: HWaveOut, rate: GuestPtr<u32>) -> u32 {
    wave::get_rate(h, rate)
}

/// `MMRESULT waveOutSetPlaybackRate(HWAVEOUT hwo, DWORD dwRate)`.
pub extern "system" fn waveOutSetPlaybackRate(h: HWaveOut, rate: u32) -> u32 {
    wave::set_rate(h, rate)
}

/// `MMRESULT waveOutGetVolume(HWAVEOUT hwo, LPDWORD pdwVolume)`: on a
/// failure the value is left as it was (r1 `wave-getvolume-id-0 2
/// 0xcccccccc`).
pub extern "system" fn waveOutGetVolume(h: HWaveOut, volume: GuestPtr<u32>) -> u32 {
    wave::get_volume(h, volume)
}

/// `MMRESULT waveOutSetVolume(HWAVEOUT hwo, DWORD dwVolume)`.
pub extern "system" fn waveOutSetVolume(h: HWaveOut, volume: u32) -> u32 {
    wave::set_volume(h, volume)
}

/// `MMRESULT waveOutGetID(HWAVEOUT hwo, LPUINT puDeviceID)`.
pub extern "system" fn waveOutGetID(h: HWaveOut, id: GuestPtr<u32>) -> u32 {
    wave::get_id(h, id)
}

/// `MMRESULT waveOutMessage(HWAVEOUT hwo, UINT uMsg, DWORD_PTR dw1,
/// DWORD_PTR dw2)`.
pub extern "system" fn waveOutMessage(h: HWaveOut, msg: u32, dw1: Ptr, dw2: Ptr) -> u32 {
    wave::message(h, msg, nt_types::wide(dw1), nt_types::wide(dw2))
}

// ------------------------------------------------------------ PlaySound (D518)

/// `BOOL PlaySound(LPCSTR pszSound, HMODULE hmod, DWORD fdwSound)`: the
/// bare name is an export of its own, not `PlaySoundA`'s address (D520:
/// native run r5 `ps-export-bare-is-a no`), and plays as `PlaySoundA`, the
/// documented ANSI form of the generic name (which form Windows' takes is to
/// check).
pub extern "system" fn PlaySound(name: GuestPtr<u8>, module: HModule, flags: u32) -> u32 {
    sound::play_sound(Str::Ansi(name), module, flags)
}

/// `BOOL PlaySoundA(LPCSTR pszSound, HMODULE hmod, DWORD fdwSound)`.
pub extern "system" fn PlaySoundA(name: GuestPtr<u8>, module: HModule, flags: u32) -> u32 {
    sound::play_sound(Str::Ansi(name), module, flags)
}

/// `BOOL PlaySoundW(LPCWSTR pszSound, HMODULE hmod, DWORD fdwSound)`.
pub extern "system" fn PlaySoundW(name: GuestPtr<u16>, module: HModule, flags: u32) -> u32 {
    sound::play_sound(Str::Wide(name), module, flags)
}

/// `BOOL sndPlaySoundA(LPCSTR lpszSound, UINT fuSound)`: PlaySound with
/// `hmod` NULL and the flags as they are (D518 item 7).
pub extern "system" fn sndPlaySoundA(name: GuestPtr<u8>, flags: u32) -> u32 {
    sound::play_sound(Str::Ansi(name), HModule::NULL, flags)
}

/// `BOOL sndPlaySoundW(LPCWSTR lpszSound, UINT fuSound)`.
pub extern "system" fn sndPlaySoundW(name: GuestPtr<u16>, flags: u32) -> u32 {
    sound::play_sound(Str::Wide(name), HModule::NULL, flags)
}

// ------------------------------------------------------------ waveIn, MCI (D1189)

/// `UINT waveInGetNumDevs(void)`.
pub extern "system" fn waveInGetNumDevs() -> u32 {
    wavein::num_devs()
}

/// `MMRESULT waveInGetDevCapsA(UINT_PTR uDeviceID, LPWAVEINCAPSA pwic, UINT
/// cbwic)`.
pub extern "system" fn waveInGetDevCapsA(_id: Ptr, caps: GuestPtr<u8>, size: u32) -> u32 {
    wavein::dev_caps(caps, size)
}

/// `MMRESULT waveInGetDevCapsW(UINT_PTR uDeviceID, LPWAVEINCAPSW pwic, UINT
/// cbwic)`.
pub extern "system" fn waveInGetDevCapsW(_id: Ptr, caps: GuestPtr<u8>, size: u32) -> u32 {
    wavein::dev_caps(caps, size)
}

/// `MMRESULT waveInGetErrorTextA(MMRESULT mmrError, LPSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveInGetErrorTextA(code: u32, text: GuestPtr<u8>, size: u32) -> u32 {
    wave::error_text(code, Str::Ansi(text), size)
}

/// `MMRESULT waveInGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveInGetErrorTextW(code: u32, text: GuestPtr<u16>, size: u32) -> u32 {
    wave::error_text(code, Str::Wide(text), size)
}

/// `MMRESULT waveInOpen(LPHWAVEIN phwi, UINT uDeviceID, LPCWAVEFORMATEX pwfx,
/// DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn waveInOpen(
    out: GuestPtr<HWaveIn>,
    _id: u32,
    format: GuestPtr<WaveFormatEx>,
    _callback: Ptr,
    _instance: Ptr,
    flags: u32,
) -> u32 {
    wavein::open(out, format, flags)
}

/// `MMRESULT waveInClose(HWAVEIN hwi)`.
pub extern "system" fn waveInClose(_h: HWaveIn) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInPrepareHeader(HWAVEIN hwi, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveInPrepareHeader(_h: HWaveIn, _hdr: GuestPtr<WaveHdr>, _size: u32) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInUnprepareHeader(HWAVEIN hwi, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveInUnprepareHeader(_h: HWaveIn, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    wavein::unprepare(hdr, size)
}

/// `MMRESULT waveInAddBuffer(HWAVEIN hwi, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveInAddBuffer(_h: HWaveIn, hdr: GuestPtr<WaveHdr>, size: u32) -> u32 {
    wavein::add_buffer(hdr, size)
}

/// `MMRESULT waveInStart(HWAVEIN hwi)`.
pub extern "system" fn waveInStart(_h: HWaveIn) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInStop(HWAVEIN hwi)`.
pub extern "system" fn waveInStop(_h: HWaveIn) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInReset(HWAVEIN hwi)`.
pub extern "system" fn waveInReset(_h: HWaveIn) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInGetPosition(HWAVEIN hwi, LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn waveInGetPosition(_h: HWaveIn, _mmt: GuestPtr<MmTime>, _size: u32) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInGetID(HWAVEIN hwi, LPUINT puDeviceID)`.
pub extern "system" fn waveInGetID(_h: HWaveIn, _id: GuestPtr<u32>) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInMessage(HWAVEIN hwi, UINT uMsg, DWORD_PTR dw1, DWORD_PTR
/// dw2)`.
pub extern "system" fn waveInMessage(_h: HWaveIn, _msg: u32, _dw1: Ptr, _dw2: Ptr) -> u32 {
    wavein::no_device()
}

/// `MCIERROR mciSendCommandA(MCIDEVICEID mciId, UINT uMsg, DWORD_PTR
/// dwParam1, DWORD_PTR dwParam2)`.
pub extern "system" fn mciSendCommandA(id: u32, msg: u32, flags: Ptr, parms: Ptr) -> u32 {
    mci::send_command(id, msg, nt_types::wide(flags) as u32, nt_types::wide(parms), false)
}

/// `MCIERROR mciSendCommandW(MCIDEVICEID mciId, UINT uMsg, DWORD_PTR
/// dwParam1, DWORD_PTR dwParam2)`.
pub extern "system" fn mciSendCommandW(id: u32, msg: u32, flags: Ptr, parms: Ptr) -> u32 {
    mci::send_command(id, msg, nt_types::wide(flags) as u32, nt_types::wide(parms), true)
}

// ------------------------------------------------------------ the multimedia files (D1189)

/// `HMMIO mmioOpenA(LPSTR pszFileName, LPMMIOINFO pmmioinfo, DWORD fdwOpen)`.
pub extern "system" fn mmioOpenA(name: GuestPtr<u8>, info: GuestPtr<MmioInfo>, flags: u32) -> HMmio {
    mmio::open(Str::Ansi(name), info, flags)
}

/// `HMMIO mmioOpenW(LPWSTR pszFileName, LPMMIOINFO pmmioinfo, DWORD fdwOpen)`.
pub extern "system" fn mmioOpenW(name: GuestPtr<u16>, info: GuestPtr<MmioInfo>, flags: u32) -> HMmio {
    mmio::open(Str::Wide(name), info, flags)
}

/// `MMRESULT mmioClose(HMMIO hmmio, UINT fuClose)`.
pub extern "system" fn mmioClose(h: HMmio, flags: u32) -> u32 {
    mmio::close(h, flags)
}

/// `LONG mmioRead(HMMIO hmmio, HPSTR pch, LONG cch)`.
pub extern "system" fn mmioRead(h: HMmio, buffer: GuestPtr<u8>, n: i32) -> i32 {
    mmio::read(h, buffer, n)
}

/// `LONG mmioWrite(HMMIO hmmio, const char *pch, LONG cch)`.
pub extern "system" fn mmioWrite(h: HMmio, buffer: GuestPtr<u8>, n: i32) -> i32 {
    mmio::write(h, buffer, n)
}

/// `LONG mmioSeek(HMMIO hmmio, LONG lOffset, int iOrigin)`.
pub extern "system" fn mmioSeek(h: HMmio, offset: i32, origin: u32) -> i32 {
    mmio::seek(h, offset, origin)
}

/// `MMRESULT mmioFlush(HMMIO hmmio, UINT fuFlush)`.
pub extern "system" fn mmioFlush(h: HMmio, flags: u32) -> u32 {
    mmio::flush(h, flags)
}

/// `MMRESULT mmioGetInfo(HMMIO hmmio, LPMMIOINFO pmmioinfo, UINT fuInfo)`.
pub extern "system" fn mmioGetInfo(h: HMmio, info: GuestPtr<MmioInfo>, _flags: u32) -> u32 {
    mmio::get_info(h, info)
}

/// `MMRESULT mmioSetInfo(HMMIO hmmio, LPCMMIOINFO pmmioinfo, UINT fuInfo)`.
pub extern "system" fn mmioSetInfo(h: HMmio, info: GuestPtr<MmioInfo>, _flags: u32) -> u32 {
    mmio::set_info(h, info)
}

/// `MMRESULT mmioSetBuffer(HMMIO hmmio, LPSTR pchBuffer, LONG cchBuffer, UINT
/// fuBuffer)`.
pub extern "system" fn mmioSetBuffer(h: HMmio, buffer: GuestPtr<u8>, len: i32, _flags: u32) -> u32 {
    mmio::set_buffer(h, buffer, len)
}

/// `MMRESULT mmioAdvance(HMMIO hmmio, LPMMIOINFO pmmioinfo, UINT fuAdvance)`.
pub extern "system" fn mmioAdvance(h: HMmio, info: GuestPtr<MmioInfo>, flags: u32) -> u32 {
    mmio::advance(h, info, flags)
}

/// `LRESULT mmioSendMessage(HMMIO hmmio, UINT uMsg, LPARAM lParam1, LPARAM
/// lParam2)`.
pub extern "system" fn mmioSendMessage(h: HMmio, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    mmio::send_message(h, msg, a, b)
}

/// `LPMMIOPROC mmioInstallIOProcA(FOURCC fccIOProc, LPMMIOPROC pIOProc, DWORD
/// dwFlags)`.
pub extern "system" fn mmioInstallIOProcA(code: u32, proc: Ptr, flags: u32) -> Ptr {
    nt_types::narrow(mmio::install(code, nt_types::wide(proc), flags, false))
}

/// `LPMMIOPROC mmioInstallIOProcW(FOURCC fccIOProc, LPMMIOPROC pIOProc, DWORD
/// dwFlags)`.
pub extern "system" fn mmioInstallIOProcW(code: u32, proc: Ptr, flags: u32) -> Ptr {
    nt_types::narrow(mmio::install(code, nt_types::wide(proc), flags, true))
}

/// `MMRESULT mmioRenameA(LPCSTR pszFileName, LPCSTR pszNewFileName,
/// LPCMMIOINFO pmmioinfo, DWORD fdwRename)`.
pub extern "system" fn mmioRenameA(old: GuestPtr<u8>, new: GuestPtr<u8>, info: GuestPtr<MmioInfo>, _flags: u32) -> u32 {
    mmio::rename(Str::Ansi(old), Str::Ansi(new), info)
}

/// `MMRESULT mmioRenameW(LPCWSTR pszFileName, LPCWSTR pszNewFileName,
/// LPCMMIOINFO pmmioinfo, DWORD fdwRename)`.
pub extern "system" fn mmioRenameW(
    old: GuestPtr<u16>,
    new: GuestPtr<u16>,
    info: GuestPtr<MmioInfo>,
    _flags: u32,
) -> u32 {
    mmio::rename(Str::Wide(old), Str::Wide(new), info)
}

/// `FOURCC mmioStringToFOURCCA(LPCSTR sz, UINT uFlags)`.
pub extern "system" fn mmioStringToFOURCCA(s: GuestPtr<u8>, flags: u32) -> u32 {
    mmio::string_to_fourcc(Str::Ansi(s), flags)
}

/// `FOURCC mmioStringToFOURCCW(LPCWSTR sz, UINT uFlags)`.
pub extern "system" fn mmioStringToFOURCCW(s: GuestPtr<u16>, flags: u32) -> u32 {
    mmio::string_to_fourcc(Str::Wide(s), flags)
}

/// `MMRESULT mmioDescend(HMMIO hmmio, LPMMCKINFO pmmcki, const MMCKINFO
/// *pmmckiParent, UINT fuDescend)`.
pub extern "system" fn mmioDescend(h: HMmio, ck: GuestPtr<MmCkInfo>, parent: GuestPtr<MmCkInfo>, flags: u32) -> u32 {
    mmio::descend(h, ck, parent, flags)
}

/// `MMRESULT mmioAscend(HMMIO hmmio, LPMMCKINFO pmmcki, UINT fuAscend)`.
pub extern "system" fn mmioAscend(h: HMmio, ck: GuestPtr<MmCkInfo>, _flags: u32) -> u32 {
    mmio::ascend(h, ck)
}

/// `MMRESULT mmioCreateChunk(HMMIO hmmio, LPMMCKINFO pmmcki, UINT fuCreate)`.
pub extern "system" fn mmioCreateChunk(h: HMmio, ck: GuestPtr<MmCkInfo>, flags: u32) -> u32 {
    mmio::create_chunk(h, ck, flags)
}
