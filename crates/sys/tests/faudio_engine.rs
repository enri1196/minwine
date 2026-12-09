//! FAudio's core through minwine's platform layer, headless (M9 Task 34,
//! D550, D552): an engine, a 48 kHz stereo mastering voice and a 16-bit
//! mono 440 Hz source, run pass by pass into memory with
//! `FAudio_INTERNAL_UpdateEngine`. No audio device and no SDL audio part are
//! involved: the platform layer opens nothing.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use sys::faudio::{
    BufferRegion, Engine, EngineEvent, MasteringVoice, SendTo, Sends, SourceFormat, SourceVoice, Target, Voice,
    VoiceEvent, ffi, platform,
};

const RATE: u32 = 48_000;
const QUANTUM: usize = 480;
const TONE: f64 = 440.0;
/// The tone's amplitude in the 16-bit source: half of full scale.
const AMPLITUDE: i16 = 16_384;

/// Events recorded per test (the sinks are plain functions, keyed by the
/// opaque user value).
static EVENTS: Mutex<Option<HashMap<u64, Vec<String>>>> = Mutex::new(None);
static NEXT_USER: AtomicU64 = AtomicU64::new(1);

fn record(user: u64, what: String) {
    EVENTS.lock().unwrap().get_or_insert_with(HashMap::new).entry(user).or_default().push(what);
}

fn voice_sink(user: u64, e: VoiceEvent) {
    // The pass events are too many to keep; buffer, stream and error events
    // are what the test checks.
    if !matches!(e, VoiceEvent::PassStart { .. } | VoiceEvent::PassEnd) {
        record(user, format!("{e:?}"));
    }
}

fn engine_sink(user: u64, e: EngineEvent) {
    record(user, format!("{e:?}"));
}

fn take_events(user: u64) -> Vec<String> {
    EVENTS.lock().unwrap().get_or_insert_with(HashMap::new).remove(&user).unwrap_or_default()
}

/// `frames` of the tone as 16-bit little-endian mono PCM.
fn tone_pcm(frames: usize) -> Arc<[u8]> {
    let mut out = Vec::with_capacity(frames * 2);
    for n in 0..frames {
        let v = (f64::from(AMPLITUDE) * (2.0 * PI * TONE * n as f64 / f64::from(RATE)).sin()).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.into()
}

/// The Goertzel power of `freq` in `x` (sampled at RATE), normalized so a
/// sine of amplitude A gives about A.
fn goertzel(x: &[f32], freq: f64) -> f64 {
    let w = 2.0 * PI * freq / f64::from(RATE);
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for &v in x {
        let s = f64::from(v) + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    2.0 * power.max(0.0).sqrt() / x.len() as f64
}

/// One channel of interleaved stereo.
fn channel(out: &[f32], ch: usize) -> Vec<f32> {
    out.iter().skip(ch).step_by(2).copied().collect()
}

/// Dropped in field order: the source, then the mastering voice it sends
/// to, then the engine.
struct Rig {
    source: SourceVoice,
    master: MasteringVoice,
    engine: Engine,
    /// The voice's events' key; the engine's are under `user + ENGINE`.
    user: u64,
}

/// Offset of an engine's event key from its voice's.
const ENGINE: u64 = 1 << 40;

fn rig(engine_flags: u32) -> Rig {
    let user = NEXT_USER.fetch_add(1, Ordering::Relaxed);
    let engine = Engine::new(engine_flags, ffi::FAUDIO_DEFAULT_PROCESSOR).expect("FAudioCreate");
    engine.set_events(Some((engine_sink, user + ENGINE))).expect("RegisterForCallbacks");
    let master = engine.create_mastering_voice(2, RATE, 0).expect("CreateMasteringVoice");
    let source = engine
        .create_source_voice(
            &SourceFormat::pcm(1, RATE, 16),
            0,
            ffi::FAUDIO_DEFAULT_FREQ_RATIO,
            Some((voice_sink, user)),
        )
        .expect("CreateSourceVoice");
    Rig { source, master, engine, user }
}

/// `n` passes, concatenated, and the pass index (0-based) in which each
/// recorded voice event arrived.
fn run(r: &mut Rig, n: usize) -> (Vec<f32>, Vec<(usize, String)>) {
    let mut all = Vec::new();
    let mut events = Vec::new();
    let mut buf = vec![0.0f32; r.master.pass_len()];
    for i in 0..n {
        r.master.pass(&mut buf).expect("pass");
        all.extend_from_slice(&buf);
        events.extend(take_events(r.user).into_iter().map(|e| (i, e)));
    }
    (all, events)
}

#[test]
fn the_platform_layer_records_the_mix_format() {
    let r = rig(0);
    let f = r.master.format();
    assert_eq!((f.channels, f.rate, f.quantum), (2, RATE, QUANTUM as u32));
    assert_eq!(r.master.pass_len(), QUANTUM * 2);
    assert_eq!(r.master.channel_mask().unwrap(), ffi::SPEAKER_STEREO);
    drop(r);

    let e = Engine::new(ffi::FAUDIO_1024_QUANTUM, ffi::FAUDIO_DEFAULT_PROCESSOR).unwrap();
    let m = e.create_mastering_voice(2, RATE, 0).unwrap();
    assert_eq!(m.format().quantum, 1024);
    let m44 = {
        drop(m);
        e.create_mastering_voice(1, 44_100, 0).unwrap()
    };
    assert_eq!(
        m44.format(),
        platform::MixFormat { channels: 1, rate: 44_100, quantum: 940, flags: ffi::FAUDIO_1024_QUANTUM }
    );
    // Default channels and rate would ask the platform for a device format,
    // which this platform layer never answers (D550 item 2).
    assert!(e.create_mastering_voice(0, RATE, 0).is_err());
}

#[test]
fn a_mono_tone_plays_on_both_channels_and_its_buffer_ends_on_time() {
    let mut r = rig(0);
    // 4800 frames: exactly ten passes of 480.
    let frames = QUANTUM * 10;
    r.source
        .submit(tone_pcm(frames), ffi::FAUDIO_END_OF_STREAM, BufferRegion { context: 0x5eed, ..Default::default() })
        .unwrap();
    assert_eq!(r.source.held_buffers(), 1);
    r.source.start(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    r.engine.start().unwrap();
    let (out, events) = run(&mut r, 13);

    // The tone, analysed away from its edges: 3600 frames from pass 1, a
    // whole number of cycles of 440 Hz (33) and of the 400 and 480 Hz
    // neighbours (30 and 36), so the three bins do not leak into each other.
    let body = &out[QUANTUM * 2..QUANTUM * 2 + 3600 * 2];
    let expected = f64::from(AMPLITUDE) / 32768.0;
    for ch in 0..2 {
        let x = channel(body, ch);
        let at = goertzel(&x, TONE);
        let below = goertzel(&x, 400.0);
        let above = goertzel(&x, 480.0);
        assert!((at - expected).abs() < 0.02, "channel {ch}: 440 Hz at {at:.4}, expected {expected:.4}");
        assert!(
            below < at / 20.0 && above < at / 20.0,
            "channel {ch}: 440 Hz {at:.4}, 400 Hz {below:.4}, 480 Hz {above:.4}"
        );
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((f64::from(peak) - expected).abs() < 0.01, "channel {ch}: peak {peak}");
    }
    // FAudio's default mono to stereo matrix is 1.0 to each channel.
    assert_eq!(channel(&out, 0), channel(&out, 1));

    // The buffer starts in the first pass. Its last frame plays in the
    // tenth pass (index 9); FAudio ends a buffer when a pass asks for a
    // frame past it (`FAudio_INTERNAL_DecodeBuffers` calls `end_buffer`
    // only then), so a buffer of exactly ten quanta ends in the eleventh
    // (index 10), followed by the stream's end. Windows' timing is the
    // probe's `callbacks` family (D552).
    let at = |name: &str| events.iter().find(|(_, e)| e.starts_with(name)).map(|(i, _)| *i);
    assert_eq!(at("BufferStart"), Some(0), "{events:?}");
    assert_eq!(at("BufferEnd"), Some(10), "{events:?}");
    assert_eq!(at("StreamEnd"), Some(10), "{events:?}");
    assert!(events.iter().any(|(_, e)| e == "BufferEnd { context: 24301 }"), "{events:?}");
    let order: Vec<&str> = events.iter().map(|(_, e)| e.split(' ').next().unwrap()).collect();
    assert_eq!(order, ["BufferStart", "BufferEnd", "StreamEnd"]);
    assert_eq!(r.source.held_buffers(), 0, "the buffer is released at its end");
    // SamplesPlayed counts "since the last audio stream ended (as marked
    // with XAUDIO2_END_OF_STREAM)" (XAUDIO2_VOICE_STATE): back to 0 after
    // the stream's end. The frame count of a buffer without it is checked in
    // a_buffer_that_ends_inside_a_pass_ends_in_that_pass.
    let s = r.source.state(0);
    assert_eq!((s.buffers_queued, s.samples_played), (0, 0));

    // The tenth pass still plays; after the buffer, silence.
    assert!(goertzel(&channel(&out[QUANTUM * 2 * 9..QUANTUM * 2 * 10], 0), TONE) > 0.3);
    assert!(out[QUANTUM * 2 * 10..].iter().all(|&v| v == 0.0), "silence after the buffer");

    // The engine callbacks bracket every pass.
    let engine_events = take_events(r.user + ENGINE);
    assert_eq!(engine_events.len(), 26, "{engine_events:?}");
    assert!(engine_events.chunks(2).all(|p| p == ["PassStart", "PassEnd"]), "{engine_events:?}");
}

#[test]
fn a_buffer_that_ends_inside_a_pass_ends_in_that_pass() {
    let mut r = rig(0);
    let frames = QUANTUM * 10 + QUANTUM / 2;
    r.source.submit(tone_pcm(frames), 0, BufferRegion { context: 7, ..Default::default() }).unwrap();
    r.source.start(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    let (out, events) = run(&mut r, 12);
    let ends: Vec<usize> = events.iter().filter(|(_, e)| e.starts_with("BufferEnd")).map(|(i, _)| *i).collect();
    assert_eq!(ends, [10], "{events:?}");
    assert_eq!(r.source.state(0).samples_played, frames as u64);
    // Pass 10: the last half quantum of tone, then silence.
    let last = &out[QUANTUM * 2 * 10..QUANTUM * 2 * 11];
    assert!(last[..QUANTUM].iter().any(|&v| v.abs() > 0.1));
    assert!(last[QUANTUM..].iter().all(|&v| v == 0.0));
}

#[test]
fn engine_callbacks_bracket_each_pass() {
    let user = NEXT_USER.fetch_add(1, Ordering::Relaxed);
    let engine = Engine::new(0, ffi::FAUDIO_DEFAULT_PROCESSOR).unwrap();
    engine.set_events(Some((engine_sink, user))).unwrap();
    let mut master = engine.create_mastering_voice(2, RATE, 0).unwrap();
    let mut buf = vec![1.0f32; master.pass_len()];
    // A new engine runs (FAudio_Initialize starts it, as XAudio2Create's
    // engine is started); stopped, a pass writes nothing and calls nothing.
    engine.stop();
    master.pass(&mut buf).unwrap();
    assert!(buf.iter().all(|&v| v == 0.0));
    let ev = take_events(user);
    assert!(ev.is_empty(), "{ev:?}");
    engine.start().unwrap();
    for _ in 0..3 {
        master.pass(&mut buf).unwrap();
    }
    assert_eq!(take_events(user), ["PassStart", "PassEnd", "PassStart", "PassEnd", "PassStart", "PassEnd"]);
    engine.set_events(None).unwrap();
    master.pass(&mut buf).unwrap();
    assert!(take_events(user).is_empty());
    assert!(master.pass(&mut buf[1..]).is_err(), "a pass needs exactly one quantum");
}

#[test]
fn a_stopped_voice_and_a_stopped_engine_are_silent() {
    // The voice is never started: silence, and its buffer stays queued.
    let mut r = rig(0);
    r.source.submit(tone_pcm(QUANTUM * 4), 0, BufferRegion::default()).unwrap();
    r.engine.start().unwrap();
    let (out, events) = run(&mut r, 4);
    assert!(out.iter().all(|&v| v == 0.0));
    assert!(events.is_empty(), "{events:?}");
    let s = r.source.state(0);
    assert_eq!((s.buffers_queued, s.samples_played), (1, 0));

    // Started, then stopped after two passes: the rest is silent and the
    // buffer has not ended.
    r.source.start(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    let (out, _) = run(&mut r, 2);
    assert!(goertzel(&channel(&out, 0), TONE) > 0.4);
    r.source.stop(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    let (out, events) = run(&mut r, 3);
    assert!(out.iter().all(|&v| v == 0.0), "a stopped voice is silent");
    assert!(!events.iter().any(|(_, e)| e.starts_with("BufferEnd")), "{events:?}");
    assert_eq!(r.source.state(0).samples_played, (QUANTUM * 2) as u64);

    // The engine stopped while the voice plays: silence.
    r.source.start(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    r.engine.stop();
    let (out, _) = run(&mut r, 2);
    assert!(out.iter().all(|&v| v == 0.0), "a stopped engine is silent");

    // Flushed: the buffer ends in the next pass (FAudio defers it there).
    r.engine.start().unwrap();
    r.source.stop(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    r.source.flush().unwrap();
    assert_eq!(r.source.held_buffers(), 1);
    let (_, events) = run(&mut r, 1);
    assert!(events.iter().any(|(i, e)| *i == 0 && e.starts_with("BufferEnd")), "{events:?}");
    assert_eq!(r.source.held_buffers(), 0);
}

#[test]
fn platform_mutexes_are_recursive_and_exclude_other_threads() {
    let m = platform::FAudio_PlatformCreateMutex();
    assert!(!m.is_null());
    let addr = m as usize;
    // SAFETY: `m` is a live mutex from the platform layer; this thread locks
    // it twice (recursion) and unlocks it once.
    unsafe { platform::FAudio_PlatformLockMutex(m) };
    // SAFETY: as above, the second, recursive lock.
    unsafe { platform::FAudio_PlatformLockMutex(m) };
    // SAFETY: as above, this thread holds it.
    unsafe { platform::FAudio_PlatformUnlockMutex(m) };

    let held = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let h = held.clone();
    let t = std::thread::spawn(move || {
        let m = addr as *mut std::ffi::c_void;
        // SAFETY: the mutex outlives this thread (joined below).
        unsafe { platform::FAudio_PlatformLockMutex(m) };
        h.store(true, Ordering::SeqCst);
        tx.send(()).unwrap();
        // SAFETY: this thread holds it.
        unsafe { platform::FAudio_PlatformUnlockMutex(m) };
    });
    // Still held once by this thread: the other thread waits.
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err(), "the mutex was taken while held");
    assert!(!held.load(Ordering::SeqCst));
    // SAFETY: this thread holds it once more.
    unsafe { platform::FAudio_PlatformUnlockMutex(m) };
    rx.recv_timeout(Duration::from_secs(10)).expect("the other thread takes the released mutex");
    t.join().unwrap();
    // SAFETY: unlocked and no longer used.
    unsafe { platform::FAudio_PlatformDestroyMutex(m) };
}

#[test]
fn the_device_queries_are_refused() {
    assert_eq!(platform::FAudio_PlatformGetDeviceCount(), 0);
    assert_eq!(platform::FAudio_PlatformGetDeviceDetails(0, std::ptr::null_mut()), ffi::FAUDIO_E_INVALID_CALL);
}

#[test]
fn engines_on_several_threads_run_independently() {
    let threads: Vec<_> = (0..4)
        .map(|_| {
            std::thread::spawn(|| {
                let mut r = rig(0);
                r.source.submit(tone_pcm(QUANTUM * 3), ffi::FAUDIO_END_OF_STREAM, BufferRegion::default()).unwrap();
                r.source.start(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
                r.engine.start().unwrap();
                let (out, events) = run(&mut r, 4);
                assert!(goertzel(&channel(&out[..QUANTUM * 2 * 3], 1), TONE) > 0.4);
                assert!(events.iter().any(|(i, e)| *i == 3 && e.starts_with("BufferEnd")), "{events:?}");
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
}

unsafe extern "C" {
    /// One of the SIMD function pointers `FAudio_INTERNAL_InitSIMDFunctions`
    /// stores (FAudio_internal_simd.c); every 16-bit PCM decode calls it.
    static FAudio_INTERNAL_Convert_S16_To_F32: Option<unsafe extern "C" fn()>;
}

/// D755: engines constructed at the same moment each return with FAudio's
/// SIMD pointers set. Before D755 the choice went through SDL's CPU feature
/// cache, which concurrent first calls could leave without SSE2, and every
/// engine's first decode then jumped to NULL.
#[test]
fn engines_constructed_at_once_return_with_the_simd_pointers_set() {
    let start = Arc::new(std::sync::Barrier::new(8));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let start = start.clone();
            std::thread::spawn(move || {
                start.wait();
                let engine = Engine::new(0, ffi::FAUDIO_DEFAULT_PROCESSOR).expect("FAudioCreate");
                // SAFETY: a plain read of FAudio's pointer, which construction
                // stored before returning (D755's Once orders it before this).
                let convert = unsafe { (&raw const FAudio_INTERNAL_Convert_S16_To_F32).read() };
                assert!(convert.is_some(), "FAudio's 16-bit converter is unset after FAudioCreate");
                drop(engine);
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
}

/// Slice 3 (D551): a guest buffer is read in place only inside the claimed
/// guest range; with none claimed (a host test), every range is refused and
/// nothing is queued. A voice without sends (`Sends::None`) is made and
/// plays nothing into the mix.
#[test]
fn guest_buffers_need_the_guest_range_and_sends_can_be_none() {
    let mut r = rig(0);
    let data = tone_pcm(480);
    let region = BufferRegion { context: 9, ..BufferRegion::default() };
    assert_eq!(
        r.source.submit_guest(data.as_ptr() as u64, data.len() as u32, 0, region),
        Err(sys::faudio::Error(ffi::FAUDIO_E_INVALID_ARG))
    );
    assert_eq!(r.source.state(0).buffers_queued, 0);
    assert_eq!(r.source.held_buffers(), 0);
    let quiet = r
        .engine
        .create_source_voice_with(
            &SourceFormat::pcm(1, RATE, 16),
            0,
            ffi::FAUDIO_DEFAULT_FREQ_RATIO,
            None,
            sys::faudio::Sends::None,
        )
        .expect("a voice with no sends");
    quiet.submit(tone_pcm(4800), 0, BufferRegion::default()).unwrap();
    quiet.start(0, 0).unwrap();
    let (out, _) = run(&mut r, 5);
    assert!(out.iter().all(|&v| v == 0.0), "a voice with no sends is not mixed");
    assert!(quiet.state(0).samples_played > 0, "but it is processed");
    drop(quiet);
}

/// A mono source through a stereo submix (D558): the source's matrix puts
/// it on the right only, the submix's volume halves it; operation sets wait
/// for their commit; the submix outlives the caller's handle while the
/// source sends to it; FAudio is never given a filter type above 3.
#[test]
fn a_submix_route_with_a_matrix_volume_and_operation_sets() {
    let mut r = rig(0);
    let sub = Arc::new(r.engine.create_submix_voice(2, RATE, 0, 0, Sends::Default).expect("CreateSubmixVoice"));
    let to_sub = Target::Submix(sub.clone());
    let source = r
        .engine
        .create_source_voice_with(
            &SourceFormat::pcm(1, RATE, 16),
            ffi::FAUDIO_VOICE_USEFILTER,
            ffi::FAUDIO_DEFAULT_FREQ_RATIO,
            None,
            Sends::List(vec![SendTo { target: to_sub.clone(), flags: 0 }]),
        )
        .expect("a source sending to the submix");
    assert_eq!(source.output_matrix(&to_sub).unwrap(), vec![1.0, 1.0], "FAudio's default mono to stereo");
    source.set_output_matrix(&to_sub, &[0.0, 1.0], 0).unwrap();
    assert_eq!(source.output_matrix(&to_sub).unwrap(), vec![0.0, 1.0]);
    assert!(source.set_output_matrix(&to_sub, &[1.0], 0).is_err(), "wrong size");
    let master = Target::Master(r.master.control());
    assert!(source.set_output_matrix(&master, &[1.0, 1.0], 0).is_err(), "not a send");
    sub.set_volume(0.5, 7).unwrap();
    assert_eq!(sub.volume(), 1.0, "deferred until its commit");
    r.engine.commit(7).unwrap();
    let bad = ffi::FAudioFilterParameters { Type: 4, Frequency: 0.5, OneOverQ: 1.0 };
    assert!(source.set_filter(bad, 0).is_err(), "a one-pole type never reaches FAudio");
    drop(to_sub);
    let weak = Arc::downgrade(&sub);
    drop(sub);
    assert!(weak.upgrade().is_some(), "the source keeps its target");
    source.submit(tone_pcm(4800), 0, BufferRegion::default()).unwrap();
    source.start(0, 0).unwrap();
    // The rig's own source is not started: only the routed tone plays.
    let (out, _) = run(&mut r, 6);
    let (left, right) = (channel(&out, 0), channel(&out, 1));
    let tail = &right[QUANTUM..];
    assert!(left.iter().all(|&v| v == 0.0), "the matrix keeps the left channel silent");
    let a = goertzel(tail, TONE);
    assert!((a - 0.25).abs() < 0.01, "half of the half-scale tone on the right: {a}");
    source.set_output_voices(Sends::None).unwrap();
    assert!(weak.upgrade().is_none(), "the submix goes with its last sender");
    drop(source);
}

/// D560: a mono tone through a source voice whose chain is a dry reverb
/// (WetDryMix 0) and a volume meter: the meter reads the tone's peak and
/// RMS, the output keeps the tone, and the voice's volume (applied after
/// the chain) does not change what the meter reads.
#[test]
fn a_reverb_and_a_volume_meter_in_a_source_chain() {
    use sys::faudio::{ChainEntry, Fapo, FapoKind};
    let user = NEXT_USER.fetch_add(1, Ordering::Relaxed);
    let engine = Engine::new(0, ffi::FAUDIO_DEFAULT_PROCESSOR).unwrap();
    let mut master = engine.create_mastering_voice(2, RATE, 0).unwrap();
    let reverb = Fapo::reverb9().unwrap();
    let meter = Fapo::volume_meter().unwrap();
    assert_eq!(meter.kind(), FapoKind::VolumeMeter);
    assert_eq!(reverb.kind().param_size(), 53, "FAudio's 2.9 block lacks DisableLateField");
    let chain = [
        ChainEntry { effect: reverb.clone(), enabled: true, output_channels: 1 },
        ChainEntry { effect: meter.clone(), enabled: true, output_channels: 1 },
    ];
    let source = engine
        .create_source_voice_chained(
            &SourceFormat::pcm(1, RATE, 16),
            0,
            ffi::FAUDIO_DEFAULT_FREQ_RATIO,
            Some((voice_sink, user)),
            Sends::Default,
            &chain,
        )
        .unwrap();
    assert_eq!(source.effects().len(), 2);
    assert_eq!(source.effect_state(1), Some(true));
    assert_eq!(source.effect_state(2), None, "past the chain");
    assert!(source.enable_effect(2, true, 0).is_err());
    let mut p = reverb.parameters();
    p[0..4].copy_from_slice(&0f32.to_le_bytes()); // WetDryMix: fully dry
    source.set_effect_parameters(0, &p, ffi::FAUDIO_COMMIT_NOW).unwrap();
    assert!(source.set_effect_parameters(0, &p[..52], 0).is_err(), "a wrong size");
    assert!(source.set_effect_parameters(1, &[0; 20], 0).is_err(), "the meter");
    source.submit(tone_pcm(QUANTUM * 20), ffi::FAUDIO_END_OF_STREAM, BufferRegion::default()).unwrap();
    source.start(0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    engine.start().unwrap();
    let mut buf = vec![0.0f32; master.pass_len()];
    let mut out = Vec::new();
    for _ in 0..10 {
        master.pass(&mut buf).unwrap();
        out.extend_from_slice(&buf);
    }
    let expected = f64::from(AMPLITUDE) / 32768.0;
    let (peak, rms) = meter.meter_levels(1).unwrap();
    assert!((f64::from(peak[0]) - expected).abs() < 0.01, "peak {peak:?}");
    assert!((f64::from(rms[0]) - expected / 2f64.sqrt()).abs() < 0.01, "rms {rms:?}");
    let body = channel(&out[QUANTUM * 2 * 2..QUANTUM * 2 * 9], 0);
    let at = goertzel(&body, TONE);
    assert!((at - expected).abs() < 0.03, "the dry reverb keeps the tone: {at:.4}");
    // Volume 0 silences the output, not what the meter reads.
    source.set_volume(0.0, ffi::FAUDIO_COMMIT_NOW).unwrap();
    master.pass(&mut buf).unwrap();
    master.pass(&mut buf).unwrap();
    assert!(buf.iter().all(|&v| v == 0.0), "silent");
    let (peak, _) = meter.meter_levels(1).unwrap();
    assert!((f64::from(peak[0]) - expected).abs() < 0.01, "peak at volume 0: {peak:?}");
    // Disabled, the meter no longer updates... and the chain goes.
    source.enable_effect(1, false, ffi::FAUDIO_COMMIT_NOW).unwrap();
    assert_eq!(source.effect_state(1), Some(false));
    source.set_effect_chain(&[]).unwrap();
    assert!(source.effects().is_empty());
    assert!(meter.meter_levels(65).is_none());
    assert!(reverb.meter_levels(1).is_none());
    drop(source);
    drop(master);
}

/// D560 item 6: F3DAudio's handle is r1's bytes, and r1's first reference
/// calculation (stereo, mono emitter at (1, 0, 1) approaching at 10 m/s):
/// every scalar output is Windows', the matrix and delays are F3DAudio's
/// (recorded differences: another panning law, DELAY unimplemented).
#[test]
fn f3daudio_matches_r1() {
    use sys::faudio::{X3dInput, x3d_calculate, x3d_initialize};
    let h = x3d_initialize(0x3, 343.5);
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "0300000002000000ffffffff00c0ab43ffbfab43", "r1 x3d-init-stereo");
    let h51 = x3d_initialize(0x3F, 343.5);
    assert_eq!(&h51[4..12], &[6, 0, 0, 0, 3, 0, 0, 0], "r1 x3d-init-51");
    let f = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    // Listener: front +z, top +y, at the origin; no cone.
    let mut listener = f(&[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    listener.extend_from_slice(&0u64.to_le_bytes());
    let mut emitter = 0u64.to_le_bytes().to_vec();
    emitter.extend(f(&[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, -10.0, 0.0, 0.0]));
    emitter.extend_from_slice(&1u32.to_le_bytes());
    emitter.extend(f(&[0.0]));
    emitter.extend_from_slice(&[0u8; 48]);
    emitter.extend(f(&[1.0, 1.0]));
    assert_eq!(emitter.len(), 128);
    let mut input = X3dInput {
        handle: h,
        listener,
        emitter,
        flags: 0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x20 | 0x40,
        src_channels: 1,
        dst_channels: 2,
        matrix: vec![0.0; 2],
        delays: Some(vec![0.0; 2]),
        ..X3dInput::default()
    };
    let out = x3d_calculate(&mut input).unwrap();
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    // r1 x3d-calc-1-out: m=0.207107,0.500000 doppler=1.021018 lpfd=0.75
    // lpfr=0.75 rev=0 angle=2.356194 dist=1.414214 ev=7.071068 lv=0
    // delay=0.707107,0. F3DAudio's matrix: 0.176777, 0.530330 (the same
    // sum); its delays: 0.
    assert!(near(out.matrix[0], 0.176777) && near(out.matrix[1], 0.530330), "{out:?}");
    // r1's printed values (2.356194 is 3π/4, 1.414214 √2, 7.071068 5√2).
    let want = [
        0.75,
        0.75,
        0.0,
        1.021018,
        3.0 * std::f32::consts::FRAC_PI_4,
        std::f32::consts::SQRT_2,
        5.0 * std::f32::consts::SQRT_2,
        0.0,
    ];
    assert!(out.values.iter().zip(want).all(|(&a, b)| near(a, b)), "{out:?}");
    let d = out.delays.unwrap();
    assert_eq!(d, [0.0, 0.0], "F3DAudio leaves DELAY unimplemented");
}
