//! XAudio2Create's, CreateMasteringVoice's, CreateSourceVoice's and
//! CreateSubmixVoice's checks (D554 items 2, 5 and 7, D557, D558 item 1),
//! the voice graph's rules (D558 item 2), the level, rate and filter
//! limits (D558 items 4 to 6). Every refusal is `XAUDIO2_E_INVALID_CALL`
//! except a bad stream category (`E_INVALIDARG`).

use nt_types::abi::FilterParameters;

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

/// CreateMasteringVoice's flags, channels and rate: (channels, rate), each
/// 0 for "the endpoint's", the rate rounded. r2 answered these before the
/// caller's COM state (D557).
pub fn master_shape(channels: u32, rate: u32, flags: u32) -> Result<(u32, u32), u32> {
    if flags & !XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT != 0 || channels > XAUDIO2_MAX_AUDIO_CHANNELS {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    if rate != 0 && !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate) {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    Ok((channels, if rate == 0 { 0 } else { round_rate(rate) }))
}

/// CreateMasteringVoice's stream category (after the COM check, D557).
pub fn category(category: u32) -> Result<(), u32> {
    if category > MAX_CATEGORY { Err(E_INVALIDARG) } else { Ok(()) }
}

/// CreateMasteringVoice's arguments: [`master_shape`], then the category.
pub fn master_args(channels: u32, rate: u32, flags: u32, category: u32) -> Result<(u32, u32), u32> {
    let shape = master_shape(channels, rate, flags)?;
    self::category(category)?;
    Ok(shape)
}

/// CreateSubmixVoice's flags, channels and rate (D558 item 1): only
/// `XAUDIO2_VOICE_USEFILTER`, 1 to 64 channels, 1000 to 200000 Hz rounded
/// as a mastering voice's (r1 `submix-*`).
pub fn submix_args(channels: u32, rate: u32, flags: u32) -> Result<(u32, u32), u32> {
    if flags & !XAUDIO2_VOICE_USEFILTER != 0
        || !(1..=XAUDIO2_MAX_AUDIO_CHANNELS).contains(&channels)
        || !(XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate)
    {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    Ok((channels, round_rate(rate)))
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

/// SetVolume's volume: within ±2^24 (r1 `par-volume-*`; D558 item 4), NaN
/// refused (r3 `matrix-volume-nan`).
pub fn level(v: f32) -> Result<(), u32> {
    if v.is_nan() || v.abs() > XAUDIO2_MAX_VOLUME_LEVEL { Err(XAUDIO2_E_INVALID_CALL) } else { Ok(()) }
}

/// What FAudio is given for a channel volume or matrix level: SetChannelVolumes
/// and SetOutputMatrix accept any level, NaN and levels beyond ±2^24
/// included, and report it back as set (native run r3 `matrix-chvol-*`,
/// `matrix-level-*`, `matrix-level-get nan nan`; D561). FAudio's mixer gets
/// 0 for NaN and the level clamped to ±2^24, so no NaN or infinity reaches
/// the endpoint (Windows' sound for them is not observed).
pub fn mix_level(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(-XAUDIO2_MAX_VOLUME_LEVEL, XAUDIO2_MAX_VOLUME_LEVEL) }
}

/// SetFrequencyRatio's ratio, clamped to [1/1024, `max`] (r1 `par-ratio-*`,
/// D558 item 5). NaN is accepted and changes nothing (r3
/// `matrix-ratio-nan 0x0`, D561): `None`.
pub fn frequency_ratio(ratio: f32, max: f32) -> Option<f32> {
    if ratio.is_nan() {
        return None;
    }
    Some(ratio.max(XAUDIO2_MIN_FREQ_RATIO).min(max.max(XAUDIO2_MIN_FREQ_RATIO)))
}

/// Windows' default output matrix of `src` channels into `dst` where it is
/// not FAudio's (`matrix_defaults.inl`, made on an older XAudio2): native
/// run r3 `matrix-default-6-2` (D561) and r5 `followup-matrix-default-2-8`
/// (D563), the centre and the surrounds at -3 dB to their side, LFE
/// dropped; r5 `followup-matrix-default-4-6` (D563), quadraphonic into 5.1.
/// r3's 1→2, 2→2, 1→6, 2→6 and 2→1 and r5's 3, 4, 5 and 7→2, 6→1 and 6→6
/// equal FAudio's; the other pairs are FAudio's (to check). Row-major by
/// destination, as SetOutputMatrix takes it.
pub fn default_matrix(src: u32, dst: u32) -> Option<&'static [f32]> {
    const M3DB: f32 = 0.707_946;
    const SIX_TO_TWO: [f32; 12] = [1.0, 0.0, M3DB, 0.0, M3DB, 0.0, 0.0, 1.0, M3DB, 0.0, 0.0, M3DB];
    const EIGHT_TO_TWO: [f32; 16] =
        [1.0, 0.0, M3DB, 0.0, M3DB, 0.0, M3DB, 0.0, 0.0, 1.0, M3DB, 0.0, 0.0, M3DB, 0.0, M3DB];
    #[rustfmt::skip]
    const FOUR_TO_SIX: [f32; 24] = [
        0.808, 0.0, 0.0, 0.0,
        0.0, 0.808, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.776, 0.224,
        0.0, 0.0, 0.224, 0.776,
    ];
    match (src, dst) {
        (6, 2) => Some(&SIX_TO_TWO),
        (8, 2) => Some(&EIGHT_TO_TWO),
        (4, 6) => Some(&FOUR_TO_SIX),
        _ => None,
    }
}

/// SetSourceSampleRate's rate (r1 `par-srcrate-*`).
pub fn source_rate(rate: u32) -> Result<(), u32> {
    if (XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate) {
        Ok(())
    } else {
        Err(XAUDIO2_E_INVALID_CALL)
    }
}

/// `XAUDIO2_FILTER_TYPE`'s one-pole members (XAudio2 2.9).
pub const LOW_PASS_ONE_POLE: u32 = 4;
pub const HIGH_PASS_ONE_POLE: u32 = 5;
/// FAudio's low-pass and high-pass types.
const LOW_PASS: u32 = 0;
const HIGH_PASS: u32 = 2;

/// `XAUDIO2_FILTER_PARAMETERS`' values, which the limits and FAudio's
/// mapping below work on; the layout is `nt_types::abi::FilterParameters`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    pub kind: u32,
    pub frequency: f32,
    pub one_over_q: f32,
}

/// The program's `XAUDIO2_FILTER_PARAMETERS` as copied in.
impl From<FilterParameters> for Filter {
    fn from(p: FilterParameters) -> Filter {
        Filter { kind: p.kind, frequency: p.frequency, one_over_q: p.one_over_q }
    }
}

/// `XAUDIO2_FILTER_PARAMETERS` as written out.
impl From<Filter> for FilterParameters {
    fn from(f: Filter) -> FilterParameters {
        FilterParameters { kind: f.kind, frequency: f.frequency, one_over_q: f.one_over_q }
    }
}

/// `XAUDIO2_DEFAULT_FILTER_*`: a low-pass at the highest frequency, 1/Q 1.
pub const DEFAULT_FILTER: Filter = Filter { kind: LOW_PASS, frequency: 1.0, one_over_q: 1.0 };

/// What GetFilterParameters and GetOutputFilterParameters answer before a
/// pass has processed the voice with parameters the program set: the
/// one-pole low-pass at 1.0, 1/Q 1 (native runs r1 `par-filter-get` and r3
/// `filter-*`: every read of a voice that was never started, fresh or
/// after any set, D561).
pub const IN_EFFECT_DEFAULT: Filter = Filter { kind: LOW_PASS_ONE_POLE, frequency: 1.0, one_over_q: 1.0 };

impl Filter {
    /// Within the limits (D558 item 6; r1 `par-filter-*`): types 0 to 5,
    /// `Frequency` 0 to 1, `OneOverQ` above 0 up to 1.5.
    pub fn check(self) -> Result<Filter, u32> {
        let ok = self.kind <= HIGH_PASS_ONE_POLE
            && (0.0..=XAUDIO2_MAX_FILTER_FREQUENCY).contains(&self.frequency)
            && self.one_over_q > 0.0
            && self.one_over_q <= XAUDIO2_MAX_FILTER_ONEOVERQ;
        if ok { Ok(self) } else { Err(XAUDIO2_E_INVALID_CALL) }
    }

    /// What FAudio is given: its filter has four types and indexes its
    /// state by the type, so the one-pole types become its two-pole
    /// low-pass or high-pass at the same frequency, 1/Q 1 (D558 item 6).
    pub fn for_faudio(self) -> Filter {
        match self.kind {
            LOW_PASS_ONE_POLE => Filter { kind: LOW_PASS, frequency: self.frequency, one_over_q: 1.0 },
            HIGH_PASS_ONE_POLE => Filter { kind: HIGH_PASS, frequency: self.frequency, one_over_q: 1.0 },
            _ => self,
        }
    }

    /// The answer for FAudio's parameters `applied`, given the parameters
    /// the program set last (`set`): the program's one-pole parameters
    /// while FAudio holds their mapping, else FAudio's.
    pub fn reported(applied: Filter, set: Option<Filter>) -> Filter {
        match set {
            Some(s) if s.for_faudio() == applied => s,
            _ => applied,
        }
    }
}

/// A voice in the graph: what the send rules read of it (D558 item 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Master,
    Submix { stage: u32 },
    Source,
}

/// A voice of the graph: its id, kind and input rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: u32,
    pub kind: Kind,
    pub rate: u32,
}

/// The sender of a send list: its node, and the rate its output must keep
/// (a NOSRC source's own rate).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sender {
    pub node: Node,
    pub nosrc: bool,
}

/// A send list of (send flags, target) for `sender` (D558 item 2):
/// targets are submix or mastering voices, not the sender, each once; send
/// flags 0 or `XAUDIO2_SEND_USEFILTER`; one input rate; a submix sends
/// only to submixes of a higher stage; a NOSRC source only at its rate.
pub fn sends(sender: Sender, list: &[(u32, Node)]) -> Result<(), u32> {
    let refuse = Err(XAUDIO2_E_INVALID_CALL);
    for (i, &(flags, t)) in list.iter().enumerate() {
        send_flags(flags)?;
        if t.kind == Kind::Source || t.id == sender.node.id || list[..i].iter().any(|(_, u)| u.id == t.id) {
            return refuse;
        }
        if t.rate != list[0].1.rate || (sender.nosrc && t.rate != sender.node.rate) {
            return refuse;
        }
        if let (Kind::Submix { stage: own }, Kind::Submix { stage }) = (sender.node.kind, t.kind)
            && stage <= own
        {
            return refuse;
        }
    }
    Ok(())
}
