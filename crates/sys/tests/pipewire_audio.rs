//! A real-PipeWire check of the audio part and the stream handle (D467,
//! D468, D469, D470, D1600), without a libtest harness. It runs only when asked (`cargo test -p sys --test pipewire_audio
//! -- --ignored`) and only inside an owned PipeWire instance: it skips
//! unless `MINWINE_AUDIO_LOOPBACK` names a directory and `XDG_RUNTIME_DIR`
//! is that directory (D470), so it never reaches the user's session. The
//! instance has the null sinks `minwine test sink` and `minwine mic feed`
//! and the loopback source `minwine test mic`. Every wait is bounded.

use std::process::Command;
use std::time::{Duration, Instant};

use sys::audio::{
    Audio, AudioDevice, AudioEvent, AudioStream, Direction, Position, SampleFormat, StreamSpec, Target, period_frames,
};

const STEREO: [Position; 2] = [Position::FrontLeft, Position::FrontRight];

const HOTPLUG: &str = "minwine hotplug sink";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if !args.iter().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!("pipewire_audio: skipped (real PipeWire; run with --ignored)");
        return;
    }
    let owned = std::env::var_os("MINWINE_AUDIO_LOOPBACK");
    let runtime = std::env::var_os("XDG_RUNTIME_DIR");
    match (&owned, &runtime) {
        (Some(o), Some(r)) if !o.is_empty() && o == r && std::path::Path::new(o).is_dir() => {}
        _ => {
            println!(
                "pipewire_audio: skipped (needs an owned PipeWire instance: MINWINE_AUDIO_LOOPBACK must name a directory \
                 equal to XDG_RUNTIME_DIR, D470)"
            );
            return;
        }
    }
    println!("probe: {}", sys::audio::probe().expect("the doctor's probe"));
    let audio = Audio::start("minwine pipewire_audio test", None).expect("audio through PipeWire");
    assert!(Audio::start("again", None).is_err(), "one part at a time");
    let devices = audio.devices();
    for d in &devices {
        println!("device: {d:?}");
    }
    println!(
        "defaults: playback {:?}, recording {:?}",
        audio.default_name(Direction::Playback),
        audio.default_name(Direction::Recording)
    );
    let find = |dir: Direction, name: &str| {
        devices
            .iter()
            .find(|d| d.direction == dir && d.name == name)
            .unwrap_or_else(|| panic!("no {dir:?} device {name:?}: {devices:?}"))
            .clone()
    };
    let sink = find(Direction::Playback, "minwine test sink");
    let mic = find(Direction::Recording, "minwine test mic");
    find(Direction::Playback, "minwine mic feed");
    assert!(
        devices.windows(2).all(|w| w[0].direction != w[1].direction || w[0].instance < w[1].instance),
        "instance-id order"
    );
    let start_events = audio.drain_events();
    println!("after the start: {start_events:?}");
    assert!(
        !start_events.iter().any(|e| matches!(e, AudioEvent::Added(_))),
        "the devices present at start are not reported again"
    );

    playback(&sink);
    capture(&mic);
    clock_change(&sink);
    hotplug(&audio);

    // A stream left open when the part stops: every call fails and its
    // drop touches nothing.
    let spec = StreamSpec { format: SampleFormat::S16, channels: 2, freq: 44100 };
    let left = AudioStream::open(Direction::Playback, Target::Device(sink.instance), spec, &STEREO).expect("open");
    drop(audio);
    assert!(left.put(&[0; 4]).is_err(), "a stream outliving the part fails");
    assert!(left.queued_bytes().is_err());
    drop(left);
    assert!(AudioStream::open(Direction::Playback, Target::Default, spec, &STEREO).is_err(), "no open after the stop");
    let again = Audio::start("minwine pipewire_audio test", None).expect("a new part");
    assert_eq!(again.devices().len(), devices.len(), "it lists the same devices");
    drop(again);
    println!("pipewire_audio: ok");
}

/// Wait up to `limit` for `done`, checking every 5 ms.
fn wait(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

fn playback(sink: &AudioDevice) {
    let spec = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 };
    // A stream used from another thread than the one that opened it.
    let id = sink.instance;
    let t0 = Instant::now();
    let s = std::thread::spawn(move || AudioStream::open(Direction::Playback, Target::Device(id), spec, &STEREO))
        .join()
        .unwrap()
        .expect("open a playback stream on the test sink");
    let device = s.device_format().unwrap();
    println!("playback, opened in {:?}: {s:?}, device format {device:?}", t0.elapsed());
    assert_eq!(device.freq, 48000);
    // The period is Windows' 10 ms engine period (D939).
    assert_eq!(sink.format.sample_frames, 480, "listed with a 10 ms period");
    assert_eq!(device.sample_frames, 480, "opened with a 10 ms period");
    assert!(!s.running(), "opened paused");
    let half_second: Vec<u8> = (0..24_000)
        .flat_map(|i| {
            let v = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin() * 0.5;
            [v.to_ne_bytes(), (v * 0.5).to_ne_bytes()].concat()
        })
        .collect();
    s.put(&half_second).expect("put");
    assert_eq!(s.queued_bytes().unwrap(), half_second.len());
    assert!(s.put(&half_second[..5]).is_err(), "a partial frame is refused");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(s.counters().callbacks, 0, "no callback while paused");
    let t0 = Instant::now();
    s.resume().expect("resume");
    assert!(
        wait(Duration::from_secs(3), || s.queued_bytes().unwrap() == 0),
        "the tone drains: queued {:?}, {:?}, running {}",
        s.queued_bytes(),
        s.counters(),
        s.running()
    );
    let drained = t0.elapsed();
    let c = s.counters();
    println!("playback drained in {drained:?}: {c:?}");
    assert!((400..700).contains(&drained.as_millis()), "half a second of tone took {drained:?}");
    assert!(c.callbacks > 0 && c.frames == 24_000, "the callback counted the frames taken: {c:?}");
    assert!(c.last_callback_ns > 0);
    assert!(s.drain_wakes().unwrap() > 0, "the eventfd fired");
    // Running and empty: each callback is an underflow.
    assert!(wait(Duration::from_secs(2), || s.counters().underflows >= 3), "underflows counted: {:?}", s.counters());
    let c = s.counters();
    println!("playback starved: {c:?}");
    assert!(c.silent_frames > 0);
    s.pause().expect("pause");
    std::thread::sleep(Duration::from_millis(50));
    let paused = s.counters().callbacks;
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(s.counters().callbacks, paused, "no callback after the pause");
    s.set_gain(0.5).expect("gain");
    s.put(&half_second[..8 * 480]).unwrap();
    s.clear().expect("clear");
    assert_eq!(s.queued_bytes().unwrap(), 0);
    let before = s.counters().underflows;
    s.resume().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(s.counters().underflows, before, "a cleared stream counts no underflow until written");
    s.close();

    // It idles once paused; a resume plays again.
    let s = AudioStream::open(Direction::Playback, Target::Device(id), spec, &STEREO).expect("open again");
    std::thread::sleep(Duration::from_millis(1500));
    s.resume().unwrap();
    assert!(advances(&s), "a stream resumes after its node stopped");
    s.close();

    // A following stream on the default device, 5.1 in another order.
    let spec = StreamSpec { format: SampleFormat::S16, channels: 6, freq: 44100 };
    use Position::*;
    let around = [FrontRight, FrontLeft, FrontCenter, LowFrequency, SideLeft, SideRight];
    let f = AudioStream::open(Direction::Playback, Target::Default, spec, &around).expect("default");
    println!("default playback: {f:?} on {:?}", f.device_format().unwrap());
    assert!(f.put(&[0u8; 12 * 441]).is_ok());
    assert!(AudioStream::open(Direction::Playback, Target::Default, spec, &STEREO).is_err(), "a position per channel");
    assert!(
        AudioStream::open(Direction::Recording, Target::Device(sink.instance), spec, &around).is_err(),
        "a playback device does not record"
    );
}

fn capture(mic: &AudioDevice) {
    let spec = StreamSpec { format: SampleFormat::S16, channels: 2, freq: 48000 };
    let s = AudioStream::open(Direction::Recording, Target::Device(mic.instance), spec, &STEREO).expect("open the mic");
    println!("capture: {s:?}, device format {:?}", s.device_format().unwrap());
    assert!(s.put(&[0; 4]).is_err(), "no put on a capture stream");
    s.resume().unwrap();
    let mut buf = vec![0u8; 4 * 4800];
    let mut frames = 0;
    let got = wait(Duration::from_secs(3), || {
        let n = s.get(&mut buf).expect("get");
        assert_eq!(n % 4, 0, "whole frames");
        frames += n / 4;
        frames >= 9600
    });
    let c = s.counters();
    println!("captured {frames} frames: {c:?}, queued {}", s.queued_bytes().unwrap());
    assert!(got, "frames arrive from the mic");
    assert!(c.callbacks > 0 && c.frames >= frames as u64, "the put-callback counted them: {c:?}");
    assert_eq!(c.underflows, 0);
    assert!(s.drain_wakes().unwrap() > 0, "the eventfd fired");
    s.pause().unwrap();
    s.clear().unwrap();
    s.close();
}

/// `pw-cli`/`wpctl` in the owned instance (the environment is inherited),
/// bounded by `timeout`.
fn tool(args: &[&str]) -> String {
    let out = Command::new("timeout").arg("10").args(args).output().expect("run timeout");
    assert!(out.status.success(), "{args:?}: {:?} {}", out.status, String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Wait until `found` matches one of the records, for up to 5 s: every
/// record seen.
fn seen_until(audio: &Audio, found: impl Fn(&AudioEvent) -> bool) -> Vec<AudioEvent> {
    seen_until_all(audio, &[&found])
}

/// Wait until each of `found` matched a record, for up to 5 s.
fn seen_until_all(audio: &Audio, found: &[&dyn Fn(&AudioEvent) -> bool]) -> Vec<AudioEvent> {
    let mut seen = Vec::new();
    let ok = wait(Duration::from_secs(5), || {
        seen.extend(audio.drain_events());
        found.iter().all(|f| seen.iter().any(f))
    });
    assert!(ok, "the awaited record did not come: {seen:?}");
    seen
}

/// Does the stream's callback run again within 2 s (with data queued)?
fn advances(s: &AudioStream) -> bool {
    s.put(&vec![0u8; 8 * 4_800]).unwrap();
    let from = s.counters().callbacks;
    wait(Duration::from_secs(2), || s.counters().callbacks >= from + 2)
}

/// Another program changes the graph's cycle: the callbacks still move one
/// 10 ms period at a time, at the stream's rate (D939, D1600).
fn clock_change(sink: &AudioDevice) {
    let spec = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 44100 };
    let s = AudioStream::open(Direction::Playback, Target::Device(sink.instance), spec, &STEREO).expect("open");
    for quantum in ["1024", "2048", "256", "0"] {
        tool(&["pw-metadata", "-n", "settings", "0", "clock.force-quantum", quantum]);
        std::thread::sleep(Duration::from_millis(200));
        s.clear().unwrap();
        s.put(&vec![0u8; 8 * 44_100]).unwrap();
        let before = s.counters();
        s.resume().unwrap();
        let t0 = Instant::now();
        let mut steps = Vec::new();
        let (mut last, mut at) = (before.callbacks, t0);
        while t0.elapsed() < Duration::from_millis(800) {
            let now = s.counters().callbacks;
            if now != last {
                steps.push((now - last, at.elapsed().as_secs_f32() * 1000.0));
                (last, at) = (now, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        s.pause().unwrap();
        let c = s.counters();
        let (calls, frames) = (c.callbacks - before.callbacks, c.frames - before.frames);
        let longest = steps.iter().skip(2).map(|s| s.1).fold(0.0, f32::max);
        let most = steps.iter().skip(2).map(|s| s.0).max().unwrap_or(0);
        println!(
            "cycle {quantum}: {calls} callbacks, {frames} frames in 800 ms; at most {most} at once, {longest:.1} ms apart"
        );
        assert_eq!(c.underflows, before.underflows, "no underflow with data queued");
        assert_eq!(frames, calls * u64::from(period_frames(44100)), "a period each");
        assert!((60..=90).contains(&calls), "about one callback in 10 ms: {calls}");
    }
}

fn hotplug(audio: &Audio) {
    tool(&[
        "pw-cli",
        "create-node",
        "adapter",
        "{ factory.name=support.null-audio-sink node.name=minwine-hotplug-sink node.description=\"minwine hotplug sink\" \
         media.class=Audio/Sink audio.position=[FL FR] object.linger=true }",
    ]);
    let seen = seen_until(audio, |e| matches!(e, AudioEvent::Added(d) if d.name == HOTPLUG));
    println!("hotplug added: {seen:?}");
    let Some(AudioEvent::Added(hot)) = seen.iter().find(|e| matches!(e, AudioEvent::Added(d) if d.name == HOTPLUG))
    else {
        unreachable!()
    };
    assert_eq!(hot.direction, Direction::Playback);
    assert!(audio.devices().iter().any(|d| d.instance == hot.instance));
    // A fixed stream on it, and a following one on the default.
    let spec = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 };
    let fixed = AudioStream::open(Direction::Playback, Target::Device(hot.instance), spec, &STEREO).expect("fixed");
    let following = AudioStream::open(Direction::Playback, Target::Default, spec, &STEREO).expect("following");
    following.put(&vec![0u8; 8 * 48_000]).unwrap();
    following.resume().unwrap();
    fixed.put(&vec![0u8; 8 * 4_800]).unwrap();
    fixed.resume().unwrap();
    assert!(advances(&fixed), "the fixed stream plays on the hotplugged sink");
    assert!(advances(&following), "the following stream plays on the default");

    // The default moves to it.
    let info = tool(&["pw-cli", "info", "minwine-hotplug-sink"]);
    let id = info
        .lines()
        .find_map(|l| l.trim().strip_prefix("id: "))
        .unwrap_or_else(|| panic!("no id in {info}"))
        .trim()
        .to_string();
    tool(&["wpctl", "set-default", &id]);
    let seen = seen_until(
        audio,
        |e| matches!(e, AudioEvent::DefaultChanged { direction: Direction::Playback, name: Some(n) } if n == HOTPLUG),
    );
    println!("default changed: {seen:?}");
    assert_eq!(audio.default_name(Direction::Playback).as_deref(), Some(HOTPLUG));
    println!("following stream now on {:?}", following.device_format().unwrap());
    assert!(advances(&following), "the following stream plays after its migration");

    // The device goes: the physical removal, and the fixed stream's loss.
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    let removed_hot = |e: &AudioEvent| matches!(e, AudioEvent::Removed { instance, .. } if *instance == hot.instance);
    let default_moved = |e: &AudioEvent| matches!(e, AudioEvent::DefaultChanged { direction: Direction::Playback, .. });
    let seen = seen_until_all(audio, &[&removed_hot, &default_moved]);
    println!("hotplug removed: {seen:?}");
    let lost = seen.iter().position(|e| matches!(e, AudioEvent::StreamDeviceLost { key, .. } if *key == fixed.key()));
    let removed =
        seen.iter().position(|e| matches!(e, AudioEvent::Removed { instance, .. } if *instance == hot.instance));
    assert!(lost.is_some(), "the fixed stream's device is lost: {seen:?}");
    assert!(
        !seen.iter().any(|e| matches!(e, AudioEvent::StreamDeviceLost { key, .. } if *key == following.key())),
        "the following stream is migrated, not lost"
    );
    println!("order: stream lost at {lost:?}, device removed at {removed:?}");
    assert!(lost < removed, "the stream first");
    assert!(!audio.devices().iter().any(|d| d.instance == hot.instance));
    assert_ne!(audio.default_name(Direction::Playback).as_deref(), Some(HOTPLUG));
    println!("following stream after removal on {:?}, {:?}", following.device_format().unwrap(), following.counters());
    assert!(advances(&following), "the following stream plays after the default came back");
    println!("following stream: {:?}", following.counters());
    println!("fixed stream after loss: put {:?}, {:?}", fixed.put(&[0u8; 8]), fixed.counters());
    fixed.close();
    following.close();
}
