//! A real-SDL check of the audio part and the stream handle (M9 Task 31,
//! D467, D468, D469, D470), on the process's main thread (so no libtest
//! harness). It runs only when asked (`cargo test -p sys --test sdl_audio
//! -- --ignored`) and only inside an owned PipeWire instance: it skips
//! unless `MINWINE_AUDIO_LOOPBACK` names a directory and `XDG_RUNTIME_DIR`
//! is that directory (D470), so it never reaches the user's session. The
//! instance has the null sinks `minwine test sink` and `minwine mic feed`
//! and the loopback source `minwine test mic`. Every wait is bounded.

use std::process::Command;
use std::time::{Duration, Instant};

use sys::sdl::Owner;
use sys::sdl::audio::{AudioEvent, AudioStream, DEVICE_SAMPLE_FRAMES, Direction, SampleFormat, StreamSpec, Target};

const HOTPLUG: &str = "minwine hotplug sink";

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
    let mut owner = Owner::new().expect("the SDL owner on the main thread");
    let driver = owner.start_audio("minwine sdl_audio test").expect("SDL audio through PipeWire");
    assert_eq!(driver, "pipewire");
    assert_eq!(owner.start_audio("again").unwrap(), "pipewire", "idempotent");
    let devices = owner.audio_devices();
    for d in &devices {
        println!("device: {d:?}");
    }
    println!(
        "defaults: playback {:?}, recording {:?}",
        owner.audio_default(Direction::Playback),
        owner.audio_default(Direction::Recording)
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
    owner.pump();
    let start_events = owner.drain_audio_events();
    println!("first pump: {start_events:?}");
    assert!(
        !start_events.iter().any(|e| matches!(e, AudioEvent::Added(_))),
        "the devices present at start are not reported again"
    );

    playback(&sink);
    capture(&mic);
    hotplug(&mut owner);

    // A stream left open when the subsystem stops: every call fails and its
    // drop touches nothing.
    let spec = StreamSpec { format: SampleFormat::S16, channels: 2, freq: 44100 };
    let left = AudioStream::open(Direction::Playback, Target::Device(sink.instance), spec, None).expect("open");
    owner.stop_audio();
    assert!(left.put(&[0; 4]).is_err(), "a stream outliving the subsystem fails");
    assert!(left.queued_bytes().is_err());
    drop(left);
    assert!(owner.audio_devices().is_empty());
    assert!(AudioStream::open(Direction::Playback, Target::Default, spec, None).is_err(), "no open after the stop");
    drop(owner);
    println!("sdl_audio: ok");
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

fn playback(sink: &sys::sdl::audio::AudioDevice) {
    let spec = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 };
    // A stream used from another thread than the one that opened it.
    let id = sink.instance;
    let s = std::thread::spawn(move || AudioStream::open(Direction::Playback, Target::Device(id), spec, None))
        .join()
        .unwrap()
        .expect("open a playback stream on the test sink");
    let device = s.device_format().unwrap();
    println!("playback: {s:?}, device format {device:?}");
    // The stream's spec is SDL's hint, and the sink was not open: SDL opens
    // it in the stream's format (D473).
    assert_eq!((device.freq, device.format), (48000, Some(SampleFormat::F32)), "the hint opened the device");
    // SDL's device buffer is Windows' 10 ms engine period (D939), listed and
    // opened, unless the environment sets SDL's own variable.
    if std::env::var_os("SDL_AUDIO_DEVICE_SAMPLE_FRAMES").is_none() {
        assert_eq!(sink.format.sample_frames, DEVICE_SAMPLE_FRAMES, "listed with a 10 ms buffer");
        assert_eq!(device.sample_frames, DEVICE_SAMPLE_FRAMES, "opened with a 10 ms buffer");
    }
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
    // With equal rates SDL resamples nothing and keeps nothing back. (A
    // resampling stream keeps a few frames until more data comes or it is
    // flushed, D473; the bound allows for that.)
    assert!(
        wait(Duration::from_secs(3), || s.queued_bytes().unwrap() < 8 * 64),
        "the tone drains: queued {:?}, {:?}, running {}",
        s.queued_bytes(),
        s.counters(),
        s.running()
    );
    let drained = t0.elapsed();
    let c = s.counters();
    println!("playback drained in {drained:?} to {} bytes: {c:?}", s.queued_bytes().unwrap());
    assert!(c.callbacks > 0 && c.frames >= 24_000 - 2048, "the callback counted the frames taken: {c:?}");
    assert!(c.last_callback_ns > 0);
    assert!(s.drain_wakes().unwrap() > 0, "the eventfd fired");
    // Running and empty: SDL keeps asking, and each request is an underflow.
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

    // A following stream on the default device, 5.1 with a channel map.
    let spec = StreamSpec { format: SampleFormat::S16, channels: 6, freq: 44100 };
    let f = AudioStream::open(Direction::Playback, Target::Default, spec, Some(&[1, 0, 2, 3, 4, 5])).expect("default");
    println!("default playback: {f:?} on {:?}", f.device_format().unwrap());
    assert!(f.put(&[0u8; 12 * 441]).is_ok());
    assert!(
        AudioStream::open(Direction::Playback, Target::Default, spec, Some(&[0, 1])).is_err(),
        "a map of the wrong length is refused"
    );
    assert!(
        AudioStream::open(Direction::Recording, Target::Device(sink.instance), spec, None).is_err(),
        "a playback device does not record"
    );
}

fn capture(mic: &sys::sdl::audio::AudioDevice) {
    let spec = StreamSpec { format: SampleFormat::S16, channels: 2, freq: 48000 };
    let s = AudioStream::open(Direction::Recording, Target::Device(mic.instance), spec, None).expect("open the mic");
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
    println!("captured {frames} frames: {c:?}, available {}", s.available_bytes().unwrap());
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

/// Pump until `found` matches one of the records, for up to 5 s: every
/// record seen.
fn pump_until(owner: &mut Owner, found: impl Fn(&AudioEvent) -> bool) -> Vec<AudioEvent> {
    pump_until_all(owner, &[&found])
}

/// Pump until each of `found` matched a record, for up to 5 s.
fn pump_until_all(owner: &mut Owner, found: &[&dyn Fn(&AudioEvent) -> bool]) -> Vec<AudioEvent> {
    let mut seen = Vec::new();
    let ok = wait(Duration::from_secs(5), || {
        owner.pump();
        seen.extend(owner.drain_audio_events());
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

fn hotplug(owner: &mut Owner) {
    tool(&[
        "pw-cli",
        "create-node",
        "adapter",
        "{ factory.name=support.null-audio-sink node.name=minwine-hotplug-sink node.description=\"minwine hotplug sink\" \
         media.class=Audio/Sink audio.position=[FL FR] object.linger=true }",
    ]);
    let seen = pump_until(owner, |e| matches!(e, AudioEvent::Added(d) if d.name == HOTPLUG));
    println!("hotplug added: {seen:?}");
    let Some(AudioEvent::Added(hot)) = seen.iter().find(|e| matches!(e, AudioEvent::Added(d) if d.name == HOTPLUG))
    else {
        unreachable!()
    };
    assert_eq!(hot.direction, Direction::Playback);
    assert!(owner.audio_devices().iter().any(|d| d.instance == hot.instance));
    // A fixed stream on it, and a following one on the default.
    let spec = StreamSpec { format: SampleFormat::F32, channels: 2, freq: 48000 };
    let fixed = AudioStream::open(Direction::Playback, Target::Device(hot.instance), spec, None).expect("fixed");
    let following = AudioStream::open(Direction::Playback, Target::Default, spec, None).expect("following");
    following.put(&vec![0u8; 8 * 48_000]).unwrap();
    following.resume().unwrap();
    fixed.put(&vec![0u8; 8 * 4_800]).unwrap();
    fixed.resume().unwrap();
    assert!(advances(&fixed), "the fixed stream plays on the hotplugged sink");
    assert!(advances(&following), "the following stream plays on the default");

    // The default moves to it: no SDL event, the pump's name read.
    let info = tool(&["pw-cli", "info", "minwine-hotplug-sink"]);
    let id = info
        .lines()
        .find_map(|l| l.trim().strip_prefix("id: "))
        .unwrap_or_else(|| panic!("no id in {info}"))
        .trim()
        .to_string();
    tool(&["wpctl", "set-default", &id]);
    let seen = pump_until(
        owner,
        |e| matches!(e, AudioEvent::DefaultChanged { direction: Direction::Playback, name: Some(n) } if n == HOTPLUG),
    );
    println!("default changed: {seen:?}");
    assert_eq!(owner.audio_default(Direction::Playback).as_deref(), Some(HOTPLUG));
    println!("following stream now on {:?}", following.device_format().unwrap());
    assert!(advances(&following), "the following stream plays after its migration");

    // The device goes: the physical removal, and the fixed stream's loss.
    tool(&["pw-cli", "destroy", "minwine-hotplug-sink"]);
    let removed_hot = |e: &AudioEvent| matches!(e, AudioEvent::Removed { instance, .. } if *instance == hot.instance);
    let default_moved = |e: &AudioEvent| matches!(e, AudioEvent::DefaultChanged { direction: Direction::Playback, .. });
    let seen = pump_until_all(owner, &[&removed_hot, &default_moved]);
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
    assert!(!owner.audio_devices().iter().any(|d| d.instance == hot.instance));
    assert_ne!(owner.audio_default(Direction::Playback).as_deref(), Some(HOTPLUG));
    println!("following stream after removal on {:?}, {:?}", following.device_format().unwrap(), following.counters());
    assert!(advances(&following), "the following stream plays after the default came back");
    println!("following stream: {:?}", following.counters());
    println!("fixed stream after loss: put {:?}, {:?}", fixed.put(&[0u8; 8]), fixed.counters());
    fixed.close();
    following.close();
}
