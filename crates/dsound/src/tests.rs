use nt_types::abi::{DsBufferDesc, Guid as AbiGuid, WaveFormatEx, WaveFormatExtensible};

use crate::caps;
use crate::cursor::{self, Region};
use crate::desc::{self, Kind};
use crate::flags::*;
use crate::format::{self, Sample, WAVE_FORMAT_EXTENSIBLE, WAVE_FORMAT_IEEE_FLOAT, WAVE_FORMAT_PCM};
use crate::gain;
use crate::guid::{self, Device};
use crate::hr::*;
use crate::mix::{self, Source, Voice};

const fn ds(code: u32) -> u32 {
    0x8878_0000 | code
}

#[test]
fn the_hresults_are_make_dshresults_or_the_com_codes() {
    assert_eq!(DSERR_ALLOCATED, ds(10));
    assert_eq!(DSERR_CONTROLUNAVAIL, ds(30));
    assert_eq!(DSERR_INVALIDCALL, ds(50));
    assert_eq!(DSERR_PRIOLEVELNEEDED, ds(70));
    assert_eq!(DSERR_BADFORMAT, ds(100));
    assert_eq!(DSERR_NODRIVER, ds(120));
    assert_eq!(DSERR_ALREADYINITIALIZED, ds(130));
    assert_eq!(DSERR_BUFFERLOST, 0x8878_0096, "the value Bink compares with");
    assert_eq!(DSERR_UNINITIALIZED, ds(170));
    assert_eq!(DSERR_BUFFERTOOSMALL, ds(180));
    assert_eq!(DSERR_OBJECTNOTFOUND, ds(4449));
    assert!(failed(DSERR_INVALIDPARAM) && !failed(DS_OK) && !failed(S_FALSE));
}

#[test]
fn guids_have_their_memory_bytes() {
    assert_eq!(
        guid::IID_IDIRECTSOUND,
        [0x83, 0xFA, 0x9A, 0x27, 0x81, 0x49, 0xCE, 0x11, 0xA5, 0x21, 0x00, 0x20, 0xAF, 0x0B, 0xE5, 0x60]
    );
    assert_eq!(guid::subtype(WAVE_FORMAT_PCM)[..4], [1, 0, 0, 0]);
    assert_eq!(guid::device(None), Device::Default);
    assert_eq!(guid::device(Some(&guid::GUID_NULL)), Device::Default);
    assert_eq!(guid::device(Some(&guid::DSDEVID_DEFAULT_PLAYBACK)), Device::Default);
    assert_eq!(guid::device(Some(&guid::DSDEVID_DEFAULT_VOICE_PLAYBACK)), Device::Default);
    assert_eq!(guid::device(Some(&guid::DSDEVID_DEFAULT_CAPTURE)), Device::Unknown);
    assert_eq!(guid::device(Some(&guid::IID_IDIRECTSOUND)), Device::Unknown);
}

// ------------------------------------------------------------ formats

fn pcm(channels: u16, rate: u32, bits: u16) -> WaveFormatEx {
    let align = channels * bits / 8;
    WaveFormatEx {
        format_tag: WAVE_FORMAT_PCM,
        channels,
        samples_per_sec: rate,
        avg_bytes_per_sec: rate * u32::from(align),
        block_align: align,
        bits_per_sample: bits,
        cb_size: 0x55,
    }
}

fn extensible(head: WaveFormatEx, sub: u16, valid: u16) -> WaveFormatExtensible {
    WaveFormatExtensible {
        format: WaveFormatEx { format_tag: WAVE_FORMAT_EXTENSIBLE, cb_size: 22, ..head },
        valid_bits_per_sample: valid,
        channel_mask: 3,
        sub_format: AbiGuid::from_bytes(guid::subtype(sub)),
    }
}

#[test]
fn binks_formats_parse() {
    // Bink: PCM, 16 bits, 1 to 8 channels, at its five rates.
    for rate in [44_100, 48_000, 24_000, 12_000, 32_000] {
        for ch in 1..=8 {
            let f = format::parse(&pcm(ch, rate, 16), None).unwrap();
            assert_eq!((f.sample, f.channels, f.rate, f.block_align), (Sample::I16, ch, rate, ch * 2));
            // cbSize is ignored for PCM and given back as 0.
            assert_eq!(f.bytes().len(), 18);
            assert_eq!(WaveFormatEx::read_from(f.bytes()).unwrap(), WaveFormatEx { cb_size: 0, ..pcm(ch, rate, 16) });
        }
    }
    assert_eq!(format::parse(&pcm(2, 22_050, 8), None).unwrap().sample, Sample::U8);
    assert_eq!(format::parse(&pcm(2, 22_050, 24), None).unwrap().sample, Sample::I24);
    let float = WaveFormatEx { format_tag: WAVE_FORMAT_IEEE_FLOAT, ..pcm(2, 48_000, 32) };
    assert_eq!(format::parse(&float, None).unwrap().sample, Sample::F32);
}

use nt_types::abi::Plain;

#[test]
fn extensible_formats_parse_and_keep_their_40_bytes() {
    let x = extensible(pcm(6, 48_000, 24), WAVE_FORMAT_PCM, 24);
    let f = format::parse(&x.format, Some(&x)).unwrap();
    assert_eq!((f.sample, f.channels, f.bytes().len()), (Sample::I24, 6, 40));
    assert_eq!(WaveFormatExtensible::read_from(f.bytes()), Some(x));
    let x = extensible(pcm(2, 48_000, 32), WAVE_FORMAT_IEEE_FLOAT, 32);
    assert_eq!(format::parse(&x.format, Some(&x)).unwrap().sample, Sample::F32);
    // A short cbSize, no tail, more valid bits than the container, an
    // unknown subformat.
    let mut short = x;
    short.format.cb_size = 21;
    assert_eq!(format::parse(&short.format, Some(&short)), Err(DSERR_INVALIDPARAM));
    assert_eq!(format::parse(&x.format, None), Err(DSERR_INVALIDPARAM));
    let wide = extensible(pcm(2, 48_000, 16), WAVE_FORMAT_PCM, 24);
    assert_eq!(format::parse(&wide.format, Some(&wide)), Err(DSERR_INVALIDPARAM));
    let adpcm = extensible(pcm(2, 48_000, 16), 2, 16);
    assert_eq!(format::parse(&adpcm.format, Some(&adpcm)), Err(DSERR_BADFORMAT));
}

#[test]
fn formats_dsound_does_not_mix_are_refused() {
    let bad = |f: WaveFormatEx| format::parse(&f, None);
    assert_eq!(bad(WaveFormatEx { format_tag: 2, ..pcm(2, 44_100, 16) }), Err(DSERR_BADFORMAT));
    assert_eq!(bad(pcm(2, 44_100, 12)), Err(DSERR_BADFORMAT));
    assert_eq!(bad(WaveFormatEx { format_tag: WAVE_FORMAT_IEEE_FLOAT, ..pcm(2, 44_100, 16) }), Err(DSERR_BADFORMAT));
    assert_eq!(bad(WaveFormatEx { channels: 0, ..pcm(2, 44_100, 16) }), Err(DSERR_BADFORMAT));
    assert_eq!(bad(pcm(9, 44_100, 16)), Err(DSERR_BADFORMAT));
    assert_eq!(bad(WaveFormatEx { block_align: 3, ..pcm(2, 44_100, 16) }), Err(DSERR_INVALIDPARAM));
    assert_eq!(bad(pcm(2, 99, 16)), Err(DSERR_INVALIDPARAM));
    assert_eq!(bad(pcm(2, 200_001, 16)), Err(DSERR_INVALIDPARAM));
    assert!(bad(pcm(2, 100, 16)).is_ok() && bad(pcm(2, 200_000, 16)).is_ok());
}

#[test]
fn samples_read_from_minus_one_to_one() {
    assert_eq!(Sample::U8.read(&[0x80], 0), 0.0);
    assert_eq!(Sample::U8.read(&[0], 0), -1.0);
    assert_eq!(Sample::I16.read(&[0, 0x80], 0), -1.0);
    assert_eq!(Sample::I16.read(&[9, 0x00, 0x40], 1), 0.5);
    assert_eq!(Sample::I24.read(&[0, 0, 0xC0], 0), -0.5);
    assert_eq!(Sample::I32.read(&0x4000_0000i32.to_le_bytes(), 0), 0.5);
    assert_eq!(Sample::F32.read(&0.25f32.to_le_bytes(), 0), 0.25);
    assert_eq!((Sample::U8.silence(), Sample::I16.silence()), (0x80, 0));
    let d = format::primary_default();
    assert_eq!((d.rate, d.channels, d.sample), (22_050, 2, Sample::U8));
}

// ------------------------------------------------------------ descriptions

fn desc(flags: u32, bytes: u32, wfx: u64) -> DsBufferDesc {
    DsBufferDesc { size: 24, flags, buffer_bytes: bytes, wfx_format: wfx, ..Default::default() }
}

#[test]
fn binks_descriptions_pass() {
    assert!(desc::size_ok(24) && desc::size_ok(40) && !desc::size_ok(20) && !desc::size_ok(0));
    assert_eq!(desc::check(&desc(DSBCAPS_PRIMARYBUFFER, 0, 0)), Ok(Kind::Primary));
    assert_eq!(desc::check(&desc(0x180E0, 0x1_9000, 0x1000)), Ok(Kind::Secondary));
    let f = format::parse(&pcm(8, 48_000, 16), None).unwrap();
    assert_eq!(desc::check_format(0x180E0, 0x1_9000, &f), Ok(()));
}

#[test]
fn bad_descriptions_are_refused() {
    let c = |flags, bytes, wfx| desc::check(&desc(flags, bytes, wfx));
    assert_eq!(c(DSBCAPS_PRIMARYBUFFER, 4, 0), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(DSBCAPS_PRIMARYBUFFER, 0, 0x1000), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(DSBCAPS_PRIMARYBUFFER | DSBCAPS_CTRLFREQUENCY, 0, 0), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(DSBCAPS_PRIMARYBUFFER | DSBCAPS_CTRLVOLUME, 0, 0), Ok(Kind::Primary));
    assert_eq!(c(0, 4096, 0), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(0, 3, 0x1000), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(0, DSBSIZE_MAX + 1, 0x1000), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(0, DSBSIZE_MIN, 0x1000), Ok(Kind::Secondary));
    assert_eq!(c(0x10_0000, 4096, 0x1000), Err(DSERR_INVALIDPARAM), "an unknown flag");
    assert_eq!(c(DSBCAPS_LOCHARDWARE | DSBCAPS_LOCSOFTWARE, 4096, 0x1000), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(DSBCAPS_LOCSOFTWARE | DSBCAPS_LOCDEFER, 4096, 0x1000), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(DSBCAPS_CTRL3D | DSBCAPS_CTRLPAN, 4096, 0x1000), Err(DSERR_INVALIDPARAM));
    assert_eq!(c(DSBCAPS_LOCHARDWARE, 4096, 0x1000), Err(DSERR_INVALIDCALL));
    let stereo = format::parse(&pcm(2, 48_000, 16), None).unwrap();
    assert_eq!(desc::check_format(DSBCAPS_CTRL3D, 4096, &stereo), Err(DSERR_INVALIDPARAM));
    // 150 ms of 48 kHz 16-bit stereo is 28,800 bytes.
    assert_eq!(desc::check_format(DSBCAPS_CTRLFX, 28_799, &stereo), Err(DSERR_BUFFERTOOSMALL));
    assert_eq!(desc::check_format(DSBCAPS_CTRLFX, 28_800, &stereo), Ok(()));
    assert_eq!(desc::reported(0x180E0), 0x180E8);
    assert_eq!(desc::reported(DSBCAPS_LOCDEFER), DSBCAPS_LOCSOFTWARE);
    assert_eq!(desc::reported(DSBCAPS_PRIMARYBUFFER), DSBCAPS_PRIMARYBUFFER);
}

// ------------------------------------------------------------ Lock and the cursors

#[test]
fn lock_splits_a_region_at_the_end() {
    let r = |first_offset, first_len, second_len| Ok(Region { first_offset, first_len, second_len });
    assert_eq!(cursor::lock(1000, 100, 200, 0, 0), r(100, 200, 0));
    assert_eq!(cursor::lock(1000, 900, 200, 0, 0), r(900, 100, 100));
    assert_eq!(cursor::lock(1000, 0, 1000, 0, 0), r(0, 1000, 0));
    assert_eq!(cursor::lock(1000, 5, 300, DSBLOCK_FROMWRITECURSOR, 800), r(800, 200, 100));
    assert_eq!(cursor::lock(1000, 0, 0, DSBLOCK_ENTIREBUFFER, 0), r(0, 1000, 0));
    assert_eq!(cursor::lock(1000, 400, 7, DSBLOCK_ENTIREBUFFER, 0), r(400, 600, 400));
    assert_eq!(cursor::lock(1000, 1000, 1, 0, 0), Err(DSERR_INVALIDPARAM));
    assert_eq!(cursor::lock(1000, 0, 0, 0, 0), Err(DSERR_INVALIDPARAM));
    assert_eq!(cursor::lock(1000, 0, 1001, 0, 0), Err(DSERR_INVALIDPARAM));
    assert_eq!(cursor::lock(1000, 0, 10, 4, 0), Err(DSERR_INVALIDPARAM));
}

#[test]
fn the_play_cursor_trails_the_write_cursor_by_the_queued_frames() {
    // 1000 frames of 4 bytes.
    assert_eq!(cursor::cursors(300, 50, 1000, 4, false, true), (1200, 1200), "stopped: both at the position");
    assert_eq!(cursor::cursors(300, 50, 1000, 4, true, true), (1000, 1200));
    assert_eq!(cursor::cursors(20, 50, 1000, 4, true, true), (3880, 80), "looping: wraps back");
    assert_eq!(cursor::cursors(20, 2050, 1000, 4, true, true), (3880, 80), "a lag past the size");
    assert_eq!(cursor::cursors(20, 50, 1000, 4, true, false), (0, 80), "one-shot: not before the start");
    assert_eq!(cursor::cursors(5000, 0, 1000, 4, true, false), (3996, 3996), "kept inside the buffer");
    assert_eq!(cursor::set_position(1000, 4, 999), Ok(249));
    assert_eq!(cursor::set_position(1000, 4, 1000), Err(DSERR_INVALIDPARAM));
}

// ------------------------------------------------------------ volume, pan, frequency

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn hundredths_of_a_decibel_are_amplitudes() {
    assert_eq!(gain::gain(0), 1.0);
    assert_eq!(gain::gain(-10_000), 0.0);
    assert!(close(gain::gain(-2000), 0.1));
    assert!(close(gain::gain(-4000), 0.01));
    assert!(close(gain::gain(-600), 0.501_187_2));
    assert!(close(gain::gain(-1), 0.998_849_4));
    assert!(gain::gain(-9999) > 0.0 && gain::gain(-9999) < 1.01e-5);
    let mut last = 1.0;
    for v in (-10_000..=0).rev().step_by(37) {
        let g = gain::gain(v);
        assert!(g <= last, "monotonic at {v}");
        last = g;
    }
    assert_eq!(gain::pan_gains(0), (1.0, 1.0));
    assert_eq!(gain::pan_gains(-10_000), (1.0, 0.0));
    assert_eq!(gain::pan_gains(10_000), (0.0, 1.0));
    let (l, r) = gain::pan_gains(2000);
    assert!(close(l, 0.1) && r == 1.0);
}

#[test]
fn volume_pan_and_frequency_ranges() {
    assert_eq!(gain::check_volume(0), Ok(0));
    assert_eq!(gain::check_volume(-10_000), Ok(-10_000));
    assert_eq!(gain::check_volume(1), Err(DSERR_INVALIDPARAM));
    assert_eq!(gain::check_volume(-10_001), Err(DSERR_INVALIDPARAM));
    assert_eq!(gain::check_pan(10_000), Ok(10_000));
    assert_eq!(gain::check_pan(-10_001), Err(DSERR_INVALIDPARAM));
    assert_eq!(gain::check_frequency(0, 44_100), Ok(44_100));
    assert_eq!(gain::check_frequency(100, 44_100), Ok(100));
    assert_eq!(gain::check_frequency(200_000, 44_100), Ok(200_000));
    assert_eq!(gain::check_frequency(99, 44_100), Err(DSERR_INVALIDPARAM));
    assert_eq!(gain::check_frequency(200_001, 44_100), Err(DSERR_INVALIDPARAM));
}

// ------------------------------------------------------------ the mixer

#[test]
fn steps_and_spans() {
    assert_eq!(mix::step(48_000, 48_000), 1 << 32);
    assert_eq!(mix::step(24_000, 48_000), 1 << 31);
    assert_eq!(mix::step(1, 0), 0);
    assert_eq!(mix::source_frames(480, mix::step(44_100, 48_000)), 440);
    let v = Voice { pos: 10 << 32, frames: 100, looping: true };
    assert_eq!(v.span(1 << 32, 4), 5, "frames 10 to 13 and 14");
    assert_eq!(v.span(1 << 31, 4), 3, "10, 10.5, 11, 11.5 and 12");
    assert_eq!(v.span(1 << 32, 0), 0);
    let mut v = Voice::new(100);
    v.set_frame(250);
    assert_eq!(v.frame(), 99);
}

#[test]
fn matrices_route_and_fold_channels() {
    let m = mix::matrix(1, 2, 1.0, (1.0, 1.0));
    assert_eq!(m.m[0][..2], [1.0, 1.0], "mono at full volume both sides");
    let m = mix::matrix(2, 2, 0.5, (1.0, 0.25));
    assert_eq!((&m.m[0][..2], &m.m[1][..2]), (&[0.5, 0.0][..], &[0.0, 0.125][..]));
    // 5.1 on stereo: centre and back at -3 dB, no LFE.
    let m = mix::matrix(6, 2, 1.0, (1.0, 1.0));
    let h = core::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(m.m[0][..2], [1.0, 0.0]);
    assert_eq!(m.m[2][..2], [h, h]);
    assert_eq!(m.m[3][..2], [0.0, 0.0]);
    assert_eq!(m.m[4][..2], [h, 0.0]);
    assert_eq!(m.m[5][..2], [0.0, h]);
    // 7.1 on 5.1: the sides into the backs.
    let m = mix::matrix(8, 6, 1.0, (1.0, 1.0));
    assert_eq!(m.m[6][..6], [0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    assert_eq!(m.m[3][..6], [0.0, 0.0, 0.0, 1.0, 0.0, 0.0], "LFE to LFE");
    // Stereo on a mono endpoint; mono on 5.1 goes front left and right.
    let m = mix::matrix(2, 1, 1.0, (1.0, 1.0));
    assert_eq!((m.m[0][0], m.m[1][0]), (h, h));
    let m = mix::matrix(1, 6, 1.0, (1.0, 1.0));
    assert_eq!(m.m[0][..6], [1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    // 7 channels on stereo: the back centre into both fronts at -6 dB.
    let m = mix::matrix(7, 2, 1.0, (1.0, 1.0));
    assert_eq!(m.m[6][..2], [0.5, 0.5]);
}

fn i16_frames(samples: &[i16]) -> [u8; 64] {
    let mut b = [0u8; 64];
    for (i, s) in samples.iter().enumerate() {
        b[2 * i..2 * i + 2].copy_from_slice(&s.to_le_bytes());
    }
    b
}

#[test]
fn render_copies_at_the_same_rate() {
    // Stereo 16-bit, 4 frames (and the neighbour read past them).
    let bytes = i16_frames(&[16384, -16384, 8192, 0, 0, 8192, -32768, 32767, 0, 0]);
    let src = Source { sample: Sample::I16, channels: 2, block: 4, bytes: &bytes[..20] };
    let m = mix::matrix(2, 2, 1.0, (1.0, 1.0));
    let mut v = Voice { pos: 0, frames: 4, looping: true };
    let mut out = [0.0f32; 8];
    let r = mix::render(&mut v, 1 << 32, &src, &m, &mut out, 2);
    assert_eq!(r, mix::Rendered { frames: 4, ended: false });
    assert_eq!(out, [0.5, -0.5, 0.25, 0.0, 0.0, 0.25, -1.0, 32767.0 / 32768.0]);
    assert_eq!(v.pos, 0, "looped back to the start");
    // It adds to what is there.
    let mut v = Voice { pos: 0, frames: 4, looping: true };
    mix::render(&mut v, 1 << 32, &src, &m, &mut out, 2);
    assert_eq!(out[0], 1.0);
}

#[test]
fn render_resamples_and_interpolates() {
    // Mono 16-bit at half the endpoint's rate: each frame twice, the
    // second time half way to the next.
    let bytes = i16_frames(&[0, 16384, 0, 0]);
    let src = Source { sample: Sample::I16, channels: 1, block: 2, bytes: &bytes[..8] };
    let m = mix::matrix(1, 1, 1.0, (1.0, 1.0));
    let mut v = Voice { pos: 0, frames: 4, looping: true };
    assert_eq!(v.span(1 << 31, 4), 3);
    let mut out = [0.0f32; 4];
    mix::render(&mut v, 1 << 31, &src, &m, &mut out, 1);
    assert_eq!(out, [0.0, 0.25, 0.5, 0.25]);
    assert_eq!(v.pos, 2 << 32);
}

#[test]
fn a_one_shot_buffer_stops_at_its_end() {
    let bytes = i16_frames(&[100, 200, 300, 0]);
    let src = Source { sample: Sample::I16, channels: 1, block: 2, bytes: &bytes[..8] };
    let m = mix::matrix(1, 1, 1.0, (1.0, 1.0));
    let mut v = Voice { pos: 1 << 32, frames: 3, looping: false };
    let mut out = [0.0f32; 5];
    let r = mix::render(&mut v, 1 << 32, &Source { bytes: &bytes[2..8], ..src }, &m, &mut out, 1);
    assert_eq!(r, mix::Rendered { frames: 2, ended: true });
    assert_eq!(out[2..], [0.0, 0.0, 0.0]);
    assert_eq!(v.pos, 0, "back at the start");
    // Ending exactly at the last output frame.
    let mut v = Voice { pos: 0, frames: 3, looping: false };
    let mut out = [0.0f32; 3];
    assert_eq!(mix::render(&mut v, 1 << 32, &src, &m, &mut out, 1), mix::Rendered { frames: 3, ended: true });
}

#[test]
fn caps_report_software_mixing() {
    let c = caps::device();
    assert_eq!(c.size, 96);
    assert_eq!(c.flags & DSCAPS_EMULDRIVER, 0, "Bink reads this bit");
    assert_eq!(c.flags, 0xF1F);
    assert_eq!((c.min_secondary_sample_rate, c.max_secondary_sample_rate, c.primary_buffers), (100, 200_000, 1));
    assert_eq!(c.max_hw_mixing_all_buffers, 0);
    assert_eq!(caps::speaker_config(2), DSSPEAKER_STEREO);
    assert_eq!(caps::speaker_config(6), DSSPEAKER_5POINT1_BACK);
    assert_eq!(caps::speaker_config(3), DSSPEAKER_STEREO);
}
