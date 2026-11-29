//! X3DAudio's structures (Microsoft's `x3daudio.h`, packed to one byte as
//! F3DAudio's `F3DAudio.h` is) and the bounds the runtime checks before
//! F3DAudio computes (D560 item 6).

/// `X3DAUDIO_HANDLE_BYTESIZE`: speaker mask, channel count, LFE index,
/// speed of sound, the speed's bits minus one (r1 `x3d-init-*`).
pub const HANDLE_SIZE: usize = 20;

/// `X3DAUDIO_VECTOR`.
pub const VECTOR_SIZE: usize = 12;

/// `X3DAUDIO_CONE`: eight floats.
pub const CONE_SIZE: usize = 32;

/// `X3DAUDIO_DISTANCE_CURVE`: points pointer, PointCount.
pub mod curve {
    pub const SIZE: usize = 12;
    pub const POINTS: usize = 0;
    pub const COUNT: usize = 8;
    /// `X3DAUDIO_DISTANCE_CURVE_POINT`: Distance, DSPSetting.
    pub const POINT_SIZE: usize = 8;
}

/// `X3DAUDIO_LISTENER`.
pub mod listener {
    pub const SIZE: usize = 56;
    pub const CONE: usize = 48;
}

/// `X3DAUDIO_EMITTER`.
pub mod emitter {
    pub const SIZE: usize = 128;
    pub const CONE: usize = 0;
    pub const CHANNEL_COUNT: usize = 64;
    pub const AZIMUTHS: usize = 72;
    /// pVolumeCurve, pLFECurve, pLPFDirectCurve, pLPFReverbCurve,
    /// pReverbCurve.
    pub const CURVES: [usize; 5] = [80, 88, 96, 104, 112];
}

/// `X3DAUDIO_DSP_SETTINGS`.
pub mod dsp {
    pub const SIZE: usize = 56;
    pub const MATRIX: usize = 0;
    pub const DELAYS: usize = 8;
    pub const SRC_CHANNELS: usize = 16;
    pub const DST_CHANNELS: usize = 20;
    /// LPFDirectCoefficient to ListenerVelocityComponent: eight floats.
    pub const OUTPUTS: usize = 24;
}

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
