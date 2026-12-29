//! XAudio2 2.9's structures (D688 rules 5 and 6; the step 7 audit's part 2
//! §J units 10 and 11): `xaudio2.h`'s voice structures and the effects'
//! (`xapo.h`, `xaudio2fx.h`, `xapofx.h`), which the program passes to our
//! xaudio2_9.dll and which the DLL reads and writes
//! through `crates/xaudio2`'s checks. The headers declare them under
//! `#pragma pack(push, 1)`, so they are packed: a plain `#[repr(C)]` would
//! put `XAUDIO2_BUFFER`'s `pContext` at 40 instead of 36 and every pointer
//! after a `UINT32` 4 bytes later. Fields are copied out by value, never
//! borrowed.
//!
//! Each size and offset is a literal from the SDK header (FAudio's
//! `FAudio.h`, `FAudioFX.h` and `FAPOFX.h` have the same packed layouts),
//! cross-checked against the constants and byte offsets of
//! `crates/xaudio2` that these replace (named at each struct). Pointers are
//! [`crate::Ptr`]: the program's addresses, which the host never
//! dereferences except through the guarded copy. None has a hole. The x86
//! layouts (D1185) are the same declarations with 4-byte pointers; the
//! structures without a pointer are the same in both.

use super::Guid;

crate::abi_struct! {
    #[layout(size = 44, x86 = 36, no_padding, plain)]
    /// `XAUDIO2_BUFFER`. Before: `layout::buffer` (`FLAGS` 0,
    /// `AUDIO_BYTES` 4, `AUDIO_DATA` 8, `PLAY_BEGIN` 16, `PLAY_LENGTH` 20,
    /// `LOOP_BEGIN` 24, `LOOP_LENGTH` 28, `LOOP_COUNT` 32, `CONTEXT` 36,
    /// `SIZE` 44). `audio_data` and `context` are the program's values,
    /// never dereferenced by the host (D551).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Xaudio2Buffer {
        /// `Flags` (`XAUDIO2_END_OF_STREAM`).
        pub flags: u32 = 0 | 0,
        /// `AudioBytes`.
        pub audio_bytes: u32 = 4 | 4,
        /// `pAudioData`.
        pub audio_data: crate::Ptr = 8 | 8,
        /// `PlayBegin`, in frames.
        pub play_begin: u32 = 16 | 12,
        /// `PlayLength`, in frames (0: to the end).
        pub play_length: u32 = 20 | 16,
        /// `LoopBegin`.
        pub loop_begin: u32 = 24 | 20,
        /// `LoopLength` (0: to the play region's end).
        pub loop_length: u32 = 28 | 24,
        /// `LoopCount` (`XAUDIO2_LOOP_INFINITE` 255).
        pub loop_count: u32 = 32 | 28,
        /// `pContext`, the program's, given back in the voice callbacks.
        pub context: crate::Ptr = 36 | 32,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 8, no_padding, plain)]
    /// `XAUDIO2_BUFFER_WMA`. Before: `layout::buffer_wma::SIZE` 12.
    /// minwine refuses every WMA buffer before reading it (D554 item 8).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Xaudio2BufferWma {
        /// `pDecodedPacketCumulativeBytes`.
        pub decoded_packet_cumulative_bytes: crate::Ptr = 0 | 0,
        /// `PacketCount`.
        pub packet_count: u32 = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 8, no_padding, plain)]
    /// `XAUDIO2_SEND_DESCRIPTOR`. Before: `layout::send` (`FLAGS` 0,
    /// `OUTPUT_VOICE` 4, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SendDescriptor {
        /// `Flags` (`XAUDIO2_SEND_USEFILTER`).
        pub flags: u32 = 0 | 0,
        /// `pOutputVoice`: the program's voice pointer.
        pub output_voice: crate::Ptr = 4 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 8, no_padding, plain)]
    /// `XAUDIO2_VOICE_SENDS`. Before: `layout::sends` (`COUNT` 0, `SENDS`
    /// 4, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VoiceSends {
        /// `SendCount`.
        pub send_count: u32 = 0 | 0,
        /// `pSends`: `send_count` [`SendDescriptor`]s.
        pub sends: crate::Ptr = 4 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding, plain)]
    /// `XAUDIO2_EFFECT_DESCRIPTOR`. Before: `layout::effect` (`EFFECT` 0,
    /// `INITIAL_STATE` 8, `OUTPUT_CHANNELS` 12, `SIZE` 16).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EffectDescriptor {
        /// `pEffect`: the program's IUnknown pointer.
        pub effect: crate::Ptr = 0 | 0,
        /// `InitialState` (a BOOL).
        pub initial_state: u32 = 8 | 4,
        /// `OutputChannels`.
        pub output_channels: u32 = 12 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 8, no_padding, plain)]
    /// `XAUDIO2_EFFECT_CHAIN`. Before: `layout::chain` (`COUNT` 0,
    /// `DESCRIPTORS` 4, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EffectChain {
        /// `EffectCount`.
        pub effect_count: u32 = 0 | 0,
        /// `pEffectDescriptors`: `effect_count` [`EffectDescriptor`]s.
        pub effect_descriptors: crate::Ptr = 4 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `XAUDIO2_VOICE_DETAILS`. Before: `layout::details`
    /// (`CREATION_FLAGS` 0, `ACTIVE_FLAGS` 4, `INPUT_CHANNELS` 8,
    /// `INPUT_SAMPLE_RATE` 12, `SIZE` 16).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VoiceDetails {
        /// `CreationFlags`.
        pub creation_flags: u32 = 0,
        /// `ActiveFlags`.
        pub active_flags: u32 = 4,
        /// `InputChannels`.
        pub input_channels: u32 = 8,
        /// `InputSampleRate`.
        pub input_sample_rate: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 16, no_padding, plain)]
    /// `XAUDIO2_VOICE_STATE`. Before: `layout::state` (`CURRENT_CONTEXT`
    /// 0, `BUFFERS_QUEUED` 8, `SAMPLES_PLAYED` 12, `SIZE` 20). With
    /// `XAUDIO2_VOICE_NOSAMPLESPLAYED` GetState writes only the bytes
    /// before `samples_played` (D554 item 8).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VoiceState {
        /// `pCurrentBufferContext`.
        pub current_buffer_context: crate::Ptr = 0 | 0,
        /// `BuffersQueued`.
        pub buffers_queued: u32 = 8 | 4,
        /// `SamplesPlayed`.
        pub samples_played: u64 = 12 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `XAUDIO2_FILTER_PARAMETERS`. Before: `layout::filter` (`TYPE` 0,
    /// `FREQUENCY` 4, `ONE_OVER_Q` 8, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct FilterParameters {
        /// `Type` (`XAUDIO2_FILTER_TYPE`).
        pub kind: u32 = 0,
        /// `Frequency`.
        pub frequency: f32 = 4,
        /// `OneOverQ`.
        pub one_over_q: f32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 64, no_padding, plain)]
    /// `XAUDIO2_PERFORMANCE_DATA` (FAudio's `FAudioPerformanceData` has the
    /// same layout). Before: `layout::perf` (`AUDIO_CYCLES` 0,
    /// `TOTAL_CYCLES` 8, `MIN_CYCLES` 16, `MAX_CYCLES` 20, `MEMORY` 24,
    /// `LATENCY` 28, `GLITCHES` 32, `ACTIVE_SOURCES` 36, `TOTAL_SOURCES`
    /// 40, `ACTIVE_SUBMIXES` 44, `RESAMPLERS` 48, `MATRIX_MIXES` 52,
    /// `XMA_VOICES` 56, `XMA_STREAMS` 60, `SIZE` 64). Two writers (D558
    /// item 8): the runtime writes it whole, then xaudio2_9 writes
    /// `current_latency_in_samples` and `glitches_since_engine_started`.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct PerformanceData {
        /// `AudioCyclesSinceLastQuery`.
        pub audio_cycles_since_last_query: u64 = 0,
        /// `TotalCyclesSinceLastQuery`.
        pub total_cycles_since_last_query: u64 = 8,
        /// `MinimumCyclesPerQuantum`.
        pub minimum_cycles_per_quantum: u32 = 16,
        /// `MaximumCyclesPerQuantum`.
        pub maximum_cycles_per_quantum: u32 = 20,
        /// `MemoryUsageInBytes`.
        pub memory_usage_in_bytes: u32 = 24,
        /// `CurrentLatencyInSamples`.
        pub current_latency_in_samples: u32 = 28,
        /// `GlitchesSinceEngineStarted`.
        pub glitches_since_engine_started: u32 = 32,
        /// `ActiveSourceVoiceCount`.
        pub active_source_voice_count: u32 = 36,
        /// `TotalSourceVoiceCount`.
        pub total_source_voice_count: u32 = 40,
        /// `ActiveSubmixVoiceCount`.
        pub active_submix_voice_count: u32 = 44,
        /// `ActiveResamplerCount`.
        pub active_resampler_count: u32 = 48,
        /// `ActiveMatrixMixCount`.
        pub active_matrix_mix_count: u32 = 52,
        /// `ActiveXmaSourceVoices`.
        pub active_xma_source_voices: u32 = 56,
        /// `ActiveXmaStreams`.
        pub active_xma_streams: u32 = 60,
    }
}

crate::abi_struct! {
    #[layout(size = 1068, no_padding, plain)]
    /// `XAPO_REGISTRATION_PROPERTIES` (`xapo.h`). Before: `crates/xaudio2`
    /// `effect::registration` (`CLSID` 0, `FRIENDLY_NAME` 16,
    /// `COPYRIGHT_INFO` 528, `MAJOR_VERSION` 1040, `MINOR_VERSION` 1044,
    /// `FLAGS` 1048, `MIN_INPUT` 1052, `MAX_INPUT` 1056, `MIN_OUTPUT` 1060,
    /// `MAX_OUTPUT` 1064, `SIZE` 1068).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct XapoRegistrationProperties {
        /// `clsid`.
        pub clsid: Guid = 0,
        /// `FriendlyName`: `XAPO_REGISTRATION_STRING_LENGTH` (256) WCHARs.
        pub friendly_name: [u16; 256] = 16,
        /// `CopyrightInfo`: 256 WCHARs.
        pub copyright_info: [u16; 256] = 528,
        /// `MajorVersion`.
        pub major_version: u32 = 1040,
        /// `MinorVersion`.
        pub minor_version: u32 = 1044,
        /// `Flags` (`XAPO_FLAG_*`).
        pub flags: u32 = 1048,
        /// `MinInputBufferCount`.
        pub min_input_buffer_count: u32 = 1052,
        /// `MaxInputBufferCount`.
        pub max_input_buffer_count: u32 = 1056,
        /// `MinOutputBufferCount`.
        pub min_output_buffer_count: u32 = 1060,
        /// `MaxOutputBufferCount`.
        pub max_output_buffer_count: u32 = 1064,
    }
}

crate::abi_struct! {
    #[layout(size = 12, x86 = 8, no_padding, plain)]
    /// `XAPO_LOCKFORPROCESS_BUFFER_PARAMETERS` (`xapo.h`).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XapoLockBuffer {
        /// `pFormat`: the `WAVEFORMATEX` of the buffers to come.
        pub format: crate::Ptr = 0 | 0,
        /// `MaxFrameCount`.
        pub max_frame_count: u32 = 8 | 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding, plain)]
    /// `XAPO_PROCESS_BUFFER_PARAMETERS` (`xapo.h`).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct XapoProcessBuffer {
        /// `pBuffer`.
        pub buffer: crate::Ptr = 0 | 0,
        /// `BufferFlags`: `XAPO_BUFFER_SILENT` (0) or `XAPO_BUFFER_VALID` (1).
        pub buffer_flags: u32 = 8 | 4,
        /// `ValidFrameCount`.
        pub valid_frame_count: u32 = 12 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 20, x86 = 12, no_padding, plain)]
    /// `XAUDIO2FX_VOLUMEMETER_LEVELS` (`xaudio2fx.h`). Before:
    /// `crates/xaudio2` `effect::meter` (`PEAK_LEVELS` 0, `RMS_LEVELS` 8,
    /// `CHANNEL_COUNT` 16, `SIZE` 20) and its `MeterLevels`.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VolumeMeterLevels {
        /// `pPeakLevels`: the program's `ChannelCount` floats.
        pub peak_levels: crate::Ptr = 0 | 0,
        /// `pRMSLevels`.
        pub rms_levels: crate::Ptr = 8 | 4,
        /// `ChannelCount`.
        pub channel_count: u32 = 16 | 8,
    }
}

crate::abi_struct! {
    #[layout(size = 57, no_padding, plain)]
    /// `XAUDIO2FX_REVERB_PARAMETERS` as XAudio2 2.9 (Windows 10) declares
    /// it in `xaudio2fx.h`, with `SideDelay` and `DisableLateField`. Before:
    /// `crates/xaudio2` `Kind::param_size` 57, `clamp_reverb`'s tables (the
    /// bytes from 8, the floats from 21) and `DISABLE_LATE_FIELD` 53.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct ReverbParameters {
        pub wet_dry_mix: f32 = 0,
        pub reflections_delay: u32 = 4,
        pub reverb_delay: u8 = 8,
        pub rear_delay: u8 = 9,
        pub side_delay: u8 = 10,
        pub position_left: u8 = 11,
        pub position_right: u8 = 12,
        pub position_matrix_left: u8 = 13,
        pub position_matrix_right: u8 = 14,
        pub early_diffusion: u8 = 15,
        pub late_diffusion: u8 = 16,
        pub low_eq_gain: u8 = 17,
        pub low_eq_cutoff: u8 = 18,
        pub high_eq_gain: u8 = 19,
        pub high_eq_cutoff: u8 = 20,
        pub room_filter_freq: f32 = 21,
        pub room_filter_main: f32 = 25,
        pub room_filter_hf: f32 = 29,
        pub reflections_gain: f32 = 33,
        pub reverb_gain: f32 = 37,
        pub decay_time: f32 = 41,
        pub density: f32 = 45,
        pub room_size: f32 = 49,
        /// A BOOL; FAudio's reverb has none (its block ends at 53).
        pub disable_late_field: u32 = 53,
    }
}

crate::abi_struct! {
    #[layout(size = 52, no_padding, plain)]
    /// `XAUDIO2FX_REVERB_PARAMETERS` as XAudio2 2.8 declares it
    /// (CreateAudioReverbV2_8): no `SideDelay`, no `DisableLateField`.
    /// Before: `crates/xaudio2` `Kind::param_size` 52 and `clamp_reverb`'s
    /// tables (the bytes from 8, the floats from 20).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct ReverbParameters28 {
        pub wet_dry_mix: f32 = 0,
        pub reflections_delay: u32 = 4,
        pub reverb_delay: u8 = 8,
        pub rear_delay: u8 = 9,
        pub position_left: u8 = 10,
        pub position_right: u8 = 11,
        pub position_matrix_left: u8 = 12,
        pub position_matrix_right: u8 = 13,
        pub early_diffusion: u8 = 14,
        pub late_diffusion: u8 = 15,
        pub low_eq_gain: u8 = 16,
        pub low_eq_cutoff: u8 = 17,
        pub high_eq_gain: u8 = 18,
        pub high_eq_cutoff: u8 = 19,
        pub room_filter_freq: f32 = 20,
        pub room_filter_main: f32 = 24,
        pub room_filter_hf: f32 = 28,
        pub reflections_gain: f32 = 32,
        pub reverb_gain: f32 = 36,
        pub decay_time: f32 = 40,
        pub density: f32 = 44,
        pub room_size: f32 = 48,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `FXECHO_PARAMETERS` (`xapofx.h`). Before: `crates/xaudio2`
    /// `echo_initial`'s bytes 0, 4 and 8 and `Kind::param_size` 12.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct EchoParameters {
        pub wet_dry_mix: f32 = 0,
        pub feedback: f32 = 4,
        /// In milliseconds.
        pub delay: f32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 4, no_padding, plain)]
    /// `FXECHO_INITDATA` (`xapofx.h`), CreateFX's initialization data for
    /// FXEcho (D561). Before: `crates/xaudio2` `echo_initial`'s first 4
    /// bytes.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct EchoInitData {
        /// `MaxDelay`, in milliseconds.
        pub max_delay: f32 = 0,
    }
}
