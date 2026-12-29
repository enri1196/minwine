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

use super::{Audio, EngineCallbacks, Fapo, Free, Malloc, Realloc, SourceVoice, Voice, VoiceCallbacks, media, platform};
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

/// Media Foundation's functions as FAudio's WMA decoder calls them: the label
/// of an import library's entry, with the bytes of its arguments on i686.
macro_rules! media_entry {
    ($($name:literal $arguments:literal => $f:path;)*) => { $(
        #[cfg(all(windows, target_arch = "x86"))]
        media_entry!(@label concat!("\"_", $name, "@", $arguments, "\""), $f);
        #[cfg(all(windows, not(target_arch = "x86")))]
        media_entry!(@label $name, $f);
        #[cfg(not(windows))]
        const _: () = {
            #[allow(dead_code)]
            fn used() {
                let _ = $f as *const ();
            }
        };
    )* };
    (@label $label:expr, $f:path) => {
        core::arch::global_asm!(
            ".text",
            concat!(".globl ", $label),
            concat!(".def ", $label, "; .scl 2; .type 32; .endef"),
            concat!($label, ":"),
            "jmp {f}",
            f = sym $f,
        );
    };
}

media_entry! {
    "MFCreateMediaType" 4 => media::create_media_type;
    "MFCreateMemoryBuffer" 8 => media::create_memory_buffer;
    "MFCreateSample" 4 => media::create_sample;
}

/// The identifiers FAudio's WMA decoder names and does not define, for the
/// linker: labels, because rustc would export a `#[no_mangle]` constant.
macro_rules! identifiers {
    ($($name:literal = $d1:literal $d2:literal $d3:literal $($d4:literal)*;)*) => { $(
        #[cfg(windows)]
        core::arch::global_asm!(
            ".section .rdata,\"dr\"",
            ".p2align 2",
            #[cfg(target_arch = "x86")]
            concat!(".globl _", $name, "\n_", $name, ":"),
            #[cfg(not(target_arch = "x86"))]
            concat!(".globl ", $name, "\n", $name, ":"),
            concat!(".long ", $d1),
            concat!(".short ", $d2, ", ", $d3),
            $( concat!(".byte ", $d4), )*
            ".text",
        );
    )* };
}

identifiers! {
    "IID_IClassFactory" = 0x00000001 0x0000 0x0000 0xc0 0x00 0x00 0x00 0x00 0x00 0x00 0x46;
    "IID_IMFTransform" = 0xbf94c121 0x5b05 0x4e6f 0x80 0x00 0xba 0x59 0x89 0x61 0x41 0x4d;
    "MFMediaType_Audio" = 0x73647561 0x0000 0x0010 0x80 0x00 0x00 0xaa 0x00 0x38 0x9b 0x71;
    "MFAudioFormat_Float" = 0x00000003 0x0000 0x0010 0x80 0x00 0x00 0xaa 0x00 0x38 0x9b 0x71;
    "MFAudioFormat_WMAudioV8" = 0x00000161 0x0000 0x0010 0x80 0x00 0x00 0xaa 0x00 0x38 0x9b 0x71;
    "MFAudioFormat_WMAudioV9" = 0x00000162 0x0000 0x0010 0x80 0x00 0x00 0xaa 0x00 0x38 0x9b 0x71;
    "MFAudioFormat_WMAudio_Lossless" = 0x00000163 0x0000 0x0010 0x80 0x00 0x00 0xaa 0x00 0x38 0x9b 0x71;
    "MF_MT_MAJOR_TYPE" = 0x48eba18e 0xf8c9 0x4687 0xbf 0x11 0x0a 0x74 0xc9 0xf9 0x6a 0x8f;
    "MF_MT_SUBTYPE" = 0xf7e34c9a 0x42e8 0x4714 0xb7 0x4b 0xcb 0x29 0xd7 0x2c 0x35 0xe5;
    "MF_MT_USER_DATA" = 0xb6bc765f 0x4c3b 0x40a4 0xbd 0x51 0x25 0x35 0xb6 0x6f 0xe0 0x9d;
    "MF_MT_AUDIO_NUM_CHANNELS" = 0x37e48bf5 0x645e 0x4c5b 0x89 0xde 0xad 0xa9 0xe2 0x9b 0x69 0x6a;
    "MF_MT_AUDIO_SAMPLES_PER_SECOND" = 0x5faeeae7 0x0290 0x4c31 0x9e 0x8a 0xc5 0x34 0xf6 0x8d 0x9d 0xba;
    "MF_MT_AUDIO_AVG_BYTES_PER_SECOND" = 0x1aab75c8 0xcfef 0x451c 0xab 0x95 0xac 0x03 0x4b 0x8e 0x17 0x31;
    "MF_MT_AUDIO_BLOCK_ALIGNMENT" = 0x322de230 0x9eeb 0x43bd 0xab 0x7a 0xff 0x41 0x22 0x51 0x54 0x1d;
    "MF_MT_AUDIO_BITS_PER_SAMPLE" = 0xf2deb57f 0x40fa 0x4764 0xaa 0x33 0xed 0x4f 0x2d 0x1f 0xf6 0x69;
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
