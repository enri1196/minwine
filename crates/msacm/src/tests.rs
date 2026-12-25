extern crate std;

use std::vec::Vec;

use nt_types::abi::WaveFormatEx;

use super::pcm::*;
use super::*;

fn pcm(channels: u32, rate: u32, bits: u32) -> Pcm {
    Pcm::new(channels, rate, bits).unwrap()
}

fn samples(s: &[i16]) -> Vec<u8> {
    s.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// Convert `src` in buffers of `chunk` bytes, each into a destination of
/// the size `acmStreamSize` gives.
fn run(from: Pcm, to: Pcm, src: &[u8], chunk: usize) -> Vec<u8> {
    let mut c = Converter::new(from, to);
    let mut out = Vec::new();
    let mut at = 0;
    while at < src.len() {
        let part = &src[at..(at + chunk).min(src.len())];
        let end = at + part.len() == src.len();
        let mut dst = std::vec![0u8; size(from, to, part.len() as u32, false).unwrap() as usize];
        let room = dst.len() as u32;
        let (used, made) = c.convert(part.len() as u32, room, end, |i| part[i as usize], |i, b| dst[i as usize] = b);
        assert!(used > 0, "at {at}");
        out.extend_from_slice(&dst[..made as usize]);
        at += used as usize;
    }
    out
}

#[test]
fn one_rate_is_sample_for_sample() {
    let src = samples(&[0, 1, -1, 32767, -32768, 300]);
    let s = pcm(1, 22050, 16);
    assert_eq!(run(s, s, &src, 4), src);
    assert_eq!(run(s, pcm(2, 22050, 16), &samples(&[5, -9]), 99), samples(&[5, 5, -9, -9]));
    assert_eq!(run(pcm(2, 22050, 16), s, &samples(&[10, 20, -3, -4, 30000, 9000]), 99), samples(&[30, -7, 32767]));
    assert_eq!(run(pcm(2, 8000, 8), pcm(1, 8000, 8), &[0, 1, 128, 130, 200, 255], 99), [0, 130, 255]);
    assert_eq!(run(pcm(1, 8000, 8), pcm(1, 8000, 16), &[0, 128, 255], 99), samples(&[-32768, 0, 32512]));
    assert_eq!(run(pcm(1, 8000, 16), pcm(1, 8000, 8), &samples(&[-32768, 0, 255, 32767]), 99), [0, 128, 128, 255]);
}

#[test]
fn rates_interpolate() {
    let up = run(pcm(1, 11025, 16), pcm(1, 22050, 16), &samples(&[0, 100, 200]), 99);
    assert_eq!(up, samples(&[0, 50, 100, 150, 200, 200]));
    let down = run(pcm(1, 44100, 16), pcm(1, 22050, 16), &samples(&[0, 1, 2, 3, 4]), 99);
    assert_eq!(down, samples(&[0, 2, 4]));
}

/// A sound in buffers is the sound in one piece, but for at most a frame's
/// worth at its end, for which the last destination may have no room.
#[test]
fn buffers_do_not_show() {
    let wave: Vec<i16> = (0..2000).map(|i| ((i * 37) % 4001 - 2000) as i16).collect();
    let src = samples(&wave);
    for (a, b) in [(11025, 44100), (44100, 11025), (22050, 48000), (48000, 22050), (44100, 44100), (8000, 11025)] {
        let (from, to) = (pcm(2, a, 16), pcm(2, b, 16));
        let whole = run(from, to, &src, src.len());
        assert_eq!(whole.len() as u32, size(from, to, src.len() as u32, false).unwrap());
        for chunk in [4, 12, 100, 1000] {
            let cut = run(from, to, &src, chunk);
            assert_eq!(cut, whole[..cut.len()], "{a} to {b} in {chunk}");
            let missing = (whole.len() - cut.len()) as u32 / 4;
            assert!(missing <= b.div_ceil(a), "{a} to {b} in {chunk}: {missing}");
        }
    }
}

/// A destination too small takes what fits and says what was used.
#[test]
fn a_full_destination_uses_less_source() {
    let mut c = Converter::new(pcm(1, 8000, 16), pcm(1, 8000, 16));
    let src = samples(&[1, 2, 3, 4]);
    let mut dst = [0u8; 5];
    let used = c.convert(8, 5, true, |i| src[i as usize], |i, b| dst[i as usize] = b);
    assert!(used.1 == 4 && used.0 >= 4 && used.0 <= 6, "{used:?}");
    assert_eq!(dst[..4], src[..4]);
    let left = &src[used.0 as usize..];
    let mut rest = [0u8; 8];
    let more = c.convert(left.len() as u32, 8, true, |i| left[i as usize], |i, b| rest[i as usize] = b);
    assert_eq!(more, (left.len() as u32, 4));
    assert_eq!(rest[..4], src[4..]);
    assert_eq!(c.convert(1, 8, true, |_| 0, |_, _| panic!()), (0, 0), "no whole frame");
}

#[test]
fn sizes_round_as_documented() {
    let (a, b) = (pcm(1, 11025, 8), pcm(2, 44100, 16));
    assert_eq!(size(a, b, 100, false), Some(1600));
    assert_eq!(size(a, b, 1600, true), Some(100));
    assert_eq!(size(a, b, 1599, true), Some(99));
    let (a, b) = (pcm(1, 44100, 16), pcm(1, 48000, 16));
    assert_eq!(size(a, b, 2, false), Some(4), "up");
    assert_eq!(size(a, b, 1, false), None);
    assert_eq!(size(a, pcm(2, 1 << 24, 16), u32::MAX, false), None, "past a DWORD");
}

#[test]
fn formats() {
    let p = pcm(2, 44100, 16);
    let f = p.format();
    assert_eq!((f.block_align, f.avg_bytes_per_sec), (4, 176400));
    assert_eq!(Pcm::of(&f), Some(p));
    assert_eq!(Pcm::of(&WaveFormatEx { block_align: 2, ..f }), None);
    assert_eq!(Pcm::of(&WaveFormatEx { format_tag: 2, ..f }), None);
    assert_eq!(Pcm::new(6, 48000, 16), None);
    assert_eq!(Pcm::new(1, 0, 16), None);

    let wanted = WaveFormatEx { samples_per_sec: 22050, bits_per_sample: 8, format_tag: 1, ..Default::default() };
    assert_eq!(suggest(Some(p), &wanted, 0), Ok(p));
    assert_eq!(suggest(Some(p), &wanted, SUGGEST_RATE | SUGGEST_BITS), Ok(pcm(2, 22050, 8)));
    assert_eq!(suggest(Some(p), &wanted, SUGGEST_CHANNELS), Err(ACMERR_NOTPOSSIBLE));
    assert_eq!(suggest(Some(p), &wanted, SUGGEST_FORMATTAG), Ok(p));
    assert_eq!(suggest(None, &wanted, SUGGEST_FORMATTAG), Err(MMSYSERR_NODRIVER), "no codec");
    assert_eq!(suggest(Some(p), &wanted, 1), Err(MMSYSERR_INVALFLAG));
    assert_eq!(open_flags(STREAMOPEN_QUERY | 0x3_0000), Ok(()));
    assert_eq!(open_flags(STREAMOPEN_ASYNC), Err(ACMERR_NOTPOSSIBLE));
    assert_eq!(open_flags(8), Err(MMSYSERR_INVALFLAG));
}
