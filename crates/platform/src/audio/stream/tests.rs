//! The stream model against a mock backend (D468 Testing): explicit "the
//! device takes N frames" and "the device delivers N frames" steps, no
//! timing.

use std::collections::VecDeque;

use super::*;
use crate::audio::SampleFormat;
use crate::audio::format::{FormatTag, speaker};

/// The mock SDL stream's state.
#[derive(Debug)]
struct Dev {
    direction: Direction,
    target: Target,
    spec: StreamSpec,
    map: Option<Vec<i32>>,
    /// SDL's side, in bytes.
    queue: VecDeque<u8>,
    /// Frames SDL's resampler keeps back until a flush (D473).
    hold: usize,
    flushed: bool,
    running: bool,
    written: bool,
    counters: StreamCounters,
    wakes: u64,
    flushes: u64,
    puts: Vec<Vec<u8>>,
    gain: f32,
    format: DeviceFormat,
    key: u32,
    now: u64,
    /// The first drop of a handle meets the first barrier, then waits for
    /// the second (a drop in progress, D531).
    block_drop: Option<(Arc<std::sync::Barrier>, Arc<std::sync::Barrier>)>,
}

#[derive(Clone, Debug)]
struct Mock(Arc<Mutex<Dev>>);

impl Drop for Mock {
    fn drop(&mut self) {
        let block = self.dev().block_drop.take();
        if let Some((entered, release)) = block {
            entered.wait();
            release.wait();
        }
    }
}

impl Mock {
    fn dev(&self) -> MutexGuard<'_, Dev> {
        lock(&self.0)
    }

    fn fb(d: &Dev) -> usize {
        d.spec.frame_bytes() as usize
    }

    /// The device takes `frames` (one playback callback while running).
    fn take(&self, frames: usize) {
        let mut d = self.dev();
        if !d.running {
            return;
        }
        let fb = Self::fb(&d);
        let held = if d.flushed { 0 } else { (d.hold * fb).min(d.queue.len()) };
        let total = frames * fb;
        let taken = total.min(d.queue.len() - held);
        d.queue.drain(..taken);
        let short = total - taken;
        d.counters.frames += (taken / fb) as u64;
        if short > 0 && d.written {
            d.counters.underflows += 1;
            d.counters.silent_frames += short.div_ceil(fb) as u64;
        }
        Self::called(&mut d);
    }

    /// The device delivers `frames` of `value` bytes (one capture callback
    /// while running).
    fn deliver(&self, frames: usize, value: u8) {
        let mut d = self.dev();
        if !d.running {
            return;
        }
        let fb = Self::fb(&d);
        d.queue.extend(std::iter::repeat_n(value, frames * fb));
        d.counters.frames += frames as u64;
        Self::called(&mut d);
    }

    fn called(d: &mut Dev) {
        d.now += 1000;
        d.counters.callbacks += 1;
        d.counters.last_callback_ns = d.now;
        d.wakes += 1;
    }

    fn queued_frames(&self) -> usize {
        let d = self.dev();
        d.queue.len() / Self::fb(&d)
    }
}

impl StreamBackend for Mock {
    fn put(&self, bytes: &[u8]) -> Result<(), String> {
        let mut d = self.dev();
        assert_eq!(d.direction, Direction::Playback);
        assert_eq!(bytes.len() % Self::fb(&d), 0, "whole SDL frames");
        d.queue.extend(bytes);
        d.puts.push(bytes.to_vec());
        d.written = true;
        d.flushed = false;
        Ok(())
    }
    fn get(&self, out: &mut [u8]) -> Result<usize, String> {
        let mut d = self.dev();
        assert_eq!(d.direction, Direction::Recording);
        let fb = Self::fb(&d);
        let n = (out.len() - out.len() % fb).min(d.queue.len());
        for (o, b) in out.iter_mut().zip(d.queue.drain(..n)) {
            *o = b;
        }
        Ok(n)
    }
    fn queued_bytes(&self) -> Result<usize, String> {
        Ok(self.dev().queue.len())
    }
    fn available_bytes(&self) -> Result<usize, String> {
        Ok(self.dev().queue.len())
    }
    fn clear(&self) -> Result<(), String> {
        let mut d = self.dev();
        d.queue.clear();
        d.written = false;
        Ok(())
    }
    fn flush(&self) -> Result<(), String> {
        let mut d = self.dev();
        d.flushed = true;
        d.flushes += 1;
        Ok(())
    }
    fn pause(&self) -> Result<(), String> {
        self.dev().running = false;
        Ok(())
    }
    fn resume(&self) -> Result<(), String> {
        self.dev().running = true;
        Ok(())
    }
    fn set_gain(&self, gain: f32) -> Result<(), String> {
        self.dev().gain = gain;
        Ok(())
    }
    fn device_format(&self) -> Result<DeviceFormat, String> {
        Ok(self.dev().format)
    }
    fn counters(&self) -> StreamCounters {
        self.dev().counters
    }
    fn drain_wakes(&self) -> Result<u64, String> {
        Ok(std::mem::take(&mut self.dev().wakes))
    }
    fn key(&self) -> u32 {
        self.dev().key
    }
    fn now_ns(&self) -> u64 {
        let mut d = self.dev();
        d.now += 1;
        d.now
    }
}

/// A table of mocks, the mocks it opened, and the endpoints it knows.
struct Fixture {
    table: StreamTable<Mock>,
    opened: Vec<Mock>,
    next_key: u32,
    /// SDL's device buffer for the next open.
    device: DeviceFormat,
    /// The active endpoints: GUID, direction, instance.
    endpoints: Vec<(Guid, Direction, u32)>,
}

const SINK: Guid = Guid { data1: 1, data2: 0, data3: 0, data4: [0; 8] };
const MIC: Guid = Guid { data1: 2, data2: 0, data3: 0, data4: [0; 8] };

fn device(freq: u32, sample_frames: u32) -> DeviceFormat {
    DeviceFormat {
        sdl_format: SampleFormat::F32.sdl(),
        format: Some(SampleFormat::F32),
        channels: 2,
        freq,
        sample_frames,
    }
}

impl Fixture {
    fn new() -> Self {
        Self {
            table: StreamTable::without_drain_thread(),
            opened: Vec::new(),
            next_key: 100,
            device: device(48000, 480),
            endpoints: vec![(SINK, Direction::Playback, 7), (MIC, Direction::Recording, 8)],
        }
    }

    fn open(&mut self, request: &OpenRequest) -> Result<(Opened, Mock), StreamError> {
        let key = self.next_key;
        self.next_key += 1;
        let format = self.device;
        let mut made = None;
        let endpoints = self.endpoints.clone();
        let r = self.table.open_with(
            request,
            |d, g| endpoints.iter().find(|e| e.0 == *g && e.1 == d).map(|e| e.2),
            |direction, target, spec, map| {
                let m = Mock(Arc::new(Mutex::new(Dev {
                    direction,
                    target,
                    spec,
                    map: map.map(<[i32]>::to_vec),
                    queue: VecDeque::new(),
                    hold: 0,
                    flushed: false,
                    running: false,
                    written: false,
                    counters: StreamCounters::default(),
                    wakes: 0,
                    flushes: 0,
                    puts: Vec::new(),
                    gain: 1.0,
                    format,
                    key,
                    now: 0,
                    block_drop: None,
                })));
                made = Some(m.clone());
                Ok(m)
            },
        );
        let m = made;
        if let Some(m) = &m {
            self.opened.push(m.clone());
        }
        r.map(|o| (o, m.expect("opened")))
    }

    fn playback(&mut self, format: WaveFormat, capacity: u32) -> (StreamId, Mock) {
        let (o, m) = self
            .open(&OpenRequest { direction: Direction::Playback, endpoint: Endpoint::Fixed(SINK), format, capacity })
            .expect("open playback");
        (o.id, m)
    }

    fn capture(&mut self, format: WaveFormat, capacity: u32) -> (StreamId, Mock) {
        let (o, m) = self
            .open(&OpenRequest { direction: Direction::Recording, endpoint: Endpoint::Fixed(MIC), format, capacity })
            .expect("open capture");
        (o.id, m)
    }
}

fn f32_stereo() -> WaveFormat {
    WaveFormat {
        tag: FormatTag::Float,
        bits_per_sample: 32,
        valid_bits: 32,
        channels: 2,
        rate: 48000,
        channel_mask: None,
    }
}

fn s16_stereo() -> WaveFormat {
    WaveFormat { tag: FormatTag::Pcm, bits_per_sample: 16, valid_bits: 16, ..f32_stereo() }
}

/// A fill that writes `byte` everywhere.
fn bytes(byte: u8) -> impl FnOnce(&mut [u8]) -> Result<(), ()> {
    move |b: &mut [u8]| {
        b.fill(byte);
        Ok(())
    }
}

#[test]
fn ids_are_slot_and_generation_and_never_name_a_new_stream() {
    let mut fx = Fixture::new();
    let (a, _) = fx.playback(f32_stereo(), 4800);
    let (b, _) = fx.playback(f32_stereo(), 4800);
    assert_ne!(a, b);
    assert_eq!(StreamId::from_raw(a.to_raw()), Some(a));
    assert_ne!(a.to_raw(), 0);
    assert_eq!(StreamId::from_raw(0), None, "generation 0 is no stream");
    assert_eq!(StreamId::from_raw(64 | (1 << 8)), None, "slot 64 does not exist");
    fx.table.close(a).unwrap();
    assert_eq!(fx.table.close(a), Err(StreamError::BadId), "closed once");
    assert_eq!(fx.table.status(a).unwrap_err(), StreamError::BadId);
    // The slot is reused with a new generation; the old id stays dead.
    let (c, _) = fx.playback(f32_stereo(), 4800);
    assert_eq!(c.slot, a.slot);
    assert_eq!(c.generation, a.generation + 1);
    assert_eq!(fx.table.start(a), Err(StreamError::BadId));
    assert!(fx.table.status(c).is_ok());
    assert_eq!(Arc::strong_count(&fx.opened[0].0), 1, "the first stream's SDL side went");
}

#[test]
fn sixty_four_streams_at_most() {
    let mut fx = Fixture::new();
    let ids: Vec<_> = (0..MAX_STREAMS).map(|_| fx.playback(f32_stereo(), 0).0).collect();
    assert_eq!(fx.table.len(), MAX_STREAMS);
    let r = fx.open(&OpenRequest {
        direction: Direction::Playback,
        endpoint: Endpoint::Default,
        format: f32_stereo(),
        capacity: 0,
    });
    assert_eq!(r.unwrap_err(), StreamError::TooMany);
    assert_eq!(fx.opened.len(), MAX_STREAMS, "refused before SDL was asked");
    fx.table.close(ids[17]).unwrap();
    let (id, _) = fx.playback(f32_stereo(), 0);
    assert_eq!(id.slot, 17);
    fx.table.close_all();
    assert!(fx.table.is_empty());
    assert!(fx.opened.iter().all(|m| Arc::strong_count(&m.0) == 1), "every SDL stream dropped");
}

#[test]
fn opening_refuses_bad_formats_endpoints_and_capacities() {
    let mut fx = Fixture::new();
    let mut req = OpenRequest {
        direction: Direction::Playback,
        endpoint: Endpoint::Fixed(SINK),
        format: WaveFormat { valid_bits: 20, bits_per_sample: 24, ..s16_stereo() },
        capacity: 0,
    };
    assert!(matches!(fx.open(&req), Err(StreamError::Format(_))));
    req.format = f32_stereo();
    req.endpoint = Endpoint::Fixed(MIC);
    assert_eq!(fx.open(&req).unwrap_err(), StreamError::NoEndpoint, "a recording endpoint does not play");
    req.endpoint = Endpoint::Fixed(Guid { data1: 99, data2: 0, data3: 0, data4: [0; 8] });
    assert_eq!(fx.open(&req).unwrap_err(), StreamError::NoEndpoint);
    req.endpoint = Endpoint::Fixed(SINK);
    req.capacity = 96_001;
    assert_eq!(fx.open(&req).unwrap_err(), StreamError::Capacity { requested: 96_001, min: 0, max: 96_000 });
    assert!(fx.opened.is_empty(), "nothing reached SDL");
    // A fixed stream opens on the endpoint's SDL instance; a following one
    // on the default.
    req.capacity = 0;
    let (_, m) = fx.open(&req).unwrap();
    assert_eq!(m.dev().target, Target::Device(7));
    req.endpoint = Endpoint::Default;
    let (_, m) = fx.open(&req).unwrap();
    assert_eq!(m.dev().target, Target::Default);
    assert_eq!(m.dev().spec, StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 });
}

#[test]
fn capacity_is_one_device_buffer_to_two_seconds() {
    let mut fx = Fixture::new();
    // SDL's buffer of 1024 frames at 44100 Hz is 1115 frames at 48000.
    fx.device = device(44100, 1024);
    let req = |capacity| OpenRequest {
        direction: Direction::Playback,
        endpoint: Endpoint::Default,
        format: f32_stereo(),
        capacity,
    };
    assert_eq!(fx.open(&req(0)).unwrap().0.capacity, 1115, "0 asks for the minimum");
    assert_eq!(fx.open(&req(1000)).unwrap().0.capacity, 1115, "raised to at least one SDL buffer");
    assert_eq!(fx.open(&req(1115)).unwrap().0.capacity, 1115);
    assert_eq!(fx.open(&req(96_000)).unwrap().0.capacity, 96_000, "two seconds");
    // A device buffer longer than two seconds leaves no capacity.
    fx.device = device(1000, 4000);
    let n = fx.opened.len();
    let r = fx.open(&OpenRequest { format: WaveFormat { rate: 1000, ..f32_stereo() }, ..req(0) });
    assert_eq!(r.unwrap_err(), StreamError::Capacity { requested: 0, min: 4000, max: 2000 });
    assert_eq!(fx.opened.len(), n + 1);
    assert_eq!(Arc::strong_count(&fx.opened[n].0), 1, "the SDL stream it opened is closed");
    assert_eq!(fx.table.len(), 4);
}

#[test]
fn padding_position_and_backpressure() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 1000);
    let st = fx.table.status(id).unwrap();
    assert_eq!(
        (st.state, st.capacity, st.padding, st.written, st.consumed, st.epoch),
        (StreamState::Stopped, 1000, 0, 0, 0, 0)
    );
    fx.table.write(id, 600, bytes(1)).unwrap();
    assert_eq!(m.queued_frames(), 600);
    // 600 + 401 > 1000: refused whole, nothing put, counted.
    let e = fx.table.write(id, 401, |_: &mut [u8]| -> Result<(), ()> { panic!("no copy for a refused write") });
    assert_eq!(e, Err(DataError::Stream(StreamError::WouldOverflow { frames: 401, padding: 600, capacity: 1000 })));
    assert_eq!(m.queued_frames(), 600, "nothing truncated");
    fx.table.write(id, 400, bytes(2)).unwrap();
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.padding, st.written, st.consumed, st.overflows), (1000, 1000, 0, 1));
    assert!(matches!(fx.table.write(id, 1, bytes(0)), Err(DataError::Stream(StreamError::WouldOverflow { .. }))));
    // A write larger than the capacity is refused as well.
    assert!(matches!(fx.table.write_silent(id, 1001), Err(StreamError::WouldOverflow { .. })));
    // Stopped: the device takes nothing and the position stays.
    m.take(256);
    assert_eq!(fx.table.status(id).unwrap().consumed, 0);
    assert!(fx.table.start(id).unwrap());
    assert!(!fx.table.start(id).unwrap(), "already running");
    m.take(256);
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.state, st.padding, st.consumed), (StreamState::Running, 744, 256));
    assert!(st.last_callback_ns > 0 && st.query_ns > st.last_callback_ns);
    // Room again: a write of exactly the room is accepted.
    fx.table.write(id, 256, bytes(3)).unwrap();
    m.take(1000);
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.padding, st.written, st.consumed, st.underflows), (0, 1256, 1256, 0));
    // A zero write is accepted and puts nothing.
    let puts = m.dev().puts.len();
    fx.table.write(id, 0, bytes(9)).unwrap();
    assert_eq!(m.dev().puts.len(), puts);
}

#[test]
fn the_position_is_frozen_while_stopped_and_monotonic() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 2000);
    fx.table.write(id, 1000, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(300);
    assert!(fx.table.stop(id).unwrap());
    assert!(!fx.table.stop(id).unwrap(), "already stopped");
    assert_eq!(fx.table.status(id).unwrap().consumed, 300);
    // A write while stopped (a pre-roll) moves the padding, not the position.
    fx.table.write(id, 500, bytes(1)).unwrap();
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.state, st.padding, st.written, st.consumed), (StreamState::Stopped, 1200, 1500, 300));
    fx.table.start(id).unwrap();
    m.take(200);
    assert_eq!(fx.table.status(id).unwrap().consumed, 500);
}

#[test]
fn reset_only_when_stopped_starts_a_new_epoch() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 2000);
    fx.table.write(id, 1000, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(400);
    assert_eq!(fx.table.reset(id), Err(StreamError::NotStopped));
    fx.table.stop(id).unwrap();
    fx.table.reset(id).unwrap();
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.epoch, st.padding, st.written, st.consumed), (1, 0, 0, 0));
    assert_eq!(m.queued_frames(), 0, "SDL's queue cleared");
    fx.table.write(id, 100, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(60);
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.epoch, st.written, st.consumed), (1, 100, 60), "no stale position in the new epoch");
    fx.table.stop(id).unwrap();
    fx.table.reset(id).unwrap();
    assert_eq!(fx.table.status(id).unwrap().epoch, 2);
}

#[test]
fn silent_writes_read_nothing_and_put_silence() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 1000);
    fx.table.write_silent(id, 10).unwrap();
    let u8_format = WaveFormat { bits_per_sample: 8, valid_bits: 8, ..s16_stereo() };
    let (id8, m8) = fx.playback(u8_format, 1000);
    fx.table.set_gain(id8, 1.0, Some(&[0.5, 0.5])).unwrap();
    fx.table.write_silent(id8, 4).unwrap();
    assert_eq!(m.dev().puts, [vec![0u8; 80]]);
    assert_eq!(m8.dev().puts, [vec![0x80u8; 8]], "unsigned 8-bit silence");
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.written, st.padding), (10, 10));
}

#[test]
fn a_failed_copy_changes_nothing() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(s16_stereo(), 1000);
    let r = fx.table.write(id, 10, |b: &mut [u8]| {
        assert_eq!(b.len(), 40, "exactly the guest's frames");
        Err("access violation")
    });
    assert_eq!(r, Err(DataError::Copy("access violation")));
    assert!(m.dev().puts.is_empty());
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.written, st.padding, st.overflows), (0, 0, 0));
}

#[test]
fn packed_24_bit_is_widened_and_padding_counts_sdl_frames() {
    let mut fx = Fixture::new();
    let format = WaveFormat { bits_per_sample: 24, valid_bits: 24, ..s16_stereo() };
    let (id, m) = fx.playback(format, 1000);
    assert_eq!(m.dev().spec.format, SampleFormat::S32, "SDL sees S32");
    // Two frames: samples 0x010203, 0x040506, 0x070809, -1.
    let guest = [0x03, 0x02, 0x01, 0x06, 0x05, 0x04, 0x09, 0x08, 0x07, 0xFF, 0xFF, 0xFF];
    fx.table
        .write(id, 2, |b: &mut [u8]| {
            assert_eq!(b.len(), 12, "the guest's packed frames");
            b.copy_from_slice(&guest);
            Ok::<(), ()>(())
        })
        .unwrap();
    let put = m.dev().puts[0].clone();
    let samples: Vec<i32> = put.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
    assert_eq!(samples, [0x0102_0300, 0x0405_0600, 0x0708_0900, -256]);
    // SDL queued 16 bytes: 2 frames of SDL's 8, not 16 / 6.
    assert_eq!(fx.table.status(id).unwrap().padding, 2);
    // 24 valid bits in 32: S32 as it is, nothing widened.
    let format = WaveFormat { bits_per_sample: 32, valid_bits: 24, ..s16_stereo() };
    let (id, m) = fx.playback(format, 1000);
    let frame = [0x00, 0x03, 0x02, 0x01, 0x00, 0x06, 0x05, 0x04];
    fx.table
        .write(id, 1, |b: &mut [u8]| {
            b.copy_from_slice(&frame);
            Ok::<(), ()>(())
        })
        .unwrap();
    assert_eq!(m.dev().puts[0], frame);
}

#[test]
fn capture_narrows_24_bit_back() {
    let mut fx = Fixture::new();
    let format = WaveFormat { bits_per_sample: 24, valid_bits: 24, channels: 1, ..s16_stereo() };
    let (id, m) = fx.capture(format, 1000);
    fx.table.start(id).unwrap();
    m.dev().queue.extend([0x00, 0x03, 0x02, 0x01, 0xAA, 0x06, 0x05, 0x04]);
    let mut got = Vec::new();
    let r = fx
        .table
        .read(id, 10, |b: &[u8]| {
            got.extend_from_slice(b);
            Ok::<(), ()>(())
        })
        .unwrap();
    assert_eq!(r, ReadResult { frames: 2, discontinuity: false });
    assert_eq!(got, [0x03, 0x02, 0x01, 0x06, 0x05, 0x04]);
}

#[test]
fn channel_masks_reach_sdl_as_a_channel_map() {
    let mut fx = Fixture::new();
    let format = WaveFormat { channels: 6, channel_mask: Some(0x22F), ..s16_stereo() };
    let (_, m) = fx.playback(format, 1000);
    assert_eq!(m.dev().map, Some(vec![0, 1, 2, 3, 5, 4]));
    let (_, m) = fx.playback(WaveFormat { channel_mask: Some(0x3), ..s16_stereo() }, 1000);
    assert_eq!(m.dev().map, None, "SDL's order needs no map");
    let refused = WaveFormat { channel_mask: Some(speaker::FRONT_LEFT | speaker::TOP_CENTER), ..s16_stereo() };
    let r = fx.open(&OpenRequest {
        direction: Direction::Playback,
        endpoint: Endpoint::Default,
        format: refused,
        capacity: 0,
    });
    assert_eq!(
        r.unwrap_err(),
        StreamError::Format(FormatError::Speaker { channels: 2, speaker: speaker::TOP_CENTER }),
        "no channel silently dropped"
    );
}

#[test]
fn gain_and_per_channel_factors() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(s16_stereo(), 1000);
    fx.table.set_gain(id, 0.25, Some(&[1.0, 0.5])).unwrap();
    assert_eq!(m.dev().gain, 0.25, "SDL's scalar gain");
    let frame: Vec<u8> = [1000i16, 1000].iter().flat_map(|v| v.to_le_bytes()).collect();
    let f = frame.clone();
    fx.table
        .write(id, 1, move |b: &mut [u8]| {
            b.copy_from_slice(&f);
            Ok::<(), ()>(())
        })
        .unwrap();
    let put = m.dev().puts[0].clone();
    assert_eq!(i16::from_le_bytes([put[0], put[1]]), 1000);
    assert_eq!(i16::from_le_bytes([put[2], put[3]]), 500, "the right channel's factor");
    // Factors of 1 and no factors put the data unchanged.
    fx.table.set_gain(id, 1.0, Some(&[1.0, 1.0])).unwrap();
    let f = frame.clone();
    fx.table
        .write(id, 1, move |b: &mut [u8]| {
            b.copy_from_slice(&f);
            Ok::<(), ()>(())
        })
        .unwrap();
    assert_eq!(m.dev().puts[1], frame);
    for (gain, factors) in
        [(f32::NAN, None), (-1.0, None), (f32::INFINITY, None), (1.0, Some(&[1.0][..])), (1.0, Some(&[1.0, -0.5][..]))]
    {
        assert_eq!(fx.table.set_gain(id, gain, factors), Err(StreamError::BadGain), "{gain} {factors:?}");
    }
    assert_eq!(m.dev().gain, 1.0, "a refused gain changes nothing");
}

#[test]
fn underflows_and_d473_s_flush_of_a_drained_stream() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 4800);
    // SDL's resampler keeps 7 frames back until a flush.
    m.dev().hold = 7;
    fx.table.write(id, 480, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(256);
    let w = fx.table.on_wake(id).unwrap();
    assert_eq!(w, WakeOutcome { signal: true, flushed: false, trimmed: 0 }, "fed: no flush");
    m.take(256);
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.padding, st.underflows), (7, 1), "drained to the held frames, an underflow counted");
    assert_eq!(st.silent_frames, 256 - (224 - 7));
    // The relay's wake flushes it; the held frames then play.
    let w = fx.table.on_wake(id).unwrap();
    assert!(w.signal && w.flushed);
    assert_eq!(m.dev().flushes, 1);
    m.take(256);
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.padding, st.written, st.consumed), (0, 480, 480), "padding reached 0");
    assert_eq!(st.underflows, 2);
    // Empty and still starving: underflows, but nothing left to flush.
    let w = fx.table.on_wake(id).unwrap();
    assert!(w.signal && !w.flushed);
    assert_eq!(m.dev().flushes, 1);
    // No callback since: nothing to signal.
    assert_eq!(fx.table.on_wake(id).unwrap(), WakeOutcome::default());
}

#[test]
fn a_fed_stream_is_never_flushed() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 4800);
    m.dev().hold = 7;
    fx.table.write(id, 1024, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    for _ in 0..50 {
        m.take(256);
        fx.table.write(id, 256, bytes(1)).unwrap();
        let w = fx.table.on_wake(id).unwrap();
        assert!(w.signal && !w.flushed);
    }
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.underflows, m.dev().flushes), (0, 0));
    assert_eq!(st.consumed, st.written - u64::from(st.padding));
}

#[test]
fn a_stopped_or_unwritten_stream_is_not_flushed() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 4800);
    m.dev().hold = 7;
    fx.table.write(id, 100, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(256);
    // The underflow was counted while running, but the stream stopped
    // before the relay's wake: no flush (D473: running).
    fx.table.stop(id).unwrap();
    let w = fx.table.on_wake(id).unwrap();
    assert!(!w.flushed);
    assert_eq!(fx.table.status(id).unwrap().padding, 7);
    // Nor once it runs again without another underflow.
    fx.table.start(id).unwrap();
    assert!(!fx.table.on_wake(id).unwrap().flushed);
}

#[test]
fn capture_reads_through_the_staging_buffer() {
    let mut fx = Fixture::new();
    let (id, m) = fx.capture(s16_stereo(), 1000);
    assert!(matches!(fx.table.write_silent(id, 1), Err(StreamError::WrongDirection)));
    m.deliver(100, 5);
    assert_eq!(m.queued_frames(), 0, "stopped: nothing delivered");
    fx.table.start(id).unwrap();
    m.deliver(300, 5);
    let mut n = 0;
    let r = fx.table.read(id, 200, |b: &[u8]| {
        n = b.len();
        assert!(b.iter().all(|&v| v == 5));
        Ok::<(), ()>(())
    });
    assert_eq!(r, Ok(ReadResult { frames: 200, discontinuity: false }));
    assert_eq!(n, 800);
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.padding, st.delivered, st.captured, st.written, st.consumed), (100, 200, 300, 0, 0));
    // Nothing ready: the sink is not called.
    fx.table.read(id, 1000, |_: &[u8]| Ok::<(), ()>(())).unwrap();
    let r = fx.table.read(id, 1000, |_: &[u8]| -> Result<(), ()> { panic!("no frames, no copy") }).unwrap();
    assert_eq!(r.frames, 0);
    // Playback calls on a capture stream fail.
    let mut fx2 = Fixture::new();
    let (p, _) = fx2.playback(s16_stereo(), 1000);
    assert!(matches!(
        fx2.table.read(p, 1, |_: &[u8]| Ok::<(), ()>(())),
        Err(DataError::Stream(StreamError::WrongDirection))
    ));
}

#[test]
fn capture_trims_the_oldest_excess_and_flags_one_discontinuity() {
    let mut fx = Fixture::new();
    let (id, m) = fx.capture(s16_stereo(), 1000);
    fx.table.start(id).unwrap();
    m.deliver(800, 1);
    m.deliver(700, 2);
    // The relay finds 1500 waiting: the oldest 500 go.
    let w = fx.table.on_wake(id).unwrap();
    assert_eq!(w, WakeOutcome { signal: true, flushed: false, trimmed: 500 });
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.padding, st.captured, st.discontinuities), (1000, 1500, 1));
    let mut first = None;
    let r = fx
        .table
        .read(id, 1000, |b: &[u8]| {
            first = Some((b[0], b[4 * 299], b[4 * 300]));
            Ok::<(), ()>(())
        })
        .unwrap();
    assert_eq!(r, ReadResult { frames: 1000, discontinuity: true });
    assert_eq!(first, Some((1, 1, 2)), "the 300 newest of the first batch, then the second");
    // Reported once.
    m.deliver(10, 3);
    assert_eq!(fx.table.on_wake(id).unwrap().trimmed, 0);
    let r = fx.table.read(id, 1000, |_: &[u8]| Ok::<(), ()>(())).unwrap();
    assert_eq!(r, ReadResult { frames: 10, discontinuity: false });
    // An excess beyond a whole capacity is trimmed in several gets.
    m.deliver(3500, 4);
    assert_eq!(fx.table.on_wake(id).unwrap().trimmed, 2500);
    assert_eq!(fx.table.status(id).unwrap().padding, 1000);
    // A failed sink loses the frames: the next read says so.
    assert_eq!(fx.table.read(id, 10, |_: &[u8]| Err("fault")), Err(DataError::Copy("fault")));
    let r = fx.table.read(id, 10, |_: &[u8]| Ok::<(), ()>(())).unwrap();
    assert!(r.discontinuity);
    assert_eq!(fx.table.status(id).unwrap().discontinuities, 3);
    // Reset zeroes delivered and captured and clears the flag.
    fx.table.stop(id).unwrap();
    fx.table.reset(id).unwrap();
    let st = fx.table.status(id).unwrap();
    assert_eq!((st.epoch, st.delivered, st.captured, st.padding), (1, 0, 0, 0));
}

#[test]
fn device_loss_invalidates_a_fixed_stream() {
    let mut fx = Fixture::new();
    let (fixed, fm) = fx.playback(f32_stereo(), 1000);
    let (following, _) = fx
        .open(&OpenRequest {
            direction: Direction::Playback,
            endpoint: Endpoint::Default,
            format: f32_stereo(),
            capacity: 0,
        })
        .map(|(o, m)| (o.id, m))
        .unwrap();
    fx.table.write(fixed, 100, bytes(1)).unwrap();
    fx.table.start(fixed).unwrap();
    let key = fm.key();
    let n = fx.table.apply_stream_events(
        false,
        &[StreamEvent::DeviceLost { key, direction: Direction::Playback }],
        |_, _| unreachable!("asked only when records were lost"),
    );
    assert_eq!(n, [StreamNotice { id: fixed, change: StreamChange::Invalidated }]);
    // Data calls fail; status and close work.
    assert_eq!(fx.table.write(fixed, 1, bytes(0)), Err(DataError::Stream(StreamError::Invalidated)));
    assert_eq!(fx.table.write_silent(fixed, 1), Err(StreamError::Invalidated));
    assert_eq!(fx.table.start(fixed), Err(StreamError::Invalidated));
    assert_eq!(fx.table.stop(fixed), Err(StreamError::Invalidated));
    assert_eq!(fx.table.reset(fixed), Err(StreamError::Invalidated));
    assert_eq!(fx.table.set_gain(fixed, 1.0, None), Err(StreamError::Invalidated));
    let st = fx.table.status(fixed).unwrap();
    assert_eq!((st.state, st.written), (StreamState::Invalidated, 100));
    // The same loss again notifies nothing new.
    assert!(
        fx.table
            .apply_stream_events(false, &[StreamEvent::DeviceLost { key, direction: Direction::Playback }], |_, _| true)
            .is_empty()
    );
    assert_eq!(fx.table.status(following).unwrap().state, StreamState::Stopped, "another stream is untouched");
    fx.table.close(fixed).unwrap();
}

#[test]
fn a_lost_record_queue_checks_fixed_streams_against_the_table() {
    let mut fx = Fixture::new();
    let (a, _) = fx.playback(f32_stereo(), 1000);
    let (b, _) = fx.capture(s16_stereo(), 1000);
    // The sink's instance is no longer active; the mic's is.
    let n = fx.table.apply_stream_events(true, &[], |g, i| *g == MIC && i == 8);
    assert_eq!(n, [StreamNotice { id: a, change: StreamChange::Invalidated }]);
    assert_eq!(fx.table.status(b).unwrap().state, StreamState::Stopped);
}

#[test]
fn a_following_stream_is_rerouted_with_its_counters_and_epoch() {
    let mut fx = Fixture::new();
    let req =
        OpenRequest { direction: Direction::Playback, endpoint: Endpoint::Default, format: f32_stereo(), capacity: 0 };
    let (o, m) = fx.open(&req).unwrap();
    let id = o.id;
    let (fixed, fm) = fx.playback(f32_stereo(), 1000);
    let (cap, _) = fx.open(&OpenRequest { direction: Direction::Recording, ..req }).map(|(o, m)| (o.id, m)).unwrap();
    fx.table.write(id, 300, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(100);
    let before = fx.table.status(id).unwrap();
    // A playback default change: the following playback stream only.
    let n = fx.table.apply_stream_events(
        false,
        &[StreamEvent::DefaultChanged { direction: Direction::Playback }],
        |_, _| true,
    );
    assert_eq!(n, [StreamNotice { id, change: StreamChange::Rerouted }]);
    // SDL's format change of a following stream's device: rerouted; of a
    // fixed stream's device: nothing to tell.
    let n = fx.table.apply_stream_events(
        false,
        &[
            StreamEvent::FormatChanged { key: m.key(), direction: Direction::Playback },
            StreamEvent::FormatChanged { key: fm.key(), direction: Direction::Playback },
        ],
        |_, _| true,
    );
    assert_eq!(n, [StreamNotice { id, change: StreamChange::Rerouted }]);
    let after = fx.table.status(id).unwrap();
    assert_eq!(after.reroutes, 2);
    assert_eq!(
        (after.state, after.epoch, after.written, after.consumed),
        (before.state, before.epoch, before.written, before.consumed)
    );
    assert_eq!(fx.table.status(fixed).unwrap().reroutes, 0);
    assert_eq!(fx.table.status(cap).unwrap().reroutes, 0, "the other direction");
    // It keeps playing.
    m.take(100);
    assert_eq!(fx.table.status(id).unwrap().consumed, 200);
}

#[test]
fn an_invalidated_stream_s_wake_signals_once() {
    let mut fx = Fixture::new();
    let (id, m) = fx.playback(f32_stereo(), 1000);
    fx.table.apply_stream_events(
        false,
        &[StreamEvent::DeviceLost { key: m.key(), direction: Direction::Playback }],
        |_, _| true,
    );
    let w = fx.table.on_wake(id).unwrap();
    assert!(w.signal && !w.flushed, "found invalidated");
    assert_eq!(fx.table.on_wake(id).unwrap(), WakeOutcome::default());
}

// ------------------------------------------------------------ closing drains (D531)

/// Each test holds its mock and the fixture another: 2 references once the
/// table has dropped its own.
///
/// A running playback stream whose device took `taken` of 1000 written
/// frames (the mock's device buffer: 480 frames at 48000 Hz, a 20 ms drain).
fn ran(fx: &mut Fixture, taken: usize) -> (StreamId, Mock) {
    let (id, m) = fx.playback(f32_stereo(), 4800);
    fx.table.write(id, 1000, bytes(1)).unwrap();
    fx.table.start(id).unwrap();
    m.take(taken);
    (id, m)
}

#[test]
fn a_closed_playback_stream_keeps_what_sdl_took_until_its_deadline() {
    let mut fx = Fixture::new();
    let (id, m) = ran(&mut fx, 480);
    assert_eq!(m.queued_frames(), 520);
    fx.table.close(id).unwrap();
    // The id is stale at once; the slot is free.
    assert_eq!(fx.table.status(id).unwrap_err(), StreamError::BadId);
    assert_eq!(fx.table.close(id), Err(StreamError::BadId));
    assert!(fx.table.is_empty());
    // What the engine had not read is gone; the device keeps running, so
    // what it took still plays.
    assert_eq!(m.queued_frames(), 0, "SDL's queue cleared");
    assert!(m.dev().running, "the logical device is left as it was");
    assert_eq!(
        (fx.table.draining(), Arc::strong_count(&m.0)),
        (1, 3),
        "the SDL stream is kept (and the fixture's and this test's clones)"
    );
    // At its deadline (at most MAX_DRAIN away) it goes.
    assert_eq!(fx.table.reap_drained(Instant::now() + MAX_DRAIN), 1);
    assert_eq!((fx.table.draining(), Arc::strong_count(&m.0)), (0, 2), "the SDL stream went");
}

#[test]
fn a_stream_stopped_just_before_its_release_drains_too() {
    let mut fx = Fixture::new();
    let (id, m) = ran(&mut fx, 480);
    fx.table.stop(id).unwrap();
    fx.table.close(id).unwrap();
    assert!(!m.dev().running, "it stays paused");
    assert_eq!(fx.table.draining(), 1);
    fx.table.reap_drained(Instant::now() + MAX_DRAIN);
    assert_eq!(Arc::strong_count(&m.0), 2);
}

#[test]
fn capture_idle_and_invalidated_streams_close_at_once() {
    let mut fx = Fixture::new();
    // Capture: nothing to drain.
    let (c, cm) = fx.capture(s16_stereo(), 1000);
    fx.table.start(c).unwrap();
    cm.deliver(480, 1);
    fx.table.close(c).unwrap();
    // Never started: no callback ran.
    let (n, nm) = fx.playback(f32_stereo(), 4800);
    fx.table.write(n, 100, bytes(1)).unwrap();
    fx.table.close(n).unwrap();
    assert_eq!(nm.queued_frames(), 100, "dropped as it was, not cleared");
    // Stopped longer ago than its drain time (20 ms).
    let (s, sm) = ran(&mut fx, 480);
    fx.table.stop(s).unwrap();
    sm.dev().now += 20_000_000;
    fx.table.close(s).unwrap();
    // Invalidated: its device is gone.
    let (l, lm) = ran(&mut fx, 480);
    let key = lm.key();
    fx.table
        .apply_stream_events(false, &[StreamEvent::DeviceLost { key, direction: Direction::Playback }], |_, _| true);
    fx.table.close(l).unwrap();
    assert_eq!(fx.table.draining(), 0);
    for m in [&cm, &nm, &sm, &lm] {
        assert_eq!(Arc::strong_count(&m.0), 2, "dropped at once");
    }
}

#[test]
fn at_most_sixty_four_streams_drain() {
    let mut fx = Fixture::new();
    for _ in 0..MAX_STREAMS {
        let (id, _) = ran(&mut fx, 480);
        fx.table.close(id).unwrap();
    }
    assert_eq!(fx.table.draining(), MAX_STREAMS);
    let (id, m) = ran(&mut fx, 480);
    fx.table.close(id).unwrap();
    assert_eq!(fx.table.draining(), MAX_STREAMS);
    assert_eq!(Arc::strong_count(&m.0), 2, "the 65th is dropped at once");
    fx.table.reap_drained(Instant::now() + MAX_DRAIN);
    assert_eq!(fx.table.draining(), 0);
}

#[test]
fn close_all_waits_for_the_drains_then_drops_everything() {
    let mut fx = Fixture::new();
    let (closed, cm) = ran(&mut fx, 480);
    fx.table.close(closed).unwrap();
    let (_, om) = ran(&mut fx, 480);
    let (_, idle) = fx.playback(f32_stereo(), 4800);
    let start = Instant::now();
    fx.table.close_all();
    let waited = start.elapsed();
    assert!(fx.table.is_empty());
    assert_eq!(fx.table.draining(), 0);
    assert_eq!(om.queued_frames(), 0, "the open stream's unread frames cleared");
    for m in [&cm, &om, &idle] {
        assert_eq!(Arc::strong_count(&m.0), 2, "every SDL stream dropped");
    }
    assert!(waited >= Duration::from_millis(20) - Duration::from_millis(1), "its drain time: {waited:?}");
}

#[test]
fn the_drain_time_is_twice_the_device_buffer_at_most_max_drain() {
    let mut fx = Fixture::new();
    // 48000 frames at 48000 Hz: two seconds twice, capped at 100 ms.
    fx.device = device(48000, 48000);
    let (_, m) = ran(&mut fx, 480);
    let start = Instant::now();
    fx.table.close_all();
    let waited = start.elapsed();
    assert_eq!(Arc::strong_count(&m.0), 2);
    assert!(waited >= MAX_DRAIN - Duration::from_millis(1), "{waited:?}");
    assert!(waited < Duration::from_secs(2), "capped: {waited:?}");
}

#[test]
fn close_all_waits_for_a_drop_in_progress() {
    use std::sync::Barrier;
    use std::sync::atomic::AtomicBool;
    let mut fx = Fixture::new();
    let (id, m) = ran(&mut fx, 480);
    fx.table.close(id).unwrap();
    let (entered, release) = (Arc::new(Barrier::new(2)), Arc::new(Barrier::new(2)));
    m.dev().block_drop = Some((entered.clone(), release.clone()));
    let returned = AtomicBool::new(false);
    std::thread::scope(|sc| {
        // The reaper takes the stream out of the list and blocks in its drop.
        let reaper = sc.spawn(|| fx.table.reap_drained(Instant::now() + MAX_DRAIN));
        entered.wait();
        assert_eq!(fx.table.draining(), 0, "taken out of the list");
        let closer = sc.spawn(|| {
            fx.table.close_all();
            returned.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(50));
        let early = returned.load(Ordering::SeqCst);
        // Released before asserting, so a failure cannot hang the scope.
        release.wait();
        assert_eq!(reaper.join().unwrap(), 1);
        closer.join().unwrap();
        assert!(!early, "close_all returned while a drop was in progress");
    });
    assert!(returned.load(Ordering::SeqCst));
}

#[test]
fn the_drain_thread_wakes_for_an_earlier_deadline() {
    let mut fx = Fixture::new();
    fx.table = StreamTable::new();
    // A: 100 ms (capped); B, closed after it: 2 ms.
    fx.device = device(48000, 48000);
    let (a, am) = ran(&mut fx, 480);
    fx.device = device(48000, 48);
    let (b, bm) = ran(&mut fx, 48);
    fx.table.close(a).unwrap();
    // The thread is asleep until A's deadline when B arrives.
    std::thread::sleep(Duration::from_millis(10));
    fx.table.close(b).unwrap();
    let start = Instant::now();
    while Arc::strong_count(&bm.0) > 2 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(Arc::strong_count(&bm.0), 2, "B went");
    assert_eq!(Arc::strong_count(&am.0), 3, "B went before A's deadline, not with it");
    while Arc::strong_count(&am.0) > 2 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!((Arc::strong_count(&am.0), fx.table.draining()), (2, 0), "A went at its deadline");
}
