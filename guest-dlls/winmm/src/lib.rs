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
//! - [`base`]: the heap, the locks, the clock and the log.
//!
//! Every export has Windows' ordinal (`exports.def`, D510 item 5).
//!
//! The logic that can be tested on the host is in `crates/winmm`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

use nt_types::Ptr;

guest_common::explicit_allocators_only!();

// guest-build's `-export:name,@N` directives: Windows' ordinals (D510
// item 5).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod base;
pub mod com;
mod imports;
pub mod mci;
pub mod midi;
pub mod mme;
pub mod mmio;
pub mod ptr;
pub mod sound;
pub mod time;
pub mod timer;
pub mod wave;
pub mod wavein;
pub mod worker;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The tables, made once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(time::init() && timer::init() && wave::init() && sound::init() && mmio::init())
}

guest_common::dll_entry!(dll_main);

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
pub extern "system" fn timeGetSystemTime(mmt: Ptr, size: u32) -> u32 {
    let mmt = nt_types::wide(mmt);
    time::get_system_time(mmt, size)
}

/// `MMRESULT timeGetDevCaps(LPTIMECAPS ptc, UINT cbtc)`.
pub extern "system" fn timeGetDevCaps(caps: Ptr, size: u32) -> u32 {
    let caps = nt_types::wide(caps);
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
    let proc = nt_types::wide(proc);
    let user = nt_types::wide(user);
    timer::set_event(delay, resolution, proc, user, flags)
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
pub extern "system" fn midiOutGetDevCapsW(id: Ptr, caps: Ptr, size: u32) -> u32 {
    let id = nt_types::wide(id);
    let caps = nt_types::wide(caps);
    midi::dev_caps(id, caps, size)
}

/// `MMRESULT midiOutGetDevCapsA(UINT_PTR uDeviceID, LPMIDIOUTCAPSA pmoc,
/// UINT cbmoc)`.
pub extern "system" fn midiOutGetDevCapsA(id: Ptr, caps: Ptr, size: u32) -> u32 {
    let id = nt_types::wide(id);
    let caps = nt_types::wide(caps);
    midi::dev_caps(id, caps, size)
}

/// `MMRESULT midiOutGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn midiOutGetErrorTextW(code: u32, text: Ptr, size: u32) -> u32 {
    let text = nt_types::wide(text);
    midi::error_text(code, text, size)
}

/// `MMRESULT midiOutOpen(LPHMIDIOUT phmo, UINT uDeviceID, DWORD_PTR
/// dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn midiOutOpen(out: Ptr, id: u32, callback: Ptr, _instance: Ptr, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let callback = nt_types::wide(callback);
    midi::open(out, id, callback, flags)
}

/// `MMRESULT midiOutClose(HMIDIOUT hmo)`.
pub extern "system" fn midiOutClose(_h: Ptr) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutShortMsg(HMIDIOUT hmo, DWORD dwMsg)`.
pub extern "system" fn midiOutShortMsg(_h: Ptr, _msg: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutLongMsg(HMIDIOUT hmo, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiOutLongMsg(_h: Ptr, hdr: Ptr, size: u32) -> u32 {
    let hdr = nt_types::wide(hdr);
    midi::long_msg(hdr, size)
}

/// `MMRESULT midiOutPrepareHeader(HMIDIOUT hmo, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiOutPrepareHeader(_h: Ptr, _hdr: Ptr, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutUnprepareHeader(HMIDIOUT hmo, LPMIDIHDR pmh, UINT
/// cbmh)`.
pub extern "system" fn midiOutUnprepareHeader(_h: Ptr, _hdr: Ptr, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutReset(HMIDIOUT hmo)`.
pub extern "system" fn midiOutReset(_h: Ptr) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutSetVolume(HMIDIOUT hmo, DWORD dwVolume)`.
pub extern "system" fn midiOutSetVolume(h: Ptr, _volume: u32) -> u32 {
    let h = nt_types::wide(h);
    midi::set_volume(h)
}

/// `MMRESULT midiStreamOpen(LPHMIDISTRM phms, LPUINT puDeviceID, DWORD
/// cMidi, DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn midiStreamOpen(
    out: Ptr,
    id: Ptr,
    c_midi: u32,
    callback: Ptr,
    _instance: Ptr,
    flags: u32,
) -> u32 {
    let out = nt_types::wide(out);
    let id = nt_types::wide(id);
    let callback = nt_types::wide(callback);
    midi::stream_open(out, id, c_midi, callback, flags)
}

/// `MMRESULT midiStreamClose(HMIDISTRM hms)`.
pub extern "system" fn midiStreamClose(_h: Ptr) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamOut(HMIDISTRM hms, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiStreamOut(_h: Ptr, _hdr: Ptr, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamPause(HMIDISTRM hms)`.
pub extern "system" fn midiStreamPause(_h: Ptr) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamRestart(HMIDISTRM hms)`.
pub extern "system" fn midiStreamRestart(_h: Ptr) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamStop(HMIDISTRM hms)`.
pub extern "system" fn midiStreamStop(_h: Ptr) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamProperty(HMIDISTRM hms, LPBYTE lppropdata, DWORD
/// dwProperty)`.
pub extern "system" fn midiStreamProperty(_h: Ptr, _data: Ptr, _property: u32) -> u32 {
    midi::no_handle()
}

// ------------------------------------------------------------ waveOut (D510 item 3, D513, D514)

/// `UINT waveOutGetNumDevs(void)`.
pub extern "system" fn waveOutGetNumDevs() -> u32 {
    wave::count()
}

/// `MMRESULT waveOutGetDevCapsW(UINT_PTR uDeviceID, LPWAVEOUTCAPSW pwoc,
/// UINT cbwoc)`.
pub extern "system" fn waveOutGetDevCapsW(id: Ptr, caps: Ptr, size: u32) -> u32 {
    let id = nt_types::wide(id);
    let caps = nt_types::wide(caps);
    wave::dev_caps(id, caps, size, true)
}

/// `MMRESULT waveOutGetDevCapsA(UINT_PTR uDeviceID, LPWAVEOUTCAPSA pwoc,
/// UINT cbwoc)`.
pub extern "system" fn waveOutGetDevCapsA(id: Ptr, caps: Ptr, size: u32) -> u32 {
    let id = nt_types::wide(id);
    let caps = nt_types::wide(caps);
    wave::dev_caps(id, caps, size, false)
}

/// `MMRESULT waveOutGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveOutGetErrorTextW(code: u32, text: Ptr, size: u32) -> u32 {
    let text = nt_types::wide(text);
    wave::error_text(code, text, size, true)
}

/// `MMRESULT waveOutGetErrorTextA(MMRESULT mmrError, LPSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveOutGetErrorTextA(code: u32, text: Ptr, size: u32) -> u32 {
    let text = nt_types::wide(text);
    wave::error_text(code, text, size, false)
}

/// `MMRESULT waveOutOpen(LPHWAVEOUT phwo, UINT uDeviceID, LPCWAVEFORMATEX
/// pwfx, DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn waveOutOpen(out: Ptr, id: u32, format: Ptr, callback: Ptr, instance: Ptr, flags: u32) -> u32 {
    let out = nt_types::wide(out);
    let format = nt_types::wide(format);
    let callback = nt_types::wide(callback);
    let instance = nt_types::wide(instance);
    wave::open(out, id, format, callback, instance, flags)
}

/// `MMRESULT waveOutClose(HWAVEOUT hwo)`.
pub extern "system" fn waveOutClose(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    wave::close(h)
}

/// `MMRESULT waveOutPrepareHeader(HWAVEOUT hwo, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveOutPrepareHeader(h: Ptr, hdr: Ptr, size: u32) -> u32 {
    let h = nt_types::wide(h);
    let hdr = nt_types::wide(hdr);
    wave::prepare(h, hdr, size)
}

/// `MMRESULT waveOutUnprepareHeader(HWAVEOUT hwo, LPWAVEHDR pwh, UINT
/// cbwh)`.
pub extern "system" fn waveOutUnprepareHeader(h: Ptr, hdr: Ptr, size: u32) -> u32 {
    let h = nt_types::wide(h);
    let hdr = nt_types::wide(hdr);
    wave::unprepare(h, hdr, size)
}

/// `MMRESULT waveOutWrite(HWAVEOUT hwo, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveOutWrite(h: Ptr, hdr: Ptr, size: u32) -> u32 {
    let h = nt_types::wide(h);
    let hdr = nt_types::wide(hdr);
    wave::write(h, hdr, size)
}

/// `MMRESULT waveOutPause(HWAVEOUT hwo)`.
pub extern "system" fn waveOutPause(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    wave::pause(h)
}

/// `MMRESULT waveOutRestart(HWAVEOUT hwo)`.
pub extern "system" fn waveOutRestart(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    wave::restart(h)
}

/// `MMRESULT waveOutReset(HWAVEOUT hwo)`.
pub extern "system" fn waveOutReset(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    wave::reset(h)
}

/// `MMRESULT waveOutBreakLoop(HWAVEOUT hwo)`.
pub extern "system" fn waveOutBreakLoop(h: Ptr) -> u32 {
    let h = nt_types::wide(h);
    wave::break_loop(h)
}

/// `MMRESULT waveOutGetPosition(HWAVEOUT hwo, LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn waveOutGetPosition(h: Ptr, mmt: Ptr, size: u32) -> u32 {
    let h = nt_types::wide(h);
    let mmt = nt_types::wide(mmt);
    wave::position(h, mmt, size)
}

/// `MMRESULT waveOutGetPitch(HWAVEOUT hwo, LPDWORD pdwPitch)`.
pub extern "system" fn waveOutGetPitch(h: Ptr, _pitch: Ptr) -> u32 {
    let h = nt_types::wide(h);
    wave::pitch(h)
}

/// `MMRESULT waveOutSetPitch(HWAVEOUT hwo, DWORD dwPitch)`.
pub extern "system" fn waveOutSetPitch(h: Ptr, _pitch: u32) -> u32 {
    let h = nt_types::wide(h);
    wave::pitch(h)
}

/// `MMRESULT waveOutGetPlaybackRate(HWAVEOUT hwo, LPDWORD pdwRate)`.
pub extern "system" fn waveOutGetPlaybackRate(h: Ptr, rate: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let rate = nt_types::wide(rate);
    wave::get_rate(h, rate)
}

/// `MMRESULT waveOutSetPlaybackRate(HWAVEOUT hwo, DWORD dwRate)`.
pub extern "system" fn waveOutSetPlaybackRate(h: Ptr, rate: u32) -> u32 {
    let h = nt_types::wide(h);
    wave::set_rate(h, rate)
}

/// `MMRESULT waveOutGetVolume(HWAVEOUT hwo, LPDWORD pdwVolume)`: on a
/// failure the value is left as it was (r1 `wave-getvolume-id-0 2
/// 0xcccccccc`).
pub extern "system" fn waveOutGetVolume(h: Ptr, volume: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let volume = nt_types::wide(volume);
    wave::volume(h, false, volume)
}

/// `MMRESULT waveOutSetVolume(HWAVEOUT hwo, DWORD dwVolume)`.
pub extern "system" fn waveOutSetVolume(h: Ptr, volume: u32) -> u32 {
    let h = nt_types::wide(h);
    wave::volume(h, true, u64::from(volume))
}

/// `MMRESULT waveOutGetID(HWAVEOUT hwo, LPUINT puDeviceID)`.
pub extern "system" fn waveOutGetID(h: Ptr, id: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let id = nt_types::wide(id);
    wave::get_id(h, id)
}

/// `MMRESULT waveOutMessage(HWAVEOUT hwo, UINT uMsg, DWORD_PTR dw1,
/// DWORD_PTR dw2)`.
pub extern "system" fn waveOutMessage(h: Ptr, msg: u32, dw1: Ptr, dw2: Ptr) -> u32 {
    let h = nt_types::wide(h);
    let dw1 = nt_types::wide(dw1);
    let dw2 = nt_types::wide(dw2);
    wave::message(h, msg, dw1, dw2)
}

// ------------------------------------------------------------ PlaySound (D518)

/// `BOOL PlaySound(LPCSTR pszSound, HMODULE hmod, DWORD fdwSound)`: the
/// bare name is an export of its own, not `PlaySoundA`'s address (D520:
/// native run r5 `ps-export-bare-is-a no`), and plays as `PlaySoundA`, the
/// documented ANSI form of the generic name (which form Windows' takes is to
/// check).
pub extern "system" fn PlaySound(name: Ptr, module: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let module = nt_types::wide(module);
    sound::play_sound(name, module, flags, true)
}

/// `BOOL PlaySoundA(LPCSTR pszSound, HMODULE hmod, DWORD fdwSound)`.
pub extern "system" fn PlaySoundA(name: Ptr, module: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let module = nt_types::wide(module);
    sound::play_sound(name, module, flags, true)
}

/// `BOOL PlaySoundW(LPCWSTR pszSound, HMODULE hmod, DWORD fdwSound)`.
pub extern "system" fn PlaySoundW(name: Ptr, module: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    let module = nt_types::wide(module);
    sound::play_sound(name, module, flags, false)
}

/// `BOOL sndPlaySoundA(LPCSTR lpszSound, UINT fuSound)`: PlaySound with
/// `hmod` NULL and the flags as they are (D518 item 7).
pub extern "system" fn sndPlaySoundA(name: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    sound::play_sound(name, 0, flags, true)
}

/// `BOOL sndPlaySoundW(LPCWSTR lpszSound, UINT fuSound)`.
pub extern "system" fn sndPlaySoundW(name: Ptr, flags: u32) -> u32 {
    let name = nt_types::wide(name);
    sound::play_sound(name, 0, flags, false)
}

// ------------------------------------------------------------ waveIn, MCI (D1189)

/// `UINT waveInGetNumDevs(void)`.
pub extern "system" fn waveInGetNumDevs() -> u32 {
    wavein::num_devs()
}

/// `MMRESULT waveInGetDevCapsA(UINT_PTR uDeviceID, LPWAVEINCAPSA pwic, UINT
/// cbwic)`.
pub extern "system" fn waveInGetDevCapsA(_id: Ptr, caps: Ptr, size: u32) -> u32 {
    wavein::dev_caps(nt_types::wide(caps), size)
}

/// `MMRESULT waveInGetDevCapsW(UINT_PTR uDeviceID, LPWAVEINCAPSW pwic, UINT
/// cbwic)`.
pub extern "system" fn waveInGetDevCapsW(_id: Ptr, caps: Ptr, size: u32) -> u32 {
    wavein::dev_caps(nt_types::wide(caps), size)
}

/// `MMRESULT waveInGetErrorTextA(MMRESULT mmrError, LPSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveInGetErrorTextA(code: u32, text: Ptr, size: u32) -> u32 {
    wave::error_text(code, nt_types::wide(text), size, false)
}

/// `MMRESULT waveInGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveInGetErrorTextW(code: u32, text: Ptr, size: u32) -> u32 {
    wave::error_text(code, nt_types::wide(text), size, true)
}

/// `MMRESULT waveInOpen(LPHWAVEIN phwi, UINT uDeviceID, LPCWAVEFORMATEX pwfx,
/// DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn waveInOpen(out: Ptr, _id: u32, format: Ptr, _callback: Ptr, _instance: Ptr, flags: u32) -> u32 {
    wavein::open(nt_types::wide(out), nt_types::wide(format), flags)
}

/// `MMRESULT waveInClose(HWAVEIN hwi)`.
pub extern "system" fn waveInClose(_h: Ptr) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInPrepareHeader(HWAVEIN hwi, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveInPrepareHeader(_h: Ptr, _hdr: Ptr, _size: u32) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInUnprepareHeader(HWAVEIN hwi, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveInUnprepareHeader(_h: Ptr, hdr: Ptr, size: u32) -> u32 {
    wavein::unprepare(nt_types::wide(hdr), size)
}

/// `MMRESULT waveInAddBuffer(HWAVEIN hwi, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveInAddBuffer(_h: Ptr, hdr: Ptr, size: u32) -> u32 {
    wavein::add_buffer(nt_types::wide(hdr), size)
}

/// `MMRESULT waveInStart(HWAVEIN hwi)`.
pub extern "system" fn waveInStart(_h: Ptr) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInStop(HWAVEIN hwi)`.
pub extern "system" fn waveInStop(_h: Ptr) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInReset(HWAVEIN hwi)`.
pub extern "system" fn waveInReset(_h: Ptr) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInGetPosition(HWAVEIN hwi, LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn waveInGetPosition(_h: Ptr, _mmt: Ptr, _size: u32) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInGetID(HWAVEIN hwi, LPUINT puDeviceID)`.
pub extern "system" fn waveInGetID(_h: Ptr, _id: Ptr) -> u32 {
    wavein::no_handle()
}

/// `MMRESULT waveInMessage(HWAVEIN hwi, UINT uMsg, DWORD_PTR dw1, DWORD_PTR
/// dw2)`.
pub extern "system" fn waveInMessage(_h: Ptr, _msg: u32, _dw1: Ptr, _dw2: Ptr) -> u32 {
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
pub extern "system" fn mmioOpenA(name: Ptr, info: Ptr, flags: u32) -> Ptr {
    nt_types::narrow(mmio::open(nt_types::wide(name), nt_types::wide(info), flags, false))
}

/// `HMMIO mmioOpenW(LPWSTR pszFileName, LPMMIOINFO pmmioinfo, DWORD fdwOpen)`.
pub extern "system" fn mmioOpenW(name: Ptr, info: Ptr, flags: u32) -> Ptr {
    nt_types::narrow(mmio::open(nt_types::wide(name), nt_types::wide(info), flags, true))
}

/// `MMRESULT mmioClose(HMMIO hmmio, UINT fuClose)`.
pub extern "system" fn mmioClose(h: Ptr, flags: u32) -> u32 {
    mmio::close(nt_types::wide(h), flags)
}

/// `LONG mmioRead(HMMIO hmmio, HPSTR pch, LONG cch)`.
pub extern "system" fn mmioRead(h: Ptr, buffer: Ptr, n: i32) -> i32 {
    mmio::read(nt_types::wide(h), nt_types::wide(buffer), n)
}

/// `LONG mmioWrite(HMMIO hmmio, const char *pch, LONG cch)`.
pub extern "system" fn mmioWrite(h: Ptr, buffer: Ptr, n: i32) -> i32 {
    mmio::write(nt_types::wide(h), nt_types::wide(buffer), n)
}

/// `LONG mmioSeek(HMMIO hmmio, LONG lOffset, int iOrigin)`.
pub extern "system" fn mmioSeek(h: Ptr, offset: i32, origin: u32) -> i32 {
    mmio::seek(nt_types::wide(h), offset, origin)
}

/// `MMRESULT mmioFlush(HMMIO hmmio, UINT fuFlush)`.
pub extern "system" fn mmioFlush(h: Ptr, flags: u32) -> u32 {
    mmio::flush(nt_types::wide(h), flags)
}

/// `MMRESULT mmioGetInfo(HMMIO hmmio, LPMMIOINFO pmmioinfo, UINT fuInfo)`.
pub extern "system" fn mmioGetInfo(h: Ptr, info: Ptr, _flags: u32) -> u32 {
    mmio::get_info(nt_types::wide(h), nt_types::wide(info))
}

/// `MMRESULT mmioSetInfo(HMMIO hmmio, LPCMMIOINFO pmmioinfo, UINT fuInfo)`.
pub extern "system" fn mmioSetInfo(h: Ptr, info: Ptr, _flags: u32) -> u32 {
    mmio::set_info(nt_types::wide(h), nt_types::wide(info))
}

/// `MMRESULT mmioSetBuffer(HMMIO hmmio, LPSTR pchBuffer, LONG cchBuffer, UINT
/// fuBuffer)`.
pub extern "system" fn mmioSetBuffer(h: Ptr, buffer: Ptr, len: i32, _flags: u32) -> u32 {
    mmio::set_buffer(nt_types::wide(h), nt_types::wide(buffer), len)
}

/// `MMRESULT mmioAdvance(HMMIO hmmio, LPMMIOINFO pmmioinfo, UINT fuAdvance)`.
pub extern "system" fn mmioAdvance(h: Ptr, info: Ptr, flags: u32) -> u32 {
    mmio::advance(nt_types::wide(h), nt_types::wide(info), flags)
}

/// `LRESULT mmioSendMessage(HMMIO hmmio, UINT uMsg, LPARAM lParam1, LPARAM
/// lParam2)`.
pub extern "system" fn mmioSendMessage(h: Ptr, msg: u32, a: Ptr, b: Ptr) -> Ptr {
    nt_types::narrow(mmio::send_message(nt_types::wide(h), msg, nt_types::wide(a), nt_types::wide(b)))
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
pub extern "system" fn mmioRenameA(old: Ptr, new: Ptr, info: Ptr, _flags: u32) -> u32 {
    mmio::rename(nt_types::wide(old), nt_types::wide(new), nt_types::wide(info), false)
}

/// `MMRESULT mmioRenameW(LPCWSTR pszFileName, LPCWSTR pszNewFileName,
/// LPCMMIOINFO pmmioinfo, DWORD fdwRename)`.
pub extern "system" fn mmioRenameW(old: Ptr, new: Ptr, info: Ptr, _flags: u32) -> u32 {
    mmio::rename(nt_types::wide(old), nt_types::wide(new), nt_types::wide(info), true)
}

/// `FOURCC mmioStringToFOURCCA(LPCSTR sz, UINT uFlags)`.
pub extern "system" fn mmioStringToFOURCCA(s: Ptr, flags: u32) -> u32 {
    mmio::string_to_fourcc(nt_types::wide(s), flags, false)
}

/// `FOURCC mmioStringToFOURCCW(LPCWSTR sz, UINT uFlags)`.
pub extern "system" fn mmioStringToFOURCCW(s: Ptr, flags: u32) -> u32 {
    mmio::string_to_fourcc(nt_types::wide(s), flags, true)
}

/// `MMRESULT mmioDescend(HMMIO hmmio, LPMMCKINFO pmmcki, const MMCKINFO
/// *pmmckiParent, UINT fuDescend)`.
pub extern "system" fn mmioDescend(h: Ptr, ck: Ptr, parent: Ptr, flags: u32) -> u32 {
    mmio::descend(nt_types::wide(h), nt_types::wide(ck), nt_types::wide(parent), flags)
}

/// `MMRESULT mmioAscend(HMMIO hmmio, LPMMCKINFO pmmcki, UINT fuAscend)`.
pub extern "system" fn mmioAscend(h: Ptr, ck: Ptr, _flags: u32) -> u32 {
    mmio::ascend(nt_types::wide(h), nt_types::wide(ck))
}

/// `MMRESULT mmioCreateChunk(HMMIO hmmio, LPMMCKINFO pmmcki, UINT fuCreate)`.
pub extern "system" fn mmioCreateChunk(h: Ptr, ck: Ptr, flags: u32) -> u32 {
    mmio::create_chunk(nt_types::wide(h), nt_types::wide(ck), flags)
}
