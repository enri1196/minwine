//! The wave formats of `mmreg.h` (D688 rules 5 and 6; the step 7 audit's
//! part 2 §J unit 6): `WAVEFORMATEX` and `WAVEFORMATEXTENSIBLE`, one
//! definition for the three audio crates that read and build them (wasapi,
//! winmm and xaudio2) and the guest DLLs over them. `mmreg.h` declares them
//! under `#pragma pack(1)`, so they are packed: a plain `#[repr(C)]` would
//! put `WAVEFORMATEX` at 20 bytes and every extensible field after it 2
//! bytes later. Fields are copied out by value, never borrowed.
//!
//! Each size and offset is a literal from `mmreg.h`, cross-checked against
//! the constants the audio crates used before (`WAVEFORMATEX_SIZE` 18 and
//! `EXTENSIBLE_SIZE` 40 in wasapi and xaudio2) and the byte offsets their
//! parsers and builders wrote by hand (named at each struct). Neither has a
//! hole.

use super::Guid;

crate::abi_struct! {
    #[layout(size = 18, no_padding, plain)]
    /// `WAVEFORMATEX` (`mmreg.h`, packed 1). Before: wasapi `format.rs`
    /// `parse` (tag 0, channels 2, rate 4, average bytes 8, bits 14,
    /// `cbSize` 16), winmm `wave.rs` `check_format` and `Format::bytes`
    /// (block align 12 too), xaudio2 `format.rs` `source` and `effect.rs`
    /// `format_answer`. A `PCMWAVEFORMAT` is its first 16 bytes.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaveFormatEx {
        /// `wFormatTag` (`WAVE_FORMAT_*`).
        pub format_tag: u16 = 0,
        /// `nChannels`.
        pub channels: u16 = 2,
        /// `nSamplesPerSec`.
        pub samples_per_sec: u32 = 4,
        /// `nAvgBytesPerSec`.
        pub avg_bytes_per_sec: u32 = 8,
        /// `nBlockAlign`.
        pub block_align: u16 = 12,
        /// `wBitsPerSample`.
        pub bits_per_sample: u16 = 14,
        /// `cbSize`: the bytes that follow (22 for an extensible format).
        pub cb_size: u16 = 16,
    }
}

crate::abi_struct! {
    #[layout(size = 40, no_padding, plain)]
    /// `WAVEFORMATEXTENSIBLE` (`mmreg.h`, packed 1). Before: wasapi
    /// `format.rs` `parse` and `Wave::extensible` (valid bits 18, mask 20,
    /// subformat 24), winmm `wave.rs`, xaudio2 `format.rs` and `effect.rs`,
    /// and guest xaudio2_9 `engine.rs` `float_format`.
    #[repr(C, packed)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaveFormatExtensible {
        /// `Format`, its `cbSize` at least 22.
        pub format: WaveFormatEx = 0,
        /// `Samples`, a union of `wValidBitsPerSample`, `wSamplesPerBlock`
        /// and `wReserved`: every user reads the valid bits.
        pub valid_bits_per_sample: u16 = 18,
        /// `dwChannelMask` (`SPEAKER_*`).
        pub channel_mask: u32 = 20,
        /// `SubFormat` (`KSDATAFORMAT_SUBTYPE_*`).
        pub sub_format: Guid = 24,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::Plain;

    #[test]
    fn an_extensible_format_has_mmregs_bytes() {
        // Every field distinct, laid out by hand as wasapi's `extensible`
        // wrote it before.
        let x = WaveFormatExtensible {
            format: WaveFormatEx {
                format_tag: 0xFFFE,
                channels: 6,
                samples_per_sec: 48_000,
                avg_bytes_per_sec: 1_152_000,
                block_align: 24,
                bits_per_sample: 32,
                cb_size: 22,
            },
            valid_bits_per_sample: 24,
            channel_mask: 0x3F,
            sub_format: Guid { data1: 1, data2: 0, data3: 0x10, data4: [0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71] },
        };
        let mut b = [0xCCu8; 42];
        x.write_to(&mut b);
        let mut want = [0u8; 40];
        want[0..2].copy_from_slice(&0xFFFEu16.to_le_bytes());
        want[2..4].copy_from_slice(&6u16.to_le_bytes());
        want[4..8].copy_from_slice(&48_000u32.to_le_bytes());
        want[8..12].copy_from_slice(&1_152_000u32.to_le_bytes());
        want[12..14].copy_from_slice(&24u16.to_le_bytes());
        want[14..16].copy_from_slice(&32u16.to_le_bytes());
        want[16..18].copy_from_slice(&22u16.to_le_bytes());
        want[18..20].copy_from_slice(&24u16.to_le_bytes());
        want[20..24].copy_from_slice(&0x3Fu32.to_le_bytes());
        want[24..40].copy_from_slice(&[1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
        assert_eq!(b[..40], want);
        assert_eq!(b[40..], [0xCC, 0xCC], "nothing past 40");
        assert_eq!(WaveFormatExtensible::read_from(&b), Some(x));
        assert_eq!(WaveFormatEx::read_from(&b), Some(x.format), "the fixed part leads");
        assert_eq!(WaveFormatExtensible::read_from(&b[..39]), None);
        assert_eq!(WaveFormatEx::read_from(&b[..17]), None);
    }
}
