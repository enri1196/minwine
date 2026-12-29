//! The media types that the decoder takes and gives.

use guest_common::com::{Com, Guid, IMFAttributes, IMFMediaType, received};
use mfcore::ids::*;
use mfcore::{bridge, hr, wma};

use crate::GuestPtr;
use crate::imports::MFCreateMediaType;

/// The input's type.
#[derive(Clone, Copy)]
pub struct Input {
    pub format: wma::Format,
    /// The codec's own data (`MF_MT_USER_DATA`), its first `extra_len` bytes.
    pub extra: [u8; wma::MAX_EXTRA],
    pub extra_len: usize,
}

/// The samples of the output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    Float,
    Pcm16,
}

impl Sample {
    /// In the order in which the output's types are listed.
    pub const ALL: [Sample; 2] = [Sample::Float, Sample::Pcm16];

    pub fn bytes(self) -> u32 {
        match self {
            Sample::Float => 4,
            Sample::Pcm16 => 2,
        }
    }

    pub fn wire(self) -> u64 {
        match self {
            Sample::Float => bridge::FLOAT,
            Sample::Pcm16 => bridge::PCM16,
        }
    }

    fn subtype(self) -> &'static Guid {
        match self {
            Sample::Float => &MFAUDIOFORMAT_FLOAT,
            Sample::Pcm16 => &MFAUDIOFORMAT_PCM,
        }
    }
}

/// The input's subtypes, in the order in which they are listed, with their
/// format tags.
pub const INPUTS: [(&Guid, u16); 2] =
    [(&MFAUDIOFORMAT_WMAUDIOV8, wma::WMAUDIO2), (&MFAUDIOFORMAT_WMAUDIOV9, wma::WMAUDIO3)];

/// The subtype of the audio type `t`.
fn subtype_of(t: GuestPtr<IMFAttributes>) -> Result<Guid, u32> {
    match (t.guid(&MF_MT_MAJOR_TYPE), t.guid(&MF_MT_SUBTYPE)) {
        (Some(MFMEDIATYPE_AUDIO), Some(subtype)) => Ok(subtype),
        _ => Err(hr::MF_E_INVALIDMEDIATYPE),
    }
}

impl Input {
    /// What the program's type `t` says, if the decoder takes it.
    pub fn read(t: GuestPtr<IMFMediaType>) -> Result<Input, u32> {
        let t = t.base();
        let subtype = subtype_of(t)?;
        let tag = INPUTS.iter().find(|(s, _)| **s == subtype).ok_or(hr::MF_E_INVALIDMEDIATYPE)?.1;
        let number = |key| t.uint32(key).ok_or(hr::MF_E_INVALIDMEDIATYPE);
        let format = wma::Format {
            tag,
            channels: number(&MF_MT_AUDIO_NUM_CHANNELS)?,
            rate: number(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?,
            bytes_per_second: number(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND)?,
            block_align: number(&MF_MT_AUDIO_BLOCK_ALIGNMENT)?,
            bits: t.uint32(&MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(16),
        };
        let mut extra = [0; wma::MAX_EXTRA];
        let extra_len = t.blob(&MF_MT_USER_DATA, &mut extra).ok_or(hr::MF_E_INVALIDMEDIATYPE)?;
        if wma::decodes(&format) { Ok(Input { format, extra, extra_len }) } else { Err(hr::MF_E_INVALIDMEDIATYPE) }
    }

    pub fn media_type(&self) -> Result<Com<IMFMediaType>, u32> {
        let subtype =
            if self.format.tag == wma::WMAUDIO3 { &MFAUDIOFORMAT_WMAUDIOV9 } else { &MFAUDIOFORMAT_WMAUDIOV8 };
        let made = audio(subtype)?;
        let t = made.ptr().base();
        let f = &self.format;
        t.put_uint32(&MF_MT_AUDIO_NUM_CHANNELS, f.channels);
        t.put_uint32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, f.rate);
        t.put_uint32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, f.bytes_per_second);
        t.put_uint32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, f.block_align);
        t.put_uint32(&MF_MT_AUDIO_BITS_PER_SAMPLE, f.bits);
        t.put_blob(&MF_MT_USER_DATA, &self.extra[..self.extra_len]);
        Ok(made)
    }

    /// The bytes of a frame of the output's.
    pub fn frame(&self, sample: Sample) -> u32 {
        self.format.channels * sample.bytes()
    }

    /// The output's type with samples of `sample`.
    pub fn output_type(&self, sample: Sample) -> Result<Com<IMFMediaType>, u32> {
        let made = audio(sample.subtype())?;
        let t = made.ptr().base();
        t.put_uint32(&MF_MT_AUDIO_NUM_CHANNELS, self.format.channels);
        t.put_uint32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, self.format.rate);
        t.put_uint32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, self.format.rate * self.frame(sample));
        t.put_uint32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, self.frame(sample));
        t.put_uint32(&MF_MT_AUDIO_BITS_PER_SAMPLE, sample.bytes() * 8);
        t.put_uint32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
        t.put_uint32(&MF_MT_AUDIO_PREFER_WAVEFORMATEX, 1);
        Ok(made)
    }

    /// The samples that the program's output type `t` asks for: the rate and
    /// the channels are the input's.
    pub fn output(&self, t: GuestPtr<IMFMediaType>) -> Result<Sample, u32> {
        let t = t.base();
        let subtype = subtype_of(t)?;
        let sample = Sample::ALL.into_iter().find(|s| *s.subtype() == subtype).ok_or(hr::MF_E_INVALIDMEDIATYPE)?;
        let same = |key, v| t.uint32(key).is_none_or(|given| given == v);
        let fits = same(&MF_MT_AUDIO_NUM_CHANNELS, self.format.channels)
            && same(&MF_MT_AUDIO_SAMPLES_PER_SECOND, self.format.rate)
            && same(&MF_MT_AUDIO_BITS_PER_SAMPLE, sample.bytes() * 8)
            && same(&MF_MT_AUDIO_BLOCK_ALIGNMENT, self.frame(sample));
        if fits { Ok(sample) } else { Err(hr::MF_E_INVALIDMEDIATYPE) }
    }
}

/// A new audio type of `subtype`.
pub fn audio(subtype: &Guid) -> Result<Com<IMFMediaType>, u32> {
    let made = received(MFCreateMediaType)?;
    made.ptr().base().put_guid(&MF_MT_MAJOR_TYPE, &MFMEDIATYPE_AUDIO);
    made.ptr().base().put_guid(&MF_MT_SUBTYPE, subtype);
    Ok(made)
}
