//! The DLL's effects (D549 item 2, D560): their kinds, CLSIDs, parameter
//! layouts and limits, the registration properties and format answers the
//! facade gives (native run r1's), and the effect chain's channel rules.

use nt_types::abi::{Plain, WaveFormatEx, WaveFormatExtensible};

use crate::format::{EXTENSIBLE_CB, WAVE_FORMAT_EXTENSIBLE, WAVE_FORMAT_IEEE_FLOAT, WAVEFORMATEX_SIZE};
use crate::guid::{self, Guid};
use crate::hr::XAUDIO2_E_INVALID_CALL;
use crate::limits::{XAUDIO2_MAX_AUDIO_CHANNELS, XAUDIO2_MAX_SAMPLE_RATE, XAUDIO2_MIN_SAMPLE_RATE};

/// An effect of this DLL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// CreateAudioReverb: XAudio2 2.9's reverb.
    Reverb,
    /// CreateAudioReverbV2_8: the reverb with 2.8's parameters.
    Reverb28,
    /// CreateAudioVolumeMeter.
    VolumeMeter,
    /// CreateFX(CLSID_FXEQ).
    Eq,
    /// CreateFX(CLSID_FXMasteringLimiter).
    MasteringLimiter,
    /// CreateFX(CLSID_FXReverb).
    FxReverb,
    /// CreateFX(CLSID_FXEcho).
    Echo,
}

pub const KINDS: [Kind; 7] =
    [Kind::Reverb, Kind::Reverb28, Kind::VolumeMeter, Kind::Eq, Kind::MasteringLimiter, Kind::FxReverb, Kind::Echo];

impl Kind {
    /// The kind's number on operation 115.
    pub fn code(self) -> u64 {
        KINDS.iter().position(|&k| k == self).unwrap_or(0) as u64
    }

    pub fn from_code(code: u64) -> Option<Kind> {
        KINDS.get(usize::try_from(code).ok()?).copied()
    }

    /// One of the two reverbs (CreateAudioReverb's family).
    pub fn is_reverb(self) -> bool {
        matches!(self, Kind::Reverb | Kind::Reverb28)
    }

    /// The parameter block's size in Microsoft's packed layout (D560 item
    /// 1): `XAUDIO2FX_REVERB_PARAMETERS` (2.9, Windows 10) 57, (2.8) 52,
    /// `XAUDIO2FX_VOLUMEMETER_LEVELS` 20, `FXEQ_PARAMETERS` 48,
    /// `FXMASTERINGLIMITER_PARAMETERS` 8, `FXREVERB_PARAMETERS` 8,
    /// `FXECHO_PARAMETERS` 12.
    pub fn param_size(self) -> usize {
        match self {
            Kind::Reverb => 57,
            Kind::Reverb28 => 52,
            Kind::VolumeMeter => meter::SIZE,
            Kind::Eq => 48,
            Kind::MasteringLimiter => 8,
            Kind::FxReverb => 8,
            Kind::Echo => 12,
        }
    }

    /// The block FAudio's effect has: 2.9's reverb without
    /// `DisableLateField` (53 bytes), the others as [`Self::param_size`].
    pub fn faudio_param_size(self) -> usize {
        match self {
            Kind::Reverb => 53,
            k => k.param_size(),
        }
    }

    /// GetRegistrationProperties' FriendlyName (r1 `fx-*-reg`).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Reverb | Kind::Reverb28 | Kind::FxReverb => "Reverb",
            Kind::VolumeMeter => "VolumeMeter",
            Kind::Eq => "EQ",
            Kind::MasteringLimiter => "Mastering Limiter",
            Kind::Echo => "Echo",
        }
    }

    /// GetRegistrationProperties' Flags (r1: 0x1e for the reverbs, 0x3f
    /// for the others).
    pub fn flags(self) -> u32 {
        if self.is_reverb() {
            XAPO_FLAG_FRAMERATE_MUST_MATCH
                | XAPO_FLAG_BITSPERSAMPLE_MUST_MATCH
                | XAPO_FLAG_BUFFERCOUNT_MUST_MATCH
                | XAPO_FLAG_INPLACE_SUPPORTED
        } else {
            0x3F
        }
    }

    /// The class's CLSID (Microsoft's `xaudio2fx.h` 2.9 and `xapofx.h`;
    /// r1 does not print it: to check, D560 item 3).
    pub fn clsid(self) -> Guid {
        match self {
            Kind::Reverb | Kind::Reverb28 => CLSID_AUDIO_REVERB,
            Kind::VolumeMeter => CLSID_AUDIO_VOLUME_METER,
            Kind::Eq => CLSID_FXEQ,
            Kind::MasteringLimiter => CLSID_FXMASTERINGLIMITER,
            Kind::FxReverb => CLSID_FXREVERB,
            Kind::Echo => CLSID_FXECHO,
        }
    }
}

pub const XAPO_FLAG_CHANNELS_MUST_MATCH: u32 = 0x1;
pub const XAPO_FLAG_FRAMERATE_MUST_MATCH: u32 = 0x2;
pub const XAPO_FLAG_BITSPERSAMPLE_MUST_MATCH: u32 = 0x4;
pub const XAPO_FLAG_BUFFERCOUNT_MUST_MATCH: u32 = 0x8;
pub const XAPO_FLAG_INPLACE_SUPPORTED: u32 = 0x10;
pub const XAPO_FLAG_INPLACE_REQUIRED: u32 = 0x20;

/// `XAPO_E_FORMAT_UNSUPPORTED`.
pub const XAPO_E_FORMAT_UNSUPPORTED: u32 = 0x8897_0001;

pub const CLSID_FXEQ: Guid = guid::of(0xF5E0_1117, 0xD6C4, 0x485A, [0xA3, 0xF5, 0x69, 0x51, 0x96, 0xF3, 0xDB, 0xFA]);
pub const CLSID_FXMASTERINGLIMITER: Guid =
    guid::of(0xC413_7916, 0x2BE1, 0x46FD, [0x85, 0x99, 0x44, 0x15, 0x36, 0xF4, 0x98, 0x56]);
pub const CLSID_FXREVERB: Guid =
    guid::of(0x7D9A_CA56, 0xCB68, 0x4807, [0xB6, 0x32, 0xB1, 0x37, 0x35, 0x2E, 0x85, 0x96]);
pub const CLSID_FXECHO: Guid = guid::of(0x5039_D740, 0xF736, 0x449A, [0x84, 0xD3, 0xA5, 0x62, 0x02, 0x55, 0x7B, 0x87]);
pub const CLSID_AUDIO_VOLUME_METER: Guid =
    guid::of(0x4FC3_B166, 0x972A, 0x40CF, [0xBC, 0x37, 0x7D, 0xB0, 0x3D, 0xB2, 0xFB, 0xA3]);
pub const CLSID_AUDIO_REVERB: Guid =
    guid::of(0xC263_3B16, 0x471B, 0x4498, [0xB8, 0xC5, 0x4F, 0x09, 0x59, 0xE2, 0xEC, 0x09]);

/// CreateFX's class: the four 2.8-and-later CLSIDs; any other (the
/// XAPOFX 1.x ones included) is `E_OUTOFMEMORY` (r1 `fx-create-eq27`,
/// `fx-create-random`).
pub fn fx_kind(clsid: &Guid) -> Option<Kind> {
    [Kind::Eq, Kind::MasteringLimiter, Kind::FxReverb, Kind::Echo].into_iter().find(|k| k.clsid() == *clsid)
}

/// The CopyrightInfo the facade reports: FAudio's own line for its effects
/// (D560 item 3, a difference: Windows' is 35 characters).
pub const COPYRIGHT: &str = "Copyright (c) Ethan Lee (FAudio)";

/// `XAPO_REGISTRATION_PROPERTIES`: CLSID, FriendlyName[256],
/// CopyrightInfo[256] (WCHAR), then seven UINT32.
pub mod registration {
    pub const SIZE: usize = 1068;
    pub const CLSID: usize = 0;
    pub const FRIENDLY_NAME: usize = 16;
    pub const COPYRIGHT_INFO: usize = 528;
    pub const MAJOR_VERSION: usize = 1040;
    pub const MINOR_VERSION: usize = 1044;
    pub const FLAGS: usize = 1048;
    pub const MIN_INPUT: usize = 1052;
    pub const MAX_INPUT: usize = 1056;
    pub const MIN_OUTPUT: usize = 1060;
    pub const MAX_OUTPUT: usize = 1064;
}

fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_wide(b: &mut [u8], o: usize, s: &str) {
    for (i, c) in s.bytes().enumerate().take(255) {
        b[o + 2 * i] = c;
    }
}

/// GetRegistrationProperties' block for `kind` (D560 item 3).
pub fn registration_bytes(kind: Kind) -> [u8; registration::SIZE] {
    use registration::*;
    let mut b = [0u8; SIZE];
    b[CLSID..CLSID + 16].copy_from_slice(&kind.clsid());
    put_wide(&mut b, FRIENDLY_NAME, kind.name());
    put_wide(&mut b, COPYRIGHT_INFO, COPYRIGHT);
    put_u32(&mut b, MAJOR_VERSION, 1);
    put_u32(&mut b, MINOR_VERSION, 0);
    put_u32(&mut b, FLAGS, kind.flags());
    for o in [MIN_INPUT, MAX_INPUT, MIN_OUTPUT, MAX_OUTPUT] {
        put_u32(&mut b, o, 1);
    }
    b
}

/// IsInputFormatSupported's and IsOutputFormatSupported's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatAnswer {
    /// The reverbs: `E_NOTIMPL`, nothing written (r1).
    NotImplemented,
    /// S_OK, nothing written.
    Supported,
    /// `XAPO_E_FORMAT_UNSUPPORTED` with this 18-byte float WAVEFORMATEX
    /// written (when the program asked for one).
    Unsupported([u8; WAVEFORMATEX_SIZE]),
}

/// The answer for the requested format's first bytes (a WAVEFORMATEX and,
/// for `WAVE_FORMAT_EXTENSIBLE`, its extension; `requested` is at least 18
/// bytes, 40 for an extensible one).
pub fn format_answer(kind: Kind, requested: &[u8]) -> FormatAnswer {
    if kind.is_reverb() {
        return FormatAnswer::NotImplemented;
    }
    let f = WaveFormatEx::read_from(requested).unwrap_or_default();
    let (tag, channels, rate, bits) = (f.format_tag, u32::from(f.channels), f.samples_per_sec, f.bits_per_sample);
    let float = tag == WAVE_FORMAT_IEEE_FLOAT
        || (tag == WAVE_FORMAT_EXTENSIBLE
            && WaveFormatExtensible::read_from(requested).is_some_and(|x| {
                f.cb_size >= EXTENSIBLE_CB && x.sub_format.to_bytes() == guid::subtype(WAVE_FORMAT_IEEE_FLOAT)
            }));
    let channels_ok = (1..=XAUDIO2_MAX_AUDIO_CHANNELS).contains(&channels);
    let rate_ok = (XAUDIO2_MIN_SAMPLE_RATE..=XAUDIO2_MAX_SAMPLE_RATE).contains(&rate);
    if float && bits == 32 && channels_ok && rate_ok {
        return FormatAnswer::Supported;
    }
    let ch = channels.clamp(1, XAUDIO2_MAX_AUDIO_CHANNELS) as u16;
    let rate = rate.clamp(XAUDIO2_MIN_SAMPLE_RATE, XAUDIO2_MAX_SAMPLE_RATE);
    let nearest = WaveFormatEx {
        format_tag: WAVE_FORMAT_IEEE_FLOAT,
        channels: ch,
        samples_per_sec: rate,
        avg_bytes_per_sec: rate * 4 * u32::from(ch),
        block_align: 4 * ch,
        bits_per_sample: 32,
        cb_size: 0,
    };
    let mut f = [0u8; WAVEFORMATEX_SIZE];
    nearest.write_to(&mut f);
    FormatAnswer::Unsupported(f)
}

/// The output channels of an effect of `kind` fed `input` channels at
/// `rate` that the chain asks to output `output` (D560 item 4): the meter
/// and the XAPOFX effects keep the count; the reverbs take mono to mono or
/// 5.1 and stereo to stereo or 5.1 at 20000 to 48000 Hz.
pub fn effect_channels(kind: Kind, input: u32, output: u32, rate: u32) -> Result<u32, u32> {
    let ok = if kind.is_reverb() {
        matches!((input, output), (1, 1) | (1, 6) | (2, 2) | (2, 6))
            && (REVERB_MIN_FRAMERATE..=REVERB_MAX_FRAMERATE).contains(&rate)
    } else {
        input == output && (1..=XAUDIO2_MAX_AUDIO_CHANNELS).contains(&output)
    };
    if ok { Ok(output) } else { Err(XAUDIO2_E_INVALID_CALL) }
}

/// A chain's output channels: each effect's `(kind, output channels)` in
/// order, from the voice's `input` channels at `rate`.
pub fn chain_channels(effects: &[(Kind, u32)], input: u32, rate: u32) -> Result<u32, u32> {
    effects.iter().try_fold(input, |c, &(k, out)| effect_channels(k, c, out, rate))
}

pub const REVERB_MIN_FRAMERATE: u32 = 20_000;
pub const REVERB_MAX_FRAMERATE: u32 = 48_000;

/// `XAUDIO2FX_VOLUMEMETER_LEVELS` (packed).
pub mod meter {
    pub const SIZE: usize = 20;
    pub const PEAK_LEVELS: usize = 0;
    pub const RMS_LEVELS: usize = 8;
    pub const CHANNEL_COUNT: usize = 16;
}

/// `XAUDIO2FX_VOLUMEMETER_LEVELS` as copied in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeterLevels {
    pub peak: u64,
    pub rms: u64,
    pub channels: u32,
}

impl MeterLevels {
    pub fn read(b: &[u8; meter::SIZE]) -> MeterLevels {
        let q = |o: usize| {
            let mut v = [0u8; 8];
            v.copy_from_slice(&b[o..o + 8]);
            u64::from_le_bytes(v)
        };
        MeterLevels {
            peak: q(meter::PEAK_LEVELS),
            rms: q(meter::RMS_LEVELS),
            channels: u32::from_le_bytes([b[16], b[17], b[18], b[19]]),
        }
    }
}

/// The documented ranges of `XAUDIO2FX_REVERB_PARAMETERS` (Microsoft's
/// page and `xaudio2fx.h`'s `XAUDIO2FX_REVERB_MIN_*`/`MAX_*`), for the 2.9
/// layout (`v28` false: with SideDelay and DisableLateField) or 2.8's.
/// Windows takes a value out of range (native run r4's fixture
/// `reverb-set-range`: ReflectionsDelay 301 answered S_OK, D561), so each
/// field is clamped into its range (NaN to its minimum) before FAudio,
/// which sizes its delay lines by the maxima, sees it; only the size is
/// refused.
pub fn clamp_reverb(b: &mut [u8], v28: bool) -> Result<(), u32> {
    let want = if v28 { Kind::Reverb28 } else { Kind::Reverb }.param_size();
    if b.len() != want {
        return Err(XAUDIO2_E_INVALID_CALL);
    }
    // The byte fields from ReverbDelay on, with their maxima (minimum 0).
    let bytes: &[u8] = if v28 {
        &[85, 5, 30, 30, 30, 30, 15, 15, 12, 9, 8, 14]
    } else {
        // 2.9's RearDelay goes to XAUDIO2FX_REVERB_MAX_7POINT1_REAR_DELAY.
        &[85, 20, 5, 30, 30, 30, 30, 15, 15, 12, 9, 8, 14]
    };
    let clamp_f = |b: &mut [u8], o: usize, lo: f32, hi: f32| {
        let v = f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let v = if v.is_nan() { lo } else { v.clamp(lo, hi) };
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    };
    clamp_f(b, 0, 0.0, 100.0);
    let reflections = u32::from_le_bytes([b[4], b[5], b[6], b[7]]).min(300);
    b[4..8].copy_from_slice(&reflections.to_le_bytes());
    for (i, &max) in bytes.iter().enumerate() {
        b[8 + i] = b[8 + i].min(max);
    }
    let floats = 8 + bytes.len();
    for (k, (lo, hi)) in [
        (20.0, 20_000.0),
        (-100.0, 0.0),
        (-100.0, 0.0),
        (-100.0, 20.0),
        (-100.0, 20.0),
        (0.1, f32::MAX),
        (0.0, 100.0),
        (1.0, 100.0),
    ]
    .into_iter()
    .enumerate()
    {
        clamp_f(b, floats + 4 * k, lo, hi);
    }
    Ok(())
}

/// SetEffectParameters' block for `kind` (D560 item 5, D561): the exact
/// size (the caller merges a shorter block over the current parameters),
/// the reverbs' fields clamped into range, nothing settable on the meter.
pub fn set_params(kind: Kind, b: &mut [u8]) -> Result<(), u32> {
    match kind {
        Kind::VolumeMeter => Err(XAUDIO2_E_INVALID_CALL),
        Kind::Reverb => clamp_reverb(b, false),
        Kind::Reverb28 => clamp_reverb(b, true),
        k if b.len() == k.param_size() => Ok(()),
        _ => Err(XAUDIO2_E_INVALID_CALL),
    }
}

/// FXEcho's initial parameters from CreateFX's initialization data: it is
/// `FXECHO_INITDATA` (`MaxDelay`, a float), not the parameters, in
/// Microsoft's `xapofx.h`. Native run r4's fixture created FXEcho with a
/// 12-byte block whose first float was 0.25 and read Delay 0.25 back
/// (`echo-init-delay`, D561): the initial Delay is the default 500 ms
/// limited to MaxDelay, WetDryMix and Feedback the defaults (0.5 each;
/// both to check, as is a MaxDelay above 500). A block shorter than 4 bytes
/// is ignored (r1 `fx-create-echo-short-init` accepted 3 bytes).
pub fn echo_initial(init: Option<&[u8]>) -> [u8; 12] {
    let mut delay = 500.0f32;
    if let Some(b) = init.filter(|b| b.len() >= 4) {
        let max = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !max.is_nan() {
            delay = delay.min(max);
        }
    }
    let mut p = [0u8; 12];
    p[0..4].copy_from_slice(&0.5f32.to_le_bytes());
    p[4..8].copy_from_slice(&0.5f32.to_le_bytes());
    p[8..12].copy_from_slice(&delay.to_le_bytes());
    p
}

/// `XAUDIO2FX_REVERB_PARAMETERS`' DisableLateField (2.9), at its end.
pub const DISABLE_LATE_FIELD: usize = 53;
