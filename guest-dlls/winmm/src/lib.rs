//! Our winmm.dll (M9 Task 33, D499 to D518): the time functions,
//! `mmsystemGetVersion`, D499's 19 midiOut and midiStream functions, the
//! 23 waveOut functions and the five PlaySound functions: MIDI answering as
//! Windows does without a device (D510), waveOut over our mmdevapi.dll
//! (D500, D513, D514), PlaySound and sndPlaySound over that waveOut (D518).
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

guest_common::explicit_allocators_only!();

// guest-build's `-export:name,@N` directives: Windows' ordinals (D510
// item 5).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

pub mod base;
pub mod com;
mod imports;
pub mod midi;
pub mod mme;
pub mod ptr;
pub mod sound;
pub mod time;
pub mod timer;
pub mod wave;
pub mod worker;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The tables, made once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(time::init() && timer::init() && wave::init() && sound::init())
}

guest_common::dll_entry!(dll_main);

/// Export each function at its `exports.def` ordinal, Windows' (D510 item
/// 5): an assembly label that jumps to the Rust function, which
/// guest-build's `-export:name,@N` directive exports, as mmdevapi's (D507)
/// and dinput8's (D460). A `#[no_mangle]` function would be exported by
/// rustc's own list, without the ordinal.
macro_rules! export {
    ($($name:ident),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($name)),
                concat!(".def ", stringify!($name), "; .scl 2; .type 32; .endef"),
                concat!(stringify!($name), ":"),
                "jmp {f}",
                f = sym $name,
            );
        )*
        // Elsewhere (a host type-check), keep the functions used.
        #[cfg(not(windows))]
        pub fn _exported() {
            $(let _ = $name as *const ();)*
        }
    };
}

export! {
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
}

/// `DWORD timeGetTime(void)`.
pub extern "system" fn timeGetTime() -> u32 {
    time::get_time()
}

/// `MMRESULT timeGetSystemTime(LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn timeGetSystemTime(mmt: u64, size: u32) -> u32 {
    time::get_system_time(mmt, size)
}

/// `MMRESULT timeGetDevCaps(LPTIMECAPS ptc, UINT cbtc)`.
pub extern "system" fn timeGetDevCaps(caps: u64, size: u32) -> u32 {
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
pub extern "system" fn timeSetEvent(delay: u32, resolution: u32, proc: u64, user: u64, flags: u32) -> u32 {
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
pub extern "system" fn midiOutGetDevCapsW(id: u64, caps: u64, size: u32) -> u32 {
    midi::dev_caps(id, caps, size)
}

/// `MMRESULT midiOutGetDevCapsA(UINT_PTR uDeviceID, LPMIDIOUTCAPSA pmoc,
/// UINT cbmoc)`.
pub extern "system" fn midiOutGetDevCapsA(id: u64, caps: u64, size: u32) -> u32 {
    midi::dev_caps(id, caps, size)
}

/// `MMRESULT midiOutGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn midiOutGetErrorTextW(code: u32, text: u64, size: u32) -> u32 {
    midi::error_text(code, text, size)
}

/// `MMRESULT midiOutOpen(LPHMIDIOUT phmo, UINT uDeviceID, DWORD_PTR
/// dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn midiOutOpen(out: u64, id: u32, callback: u64, _instance: u64, flags: u32) -> u32 {
    midi::open(out, id, callback, flags)
}

/// `MMRESULT midiOutClose(HMIDIOUT hmo)`.
pub extern "system" fn midiOutClose(_h: u64) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutShortMsg(HMIDIOUT hmo, DWORD dwMsg)`.
pub extern "system" fn midiOutShortMsg(_h: u64, _msg: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutLongMsg(HMIDIOUT hmo, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiOutLongMsg(_h: u64, hdr: u64, size: u32) -> u32 {
    midi::long_msg(hdr, size)
}

/// `MMRESULT midiOutPrepareHeader(HMIDIOUT hmo, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiOutPrepareHeader(_h: u64, _hdr: u64, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutUnprepareHeader(HMIDIOUT hmo, LPMIDIHDR pmh, UINT
/// cbmh)`.
pub extern "system" fn midiOutUnprepareHeader(_h: u64, _hdr: u64, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutReset(HMIDIOUT hmo)`.
pub extern "system" fn midiOutReset(_h: u64) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiOutSetVolume(HMIDIOUT hmo, DWORD dwVolume)`.
pub extern "system" fn midiOutSetVolume(h: u64, _volume: u32) -> u32 {
    midi::set_volume(h)
}

/// `MMRESULT midiStreamOpen(LPHMIDISTRM phms, LPUINT puDeviceID, DWORD
/// cMidi, DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn midiStreamOpen(
    out: u64,
    id: u64,
    c_midi: u32,
    callback: u64,
    _instance: u64,
    flags: u32,
) -> u32 {
    midi::stream_open(out, id, c_midi, callback, flags)
}

/// `MMRESULT midiStreamClose(HMIDISTRM hms)`.
pub extern "system" fn midiStreamClose(_h: u64) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamOut(HMIDISTRM hms, LPMIDIHDR pmh, UINT cbmh)`.
pub extern "system" fn midiStreamOut(_h: u64, _hdr: u64, _size: u32) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamPause(HMIDISTRM hms)`.
pub extern "system" fn midiStreamPause(_h: u64) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamRestart(HMIDISTRM hms)`.
pub extern "system" fn midiStreamRestart(_h: u64) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamStop(HMIDISTRM hms)`.
pub extern "system" fn midiStreamStop(_h: u64) -> u32 {
    midi::no_handle()
}

/// `MMRESULT midiStreamProperty(HMIDISTRM hms, LPBYTE lppropdata, DWORD
/// dwProperty)`.
pub extern "system" fn midiStreamProperty(_h: u64, _data: u64, _property: u32) -> u32 {
    midi::no_handle()
}

// ------------------------------------------------------------ waveOut (D510 item 3, D513, D514)

/// `UINT waveOutGetNumDevs(void)`.
pub extern "system" fn waveOutGetNumDevs() -> u32 {
    wave::count()
}

/// `MMRESULT waveOutGetDevCapsW(UINT_PTR uDeviceID, LPWAVEOUTCAPSW pwoc,
/// UINT cbwoc)`.
pub extern "system" fn waveOutGetDevCapsW(id: u64, caps: u64, size: u32) -> u32 {
    wave::dev_caps(id, caps, size, true)
}

/// `MMRESULT waveOutGetDevCapsA(UINT_PTR uDeviceID, LPWAVEOUTCAPSA pwoc,
/// UINT cbwoc)`.
pub extern "system" fn waveOutGetDevCapsA(id: u64, caps: u64, size: u32) -> u32 {
    wave::dev_caps(id, caps, size, false)
}

/// `MMRESULT waveOutGetErrorTextW(MMRESULT mmrError, LPWSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveOutGetErrorTextW(code: u32, text: u64, size: u32) -> u32 {
    wave::error_text(code, text, size, true)
}

/// `MMRESULT waveOutGetErrorTextA(MMRESULT mmrError, LPSTR pszText, UINT
/// cchText)`.
pub extern "system" fn waveOutGetErrorTextA(code: u32, text: u64, size: u32) -> u32 {
    wave::error_text(code, text, size, false)
}

/// `MMRESULT waveOutOpen(LPHWAVEOUT phwo, UINT uDeviceID, LPCWAVEFORMATEX
/// pwfx, DWORD_PTR dwCallback, DWORD_PTR dwInstance, DWORD fdwOpen)`.
pub extern "system" fn waveOutOpen(out: u64, id: u32, format: u64, callback: u64, instance: u64, flags: u32) -> u32 {
    wave::open(out, id, format, callback, instance, flags)
}

/// `MMRESULT waveOutClose(HWAVEOUT hwo)`.
pub extern "system" fn waveOutClose(h: u64) -> u32 {
    wave::close(h)
}

/// `MMRESULT waveOutPrepareHeader(HWAVEOUT hwo, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveOutPrepareHeader(h: u64, hdr: u64, size: u32) -> u32 {
    wave::prepare(h, hdr, size)
}

/// `MMRESULT waveOutUnprepareHeader(HWAVEOUT hwo, LPWAVEHDR pwh, UINT
/// cbwh)`.
pub extern "system" fn waveOutUnprepareHeader(h: u64, hdr: u64, size: u32) -> u32 {
    wave::unprepare(h, hdr, size)
}

/// `MMRESULT waveOutWrite(HWAVEOUT hwo, LPWAVEHDR pwh, UINT cbwh)`.
pub extern "system" fn waveOutWrite(h: u64, hdr: u64, size: u32) -> u32 {
    wave::write(h, hdr, size)
}

/// `MMRESULT waveOutPause(HWAVEOUT hwo)`.
pub extern "system" fn waveOutPause(h: u64) -> u32 {
    wave::pause(h)
}

/// `MMRESULT waveOutRestart(HWAVEOUT hwo)`.
pub extern "system" fn waveOutRestart(h: u64) -> u32 {
    wave::restart(h)
}

/// `MMRESULT waveOutReset(HWAVEOUT hwo)`.
pub extern "system" fn waveOutReset(h: u64) -> u32 {
    wave::reset(h)
}

/// `MMRESULT waveOutBreakLoop(HWAVEOUT hwo)`.
pub extern "system" fn waveOutBreakLoop(h: u64) -> u32 {
    wave::break_loop(h)
}

/// `MMRESULT waveOutGetPosition(HWAVEOUT hwo, LPMMTIME pmmt, UINT cbmmt)`.
pub extern "system" fn waveOutGetPosition(h: u64, mmt: u64, size: u32) -> u32 {
    wave::position(h, mmt, size)
}

/// `MMRESULT waveOutGetPitch(HWAVEOUT hwo, LPDWORD pdwPitch)`.
pub extern "system" fn waveOutGetPitch(h: u64, _pitch: u64) -> u32 {
    wave::pitch(h)
}

/// `MMRESULT waveOutSetPitch(HWAVEOUT hwo, DWORD dwPitch)`.
pub extern "system" fn waveOutSetPitch(h: u64, _pitch: u32) -> u32 {
    wave::pitch(h)
}

/// `MMRESULT waveOutGetPlaybackRate(HWAVEOUT hwo, LPDWORD pdwRate)`.
pub extern "system" fn waveOutGetPlaybackRate(h: u64, rate: u64) -> u32 {
    wave::get_rate(h, rate)
}

/// `MMRESULT waveOutSetPlaybackRate(HWAVEOUT hwo, DWORD dwRate)`.
pub extern "system" fn waveOutSetPlaybackRate(h: u64, rate: u32) -> u32 {
    wave::set_rate(h, rate)
}

/// `MMRESULT waveOutGetVolume(HWAVEOUT hwo, LPDWORD pdwVolume)`: on a
/// failure the value is left as it was (r1 `wave-getvolume-id-0 2
/// 0xcccccccc`).
pub extern "system" fn waveOutGetVolume(h: u64, volume: u64) -> u32 {
    wave::volume(h, false, volume)
}

/// `MMRESULT waveOutSetVolume(HWAVEOUT hwo, DWORD dwVolume)`.
pub extern "system" fn waveOutSetVolume(h: u64, volume: u32) -> u32 {
    wave::volume(h, true, u64::from(volume))
}

/// `MMRESULT waveOutGetID(HWAVEOUT hwo, LPUINT puDeviceID)`.
pub extern "system" fn waveOutGetID(h: u64, id: u64) -> u32 {
    wave::get_id(h, id)
}

/// `MMRESULT waveOutMessage(HWAVEOUT hwo, UINT uMsg, DWORD_PTR dw1,
/// DWORD_PTR dw2)`.
pub extern "system" fn waveOutMessage(h: u64, msg: u32, dw1: u64, dw2: u64) -> u32 {
    wave::message(h, msg, dw1, dw2)
}

// ------------------------------------------------------------ PlaySound (D518)

/// `BOOL PlaySound(LPCSTR pszSound, HMODULE hmod, DWORD fdwSound)`: the
/// bare name is an export of its own, not `PlaySoundA`'s address (D520:
/// native run r5 `ps-export-bare-is-a no`), and plays as `PlaySoundA`, the
/// documented ANSI form of the generic name (which form Windows' takes is to
/// check).
pub extern "system" fn PlaySound(name: u64, module: u64, flags: u32) -> u32 {
    sound::play_sound(name, module, flags, true)
}

/// `BOOL PlaySoundA(LPCSTR pszSound, HMODULE hmod, DWORD fdwSound)`.
pub extern "system" fn PlaySoundA(name: u64, module: u64, flags: u32) -> u32 {
    sound::play_sound(name, module, flags, true)
}

/// `BOOL PlaySoundW(LPCWSTR pszSound, HMODULE hmod, DWORD fdwSound)`.
pub extern "system" fn PlaySoundW(name: u64, module: u64, flags: u32) -> u32 {
    sound::play_sound(name, module, flags, false)
}

/// `BOOL sndPlaySoundA(LPCSTR lpszSound, UINT fuSound)`: PlaySound with
/// `hmod` NULL and the flags as they are (D518 item 7).
pub extern "system" fn sndPlaySoundA(name: u64, flags: u32) -> u32 {
    sound::play_sound(name, 0, flags, true)
}

/// `BOOL sndPlaySoundW(LPCWSTR lpszSound, UINT fuSound)`.
pub extern "system" fn sndPlaySoundW(name: u64, flags: u32) -> u32 {
    sound::play_sound(name, 0, flags, false)
}
