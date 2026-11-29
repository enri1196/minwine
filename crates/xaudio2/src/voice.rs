//! XAudio2Create's, CreateMasteringVoice's and CreateSourceVoice's checks
//! (D554 items 2, 5 and 7). Every refusal is `XAUDIO2_E_INVALID_CALL`
//! except a bad stream category (`E_INVALIDARG`).

use crate::flags::*;
use crate::hr::{E_INVALIDARG, XAUDIO2_E_INVALID_CALL};
use crate::limits::*;

/// XAudio2Create's flags: `XAUDIO2_DEBUG_ENGINE` and `XAUDIO2_1024_QUANTUM`
/// only (r1 `create-flags-*`).
pub fn create_flags(flags: u32) -> Result<(), u32> {
    if flags & !(XAUDIO2_DEBUG_ENGINE | XAUDIO2_1024_QUANTUM) != 0 { Err(XAUDIO2_E_INVALID_CALL) } else { Ok(()) }
}

/// The highest `AUDIO_STREAM_CATEGORY` (`AudioCategory_VoiceTyping`).
pub const MAX_CATEGORY: u32 = 14;

/// A mastering or submix voice's rate, after the range check: the nearest
/// multiple of 100, half up (r1 `master-rate-44101` 44100,
/// `master-rate-22050` 22100).
pub fn round_rate(rate: u32) -> u32 {
    (rate + 50) / 100 * 100
}

/// CreateMasteringVoice's arguments: (channels, rate), each 0 for "the
/// endpoint's", the rate rounded. Checked in r1's order of answers: flags,
/// channels, rate, then the category.
pub fn master_args(channels: u32, rate: u32, flags: u32, category: u32) -> Result<(u32, u32), u32> {
    if flags & !XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT != 0 || channels > XAUDIO2_MAX_AUDIO_CHANNELS {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    if rate != 0 && !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate) {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    if category > MAX_CATEGORY {
        return Err(E_INVALIDARG);
    }
    Ok((channels, if rate == 0 { 0 } else { round_rate(rate) }))
}

/// GetChannelMask's answer for a mastering voice of `channels` (D554 item
/// 5): r1's for 1, 2 and 6, `KSAUDIO_SPEAKER_*` for 3, 4, 5, 7 and 8, else 0.
pub fn master_mask(channels: u32) -> u32 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        3 => 0xB,
        4 => 0x33,
        5 => 0x3B,
        6 => 0x60F,
        7 => 0x70F,
        8 => 0x63F,
        _ => 0,
    }
}

/// CreateSourceVoice's flags for a voice of `rate` Hz on an engine whose
/// mastering voice runs at `master_rate`: the CreationFlags
/// GetVoiceDetails reports (NOSRC implies NOPITCH, r1
/// `src-flag-nosrc-details flags=0x6`).
pub fn source_flags(flags: u32, rate: u32, master_rate: u32) -> Result<u32, u32> {
    if flags & !(XAUDIO2_VOICE_NOPITCH | XAUDIO2_VOICE_NOSRC | XAUDIO2_VOICE_USEFILTER) != 0 {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    if flags & XAUDIO2_VOICE_NOSRC != 0 {
        if rate != master_rate {
            return Err(XAUDIO2_E_INVALID_CALL);
        }
        return Ok(flags | XAUDIO2_VOICE_NOPITCH);
    }
    Ok(flags)
}

/// CreateSourceVoice's MaxFrequencyRatio: in [1/1024, 1024]; the voice's
/// ratio then starts at min(1, max) (r1 `src-maxratio-min-ratio`).
pub fn max_ratio(max: f32) -> Result<f32, u32> {
    if (XAUDIO2_MIN_FREQ_RATIO..=XAUDIO2_MAX_FREQ_RATIO).contains(&max) {
        Ok(if max < 1.0 { max } else { 1.0 })
    } else {
        Err(XAUDIO2_E_INVALID_CALL)
    }
}

/// A send descriptor's flags: 0 or `XAUDIO2_SEND_USEFILTER`.
pub fn send_flags(flags: u32) -> Result<(), u32> {
    if flags & !XAUDIO2_SEND_USEFILTER != 0 { Err(XAUDIO2_E_INVALID_CALL) } else { Ok(()) }
}

/// Start's and Stop's flags: Start takes none, Stop `XAUDIO2_PLAY_TAILS`
/// (r1 `buf-start-badflag`, `buf-stop-tails`, `buf-stop-badflag`).
pub fn start_flags(flags: u32) -> Result<(), u32> {
    if flags != 0 { Err(XAUDIO2_E_INVALID_CALL) } else { Ok(()) }
}

pub fn stop_flags(flags: u32) -> Result<(), u32> {
    if flags & !XAUDIO2_PLAY_TAILS != 0 { Err(XAUDIO2_E_INVALID_CALL) } else { Ok(()) }
}

/// An operation set argument: `XAUDIO2_INVALID_OPSET` is refused.
pub fn operation_set(set: u32) -> Result<(), u32> {
    if set == XAUDIO2_INVALID_OPSET { Err(XAUDIO2_E_INVALID_CALL) } else { Ok(()) }
}
