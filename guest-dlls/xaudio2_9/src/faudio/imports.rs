//! FAudio 26.11's functions, which are linked into this DLL (D1601), and the
//! functions that FAudio asks for: the platform layer and the memory, which
//! are [`super::platform`]'s, and the mathematics, which are our
//! ucrtbase.dll's.
//!
//! The declarations are those of `FAudio.h`, `FAudioFX.h`, `FAPOFX.h` and
//! `F3DAudio.h`, and of `src/FAudio_internal.h` for the pass. The headers'
//! structures are `nt_types::abi`'s XAudio2 ones: FAudio packs the same fields
//! in the same way at both pointer sizes. An `enum` argument is a `u32`, and a
//! `size_t` a [`nt_types::Ptr`].

use nt_types::abi::{
    EffectChain, FilterParameters, Guid, PerformanceData, VoiceSends, VoiceState, WaveFormatEx, X3dAudioDspSettings,
    X3dAudioEmitter, X3dAudioHandle, X3dAudioListener, Xaudio2Buffer, Xaudio2BufferWma,
};

use super::{Audio, EngineCallbacks, Fapo, Free, Malloc, Realloc, SourceVoice, Voice, VoiceCallbacks, platform};
use crate::ptr::GuestPtr;

/// FAudio's functions, each with a safe wrapper of the same name. They come
/// from `libminwine_faudio.a`, which `build.rs` links; a host `cargo check`
/// links nothing, so there the wrappers fail fast.
macro_rules! faudio {
    ($( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?; )*) => {
        #[cfg(windows)]
        mod raw {
            use super::*;
            unsafe extern "C" {
                $( pub fn $name($($arg: $ty),*) $(-> $ret)?; )*
            }
        }
        $(
            #[allow(non_snake_case, clippy::too_many_arguments)]
            pub fn $name($($arg: $ty),*) $(-> $ret)? {
                #[cfg(windows)]
                {
                    // SAFETY: the function has this signature in the pinned
                    // headers. Its arguments are numbers and guest pointers:
                    // FAudio's own objects, this DLL's structures, and the
                    // program's memory, where a bad address faults in the
                    // program, as on Windows.
                    unsafe { raw::$name($($arg),*) }
                }
                #[cfg(not(windows))]
                {
                    let _ = ($($arg,)*);
                    guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
                }
            }
        )*
    };
}

faudio! {
    // The engine.
    fn FAudioCreateWithCustomAllocatorEXT(
        out: GuestPtr<GuestPtr<Audio>>, flags: u32, processor: u32, malloc: Malloc, free: Free, realloc: Realloc,
    ) -> u32;
    fn FAudio_Release(audio: GuestPtr<Audio>) -> u32;
    fn FAudio_RegisterForCallbacks(audio: GuestPtr<Audio>, callback: GuestPtr<EngineCallbacks>) -> u32;
    fn FAudio_StartEngine(audio: GuestPtr<Audio>) -> u32;
    fn FAudio_CommitOperationSet(audio: GuestPtr<Audio>, set: u32) -> u32;
    fn FAudio_GetPerformanceData(audio: GuestPtr<Audio>, out: GuestPtr<PerformanceData>);
    fn FAudio_CreateMasteringVoice(
        audio: GuestPtr<Audio>, out: GuestPtr<GuestPtr<Voice>>, channels: u32, rate: u32, flags: u32, device: u32,
        chain: GuestPtr<EffectChain>,
    ) -> u32;
    fn FAudio_CreateSubmixVoice(
        audio: GuestPtr<Audio>, out: GuestPtr<GuestPtr<Voice>>, channels: u32, rate: u32, flags: u32, stage: u32,
        sends: GuestPtr<VoiceSends>, chain: GuestPtr<EffectChain>,
    ) -> u32;
    fn FAudio_CreateSourceVoice(
        audio: GuestPtr<Audio>, out: GuestPtr<GuestPtr<SourceVoice>>, format: GuestPtr<WaveFormatEx>, flags: u32,
        max_ratio: f32, callback: GuestPtr<VoiceCallbacks>, sends: GuestPtr<VoiceSends>, chain: GuestPtr<EffectChain>,
    ) -> u32;
    fn FAudio_INTERNAL_UpdateEngine(audio: GuestPtr<Audio>, output: GuestPtr<f32>);
    fn FAudio_INTERNAL_InitSIMDFunctions(sse2: u8, neon: u8);

    // Every voice.
    fn FAudioVoice_DestroyVoiceSafeEXT(voice: GuestPtr<Voice>) -> u32;
    fn FAudioVoice_SetOutputVoices(voice: GuestPtr<Voice>, sends: GuestPtr<VoiceSends>) -> u32;
    fn FAudioVoice_SetEffectChain(voice: GuestPtr<Voice>, chain: GuestPtr<EffectChain>) -> u32;
    fn FAudioVoice_EnableEffect(voice: GuestPtr<Voice>, index: u32, set: u32) -> u32;
    fn FAudioVoice_DisableEffect(voice: GuestPtr<Voice>, index: u32, set: u32) -> u32;
    fn FAudioVoice_GetEffectState(voice: GuestPtr<Voice>, index: u32, enabled: GuestPtr<u32>);
    fn FAudioVoice_SetEffectParameters(
        voice: GuestPtr<Voice>, index: u32, parameters: GuestPtr<u8>, bytes: u32, set: u32,
    ) -> u32;
    fn FAudioVoice_SetFilterParameters(
        voice: GuestPtr<Voice>, parameters: GuestPtr<FilterParameters>, set: u32,
    ) -> u32;
    fn FAudioVoice_GetFilterParameters(voice: GuestPtr<Voice>, out: GuestPtr<FilterParameters>);
    fn FAudioVoice_SetOutputFilterParameters(
        voice: GuestPtr<Voice>, target: GuestPtr<Voice>, parameters: GuestPtr<FilterParameters>, set: u32,
    ) -> u32;
    fn FAudioVoice_GetOutputFilterParameters(
        voice: GuestPtr<Voice>, target: GuestPtr<Voice>, out: GuestPtr<FilterParameters>,
    );
    fn FAudioVoice_SetVolume(voice: GuestPtr<Voice>, volume: f32, set: u32) -> u32;
    fn FAudioVoice_SetChannelVolumes(voice: GuestPtr<Voice>, channels: u32, levels: GuestPtr<f32>, set: u32) -> u32;
    fn FAudioVoice_GetChannelVolumes(voice: GuestPtr<Voice>, channels: u32, out: GuestPtr<f32>);
    fn FAudioVoice_SetOutputMatrix(
        voice: GuestPtr<Voice>, target: GuestPtr<Voice>, source: u32, destination: u32, levels: GuestPtr<f32>,
        set: u32,
    ) -> u32;
    fn FAudioVoice_GetOutputMatrix(
        voice: GuestPtr<Voice>, target: GuestPtr<Voice>, source: u32, destination: u32, out: GuestPtr<f32>,
    );

    // Source voices.
    fn FAudioSourceVoice_Start(voice: GuestPtr<SourceVoice>, flags: u32, set: u32) -> u32;
    fn FAudioSourceVoice_Stop(voice: GuestPtr<SourceVoice>, flags: u32, set: u32) -> u32;
    fn FAudioSourceVoice_SubmitSourceBuffer(
        voice: GuestPtr<SourceVoice>, buffer: GuestPtr<Xaudio2Buffer>, wma: GuestPtr<Xaudio2BufferWma>,
    ) -> u32;
    fn FAudioSourceVoice_FlushSourceBuffers(voice: GuestPtr<SourceVoice>) -> u32;
    fn FAudioSourceVoice_Discontinuity(voice: GuestPtr<SourceVoice>) -> u32;
    fn FAudioSourceVoice_ExitLoop(voice: GuestPtr<SourceVoice>, set: u32) -> u32;
    fn FAudioSourceVoice_GetState(voice: GuestPtr<SourceVoice>, out: GuestPtr<VoiceState>, flags: u32);
    fn FAudioSourceVoice_SetFrequencyRatio(voice: GuestPtr<SourceVoice>, ratio: f32, set: u32) -> u32;
    fn FAudioSourceVoice_GetFrequencyRatio(voice: GuestPtr<SourceVoice>, out: GuestPtr<f32>);
    fn FAudioSourceVoice_SetSourceSampleRate(voice: GuestPtr<SourceVoice>, rate: u32) -> u32;

    // The effects.
    fn FAudioCreateReverbWithCustomAllocatorEXT(
        out: GuestPtr<GuestPtr<Fapo>>, flags: u32, malloc: Malloc, free: Free, realloc: Realloc,
    ) -> u32;
    fn FAudioCreateReverb9WithCustomAllocatorEXT(
        out: GuestPtr<GuestPtr<Fapo>>, flags: u32, malloc: Malloc, free: Free, realloc: Realloc,
    ) -> u32;
    fn FAudioCreateVolumeMeterWithCustomAllocatorEXT(
        out: GuestPtr<GuestPtr<Fapo>>, flags: u32, malloc: Malloc, free: Free, realloc: Realloc,
    ) -> u32;
    fn FAPOFX_CreateFXWithCustomAllocatorEXT(
        class: GuestPtr<Guid>, out: GuestPtr<GuestPtr<Fapo>>, init: GuestPtr<u8>, bytes: u32, malloc: Malloc,
        free: Free, realloc: Realloc,
    ) -> u32;

    // X3DAudio.
    fn F3DAudioInitialize8(mask: u32, speed: f32, handle: GuestPtr<X3dAudioHandle>) -> u32;
    fn F3DAudioCalculate(
        handle: GuestPtr<X3dAudioHandle>, listener: GuestPtr<X3dAudioListener>, emitter: GuestPtr<X3dAudioEmitter>,
        flags: u32, dsp: GuestPtr<X3dAudioDspSettings>,
    );
}

// What FAudio calls. `cargo xtask faudio-check` compares the `FAudio_` names
// with the ones its objects do not define, one entry a line.
guest_common::own_entry! {
    FAudio_PlatformAddRef => platform::add_ref,
    FAudio_PlatformRelease => platform::release,
    FAudio_PlatformInit => platform::init,
    FAudio_PlatformQuit => platform::quit,
    FAudio_PlatformGetDeviceCount => platform::device_count,
    FAudio_PlatformGetDeviceDetails => platform::device_details,
    FAudio_PlatformCreateMutex => platform::create_mutex,
    FAudio_PlatformDestroyMutex => platform::destroy_mutex,
    FAudio_PlatformLockMutex => platform::lock_mutex,
    FAudio_PlatformUnlockMutex => platform::unlock_mutex,
    FAudio_Log => platform::log,
    malloc => platform::malloc,
    calloc => platform::calloc,
    realloc => platform::realloc,
    free => platform::free,
}

/// The mathematics FAudio calls. No Rust code does; naming ucrtbase here makes
/// it their library, for ntdll and kernelbase export some of these names too
/// (D1272).
#[allow(dead_code)]
mod mathematics {
    guest_common::imports! { cdecl "minwine_ucrtbase", raw_ucrtbase;
        fn acosf(x: f32) -> f32;
        fn atan2f(y: f32, x: f32) -> f32;
        fn ceil(x: f64) -> f64;
        fn cosf(x: f32) -> f32;
        fn log10(x: f64) -> f64;
        fn pow(x: f64, y: f64) -> f64;
        fn sinf(x: f32) -> f32;
        fn sqrtf(x: f32) -> f32;
        fn tan(x: f64) -> f64;
    }
}
