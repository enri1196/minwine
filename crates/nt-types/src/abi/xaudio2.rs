//! XAudio2 2.9's structures (D688 rules 5 and 6; the step 7 audit's part 2
//! §J unit 10): `xaudio2.h`'s voice structures, which the program passes
//! to our xaudio2_9.dll and which the runtime's operation 115
//! (`crates/runtime/src/xaudio2.rs`) reads and writes through
//! `crates/xaudio2`'s checks. `xaudio2.h` declares them under
//! `#pragma pack(push, 1)`, so they are packed: a plain `#[repr(C)]` would
//! put `XAUDIO2_BUFFER`'s `pContext` at 40 instead of 36 and every pointer
//! after a `UINT32` 4 bytes later. Fields are copied out by value, never
//! borrowed.
//!
//! Each size and offset is a literal from `xaudio2.h` (FAudio's `FAudio.h`
//! has the same packed layouts), cross-checked against the constants of
//! `crates/xaudio2`'s `layout.rs` that these replace (named at each
//! struct). Pointers are `u64`: the program's addresses, which the host
//! never dereferences except through the guarded copy. None has a hole.

crate::abi_struct! {
    #[layout(size = 44, no_padding, plain)]
    /// `XAUDIO2_BUFFER`. Before: `layout::buffer` (`FLAGS` 0,
    /// `AUDIO_BYTES` 4, `AUDIO_DATA` 8, `PLAY_BEGIN` 16, `PLAY_LENGTH` 20,
    /// `LOOP_BEGIN` 24, `LOOP_LENGTH` 28, `LOOP_COUNT` 32, `CONTEXT` 36,
    /// `SIZE` 44). `audio_data` and `context` are the program's values,
    /// never dereferenced by the host (D551).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Xaudio2Buffer {
        /// `Flags` (`XAUDIO2_END_OF_STREAM`).
        pub flags: u32 = 0,
        /// `AudioBytes`.
        pub audio_bytes: u32 = 4,
        /// `pAudioData`.
        pub audio_data: u64 = 8,
        /// `PlayBegin`, in frames.
        pub play_begin: u32 = 16,
        /// `PlayLength`, in frames (0: to the end).
        pub play_length: u32 = 20,
        /// `LoopBegin`.
        pub loop_begin: u32 = 24,
        /// `LoopLength` (0: to the play region's end).
        pub loop_length: u32 = 28,
        /// `LoopCount` (`XAUDIO2_LOOP_INFINITE` 255).
        pub loop_count: u32 = 32,
        /// `pContext`, the program's, given back in the voice callbacks.
        pub context: u64 = 36,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `XAUDIO2_BUFFER_WMA`. Before: `layout::buffer_wma::SIZE` 12.
    /// minwine refuses every WMA buffer before reading it (D554 item 8).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Xaudio2BufferWma {
        /// `pDecodedPacketCumulativeBytes`.
        pub decoded_packet_cumulative_bytes: u64 = 0,
        /// `PacketCount`.
        pub packet_count: u32 = 8,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `XAUDIO2_SEND_DESCRIPTOR`. Before: `layout::send` (`FLAGS` 0,
    /// `OUTPUT_VOICE` 4, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct SendDescriptor {
        /// `Flags` (`XAUDIO2_SEND_USEFILTER`).
        pub flags: u32 = 0,
        /// `pOutputVoice`: the program's voice pointer.
        pub output_voice: u64 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `XAUDIO2_VOICE_SENDS`. Before: `layout::sends` (`COUNT` 0, `SENDS`
    /// 4, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VoiceSends {
        /// `SendCount`.
        pub send_count: u32 = 0,
        /// `pSends`: `send_count` [`SendDescriptor`]s.
        pub sends: u64 = 4,
    }
}

crate::abi_struct! {
    #[layout(size = 16, no_padding, plain)]
    /// `XAUDIO2_EFFECT_DESCRIPTOR`. Before: `layout::effect` (`EFFECT` 0,
    /// `INITIAL_STATE` 8, `OUTPUT_CHANNELS` 12, `SIZE` 16).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EffectDescriptor {
        /// `pEffect`: the program's IUnknown pointer.
        pub effect: u64 = 0,
        /// `InitialState` (a BOOL).
        pub initial_state: u32 = 8,
        /// `OutputChannels`.
        pub output_channels: u32 = 12,
    }
}

crate::abi_struct! {
    #[layout(size = 12, no_padding, plain)]
    /// `XAUDIO2_EFFECT_CHAIN`. Before: `layout::chain` (`COUNT` 0,
    /// `DESCRIPTORS` 4, `SIZE` 12).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct EffectChain {
        /// `EffectCount`.
        pub effect_count: u32 = 0,
        /// `pEffectDescriptors`: `effect_count` [`EffectDescriptor`]s.
        pub effect_descriptors: u64 = 4,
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
    #[layout(size = 20, no_padding, plain)]
    /// `XAUDIO2_VOICE_STATE`. Before: `layout::state` (`CURRENT_CONTEXT`
    /// 0, `BUFFERS_QUEUED` 8, `SAMPLES_PLAYED` 12, `SIZE` 20). With
    /// `XAUDIO2_VOICE_NOSAMPLESPLAYED` GetState writes only the bytes
    /// before `samples_played` (D554 item 8).
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct VoiceState {
        /// `pCurrentBufferContext`.
        pub current_buffer_context: u64 = 0,
        /// `BuffersQueued`.
        pub buffers_queued: u32 = 8,
        /// `SamplesPlayed`.
        pub samples_played: u64 = 12,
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
