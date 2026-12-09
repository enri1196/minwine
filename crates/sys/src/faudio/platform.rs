//! FAudio's platform layer, minwine's own (D550 item 4, D553).
//!
//! FAudio's core (`libFAudio-core.a`) calls these functions where its own
//! platform file would provide them. Exactly the ones the 14 core objects
//! reference are defined here, so a new reference fails the link instead of
//! reaching a stub; `cargo xtask faudio-check` compares this file's
//! `#[unsafe(no_mangle)]` functions with the archive's undefined symbols.
//! In the pinned Release build (`FAUDIO_DISABLE_DEBUGCONFIGURATION`) the core
//! references neither `FAudio_PlatformGetThreadID` nor `FAudio_timems`
//! (only FAudio's debug log lines call them), so they are not here (D553).
//!
//! No device is opened and no thread is made: [`FAudio_PlatformInit`]
//! records the mix format and the quantum for the engine pass that its
//! owner runs through [`super::MasteringVoice::pass`]. The mutexes are
//! SDL's, recursive in the pinned SDL 3.4.20 build, as in FAudio's SDL3
//! platform.

use std::ffi::c_void;
use std::sync::{Mutex, Once, PoisonError};

use sdl3_sys::mutex::{SDL_CreateMutex, SDL_DestroyMutex, SDL_LockMutex, SDL_Mutex, SDL_UnlockMutex};

use super::ffi::{self, FAudio, FAudioDeviceDetails, FAudioGUID, FAudioWaveFormatExtensible};

/// What [`FAudio_PlatformInit`] recorded for an engine's mastering voice:
/// the format FAudio mixes into (32-bit float, interleaved) and the frames
/// of one engine pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixFormat {
    pub channels: u32,
    pub rate: u32,
    /// Frames per engine pass: rate/100, or 21.33 ms with
    /// `FAUDIO_1024_QUANTUM` (1024 at 48 kHz), the SDL3 platform's arithmetic.
    pub quantum: u32,
    /// The engine's creation flags, as FAudio passed them.
    pub flags: u32,
}

/// The devices FAudio holds: (marker address, engine address, format). The
/// marker [`FAudio_PlatformInit`] hands FAudio as its platform device is a
/// boxed copy of the engine's address, so each marker is a distinct
/// non-null allocation.
static DEVICES: Mutex<Vec<(usize, usize, MixFormat)>> = Mutex::new(Vec::new());

/// FAudio's `DATAFORMAT_SUBTYPE_IEEE_FLOAT`.
const SUBTYPE_IEEE_FLOAT: FAudioGUID =
    FAudioGUID { Data1: 3, Data2: 0, Data3: 0x0010, Data4: [0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71] };

/// The mix format FAudio's mastering voice on `audio` got, while it exists.
pub fn mix_format(audio: *const FAudio) -> Option<MixFormat> {
    let devices = DEVICES.lock().unwrap_or_else(PoisonError::into_inner);
    devices.iter().find(|d| d.1 == audio as usize).map(|d| d.2)
}

/// Frames per pass at `rate` (FAudio's SDL3 platform: `freq / 100`, or
/// `(int) (freq / (1000.0 / (64.0 / 3.0)))` with `FAUDIO_1024_QUANTUM`).
pub fn quantum(rate: u32, flags: u32) -> u32 {
    if flags & ffi::FAUDIO_1024_QUANTUM != 0 { (f64::from(rate) / (1000.0 / (64.0 / 3.0))) as u32 } else { rate / 100 }
}

/// FAudio's `GetMask`: the channel mask of a speaker count, 0 for a count
/// with no layout (FAudio asserts on those before this layer is reached).
fn channel_mask(channels: u16) -> u32 {
    match channels {
        1 => ffi::SPEAKER_MONO,
        2 => ffi::SPEAKER_STEREO,
        3 => ffi::SPEAKER_2POINT1,
        4 => ffi::SPEAKER_QUAD,
        5 => ffi::SPEAKER_4POINT1,
        6 => ffi::SPEAKER_5POINT1,
        8 => ffi::SPEAKER_7POINT1_SURROUND,
        _ => 0,
    }
}

/// FAudio's `WriteWaveFormatExtensible` with the float subtype.
fn float_format(channels: u16, rate: u32) -> FAudioWaveFormatExtensible {
    let block = channels.wrapping_mul(4);
    FAudioWaveFormatExtensible {
        Format: ffi::FAudioWaveFormatEx {
            wFormatTag: ffi::FAUDIO_FORMAT_EXTENSIBLE,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate.wrapping_mul(u32::from(block)),
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 22,
        },
        Samples: 32,
        dwChannelMask: channel_mask(channels),
        SubFormat: SUBTYPE_IEEE_FLOAT,
    }
}

/// FAudio's SIMD function pointers are set once per process (D755).
static SIMD: Once = Once::new();

/// Engine construction: FAudio's SIMD function choice, made once per
/// process from the target's features, not from SDL's CPU queries (D755).
/// SDL 3.4.20 fills its CPU feature cache racily: a second thread can cache
/// "no SSE2" for good, after which `FAudio_INTERNAL_InitSIMDFunctions(0, 0)`
/// stores nothing on x86-64 (FAudio has no scalar fallback there) and the
/// first decode jumps to NULL. Concurrent constructions wait here until the
/// pointers are stored. SDL's audio part is not started here: the runtime
/// starts the platform's audio part itself (D469 `START`), and this layer
/// opens no device.
#[unsafe(no_mangle)]
pub extern "C" fn FAudio_PlatformAddRef() {
    SIMD.call_once(|| {
        let sse2 = cfg!(target_feature = "sse2");
        let neon = cfg!(target_feature = "neon");
        // SAFETY: FAudio's SIMD initializer takes two flags and only stores
        // function pointers; `Once` makes this the only call, finished
        // before any engine construction returns.
        unsafe { ffi::FAudio_INTERNAL_InitSIMDFunctions(u8::from(sse2), u8::from(neon)) };
    });
}

/// Engine destruction: nothing to release (no subsystem was started).
#[unsafe(no_mangle)]
pub extern "C" fn FAudio_PlatformRelease() {}

/// The mastering voice's "device": records the mix format and quantum,
/// writes the float format back as FAudio's SDL3 platform does, and returns
/// a non-null marker. No device is opened.
///
/// # Safety
///
/// FAudio's contract: `mix_format`, `update_size` and `platform_device` are
/// valid for reads and writes (`mix_format` an `FAudioWaveFormatExtensible`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FAudio_PlatformInit(
    audio: *mut FAudio,
    flags: u32,
    _device_index: u32,
    mix_format: *mut FAudioWaveFormatExtensible,
    update_size: *mut u32,
    platform_device: *mut *mut c_void,
) {
    if platform_device.is_null() {
        return;
    }
    if mix_format.is_null() || update_size.is_null() {
        // SAFETY: checked non-null above; FAudio passes its own field.
        unsafe { platform_device.write(std::ptr::null_mut()) };
        return;
    }
    // SAFETY: FAudio passes its engine's `mixFormat` (packed, so read
    // unaligned by value).
    let current = unsafe { mix_format.read_unaligned() };
    let channels = current.Format.nChannels;
    let rate = current.Format.nSamplesPerSec;
    let format = MixFormat { channels: u32::from(channels), rate, quantum: quantum(rate, flags), flags };
    // SAFETY: as above, FAudio's own field, valid for writes.
    unsafe { mix_format.write_unaligned(float_format(channels, rate)) };
    // SAFETY: FAudio's `updateSize` field, valid for writes.
    unsafe { update_size.write(format.quantum) };
    let device = Box::into_raw(Box::new(audio as usize));
    DEVICES.lock().unwrap_or_else(PoisonError::into_inner).push((device as usize, audio as usize, format));
    // SAFETY: checked non-null above; FAudio's `platform` field.
    unsafe { platform_device.write(device.cast()) };
}

/// The mastering voice is destroyed: forget its record.
///
/// # Safety
///
/// `platform_device` is null or a marker [`FAudio_PlatformInit`] returned
/// and FAudio has not passed to this function before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FAudio_PlatformQuit(platform_device: *mut c_void) {
    if platform_device.is_null() {
        return;
    }
    let mut devices = DEVICES.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(i) = devices.iter().position(|d| d.0 == platform_device as usize) else {
        eprintln!("minwine: faudio: FAudio_PlatformQuit with an unknown device (a minwine bug)");
        return;
    };
    devices.swap_remove(i);
    drop(devices);
    // SAFETY: the marker came from Box::into_raw in FAudio_PlatformInit and
    // was still recorded, so this is its only release.
    drop(unsafe { Box::from_raw(platform_device.cast::<usize>()) });
}

/// Never reached: the runtime creates the mastering voice with explicit
/// channels and rate and device index 0 (D550 item 2). Logged if it is.
#[unsafe(no_mangle)]
pub extern "C" fn FAudio_PlatformGetDeviceCount() -> u32 {
    eprintln!("minwine: faudio: FAudio_PlatformGetDeviceCount called (a minwine bug: D550 item 2)");
    0
}

/// Never reached, as [`FAudio_PlatformGetDeviceCount`]: `FAUDIO_E_INVALID_CALL`.
#[unsafe(no_mangle)]
pub extern "C" fn FAudio_PlatformGetDeviceDetails(index: u32, _details: *mut FAudioDeviceDetails) -> u32 {
    eprintln!("minwine: faudio: FAudio_PlatformGetDeviceDetails({index}) called (a minwine bug: D550 item 2)");
    ffi::FAUDIO_E_INVALID_CALL
}

/// An SDL mutex (recursive in the pinned build), as FAudio's SDL3 platform.
#[unsafe(no_mangle)]
pub extern "C" fn FAudio_PlatformCreateMutex() -> *mut c_void {
    // SAFETY: SDL_CreateMutex has no preconditions (no SDL_Init needed).
    unsafe { SDL_CreateMutex() }.cast()
}

/// # Safety
///
/// `mutex` is null or came from [`FAudio_PlatformCreateMutex`], is not
/// locked and is not used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FAudio_PlatformDestroyMutex(mutex: *mut c_void) {
    // SAFETY: the caller's contract; SDL_DestroyMutex accepts null.
    unsafe { SDL_DestroyMutex(mutex.cast::<SDL_Mutex>()) };
}

/// # Safety
///
/// `mutex` is null or a live mutex from [`FAudio_PlatformCreateMutex`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FAudio_PlatformLockMutex(mutex: *mut c_void) {
    // SAFETY: the caller's contract; SDL_LockMutex accepts null.
    unsafe { SDL_LockMutex(mutex.cast::<SDL_Mutex>()) };
}

/// # Safety
///
/// `mutex` is null or a live mutex from [`FAudio_PlatformCreateMutex`]
/// that this thread holds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn FAudio_PlatformUnlockMutex(mutex: *mut c_void) {
    // SAFETY: the caller's contract; SDL_UnlockMutex accepts null.
    unsafe { SDL_UnlockMutex(mutex.cast::<SDL_Mutex>()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quantum_is_the_sdl3_platforms() {
        assert_eq!(quantum(48_000, 0), 480);
        assert_eq!(quantum(44_100, 0), 441);
        assert_eq!(quantum(48_000, ffi::FAUDIO_1024_QUANTUM), 1024);
        assert_eq!(quantum(44_100, ffi::FAUDIO_1024_QUANTUM), 940);
    }

    #[test]
    fn the_float_format_is_written_as_faudio_writes_it() {
        let f = float_format(2, 48_000);
        assert_eq!({ f.Format.nBlockAlign }, 8);
        assert_eq!({ f.Format.nAvgBytesPerSec }, 384_000);
        assert_eq!({ f.dwChannelMask }, 3);
        assert_eq!({ f.Format.cbSize } as usize, size_of::<FAudioWaveFormatExtensible>() - 18);
        assert_eq!(channel_mask(6), 0x3f);
        assert_eq!(channel_mask(8), 0x63f);
        assert_eq!(channel_mask(7), 0);
    }
}
