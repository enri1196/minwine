//! The structures' layouts on x64. Microsoft's `xaudio2.h` packs them to
//! one byte (`#pragma pack(push, 1)`), as FAudio's `FAudio.h` does, so a
//! pointer that follows a `UINT32` is at offset 4, not 8.

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn u64_at(b: &[u8], o: usize) -> u64 {
    let mut v = [0u8; 8];
    v.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(v)
}

/// `XAUDIO2_BUFFER`.
pub mod buffer {
    pub const SIZE: usize = 44;
    pub const FLAGS: usize = 0;
    pub const AUDIO_BYTES: usize = 4;
    pub const AUDIO_DATA: usize = 8;
    pub const PLAY_BEGIN: usize = 16;
    pub const PLAY_LENGTH: usize = 20;
    pub const LOOP_BEGIN: usize = 24;
    pub const LOOP_LENGTH: usize = 28;
    pub const LOOP_COUNT: usize = 32;
    pub const CONTEXT: usize = 36;
}

/// `XAUDIO2_BUFFER_WMA`.
pub mod buffer_wma {
    pub const SIZE: usize = 12;
}

/// `XAUDIO2_SEND_DESCRIPTOR`.
pub mod send {
    pub const SIZE: usize = 12;
    pub const FLAGS: usize = 0;
    pub const OUTPUT_VOICE: usize = 4;
}

/// `XAUDIO2_VOICE_SENDS`.
pub mod sends {
    pub const SIZE: usize = 12;
    pub const COUNT: usize = 0;
    pub const SENDS: usize = 4;
}

/// `XAUDIO2_EFFECT_DESCRIPTOR`.
pub mod effect {
    pub const SIZE: usize = 16;
    pub const EFFECT: usize = 0;
    pub const INITIAL_STATE: usize = 8;
    pub const OUTPUT_CHANNELS: usize = 12;
}

/// `XAUDIO2_EFFECT_CHAIN`.
pub mod chain {
    pub const SIZE: usize = 12;
    pub const COUNT: usize = 0;
    pub const DESCRIPTORS: usize = 4;
}

/// `XAUDIO2_VOICE_DETAILS`.
pub mod details {
    pub const SIZE: usize = 16;
    pub const CREATION_FLAGS: usize = 0;
    pub const ACTIVE_FLAGS: usize = 4;
    pub const INPUT_CHANNELS: usize = 8;
    pub const INPUT_SAMPLE_RATE: usize = 12;
}

/// `XAUDIO2_VOICE_STATE`.
pub mod state {
    pub const SIZE: usize = 20;
    pub const CURRENT_CONTEXT: usize = 0;
    pub const BUFFERS_QUEUED: usize = 8;
    pub const SAMPLES_PLAYED: usize = 12;
}

/// `XAUDIO2_FILTER_PARAMETERS`.
pub mod filter {
    pub const SIZE: usize = 12;
    pub const TYPE: usize = 0;
    pub const FREQUENCY: usize = 4;
    pub const ONE_OVER_Q: usize = 8;
}

/// `XAUDIO2_PERFORMANCE_DATA` (the same layout as FAudio's).
pub mod perf {
    pub const SIZE: usize = 64;
    pub const AUDIO_CYCLES: usize = 0;
    pub const TOTAL_CYCLES: usize = 8;
    pub const MIN_CYCLES: usize = 16;
    pub const MAX_CYCLES: usize = 20;
    pub const MEMORY: usize = 24;
    pub const LATENCY: usize = 28;
    pub const GLITCHES: usize = 32;
    pub const ACTIVE_SOURCES: usize = 36;
    pub const TOTAL_SOURCES: usize = 40;
    pub const ACTIVE_SUBMIXES: usize = 44;
    pub const RESAMPLERS: usize = 48;
    pub const MATRIX_MIXES: usize = 52;
    pub const XMA_VOICES: usize = 56;
    pub const XMA_STREAMS: usize = 60;
}

/// An `XAUDIO2_BUFFER` as copied in. `audio_data` and `context` are the
/// program's values, never dereferenced by the host (D551).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buffer {
    pub flags: u32,
    pub audio_bytes: u32,
    pub audio_data: u64,
    pub play_begin: u32,
    pub play_length: u32,
    pub loop_begin: u32,
    pub loop_length: u32,
    pub loop_count: u32,
    pub context: u64,
}

impl Buffer {
    pub fn read(b: &[u8; buffer::SIZE]) -> Buffer {
        Buffer {
            flags: u32_at(b, buffer::FLAGS),
            audio_bytes: u32_at(b, buffer::AUDIO_BYTES),
            audio_data: u64_at(b, buffer::AUDIO_DATA),
            play_begin: u32_at(b, buffer::PLAY_BEGIN),
            play_length: u32_at(b, buffer::PLAY_LENGTH),
            loop_begin: u32_at(b, buffer::LOOP_BEGIN),
            loop_length: u32_at(b, buffer::LOOP_LENGTH),
            loop_count: u32_at(b, buffer::LOOP_COUNT),
            context: u64_at(b, buffer::CONTEXT),
        }
    }

    pub fn write(&self) -> [u8; buffer::SIZE] {
        let mut b = [0u8; buffer::SIZE];
        b[buffer::FLAGS..][..4].copy_from_slice(&self.flags.to_le_bytes());
        b[buffer::AUDIO_BYTES..][..4].copy_from_slice(&self.audio_bytes.to_le_bytes());
        b[buffer::AUDIO_DATA..][..8].copy_from_slice(&self.audio_data.to_le_bytes());
        b[buffer::PLAY_BEGIN..][..4].copy_from_slice(&self.play_begin.to_le_bytes());
        b[buffer::PLAY_LENGTH..][..4].copy_from_slice(&self.play_length.to_le_bytes());
        b[buffer::LOOP_BEGIN..][..4].copy_from_slice(&self.loop_begin.to_le_bytes());
        b[buffer::LOOP_LENGTH..][..4].copy_from_slice(&self.loop_length.to_le_bytes());
        b[buffer::LOOP_COUNT..][..4].copy_from_slice(&self.loop_count.to_le_bytes());
        b[buffer::CONTEXT..][..8].copy_from_slice(&self.context.to_le_bytes());
        b
    }
}

/// One `XAUDIO2_SEND_DESCRIPTOR`: its flags and the program's voice
/// pointer (an opaque value the facade maps to a voice id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Send {
    pub flags: u32,
    pub voice: u64,
}

impl Send {
    pub fn read(b: &[u8; send::SIZE]) -> Send {
        Send { flags: u32_at(b, send::FLAGS), voice: u64_at(b, send::OUTPUT_VOICE) }
    }
}

/// `XAUDIO2_VOICE_SENDS` and `XAUDIO2_EFFECT_CHAIN` both: a count and a
/// pointer to an array.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    pub count: u32,
    pub items: u64,
}

impl List {
    pub fn read(b: &[u8; 12]) -> List {
        List { count: u32_at(b, 0), items: u64_at(b, 4) }
    }
}

/// `XAUDIO2_FILTER_PARAMETERS` as copied in.
pub fn filter_read(b: &[u8; filter::SIZE]) -> crate::voice::Filter {
    crate::voice::Filter {
        kind: u32_at(b, filter::TYPE),
        frequency: f32::from_bits(u32_at(b, filter::FREQUENCY)),
        one_over_q: f32::from_bits(u32_at(b, filter::ONE_OVER_Q)),
    }
}

/// `XAUDIO2_FILTER_PARAMETERS` as written out.
pub fn filter_bytes(f: crate::voice::Filter) -> [u8; filter::SIZE] {
    let mut b = [0u8; filter::SIZE];
    b[filter::TYPE..][..4].copy_from_slice(&f.kind.to_le_bytes());
    b[filter::FREQUENCY..][..4].copy_from_slice(&f.frequency.to_bits().to_le_bytes());
    b[filter::ONE_OVER_Q..][..4].copy_from_slice(&f.one_over_q.to_bits().to_le_bytes());
    b
}

/// `XAUDIO2_PERFORMANCE_DATA`'s fields (D558 item 8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Perf {
    pub audio_cycles: u64,
    pub total_cycles: u64,
    pub min_cycles: u32,
    pub max_cycles: u32,
    pub memory: u32,
    pub latency: u32,
    pub glitches: u32,
    pub active_sources: u32,
    pub total_sources: u32,
    pub active_submixes: u32,
    pub resamplers: u32,
    pub matrix_mixes: u32,
}

impl Perf {
    pub fn write(&self) -> [u8; perf::SIZE] {
        let mut b = [0u8; perf::SIZE];
        b[perf::AUDIO_CYCLES..][..8].copy_from_slice(&self.audio_cycles.to_le_bytes());
        b[perf::TOTAL_CYCLES..][..8].copy_from_slice(&self.total_cycles.to_le_bytes());
        for (o, v) in [
            (perf::MIN_CYCLES, self.min_cycles),
            (perf::MAX_CYCLES, self.max_cycles),
            (perf::MEMORY, self.memory),
            (perf::LATENCY, self.latency),
            (perf::GLITCHES, self.glitches),
            (perf::ACTIVE_SOURCES, self.active_sources),
            (perf::TOTAL_SOURCES, self.total_sources),
            (perf::ACTIVE_SUBMIXES, self.active_submixes),
            (perf::RESAMPLERS, self.resamplers),
            (perf::MATRIX_MIXES, self.matrix_mixes),
        ] {
            b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }
}

/// `XAUDIO2_VOICE_DETAILS` as written out.
pub fn details_bytes(creation: u32, active: u32, channels: u32, rate: u32) -> [u8; details::SIZE] {
    let mut b = [0u8; details::SIZE];
    for (o, v) in [
        (details::CREATION_FLAGS, creation),
        (details::ACTIVE_FLAGS, active),
        (details::INPUT_CHANNELS, channels),
        (details::INPUT_SAMPLE_RATE, rate),
    ] {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// `XAUDIO2_VOICE_STATE` as written out.
pub fn state_bytes(context: u64, queued: u32, played: u64) -> [u8; state::SIZE] {
    let mut b = [0u8; state::SIZE];
    b[state::CURRENT_CONTEXT..][..8].copy_from_slice(&context.to_le_bytes());
    b[state::BUFFERS_QUEUED..][..4].copy_from_slice(&queued.to_le_bytes());
    b[state::SAMPLES_PLAYED..][..8].copy_from_slice(&played.to_le_bytes());
    b
}
