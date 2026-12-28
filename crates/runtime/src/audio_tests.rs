//! Operation 114's selectors over a mock stream backend and a fake reactor
//! (D469, D475): argument checks, the status of each refusal, the records,
//! the relay, the audio waker and the bounds. No PipeWire, no timing.
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use guest_mem::{GuestMemoryExt, VecMemory, field, to_bytes};
use nt_layer::pending::{AsyncJob, CancelTicket};
use platform::audio::{AudioDevice, AudioEvent, Command as A, SampleFormat};
use platform::service::{Backend, Owner};
use sys::audio::{StreamCounters, StreamSpec, Target};

use super::*;

const BASE: u64 = 0x10_000;
const BAD: u64 = 0x10;
const OUT: u64 = BASE + 0x1000;
/// STATUS's record, when STATUS writes it at [`OUT`].
const STATUS_AT: GuestPtr<StatusRecord> = GuestPtr::new(OUT);
const DATA: u64 = BASE + 0x8000;
const GUID_AT: u64 = BASE + 0x100;
const EVENT: u64 = 0x44;
/// A second event, with its own count.
const EVENT2: u64 = 0x4C;
/// A mutant's handle: `NtSetEvent` answers OBJECT_TYPE_MISMATCH.
const MUTANT: u64 = 0x50;
/// An event opened with SYNCHRONIZE only: `NtSetEvent` answers
/// ACCESS_DENIED.
const WAIT_ONLY: u64 = 0x54;

// ------------------------------------------------------------ the mock

#[derive(Debug)]
struct Dev {
    direction: Direction,
    spec: StreamSpec,
    queue: VecDeque<u8>,
    running: bool,
    written: bool,
    counters: StreamCounters,
    gain: f32,
    format: DeviceFormat,
    key: u32,
    wake: OwnedFd,
}

/// One mock stream: the test moves its device explicitly.
#[derive(Clone, Debug)]
struct Mock(Arc<Mutex<Dev>>);

static KEYS: AtomicU32 = AtomicU32::new(100);

thread_local! {
    /// The mocks opened on this thread, by raw stream id.
    static OPENED: RefCell<HashMap<u64, Mock>> = RefCell::default();
}

fn mock(id: u64) -> Mock {
    OPENED.with(|o| o.borrow()[&id].clone())
}

impl Mock {
    fn new(direction: Direction, spec: StreamSpec) -> Self {
        let format = DeviceFormat { format: Some(SampleFormat::F32), channels: 2, freq: 48000, sample_frames: 480 };
        Mock(Arc::new(Mutex::new(Dev {
            direction,
            spec,
            queue: VecDeque::new(),
            running: false,
            written: false,
            counters: StreamCounters::default(),
            gain: 1.0,
            format,
            key: KEYS.fetch_add(1, Ordering::Relaxed),
            wake: sys::notify::wake_eventfd().unwrap(),
        })))
    }

    fn dev(&self) -> std::sync::MutexGuard<'_, Dev> {
        lock(&self.0)
    }

    /// The device takes `frames` (a playback callback).
    fn take(&self, frames: usize) {
        let mut d = self.dev();
        let fb = d.spec.frame_bytes() as usize;
        let n = (frames * fb).min(d.queue.len());
        d.queue.drain(..n);
        d.counters.frames += (n / fb) as u64;
        if n < frames * fb && d.written && d.running {
            d.counters.underflows += 1;
            d.counters.silent_frames += (frames - n / fb) as u64;
        }
        Self::called(&mut d);
    }

    /// The device delivers `frames` of `value` (a capture callback).
    fn deliver(&self, frames: usize, value: u8) {
        let mut d = self.dev();
        let fb = d.spec.frame_bytes() as usize;
        d.queue.extend(std::iter::repeat_n(value, frames * fb));
        d.counters.frames += frames as u64;
        Self::called(&mut d);
    }

    fn called(d: &mut Dev) {
        d.counters.callbacks += 1;
        d.counters.last_callback_ns = 4_000_000_000;
        sys::notify::signal(&d.wake).unwrap();
    }
}

impl StreamBackend for Mock {
    fn put(&self, bytes: &[u8]) -> Result<(), String> {
        let mut d = self.dev();
        assert_eq!(d.direction, Direction::Playback, "the model refuses first");
        d.queue.extend(bytes);
        d.written = true;
        Ok(())
    }
    fn get(&self, out: &mut [u8]) -> Result<usize, String> {
        let mut d = self.dev();
        assert_eq!(d.direction, Direction::Recording, "the model refuses first");
        let fb = d.spec.frame_bytes() as usize;
        let n = (out.len() - out.len() % fb).min(d.queue.len());
        for (o, b) in out.iter_mut().zip(d.queue.drain(..n)) {
            *o = b;
        }
        Ok(n)
    }
    fn queued_bytes(&self) -> Result<usize, String> {
        Ok(self.dev().queue.len())
    }
    fn clear(&self) -> Result<(), String> {
        let mut d = self.dev();
        d.queue.clear();
        d.written = false;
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
        sys::notify::drain(&self.dev().wake).map_err(|e| e.to_string())
    }
    fn key(&self) -> u32 {
        self.dev().key
    }
    fn now_ns(&self) -> u64 {
        5_000_000_000
    }
}

impl Streams for Mock {
    fn open(table: &StreamTable<Self>, client: &Client, request: &OpenRequest) -> Result<Opened, StreamError> {
        let snapshot = client.audio_endpoints();
        let mut made = None;
        let opened = table.open_with(
            request,
            |d, g| {
                snapshot
                    .endpoints
                    .iter()
                    .any(|e| e.direction == d && e.guid == *g && e.state == State::Active)
                    .then_some(1)
            },
            |direction, _target: Target, spec, _map| {
                let m = Mock::new(direction, spec);
                made = Some(m.clone());
                Ok(m)
            },
        )?;
        OPENED.with(|o| o.borrow_mut().insert(opened.id.to_raw(), made.expect("opened")));
        Ok(opened)
    }
    fn wake_fd(_table: &StreamTable<Self>, id: StreamId) -> Result<Holder, StreamError> {
        let fd = mock(id.to_raw()).dev().wake.try_clone().map_err(|e| StreamError::Backend(e.to_string()))?;
        Ok(Arc::new(fd))
    }
}

// ------------------------------------------------------------ the fake reactor

type Watch = (u64, Holder, Arc<dyn Readable>);

/// A reactor double: it keeps each watch, and the test fires it.
#[derive(Default)]
struct Fake {
    refuse: AtomicBool,
    next: AtomicU64,
    watches: Mutex<Vec<Watch>>,
    unwatched: Mutex<Vec<u64>>,
}

impl std::fmt::Debug for Fake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Fake")
    }
}

impl Executor for Fake {
    fn ready(&self) -> Result<(), NtStatus> {
        Ok(())
    }
    fn submit(&self, job: AsyncJob) -> Result<(), (AsyncJob, NtStatus)> {
        Err((job, NtStatus::NOT_SUPPORTED))
    }
    fn cancel(&self, _: CancelTicket) -> bool {
        false
    }
    fn watch(&self, fd: Holder, target: Arc<dyn Readable>) -> Result<u64, NtStatus> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let key = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        lock(&self.watches).push((key, fd, target));
        Ok(key)
    }
    fn unwatch(&self, key: u64) {
        lock(&self.unwatched).push(key);
    }
}

impl Fake {
    /// The latest watch's descriptor became readable: run its target.
    fn fire_last(&self) -> bool {
        let t = lock(&self.watches).last().map(|w| w.2.clone()).expect("a watch");
        t.readable()
    }
    fn count(&self) -> usize {
        lock(&self.watches).len()
    }
}

// ------------------------------------------------------------ the harness

struct H {
    mem: VecMemory,
    /// [`EVENT`]'s signals.
    hits: Arc<AtomicUsize>,
    /// [`EVENT2`]'s signals.
    hits2: Arc<AtomicUsize>,
    /// The handles the guest closed: they no longer resolve.
    closed: Mutex<Vec<u64>>,
    /// How many times a handle was looked up.
    lookups: AtomicUsize,
    logs: Mutex<Vec<String>>,
}

impl H {
    fn new() -> H {
        let mem = VecMemory::new();
        mem.map(BASE, 0x20_000);
        H {
            mem,
            hits: Arc::default(),
            hits2: Arc::default(),
            closed: Mutex::default(),
            lookups: AtomicUsize::new(0),
            logs: Mutex::default(),
        }
    }

    fn call<B: Streams>(&self, s: &Arc<AudioState<B>>, client: Option<&Client>, args: &[u64]) -> u64 {
        let mut a = [0u64; 12];
        a[..args.len()].copy_from_slice(args);
        // The runtime's `audio_event` double: the statuses `NtSetEvent`
        // gives (`nt_layer::NtLayer::event_object`), and the event object
        // kept, so a closed handle's signal still counts.
        let event = |h: u64| -> Result<Signal, NtStatus> {
            self.lookups.fetch_add(1, Ordering::Relaxed);
            if nt_types::Handle(h).is_pseudo() {
                return Err(NtStatus::OBJECT_TYPE_MISMATCH);
            }
            if lock(&self.closed).contains(&h) {
                return Err(NtStatus::INVALID_HANDLE);
            }
            let hits = match h {
                EVENT => self.hits.clone(),
                EVENT2 => self.hits2.clone(),
                MUTANT => return Err(NtStatus::OBJECT_TYPE_MISMATCH),
                WAIT_ONLY => return Err(NtStatus::ACCESS_DENIED),
                _ => return Err(NtStatus::INVALID_HANDLE),
            };
            Ok(Arc::new(move || {
                hits.fetch_add(1, Ordering::Relaxed);
            }))
        };
        let qpc = |ns: u64| ns / 100 + 7;
        let log = |m: &str| lock(&self.logs).push(m.to_string());
        let env = Env { mem: &self.mem, client, event: &event, qpc: &qpc, log: &log };
        s.call(&a, &env)
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::Relaxed)
    }

    fn hits2(&self) -> usize {
        self.hits2.load(Ordering::Relaxed)
    }

    /// The guest closes handle `h` (NtClose).
    fn close_handle(&self, h: u64) {
        lock(&self.closed).push(h);
    }

    fn lookups(&self) -> usize {
        self.lookups.load(Ordering::Relaxed)
    }
}

fn st(s: NtStatus) -> u64 {
    u64::from(s.to_raw())
}

fn st_with(s: NtStatus, high: u64) -> u64 {
    st(s) | high << 32
}

/// 16-bit stereo PCM at 48 kHz, no mask.
const PCM16: [u64; 6] = [sel::TAG_PCM, 16, 16, 2, 48000, sel::NO_MASK];

/// OPEN's arguments.
fn open_args(direction: u64, guid: u64, format: [u64; 6], capacity: u64, event: u64, out: u64) -> Vec<u64> {
    let mut v = vec![sel::OPEN, direction, guid];
    v.extend(format);
    v.extend([capacity, event, out]);
    v
}

/// OPEN's record: (id, capacity, min, max).
fn open_record_at(h: &H, at: u64) -> (u64, u32, u32, u32) {
    let b = h.mem.read_vec(at, sel::OPEN_SIZE).unwrap();
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    (u64::from_le_bytes(b[..8].try_into().unwrap()), u(8), u(12), u(16))
}

/// A client whose owner never runs: no endpoint, so only default streams
/// open (the mock ignores the target).
struct Idle;
impl Backend for Idle {
    fn tid(&self) -> u32 {
        1
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        Err("no video".into())
    }
    fn pump(&mut self) {}
    fn shutdown(&mut self) {}
}

fn idle_client() -> (Owner<Idle>, Client) {
    Owner::new(Idle)
}

// ------------------------------------------------------------ tests

/// Without the audio part (a failed start): START's status, an empty
/// table, NO_SUCH_DEVICE for FORMAT and OPEN, and every argument check.
#[test]
fn without_audio_every_selector_checks_its_arguments() {
    let h = H::new();
    let s = AudioState::<Mock>::new(None);
    let call = |args: &[u64]| h.call(&s, None, args);
    assert_eq!(call(&[sel::START]), st(NtStatus::DEVICE_NOT_CONNECTED));
    assert_eq!(call(&[99]), st(NtStatus::NOT_IMPLEMENTED));
    // ENDPOINTS: generation 0, no endpoint; the header needs its buffer.
    h.mem.write(OUT, &[0xcc; 32]).unwrap();
    assert_eq!(call(&[sel::ENDPOINTS, OUT, 0, 64]), 0);
    assert_eq!(h.mem.read_vec(OUT, 16).unwrap(), [0; 16]);
    assert_eq!(h.mem.read_vec(OUT + 16, 4).unwrap(), [0xcc; 4], "no record");
    assert_eq!(call(&[sel::ENDPOINTS, BAD, 0, 64]), st(NtStatus::ACCESS_VIOLATION));
    // NOTIFICATIONS: nothing queued, nothing touched.
    assert_eq!(call(&[sel::NOTIFICATIONS, BAD, 64]), 0);
    // NOTIFY: the event handle answers as NtSetEvent would.
    assert_eq!(call(&[sel::NOTIFY, 0x48]), st(NtStatus::INVALID_HANDLE));
    assert_eq!(call(&[sel::NOTIFY, EVENT]), 0);
    assert_eq!(call(&[sel::NOTIFY, 0]), 0);
    // FORMAT: scalars first, then the GUID, then the endpoint.
    let format = |direction: u64, guid: u64, f: [u64; 6]| {
        let mut v = vec![sel::FORMAT, direction, guid];
        v.extend(f);
        call(&v)
    };
    assert_eq!(format(2, 0, PCM16), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(format(0, 0, [2, 16, 16, 2, 48000, sel::NO_MASK]), st_with(NtStatus::NOT_SUPPORTED, 1));
    assert_eq!(format(0, 0, [1, 16, 16, 2, 48000, 1 << 33]), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(format(0, 0, [1, 1 << 16, 16, 2, 48000, sel::NO_MASK]), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(format(0, BAD, PCM16), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(format(0, 0, PCM16), st(NtStatus::NO_SUCH_DEVICE));
    assert_eq!(format(1, GUID_AT, PCM16), st(NtStatus::NO_SUCH_DEVICE));
    // OPEN: its record's place first, the event, then no device.
    assert_eq!(call(&open_args(0, 0, PCM16, 0, 0, 0)), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(call(&open_args(0, 0, PCM16, 1 << 32, 0, OUT)), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(call(&open_args(0, 0, PCM16, 0, 0x48, OUT)), st(NtStatus::INVALID_HANDLE));
    assert_eq!(call(&open_args(0, 0, PCM16, 0, EVENT, OUT)), st(NtStatus::NO_SUCH_DEVICE));
    // Stream selectors: no such stream; scalars before the stream.
    let stale = 1 << 8;
    for sel in [sel::CLOSE, sel::START_STREAM, sel::STOP_STREAM, sel::RESET] {
        assert_eq!(call(&[sel, 0]), st(NtStatus::INVALID_HANDLE), "0 is never an id");
        assert_eq!(call(&[sel, 64]), st(NtStatus::INVALID_HANDLE), "slot 64");
        assert_eq!(call(&[sel, stale]), st(NtStatus::INVALID_HANDLE));
    }
    assert_eq!(call(&[sel::WRITE, stale, DATA, 1, 2]), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(call(&[sel::WRITE, stale, DATA, 1 << 32, 0]), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(call(&[sel::WRITE, stale, DATA, 1, 0]), st(NtStatus::INVALID_HANDLE));
    assert_eq!(call(&[sel::READ, stale, 0, 1]), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(call(&[sel::READ, stale, OUT, 1]), st(NtStatus::INVALID_HANDLE));
    assert_eq!(call(&[sel::STATUS, stale, 0]), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(call(&[sel::STATUS, stale, OUT]), st(NtStatus::INVALID_HANDLE));
    assert_eq!(call(&[sel::GAIN, stale, 1 << 32, 0, 0]), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(call(&[sel::GAIN, stale, 0, DATA, 9]), st(NtStatus::INVALID_PARAMETER), "at most 8 factors");
    assert_eq!(call(&[sel::GAIN, stale, 0, BAD, 2]), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(call(&[sel::GAIN, stale, 0, 0, 0]), st(NtStatus::INVALID_HANDLE));
    assert!(lock(&h.logs).is_empty());
}

/// A playback stream's life: OPEN's record and relay, Start/Stop's
/// answers, the copy, backpressure, STATUS's record, Reset, GAIN, the
/// relay's signal and CLOSE.
#[test]
fn a_playback_stream_through_the_bridge() {
    let h = H::new();
    let fake = Arc::new(Fake::default());
    let s = AudioState::<Mock>::new(Some(fake.clone()));
    let (_owner, client) = idle_client();
    let call = |args: &[u64]| h.call(&s, Some(&client), args);

    // The capacity is raised to one device buffer (D474 item 1).
    assert_eq!(call(&open_args(0, 0, PCM16, 0, EVENT, OUT)), 0);
    let (id, capacity, min, max) = open_record_at(&h, OUT);
    assert_eq!((capacity, min, max), (480, 0, 0));
    assert_ne!(id, 0);
    assert_eq!(fake.count(), 1, "the relay is armed");
    assert_eq!(call(&[sel::CLOSE, id]), 0);
    assert_eq!(*lock(&fake.unwatched), [1], "CLOSE ends the watch");
    assert!(!fake.fire_last(), "a late wake ends the watch");
    // Too large: the minimum is unknown before the device opened.
    assert_eq!(call(&open_args(0, 0, PCM16, 96001, 0, OUT)), st(NtStatus::INVALID_BUFFER_SIZE));
    assert_eq!(open_record_at(&h, OUT), (0, 96001, 0, 96000));
    // A refused format names its reason (5: no FLC in stereo).
    let flc = [sel::TAG_PCM, 16, 16, 2, 48000, 0x40 | 0x1];
    assert_eq!(call(&open_args(0, 0, flc, 0, 0, OUT)), st_with(NtStatus::NOT_SUPPORTED, 5));

    assert_eq!(call(&open_args(0, 0, PCM16, 4800, EVENT, OUT)), 0);
    let (id, capacity, ..) = open_record_at(&h, OUT);
    assert_eq!(capacity, 4800);
    let m = mock(id);
    // Start and Stop say whether the state changed.
    assert_eq!(call(&[sel::START_STREAM, id]), 1 << 32);
    assert_eq!(call(&[sel::START_STREAM, id]), 0);
    // READ is capture's.
    assert_eq!(call(&[sel::READ, id, OUT, 10]), st(NtStatus::INVALID_DEVICE_REQUEST));
    // A write is copied once, whole.
    let pcm: Vec<u8> = (0..400u32 * 4).map(|i| i as u8).collect();
    h.mem.write(DATA, &pcm).unwrap();
    assert_eq!(call(&[sel::WRITE, id, DATA, 400, 0]), 0);
    assert_eq!(m.dev().queue.iter().copied().collect::<Vec<_>>(), pcm);
    // A bad pointer changes nothing.
    assert_eq!(call(&[sel::WRITE, id, BAD, 10, 0]), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(m.dev().queue.len(), 1600);
    // Silence reads nothing.
    assert_eq!(call(&[sel::WRITE, id, BAD, 100, sel::SILENT]), 0);
    assert_eq!(m.dev().queue.len(), 2000);
    // Backpressure: refused whole, the padding in the high half.
    assert_eq!(call(&[sel::WRITE, id, DATA, 4301, 0]), st_with(NtStatus::BUFFER_TOO_SMALL, 500));
    assert_eq!(m.dev().queue.len(), 2000);
    // The device takes 300 frames: the relay signals the event.
    m.take(300);
    let before = h.hits();
    assert!(fake.fire_last());
    assert_eq!(h.hits(), before + 1);
    assert!(fake.fire_last(), "no callback since: no signal");
    assert_eq!(h.hits(), before + 1);
    // STATUS's record.
    h.mem.write(OUT, &[0xcc; 200]).unwrap();
    assert_eq!(call(&[sel::STATUS, id, OUT]), 0);
    let b = h.mem.read_vec(OUT, 200).unwrap();
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    assert_eq!((u32_at(0), u32_at(4), u64_at(8)), (0, 1, 0), "playback, running, epoch 0");
    assert_eq!((u32_at(16), u32_at(20)), (4800, 200), "capacity, padding");
    assert_eq!((u64_at(24), u64_at(32)), (500, 300), "written, consumed");
    assert_eq!((u64_at(40), u64_at(48)), (0, 0));
    assert_eq!((u32_at(56), u32_at(60)), (480, 1), "the period, the format known");
    assert_eq!((u32_at(64), u32_at(68), u32_at(72), u32_at(76)), (0x8120, 2, 48000, 480));
    assert_eq!((u64_at(80), u64_at(88)), (40_000_007, 50_000_007), "QPC units");
    assert_eq!(u64_at(112), 1, "one overflow");
    assert_eq!(&b[sel::STATUS_SIZE..], [0xcc; 200 - sel::STATUS_SIZE]);
    assert_eq!(call(&[sel::STATUS, id, BAD]), st(NtStatus::ACCESS_VIOLATION));
    // Reset only when stopped.
    assert_eq!(call(&[sel::RESET, id]), st(NtStatus::INVALID_DEVICE_STATE));
    assert_eq!(call(&[sel::STOP_STREAM, id]), 1 << 32);
    assert_eq!(call(&[sel::STOP_STREAM, id]), 0);
    assert_eq!(call(&[sel::RESET, id]), 0);
    assert_eq!(call(&[sel::STATUS, id, OUT]), 0);
    assert_eq!(h.mem.read_pod(field!(STATUS_AT, StatusRecord.epoch)).unwrap(), 1, "a new epoch");
    // GAIN: the scalar and one factor per channel.
    h.mem.write(DATA, &[0.5f32.to_le_bytes(), 1.0f32.to_le_bytes()].concat()).unwrap();
    assert_eq!(call(&[sel::GAIN, id, u64::from(0.25f32.to_bits()), DATA, 2]), 0);
    assert_eq!(m.dev().gain, 0.25);
    assert_eq!(call(&[sel::GAIN, id, u64::from(1f32.to_bits()), DATA, 1]), st(NtStatus::INVALID_PARAMETER));
    assert_eq!(call(&[sel::GAIN, id, u64::from((-1f32).to_bits()), 0, 0]), st(NtStatus::INVALID_PARAMETER));
    // CLOSE, then the id is stale.
    assert_eq!(call(&[sel::CLOSE, id]), 0);
    assert_eq!(call(&[sel::CLOSE, id]), st(NtStatus::INVALID_HANDLE));
    assert_eq!(*lock(&fake.unwatched), [1, 2]);
}

/// A capture stream: READ's frames, a failed copy reported as a
/// discontinuity, WRITE refused as playback's.
#[test]
fn a_capture_stream_reads_and_reports_lost_frames() {
    let h = H::new();
    let fake = Arc::new(Fake::default());
    let s = AudioState::<Mock>::new(Some(fake.clone()));
    let (_owner, client) = idle_client();
    let call = |args: &[u64]| h.call(&s, Some(&client), args);
    assert_eq!(call(&open_args(1, 0, PCM16, 960, 0, OUT)), 0);
    let (id, ..) = open_record_at(&h, OUT);
    let m = mock(id);
    assert_eq!(call(&[sel::WRITE, id, DATA, 1, 0]), st(NtStatus::INVALID_DEVICE_REQUEST));
    assert_eq!(call(&[sel::START_STREAM, id]), 1 << 32);
    assert_eq!(call(&[sel::READ, id, OUT, 100]), 0, "nothing yet");
    m.deliver(100, 7);
    assert!(fake.fire_last());
    assert_eq!(h.hits(), 0, "no event given");
    assert_eq!(call(&[sel::READ, id, OUT, 60]), 60 << 32);
    assert_eq!(h.mem.read_vec(OUT, 240).unwrap(), vec![7; 240]);
    // A buffer that cannot be written: those frames are lost.
    assert_eq!(call(&[sel::READ, id, BAD, 30]), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(call(&[sel::READ, id, OUT, 30]), 10 << 32 | sel::DISCONTINUITY);
    assert_eq!(call(&[sel::READ, id, OUT, 30]), 0);
    // Past the capacity the relay trims and the next read says so.
    m.deliver(1000, 9);
    assert!(fake.fire_last());
    assert_eq!(call(&[sel::READ, id, OUT, 2000]), 960 << 32 | sel::DISCONTINUITY);
    assert_eq!(call(&[sel::STATUS, id, OUT]), 0);
    assert_eq!(h.mem.read_u32(OUT).unwrap(), 1, "capture");
}

/// D475 item 7 and D469's bounds: 64 streams; a relay that cannot be armed
/// undoes the OPEN; an OPEN record that cannot be written closes the
/// stream; `close_all` ends every watch.
#[test]
fn opens_are_bounded_and_undone_on_failure() {
    let h = H::new();
    let (_owner, client) = idle_client();
    // No reactor: no stream.
    let s = AudioState::<Mock>::new(None);
    assert_eq!(h.call(&s, Some(&client), &open_args(0, 0, PCM16, 0, 0, OUT)), st(NtStatus::INSUFFICIENT_RESOURCES));
    assert!(s.table.is_empty());
    let fake = Arc::new(Fake::default());
    let s = AudioState::<Mock>::new(Some(fake.clone()));
    let call = |args: &[u64]| h.call(&s, Some(&client), args);
    fake.refuse.store(true, Ordering::Relaxed);
    assert_eq!(call(&open_args(0, 0, PCM16, 0, 0, OUT)), st(NtStatus::INSUFFICIENT_RESOURCES));
    assert!(s.table.is_empty());
    assert!(lock(&s.inner).streams.is_empty());
    fake.refuse.store(false, Ordering::Relaxed);
    // A record that cannot be written once the stream is open: the stream
    // closes again and its watch ends.
    assert_eq!(call(&open_args(0, 0, PCM16, 0, 0, BAD)), st(NtStatus::ACCESS_VIOLATION));
    assert!(s.table.is_empty(), "closed again");
    assert_eq!(*lock(&fake.unwatched), [1]);
    for i in 0..64 {
        assert_eq!(call(&open_args(0, 0, PCM16, 0, 0, OUT + 32 * i)), 0, "stream {i}");
    }
    assert_eq!(call(&open_args(0, 0, PCM16, 0, 0, OUT)), st(NtStatus::INSUFFICIENT_RESOURCES));
    assert_eq!(s.table.len(), 64);
    s.close_all();
    assert!(s.table.is_empty());
    assert_eq!(lock(&fake.unwatched).len(), 65);
}

/// The OPEN, STATUS and NOTIFICATIONS records with every field distinct,
/// against `docs/abi.md`'s offsets laid out by hand: the fields wasapi
/// never reads (OPEN's minimum and maximum, STATUS's device buffer, format,
/// callback time and five counts) included (D709).
#[test]
fn the_records_carry_every_field_at_the_abi_offsets() {
    let mut want = [0u8; 24];
    want[..8].copy_from_slice(&0x0102_0304_0506_0708u64.to_le_bytes());
    want[8..12].copy_from_slice(&11u32.to_le_bytes());
    want[12..16].copy_from_slice(&12u32.to_le_bytes());
    want[16..20].copy_from_slice(&13u32.to_le_bytes());
    assert_eq!(to_bytes(&open_record(0x0102_0304_0506_0708, 11, 12, 13)), want, "u32 0 at 20");

    let format = DeviceFormat { format: Some(SampleFormat::F32), channels: 6, freq: 44_100, sample_frames: 512 };
    let status = StreamStatus {
        direction: Direction::Recording,
        state: StreamState::Invalidated,
        epoch: 3,
        capacity: 4,
        padding: 5,
        written: 6,
        consumed: 7,
        delivered: 8,
        captured: 9,
        device_format: Some(format),
        device_buffer_frames: 10,
        last_callback_ns: 11,
        query_ns: 12,
        underflows: 13,
        silent_frames: 14,
        overflows: 15,
        discontinuities: 16,
        reroutes: 17,
    };
    let qpc = |ns: u64| ns + 1000;
    let mut want = [0u8; 136];
    let mut put = |at: usize, v: &[u8]| want[at..at + v.len()].copy_from_slice(v);
    put(0, &1u32.to_le_bytes());
    put(4, &2u32.to_le_bytes());
    put(8, &3u64.to_le_bytes());
    put(16, &4u32.to_le_bytes());
    put(20, &5u32.to_le_bytes());
    for (i, v) in [6u64, 7, 8, 9].iter().enumerate() {
        put(24 + 8 * i, &v.to_le_bytes());
    }
    put(56, &10u32.to_le_bytes());
    put(60, &1u32.to_le_bytes());
    for (i, v) in [0x8120u32, 6, 44_100, 512].iter().enumerate() {
        put(64 + 4 * i, &v.to_le_bytes());
    }
    put(80, &1011u64.to_le_bytes());
    put(88, &1012u64.to_le_bytes());
    for (i, v) in [13u64, 14, 15, 16, 17].iter().enumerate() {
        put(96 + 8 * i, &v.to_le_bytes());
    }
    assert_eq!(to_bytes(&status_record(&status, &qpc)), want);
    // No device format and no callback yet: the flag, the format and the
    // callback time stay 0.
    let bare = StreamStatus { device_format: None, last_callback_ns: 0, ..status };
    want[60..80].fill(0);
    want[80..88].fill(0);
    assert_eq!(to_bytes(&status_record(&bare, &qpc)), want);

    let g = Guid { data1: 0x1122_3344, data2: 0x5566, data3: 0x7788, data4: [1, 2, 3, 4, 5, 6, 7, 8] };
    let note =
        Notification { generation: 99, direction: Direction::Recording, change: Change::FormatChanged(g, format) };
    let mut want = [0u8; 48];
    want[..8].copy_from_slice(&99u64.to_le_bytes());
    want[8..12].copy_from_slice(&1u32.to_le_bytes());
    want[12..16].copy_from_slice(&sel::KIND_FORMAT_CHANGED.to_le_bytes());
    want[16..32].copy_from_slice(&[0x44, 0x33, 0x22, 0x11, 0x66, 0x55, 0x88, 0x77, 1, 2, 3, 4, 5, 6, 7, 8]);
    for (i, v) in [0x8120u32, 6, 44_100, 512].iter().enumerate() {
        want[32 + 4 * i..36 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    assert_eq!(to_bytes(&notification_record(&note)), want);
    let none = Notification { generation: 99, direction: Direction::Playback, change: Change::DefaultChanged(None) };
    let mut want = [0u8; 48];
    want[..8].copy_from_slice(&99u64.to_le_bytes());
    want[12..16].copy_from_slice(&sel::KIND_DEFAULT_CHANGED.to_le_bytes());
    assert_eq!(to_bytes(&notification_record(&none)), want, "no GUID, no format");
}

/// EVENT (D478): set after OPEN, replaced, refused without a change,
/// cleared; the kept object outlives its handle; a stale id answers before
/// the handle is looked at.
#[test]
fn the_event_selector_sets_replaces_and_clears_a_streams_event() {
    let h = H::new();
    let fake = Arc::new(Fake::default());
    let s = AudioState::<Mock>::new(Some(fake.clone()));
    let (_owner, client) = idle_client();
    let call = |args: &[u64]| h.call(&s, Some(&client), args);
    // OPEN without an event, as IAudioClient::Initialize does.
    assert_eq!(call(&open_args(0, 0, PCM16, 0, 0, OUT)), 0);
    let (id, ..) = open_record_at(&h, OUT);
    let m = mock(id);
    assert_eq!(call(&[sel::START_STREAM, id]), 1 << 32);
    // A callback, then the relay's wake.
    let wake = || {
        m.take(10);
        assert!(fake.fire_last(), "the watch stays");
    };
    let counts = || (h.hits(), h.hits2());
    wake();
    assert_eq!(counts(), (0, 0), "no event yet");
    // Set after OPEN: the next wake signals it.
    assert_eq!(call(&[sel::EVENT, id, EVENT]), 0);
    wake();
    assert_eq!(counts(), (1, 0));
    // Replaced: only the new event is signalled.
    assert_eq!(call(&[sel::EVENT, id, EVENT2]), 0);
    wake();
    assert_eq!(counts(), (1, 1));
    // Refused as NtSetEvent refuses them; the event stays.
    for (handle, status) in [
        (0x7FF0, NtStatus::INVALID_HANDLE),
        (MUTANT, NtStatus::OBJECT_TYPE_MISMATCH),
        (WAIT_ONLY, NtStatus::ACCESS_DENIED),
        (nt_types::Handle::CURRENT_PROCESS.0, NtStatus::OBJECT_TYPE_MISMATCH),
        (nt_types::Handle::CURRENT_THREAD.0, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        assert_eq!(call(&[sel::EVENT, id, handle]), st(status), "{handle:#x}");
        wake();
    }
    assert_eq!(counts(), (1, 6), "the old event still signalled");
    // Cleared: nothing is signalled.
    assert_eq!(call(&[sel::EVENT, id, 0]), 0);
    wake();
    assert_eq!(counts(), (1, 6));
    assert_eq!(call(&[sel::EVENT, id, 0]), 0, "clearing twice");
    // The object is kept: closing the guest's handle stops nothing.
    assert_eq!(call(&[sel::EVENT, id, EVENT]), 0);
    h.close_handle(EVENT);
    assert_eq!(call(&[sel::NOTIFY, EVENT]), st(NtStatus::INVALID_HANDLE), "the handle is gone");
    wake();
    wake();
    assert_eq!(counts(), (3, 6));
    // No stream lock, no backend, no new watch.
    assert_eq!(fake.count(), 1);
    assert_eq!(m.dev().queue.len(), 0);
    // A stale, closed or malformed id: refused before the handle is looked
    // at, whatever the handle.
    assert_eq!(call(&[sel::CLOSE, id]), 0);
    let before = h.lookups();
    for v in [id, 0, 64, 1 << 8] {
        for handle in [EVENT2, 0x7FF0, MUTANT, nt_types::Handle::CURRENT_PROCESS.0, 0] {
            assert_eq!(call(&[sel::EVENT, v, handle]), st(NtStatus::INVALID_HANDLE), "{v:#x} {handle:#x}");
        }
    }
    assert_eq!(h.lookups(), before, "no handle looked up");
    assert!(!fake.fire_last(), "a late wake ends the watch");
    assert_eq!(counts(), (3, 6));
    // Without the audio part every id is stale.
    let s = AudioState::<Mock>::new(None);
    assert_eq!(h.call(&s, None, &[sel::EVENT, 1 << 8, EVENT2]), st(NtStatus::INVALID_HANDLE));
    assert_eq!(h.lookups(), before);
    assert!(lock(&h.logs).is_empty());
}

// ------------------------------------------------------------ with a platform

type Records = Arc<Mutex<Vec<AudioEvent>>>;

/// A platform double whose audio part lists a sink and a microphone.
struct Sound {
    on: bool,
    records: Records,
}

fn device(instance: u32, direction: Direction, name: &str) -> AudioDevice {
    let format = DeviceFormat { format: Some(SampleFormat::S16), channels: 2, freq: 44100, sample_frames: 1024 };
    AudioDevice { instance, direction, name: name.into(), format }
}

impl Backend for Sound {
    fn tid(&self) -> u32 {
        1
    }
    fn initialize_video(&mut self) -> Result<String, String> {
        Err("no video".into())
    }
    fn pump(&mut self) {}
    fn shutdown(&mut self) {}
    fn audio(&mut self, _: A) -> Result<Vec<AudioEvent>, String> {
        self.on = true;
        let long: String = "\u{1F50A}".repeat(200);
        Ok(vec![
            AudioEvent::Added(device(2, Direction::Playback, "Sink")),
            AudioEvent::Added(device(3, Direction::Playback, &long)),
            AudioEvent::Added(device(4, Direction::Recording, "Mic")),
            AudioEvent::DefaultChanged { direction: Direction::Playback, name: Some("Sink".into()) },
            AudioEvent::DefaultChanged { direction: Direction::Recording, name: Some("Mic".into()) },
        ])
    }
    fn audio_events(&mut self) -> Vec<AudioEvent> {
        std::mem::take(&mut *lock(&self.records))
    }
    fn audio_on(&self) -> bool {
        self.on
    }
}

fn until(what: &str, f: impl Fn() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while !f() {
        assert!(std::time::Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// ENDPOINTS' records and paging, FORMAT on fixed and default endpoints,
/// NOTIFICATIONS through the waker and the NOTIFY event, and a fixed
/// stream invalidated by its device's loss (the waker signals its event).
#[test]
fn endpoints_notifications_and_device_loss_through_the_waker() {
    let h = H::new();
    let records: Records = Arc::default();
    let (mut owner, client) = Owner::new(Sound { on: false, records: records.clone() });
    let fake = Arc::new(Fake::default());
    let s = AudioState::<Mock>::new(Some(fake.clone()));
    let (st8, cl) = (s.clone(), client.clone());
    client.set_audio_waker(Arc::new(move || st8.wake(&cl)));
    let join = std::thread::spawn(move || owner.run(|| {}));
    let start = client
        .submit(client.generation(), Command::Audio(A::Start { stream_name: "t.exe".into() }))
        .unwrap()
        .wait(Duration::from_secs(5));
    assert!(start.is_ok());
    let call = |args: &[u64]| h.call(&s, Some(&client), args);
    assert_eq!(call(&[sel::START]), 0);

    // ENDPOINTS: the header, then the records in arrival order.
    assert_eq!(call(&[sel::ENDPOINTS, OUT, 0, 100]), 3 << 32);
    let header = h.mem.read_pod(GuestPtr::<EndpointsHeader>::new(OUT)).unwrap();
    let generation = header.generation;
    assert!(generation > 0);
    assert_eq!((header.total, header.written), (3, 3));
    let rec = |i: u64| h.mem.read_vec(OUT + 16 + i * sel::ENDPOINT_SIZE as u64, sel::ENDPOINT_SIZE).unwrap();
    let u32_of = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let sink = rec(0);
    let snapshot = client.audio_endpoints();
    assert_eq!(&sink[..16], &snapshot.endpoints[0].guid.to_bytes());
    assert_eq!((u32_of(&sink, 16), u32_of(&sink, 20), u32_of(&sink, 24), u32_of(&sink, 28)), (0, 0, 1, 4));
    assert_eq!((u32_of(&sink, 32), u32_of(&sink, 36), u32_of(&sink, 40), u32_of(&sink, 44)), (0x8010, 2, 44100, 1024));
    let name: Vec<u16> = sink[48..58].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(String::from_utf16(&name[..4]).unwrap(), "Sink");
    assert_eq!(name[4], 0);
    // A long name: cut at 255 units, not inside a pair, its length kept.
    let long = rec(1);
    assert_eq!(u32_of(&long, 28), 400);
    let units: Vec<u16> = long[48..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    assert_eq!(units.iter().position(|&u| u == 0), Some(254), "127 whole pairs");
    assert_eq!(u32_of(&rec(2), 16), 1, "the microphone records");
    // Paging.
    h.mem.write(OUT, &[0xcc; 1200]).unwrap();
    assert_eq!(call(&[sel::ENDPOINTS, OUT, 1, 1]), 1 << 32);
    assert_eq!(h.mem.read_vec(OUT + 16, 16).unwrap(), long[..16]);
    let second = GuestPtr::<EndpointsHeader>::new(OUT).add(1).cast::<EndpointRecord>().add(1);
    assert_eq!(h.mem.read_pod(field!(second, EndpointRecord.guid).cast::<u32>()).unwrap(), 0xcccc_cccc);
    assert_eq!(call(&[sel::ENDPOINTS, OUT, 5, 10]), 0, "past the end");

    // FORMAT: fixed and default endpoints, direction checked.
    h.mem.write(GUID_AT, &sink[..16]).unwrap();
    let format = |direction: u64, guid: u64, f: [u64; 6]| {
        let mut v = vec![sel::FORMAT, direction, guid];
        v.extend(f);
        call(&v)
    };
    assert_eq!(format(0, GUID_AT, PCM16), 0);
    assert_eq!(format(1, GUID_AT, PCM16), st(NtStatus::NO_SUCH_DEVICE));
    assert_eq!(format(1, 0, PCM16), 0);
    assert_eq!(format(0, 0, [sel::TAG_FLOAT, 32, 32, 9, 48000, sel::NO_MASK]), st_with(NtStatus::NOT_SUPPORTED, 2));
    assert_eq!(format(0, 0, [sel::TAG_PCM, 16, 16, 2, 999, sel::NO_MASK]), st_with(NtStatus::NOT_SUPPORTED, 3));
    assert_eq!(format(0, 0, [sel::TAG_PCM, 16, 16, 2, 48000, 0x1]), st_with(NtStatus::NOT_SUPPORTED, 4));
    assert_eq!(format(0, 0, [sel::TAG_PCM, 12, 12, 2, 48000, sel::NO_MASK]), st_with(NtStatus::NOT_SUPPORTED, 1));

    // A fixed stream on the sink, with an event.
    assert_eq!(call(&open_args(0, GUID_AT, PCM16, 0, EVENT, OUT)), 0);
    let (id, ..) = open_record_at(&h, OUT);
    let key = mock(id).dev().key;
    assert_eq!(call(&open_args(1, GUID_AT, PCM16, 0, 0, OUT)), st(NtStatus::NO_SUCH_DEVICE), "not a capture endpoint");
    assert_eq!(call(&[sel::NOTIFY, EVENT]), 0);

    // The sink goes: its stream's loss and the removal, after a pump.
    let before = h.hits();
    lock(&records).extend([
        AudioEvent::StreamDeviceLost { key, direction: Direction::Playback },
        AudioEvent::Removed { instance: 2, direction: Direction::Playback },
    ]);
    until("the waker's signals", || h.hits() >= before + 2);
    assert_eq!(call(&[sel::WRITE, id, DATA, 1, 0]), st(NtStatus::DEVICE_REMOVED));
    assert_eq!(call(&[sel::STATUS, id, OUT]), 0);
    assert_eq!(h.mem.read_pod(field!(STATUS_AT, StatusRecord.state)).unwrap(), 2, "invalidated");
    // NOTIFICATIONS: a buffer that fails loses nothing; then one by one.
    assert_eq!(call(&[sel::NOTIFICATIONS, BAD, 64]), st(NtStatus::ACCESS_VIOLATION));
    assert_eq!(call(&[sel::NOTIFICATIONS, OUT, 1]), 1 << 32);
    let n = h.mem.read_vec(OUT, sel::NOTIFICATION_SIZE).unwrap();
    assert!(u64::from_le_bytes(n[..8].try_into().unwrap()) > generation);
    assert_eq!((u32_of(&n, 8), u32_of(&n, 12)), (0, sel::KIND_REMOVED));
    assert_eq!(&n[16..32], &sink[..16]);
    assert_eq!(call(&[sel::NOTIFICATIONS, OUT, 64]), 1 << 32);
    let n = h.mem.read_vec(OUT, sel::NOTIFICATION_SIZE).unwrap();
    assert_eq!(u32_of(&n, 12), sel::KIND_DEFAULT_CHANGED);
    assert_eq!(&n[16..32], &[0; 16], "no default now");
    assert_eq!(call(&[sel::NOTIFICATIONS, OUT, 64]), 0);
    // More than 64 changes: the oldest are dropped and `lost` is set once.
    let churn = (0..40).flat_map(|i| {
        [
            AudioEvent::Added(device(10 + i, Direction::Recording, &format!("m{i}"))),
            AudioEvent::Removed { instance: 10 + i, direction: Direction::Recording },
        ]
    });
    lock(&records).extend(churn);
    until("the 80 notifications", || {
        client.audio_endpoints().endpoints.iter().filter(|e| e.state == State::Absent).count() == 41
    });
    assert_eq!(call(&[sel::NOTIFICATIONS, OUT, 64]), 64 << 32 | sel::LOST);
    assert_eq!(call(&[sel::NOTIFICATIONS, OUT, 64]), 0);
    // PipeWire itself goes: the next call logs it, once.
    assert!(lock(&h.logs).is_empty());
    lock(&records).push(AudioEvent::ServerLost("PipeWire went away: x".into()));
    until("the loss to reach the runtime", || s.server_lost.get().is_some());
    for _ in 0..2 {
        assert_eq!(call(&[sel::NOTIFICATIONS, OUT, 64]), 0);
        assert_eq!(*lock(&h.logs), ["restriction audio-unavailable: PipeWire went away: x"]);
    }
    // The process ends: every stream closes before the platform stops.
    s.close_all();
    assert!(s.table.is_empty());
    client.stop();
    join.join().unwrap();
}

/// EVENT (D478) with the audio waker: an event set after OPEN receives the
/// waker's notice of a device loss, and EVENT on the invalidated stream is
/// accepted and its event woken.
#[test]
fn an_event_set_after_open_is_signalled_by_the_waker_and_after_invalidation() {
    let h = H::new();
    let records: Records = Arc::default();
    let (mut owner, client) = Owner::new(Sound { on: false, records: records.clone() });
    let fake = Arc::new(Fake::default());
    let s = AudioState::<Mock>::new(Some(fake.clone()));
    let (st8, cl) = (s.clone(), client.clone());
    client.set_audio_waker(Arc::new(move || st8.wake(&cl)));
    let join = std::thread::spawn(move || owner.run(|| {}));
    let start = client
        .submit(client.generation(), Command::Audio(A::Start { stream_name: "t.exe".into() }))
        .unwrap()
        .wait(Duration::from_secs(5));
    assert!(start.is_ok());
    let call = |args: &[u64]| h.call(&s, Some(&client), args);
    assert_eq!(call(&[sel::START]), 0);
    // A fixed stream on the sink, opened without an event.
    assert_eq!(call(&[sel::ENDPOINTS, OUT, 0, 1]), 1 << 32);
    let sink = h.mem.read_vec(OUT + 16, 16).unwrap();
    h.mem.write(GUID_AT, &sink).unwrap();
    assert_eq!(call(&open_args(0, GUID_AT, PCM16, 0, 0, OUT)), 0);
    let (id, ..) = open_record_at(&h, OUT);
    let m = mock(id);
    let key = m.dev().key;
    assert_eq!(call(&[sel::EVENT, id, EVENT2]), 0);
    // The sink's stream is lost: the waker's notice signals the new event.
    lock(&records).push(AudioEvent::StreamDeviceLost { key, direction: Direction::Playback });
    until("the waker's signal", || h.hits2() >= 1);
    assert_eq!(h.hits(), 0);
    assert_eq!(call(&[sel::STATUS, id, OUT]), 0);
    assert_eq!(h.mem.read_pod(field!(STATUS_AT, StatusRecord.state)).unwrap(), 2, "invalidated");
    // Invalidated: EVENT is still accepted, and a wake signals the event
    // it set, so the client sees AUDCLNT_E_DEVICE_INVALIDATED.
    assert_eq!(call(&[sel::EVENT, id, EVENT]), 0);
    m.take(1);
    assert!(fake.fire_last());
    assert_eq!((h.hits(), h.hits2()), (1, 1));
    assert_eq!(call(&[sel::WRITE, id, DATA, 1, 0]), st(NtStatus::DEVICE_REMOVED));
    s.close_all();
    client.stop();
    join.join().unwrap();
}

/// The relay on the real reactor (D298, D469): the stream's eventfd wakes
/// the reactor thread, which runs the wake handler and signals the event;
/// after CLOSE the watch is gone and a wake signals nothing.
#[test]
fn the_reactor_relays_a_streams_wakes_to_its_event() {
    let reactor = crate::io::Reactor::new(
        Arc::new(std::sync::Weak::<gateway::InProcessGateway>::new()),
        crate::io::Config::from_env(),
    )
    .unwrap();
    let h = H::new();
    let s = AudioState::<Mock>::new(Some(reactor.executor()));
    let (_owner, client) = idle_client();
    let call = |args: &[u64]| h.call(&s, Some(&client), args);
    match call(&open_args(0, 0, PCM16, 0, EVENT, OUT)) {
        0 => {}
        // A host without io_uring (Task 02 classifies it): no relay, no
        // stream.
        v if v == st(NtStatus::INSUFFICIENT_RESOURCES) => {
            eprintln!("no io_uring: the relay test is skipped");
            return;
        }
        v => panic!("{v:#x}"),
    }
    let (id, ..) = open_record_at(&h, OUT);
    let m = mock(id);
    assert_eq!(call(&[sel::START_STREAM, id]), 1 << 32);
    for n in 1..=3 {
        m.take(10);
        until("the relay's signal", || h.hits() >= n);
    }
    assert_eq!(call(&[sel::CLOSE, id]), 0);
    let after = h.hits();
    m.take(10);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(h.hits(), after, "no watch after CLOSE");
}
