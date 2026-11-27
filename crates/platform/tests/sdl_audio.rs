//! A real-SDL check of the platform's audio part (M9 Task 31, D467, D470):
//! the service's owner on the process's main thread (so no libtest
//! harness) starts SDL's audio through the `Audio(Start)` command, without
//! video, and the endpoint table and its notifications follow a hotplugged
//! sink, a default change, its removal and its return under the same GUID.
//! Then the stream model (D468, D473) runs on real SDL: the format hint, a
//! written-once stream draining to padding 0 (with and without SDL
//! resampling, the second through the relay's flush), an underflow,
//! backpressure, capture with its trimming, device loss and rerouting.
//! It runs only when asked (`cargo test -p platform --test sdl_audio --
//! --ignored`) and only inside an owned PipeWire instance: it skips unless
//! `MINWINE_AUDIO_LOOPBACK` names a directory and `XDG_RUNTIME_DIR` is that
//! directory (D470), so it never reaches the user's session. The instance
//! has the null sinks `minwine test sink` and `minwine mic feed` and the
//! loopback source `minwine test mic`. Every wait is bounded.

use std::process::Command as Process;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use platform::audio::format::{FormatTag, WaveFormat};
use platform::audio::stream::{
    DataError, Endpoint, OpenRequest, StreamChange, StreamError, StreamId, StreamNotice, StreamState, StreamTable,
};
use platform::audio::{Change, Command as A, Direction, Guid, Notification, Snapshot, State, endpoint_guid};
use platform::service::{Client, Command, Owner, Phase, SdlBackend};

const HOTPLUG: &str = "minwine hotplug sink";

type Seen = Arc<Mutex<Vec<Notification>>>;
type Notices = Arc<Mutex<Vec<StreamNotice>>>;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("sdl_audio: skipped (real SDL; run with --ignored)");
        return;
    }
    let owned = std::env::var_os("MINWINE_AUDIO_LOOPBACK");
    let runtime = std::env::var_os("XDG_RUNTIME_DIR");
    match (&owned, &runtime) {
        (Some(o), Some(r)) if !o.is_empty() && o == r && std::path::Path::new(o).is_dir() => {}
        _ => {
            println!(
                "sdl_audio: skipped (needs an owned PipeWire instance: MINWINE_AUDIO_LOOPBACK must name a directory \
                 equal to XDG_RUNTIME_DIR, D470)"
            );
            return;
        }
    }
    let backend = SdlBackend::new().expect("the SDL owner on the main thread");
    let (mut owner, client) = Owner::new(backend);
    let seen: Seen = Arc::default();
    let lost = Arc::new(Mutex::new(false));
    // The runtime's part, in small: the process's stream table, and the
    // audio waker applying the stream records to it (D468).
    let table: Arc<StreamTable> = Arc::default();
    let notices: Notices = Arc::default();
    let (c, s, l, t, n) = (client.clone(), seen.clone(), lost.clone(), table.clone(), notices.clone());
    client.set_audio_waker(Arc::new(move || {
        let d = c.drain_audio_notifications();
        *l.lock().unwrap() |= d.lost;
        s.lock().unwrap().extend(d.notifications);
        n.lock().unwrap().extend(t.apply_events(&c));
    }));
    let c = client.clone();
    let worker = std::thread::spawn(move || {
        // The owner must stop whatever happens, or `run` never returns.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            checks(&c, &seen);
            streams(&c, &table, &seen, &notices);
        }));
        // Every stream closes before SDL's audio quits (D469).
        table.close_all();
        c.stop();
        if let Err(p) = r {
            std::panic::resume_unwind(p);
        }
    });
    owner.run(|| {});
    worker.join().expect("the checks passed");
    assert_eq!(client.phase(), Phase::Stopped);
    assert!(!*lost.lock().unwrap(), "no notification was dropped");
    println!("sdl_audio: ok");
}

fn checks(c: &Client, seen: &Seen) {
    let start = |name: &str| {
        let command = Command::Audio(A::Start { stream_name: name.into() });
        c.submit(c.generation(), command).unwrap().wait(Duration::from_secs(10))
    };
    let done = start("minwine sdl_audio platform test").expect("SDL audio through PipeWire");
    assert!(done.pumps > 0, "answered after a pump");
    let snap = c.audio_endpoints();
    print_table("at start", &snap);
    assert!(seen.lock().unwrap().is_empty(), "the endpoints present at start queue no notification");
    let find = |snap: &Snapshot, dir: Direction, name: &str| {
        snap.endpoints
            .iter()
            .find(|e| e.direction == dir && e.name == name)
            .unwrap_or_else(|| panic!("no {dir:?} endpoint {name:?}: {snap:?}"))
            .clone()
    };
    for (dir, name) in [
        (Direction::Playback, "minwine test sink"),
        (Direction::Playback, "minwine mic feed"),
        (Direction::Recording, "minwine test mic"),
    ] {
        let e = find(&snap, dir, name);
        assert_eq!((e.state, e.occurrence), (State::Active, 0));
        assert_eq!(e.guid, endpoint_guid(dir, name, 0), "the GUID of D467's canonical name");
        assert!(e.sdl_format.channels > 0 && e.sdl_format.freq > 0, "SDL's choice of format: {e:?}");
    }
    for dir in [Direction::Playback, Direction::Recording] {
        let n = snap.endpoints.iter().filter(|e| e.direction == dir && e.default).count();
        assert_eq!(n, 1, "one {dir:?} default: {snap:?}");
    }
    let first_default = snap.endpoints.iter().find(|e| e.direction == Direction::Playback && e.default).unwrap().guid;
    assert!(snap.generation > 0);
    // Started: a second start answers at once.
    start("again").expect("a second start");

    // A sink is plugged in.
    let hot = endpoint_guid(Direction::Playback, HOTPLUG, 0);
    let create = || {
        tool(&[
            "pw-cli",
            "create-node",
            "adapter",
            "{ factory.name=support.null-audio-sink node.name=minwine-hotplug-sink \
             node.description=\"minwine hotplug sink\" media.class=Audio/Sink audio.position=[FL FR] \
             object.linger=true }",
        ])
    };
    create();
    let added = wait_for(seen, 0, |n| n.change == Change::Added(hot));
    println!("hotplug added: {added:?}");
    let snap = c.audio_endpoints();
    let e = find(&snap, Direction::Playback, HOTPLUG);
    assert_eq!((e.guid, e.state, e.default), (hot, State::Active, false));
    assert!(snap.generation >= added.last().unwrap().generation, "the snapshot is at least that generation");
    assert!(
        added.windows(2).all(|w| w[0].generation < w[1].generation),
        "each notification has its own, rising generation: {added:?}"
    );

    // It becomes the default: SDL raises no event, the pump reads the name.
    let mark = seen.lock().unwrap().len();
    let info = tool(&["pw-cli", "info", "minwine-hotplug-sink"]);
    let id = info
        .lines()
        .find_map(|l| l.trim().strip_prefix("id: "))
        .unwrap_or_else(|| panic!("no id in {info}"))
        .trim()
        .to_string();
    tool(&["wpctl", "set-default", &id]);
    let changed =
        wait_for(seen, mark, |n| n.direction == Direction::Playback && n.change == Change::DefaultChanged(Some(hot)));
    println!("default changed: {changed:?}");
    let snap = c.audio_endpoints();
    assert!(find(&snap, Direction::Playback, HOTPLUG).default);
    assert!(!snap.endpoints.iter().any(|e| e.guid == first_default && e.default), "the old default is not");

    // It goes: absent, kept, and no longer the default.
    let mark = seen.lock().unwrap().len();
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    let removed = wait_for(seen, mark, |n| n.change == Change::Removed(hot));
    let removed = wait_for_from(seen, mark, removed.len(), |n| {
        n.direction == Direction::Playback && matches!(n.change, Change::DefaultChanged(g) if g != Some(hot))
    });
    println!("hotplug removed: {removed:?}");
    let snap = c.audio_endpoints();
    print_table("after the removal", &snap);
    let e = find(&snap, Direction::Playback, HOTPLUG);
    assert_eq!((e.guid, e.state, e.default), (hot, State::Absent, false), "absent, kept");
    let count = snap.endpoints.len();

    // It comes back with a new SDL instance id: the same endpoint.
    let mark = seen.lock().unwrap().len();
    create();
    let back = wait_for(seen, mark, |n| n.change == Change::Added(hot));
    println!("hotplug back: {back:?}");
    let snap = c.audio_endpoints();
    print_table("after the return", &snap);
    let e = find(&snap, Direction::Playback, HOTPLUG);
    assert_eq!((e.guid, e.state), (hot, State::Active), "the same GUID, active again");
    assert_eq!(snap.endpoints.len(), count, "no new record");
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    let mark = seen.lock().unwrap().len();
    wait_for(seen, mark, |n| n.change == Change::Removed(hot));
}

fn f32_stereo(rate: u32) -> WaveFormat {
    WaveFormat { tag: FormatTag::Float, bits_per_sample: 32, valid_bits: 32, channels: 2, rate, channel_mask: None }
}

/// `frames` of a 1 kHz stereo tone at `rate`, F32.
fn tone(frames: u32, rate: u32) -> Vec<u8> {
    (0..frames)
        .flat_map(|i| {
            let v = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate as f32).sin() * 0.5;
            [v.to_ne_bytes(), (v * 0.5).to_ne_bytes()].concat()
        })
        .collect()
}

/// The relay in small (D469): call the wake handler every 5 ms until
/// `done`, for up to `limit`; the flushes it did.
fn relay(t: &StreamTable, id: StreamId, limit: Duration, mut done: impl FnMut() -> bool) -> (bool, u32) {
    let end = Instant::now() + limit;
    let mut flushes = 0;
    loop {
        if t.on_wake(id).expect("wake").flushed {
            flushes += 1;
        }
        if done() {
            return (true, flushes);
        }
        if Instant::now() >= end {
            return (false, flushes);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Wait up to 5 s for a stream notice after the first `from` matching
/// `found`.
fn wait_notice(notices: &Notices, from: usize, found: impl Fn(&StreamNotice) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !notices.lock().unwrap()[from..].iter().any(&found) {
        assert!(Instant::now() < end, "the awaited stream notice did not come: {:?}", notices.lock().unwrap());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Write a whole buffer (the fill is the runtime's guest copy, here a
/// plain one).
fn write(t: &StreamTable, id: StreamId, data: &[u8], frame: usize) -> Result<(), DataError<()>> {
    t.write(id, (data.len() / frame) as u32, |b: &mut [u8]| {
        b.copy_from_slice(data);
        Ok(())
    })
}

/// A stream written once and left running drains to padding 0, with
/// `consumed == written` (D473's verification), and counts an underflow
/// once dry. Answers the flushes the relay did.
fn drains(t: &StreamTable, id: StreamId, rate: u32, what: &str) -> u32 {
    let data = tone(rate / 4, rate);
    write(t, id, &data, 8).expect("write");
    let st = t.status(id).unwrap();
    assert_eq!((st.written, st.padding, st.consumed), (u64::from(rate / 4), rate / 4, 0), "{what}: queued, stopped");
    assert!(t.start(id).unwrap());
    let (ok, flushes) = relay(t, id, Duration::from_secs(3), || {
        let st = t.status(id).unwrap();
        st.padding == 0 && st.consumed == st.written && st.underflows > 0
    });
    let st = t.status(id).unwrap();
    println!("{what}: {flushes} flush(es), {st:?}");
    assert!(ok, "{what}: padding reaches 0 with consumed == written and an underflow: {st:?}");
    assert_eq!(st.state, StreamState::Running);
    assert!(st.last_callback_ns > 0 && st.query_ns >= st.last_callback_ns);
    // The position stays put once drained.
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(t.status(id).unwrap().consumed, st.written);
    flushes
}

/// The stream model on real SDL (D468, D473).
fn streams(c: &Client, t: &StreamTable, seen: &Seen, notices: &Notices) {
    let snap = c.audio_endpoints();
    let guid = |dir: Direction, name: &str| -> Guid {
        snap.endpoints.iter().find(|e| e.direction == dir && e.name == name).expect("endpoint").guid
    };
    let sink = guid(Direction::Playback, "minwine test sink");
    let mic = guid(Direction::Recording, "minwine test mic");
    let request = |direction, endpoint, format, capacity| OpenRequest { direction, endpoint, format, capacity };

    // 1. The format hint: the first stream on the sink opens it at 48000.
    let p = t.open(c, &request(Direction::Playback, Endpoint::Fixed(sink), f32_stereo(48000), 48_000)).expect("open");
    let st = t.status(p.id).unwrap();
    println!("48000 Hz stream: {p:?}, {st:?}");
    let dev = st.device_format.expect("SDL's device format");
    assert_eq!(dev.freq, 48000, "D473: the stream's spec as SDL's hint opens the device at 48000 Hz: {dev:?}");
    assert_eq!(st.device_buffer_frames, dev.sample_frames);
    assert_eq!((st.state, st.capacity, st.epoch), (StreamState::Stopped, 48_000, 0));

    // 2. Backpressure, while stopped: refused whole.
    write(t, p.id, &tone(40_000, 48000), 8).expect("write");
    let e = write(t, p.id, &tone(8_001, 48000), 8).unwrap_err();
    assert_eq!(e, DataError::Stream(StreamError::WouldOverflow { frames: 8_001, padding: 40_000, capacity: 48_000 }));
    let st = t.status(p.id).unwrap();
    assert_eq!((st.padding, st.written, st.overflows), (40_000, 40_000, 1), "nothing truncated");
    t.stop(p.id).unwrap();
    t.reset(p.id).unwrap();
    let st = t.status(p.id).unwrap();
    assert_eq!((st.epoch, st.padding, st.written), (1, 0, 0));

    // 3. Written once and left running: padding 0 (no resampling here).
    let flushes = drains(t, p.id, 48000, "48000 Hz on a 48000 Hz device");
    println!("48000 Hz: the relay flushed {flushes} time(s)");
    t.stop(p.id).unwrap();

    // 4. A 44100 Hz stream joins the device at 48000: SDL resamples and
    // keeps frames back; the relay's flush lets them play (D473).
    let q = t
        .open(c, &request(Direction::Playback, Endpoint::Fixed(sink), f32_stereo(44100), 44_100))
        .expect("open a 44100 Hz stream");
    let st = t.status(q.id).unwrap();
    println!("44100 Hz stream: {q:?}, {st:?}");
    assert_eq!(st.device_format.unwrap().freq, 48000, "it joins the open device's format");
    let flushes = drains(t, q.id, 44100, "44100 Hz on a 48000 Hz device");
    assert!(flushes >= 1, "the drained resampling stream was flushed");
    t.close(q.id).unwrap();
    assert_eq!(t.status(q.id).unwrap_err(), StreamError::BadId);
    t.close(p.id).unwrap();

    // 5. Capture from the mic, then its trimming.
    let r = t
        .open(
            c,
            &request(
                Direction::Recording,
                Endpoint::Fixed(mic),
                WaveFormat { tag: FormatTag::Pcm, bits_per_sample: 16, valid_bits: 16, ..f32_stereo(48000) },
                4800,
            ),
        )
        .expect("open the mic");
    println!("capture: {r:?}, {:?}", t.status(r.id).unwrap());
    assert!(t.write_silent(r.id, 1).is_err(), "no write on a capture stream");
    t.start(r.id).unwrap();
    let mut frames = 0u64;
    let (ok, _) = relay(t, r.id, Duration::from_secs(3), || {
        let got = t
            .read(r.id, 4800, |b: &[u8]| {
                assert_eq!(b.len() % 4, 0);
                Ok::<(), ()>(())
            })
            .unwrap();
        frames += u64::from(got.frames);
        frames >= 9600
    });
    let st = t.status(r.id).unwrap();
    println!("captured {frames} frames: {st:?}");
    assert!(ok, "frames arrive from the mic");
    assert_eq!(st.delivered, frames);
    assert!(st.captured >= frames);
    // No reads for 400 ms: more than the 100 ms capacity waits, the relay
    // trims the oldest and the next read reports a discontinuity.
    std::thread::sleep(Duration::from_millis(400));
    let w = t.on_wake(r.id).unwrap();
    let st = t.status(r.id).unwrap();
    println!("after 400 ms unread: {w:?}, {st:?}");
    assert!(w.trimmed > 0 && st.padding <= st.capacity + 2048, "trimmed to about the capacity");
    assert!(st.discontinuities >= 1);
    let got = t.read(r.id, 4800, |_: &[u8]| Ok::<(), ()>(())).unwrap();
    assert!(got.discontinuity && got.frames > 0, "the next read reports it: {got:?}");
    t.close(r.id).unwrap();

    // 6. Device loss and rerouting on a hotplugged sink. The following
    // stream opens on the default (the test sink) before the hotplugged
    // sink appears: WirePlumber may make the returning sink the default by
    // itself (it remembers the earlier choice), and the test sets it anyway.
    let hot = endpoint_guid(Direction::Playback, HOTPLUG, 0);
    let snap = c.audio_endpoints();
    assert!(snap.endpoints.iter().any(|e| e.guid == sink && e.default), "the test sink is the default: {snap:?}");
    let following =
        t.open(c, &request(Direction::Playback, Endpoint::Default, f32_stereo(48000), 48_000)).expect("following");
    write(t, following.id, &tone(24_000, 48000), 8).unwrap();
    t.start(following.id).unwrap();
    let (ok, _) = relay(t, following.id, Duration::from_secs(2), || t.status(following.id).unwrap().consumed > 0);
    assert!(ok, "the following stream plays on the test sink");
    let mark = seen.lock().unwrap().len();
    let marked = notices.lock().unwrap().len();
    tool(&[
        "pw-cli",
        "create-node",
        "adapter",
        "{ factory.name=support.null-audio-sink node.name=minwine-hotplug-sink \
         node.description=\"minwine hotplug sink\" media.class=Audio/Sink audio.position=[FL FR] \
         object.linger=true }",
    ]);
    wait_for(seen, mark, |n| n.change == Change::Added(hot));
    let fixed =
        t.open(c, &request(Direction::Playback, Endpoint::Fixed(hot), f32_stereo(48000), 48_000)).expect("fixed");
    write(t, fixed.id, &tone(24_000, 48000), 8).unwrap();
    t.start(fixed.id).unwrap();
    let (ok, _) = relay(t, fixed.id, Duration::from_secs(2), || t.status(fixed.id).unwrap().consumed > 0);
    assert!(ok, "the fixed stream plays on the hotplugged sink");
    let info = tool(&["pw-cli", "info", "minwine-hotplug-sink"]);
    let node = info.lines().find_map(|l| l.trim().strip_prefix("id: ")).expect("node id").trim().to_string();
    tool(&["wpctl", "set-default", &node]);
    wait_for(seen, mark, |n| n.change == Change::DefaultChanged(Some(hot)));
    wait_notice(notices, marked, |n| *n == StreamNotice { id: following.id, change: StreamChange::Rerouted });
    let st = t.status(following.id).unwrap();
    println!("following, rerouted to the hotplugged sink: {st:?}");
    assert_eq!((st.state, st.epoch, st.written), (StreamState::Running, 0, 24_000), "format, counters, epoch kept");
    assert!(st.reroutes >= 1);
    assert!(!notices.lock().unwrap().iter().any(|n| n.id == fixed.id), "the fixed stream is not moved");
    let mark = notices.lock().unwrap().len();
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    wait_notice(notices, mark, |n| *n == StreamNotice { id: fixed.id, change: StreamChange::Invalidated });
    let st = t.status(fixed.id).unwrap();
    println!("fixed, after its device went: {st:?}");
    assert_eq!(st.state, StreamState::Invalidated);
    assert_eq!(write(t, fixed.id, &tone(10, 48000), 8), Err(DataError::Stream(StreamError::Invalidated)));
    assert_eq!(t.start(fixed.id), Err(StreamError::Invalidated));
    // The default went with it: the following stream moves back.
    wait_notice(notices, mark, |n| *n == StreamNotice { id: following.id, change: StreamChange::Rerouted });
    println!("notices since the removal: {:?}", &notices.lock().unwrap()[mark..]);
    let st = t.status(following.id).unwrap();
    println!("following, back on the old default: {st:?}");
    assert_eq!(st.state, StreamState::Running);
    write(t, following.id, &tone(4800, 48000), 8).expect("the following stream still plays");
    let before = t.status(following.id).unwrap().consumed;
    let (ok, _) = relay(t, following.id, Duration::from_secs(2), || t.status(following.id).unwrap().consumed > before);
    assert!(ok, "its position advances on the new device");
    t.close(fixed.id).unwrap();
    t.close(following.id).unwrap();
    assert!(t.is_empty());
}

fn print_table(when: &str, snap: &Snapshot) {
    println!("table {when}: generation {}", snap.generation);
    for e in &snap.endpoints {
        println!(
            "  {:?} {} {:?} occurrence {} {:?}{} SDL's choice {:?}",
            e.direction,
            e.guid,
            e.name,
            e.occurrence,
            e.state,
            if e.default { " default" } else { "" },
            e.sdl_format
        );
    }
}

/// Wait up to 5 s for a notification after the first `from` that matches:
/// the notifications after `from` up to it.
fn wait_for(seen: &Seen, from: usize, found: impl Fn(&Notification) -> bool) -> Vec<Notification> {
    wait_for_from(seen, from, 0, found)
}

/// As [`wait_for`], matching only from `skip` notifications after `from`.
fn wait_for_from(seen: &Seen, from: usize, skip: usize, found: impl Fn(&Notification) -> bool) -> Vec<Notification> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let got: Vec<Notification> = seen.lock().unwrap()[from..].to_vec();
        if let Some(i) = got.iter().skip(skip).position(&found) {
            return got[..=skip + i].to_vec();
        }
        assert!(Instant::now() < end, "the awaited notification did not come: {got:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `pw-cli`/`wpctl` in the owned instance (the environment is inherited),
/// bounded by `timeout`.
fn tool(args: &[&str]) -> String {
    let out = Process::new("timeout").arg("10").args(args).output().expect("run timeout");
    assert!(out.status.success(), "{args:?}: {:?} {}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}
