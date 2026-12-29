//! The bridge over the fixtures in `tests/fixtures/media/`, the guest's
//! side played by the test: each NEED answered from the file's bytes.

use super::*;
use guest_mem::VecMemory;

const BLOCK: u64 = 0x1000;
const REPLY_AT: u64 = 0x2000;
const BUF: u64 = 0x10_0000;
const BUF_LEN: usize = 0x10_0000;
const FEED_AT: u64 = 0x40_0000;

fn fixture(name: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/media").join(name);
    std::fs::read(p).unwrap()
}

struct Guest {
    media: Media,
    mem: VecMemory,
    file: Vec<u8>,
    needs: usize,
}

impl Guest {
    fn new(name: &str) -> Guest {
        let mem = VecMemory::new();
        mem.map(BLOCK, 0x100).map(REPLY_AT, 0x100).map(BUF, BUF_LEN).map(FEED_AT, 0x10_0000);
        Guest { media: Media::default(), mem, file: fixture(name), needs: 0 }
    }

    fn raw(&self, op: u64, slots: &[u64]) -> Result<u64, NtStatus> {
        let mut b = [0u64; bridge::SLOTS];
        b[..slots.len()].copy_from_slice(slots);
        b[bridge::REPLY] = REPLY_AT;
        let bytes: Vec<u8> = b.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.media.serve(&self.mem, &|_| {}, op, &bytes)
    }

    fn reply(&self) -> Vec<u64> {
        let mut b = vec![0u8; 8 * bridge::REPLY_SLOTS];
        self.mem.read(REPLY_AT, &mut b).unwrap();
        b.chunks(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect()
    }

    /// `op`, answering every NEED from the file, as mfreadwrite does.
    fn call(&mut self, h: u64, op: u64, slots: &[u64]) -> (u64, Vec<u64>) {
        let mut r = self.raw(op, slots).unwrap();
        while r == bridge::NEED {
            self.needs += 1;
            let rep = self.reply();
            let (off, len) = (rep[0] as usize, rep[1] as usize);
            let end = (off + len).min(self.file.len());
            let chunk = &self.file[off.min(end)..end];
            self.mem.write(FEED_AT, chunk).unwrap();
            let (buf, cap) = if op == op::READ { (slots[3], slots[4]) } else { (0, 0) };
            r = self.raw(op::FEED, &[h, FEED_AT, chunk.len() as u64, buf, cap]).unwrap();
        }
        (r, self.reply())
    }

    fn open(&mut self) -> (u64, Vec<u64>) {
        let h = self.raw(op::CREATE, &[self.file.len() as u64]).unwrap();
        assert_ne!(h, 0);
        let (r, rep) = self.call(h, op::PROBE, &[h]);
        assert_eq!(r, bridge::DONE);
        (h, rep)
    }

    /// READ until a frame or the end: (bytes, time, flags).
    fn read(&mut self, h: u64, stream: u64, format: u64) -> (u64, u64, u64) {
        let (r, rep) = self.call(h, op::READ, &[h, stream, format, BUF, BUF_LEN as u64]);
        assert_eq!(r, bridge::DONE);
        (rep[0], rep[1], rep[3])
    }
}

#[test]
fn asf_wmv2_and_wmav2_are_probed_and_described() {
    let mut g = Guest::new("asf-wmv2-wmav2.wmv");
    let (h, rep) = g.open();
    assert_eq!(rep[0], 2, "two streams");
    assert!(rep[1] > 9_000_000 && rep[1] < 12_000_000, "about a second: {}", rep[1]);
    assert!(g.needs > 0, "the bytes came through NEED");
    let (r, v) = g.call(h, op::INFO, &[h, 0]);
    assert_eq!(r, bridge::DONE);
    assert_eq!(&v[..6], &[bridge::VIDEO, bridge::CODEC_WMV2, 64, 48, 30, 1]);
    let (_, a) = g.call(h, op::INFO, &[h, 1]);
    assert_eq!((a[0], a[1], a[6], a[7]), (bridge::AUDIO, bridge::CODEC_WMAV2, 48000, 2));
}

#[test]
fn every_video_frame_decodes_in_each_format_then_the_stream_ends() {
    for (format, size) in [(bridge::NV12, 64 * 48 * 3 / 2), (bridge::RGB32, 64 * 48 * 4), (bridge::YUY2, 64 * 48 * 2)] {
        let mut g = Guest::new("asf-wmv2-wmav2.wmv");
        let (h, _) = g.open();
        let mut frames = 0;
        let mut last = None;
        loop {
            let (bytes, time, flags) = g.read(h, 0, format);
            if flags & bridge::END_OF_STREAM != 0 {
                break;
            }
            assert_eq!(bytes, size);
            if let Some(l) = last {
                assert!(time > l, "times rise");
            }
            last = Some(time);
            frames += 1;
        }
        assert_eq!(frames, 30, "format {format}");
    }
}

#[test]
fn audio_decodes_to_a_second_of_interleaved_samples() {
    for (format, width) in [(bridge::FLOAT, 4u64), (bridge::PCM16, 2)] {
        let mut g = Guest::new("asf-wmv2-wmav2.wmv");
        let (h, _) = g.open();
        let mut total = 0;
        loop {
            let (bytes, _, flags) = g.read(h, 1, format);
            if flags & bridge::END_OF_STREAM != 0 {
                break;
            }
            total += bytes;
        }
        let frames = total / (2 * width);
        assert!((46_000..=52_000).contains(&frames), "{frames} sample frames");
    }
}

#[test]
fn mp4_h264_and_aac_decode() {
    let mut g = Guest::new("mp4-h264-aac.mp4");
    let (h, rep) = g.open();
    assert_eq!(rep[0], 2);
    let (_, v) = g.call(h, op::INFO, &[h, 0]);
    assert_eq!(&v[..4], &[bridge::VIDEO, bridge::CODEC_H264, 64, 48]);
    let (bytes, _, flags) = g.read(h, 0, bridge::NV12);
    assert_eq!((bytes, flags), (64 * 48 * 3 / 2, 0));
    let (_, a) = g.call(h, op::INFO, &[h, 1]);
    assert_eq!(a[1], bridge::CODEC_AAC);
    let (bytes, _, _) = g.read(h, 1, bridge::FLOAT);
    assert!(bytes > 0);
}

#[test]
fn seeking_back_replays_the_frames() {
    let mut g = Guest::new("asf-wmv2-wmav2.wmv");
    let (h, _) = g.open();
    let (_, first, _) = g.read(h, 0, bridge::NV12);
    for _ in 0..10 {
        g.read(h, 0, bridge::NV12);
    }
    let (r, _) = g.call(h, op::SEEK, &[h, 0]);
    assert_eq!(r, bridge::DONE);
    let (_, again, _) = g.read(h, 0, bridge::NV12);
    assert_eq!(again, first);
}

#[test]
fn a_small_buffer_keeps_the_frame_for_the_next_read() {
    let mut g = Guest::new("asf-wmv2-wmav2.wmv");
    let (h, _) = g.open();
    let (r, rep) = g.call(h, op::READ, &[h, 0, bridge::RGB32, BUF, 16]);
    assert_eq!((r, rep[0]), (bridge::SMALL, 64 * 48 * 4));
    let (r, rep) = g.call(h, op::READ, &[h, 0, bridge::RGB32, BUF, BUF_LEN as u64]);
    assert_eq!((r, rep[0]), (bridge::DONE, 64 * 48 * 4));
}

#[test]
fn bytes_that_are_no_container_fail_visibly() {
    let mut g = Guest::new("asf-wmv2-wmav2.wmv");
    g.file = vec![0x5A; 4096];
    let h = g.raw(op::CREATE, &[4096]).unwrap();
    let (r, _) = g.call(h, op::PROBE, &[h]);
    assert_eq!(r, bridge::FAILED);
}

#[test]
fn bad_calls_get_their_statuses() {
    let g = Guest::new("asf-wmv2-wmav2.wmv");
    assert_eq!(g.raw(op::PROBE, &[99]), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(g.raw(op::CLOSE, &[99]), Err(NtStatus::INVALID_HANDLE));
    assert_eq!(g.raw(77, &[]), Err(NtStatus::NOT_IMPLEMENTED));
    assert_eq!(g.media.serve(&g.mem, &|_| {}, op::PROBE, &[0; 8]), Err(NtStatus::INVALID_PARAMETER));
    let h = g.raw(op::CREATE, &[100]).unwrap();
    assert_eq!(g.raw(op::FEED, &[h, 0xdead_0000, 8]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(g.raw(op::FEED, &[h, FEED_AT, MAX_FEED + 1]), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(g.raw(op::CLOSE, &[h]), Ok(bridge::DONE));
    assert_eq!(g.raw(op::CLOSE, &[h]), Err(NtStatus::INVALID_HANDLE));
}

// ------------------------------------------------------------ packets (D1602)

/// The parts of an xWMA file: its `WAVEFORMATEX` as OPEN_PACKETS takes it, the
/// decoded bytes after each packet, and the packets.
struct Xwma {
    slots: [u64; 5],
    decoded: Vec<u32>,
    data: Vec<u8>,
}

impl Xwma {
    fn read(name: &str) -> Xwma {
        let file = fixture(name);
        let u32_at = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        let u16_at = |at: usize| u64::from(u16::from_le_bytes(file[at..at + 2].try_into().unwrap()));
        assert_eq!((&file[..4], &file[8..12]), (&b"RIFF"[..], &b"XWMA"[..]));
        let mut x = Xwma { slots: [0; 5], decoded: Vec::new(), data: Vec::new() };
        let mut at = 12;
        while at < file.len() {
            let (id, size) = (&file[at..at + 4], u32_at(at + 4) as usize);
            at += 8;
            match id {
                b"fmt " => {
                    x.slots = [
                        u16_at(at),
                        u64::from(u32_at(at + 4)),
                        u16_at(at + 2),
                        u64::from(u32_at(at + 8)),
                        u16_at(at + 12),
                    ];
                }
                b"dpds" => x.decoded = (at..at + size).step_by(4).map(u32_at).collect(),
                b"data" => x.data = file[at..at + size].to_vec(),
                _ => {}
            }
            at += size.next_multiple_of(2);
        }
        x
    }

    fn packets(&self) -> std::slice::Chunks<'_, u8> {
        self.data.chunks(self.slots[4] as usize)
    }
}

/// What a decoder takes for the codec's own data of xWMA: FAudio gives it.
const XWMA_EXTRA: [u8; 10] = [0, 0, 0, 0, 31, 0, 0, 0, 0, 0];

impl Guest {
    fn open_packets(&self, slots: &[u64; 5], extra: &[u8]) -> Result<u64, NtStatus> {
        self.mem.write(FEED_AT, extra).unwrap();
        let [tag, rate, channels, bytes, align] = *slots;
        self.raw(op::OPEN_PACKETS, &[tag, rate, channels, bytes, align, FEED_AT, extra.len() as u64])
    }

    fn send(&self, h: u64, packet: &[u8], format: u64) {
        self.mem.write(FEED_AT, packet).unwrap();
        assert_eq!(self.raw(op::SEND, &[h, FEED_AT, packet.len() as u64, format]), Ok(bridge::DONE));
    }

    fn receive(&self, h: u64, room: u64) -> Vec<u8> {
        assert_eq!(self.raw(op::RECEIVE, &[h, BUF, room]), Ok(bridge::DONE));
        let mut v = vec![0; self.reply()[0] as usize];
        if !v.is_empty() {
            self.mem.read(BUF, &mut v).unwrap();
        }
        v
    }

    /// The whole sound, received `room` bytes at a time.
    fn decode(&self, h: u64, x: &Xwma, room: u64) -> Vec<u8> {
        let mut all = Vec::new();
        for packet in x.packets().chain([&[][..]]) {
            self.send(h, packet, bridge::PCM16);
            loop {
                let got = self.receive(h, room);
                if got.is_empty() {
                    break;
                }
                assert!(got.len() as u64 <= room);
                assert_eq!(got.len() % 4, 0, "whole frames");
                all.extend(got);
            }
        }
        all
    }
}

/// The left and the right samples of 16-bit stereo sound.
fn sides(pcm: &[u8]) -> [Vec<i16>; 2] {
    let one = |at: usize| pcm.chunks(4).map(|f| i16::from_le_bytes([f[at], f[at + 1]])).collect();
    [one(0), one(2)]
}

fn rises(s: &[i16]) -> usize {
    s.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count()
}

#[test]
fn xwma_packets_decode_to_the_tone_they_hold() {
    let (g, x) = (Guest::new("asf-wmv2-wmav2.wmv"), Xwma::read("tone-wmav2.xwma"));
    let h = g.open_packets(&x.slots, &XWMA_EXTRA).unwrap();
    let pcm = g.decode(h, &x, BUF_LEN as u64);
    let promised = *x.decoded.last().unwrap() as usize;
    assert!(pcm.len() >= promised, "{} of {promised} bytes", pcm.len());
    // 1000 Hz, the left side twice as loud as the right one.
    let [left, right] = sides(&pcm);
    let middle = 8192..8192 + 22050;
    for (side, level) in [(&left[middle.clone()], 16000), (&right[middle], 8000)] {
        assert!((499..=501).contains(&rises(side)), "{} periods in half a second", rises(side));
        let most = i32::from(*side.iter().max().unwrap());
        assert!((most - level).abs() < level / 20, "{most}, not {level}");
    }
    assert_eq!(g.raw(op::CLOSE, &[h]), Ok(bridge::DONE));
    assert_eq!(g.raw(op::RECEIVE, &[h, BUF, 4096]), Err(NtStatus::INVALID_HANDLE));
}

#[test]
fn a_restarted_packet_decoder_gives_the_same_sound() {
    let (g, x) = (Guest::new("asf-wmv2-wmav2.wmv"), Xwma::read("tone-wmav2.xwma"));
    let h = g.open_packets(&x.slots, &XWMA_EXTRA).unwrap();
    let first = g.decode(h, &x, BUF_LEN as u64);
    assert_eq!(g.raw(op::RESTART, &[h]), Ok(bridge::DONE));
    // In pieces that are no multiple of a frame, too.
    assert!(g.decode(h, &x, 1001) == first);
    // A stream left in the middle leaves nothing behind.
    g.send(h, x.packets().next().unwrap(), bridge::PCM16);
    assert_eq!(g.raw(op::RESTART, &[h]), Ok(bridge::DONE));
    assert!(g.receive(h, 4096).is_empty());
    assert!(g.decode(h, &x, BUF_LEN as u64) == first);
}

#[test]
fn a_broken_packet_gives_nothing_and_the_next_ones_go_on() {
    let (g, x) = (Guest::new("asf-wmv2-wmav2.wmv"), Xwma::read("tone-wmav2.xwma"));
    let h = g.open_packets(&x.slots, &XWMA_EXTRA).unwrap();
    g.send(h, &[0xFF; 10], bridge::FLOAT);
    assert!(g.receive(h, 4096).is_empty());
    g.send(h, x.packets().next().unwrap(), bridge::FLOAT);
    assert!(!g.receive(h, 4096).is_empty());
}

#[test]
fn packet_decoder_arguments() {
    let (g, x) = (Guest::new("asf-wmv2-wmav2.wmv"), Xwma::read("tone-wmav2.xwma"));
    // No such codec, no channels, a rate past 32 bits, too much of the
    // codec's data, data that is not there.
    for (slot, bad, status) in [
        (0, 0x163, NtStatus::NOT_SUPPORTED),
        (0, 0x1_0161, NtStatus::INVALID_PARAMETER),
        (2, 0, NtStatus::NOT_SUPPORTED),
        (1, 1 << 32, NtStatus::INVALID_PARAMETER),
        (4, 0, NtStatus::NOT_SUPPORTED),
    ] {
        let mut slots = x.slots;
        slots[slot] = bad;
        assert_eq!(g.open_packets(&slots, &XWMA_EXTRA), Err(status), "slot {slot}");
    }
    assert_eq!(g.open_packets(&x.slots, &[0; wma::MAX_EXTRA + 1]), Err(NtStatus::INVALID_PARAMETER));
    let [tag, rate, channels, bytes, align] = x.slots;
    let nowhere = [tag, rate, channels, bytes, align, 0x10, 10];
    assert_eq!(g.raw(op::OPEN_PACKETS, &nowhere), Err(NtStatus::ACCESS_VIOLATION));

    let h = g.open_packets(&x.slots, &XWMA_EXTRA).unwrap();
    assert_eq!(g.raw(op::SEND, &[h, FEED_AT, 744, 9]), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(g.raw(op::SEND, &[h, FEED_AT, u64::MAX, bridge::FLOAT]), Err(NtStatus::INVALID_PARAMETER));
    assert_eq!(g.raw(op::SEND, &[h, 0x10, 744, bridge::FLOAT]), Err(NtStatus::ACCESS_VIOLATION));
    for stale in [0, h + 1] {
        assert_eq!(g.raw(op::SEND, &[stale, FEED_AT, 744, bridge::FLOAT]), Err(NtStatus::INVALID_HANDLE));
        assert_eq!(g.raw(op::RECEIVE, &[stale, BUF, 4096]), Err(NtStatus::INVALID_HANDLE));
        assert_eq!(g.raw(op::RESTART, &[stale]), Err(NtStatus::INVALID_HANDLE));
        assert_eq!(g.raw(op::CLOSE, &[stale]), Err(NtStatus::INVALID_HANDLE));
    }
    // What a bad buffer did not get is still there.
    g.send(h, x.packets().next().unwrap(), bridge::FLOAT);
    assert_eq!(g.raw(op::RECEIVE, &[h, 0x10, 4096]), Err(NtStatus::ACCESS_VIOLATION));
    assert_eq!(g.receive(h, 4096).len(), 4096);
    // A reader's operation on a packet decoder.
    assert_eq!(g.raw(op::PROBE, &[h]), Err(NtStatus::INVALID_HANDLE));
}

/// `mfcore::wma::decodes` is what `xaudio2_9.dll` asks before FAudio has a
/// format, so what it allows must open.
#[test]
fn every_format_that_is_allowed_opens() {
    let mut opened = 0;
    for tag in [wma::WMAUDIO2, wma::WMAUDIO3] {
        for channels in 0..=9u32 {
            for rate in [1, 1000, 8000, 11_025, 16_000, 16_001, 22_050, 32_000, 44_100, 48_000, 50_000, 96_000, 192_000]
            {
                for bytes_per_second in [1, 1000, 6000, 20_000, 96_000, 1 << 20] {
                    for block_align in [1, 744, 2230, 65_535] {
                        let f = wma::Format { tag, channels, rate, bytes_per_second, block_align, bits: 16 };
                        if wma::decodes(&f) {
                            let extra = if tag == wma::WMAUDIO2 { XWMA_EXTRA.to_vec() } else { pro_extra(channels) };
                            let r = Packets::new(&f, extra);
                            assert!(r.is_ok(), "{f:?}: {r:?}");
                            opened += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(opened > 1000, "{opened}");
}

#[test]
fn a_wma_pro_format_that_contradicts_itself_does_not_open() {
    let f = wma::Format {
        tag: wma::WMAUDIO3,
        channels: 6,
        rate: 48_000,
        bytes_per_second: 48_000,
        block_align: 4096,
        bits: 16,
    };
    assert!(Packets::new(&f, pro_extra(6)).is_ok());
    assert!(Packets::new(&f, pro_extra(2)).is_err(), "a mask of two channels");
    assert!(Packets::new(&f, Vec::new()).is_err(), "no data of the codec's");
}

/// What FAudio gives for WMA Pro: 16 bits, the channels' mask, the flags.
fn pro_extra(channels: u32) -> Vec<u8> {
    let mut e = vec![0; 18];
    e[0] = 16;
    e[2..6].copy_from_slice(&((1u32 << channels) - 1).to_le_bytes());
    e[14] = 224;
    e
}
