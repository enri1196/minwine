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
