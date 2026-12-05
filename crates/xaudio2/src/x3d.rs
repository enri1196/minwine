//! X3DAudio's handle and the bounds the runtime checks before F3DAudio
//! computes (D560 item 6). The structures (Microsoft's `x3daudio.h`, packed
//! to one byte as F3DAudio's `F3DAudio.h` is) are `nt_types::abi`'s
//! `X3dAudioListener`, `X3dAudioEmitter`, `X3dAudioDspSettings` and their
//! parts (D688 rule 5).

/// `X3DAUDIO_HANDLE_BYTESIZE`: speaker mask, channel count, LFE index,
/// speed of sound, the speed's bits minus one (r1 `x3d-init-*`).
pub const HANDLE_SIZE: usize = 20;

pub const X3DAUDIO_CALCULATE_MATRIX: u32 = 0x1;
pub const X3DAUDIO_CALCULATE_DELAY: u32 = 0x2;

/// The emitter's most channels (`XAUDIO2_MAX_AUDIO_CHANNELS`).
pub const MAX_CHANNELS: u32 = 64;
/// A distance curve's most points (minwine's bound; at least 2 are
/// documented).
pub const MAX_CURVE_POINTS: u32 = 1024;

/// The speaker configurations X3DAudioCalculate computes for (F3DAudio's
/// table, `ksmedia.h`'s masks): mono, stereo, 2.1, quad, surround, 4.1,
/// 5.1, 5.1 surround, 7.1, 7.1 surround.
pub const SPEAKER_MASKS: [u32; 10] = [0x4, 0x3, 0xB, 0x33, 0x107, 0x3B, 0x3F, 0x60F, 0xFF, 0x63F];

/// The channel count X3DAudioInitialize writes for `mask` (r1: mask 0 is
/// written as one channel, D560 item 6).
pub fn channel_count(mask: u32) -> u32 {
    if mask == 0 { 1 } else { mask.count_ones() }
}

/// Does the handle (`mask`, `count`) describe a configuration
/// X3DAudioCalculate computes for?
pub fn handle_ok(mask: u32, count: u32) -> bool {
    SPEAKER_MASKS.contains(&mask) && count == mask.count_ones()
}
