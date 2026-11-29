//! `xaudio2.h`'s limits (D549 item 7), as r1 answered at their edges
//! (D554 items 5, 7 and 8).

pub const XAUDIO2_MAX_BUFFER_BYTES: u32 = 0x8000_0000;
pub const XAUDIO2_MAX_QUEUED_BUFFERS: u32 = 64;
pub const XAUDIO2_MAX_AUDIO_CHANNELS: u32 = 64;
pub const XAUDIO2_MIN_SAMPLE_RATE: u32 = 1000;
pub const XAUDIO2_MAX_SAMPLE_RATE: u32 = 200_000;
pub const XAUDIO2_MAX_VOLUME_LEVEL: f32 = 16_777_216.0;
pub const XAUDIO2_MIN_FREQ_RATIO: f32 = 1.0 / 1024.0;
pub const XAUDIO2_MAX_FREQ_RATIO: f32 = 1024.0;
pub const XAUDIO2_DEFAULT_FREQ_RATIO: f32 = 2.0;
pub const XAUDIO2_MAX_LOOP_COUNT: u32 = 254;
pub const XAUDIO2_LOOP_INFINITE: u32 = 255;
/// `XAUDIO2_QUANTUM_NUMERATOR` / `XAUDIO2_QUANTUM_DENOMINATOR`: the
/// processing quantum in seconds (D554 item 3, `ext-quantum 1 100`).
pub const XAUDIO2_QUANTUM_NUMERATOR: u32 = 1;
pub const XAUDIO2_QUANTUM_DENOMINATOR: u32 = 100;
