//! Host tests of the client half's logic (D483 to D486): formats, the
//! client's checks and states, the render buffer's sequencing, the
//! services, the clock, the stream volume and operation 114's records.

extern crate std;

use std::vec::Vec;

use nt_types::abi::Plain;

use crate::client::{self, Client, ClientState, Engine, Phase, Release, ResetAction, Service};
use crate::device::Flow;
use crate::format::{self, Encoding, Malformed, Support, Wave};
use crate::guid;
use crate::hr;
use crate::stream;
use crate::table::{self, DeviceFormat};

/// `c`'s bytes in the client object.
fn state_bytes(c: &Client) -> [u8; client::STATE_SIZE] {
    let mut b = [0u8; client::STATE_SIZE];
    ClientState::from(c).write_to(&mut b);
    b
}

/// The client the object's bytes `b` hold.
fn from_bytes(b: &[u8]) -> Client {
    Client::from(ClientState::read_from(b).unwrap())
}

/// A WAVEFORMATEX(TENSIBLE)'s bytes. `ext` adds the extensible part with
/// `valid`, `mask` and the float or PCM subformat.
fn wfx(tag: u16, ch: u16, rate: u32, bits: u16, ext: Option<(u16, u32, bool)>) -> Vec<u8> {
    let align = ch * bits / 8;
    let mut b = Vec::new();
    b.extend_from_slice(&tag.to_le_bytes());
    b.extend_from_slice(&ch.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b.extend_from_slice(&align.to_le_bytes());
    b.extend_from_slice(&bits.to_le_bytes());
    match ext {
        None => b.extend_from_slice(&0u16.to_le_bytes()),
        Some((valid, mask, float)) => {
            b.extend_from_slice(&22u16.to_le_bytes());
            b.extend_from_slice(&valid.to_le_bytes());
            b.extend_from_slice(&mask.to_le_bytes());
            b.extend_from_slice(if float { &guid::SUBTYPE_IEEE_FLOAT } else { &guid::SUBTYPE_PCM });
        }
    }
    b
}

fn plain(tag: u16, ch: u16, rate: u32, bits: u16) -> Vec<u8> {
    wfx(tag, ch, rate, bits, None)
}

fn ext(ch: u16, rate: u32, bits: u16, valid: u16, mask: u32, float: bool) -> Vec<u8> {
    wfx(0xFFFE, ch, rate, bits, Some((valid, mask, float)))
}

const STEREO: Wave = Wave { encoding: Encoding::Float, channels: 2, rate: 48_000, bits: 32, valid: 32, mask: Some(3) };

#[test]
fn formats_parse_plain_and_extensible() {
    let w = format::parse(&plain(1, 2, 44_100, 16)).unwrap();
    assert_eq!(w, Wave { encoding: Encoding::Pcm, channels: 2, rate: 44_100, bits: 16, valid: 16, mask: None });
    assert_eq!((w.block_align(), w.avg_bytes()), (4, 176_400));
    let w = format::parse(&ext(2, 48_000, 32, 32, 3, true)).unwrap();
    assert_eq!(w, STEREO);
    let w = format::parse(&ext(2, 48_000, 32, 24, 3, false)).unwrap();
    assert_eq!((w.encoding, w.bits, w.valid), (Encoding::Pcm, 32, 24));
    // More speakers than channels: the lowest are kept (FL FR FC -> FL FR).
    assert_eq!(format::parse(&ext(2, 48_000, 32, 32, 7, true)).unwrap().mask, Some(3));
    assert_eq!(format::parse(&ext(2, 48_000, 32, 32, 0, true)).unwrap().mask, Some(0));
    // Fewer: the service's order (D517, r4 `maskfl`).
    assert_eq!(format::parse(&ext(2, 48_000, 32, 32, 1, true)).unwrap().mask, Some(0));
    // nBlockAlign is not read (D517, r4 `fs-bad-align`).
    let mut align = plain(1, 2, 48_000, 16);
    align[12] = 3;
    assert_eq!(format::parse(&align).map(|w| w.block_align()), Ok(4));
    // Not PCM or float: read, but Other.
    assert_eq!(format::parse(&plain(2, 2, 48_000, 16)).unwrap().encoding, Encoding::Other);
    let mut other = ext(2, 48_000, 16, 16, 3, false);
    other[24] = 0x55;
    assert_eq!(format::parse(&other).unwrap().encoding, Encoding::Other);
    // How much to read.
    assert_eq!(format::size_to_read(&ext(2, 48_000, 32, 32, 3, true)[..18]), 40);
    assert_eq!(format::size_to_read(&plain(1, 2, 48_000, 16)), 18);
    let mut cb0 = ext(2, 48_000, 32, 32, 3, true);
    cb0[16] = 0;
    assert_eq!(format::size_to_read(&cb0[..18]), 18);
    assert_eq!(format::size_to_read(&[0u8; 4]), 18);
}

#[test]
fn malformed_formats_are_refused() {
    let bad = |b: Vec<u8>| assert_eq!(format::parse(&b), Err(Malformed::Invalid));
    bad(Vec::new());
    bad(plain(1, 2, 48_000, 16)[..17].to_vec());
    bad(plain(1, 0, 48_000, 16));
    bad(plain(1, 2, 0, 16));
    bad(plain(1, 2, 48_000, 12));
    bad(plain(3, 2, 48_000, 0));
    // Extensible: valid bits 0 or above the container.
    bad(ext(2, 48_000, 32, 0, 3, true));
    bad(ext(2, 48_000, 16, 24, 3, false));
    // cbSize below 22, or the extension missing: E_INVALIDARG (D517, r4
    // `fs-ext-cb0`).
    let mut cb0 = ext(2, 48_000, 32, 32, 3, true);
    cb0[16] = 0;
    assert_eq!(format::parse(&cb0), Err(Malformed::Extensible));
    assert_eq!(format::parse(&ext(2, 48_000, 32, 32, 3, true)[..39]), Err(Malformed::Extensible));
    // nAvgBytesPerSec that is not the rate's: inconsistent (r4 `fs-bad-bps`).
    let mut avg = plain(1, 2, 48_000, 16);
    avg[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert!(matches!(format::parse(&avg), Err(Malformed::Inconsistent(w)) if w.rate == 48_000 && w.bits == 16));
}

#[test]
fn the_mix_format_is_float_at_48000_with_the_device_s_channels() {
    assert_eq!(format::mix(2), STEREO);
    assert_eq!(format::mix(0).channels, 2, "no device format");
    assert_eq!(format::mix(3).channels, 2, "the service's 3-channel layout is not Windows' order");
    assert_eq!((format::mix(6).channels, format::mix(6).mask), (6, Some(0x3F)));
    assert_eq!((format::mix(8).channels, format::mix(8).mask), (8, Some(0x63F)));
    assert_eq!(format::mix(1).mask, Some(0x4));
    let b = STEREO.extensible();
    assert_eq!(&b[..2], &0xFFFEu16.to_le_bytes());
    assert_eq!(u16::from_le_bytes([b[16], b[17]]), 22);
    assert_eq!(&b[24..40], &guid::SUBTYPE_IEEE_FLOAT);
    assert_eq!(format::parse(&b), Ok(STEREO), "it reads back");
    let pcm = Wave { encoding: Encoding::Pcm, bits: 16, valid: 16, ..STEREO };
    assert_eq!(&pcm.extensible()[24..40], &guid::SUBTYPE_PCM);
}

/// Every byte of the WAVEFORMATEXTENSIBLE GetMixFormat and the closest
/// match give, against the bytes `wfx` lays out by hand (`nBlockAlign` at
/// 12 included, which `parse` never reads back).
#[test]
fn the_extensible_bytes_are_mmregs_layout() {
    assert_eq!(STEREO.extensible().to_vec(), ext(2, 48_000, 32, 32, 3, true));
    let pcm = Wave { encoding: Encoding::Pcm, channels: 6, rate: 44_100, bits: 24, valid: 24, mask: None };
    assert_eq!(pcm.extensible().to_vec(), ext(6, 44_100, 24, 24, 0x3F, false), "no mask: the speaker mask");
}

#[test]
fn shared_mode_supports_the_mix_rate_and_channels_in_any_engine_representation() {
    // D517, from native run r4's `fs-shared-*` lines.
    let ok = |b: Vec<u8>| assert_eq!(format::shared_support(format::parse(&b), &STEREO), Support::Exact);
    ok(ext(2, 48_000, 32, 32, 3, true));
    ok(plain(3, 2, 48_000, 32));
    ok(plain(1, 2, 48_000, 16));
    ok(ext(2, 48_000, 16, 16, 3, false));
    ok(plain(1, 2, 48_000, 8));
    ok(ext(2, 48_000, 24, 24, 3, false));
    ok(ext(2, 48_000, 32, 24, 3, false));
    // Any mask: FL FR FC, none, FL alone.
    ok(ext(2, 48_000, 32, 32, 7, true));
    ok(ext(2, 48_000, 32, 32, 0, true));
    ok(ext(2, 48_000, 32, 32, 1, true));
    // 64-bit float is answered S_OK (Initialize refuses it).
    ok(plain(3, 2, 48_000, 64));
    // A bad nBlockAlign is not read.
    let mut align = plain(1, 2, 48_000, 16);
    align[12] = 3;
    ok(align);
    // Anything else similar: the mix format itself is the closest match.
    let mut avg = plain(1, 2, 48_000, 16);
    avg[8..12].copy_from_slice(&1u32.to_le_bytes());
    for b in [
        plain(1, 2, 44_100, 16),
        plain(3, 2, 44_100, 32),
        plain(1, 1, 48_000, 16),
        ext(6, 48_000, 32, 32, 0x3F, true),
        plain(1, 1, 22_050, 8),
        ext(2, 96_000, 32, 32, 3, true),
        avg,
    ] {
        assert_eq!(format::shared_support(format::parse(&b), &STEREO), Support::Closest(STEREO));
    }
    // Nothing similar.
    for b in [plain(2, 2, 48_000, 16), plain(1, 0, 48_000, 16)] {
        assert_eq!(format::shared_support(format::parse(&b), &STEREO), Support::Unsupported);
    }
    let mut cb0 = ext(2, 48_000, 32, 32, 3, true);
    cb0[16] = 0;
    assert_eq!(format::shared_support(format::parse(&cb0), &STEREO), Support::Invalid);
}

#[test]
fn is_format_supported_checks_pointers_and_modes() {
    let w = || Some(format::parse(&ext(2, 48_000, 32, 32, 3, true)));
    assert_eq!(format::is_format_supported(0, None, true, &STEREO), Err(hr::E_POINTER));
    assert_eq!(format::is_format_supported(0, w(), false, &STEREO), Err(hr::E_POINTER));
    assert_eq!(format::is_format_supported(1, w(), false, &STEREO), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    // D517: an unknown mode is AUDCLNT_E_UNSUPPORTED_FORMAT, with or without
    // a closest-match pointer (r4 `fs-bad-mode`, `m9_wasapi`'s `a bad mode`).
    assert_eq!(format::is_format_supported(2, w(), true, &STEREO), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(format::is_format_supported(2, w(), false, &STEREO), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(format::is_format_supported(u32::MAX, w(), true, &STEREO), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(format::is_format_supported(0, w(), true, &STEREO), Ok(Support::Exact));
}

#[test]
fn initialize_accepts_the_supported_formats_or_any_with_autoconvert() {
    let mix = STEREO;
    let unordered = Wave { mask: None, ..mix };
    let s16_44 = format::parse(&plain(1, 2, 44_100, 16));
    assert_eq!(format::initialize_format(s16_44, &mix, false), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(format::initialize_format(s16_44, &mix, true), s16_44.map_err(|_| 0));
    // The mix rate and channels open in the mix format's order, whatever
    // the mask (D517).
    assert_eq!(format::initialize_format(Ok(mix), &mix, false), Ok(unordered));
    for m in [0, 1, 7] {
        assert_eq!(
            format::initialize_format(format::parse(&ext(2, 48_000, 32, 32, m, true)), &mix, false),
            Ok(unordered)
        );
    }
    assert_eq!(format::initialize_format(Err(Malformed::Invalid), &mix, true), Err(hr::E_INVALIDARG));
    assert_eq!(format::initialize_format(Err(Malformed::Extensible), &mix, true), Err(hr::E_INVALIDARG));
    let adpcm = format::parse(&plain(2, 2, 48_000, 16));
    assert_eq!(format::initialize_format(adpcm, &mix, true), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    // 64-bit float: refused with and without AUTOCONVERTPCM (r4 `init-*-f64`).
    let f64_ = format::parse(&plain(3, 2, 48_000, 64));
    assert_eq!(format::initialize_format(f64_, &mix, false), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(format::initialize_format(f64_, &mix, true), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    // An inconsistent rate: only with AUTOCONVERTPCM.
    let mut avg = plain(1, 2, 48_000, 16);
    avg[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(format::initialize_format(format::parse(&avg), &mix, false), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert!(format::initialize_format(format::parse(&avg), &mix, true).is_ok());
    let w = format::parse(&plain(1, 2, 44_100, 16)).unwrap();
    assert_eq!(
        w.op114(1 << 32),
        Some([1, 16, 16, 2, 44_100, 1 << 32]),
        "operation 114's slots, no mask for a plain WAVEFORMATEX"
    );
    assert_eq!(STEREO.op114(1 << 32), Some([3, 32, 32, 2, 48_000, 3]));
    assert_eq!(format::parse(&plain(2, 2, 48_000, 16)).unwrap().op114(0), None);
}

#[test]
fn durations_and_frames_round_down() {
    assert_eq!(client::frames_for(0, 48_000), 0);
    assert_eq!(client::frames_for(-1, 48_000), 0);
    assert_eq!(client::frames_for(i64::MIN, 48_000), 0);
    assert_eq!(client::frames_for(2_000_000, 48_000), 9600);
    // D517: r4 `init-mix-20000001 0x0 frames=96000`.
    assert_eq!(client::frames_for(20_000_001, 48_000), 96_000);
    assert_eq!(client::frames_for(1, 48_000), 0, "a part of a frame is not a frame");
    assert_eq!(client::frames_for(2_000_001, 44_100), 8820);
    assert_eq!(client::frames_for(i64::MAX, 384_000), u32::MAX, "saturates");
    assert_eq!(client::hns_for(1024, 48_000), 213_334);
    assert_eq!(client::hns_for(1024, 44_100), 232_200);
    assert_eq!(client::hns_for(48_000, 48_000), 10_000_000);
    assert_eq!(client::convert_up(1024, 48_000, 44_100), 941);
    assert_eq!(client::convert_up(1024, 44_100, 48_000), 1115);
    assert_eq!(client::convert_down(1024, 44_100, 48_000), 1114);
    assert_eq!(client::convert_down(5, 0, 48_000), 5, "no source rate");
}

#[test]
fn the_engine_period_is_the_device_s_buffer() {
    let e = Engine::of(Some(DeviceFormat { channels: 2, rate: 48_000, buffer_frames: 1024 }));
    assert_eq!(e.period_hns(), 213_334);
    assert_eq!(e.period_frames(48_000), 1024);
    assert_eq!(e.period_frames(44_100), 941);
    assert_eq!(e.min_buffer_frames(48_000), 2048);
    assert_eq!(e.capacity(0, 48_000), 2048);
    assert_eq!(e.capacity(2_000_000, 48_000), 9600);
    assert_eq!(e.capacity(-5, 48_000), 2048);
    assert_eq!(e.buffer_limits(48_000), (426_667, 20_000_000));
    // The buffer the service's devices have (D939, D1600): Windows' 10 ms period.
    let windows = Engine::of(Some(DeviceFormat { channels: 2, rate: 48_000, buffer_frames: 480 }));
    assert_eq!(windows.period_hns(), 100_000);
    assert_eq!(windows.period_frames(44_100), 441);
    assert_eq!(windows.min_buffer_frames(48_000), 960);
    assert_eq!(windows.buffer_limits(48_000), (200_000, 20_000_000));
    let none = Engine::of(None);
    assert_eq!((none.buffer_frames, none.rate), (480, 48_000));
    assert_eq!(none.period_hns(), 100_000);
    let slow = Engine::of(Some(DeviceFormat { channels: 2, rate: 44_100, buffer_frames: 1024 }));
    assert_eq!(slow.period_hns(), 232_200);
    assert_eq!(slow.min_buffer_frames(48_000), 2230);
}

#[test]
fn device_formats_parse_from_endpoint_records() {
    let mut b = std::vec![0u8; table::ENDPOINT];
    b[36..40].copy_from_slice(&2u32.to_le_bytes());
    b[40..44].copy_from_slice(&48_000u32.to_le_bytes());
    b[44..48].copy_from_slice(&1024u32.to_le_bytes());
    assert_eq!(table::device_format(&b), Some(DeviceFormat { channels: 2, rate: 48_000, buffer_frames: 1024 }));
    assert_eq!(table::device_format(&b[..47]), None, "short");
    b[40..44].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(table::device_format(&b), None, "no rate");
}

#[test]
fn initialize_checks_come_in_order() {
    use client::STREAMFLAGS_SRC_DEFAULT_QUALITY as SRC;
    use client::{STREAMFLAGS_AUTOCONVERTPCM as AUTO, STREAMFLAGS_EVENTCALLBACK as EV};
    let refuse = |h| Err(client::Refusal { hr: h, log_flag: false });
    assert_eq!(client::initialize_checks(true, false, 9, 0x1, -1), refuse(hr::AUDCLNT_E_ALREADY_INITIALIZED));
    assert_eq!(client::initialize_checks(false, false, 9, 0x1, -1), refuse(hr::E_POINTER));
    assert_eq!(client::initialize_checks(false, true, 9, 0, 0), refuse(hr::E_INVALIDARG));
    // D517: exclusive mode is AUDCLNT_E_UNSUPPORTED_FORMAT (r4 `m9_wasapi`).
    assert_eq!(client::initialize_checks(false, true, 1, 0, 0), refuse(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    // An unknown bit: AUDCLNT_E_INVALID_STREAM_FLAG (r4 `init-mix-badflag`).
    for f in [0x1, 0x0100_0000] {
        assert_eq!(client::initialize_checks(false, true, 0, EV | f, 0), refuse(hr::AUDCLNT_E_INVALID_STREAM_FLAG));
    }
    // The left-out flags: E_INVALIDARG, logged.
    for f in [client::STREAMFLAGS_LOOPBACK, client::STREAMFLAGS_RATEADJUST] {
        assert_eq!(
            client::initialize_checks(false, true, 0, EV | f, 0),
            Err(client::Refusal { hr: hr::E_INVALIDARG, log_flag: true }),
            "{f:#x}"
        );
    }
    // SRC_DEFAULT_QUALITY alone (r4 `init-src-only-*`), a negative duration
    // (r4 `init-mix-negative`).
    assert_eq!(client::initialize_checks(false, true, 0, SRC, 0), refuse(hr::E_INVALIDARG));
    assert_eq!(client::initialize_checks(false, true, 0, 0, -1), refuse(hr::E_INVALIDARG));
    assert_eq!(client::initialize_checks(false, true, 0, SRC | AUTO, 0), Ok(()));
    assert_eq!(client::initialize_checks(false, true, 0, client::ACCEPTED_FLAGS, 0), Ok(()));
    assert_eq!(client::initialize_checks(false, true, 0, 0, 0), Ok(()));
    let e = Engine::of(None);
    let s16 = format::parse(&plain(1, 2, 44_100, 16));
    assert_eq!(client::initialize_open(s16, &STEREO, 0, 0, &e), Err(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    let (w, cap) = client::initialize_open(s16, &STEREO, AUTO, 0, &e).unwrap();
    assert_eq!((w.rate, cap), (44_100, 882));
    assert_eq!(
        client::initialize_open(Ok(STEREO), &STEREO, 0, 2_000_000, &e),
        Ok((Wave { mask: None, ..STEREO }, 9600))
    );
}

#[test]
fn client3_and_client2_checks() {
    assert_eq!(client::shared_stream_checks(client::STREAMFLAGS_EVENTCALLBACK, 1024, 1024), Ok(()));
    assert_eq!(client::shared_stream_checks(0, 1024, 1024), Ok(()));
    assert_eq!(client::shared_stream_checks(client::STREAMFLAGS_AUTOCONVERTPCM, 1024, 1024), Err(hr::E_INVALIDARG));
    assert_eq!(client::shared_stream_checks(0, 1023, 1024), Err(hr::AUDCLNT_E_INVALID_DEVICE_PERIOD));
    assert_eq!(client::shared_stream_checks(0, 2048, 1024), Err(hr::AUDCLNT_E_INVALID_DEVICE_PERIOD));
    assert_eq!(client::client_properties(false, 16, 0, 1), Ok(()));
    assert_eq!(client::client_properties(false, 12, 0, 0), Ok(()));
    assert_eq!(client::client_properties(true, 16, 0, 0), Err(hr::AUDCLNT_E_ALREADY_INITIALIZED));
    for size in [0, 8, 13, 20, u32::MAX] {
        assert_eq!(client::client_properties(false, size, 0, 0), Err(hr::E_INVALIDARG), "{size}");
    }
    assert_eq!(client::client_properties(false, 16, 1, 0), Err(hr::AUDCLNT_E_ENDPOINT_OFFLOAD_NOT_CAPABLE));
    assert_eq!(client::client_properties(false, 16, 0, 4), Err(hr::E_INVALIDARG), "ambisonics");
}

fn ready(flags: u32) -> Client {
    let mut c = Client::default();
    c.initialized_with(flags, 2);
    c
}

#[test]
fn an_uninitialized_client_answers_not_initialized() {
    let mut c = Client::default();
    assert!(!c.initialized());
    let ni = Some(hr::AUDCLNT_E_NOT_INITIALIZED);
    assert_eq!(c.query().err(), ni);
    assert_eq!(c.start().err(), ni);
    assert_eq!(c.stop().err(), ni);
    assert_eq!(c.reset().err(), ni);
    assert_eq!(c.set_event(0x44).err(), ni);
    assert_eq!(c.service(&guid::IID_IAUDIORENDERCLIENT, Flow::Render).err(), ni);
    assert_eq!(c.set_channel_volume(0, 0.5).err(), ni);
    assert_eq!(c.channel_volume(0).err(), ni);
    assert_eq!(c.all_volumes(0).err(), ni);
    c.stopped();
    assert_eq!(c.phase, Phase::Uninitialized, "Stop's bookkeeping never initialises");
}

#[test]
fn start_stop_reset_follow_the_pages() {
    let ev = client::STREAMFLAGS_EVENTCALLBACK;
    let mut c = ready(ev);
    assert_eq!(c.start(), Err(hr::AUDCLNT_E_EVENTHANDLE_NOT_SET));
    assert_eq!(c.set_event(0), Err(hr::E_INVALIDARG));
    assert_eq!(c.set_event(0x44), Ok(()));
    c.event_set = true;
    assert_eq!(c.reset(), Ok(ResetAction::AlreadyReset), "fresh: already reset");
    assert_eq!(c.stop(), Ok(false), "S_FALSE");
    assert_eq!(c.start(), Ok(()));
    c.started();
    assert_eq!(c.start(), Err(hr::AUDCLNT_E_NOT_STOPPED));
    assert_eq!(c.reset(), Err(hr::AUDCLNT_E_NOT_STOPPED));
    assert_eq!(c.stop(), Ok(true));
    c.stopped();
    assert_eq!(c.reset(), Ok(ResetAction::Reset));
    c.reset_done();
    assert_eq!(c.reset(), Ok(ResetAction::AlreadyReset));
    assert!(!c.started);
    // Without the flag, an event is not expected.
    let p = ready(0);
    assert_eq!(p.set_event(0x44), Err(hr::AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED));
    assert_eq!(p.start(), Ok(()));
    // Reset while a packet is out.
    let mut q = ready(0);
    q.check_out(16, 100, 0).unwrap();
    assert_eq!(q.reset(), Err(hr::AUDCLNT_E_BUFFER_OPERATION_PENDING));
}

#[test]
fn the_render_buffer_is_sequenced() {
    let mut c = ready(0);
    // GetBuffer(0): nothing checked out, no free space read.
    assert_eq!(c.get_buffer(0), Ok(false));
    assert_eq!(c.release_buffer(0, 0), Ok(Release::Nothing));
    assert_eq!(c.release_buffer(16, 0), Err(hr::AUDCLNT_E_OUT_OF_ORDER), "release without get");
    assert_eq!(c.get_buffer(16), Ok(true));
    assert_eq!(c.check_out(101, 100, 0), Err(hr::AUDCLNT_E_BUFFER_TOO_LARGE));
    assert_eq!(c.check_out(17, 100, 84), Err(hr::AUDCLNT_E_BUFFER_TOO_LARGE), "free space is capacity - padding");
    assert_eq!(c.check_out(16, 100, 84), Ok(()));
    assert_eq!(c.checkout, 16);
    assert_eq!(c.get_buffer(16), Err(hr::AUDCLNT_E_OUT_OF_ORDER));
    assert_eq!(c.get_buffer(0), Err(hr::AUDCLNT_E_OUT_OF_ORDER), "a packet is in effect");
    assert_eq!(c.release_buffer(17, 0), Err(hr::AUDCLNT_E_INVALID_SIZE));
    assert_eq!(c.release_buffer(16, 0x80), Err(hr::E_INVALIDARG));
    assert_eq!(c.release_buffer(16, 0x1), Err(hr::E_INVALIDARG), "DATA_DISCONTINUITY is capture's");
    assert_eq!(c.checkout, 16, "refusals keep the packet");
    assert_eq!(c.release_buffer(8, client::BUFFERFLAGS_SILENT), Ok(Release::Write { frames: 8, silent: true }));
    assert_eq!(c.checkout, 0);
    assert!(c.dirty);
    // Release 0 frames of a nonzero packet: unused.
    c.check_out(10, 100, 0).unwrap();
    assert_eq!(c.release_buffer(0, 0), Ok(Release::Nothing));
    assert_eq!(c.checkout, 0);
    c.check_out(10, 100, 0).unwrap();
    assert_eq!(c.release_buffer(10, 0), Ok(Release::Write { frames: 10, silent: false }));
    // Invalidated.
    c.check_out(4, 100, 0).unwrap();
    c.invalidated = true;
    assert_eq!(c.release_buffer(4, 0), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
    assert_eq!(c.checkout, 0, "the packet is gone with the stream");
    assert_eq!(c.get_buffer(4), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
}

#[test]
fn an_invalidated_client_answers_device_invalidated_but_stops() {
    let mut c = ready(client::STREAMFLAGS_EVENTCALLBACK);
    c.event_set = true;
    c.started();
    c.invalidated = true;
    let inv = Some(hr::AUDCLNT_E_DEVICE_INVALIDATED);
    assert_eq!(c.query().err(), inv);
    assert_eq!(c.start().err(), inv);
    assert_eq!(c.service(&guid::IID_IAUDIOCLOCK, Flow::Render).err(), inv);
    assert_eq!(c.set_channel_volume(0, 0.5).err(), inv);
    assert_eq!(c.stop(), Ok(true));
    c.stopped();
    assert_eq!(c.reset().err(), inv);
    assert_eq!(c.set_event(0x44), Err(hr::E_UNEXPECTED), "D517: one event per client");
    c.event_set = false;
    assert_eq!(c.set_event(0x44), Ok(()), "a client may still be woken");
    // D517: once set, a second call is E_UNEXPECTED (r4
    // `render-seteventhandle-again`).
    c.event_set = true;
    assert_eq!(c.set_event(0x44), Err(hr::E_UNEXPECTED));
    assert_eq!(c.set_event(0), Err(hr::E_INVALIDARG), "NULL first");
}

#[test]
fn services_by_iid_and_flow() {
    assert_eq!(client::service(&guid::IID_IAUDIORENDERCLIENT, Flow::Render), Ok(Service::Render));
    assert_eq!(client::service(&guid::IID_IAUDIORENDERCLIENT, Flow::Capture), Err(hr::AUDCLNT_E_WRONG_ENDPOINT_TYPE));
    assert_eq!(client::service(&guid::IID_IAUDIOCAPTURECLIENT, Flow::Render), Err(hr::AUDCLNT_E_WRONG_ENDPOINT_TYPE));
    assert_eq!(client::service(&guid::IID_IAUDIOCAPTURECLIENT, Flow::Capture), Ok(Service::Capture), "D488 item 1");
    assert_eq!(client::service(&guid::IID_IAUDIOCLOCK, Flow::Capture), Ok(Service::Clock));
    assert_eq!(client::service(&guid::IID_IAUDIOSTREAMVOLUME, Flow::Render), Ok(Service::StreamVolume));
    for flow in [Flow::Render, Flow::Capture] {
        for (g, want) in [
            (guid::IID_ISIMPLEAUDIOVOLUME, Service::SimpleVolume),
            (guid::IID_ICHANNELAUDIOVOLUME, Service::ChannelVolume),
            (guid::IID_IAUDIOSESSIONCONTROL, Service::SessionControl),
        ] {
            assert_eq!(client::service(&g, flow), Ok(want), "D489 item 9");
        }
        // IAudioSessionControl2 is reached by QueryInterface, as IAudioClock2.
        assert_eq!(client::service(&guid::IID_IAUDIOSESSIONCONTROL2, flow), Err(hr::E_NOINTERFACE));
    }
    for g in [guid::IID_IAUDIOCLOCK2, guid::IID_IUNKNOWN, guid::IID_IAUDIOCLIENT] {
        assert_eq!(client::service(&g, Flow::Render), Err(hr::E_NOINTERFACE));
    }
    // D517: r4 `render-getservice-clockadj 0x80070057 null`.
    assert_eq!(client::service(&guid::IID_IAUDIOCLOCKADJUSTMENT, Flow::Render), Err(hr::E_INVALIDARG));
}

#[test]
fn a_second_initialize_leaves_the_state_native_run_r8_showed() {
    // D526: r8 `replay-again-only`, `replay-again-null`, `replay-exact`.
    let mut c = Client::default();
    // Calls refused before Initialize leave nothing (`replay-no-again`,
    // `replay-buffersize-only`); neither does a refused first Initialize.
    assert_eq!(c.query(), Err(hr::AUDCLNT_E_NOT_INITIALIZED));
    assert_eq!(c.latency(), Err(hr::AUDCLNT_E_NOT_INITIALIZED));
    assert_eq!(c.check_initialize(false, 0, 0, 0).map_err(|r| r.hr), Err(hr::E_POINTER));
    assert!(!c.again);
    assert_eq!(c.check_initialize(true, 0, 0, 2_000_000), Ok(()));
    assert!(!c.again);
    c.initialized_with(0, 2);
    // Between the two Initialize calls the client is clean
    // (`replay-steps-early-*`).
    assert_eq!(c.latency(), Ok(()));
    assert_eq!(c.service(&guid::IID_ISIMPLEAUDIOVOLUME, Flow::Render), Ok(Service::SimpleVolume));
    assert_eq!(c.service(&guid::IID_IAUDIOCLOCKADJUSTMENT, Flow::Render), Err(hr::E_INVALIDARG));
    // The second, with the same arguments or a NULL format.
    for format_given in [true, false] {
        let mut d = c;
        assert_eq!(
            d.check_initialize(format_given, 0, 0, 2_000_000).map_err(|r| r.hr),
            Err(hr::AUDCLNT_E_ALREADY_INITIALIZED)
        );
        assert!(d.again, "{format_given}");
        assert_eq!(from_bytes(&state_bytes(&d)), d, "the bit is kept");
        // Changed: the latency and two services.
        assert_eq!(d.latency(), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
        assert_eq!(d.service(&guid::IID_ISIMPLEAUDIOVOLUME, Flow::Render), Err(hr::AUDCLNT_E_NOT_INITIALIZED));
        assert_eq!(d.service(&guid::IID_IAUDIOCLOCKADJUSTMENT, Flow::Render), Err(hr::AUDCLNT_E_NOT_INITIALIZED));
        // Unchanged: the stream lives (GetBufferSize, GetCurrentPadding),
        // SetEventHandle, Reset, the other services.
        assert!(!d.invalidated);
        assert_eq!(d.query(), Ok(()));
        assert_eq!(d.set_event(0x44), Err(hr::AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED));
        assert_eq!(d.reset(), Ok(ResetAction::AlreadyReset));
        assert_eq!(d.service(&guid::IID_IAUDIOCAPTURECLIENT, Flow::Render), Err(hr::AUDCLNT_E_WRONG_ENDPOINT_TYPE));
        assert_eq!(d.service(&guid::IID_IUNKNOWN, Flow::Render), Err(hr::E_NOINTERFACE));
        assert_eq!(d.service(&guid::IID_IAUDIORENDERCLIENT, Flow::Render), Ok(Service::Render));
        // Kept by a Reset (`replay-exact`: Reset, then the services) and
        // by a third Initialize.
        d.reset_done();
        assert_eq!(d.service(&guid::IID_ISIMPLEAUDIOVOLUME, Flow::Render), Err(hr::AUDCLNT_E_NOT_INITIALIZED));
        assert_eq!(d.check_initialize(true, 0, 0, 0).map_err(|r| r.hr), Err(hr::AUDCLNT_E_ALREADY_INITIALIZED));
        assert_eq!(d.latency(), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
        // An invalidated stream answers as before.
        d.invalidated = true;
        assert_eq!(d.service(&guid::IID_ISIMPLEAUDIOVOLUME, Flow::Render), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
    }
}

#[test]
fn the_clock_is_monotonic_within_an_epoch_and_counts_bytes() {
    let mut c = ready(0);
    assert_eq!(c.position(0, 100), 100);
    assert_eq!(c.position(0, 90), 100, "never steps back");
    assert_eq!(c.position(0, 150), 150);
    assert_eq!(c.position(1, 0), 0, "a new epoch starts again");
    assert_eq!(c.position(1, 7), 7);
    c.reset_done();
    assert_eq!(c.last_position, 0);
    assert_eq!(client::clock_frequency(&STEREO), 384_000);
    assert_eq!(client::clock_bytes(10, &STEREO), 80);
    assert_eq!(client::clock_bytes(u64::MAX, &STEREO), u64::MAX, "saturates");
    let s16 = Wave { encoding: Encoding::Pcm, rate: 44_100, bits: 16, valid: 16, ..STEREO };
    assert_eq!(client::clock_frequency(&s16), 176_400);
}

#[test]
fn stream_volumes_check_indices_levels_and_counts() {
    let mut c = ready(0);
    assert_eq!(c.factors(), None, "all 1.0: no factors");
    assert_eq!(c.set_channel_volume(0, 0.5), Ok(()));
    assert_eq!(c.channel_volume(0), Ok(0.5));
    assert_eq!(c.factors(), Some(&[0.5, 1.0][..]));
    for (i, l) in [(2, 0.5), (u32::MAX, 0.5), (0, 1.5), (0, -0.1), (0, f32::NAN), (1, f32::INFINITY)] {
        assert_eq!(c.set_channel_volume(i, l), Err(hr::E_INVALIDARG), "{i} {l}");
    }
    assert_eq!(c.channel_volume(2), Err(hr::E_INVALIDARG));
    assert_eq!(c.set_all_volumes(&[0.25]), Err(hr::E_INVALIDARG), "wrong count");
    assert_eq!(c.set_all_volumes(&[0.25, 2.0]), Err(hr::E_INVALIDARG), "a level out of range");
    assert_eq!(c.channel_volume(0), Ok(0.5), "a refused SetAllVolumes changes nothing");
    assert_eq!(c.set_all_volumes(&[1.0, 0.0]), Ok(()));
    assert_eq!(c.all_volumes(2), Ok(&[1.0, 0.0][..]));
    assert_eq!(c.all_volumes(3), Err(hr::E_INVALIDARG));
    assert!(client::good_level(0.0) && client::good_level(1.0) && !client::good_level(-0.0 - 1e-9));
}

#[test]
fn the_state_round_trips_through_its_bytes() {
    assert_eq!(from_bytes(&[0u8; client::STATE_SIZE]), Client::default());
    let mut c = ready(client::STREAMFLAGS_EVENTCALLBACK);
    c.event_set = true;
    c.started();
    c.invalidated = true;
    c.checkout = 77;
    c.last_position = 0x0102_0304_0506_0708;
    c.last_epoch = 9;
    c.volumes[1] = 0.25;
    c.again = true;
    assert_eq!(from_bytes(&state_bytes(&c)), c);
    let mut s = ready(0);
    s.stopped();
    assert_eq!(from_bytes(&state_bytes(&s)), s);
}

/// The state's bytes in the client object, every field distinct, against
/// its layout written by hand: phase 0, the flag bits 1, channels 2,
/// checkout 4, the position and epoch 8 and 16, the volumes 24, the held
/// packet 56 to 72, the capture bits 80, zero to 88.
#[test]
fn the_state_has_its_layout_in_the_object() {
    let c = Client {
        phase: Phase::Running,
        event_mode: true,
        event_set: false,
        invalidated: true,
        dirty: false,
        started: true,
        checkout: 0x0A0B_0C0D,
        channels: 6,
        last_position: 0x0102_0304_0506_0708,
        last_epoch: 0x1112_1314_1516_1718,
        volumes: [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0],
        held: 21,
        held_flags: 22,
        held_position: 23,
        held_qpc: 24,
        empty_get: true,
        delivered: false,
        again: true,
    };
    let mut want = [0u8; 88];
    want[0] = 2;
    want[1] = 0b10101;
    want[2..4].copy_from_slice(&6u16.to_le_bytes());
    want[4..8].copy_from_slice(&0x0A0B_0C0Du32.to_le_bytes());
    want[8..16].copy_from_slice(&0x0102_0304_0506_0708u64.to_le_bytes());
    want[16..24].copy_from_slice(&0x1112_1314_1516_1718u64.to_le_bytes());
    for (i, v) in c.volumes.iter().enumerate() {
        want[24 + 4 * i..28 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    want[56..60].copy_from_slice(&21u32.to_le_bytes());
    want[60..64].copy_from_slice(&22u32.to_le_bytes());
    want[64..72].copy_from_slice(&23u64.to_le_bytes());
    want[72..80].copy_from_slice(&24u64.to_le_bytes());
    want[80] = 0b101;
    assert_eq!(client::STATE_SIZE, 88);
    assert_eq!(state_bytes(&c), want);
    assert_eq!(from_bytes(&want), c);
}

#[test]
fn stream_records_parse_at_the_abi_offsets() {
    let mut o = [0u8; stream::OPEN_SIZE];
    o[..8].copy_from_slice(&0x0101u64.to_le_bytes());
    o[8..12].copy_from_slice(&2048u32.to_le_bytes());
    assert_eq!(stream::opened(&o), Some(stream::Opened { id: 0x0101, capacity: 2048 }));
    assert_eq!(stream::opened(&o[..23]), None, "short");
    o[..8].copy_from_slice(&0u64.to_le_bytes());
    assert_eq!(stream::opened(&o), None, "no stream");

    let mut s = [0u8; stream::STATUS_SIZE];
    s[4..8].copy_from_slice(&stream::STATE_INVALIDATED.to_le_bytes());
    s[8..16].copy_from_slice(&3u64.to_le_bytes());
    s[16..20].copy_from_slice(&2048u32.to_le_bytes());
    s[20..24].copy_from_slice(&100u32.to_le_bytes());
    s[24..32].copy_from_slice(&5000u64.to_le_bytes());
    s[32..40].copy_from_slice(&4900u64.to_le_bytes());
    s[72..76].copy_from_slice(&48_000u32.to_le_bytes());
    s[88..96].copy_from_slice(&123_456u64.to_le_bytes());
    let st = stream::status(&s).unwrap();
    assert_eq!(
        (st.state, st.epoch, st.capacity, st.padding, st.written, st.consumed, st.query_time),
        (2, 3, 2048, 100, 5000, 4900, 123_456)
    );
    assert!(st.invalidated());
    assert_eq!(st.device_rate, None, "the format flag is clear");
    s[60] = 1;
    assert_eq!(stream::status(&s).unwrap().device_rate, Some(48_000));
    assert_eq!(stream::status(&s[..135]), None, "short");
}

#[test]
fn call_sites_map_their_statuses() {
    use crate::status::{self, *};
    assert_eq!(status::open_hresult(STATUS_NO_SUCH_DEVICE), Some(hr::AUDCLNT_E_DEVICE_INVALIDATED));
    assert_eq!(status::open_hresult(STATUS_INVALID_BUFFER_SIZE), Some(hr::AUDCLNT_E_BUFFER_SIZE_ERROR));
    assert_eq!(status::open_hresult(STATUS_NOT_SUPPORTED), Some(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(status::open_hresult(STATUS_IO_DEVICE_ERROR), None, "still pending");
    for s in [STATUS_INVALID_HANDLE, STATUS_OBJECT_TYPE_MISMATCH, STATUS_ACCESS_DENIED] {
        assert_eq!(status::event_hresult(s), Some(hr::E_INVALIDARG), "{s:#x}");
    }
    assert_eq!(status::event_hresult(STATUS_SUCCESS), Some(hr::S_OK));
    assert_eq!(status::event_hresult(STATUS_DEVICE_REMOVED), Some(hr::AUDCLNT_E_DEVICE_INVALIDATED));
    assert_eq!(status::format_hresult(STATUS_NO_SUCH_DEVICE), Some(hr::AUDCLNT_E_DEVICE_INVALIDATED));
    assert_eq!(status::format_hresult(STATUS_NOT_SUPPORTED), Some(hr::AUDCLNT_E_UNSUPPORTED_FORMAT));
    assert_eq!(status::hresult(STATUS_NO_SUCH_DEVICE), Some(hr::E_NOTFOUND), "D482's own table is unchanged");
    assert_eq!(status::hresult(STATUS_INVALID_BUFFER_SIZE), None);
}

#[test]
fn capture_packets_are_at_most_a_period_and_a_kept_packet_comes_back() {
    let mut c = ready(0);
    assert_eq!(c.next_packet(0, 480), 0);
    assert_eq!(c.next_packet(100, 480), 100, "a short packet is handed out");
    assert_eq!(c.next_packet(5000, 480), 480, "at most one period (D488 item 2)");
    assert_eq!(c.capture_get(), Ok(client::CaptureGet::Read));
    // Nothing ready: BUFFER_EMPTY; ReleaseBuffer(0) with nothing checked
    // out is S_OK at any time (D517: r4 `capture-release-without-get`).
    assert_eq!(
        c.capture_read(client::CapturePacket { frames: 0, flags: 0, position: 0, qpc: 0 }),
        hr::AUDCLNT_S_BUFFER_EMPTY
    );
    assert_eq!(c.capture_release(0), Ok(()));
    assert_eq!(c.capture_release(0), Ok(()), "two releases of 0 in a row");
    assert_eq!(c.capture_release(480), Err(hr::AUDCLNT_E_OUT_OF_ORDER), "nothing checked out");
    let p =
        client::CapturePacket { frames: 480, flags: client::BUFFERFLAGS_DATA_DISCONTINUITY, position: 960, qpc: 77 };
    assert_eq!(c.capture_read(p), hr::S_OK);
    assert!(c.dirty, "a read makes Reset do something");
    assert_eq!(c.capture_get(), Err(hr::AUDCLNT_E_OUT_OF_ORDER), "GetBuffer twice");
    assert_eq!(c.capture_release(479), Err(hr::AUDCLNT_E_INVALID_SIZE), "neither the packet nor 0");
    assert_eq!(c.capture_release(481), Err(hr::AUDCLNT_E_INVALID_SIZE));
    assert_eq!(c.capture_get(), Err(hr::AUDCLNT_E_OUT_OF_ORDER), "still checked out after a refusal");
    assert_eq!(c.reset(), Err(hr::AUDCLNT_E_BUFFER_OPERATION_PENDING));
    assert_eq!(c.capture_release(0), Ok(()), "kept");
    assert_eq!(c.next_packet(5000, 100), 480, "the kept packet is the next one");
    assert_eq!(c.capture_get(), Ok(client::CaptureGet::Kept));
    assert_eq!(c.capture_kept(), p, "the same frames, flags and positions");
    assert_eq!(c.capture_release(480), Ok(()));
    assert_eq!(c.capture_get(), Ok(client::CaptureGet::Read));
    // The state survives its bytes.
    c.capture_read(p);
    c.capture_release(0).unwrap();
    assert_eq!(from_bytes(&state_bytes(&c)), c);
    // Reset drops a kept packet.
    assert_eq!(c.reset(), Ok(ResetAction::Reset));
    c.reset_done();
    assert_eq!((c.held, c.capture_get()), (0, Ok(client::CaptureGet::Read)));
}

#[test]
fn the_first_capture_packet_since_initialize_is_a_discontinuity() {
    // D519: native run r5 `capture-discontinuity-first 1`.
    use client::BUFFERFLAGS_DATA_DISCONTINUITY as DISC;
    let mut c = ready(0);
    let empty = client::CapturePacket { frames: 0, flags: 0, position: 0, qpc: 0 };
    assert_eq!(c.capture_read(empty), hr::AUDCLNT_S_BUFFER_EMPTY);
    assert!(!c.delivered, "an empty answer hands nothing out");
    let p = client::CapturePacket { frames: 480, flags: 0, position: 0, qpc: 5 };
    assert_eq!(c.capture_read(p), hr::S_OK);
    assert_eq!(c.held_flags, DISC, "the first packet");
    assert_eq!(from_bytes(&state_bytes(&c)), c, "the state survives its bytes");
    c.capture_release(0).unwrap();
    assert_eq!(c.capture_kept().flags, DISC, "kept with its flag");
    c.capture_release(480).unwrap();
    assert_eq!(c.capture_read(client::CapturePacket { position: 480, ..p }), hr::S_OK);
    assert_eq!(c.held_flags, 0, "the second one has none");
    c.capture_release(480).unwrap();
    assert_eq!(c.capture_read(client::CapturePacket { flags: DISC, ..p }), hr::S_OK);
    assert_eq!(c.held_flags, DISC, "lost data is still flagged");
    c.capture_release(480).unwrap();
    // Reset keeps the record (a discontinuity after a Reset is to check).
    assert_eq!(c.reset(), Ok(ResetAction::Reset));
    c.reset_done();
    assert!(c.delivered);
    // A new Initialize starts again.
    c.initialized_with(0, 2);
    assert!(!c.delivered);
}

#[test]
fn an_invalidated_capture_client_releases_then_answers_invalidated() {
    let mut c = ready(0);
    c.capture_read(client::CapturePacket { frames: 10, flags: 0, position: 0, qpc: 0 });
    c.invalidated = true;
    assert_eq!(c.capture_release(7), Err(hr::AUDCLNT_E_INVALID_SIZE), "the order checks first");
    assert_eq!(c.capture_release(10), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
    assert_eq!(c.checkout, 0, "released anyway");
    assert_eq!(c.capture_get(), Err(hr::AUDCLNT_E_DEVICE_INVALIDATED));
}

#[test]
fn capture_positions_count_discarded_frames_and_flag_doubt() {
    use client::{BUFFERFLAGS_DATA_DISCONTINUITY as DISC, BUFFERFLAGS_TIMESTAMP_ERROR as TS};
    assert_eq!(client::capture_position(1000, 480, false, None), (1000, 0));
    // A discontinuity confirmed by the second STATUS: captured 2000, 520
    // left after the 480 read: 1000 again.
    assert_eq!(client::capture_position(1000, 480, true, Some((2000, 520))), (1000, DISC));
    // A trim between the STATUS and the READ: the second disagrees.
    assert_eq!(client::capture_position(1000, 480, true, Some((2000, 400))), (1120, DISC | TS));
    assert_eq!(client::capture_position(1000, 480, true, None), (1000, DISC));
    assert_eq!(client::capture_position(0, 480, true, Some((10, 20))), (0, DISC), "never below 0");
}

#[test]
fn scaling_works_in_each_representation() {
    use format::Encoding::{Float, Pcm};
    let w = |encoding, bits, valid| Wave { encoding, channels: 2, rate: 48000, bits, valid, mask: None };
    // Float: the left halved, the right untouched.
    let mut b: Vec<u8> = [1.0f32, -0.5, 0.25, 1.0].iter().flat_map(|v| v.to_le_bytes()).collect();
    client::scale(&mut b, &w(Float, 32, 32), &[0.5, 1.0]);
    let v: Vec<f32> = b.chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    assert_eq!(v, [0.5, -0.5, 0.125, 1.0]);
    // 16-bit, rounded to nearest, half away from zero.
    let mut b: Vec<u8> = [1001i16, -1001, 3, -3].iter().flat_map(|v| v.to_le_bytes()).collect();
    client::scale(&mut b, &w(Pcm, 16, 16), &[0.5, 0.5]);
    let v: Vec<i16> = b.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(v, [501, -501, 2, -2]);
    // 8-bit unsigned around 128.
    let mut b = [255u8, 0, 128, 129];
    client::scale(&mut b, &w(Pcm, 8, 8), &[0.5, 0.0]);
    assert_eq!(b, [192, 128, 128, 128]);
    // Packed 24-bit, sign kept.
    let mut b = [0x00, 0x00, 0x80, 0xFE, 0xFF, 0x7F];
    client::scale(&mut b, &w(Pcm, 24, 24), &[0.5, 0.5]);
    assert_eq!(b, [0x00, 0x00, 0xC0, 0xFF, 0xFF, 0x3F]);
    // 32-bit integer.
    let mut b: Vec<u8> = [i32::MIN, i32::MAX].iter().flat_map(|v| v.to_le_bytes()).collect();
    client::scale(&mut b, &w(Pcm, 32, 24), &[0.5, 0.5]);
    let v: Vec<i32> = b.chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    assert_eq!(v, [i32::MIN / 2, i32::MAX / 2 + 1]);
    // All 1.0, too few factors, a partial frame, no channels: untouched.
    let mut b = [1u8, 2, 3, 4, 5];
    client::scale(&mut b, &w(Pcm, 16, 16), &[1.0, 1.0]);
    client::scale(&mut b, &w(Pcm, 16, 16), &[]);
    client::scale(&mut b, &Wave { channels: 0, ..w(Pcm, 16, 16) }, &[0.5]);
    assert_eq!(b, [1, 2, 3, 4, 5]);
    let mut b = [0x10u8, 0, 0x10, 0, 9];
    client::scale(&mut b, &w(Pcm, 16, 16), &[0.5]);
    assert_eq!(b, [0x08, 0, 0x10, 0, 9], "a missing factor is 1.0; the partial frame is left");
}

#[test]
fn stream_status_carries_the_capture_counts() {
    let mut b = [0u8; stream::STATUS_SIZE];
    b[40..48].copy_from_slice(&5u64.to_le_bytes());
    b[48..56].copy_from_slice(&9u64.to_le_bytes());
    let st = stream::status(&b).unwrap();
    assert_eq!((st.delivered, st.captured), (5, 9));
}
