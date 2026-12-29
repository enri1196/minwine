//! Host tests: r1's answers (D554) as this crate gives them.

use nt_types::abi::{
    FilterParameters, PerformanceData, Plain, SendDescriptor, VoiceDetails, VoiceSends, VoiceState, Xaudio2Buffer,
};

use crate::buffer::{self, Packets, Shape};
use crate::flags::*;
use crate::format::{self, Encoding};
use crate::guid;
use crate::hr::*;
use crate::mix;
use crate::slots;
use crate::table::{MAX_SLOTS, Table};
use crate::voice;

fn pcm(tag: u16, ch: u16, rate: u32, bits: u16) -> [u8; 40] {
    let mut b = [0u8; 40];
    let align = ch * bits / 8;
    b[0..2].copy_from_slice(&tag.to_le_bytes());
    b[2..4].copy_from_slice(&ch.to_le_bytes());
    b[4..8].copy_from_slice(&rate.to_le_bytes());
    b[8..12].copy_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b[12..14].copy_from_slice(&align.to_le_bytes());
    b[14..16].copy_from_slice(&bits.to_le_bytes());
    b
}

fn ext(sub: u16, ch: u16, rate: u32, bits: u16, valid: u16, mask: u32) -> [u8; 40] {
    let mut b = pcm(format::WAVE_FORMAT_EXTENSIBLE, ch, rate, bits);
    b[16..18].copy_from_slice(&22u16.to_le_bytes());
    b[18..20].copy_from_slice(&valid.to_le_bytes());
    b[20..24].copy_from_slice(&mask.to_le_bytes());
    b[24..40].copy_from_slice(&guid::subtype(sub));
    b
}

fn ok(b: &[u8]) -> bool {
    format::source(b).is_ok()
}

#[test]
fn r1_source_formats() {
    // Accepted (D554 item 7).
    assert!(ok(&pcm(1, 1, 44100, 8)));
    for bits in [16, 24, 32] {
        assert!(ok(&pcm(1, 2, 48000, bits)), "pcm{bits}");
    }
    assert!(ok(&pcm(3, 2, 48000, 32)));
    assert!(ok(&pcm(1, 64, 48000, 16)));
    assert!(ok(&pcm(1, 1, 1000, 16)) && ok(&pcm(1, 1, 200_000, 16)));
    assert!(ok(&ext(1, 2, 48000, 16, 16, 3)));
    assert!(ok(&ext(3, 2, 48000, 32, 32, 3)));
    assert!(ok(&ext(1, 2, 48000, 32, 24, 3)));
    assert!(ok(&ext(1, 2, 48000, 24, 24, 3)));
    assert!(ok(&ext(1, 2, 48000, 16, 16, 0)), "mask 0");
    assert!(ok(&ext(1, 6, 48000, 16, 16, 0x3F)), "5.1");
    // Refused.
    for bad in [
        pcm(1, 1, 48000, 12),
        pcm(3, 2, 48000, 64),
        pcm(3, 1, 48000, 16),
        pcm(1, 0, 48000, 16),
        pcm(1, 65, 48000, 16),
        pcm(1, 1, 999, 16),
        pcm(1, 1, 200_001, 16),
        pcm(0xFFFF, 1, 48000, 16),
        pcm(0, 1, 48000, 16),
        pcm(2, 1, 22050, 4),
        pcm(0x166, 2, 48000, 16),
        ext(1, 2, 48000, 16, 16, 0x4),
        ext(2, 1, 22050, 4, 4, 0x4),
    ] {
        assert_eq!(format::source(&bad), Err(format::Refused), "{bad:?}");
    }
    let mut a = pcm(1, 2, 48000, 16);
    a[12] = 3;
    assert!(!ok(&a), "bad align");
    let mut a = pcm(1, 2, 48000, 16);
    a[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert!(!ok(&a), "bad avg");
    let mut e = ext(1, 2, 48000, 16, 16, 3);
    e[16] = 10;
    assert!(!ok(&e), "cbSize 10");
    let mut u = ext(1, 2, 48000, 16, 16, 3);
    u[24] = 0x99;
    assert!(!ok(&u), "unknown subformat");
    assert!(!ok(&[0u8; 10]), "short");
}

#[test]
fn formats_give_faudio_normalised_bytes() {
    let mut p = pcm(1, 1, 48000, 16);
    p[16] = 0xCC;
    let s = format::source(&p[..18]).unwrap();
    assert_eq!((s.encoding, s.channels, s.rate, s.bits, s.block_align), (Encoding::Pcm, 1, 48000, 16, 2));
    assert_eq!(s.bytes().len(), 18);
    assert_eq!(&s.bytes()[16..18], &[0, 0], "cbSize 0");
    let e = format::source(&ext(3, 2, 48000, 32, 32, 3)).unwrap();
    assert_eq!((e.encoding, e.bytes().len()), (Encoding::Float, 40));
    let mut head = [0u8; 18];
    head.copy_from_slice(&ext(1, 2, 48000, 16, 16, 3)[..18]);
    assert_eq!(format::size_to_read(&head), 40);
    head.copy_from_slice(&pcm(1, 2, 48000, 16)[..18]);
    assert_eq!(format::size_to_read(&head), 18);
}

/// Every byte FAudio is given for a plain and an extensible format, and
/// every byte of an effect's nearest float format, against the bytes
/// `pcm` and `ext` lay out by hand.
#[test]
fn format_bytes_are_mmregs_layout() {
    let mut p = pcm(format::WAVE_FORMAT_PCM, 2, 44100, 16);
    p[16..18].copy_from_slice(&0x1234u16.to_le_bytes());
    let mut want = [0u8; 18];
    want[..16].copy_from_slice(&p[..16]);
    assert_eq!(format::source(&p[..18]).unwrap().bytes(), &want[..], "cbSize made 0");
    let mut e = ext(format::WAVE_FORMAT_PCM, 6, 48000, 24, 24, 0x3F);
    e[16..18].copy_from_slice(&30u16.to_le_bytes());
    let want = ext(format::WAVE_FORMAT_PCM, 6, 48000, 24, 24, 0x3F);
    assert_eq!(format::source(&e).unwrap().bytes(), &want[..], "cbSize made 22");

    use crate::effect::{self, FormatAnswer, Kind};
    let i16 = pcm(format::WAVE_FORMAT_PCM, 6, 44100, 16);
    let want = pcm(format::WAVE_FORMAT_IEEE_FLOAT, 6, 44100, 32);
    assert_eq!(
        effect::format_answer(Kind::VolumeMeter, &i16[..18]),
        FormatAnswer::Unsupported(want[..18].try_into().unwrap())
    );
}

fn buf(bytes: u32, pb: u32, pl: u32, lb: u32, ll: u32, lc: u32) -> Xaudio2Buffer {
    Xaudio2Buffer {
        audio_bytes: bytes,
        audio_data: 0x1000,
        play_begin: pb,
        play_length: pl,
        loop_begin: lb,
        loop_length: ll,
        loop_count: lc,
        ..Xaudio2Buffer::default()
    }
}

/// 16-bit mono PCM, MS-ADPCM of 512 frames, and stereo xWMA.
const PCM: Shape = Shape { block_align: 2, samples_per_block: 1, decoded_frame: None };
const ADPCM: Shape = Shape { block_align: 262, samples_per_block: 512, decoded_frame: None };
const WMA: Shape = Shape { block_align: 744, samples_per_block: 1, decoded_frame: Some(4) };

#[test]
fn r1_buffer_regions() {
    let ok = |b: Xaudio2Buffer| buffer::check(&b, &PCM, 0, None).is_ok();
    // r1 `buf-*` on a 960-byte buffer of 480 frames (D554 item 8).
    let cases = [
        ((0, 0, 0, 0, 0), true),
        ((10, 0, 0, 0, 0), true),
        ((0, 480, 0, 0, 0), true),
        ((0, 481, 0, 0, 0), false),
        ((470, 10, 0, 0, 0), true),
        ((470, 20, 0, 0, 0), false),
        ((480, 0, 0, 0, 0), false),
        ((480, 1, 0, 0, 0), false),
        ((0, 0, 10, 0, 0), false),
        ((0, 0, 0, 10, 0), false),
        ((0, 0, 0, 0, 1), true),
        ((0, 0, 10, 100, 1), true),
        ((0, 0, 400, 100, 1), false),
        ((0, 0, 0, 0, 254), true),
        ((0, 0, 0, 0, 255), true),
        ((0, 0, 0, 0, 256), false),
        ((100, 200, 50, 100, 1), true),
        ((100, 200, 150, 200, 1), false),
        ((100, 200, 0, 100, 1), false),
    ];
    for ((pb, pl, lb, ll, lc), want) in cases {
        assert_eq!(ok(buf(960, pb, pl, lb, ll, lc)), want, "{pb} {pl} {lb} {ll} {lc}");
    }
    assert!(!ok(buf(0, 0, 0, 0, 0, 0)), "bytes 0");
    assert!(!ok(buf(3, 0, 0, 0, 0, 0)), "odd");
    assert!(!ok(buf(0x8000_0002, 0, 0, 0, 0, 0)), "over max");
    assert!(!ok(Xaudio2Buffer { audio_data: 0, ..buf(960, 0, 0, 0, 0, 0) }), "null data");
    assert!(!ok(Xaudio2Buffer { flags: 1, ..buf(960, 0, 0, 0, 0, 0) }), "flag 1");
    assert!(ok(Xaudio2Buffer { flags: XAUDIO2_END_OF_STREAM, ..buf(960, 0, 0, 0, 0, 0) }));
    assert_eq!(
        buffer::check(&buf(960, 0, 0, 0, 0, 0), &PCM, 0, Some(Packets { count: 1, decoded: 960 })),
        Err(XAUDIO2_E_INVALID_CALL),
        "wma"
    );
    assert!(buffer::check(&buf(960, 0, 0, 0, 0, 0), &PCM, 63, None).is_ok());
    assert_eq!(buffer::check(&buf(960, 0, 0, 0, 0, 0), &PCM, 64, None), Err(XAUDIO2_E_INVALID_CALL), "65th");
}

#[test]
fn r1_creation_checks() {
    for (f, want) in [(0, true), (1, true), (0x8000, true), (0x1_0000, false), (2, false), (0x8000_0000, false)] {
        assert_eq!(voice::create_flags(f).is_ok(), want, "{f:#x}");
    }
    assert_eq!(voice::master_args(0, 0, 0, 6), Ok((0, 0)));
    assert_eq!(voice::master_args(0, 0, XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT, 6), Ok((0, 0)));
    assert_eq!(voice::master_args(0, 0, 1, 6), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(voice::master_args(64, 48000, 0, 6), Ok((64, 48000)));
    assert_eq!(voice::master_args(65, 48000, 0, 6), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(voice::master_args(2, 999, 0, 6), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(voice::master_args(2, 44101, 0, 6), Ok((2, 44100)));
    assert_eq!(voice::master_args(2, 22050, 0, 6), Ok((2, 22100)));
    assert_eq!(voice::master_args(2, 200_000, 0, 6), Ok((2, 200_000)));
    assert_eq!(voice::master_args(2, 200_100, 0, 6), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(voice::master_args(0, 0, 0, 0), Ok((0, 0)), "AudioCategory_Other");
    assert_eq!(voice::master_args(0, 0, 0, 0xFF), Err(E_INVALIDARG));
    assert_eq!((voice::master_mask(1), voice::master_mask(2), voice::master_mask(6)), (0x4, 0x3, 0x60F));
    assert_eq!(voice::master_mask(64), 0);
    assert_eq!(voice::source_flags(XAUDIO2_VOICE_NOSRC, 48000, 48000), Ok(0x6));
    assert_eq!(voice::source_flags(XAUDIO2_VOICE_NOSRC, 44100, 48000), Err(XAUDIO2_E_INVALID_CALL));
    for f in [XAUDIO2_VOICE_MUSIC, XAUDIO2_VOICE_NOSAMPLESPLAYED, XAUDIO2_PLAY_TAILS, 0x8000_0000] {
        assert!(voice::source_flags(f, 48000, 48000).is_err(), "{f:#x}");
    }
    assert_eq!(voice::max_ratio(1.0 / 1024.0), Ok(1.0 / 1024.0));
    assert_eq!(voice::max_ratio(1024.0), Ok(1.0));
    for r in [0.0, 1.0 / 2048.0, 1025.0, -1.0, f32::NAN] {
        assert!(voice::max_ratio(r).is_err(), "{r}");
    }
    assert!(voice::send_flags(XAUDIO2_SEND_USEFILTER).is_ok() && voice::send_flags(1).is_err());
    assert!(voice::stop_flags(XAUDIO2_PLAY_TAILS).is_ok() && voice::stop_flags(1).is_err());
    assert!(voice::start_flags(0).is_ok() && voice::start_flags(1).is_err());
    assert!(voice::operation_set(XAUDIO2_INVALID_OPSET).is_err() && voice::operation_set(5).is_ok());
}

#[test]
fn packed_layouts_round_trip() {
    let b = Xaudio2Buffer {
        flags: XAUDIO2_END_OF_STREAM,
        audio_bytes: 960,
        audio_data: 0x1122_3344_5566,
        play_begin: 1,
        play_length: 2,
        loop_begin: 3,
        loop_length: 4,
        loop_count: 5,
        context: 0xDEAD_BEEF_0000_0001,
    };
    let mut w = [0u8; 44];
    b.write_to(&mut w);
    assert_eq!(&w[36..44], &0xDEAD_BEEF_0000_0001u64.to_le_bytes(), "pContext at 36 (packed)");
    assert_eq!(Xaudio2Buffer::read_from(&w), Some(b));
    let mut s = [0u8; 12];
    s[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    s[4..12].copy_from_slice(&0x7000u64.to_le_bytes());
    assert_eq!(SendDescriptor::read_from(&s), Some(SendDescriptor { flags: 0x80, output_voice: 0x7000 }));
    assert_eq!(VoiceSends::read_from(&s), Some(VoiceSends { send_count: 0x80, sends: 0x7000 }));
    let mut d = [0u8; 16];
    VoiceDetails { creation_flags: 0x20000, active_flags: 0x20000, input_channels: 2, input_sample_rate: 48000 }
        .write_to(&mut d);
    assert_eq!(&d[8..16], &[2, 0, 0, 0, 0x80, 0xBB, 0, 0]);
    let mut st = [0u8; 20];
    VoiceState { current_buffer_context: 7, buffers_queued: 2, samples_played: 4800 }.write_to(&mut st);
    assert_eq!(&st[12..20], &4800u64.to_le_bytes());
}

#[test]
fn slot_tables_are_microsofts_order() {
    assert_eq!(slots::index(&slots::IXAUDIO2, "CreateMasteringVoice"), 7);
    assert_eq!(slots::index(&slots::IXAUDIO2, "SetDebugConfiguration"), 12);
    assert_eq!(slots::voice("DestroyVoice"), 18);
    assert_eq!(slots::source("Start"), 19);
    assert_eq!(slots::source("SubmitSourceBuffer"), 21);
    assert_eq!(slots::source("GetState"), 25);
    assert_eq!(slots::source("SetSourceSampleRate"), 28);
    assert_eq!(slots::IXAUDIO2_VOICE.len() + slots::IXAUDIO2_MASTERING_VOICE.len(), 20);
    assert_eq!(slots::index(&slots::IXAUDIO2_VOICE_CALLBACK, "OnBufferEnd"), 4);
    assert_eq!(slots::index(&slots::IXAUDIO2_ENGINE_CALLBACK, "OnProcessingPassEnd"), 1);
}

#[test]
fn guids() {
    assert_eq!(&guid::IID_IXAUDIO2[..4], &[0xCF, 0xE3, 0x02, 0x2B]);
    assert_eq!(guid::subtype(1)[0], 1);
    assert!(failed(XAUDIO2_E_INVALID_CALL) && !failed(S_OK));
}

/// MS-ADPCM's format with the seven standard pairs (D556).
fn adpcm(ch: u16, rate: u32, block: u16, spb: u16) -> [u8; 50] {
    let mut b = [0u8; 50];
    b[0..2].copy_from_slice(&2u16.to_le_bytes());
    b[2..4].copy_from_slice(&ch.to_le_bytes());
    b[4..8].copy_from_slice(&rate.to_le_bytes());
    b[8..12].copy_from_slice(&(rate * u32::from(block) / u32::from(spb)).to_le_bytes());
    b[12..14].copy_from_slice(&block.to_le_bytes());
    b[14..16].copy_from_slice(&4u16.to_le_bytes());
    b[16..18].copy_from_slice(&32u16.to_le_bytes());
    b[18..20].copy_from_slice(&spb.to_le_bytes());
    b[20..22].copy_from_slice(&7u16.to_le_bytes());
    for (i, (c1, c2)) in format::ADPCM_COEFFICIENTS.iter().enumerate() {
        b[22 + 4 * i..][..2].copy_from_slice(&c1.to_le_bytes());
        b[24 + 4 * i..][..2].copy_from_slice(&c2.to_le_bytes());
    }
    b
}

#[test]
fn adpcm_by_microsofts_rule() {
    for spb in [32u16, 64, 128, 256, 512] {
        let mono = (spb + 12) / 2;
        let s = format::source(&adpcm(1, 22050, mono, spb)).unwrap();
        assert_eq!(
            (s.encoding, s.block_align, s.samples_per_block, s.bytes().len()),
            (Encoding::Adpcm, u32::from(mono), u32::from(spb), 50)
        );
        assert!(ok(&adpcm(2, 44100, spb + 12, spb)), "stereo {spb}");
    }
    let mut head = [0u8; 18];
    head.copy_from_slice(&adpcm(1, 22050, 262, 512)[..18]);
    assert_eq!(format::size_to_read(&head), 50);
    // r1's refusals (spb 1012 and 1000, 3 channels, 3 coefficients) and the rest.
    assert!(!ok(&adpcm(1, 22050, 512, 1012)));
    assert!(!ok(&adpcm(2, 44100, 1024, 1012)));
    assert!(!ok(&adpcm(1, 22050, 512, 1000)));
    assert!(!ok(&adpcm(3, 22050, 786, 512)));
    assert!(!ok(&adpcm(1, 22050, 22, 30)), "below 32");
    // r3 `adpcm2-*-100`, `-500`: not a power of two (D561).
    assert!(!ok(&adpcm(1, 22050, 56, 100)) && !ok(&adpcm(2, 22050, 512, 500)));
    assert!(!ok(&adpcm(1, 22050, 263, 512)), "align off by one");
    let mut a = adpcm(1, 22050, 262, 512);
    a[20] = 3;
    assert!(!ok(&a), "3 coefficients");
    let mut a = adpcm(1, 22050, 262, 512);
    a[23] = 0;
    assert!(!ok(&a), "a coefficient changed");
    let mut a = adpcm(1, 22050, 262, 512);
    a[16] = 30;
    assert!(!ok(&a), "cbSize 30");
    let mut a = adpcm(1, 22050, 262, 512);
    a[14] = 16;
    assert!(!ok(&a), "16 bits");
    let mut a = adpcm(1, 22050, 262, 512);
    a[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert!(ok(&a), "nAvgBytesPerSec is not checked");
    assert!(!ok(&adpcm(1, 999, 262, 512)));
    assert!(!ok(&adpcm(1, 22050, 262, 512)[..40]), "short");
}

#[test]
fn adpcm_buffers_are_whole_blocks() {
    let ok = |b: Xaudio2Buffer| buffer::check(&b, &ADPCM, 0, None).is_ok();
    assert!(ok(buf(524, 0, 0, 0, 0, 0)), "two blocks");
    assert!(!ok(buf(500, 0, 0, 0, 0, 0)), "a partial block");
    assert!(ok(buf(524, 0, 512, 0, 0, 0)), "one block played");
    assert!(!ok(buf(524, 0, 500, 0, 0, 0)), "PlayLength not whole blocks");
    // r3 `adpcm2-buf-begin-10`, `-loopbegin-10` (D561).
    assert!(!ok(buf(524, 10, 0, 0, 0, 0)), "PlayBegin not whole blocks");
    assert!(!ok(buf(524, 0, 0, 10, 0, 1)), "LoopBegin not whole blocks");
    assert!(ok(buf(524, 512, 512, 0, 0, 0)), "the second block played");
    assert!(ok(buf(524, 0, 0, 0, 512, 1)));
    assert!(!ok(buf(524, 0, 0, 0, 100, 1)), "LoopLength not whole blocks");
    assert!(!ok(buf(524, 1024, 0, 0, 0, 0)), "past the end");
}

/// An xWMA `WAVEFORMATEX` as r1's `src-xwma2` and `src-xwma3` have it, with
/// `sub` as an extensible one.
fn xwma(tag: u16, sub: Option<u16>, ch: u16, rate: u32, bits: u16) -> [u8; 40] {
    let mut b = sub.map_or_else(|| pcm(tag, ch, rate, bits), |s| ext(s, ch, rate, bits, bits, 0));
    b[8..12].copy_from_slice(&6000u32.to_le_bytes());
    b[12..14].copy_from_slice(&2230u16.to_le_bytes());
    b
}

#[test]
fn xwma_formats_are_what_the_host_decodes() {
    for (b, len) in [
        (xwma(0x161, None, 2, 44100, 16), 18),
        (xwma(0x162, None, 2, 44100, 16), 18),
        (xwma(0x162, None, 6, 48000, 16), 18),
        (xwma(0, Some(0x161), 2, 44100, 16), 40),
        (xwma(0, Some(0x162), 6, 48000, 16), 40),
    ] {
        let s = format::source(&b).unwrap();
        assert_eq!((s.encoding, s.block_align, s.samples_per_block, s.bits), (Encoding::Wma, 2230, 1, 16));
        assert_eq!((s.bytes().len(), s.decoded_frame()), (len, Some(2 * s.channels)));
        assert_eq!(Shape::of(&s), Shape { block_align: 2230, samples_per_block: 1, decoded_frame: s.decoded_frame() });
    }
    assert_eq!(format::source(&pcm(1, 2, 48000, 16)).unwrap().decoded_frame(), None);
    for bad in [
        xwma(0x161, None, 6, 48000, 16),
        xwma(0x161, None, 2, 96000, 16),
        xwma(0x162, None, 2, 8000, 16),
        xwma(0x161, None, 0, 44100, 16),
        // Decoded sizes in frames of less than a byte would divide by 0.
        xwma(0x161, None, 1, 44100, 0),
        xwma(0x162, None, 1, 44100, 4),
        xwma(0, Some(0x161), 6, 48000, 16),
        xwma(0, Some(0x163), 2, 44100, 16),
        xwma(0x163, None, 2, 44100, 16),
    ] {
        assert_eq!(format::source(&bad), Err(format::Refused), "{bad:?}");
    }
    let mut b = xwma(0x161, None, 2, 44100, 16);
    b[12..14].copy_from_slice(&[0, 0]);
    assert!(!ok(&b), "no block alignment");
}

#[test]
fn xwma_buffers_need_their_packets() {
    // Two packets of 45056 decoded frames together, the fixture's sizes.
    let whole = Packets { count: 2, decoded: 180_224 };
    let check = |b: Xaudio2Buffer, p| buffer::check(&b, &WMA, 0, p);
    let refused = Err(XAUDIO2_E_INVALID_CALL);
    assert_eq!(check(buf(1488, 0, 0, 0, 0, 0), Some(whole)), Ok(()));
    assert_eq!(check(buf(1488, 45_055, 1, 0, 0, 0), Some(whole)), Ok(()), "regions count decoded frames");
    assert_eq!(check(buf(1488, 45_056, 0, 0, 0, 0), Some(whole)), refused);
    assert_eq!(check(buf(1488, 0, 45_057, 0, 0, 0), Some(whole)), refused);
    assert_eq!(check(buf(1488, 0, 0, 0, 0, 255), Some(whole)), Ok(()), "looped");
    assert_eq!(check(buf(1488, 0, 0, 0, 0, 0), None), refused, "no XAUDIO2_BUFFER_WMA");
    assert_eq!(check(buf(1000, 0, 0, 0, 0, 0), Some(whole)), refused, "a part of a packet");
    for (count, decoded) in [(0, 180_224), (65_537, 180_224), (2, 0), (2, 3)] {
        assert_eq!(check(buf(1488, 0, 0, 0, 0, 0), Some(Packets { count, decoded })), refused, "{count} {decoded}");
    }
}

#[test]
fn submix_and_levels() {
    assert_eq!(voice::submix_args(2, 44101, 0), Ok((2, 44100)));
    assert_eq!(voice::submix_args(64, 48000, XAUDIO2_VOICE_USEFILTER), Ok((64, 48000)));
    for (c, r, f) in [(0, 48000, 0), (65, 48000, 0), (2, 999, 0), (2, 200_001, 0), (2, 48000, XAUDIO2_VOICE_NOPITCH)] {
        assert_eq!(voice::submix_args(c, r, f), Err(XAUDIO2_E_INVALID_CALL), "{c} {r} {f:#x}");
    }
    assert_eq!(voice::master_shape(2, 44101, 0), Ok((2, 44100)));
    assert_eq!(voice::category(0xFF), Err(E_INVALIDARG));
    for v in [0.0, -1.0, 16_777_216.0, -16_777_216.0] {
        assert!(voice::level(v).is_ok(), "{v}");
    }
    for v in [33_554_436.0, f32::NAN, f32::INFINITY] {
        assert!(voice::level(v).is_err(), "{v}");
    }
    // r3 `matrix-*` (D561): any level is taken; FAudio gets a finite one.
    assert_eq!(voice::mix_level(f32::NAN), 0.0);
    assert_eq!(voice::mix_level(33_554_432.0), 16_777_216.0);
    assert_eq!(voice::mix_level(f32::NEG_INFINITY), -16_777_216.0);
    assert_eq!(voice::mix_level(0.5), 0.5);
    assert_eq!(voice::frequency_ratio(3.0, 2.0), Some(2.0));
    assert_eq!(voice::frequency_ratio(0.0, 2.0), Some(1.0 / 1024.0));
    assert_eq!(voice::frequency_ratio(-1.0, 2.0), Some(1.0 / 1024.0));
    assert_eq!(voice::frequency_ratio(1.0 / 4096.0, 2.0), Some(1.0 / 1024.0));
    assert_eq!(voice::frequency_ratio(f32::NAN, 2.0), None, "r3 matrix-ratio-nan");
    // r3 `matrix-default-6-2`: Windows' 5.1 to stereo; the rest FAudio's.
    let m = voice::default_matrix(6, 2).unwrap();
    assert_eq!((m.len(), m[2], m[4], m[3], m[11]), (12, 0.707_946, 0.707_946, 0.0, 0.707_946));
    assert!(voice::default_matrix(2, 2).is_none() && voice::default_matrix(1, 6).is_none());
    // r5 (D563): 7.1 to stereo by the same law, quadraphonic into 5.1; 3, 4,
    // 5 and 7 into stereo FAudio's.
    let m = voice::default_matrix(8, 2).unwrap();
    assert_eq!((m.len(), m[0], m[3], m[6], m[9], m[13], m[15]), (16, 1.0, 0.0, 0.707_946, 1.0, 0.707_946, 0.707_946));
    let m = voice::default_matrix(4, 6).unwrap();
    assert_eq!(
        (m.len(), m[0], m[5], m[8], m[18], m[19], m[22], m[23]),
        (24, 0.808, 0.808, 0.0, 0.776, 0.224, 0.224, 0.776)
    );
    assert!((3..=7).filter(|&c| c != 6).all(|c| voice::default_matrix(c, 2).is_none()));
    assert!(
        voice::source_rate(44100).is_ok() && voice::source_rate(0).is_err() && voice::source_rate(300_000).is_err()
    );
}

#[test]
fn r1_filter_limits() {
    use voice::Filter;
    let f = |kind, frequency, one_over_q| Filter { kind, frequency, one_over_q }.check().is_ok();
    // r1 `par-filter-*`.
    assert!(f(0, 0.5, 1.0) && f(0, 1.0, 1.0) && f(0, 0.5, 1.5) && f(5, 0.5, 1.0) && f(0, 0.0, 1.0));
    assert!(!f(0, 1.5, 1.0) && !f(0, -0.1, 1.0) && !f(0, 0.5, 0.0) && !f(0, 0.5, 2.0) && !f(6, 0.5, 1.0));
    assert!(!f(0, f32::NAN, 1.0) && !f(0, 0.5, f32::NAN));
    let one = Filter { kind: 4, frequency: 0.3, one_over_q: 0.7 };
    assert_eq!(one.for_faudio(), Filter { kind: 0, frequency: 0.3, one_over_q: 1.0 });
    assert_eq!(Filter { kind: 5, ..one }.for_faudio().kind, 2);
    assert_eq!(Filter::reported(one.for_faudio(), Some(one)), one, "the one-pole type comes back");
    assert_eq!(Filter::reported(voice::DEFAULT_FILTER, Some(one)), voice::DEFAULT_FILTER, "not yet in effect");
    let mut b = [0u8; 12];
    FilterParameters::from(one).write_to(&mut b);
    assert_eq!(FilterParameters::read_from(&b).map(Filter::from), Some(one));
}

#[test]
fn r1_send_graph() {
    use voice::{Kind, Node, Sender};
    let master = Node { id: 1, kind: Kind::Master, rate: 48000 };
    let sub = |id, stage, rate| Node { id, kind: Kind::Submix { stage }, rate };
    let src = Sender { node: Node { id: 9, kind: Kind::Source, rate: 48000 }, nosrc: false };
    assert!(voice::sends(src, &[]).is_ok(), "none");
    assert!(voice::sends(src, &[(0, master)]).is_ok());
    assert!(voice::sends(src, &[(0, sub(2, 0, 48000)), (XAUDIO2_SEND_USEFILTER, master)]).is_ok(), "two");
    assert!(voice::sends(src, &[(1, master)]).is_err(), "bad flag");
    assert!(voice::sends(src, &[(0, master), (0, master)]).is_err(), "twice");
    assert!(voice::sends(src, &[(0, Node { id: 3, kind: Kind::Source, rate: 48000 })]).is_err(), "a source");
    assert!(voice::sends(src, &[(0, src.node)]).is_err(), "itself");
    assert!(voice::sends(src, &[(0, sub(2, 0, 44100)), (0, master)]).is_err(), "two rates");
    assert!(voice::sends(src, &[(0, sub(2, 0, 44100))]).is_ok(), "one other rate");
    let nosrc = Sender { nosrc: true, ..src };
    assert!(voice::sends(nosrc, &[(0, sub(2, 0, 44100))]).is_err(), "NOSRC at another rate");
    assert!(voice::sends(nosrc, &[(0, master)]).is_ok());
    let s1 = Sender { node: sub(4, 1, 48000), nosrc: false };
    assert!(voice::sends(s1, &[(0, sub(5, 2, 48000))]).is_ok(), "a higher stage");
    assert!(voice::sends(s1, &[(0, sub(5, 1, 48000))]).is_err(), "the same stage (r1)");
    assert!(voice::sends(s1, &[(0, sub(5, 0, 48000))]).is_err(), "a lower stage (a cycle, r1)");
    assert!(voice::sends(s1, &[(0, master)]).is_ok());
}

#[test]
fn performance_data_layout() {
    let p = PerformanceData {
        audio_cycles_since_last_query: 1,
        total_cycles_since_last_query: 2,
        current_latency_in_samples: 1920,
        active_matrix_mix_count: 1,
        ..Default::default()
    };
    let mut b = [0u8; 64];
    p.write_to(&mut b);
    assert_eq!(&b[8..16], &2u64.to_le_bytes());
    assert_eq!(&b[28..32], &1920u32.to_le_bytes());
    assert_eq!(&b[52..56], &1u32.to_le_bytes());
}

#[test]
fn r1_effect_objects() {
    use crate::effect::{self, FormatAnswer, Kind};
    for k in effect::KINDS {
        assert_eq!(Kind::from_code(k.code()), Some(k));
        let r = effect::registration(k);
        assert_eq!({ r.friendly_name }[0], u16::from(k.name().as_bytes()[0]));
        assert_eq!({ r.major_version }, 1, "1.0 (r1)");
        assert_eq!({ r.max_output_buffer_count }, 1);
        assert_eq!({ r.clsid }.to_bytes(), k.clsid());
    }
    assert_eq!(Kind::Reverb.flags(), 0x1E, "r1 fx-reverb-reg");
    assert_eq!(Kind::VolumeMeter.flags(), 0x3F, "r1 fx-meter-reg");
    assert_eq!(Kind::MasteringLimiter.name(), "Mastering Limiter");
    assert_eq!(effect::fx_kind(&effect::CLSID_FXECHO), Some(Kind::Echo));
    assert_eq!(effect::fx_kind(&guid::IID_IUNKNOWN), None, "r1 fx-create-random");
    let fl = pcm(format::WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32);
    let i16 = pcm(format::WAVE_FORMAT_PCM, 2, 48000, 16);
    assert_eq!(effect::format_answer(Kind::Reverb, &fl), FormatAnswer::NotImplemented, "r1 reg-input-float");
    assert_eq!(effect::format_answer(Kind::Eq, &fl), FormatAnswer::Supported);
    match effect::format_answer(Kind::VolumeMeter, &i16) {
        FormatAnswer::Unsupported(f) => {
            assert_eq!(&f[0..2], &format::WAVE_FORMAT_IEEE_FLOAT.to_le_bytes());
            assert_eq!(&f[14..16], &32u16.to_le_bytes());
        }
        a => panic!("{a:?}"),
    }
    let xf = ext(format::WAVE_FORMAT_IEEE_FLOAT, 2, 48000, 32, 32, 3);
    assert_eq!(effect::format_answer(Kind::Echo, &xf), FormatAnswer::Supported);
}

/// Step 7 (D688 rule 13): every byte of `XAPO_REGISTRATION_PROPERTIES`
/// (`xapo.h`, packed: the CLSID, two 256-unit names, seven UINT32 from
/// 1040), spelled by hand.
#[test]
fn registration_properties_bytes() {
    use crate::effect;
    for k in effect::KINDS {
        let mut want = [0u8; 1068];
        want[0..16].copy_from_slice(&k.clsid());
        for (i, c) in k.name().bytes().enumerate() {
            want[16 + 2 * i] = c;
        }
        for (i, c) in effect::COPYRIGHT.bytes().enumerate() {
            want[528 + 2 * i] = c;
        }
        want[1040] = 1;
        want[1048..1052].copy_from_slice(&k.flags().to_le_bytes());
        for o in [1052, 1056, 1060, 1064] {
            want[o] = 1;
        }
        assert_eq!(effect::registration_bytes(k), want, "{k:?}");
    }
}

#[test]
fn effect_chain_channels() {
    use crate::effect::{Kind, chain_channels};
    assert_eq!(chain_channels(&[(Kind::VolumeMeter, 1)], 1, 48000), Ok(1));
    assert_eq!(chain_channels(&[(Kind::VolumeMeter, 3)], 1, 48000), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(chain_channels(&[(Kind::Reverb, 6), (Kind::VolumeMeter, 6)], 2, 48000), Ok(6));
    assert_eq!(chain_channels(&[(Kind::Reverb, 2)], 1, 48000), Err(XAUDIO2_E_INVALID_CALL), "mono to stereo");
    assert_eq!(chain_channels(&[(Kind::Reverb28, 1)], 1, 96000), Err(XAUDIO2_E_INVALID_CALL), "the rate");
    assert_eq!(chain_channels(&[], 2, 48000), Ok(2));
}

#[test]
fn reverb_parameter_ranges() {
    use crate::effect::{Kind, clamp_reverb, echo_initial, set_params};
    // XAUDIO2FX_REVERB_DEFAULT_* in the 2.9 layout.
    let mut p = [0u8; 57];
    p[0..4].copy_from_slice(&100f32.to_le_bytes());
    p[4..8].copy_from_slice(&5u32.to_le_bytes());
    p[8..21].copy_from_slice(&[5, 5, 5, 6, 6, 27, 27, 8, 8, 8, 4, 8, 4]);
    for (i, v) in [5000f32, 0.0, 0.0, -10.0, -10.0, 1.0, 100.0, 100.0].iter().enumerate() {
        p[21 + 4 * i..25 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    let mut q = p;
    assert_eq!(clamp_reverb(&mut q, false), Ok(()));
    assert_eq!(q, p, "the defaults are in range");
    let mut short = p;
    assert_eq!(set_params(Kind::Reverb, &mut short[..56]), Err(XAUDIO2_E_INVALID_CALL), "size");
    // r4 `reverb-set-range` (D561): out of range is taken, clamped.
    let mut q = p;
    q[4..8].copy_from_slice(&301u32.to_le_bytes());
    q[8] = 86;
    q[41..45].copy_from_slice(&f32::NAN.to_le_bytes());
    q[21..25].copy_from_slice(&30_000f32.to_le_bytes());
    assert_eq!(clamp_reverb(&mut q, false), Ok(()));
    assert_eq!(u32::from_le_bytes([q[4], q[5], q[6], q[7]]), 300, "ReflectionsDelay");
    assert_eq!(q[8], 85, "ReverbDelay");
    assert_eq!(f32::from_le_bytes([q[41], q[42], q[43], q[44]]), 0.1, "DecayTime NaN");
    assert_eq!(f32::from_le_bytes([q[21], q[22], q[23], q[24]]), 20_000.0, "RoomFilterFreq");
    // 2.8: no SideDelay, no DisableLateField.
    let mut r = [0u8; 52];
    r[..10].copy_from_slice(&p[..10]);
    r[10..52].copy_from_slice(&p[11..53]);
    assert_eq!(clamp_reverb(&mut r, true), Ok(()));
    assert_eq!(set_params(Kind::VolumeMeter, &mut [0; 20]), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(set_params(Kind::Echo, &mut [0; 12]), Ok(()));
    assert_eq!(set_params(Kind::Echo, &mut [0; 13]), Err(XAUDIO2_E_INVALID_CALL), "the caller trims it");
    // FXECHO_INITDATA (r4 `echo-init-delay` 0.25).
    let f = |b: &[u8; 12], o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let mut init = [0u8; 12];
    init[0..4].copy_from_slice(&0.25f32.to_le_bytes());
    let e = echo_initial(Some(&init));
    assert_eq!((f(&e, 0), f(&e, 4), f(&e, 8)), (0.5, 0.5, 0.25));
    assert_eq!(f(&echo_initial(None), 8), 500.0);
    assert_eq!(f(&echo_initial(Some(&init[..3])), 8), 500.0, "short");
}

#[test]
fn x3daudio_handles() {
    use crate::x3d;
    assert_eq!(x3d::channel_count(0x3), 2);
    assert_eq!(x3d::channel_count(0), 1, "r1 x3d-init-mask-0");
    assert_eq!(x3d::channel_count(0x63F), 8);
    assert!(x3d::handle_ok(0x3F, 6));
    assert!(!x3d::handle_ok(0, 1));
    assert!(!x3d::handle_ok(0x3, 6));
}

#[test]
fn xapo_slots() {
    assert_eq!(slots::index(&slots::IXAPO, "Process"), 10);
    assert_eq!(slots::index(&slots::IXAPO, "CalcOutputFrames"), 12);
    assert_eq!(slots::index(&slots::IXAPO_PARAMETERS, "GetParameters"), 4);
}

#[test]
fn ids_carry_a_generation() {
    let mut t: Table<u32, _> = Table::new_in(std::alloc::System);
    let a = t.insert(1).unwrap();
    let b = t.insert(2).unwrap();
    assert_ne!(a, b);
    assert_eq!(t.get(a), Some(&1));
    assert_eq!(t.remove(a), Some(1));
    assert_eq!(t.get(a), None, "stale");
    assert_eq!(t.id_at(0), None, "a free slot has no id");
    let c = t.insert(3).unwrap();
    assert_eq!(c & 0xFFFF, a & 0xFFFF, "the slot is reused");
    assert_ne!(c, a, "with a new generation");
    assert_eq!(t.get(a), None);
    assert_eq!(t.get_mut(c), Some(&mut 3));
    assert_eq!(t.get(0), None);
    assert!(t.iter().eq([(c, &3), (b, &2)]));
    assert_eq!((t.slots(), t.id_at(0), t.id_at(1), t.id_at(2)), (2, Some(c), Some(b), None));
}

#[test]
fn a_full_table_gives_the_value_back() {
    let mut t: Table<usize, _> = Table::new_in(std::alloc::System);
    for i in 0..MAX_SLOTS {
        t.insert(i).unwrap();
    }
    assert_eq!(t.insert(7), Err(7));
}

#[test]
fn the_quantum_is_faudios() {
    assert_eq!(mix::quantum(48_000, 0), 480);
    assert_eq!(mix::quantum(44_100, 0), 441);
    assert_eq!(mix::quantum(48_000, XAUDIO2_1024_QUANTUM), 1024);
    assert_eq!(mix::quantum(44_100, XAUDIO2_1024_QUANTUM), 940);
}

#[test]
fn the_float_format_is_written_as_faudio_writes_it() {
    let f = mix::float_format(2, 48_000);
    assert_eq!({ f.format.block_align }, 8);
    assert_eq!({ f.format.avg_bytes_per_sec }, 384_000);
    assert_eq!({ f.channel_mask }, 3);
    assert_eq!(usize::from({ f.format.cb_size }), size_of_val(&f) - 18);
    assert_eq!((mix::channel_mask(6), mix::channel_mask(8), mix::channel_mask(7)), (0x3F, 0x63F, 0));
}

/// Windows plays what there is of a longer region (native run 52524971790).
#[test]
fn xwma_buffers_are_cut_to_their_sound() {
    let whole = Some(Packets { count: 2, decoded: 180_224 });
    let fit = |b: Xaudio2Buffer| {
        let b = buffer::fit(b, &WMA, whole);
        (b.audio_bytes, b.play_length)
    };
    assert_eq!(fit(buf(1488, 0, 0, 0, 0, 0)), (1488, 0));
    assert_eq!(fit(buf(1481, 0, 0, 0, 0, 0)), (744, 0), "a part of a packet");
    assert_eq!(fit(buf(1488, 0, 200_000, 0, 0, 0)), (1488, 45_056));
    assert_eq!(fit(buf(1488, 45_000, 100, 0, 0, 0)), (1488, 56));
    let pcm = Shape { block_align: 4, samples_per_block: 1, decoded_frame: None };
    let b = buf(6, 0, 9, 0, 0, 0);
    assert_eq!(buffer::fit(b, &pcm, None), b, "another format's is as it was");
}

/// A program's own effect in a chain (D1603).
#[test]
fn a_programs_effect_says_which_channels_it_takes() {
    use crate::effect::{
        Registered, XAPO_FLAG_CHANNELS_MUST_MATCH, XAPO_FLAG_INPLACE_REQUIRED, XAPO_FLAG_INPLACE_SUPPORTED,
    };
    let any = Registered { flags: 0, inputs: (1, 1), outputs: (1, 1) };
    assert_eq!(any.channels(2, 6), Ok(6));
    assert_eq!(any.channels(2, 0), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(any.channels(2, 65), Err(XAUDIO2_E_INVALID_CALL));
    assert!(!any.in_place());
    let asks = Registered { flags: XAPO_FLAG_CHANNELS_MUST_MATCH, ..any };
    assert_eq!(asks.channels(2, 1), Ok(1), "the effect's own to refuse");
    let same = Registered { flags: XAPO_FLAG_INPLACE_REQUIRED, ..any };
    assert_eq!(same.channels(2, 2), Ok(2));
    assert_eq!(same.channels(2, 1), Err(XAUDIO2_E_INVALID_CALL));
    assert!(Registered { flags: XAPO_FLAG_INPLACE_SUPPORTED, ..any }.in_place());
    // One buffer in and one out is all that a voice has.
    assert_eq!(Registered { inputs: (2, 2), ..any }.channels(2, 2), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(Registered { outputs: (0, 0), ..any }.channels(2, 2), Err(XAUDIO2_E_INVALID_CALL));
    assert_eq!(Registered { inputs: (0, 4), outputs: (0, 4), ..any }.channels(2, 2), Ok(2));
}

/// The second change of channels goes back to the voice's own buffer.
#[test]
fn a_chain_has_room_for_its_channels() {
    assert!(crate::effect::chain_fits(1, []));
    assert!(crate::effect::chain_fits(1, [6, 6, 6]));
    assert!(crate::effect::chain_fits(2, [6, 2, 6]));
    assert!(crate::effect::chain_fits(2, [1, 1, 2]));
    assert!(!crate::effect::chain_fits(1, [2, 6]));
    assert!(!crate::effect::chain_fits(1, [2, 2, 6]));
    assert!(!crate::effect::chain_fits(2, [6, 4]));
}

#[test]
fn effects_get_the_frames_of_the_targets_rate() {
    assert_eq!(crate::mix::frames(480, 48_000, 48_000), 480);
    assert_eq!(crate::mix::frames(480, 44_100, 48_000), 441);
    assert_eq!(crate::mix::frames(480, 22_050, 48_000), 221);
    assert_eq!(crate::mix::frames(480, 48_000, 0), 480 * 48_000);
}
