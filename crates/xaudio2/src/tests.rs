//! Host tests: r1's answers (D554) as this crate gives them.

use crate::buffer;
use crate::flags::*;
use crate::format::{self, Encoding, RESTRICTION_XWMA};
use crate::guid;
use crate::hr::*;
use crate::layout::{self, Buffer, List, Send};
use crate::slots;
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
        assert_eq!(format::source(&bad), Err(format::Refused { restriction: None }), "{bad:?}");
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
    // xWMA: Windows accepts, minwine refuses with the restriction.
    for x in [pcm(0x161, 2, 44100, 16), pcm(0x162, 2, 44100, 16), ext(0x161, 2, 44100, 16, 16, 3)] {
        assert_eq!(format::source(&x).unwrap_err().restriction, Some(RESTRICTION_XWMA));
    }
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

fn buf(bytes: u32, pb: u32, pl: u32, lb: u32, ll: u32, lc: u32) -> Buffer {
    Buffer {
        audio_bytes: bytes,
        audio_data: 0x1000,
        play_begin: pb,
        play_length: pl,
        loop_begin: lb,
        loop_length: ll,
        loop_count: lc,
        ..Buffer::default()
    }
}

#[test]
fn r1_buffer_regions() {
    let ok = |b: Buffer| buffer::check(&b, 2, 0, false).is_ok();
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
    assert!(!ok(Buffer { audio_data: 0, ..buf(960, 0, 0, 0, 0, 0) }), "null data");
    assert!(!ok(Buffer { flags: 1, ..buf(960, 0, 0, 0, 0, 0) }), "flag 1");
    assert!(ok(Buffer { flags: XAUDIO2_END_OF_STREAM, ..buf(960, 0, 0, 0, 0, 0) }));
    assert_eq!(buffer::check(&buf(960, 0, 0, 0, 0, 0), 2, 0, true), Err(XAUDIO2_E_INVALID_CALL), "wma");
    assert!(buffer::check(&buf(960, 0, 0, 0, 0, 0), 2, 63, false).is_ok());
    assert_eq!(buffer::check(&buf(960, 0, 0, 0, 0, 0), 2, 64, false), Err(XAUDIO2_E_INVALID_CALL), "65th");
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
    let b = Buffer {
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
    let w = b.write();
    assert_eq!(w.len(), 44);
    assert_eq!(&w[36..44], &0xDEAD_BEEF_0000_0001u64.to_le_bytes(), "pContext at 36 (packed)");
    assert_eq!(Buffer::read(&w), b);
    let mut s = [0u8; 12];
    s[0..4].copy_from_slice(&0x80u32.to_le_bytes());
    s[4..12].copy_from_slice(&0x7000u64.to_le_bytes());
    assert_eq!(Send::read(&s), Send { flags: 0x80, voice: 0x7000 });
    assert_eq!(List::read(&s), List { count: 0x80, items: 0x7000 });
    let d = layout::details_bytes(0x20000, 0x20000, 2, 48000);
    assert_eq!(&d[8..16], &[2, 0, 0, 0, 0x80, 0xBB, 0, 0]);
    let st = layout::state_bytes(7, 2, 4800);
    assert_eq!(st.len(), 20);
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
    assert_eq!(slots::callback::BUFFER_END, 4);
    assert_eq!(slots::callback::PASS_END, 1);
}

#[test]
fn guids() {
    assert_eq!(&guid::IID_IXAUDIO2[..4], &[0xCF, 0xE3, 0x02, 0x2B]);
    assert_eq!(guid::subtype(1)[0], 1);
    assert!(failed(XAUDIO2_E_INVALID_CALL) && !failed(S_OK));
}
