//! Guest stream formats (M9 Task 31, D468): the accepted set, the channel
//! mask as each channel's position, and the sample work the
//! copy does in safe code (24-bit widening and narrowing, per-channel
//! factors, silence).
//!
//! **The format.** The guest DLL normalises WAVEFORMATEX or
//! WAVEFORMATEXTENSIBLE into a [`WaveFormat`]: PCM or IEEE float, the
//! container size (`wBitsPerSample`), the valid bits
//! (`Samples.wValidBitsPerSample`, equal to the container for a plain
//! WAVEFORMATEX), the channels, the rate and the channel mask
//! (`dwChannelMask`, only for EXTENSIBLE). [`check`] accepts exactly D468's
//! set and answers a [`Layout`] or the reason it refused, a [`FormatError`].
//! It never picks a "closest" format.
//!
//! | tag | container | valid | the stream has |
//! |---|---|---|---|
//! | PCM | 8 | 8 | U8 (unsigned, as Windows' 8-bit PCM) |
//! | PCM | 16 | 16 | S16 |
//! | PCM | 24 | 24 | S32: the copy widens each packed sample, left-justified |
//! | PCM | 32 | 24 or 32 | S32 as it is: Microsoft defines the valid bits as the high ones |
//! | float | 32 | 32 | F32 |
//!
//! 1 to 8 channels, 1000 to 384000 Hz.
//!
//! **Channel masks.** Windows lays a stream's channels out in the order of
//! the mask's set bits, lowest first; when the mask has more bits than there
//! are channels, the extra (highest) bits are ignored (Microsoft's
//! WAVEFORMATEXTENSIBLE documentation). A channel with no bit has no
//! speaker, so a mask with fewer bits than channels is refused. One layout
//! per channel count is accepted (D468; the set SDL had, kept by D1420):
//!
//! | channels | speakers |
//! |---|---|
//! | 1 | FC (mono) |
//! | 2 | FL FR |
//! | 3 | FL FR LFE |
//! | 4 | FL FR BL BR |
//! | 5 | FL FR LFE BL BR |
//! | 6 | FL FR FC LFE BL BR (either of the last two can be SL or SR) |
//! | 7 | FL FR FC LFE BC SL SR |
//! | 8 | FL FR FC LFE BL BR SL SR |
//!
//! Each channel's position goes to PipeWire as the mask names it, so the
//! channels stay in the guest's order and PipeWire routes them. A speaker the
//! layout lacks (a front-left-of-centre, any top speaker, a side speaker in
//! quad, ...) is refused, so no channel is silently dropped (D468). A mask of
//! 0 (`KSAUDIO_SPEAKER_DIRECTOUT`: no speaker positions) and no mask at all
//! both take the table's order for the channel count.

use std::fmt;

use sys::audio::{Position, SampleFormat, StreamSpec};

/// The lowest rate a stream takes (D468).
pub const MIN_RATE: u32 = 1000;
/// The highest rate a stream takes (D468).
pub const MAX_RATE: u32 = 384_000;
/// The most channels a stream takes: 7.1 (D468).
pub const MAX_CHANNELS: u16 = 8;

/// Windows' speaker bits (`ksmedia.h`, `SPEAKER_*`).
pub mod speaker {
    pub const FRONT_LEFT: u32 = 0x1;
    pub const FRONT_RIGHT: u32 = 0x2;
    pub const FRONT_CENTER: u32 = 0x4;
    pub const LOW_FREQUENCY: u32 = 0x8;
    pub const BACK_LEFT: u32 = 0x10;
    pub const BACK_RIGHT: u32 = 0x20;
    pub const FRONT_LEFT_OF_CENTER: u32 = 0x40;
    pub const FRONT_RIGHT_OF_CENTER: u32 = 0x80;
    pub const BACK_CENTER: u32 = 0x100;
    pub const SIDE_LEFT: u32 = 0x200;
    pub const SIDE_RIGHT: u32 = 0x400;
    pub const TOP_CENTER: u32 = 0x800;
}

use speaker::*;

/// The layout per channel count: each place's speaker bits (6 channels: the
/// last two are of the back or the side pair).
const LAYOUTS: [&[u32]; MAX_CHANNELS as usize] = [
    &[FRONT_CENTER],
    &[FRONT_LEFT, FRONT_RIGHT],
    &[FRONT_LEFT, FRONT_RIGHT, LOW_FREQUENCY],
    &[FRONT_LEFT, FRONT_RIGHT, BACK_LEFT, BACK_RIGHT],
    &[FRONT_LEFT, FRONT_RIGHT, LOW_FREQUENCY, BACK_LEFT, BACK_RIGHT],
    &[FRONT_LEFT, FRONT_RIGHT, FRONT_CENTER, LOW_FREQUENCY, BACK_LEFT | SIDE_LEFT, BACK_RIGHT | SIDE_RIGHT],
    &[FRONT_LEFT, FRONT_RIGHT, FRONT_CENTER, LOW_FREQUENCY, BACK_CENTER, SIDE_LEFT, SIDE_RIGHT],
    &[FRONT_LEFT, FRONT_RIGHT, FRONT_CENTER, LOW_FREQUENCY, BACK_LEFT, BACK_RIGHT, SIDE_LEFT, SIDE_RIGHT],
];

/// The sample encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormatTag {
    /// Integer PCM (`WAVE_FORMAT_PCM`, or the EXTENSIBLE PCM subformat).
    Pcm,
    /// IEEE float (`WAVE_FORMAT_IEEE_FLOAT`, or its EXTENSIBLE subformat).
    Float,
}

/// A guest format as the guest DLL normalised it (D468).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WaveFormat {
    pub tag: FormatTag,
    /// The container size, `wBitsPerSample`.
    pub bits_per_sample: u16,
    /// `wValidBitsPerSample`; equal to the container for WAVEFORMATEX.
    pub valid_bits: u16,
    pub channels: u16,
    /// Frames per second.
    pub rate: u32,
    /// `dwChannelMask` of WAVEFORMATEXTENSIBLE; `None` without one.
    pub channel_mask: Option<u32>,
}

/// Why [`check`] refused a format. It never names a replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatError {
    /// Not one of D468's encodings.
    Encoding {
        tag: FormatTag,
        bits_per_sample: u16,
        valid_bits: u16,
    },
    Channels(u16),
    Rate(u32),
    /// The mask names fewer speakers than there are channels: a channel
    /// would have no speaker.
    MaskTooFew {
        channels: u16,
        mask: u32,
    },
    /// The layout for this channel count has no place for `speaker`.
    Speaker {
        channels: u16,
        speaker: u32,
    },
    /// Two of the mask's speakers take one place in the layout (6
    /// channels with both the back and the side pair, say).
    SamePlace {
        channels: u16,
        speaker: u32,
    },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Encoding { tag, bits_per_sample, valid_bits } => write!(
                f,
                "{tag:?} with {valid_bits} valid bits in {bits_per_sample}: not 8-bit unsigned, 16-bit, 24-bit, \
                 32-bit with 24 or 32 valid bits, or 32-bit float"
            ),
            Self::Channels(n) => write!(f, "{n} channels: 1 to {MAX_CHANNELS}"),
            Self::Rate(r) => write!(f, "{r} Hz: {MIN_RATE} to {MAX_RATE}"),
            Self::MaskTooFew { channels, mask } => {
                write!(f, "channel mask {mask:#x} names fewer speakers than {channels} channels")
            }
            Self::Speaker { channels, speaker } => {
                write!(f, "speaker {speaker:#x} has no place in the {channels}-channel layout")
            }
            Self::SamePlace { channels, speaker } => {
                write!(f, "speaker {speaker:#x} shares its place in the {channels}-channel layout")
            }
        }
    }
}

impl std::error::Error for FormatError {}

/// A format [`check`] accepted: the stream's side and what the copy does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub format: WaveFormat,
    /// The stream's side.
    pub spec: StreamSpec,
    /// Bytes per frame in the guest's memory.
    pub guest_frame_bytes: u32,
    /// Bytes per frame as the stream queues them ([`Layout::spec`]'s).
    pub stream_frame_bytes: u32,
    /// 24-bit packed samples: widened to S32 on playback, narrowed back on
    /// capture.
    pub packed24: bool,
    /// Each channel's position; those past the channels are unused.
    positions: [Position; MAX_CHANNELS as usize],
}

impl Layout {
    /// Each channel's position, in the guest's order.
    pub fn positions(&self) -> &[Position] {
        &self.positions[..self.spec.channels as usize]
    }
}

/// Check `format` against D468's set: its [`Layout`], or why not.
pub fn check(format: &WaveFormat) -> Result<Layout, FormatError> {
    let sample = match (format.tag, format.bits_per_sample, format.valid_bits) {
        (FormatTag::Pcm, 8, 8) => SampleFormat::U8,
        (FormatTag::Pcm, 16, 16) => SampleFormat::S16,
        (FormatTag::Pcm, 24, 24) | (FormatTag::Pcm, 32, 24 | 32) => SampleFormat::S32,
        (FormatTag::Float, 32, 32) => SampleFormat::F32,
        (tag, bits_per_sample, valid_bits) => return Err(FormatError::Encoding { tag, bits_per_sample, valid_bits }),
    };
    if !(1..=MAX_CHANNELS).contains(&format.channels) {
        return Err(FormatError::Channels(format.channels));
    }
    if !(MIN_RATE..=MAX_RATE).contains(&format.rate) {
        return Err(FormatError::Rate(format.rate));
    }
    let channels = format.channels;
    let positions = positions(channels, format.channel_mask.unwrap_or(0))?;
    let spec = StreamSpec { format: sample, channels: u32::from(channels), freq: format.rate };
    let packed24 = format.bits_per_sample == 24;
    Ok(Layout {
        format: *format,
        spec,
        guest_frame_bytes: u32::from(format.bits_per_sample / 8) * u32::from(channels),
        stream_frame_bytes: spec.frame_bytes(),
        packed24,
        positions,
    })
}

/// A speaker of [`LAYOUTS`] as a position.
fn position(speaker: u32) -> Position {
    match speaker {
        FRONT_LEFT => Position::FrontLeft,
        FRONT_RIGHT => Position::FrontRight,
        FRONT_CENTER => Position::FrontCenter,
        LOW_FREQUENCY => Position::LowFrequency,
        BACK_LEFT => Position::BackLeft,
        BACK_RIGHT => Position::BackRight,
        BACK_CENTER => Position::BackCenter,
        SIDE_LEFT => Position::SideLeft,
        SIDE_RIGHT => Position::SideRight,
        _ => unreachable!("not in LAYOUTS"),
    }
}

/// Each channel's position by `mask`, or in the layout's order without one.
fn positions(channels: u16, mask: u32) -> Result<[Position; MAX_CHANNELS as usize], FormatError> {
    let layout = LAYOUTS[usize::from(channels) - 1];
    let mut out = [Position::Mono; MAX_CHANNELS as usize];
    if mask == 0 {
        if channels > 1 {
            for (slot, place) in out.iter_mut().zip(layout) {
                *slot = position(place.isolate_lowest_one());
            }
        }
        return Ok(out);
    }
    let mut used = 0u32;
    let mut bits = mask;
    for slot in out.iter_mut().take(usize::from(channels)) {
        if bits == 0 {
            return Err(FormatError::MaskTooFew { channels, mask });
        }
        let speaker = bits.isolate_lowest_one();
        bits &= bits - 1;
        let Some(p) = layout.iter().position(|&s| s & speaker != 0) else {
            return Err(FormatError::Speaker { channels, speaker });
        };
        if used & (1 << p) != 0 {
            return Err(FormatError::SamePlace { channels, speaker });
        }
        used |= 1 << p;
        if channels > 1 {
            *slot = position(speaker);
        }
    }
    Ok(out)
}

/// Widen `samples` 24-bit packed samples at the start of `buf` to 32-bit,
/// left-justified (the low byte 0), in place: `buf` holds at least
/// `4 * samples` bytes.
pub(crate) fn widen24(buf: &mut [u8], samples: usize) {
    for k in (0..samples).rev() {
        let [b0, b1, b2] = [buf[3 * k], buf[3 * k + 1], buf[3 * k + 2]];
        buf[4 * k..4 * k + 4].copy_from_slice(&[0, b0, b1, b2]);
    }
}

/// Narrow `samples` 32-bit samples at the start of `buf` to 24-bit packed,
/// keeping the high three bytes, in place.
pub(crate) fn narrow24(buf: &mut [u8], samples: usize) {
    for k in 0..samples {
        buf.copy_within(4 * k + 1..4 * k + 4, 3 * k);
    }
}

/// Scale each channel of the interleaved `format` samples in `buf` by its
/// factor (`factors` has one per channel), saturating integers.
pub(crate) fn apply_factors(buf: &mut [u8], format: SampleFormat, factors: &[f32]) {
    let width = format.bytes() as usize;
    let frame = width * factors.len();
    for f in buf.chunks_exact_mut(frame) {
        for (s, &k) in f.chunks_exact_mut(width).zip(factors) {
            format.scale(s, k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(bits: u16, valid: u16) -> WaveFormat {
        WaveFormat {
            tag: FormatTag::Pcm,
            bits_per_sample: bits,
            valid_bits: valid,
            channels: 2,
            rate: 48000,
            channel_mask: None,
        }
    }

    #[test]
    fn exactly_d468_s_encodings_are_accepted() {
        let ok = |f: WaveFormat| check(&f).unwrap();
        let l = ok(pcm(8, 8));
        assert_eq!(
            (l.spec.format, l.guest_frame_bytes, l.stream_frame_bytes, l.packed24),
            (SampleFormat::U8, 2, 2, false)
        );
        assert_eq!(ok(pcm(16, 16)).spec.format, SampleFormat::S16);
        let l = ok(pcm(24, 24));
        assert_eq!(
            (l.spec.format, l.guest_frame_bytes, l.stream_frame_bytes, l.packed24),
            (SampleFormat::S32, 6, 8, true)
        );
        let l = ok(pcm(32, 24));
        assert_eq!((l.spec.format, l.guest_frame_bytes, l.packed24), (SampleFormat::S32, 8, false), "24 in 32 as S32");
        assert_eq!(ok(pcm(32, 32)).spec.format, SampleFormat::S32);
        let float = WaveFormat { tag: FormatTag::Float, ..pcm(32, 32) };
        assert_eq!(ok(float).spec, StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 });
        for (tag, bits, valid) in [
            (FormatTag::Pcm, 24, 20),
            (FormatTag::Pcm, 32, 20),
            (FormatTag::Pcm, 16, 12),
            (FormatTag::Pcm, 8, 16),
            (FormatTag::Pcm, 12, 12),
            (FormatTag::Pcm, 64, 64),
            (FormatTag::Float, 64, 64),
            (FormatTag::Float, 16, 16),
            (FormatTag::Float, 32, 24),
        ] {
            let f = WaveFormat { tag, ..pcm(bits, valid) };
            assert_eq!(
                check(&f),
                Err(FormatError::Encoding { tag, bits_per_sample: bits, valid_bits: valid }),
                "{tag:?} {bits}/{valid}"
            );
        }
    }

    #[test]
    fn channels_and_rates_have_bounds() {
        for c in 1..=8 {
            assert!(check(&WaveFormat { channels: c, ..pcm(16, 16) }).is_ok());
        }
        assert_eq!(check(&WaveFormat { channels: 0, ..pcm(16, 16) }), Err(FormatError::Channels(0)));
        assert_eq!(check(&WaveFormat { channels: 9, ..pcm(16, 16) }), Err(FormatError::Channels(9)));
        assert!(check(&WaveFormat { rate: 1000, ..pcm(16, 16) }).is_ok());
        assert!(check(&WaveFormat { rate: 384_000, ..pcm(16, 16) }).is_ok());
        assert_eq!(check(&WaveFormat { rate: 999, ..pcm(16, 16) }), Err(FormatError::Rate(999)));
        assert_eq!(check(&WaveFormat { rate: 384_001, ..pcm(16, 16) }), Err(FormatError::Rate(384_001)));
        let e = check(&WaveFormat { rate: 0, ..pcm(16, 16) }).unwrap_err();
        assert!(e.to_string().contains("1000 to 384000"), "{e}");
    }

    fn masked(channels: u16, mask: u32) -> Result<Layout, FormatError> {
        check(&WaveFormat { channels, channel_mask: Some(mask), ..pcm(16, 16) })
    }

    #[test]
    fn a_mask_positions_each_channel() {
        use Position::*;
        let at = |channels, mask| masked(channels, mask).unwrap().positions().to_vec();
        let front = [FrontLeft, FrontRight, FrontCenter, LowFrequency];
        // ksmedia.h's KSAUDIO_SPEAKER_MONO, STEREO, QUAD, 5POINT1 (back),
        // 5POINT1_SURROUND (side) and 7POINT1_SURROUND.
        assert_eq!(at(1, 0x4), [Mono]);
        assert_eq!(at(2, 0x3), front[..2]);
        assert_eq!(at(4, 0x33), [FrontLeft, FrontRight, BackLeft, BackRight]);
        assert_eq!(at(6, 0x3F), [&front[..], &[BackLeft, BackRight]].concat());
        assert_eq!(at(6, 0x60F), [&front[..], &[SideLeft, SideRight]].concat());
        assert_eq!(at(8, 0x63F), [&front[..], &[BackLeft, BackRight, SideLeft, SideRight]].concat());
        // 2.1, 4.1 and 6.1.
        assert_eq!(at(3, 0xB), [FrontLeft, FrontRight, LowFrequency]);
        assert_eq!(at(5, 0x3B), [FrontLeft, FrontRight, LowFrequency, BackLeft, BackRight]);
        assert_eq!(at(7, 0x70F), [&front[..], &[BackCenter, SideLeft, SideRight]].concat());
        // 5.1 with the pairs mixed keeps the guest's order: BL SR, BR SL.
        assert_eq!(at(6, 0x41F), [&front[..], &[BackLeft, SideRight]].concat());
        assert_eq!(at(6, 0x22F), [&front[..], &[BackRight, SideLeft]].concat());
        // More bits than channels: the highest are ignored, as Windows does.
        assert_eq!(at(2, 0x3F), front[..2]);
    }

    #[test]
    fn without_a_mask_the_layout_s_order_holds() {
        for channels in 1..=8u16 {
            let l = check(&WaveFormat { channels, ..pcm(16, 16) }).unwrap();
            let mask = LAYOUTS[usize::from(channels) - 1].iter().fold(0, |m, s| m | s.isolate_lowest_one());
            assert_eq!(l.positions(), masked(channels, mask).unwrap().positions(), "{channels}");
            assert_eq!(l.positions(), masked(channels, 0).unwrap().positions(), "DIRECTOUT, {channels}");
        }
    }

    #[test]
    fn speakers_the_layouts_lack_are_refused() {
        let fl = FRONT_LEFT;
        // Mono as front-left: mono is the front centre.
        assert_eq!(masked(1, fl), Err(FormatError::Speaker { channels: 1, speaker: fl }));
        // KSAUDIO_SPEAKER_SURROUND (FL FR FC BC) in 4 channels.
        assert_eq!(masked(4, 0x107), Err(FormatError::Speaker { channels: 4, speaker: FRONT_CENTER }));
        // The old 7.1 with the front-of-centre pair.
        assert_eq!(masked(8, 0xFF), Err(FormatError::Speaker { channels: 8, speaker: FRONT_LEFT_OF_CENTER }));
        // Stereo with a top speaker, 3 channels as FL FR FC.
        assert_eq!(masked(2, fl | TOP_CENTER), Err(FormatError::Speaker { channels: 2, speaker: TOP_CENTER }));
        assert_eq!(masked(3, 0x7), Err(FormatError::Speaker { channels: 3, speaker: FRONT_CENTER }));
        // SPEAKER_ALL and reserved bits are no speaker here.
        assert!(matches!(masked(1, 0x8000_0000), Err(FormatError::Speaker { .. })));
        // Fewer speakers than channels: a channel without a speaker.
        assert_eq!(masked(6, 0x3), Err(FormatError::MaskTooFew { channels: 6, mask: 0x3 }));
        // The back and the side pair at once in 6 channels.
        let both = FRONT_LEFT | FRONT_RIGHT | BACK_LEFT | BACK_RIGHT | SIDE_LEFT | SIDE_RIGHT;
        assert_eq!(masked(6, both), Err(FormatError::SamePlace { channels: 6, speaker: SIDE_LEFT }));
        let e = masked(4, 0x107).unwrap_err().to_string();
        assert!(e.contains("0x4") && e.contains("4-channel"), "{e}");
    }

    #[test]
    fn widening_and_narrowing_24_bit_samples() {
        // Two samples: 0x123456 and -2 (0xFFFFFE), little-endian packed.
        let mut buf = [0x56, 0x34, 0x12, 0xFE, 0xFF, 0xFF, 0xAA, 0xAA];
        widen24(&mut buf, 2);
        assert_eq!(i32::from_le_bytes(buf[..4].try_into().unwrap()), 0x1234_5600, "left-justified");
        assert_eq!(i32::from_le_bytes(buf[4..].try_into().unwrap()), -2 << 8);
        narrow24(&mut buf, 2);
        assert_eq!(&buf[..6], &[0x56, 0x34, 0x12, 0xFE, 0xFF, 0xFF]);
    }

    #[test]
    fn factors_scale_each_channel_and_saturate() {
        let mut s16: Vec<u8> = [1000i16, -1000, 30000, -30000].iter().flat_map(|v| v.to_le_bytes()).collect();
        apply_factors(&mut s16, SampleFormat::S16, &[0.5, 2.0]);
        let got: Vec<i16> = s16.as_chunks::<2>().0.iter().map(|&b| i16::from_le_bytes(b)).collect();
        assert_eq!(got, [500, -2000, 15000, -32768]);
        let mut u8s = [0xFFu8, 0x00, 0x80, 0x80];
        apply_factors(&mut u8s, SampleFormat::U8, &[0.0, 0.5]);
        assert_eq!(u8s, [0x80, 0x40, 0x80, 0x80], "unsigned around 0x80");
        let mut s32: Vec<u8> = [i32::MAX, 100].iter().flat_map(|v| v.to_le_bytes()).collect();
        apply_factors(&mut s32, SampleFormat::S32, &[2.0, 0.25]);
        assert_eq!(i32::from_le_bytes(s32[..4].try_into().unwrap()), i32::MAX);
        assert_eq!(i32::from_le_bytes(s32[4..].try_into().unwrap()), 25);
        let mut f: Vec<u8> = [0.5f32, 0.5].iter().flat_map(|v| v.to_le_bytes()).collect();
        apply_factors(&mut f, SampleFormat::F32, &[1.0, 0.0]);
        assert_eq!(f32::from_le_bytes(f[..4].try_into().unwrap()), 0.5);
        assert_eq!(f32::from_le_bytes(f[4..].try_into().unwrap()), 0.0);
    }
}
