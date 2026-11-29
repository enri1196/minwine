//! Tones for the `audio-loopback` profile (M9 Task 31, D470, D476): the
//! expected and injected tones a case declares, the signals the harness
//! generates, and the analysis of a recorded capture. Everything here is
//! pure: 32-bit float stereo at [`RATE`], interleaved left, right.
//!
//! Per channel (per tone, when a channel has several apart in time, D559),
//! the analysis checks the tone's start window, duration
//! (within [`DURATION_TOLERANCE`]), frequency (Goertzel, within 0.5 %),
//! peak (within 0.25 dB), that it is not the other channel's tone, the
//! silence around it and that it has no gaps. It returns relations only
//! (`left 1000 Hz: ok`), as D241 asks.
//!
//! The physical variant (`physical-audio`, D529) judges a recording of an
//! analog path: a noise floor from the lead-in, crosstalk and purity
//! bounds, and levels relative to a reference's per-channel gain in place
//! of the absolute peak, with a levels verdict (clipped, distorted, too
//! loud, too weak).

use std::f64::consts::PI;

/// The capture and generation rate.
pub const RATE: u32 = 48000;
/// One SDL device buffer: 1024 frames at 44100 Hz, the lowest device rate
/// SDL reported in slice 1, as frames at [`RATE`] (rounded up; D476).
pub const DURATION_TOLERANCE: usize = 1115;
/// A sample below this is silence (-60 dBFS).
pub const SILENCE: f32 = 0.001;
/// Frequency limit, as a fraction.
pub const FREQUENCY_LIMIT: f64 = 0.005;
/// Peak limit, in dB.
pub const PEAK_LIMIT_DB: f64 = 0.25;
/// Kept clear of the silence check at each edge of a tone.
const SILENCE_GUARD_MS: usize = 5;
/// The peak is measured this far inside each edge (resampler ringing).
const PEAK_INSET_MS: usize = 10;
/// The longest part of a tone the frequency is measured on.
const FREQUENCY_SPAN_MS: usize = 500;

/// A stereo channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Channel {
    Left,
    Right,
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// A tone on one channel: expected (`audio-tone`, with a start window) or
/// injected (`audio-inject`, where `start_min_ms == start_max_ms` is its
/// offset).
#[derive(Clone, Debug, PartialEq)]
pub struct Tone {
    pub channel: Channel,
    pub hz: u32,
    /// Linear peak, in (0, 1].
    pub peak: f64,
    pub duration_ms: u32,
    pub start_min_ms: u32,
    pub start_max_ms: u32,
}

impl Tone {
    /// `left 1000 Hz`.
    pub fn label(&self) -> String {
        format!("{} {} Hz", self.channel.name(), self.hz)
    }
}

/// One `audio-hotplug` action (D491): add or remove `minwine hotplug sink`
/// at a time on the case clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotplug {
    pub add: bool,
    pub at_ms: u32,
}

/// One `audio-default` action (D495): make `minwine test sink` (`hotplug`
/// false) or `minwine hotplug sink` the default sink at a time on the case
/// clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultSink {
    pub hotplug: bool,
    pub at_ms: u32,
}

/// What a case declares about audio (D476 item 3, D491, D495).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioCase {
    /// How long the recorder runs from the case clock, before the margin.
    pub record_ms: Option<u32>,
    /// The tones expected in the sink's monitor; several on one channel when
    /// their windows are apart.
    pub expect: Vec<Tone>,
    /// The tones played into the microphone feed, at most one per channel.
    pub inject: Vec<Tone>,
    /// The hotplug actions, in time order (D491).
    pub hotplug: Vec<Hotplug>,
    /// The default-sink actions, in time order (D495).
    pub default: Vec<DefaultSink>,
}

impl AudioCase {
    pub fn is_empty(&self) -> bool {
        self.record_ms.is_none()
            && self.expect.is_empty()
            && self.inject.is_empty()
            && self.hotplug.is_empty()
            && self.default.is_empty()
    }
}

fn ms_frames(ms: u32) -> usize {
    (u64::from(ms) * u64::from(RATE) / 1000) as usize
}

/// The interleaved samples of `tones`, with `lead_ms` of silence before the
/// earliest start and `tail_ms` after the latest end. A tone starts at
/// `start_min_ms` (relative to the earliest), at phase 0.
pub fn generate(tones: &[Tone], tail_ms: u32) -> Vec<f32> {
    let first = tones.iter().map(|t| t.start_min_ms).min().unwrap_or(0);
    let end = tones.iter().map(|t| t.start_min_ms - first + t.duration_ms).max().unwrap_or(0);
    let frames = ms_frames(end + tail_ms);
    let mut out = vec![0f32; frames * 2];
    for t in tones {
        let at = ms_frames(t.start_min_ms - first);
        let w = 2.0 * PI * f64::from(t.hz) / f64::from(RATE);
        for i in 0..ms_frames(t.duration_ms) {
            out[(at + i) * 2 + t.channel.index()] = (t.peak * (w * i as f64).sin()) as f32;
        }
    }
    out
}

/// Interleaved samples as little-endian bytes (`pw-cat --format f32`).
pub fn to_bytes(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// Little-endian bytes as interleaved samples; a trailing partial frame is
/// dropped (a recorder stopped mid-write).
pub fn from_bytes(bytes: &[u8]) -> Vec<f32> {
    let whole = bytes.len() / 8 * 8;
    bytes[..whole].chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// One channel of an interleaved capture.
pub fn channel(samples: &[f32], c: Channel) -> Vec<f32> {
    samples.iter().skip(c.index()).step_by(2).copied().collect()
}

/// Goertzel power of `x` at `hz`.
pub fn goertzel(x: &[f32], hz: f64) -> f64 {
    let w = 2.0 * PI * hz / f64::from(RATE);
    let coeff = 2.0 * w.cos();
    let (mut s1, mut s2) = (0f64, 0f64);
    for &v in x {
        let s0 = f64::from(v) + coeff * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    s1 * s1 + s2 * s2 - coeff * s1 * s2
}

/// The frequency of the tone in `x`: the rising zero crossings give an
/// estimate, which a Goertzel scan of ±1 % in twentieth-of-a-bin steps
/// refines. `None` when `x` has fewer than two rising crossings.
pub fn frequency(x: &[f32]) -> Option<f64> {
    let mut crossings = Vec::new();
    for i in 1..x.len() {
        let (a, b) = (x[i - 1], x[i]);
        if a < 0.0 && b >= 0.0 {
            crossings.push((i - 1) as f64 + f64::from(-a) / f64::from(b - a));
        }
    }
    let (first, last) = (*crossings.first()?, *crossings.last()?);
    if crossings.len() < 2 || last <= first {
        return None;
    }
    let estimate = (crossings.len() - 1) as f64 * f64::from(RATE) / (last - first);
    let step = f64::from(RATE) / x.len() as f64 / 20.0;
    let (lo, hi) = (estimate * 0.99, estimate * 1.01);
    let mut best = (estimate, goertzel(x, estimate));
    let mut f = lo;
    while f <= hi {
        let p = goertzel(x, f);
        if p > best.1 {
            best = (f, p);
        }
        f += step;
    }
    Some(best.0)
}

/// The span of a tone in `x`: from the first sample at or above a tenth of
/// `peak` in the first active window to the last such sample in the last
/// active window, as inclusive indices. A window (1 ms or one period,
/// whichever is longer) is active when its RMS reaches a quarter of the
/// tone's.
pub fn segment(x: &[f32], hz: u32, peak: f64) -> Option<(usize, usize)> {
    let window = (RATE as usize / 1000).max((f64::from(RATE) / f64::from(hz)).ceil() as usize);
    let active_rms = 0.25 * peak / 2f64.sqrt();
    let active: Vec<usize> = x
        .chunks(window)
        .enumerate()
        .filter(|(_, w)| {
            let rms = (w.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / w.len() as f64).sqrt();
            rms >= active_rms
        })
        .map(|(i, _)| i)
        .collect();
    let (first, last) = (*active.first()?, *active.last()?);
    let level = (0.1 * peak) as f32;
    let start = (first * window..((first + 1) * window).min(x.len())).find(|&i| x[i].abs() >= level)?;
    let end = (last * window..((last + 1) * window).min(x.len())).rev().find(|&i| x[i].abs() >= level)?;
    Some((start, end))
}

fn ms(frames: usize) -> f64 {
    frames as f64 * 1000.0 / f64::from(RATE)
}

/// Check one channel's region `x` (starting `base` frames into the
/// channel) against its expected tone; `other` is the other channel's
/// expected tone at the same time, if any. Returns the relation lines and
/// whether all held.
fn check_tone(x: &[f32], base: usize, t: &Tone, other: Option<&Tone>) -> (Vec<String>, bool) {
    let label = t.label();
    let fail = |what: String| (vec![format!("{label}: {what}")], false);
    if let Some(o) = other {
        let (own, theirs) = (goertzel(x, f64::from(t.hz)), goertzel(x, f64::from(o.hz)));
        if theirs > own {
            return fail(format!("holds the {} Hz tone declared for {} (channels swapped)", o.hz, o.channel.name()));
        }
    }
    let Some((start, end)) = segment(x, t.hz, t.peak) else { return fail("no tone found".into()) };
    let mut bad = Vec::new();
    let onset = ms(base + start);
    if onset < f64::from(t.start_min_ms) || onset > f64::from(t.start_max_ms) {
        bad.push(format!("starts at {onset:.1} ms, outside {}..{} ms", t.start_min_ms, t.start_max_ms));
    }
    let len = end + 1 - start;
    let want = ms_frames(t.duration_ms);
    if len.abs_diff(want) > DURATION_TOLERANCE {
        bad.push(format!(
            "lasts {len} frames, {want} declared (limit {DURATION_TOLERANCE} frames, one SDL device buffer)"
        ));
    }
    let inset = ms_frames(PEAK_INSET_MS as u32);
    let interior = if len > 2 * inset + 1 { &x[start + inset..=end - inset] } else { &x[start..=end] };
    let span = interior.len().min(ms_frames(FREQUENCY_SPAN_MS as u32));
    match frequency(&interior[..span]) {
        Some(f) => {
            let off = (f - f64::from(t.hz)) / f64::from(t.hz);
            if off.abs() > FREQUENCY_LIMIT {
                bad.push(format!("frequency off by {:+.2} % (limit {} %)", off * 100.0, FREQUENCY_LIMIT * 100.0));
            }
        }
        None => bad.push("no frequency found".into()),
    }
    let peak = interior.iter().fold(0f32, |m, v| m.max(v.abs()));
    let db = 20.0 * (f64::from(peak) / t.peak).log10();
    if db.abs() > PEAK_LIMIT_DB {
        bad.push(format!("peak off by {db:+.2} dB (limit {PEAK_LIMIT_DB} dB)"));
    }
    let guard = ms_frames(SILENCE_GUARD_MS as u32);
    let before = &x[..start.saturating_sub(guard)];
    let after = &x[(end + 1 + guard).min(x.len())..];
    let loud = before.iter().chain(after).filter(|v| v.abs() >= SILENCE).count();
    if loud > 0 {
        bad.push(format!("{loud} samples outside the tone reach -60 dBFS"));
    }
    // Gaps: a run below a tenth of the peak longer than an eighth of a period.
    let longest_ok = ((f64::from(RATE) / f64::from(t.hz)) / 8.0).floor().max(3.0) as usize;
    let level = (0.1 * t.peak) as f32;
    let (mut run, mut gaps, mut longest) = (0usize, 0usize, 0usize);
    for &v in &x[start..=end] {
        if v.abs() < level {
            run += 1;
            if run == longest_ok + 1 {
                gaps += 1;
            }
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    if gaps > 0 {
        bad.push(format!("{gaps} gap(s) inside the tone, the longest {longest} frames"));
    }
    if bad.is_empty() {
        (vec![format!("{label}: ok")], true)
    } else {
        (bad.into_iter().map(|b| format!("{label}: {b}")).collect(), false)
    }
}

/// The verdict on a capture.
#[derive(Debug, PartialEq)]
pub struct Analysis {
    /// One relation per check that held, or per one that broke.
    pub lines: Vec<String>,
    pub ok: bool,
    /// The onset of each expected tone, in frames, where found.
    pub onsets: Vec<(Channel, usize)>,
}

/// Do the windows of `a` and `b` (start window and duration) overlap?
pub fn overlap(a: &Tone, b: &Tone) -> bool {
    a.start_min_ms < b.start_max_ms + b.duration_ms && b.start_min_ms < a.start_max_ms + a.duration_ms
}

/// Analyse an interleaved capture against the expected tones. A channel
/// without a tone must be silent when any tone is expected. A channel with
/// several tones (their windows apart, as the case parser requires) is
/// cut between each tone's latest end and the next one's earliest start,
/// and each part is checked as a channel of its own.
pub fn analyse(samples: &[f32], expect: &[Tone]) -> Analysis {
    let mut a = Analysis { lines: Vec::new(), ok: true, onsets: Vec::new() };
    if expect.is_empty() {
        return a;
    }
    for c in [Channel::Left, Channel::Right] {
        let x = channel(samples, c);
        let mut own: Vec<&Tone> = expect.iter().filter(|t| t.channel == c).collect();
        own.sort_by_key(|t| t.start_min_ms);
        let cut = |p: &Tone, n: &Tone| ms_frames((p.start_max_ms + p.duration_ms + n.start_min_ms) / 2).min(x.len());
        for (i, t) in own.iter().enumerate() {
            let lo = if i == 0 { 0 } else { cut(own[i - 1], t) };
            let hi = own.get(i + 1).map_or(x.len(), |n| cut(t, n)).max(lo);
            let other = expect.iter().find(|o| o.channel != c && overlap(o, t));
            let (lines, ok) = check_tone(&x[lo..hi], lo, t, other);
            a.lines.extend(lines);
            a.ok &= ok;
            if let Some((start, _)) = segment(&x[lo..hi], t.hz, t.peak) {
                a.onsets.push((c, lo + start));
            }
        }
        if own.is_empty() {
            let loud = x.iter().filter(|v| v.abs() >= SILENCE).count();
            if loud == 0 {
                a.lines.push(format!("{}: silent: ok", c.name()));
            } else {
                a.lines.push(format!("{}: {loud} samples reach -60 dBFS on a channel declared silent", c.name()));
                a.ok = false;
            }
        }
    }
    a
}

// ------------------------------------------------------------ physical (D529)

/// Recorded before anything plays: the noise floor (D529 item 4).
pub const LEAD_MS: u32 = 1000;
/// Added to the end of each start window: a real device's latency.
pub const LATENCY_SLACK_MS: u32 = 500;
/// Taken from the start of each start window: the error of the capture's
/// time origin.
pub const ORIGIN_SLACK_MS: u32 = 50;
/// A tone's level against its declared peak times its channel's gain, in dB.
pub const LEVEL_LIMIT_DB: f64 = 1.0;
/// The other channel at a tone's frequency, against the tone, in dB.
pub const CROSSTALK_LIMIT_DB: f64 = -40.0;
/// The weakest tone's RMS over the noise floor, in dB.
pub const SNR_MIN_DB: f64 = 40.0;
/// A sample at or above this is clipped.
pub const CLIP: f32 = 0.99;
/// The reference's amplitude above this (-1 dBFS) leaves no headroom.
pub const LOUD_MAX: f64 = 0.89;
/// The share of a tone's energy at its frequency (THD+N at most -20 dB).
pub const PURITY_MIN: f64 = 0.99;
/// The RMS window of the noise floor and the silence check.
const WINDOW_MS: u32 = 10;
/// The start of the lead-in left out of the noise floor (the recorder's
/// own start).
const NOISE_SKIP_MS: u32 = 100;
/// Kept clear of the silence check at each edge of a tone.
const PHYSICAL_GUARD_MS: u32 = 20;
/// The lowest noise floor assumed (-106 dBFS), so a digital path is judged.
const NOISE_MIN: f64 = 5e-6;
/// A sound found above the noise floor is a tone when at least this share
/// of its energy lies at one frequency (D530 item 4); the swap verdict
/// asks the same of the other tone's frequency.
const TONE_SHARE_MIN: f64 = 0.5;

fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

/// The amplitude of `x` at `hz` (Goertzel), as a sine's peak.
fn amplitude_at(x: &[f32], hz: f64) -> f64 {
    if x.is_empty() { 0.0 } else { 2.0 * goertzel(x, hz).max(0.0).sqrt() / x.len() as f64 }
}

/// The share of `x`'s energy at `hz`: 1 for a pure sine.
fn purity(x: &[f32], hz: f64) -> f64 {
    let energy = x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>();
    if energy == 0.0 { 0.0 } else { goertzel(x, hz) / (x.len() as f64 * energy / 2.0) }
}

/// A case's expected tone on the recording's clock: its window moved by
/// the lead-in, opened [`ORIGIN_SLACK_MS`] earlier and closed
/// [`LATENCY_SLACK_MS`] later (D529 item 4).
pub fn on_recording_clock(t: &Tone, lead_ms: u32) -> Tone {
    Tone {
        start_min_ms: (t.start_min_ms + lead_ms).saturating_sub(ORIGIN_SLACK_MS),
        start_max_ms: t.start_max_ms + lead_ms + LATENCY_SLACK_MS,
        ..t.clone()
    }
}

/// What the physical analysis is judged against.
#[derive(Clone, Debug, PartialEq)]
pub struct Calibration {
    /// Each channel's gain (amplitude over declared peak) from the
    /// reference; `None` while analysing the reference itself.
    pub gains: Option<[f64; 2]>,
    /// The weakest declared peak the run will play: the levels verdict
    /// asks that it be [`SNR_MIN_DB`] above the noise floor.
    pub weakest: f64,
}

/// The verdict on a physical recording.
#[derive(Debug, PartialEq)]
pub struct Physical {
    /// Relations that held (`left 880 Hz: ok`) or broke, `levels:` lines
    /// included. Deterministic when everything holds.
    pub lines: Vec<String>,
    pub ok: bool,
    /// No `levels:` line: neither clipped, distorted, too loud nor too weak.
    pub levels_ok: bool,
    /// The measured relations, evidence only (D468).
    pub evidence: Vec<String>,
    /// Each channel's measured amplitude over its declared peak.
    pub gains: [Option<f64>; 2],
}

/// Analyse a recording of an analog path (D529 item 5). `expect` is on
/// the recording's clock ([`on_recording_clock`]); its first `lead_ms`
/// are the lead-in, silent but for the path's noise.
pub fn analyse_physical(samples: &[f32], expect: &[Tone], lead_ms: u32, cal: &Calibration) -> Physical {
    use std::f64::consts::SQRT_2;
    let mut p = Physical { lines: Vec::new(), ok: true, levels_ok: true, evidence: Vec::new(), gains: [None, None] };
    let w = ms_frames(WINDOW_MS);
    let chans = [channel(samples, Channel::Left), channel(samples, Channel::Right)];
    let (from, to) = (ms_frames(NOISE_SKIP_MS), ms_frames(lead_ms));
    let lead_rms: Vec<f64> =
        chans.iter().flat_map(|x| x.get(from..to.min(x.len())).unwrap_or(&[]).chunks_exact(w).map(rms)).collect();
    let Some(floor) = lead_rms.into_iter().reduce(f64::max) else {
        p.ok = false;
        p.lines.push("no lead-in to measure the noise floor on".into());
        return p;
    };
    let floor = floor.max(NOISE_MIN);
    let threshold = 2.0 * floor;
    p.evidence.push(format!("noise floor: {:.1} dB below full scale (10 ms RMS, largest of the lead-in)", -db(floor)));
    let mut spans = Vec::new();
    fn levels(p: &mut Physical, what: String) {
        p.levels_ok = false;
        p.ok = false;
        p.lines.push(format!("levels: {what}"));
    }
    for t in expect {
        let (x, y) = (&chans[t.channel.index()], &chans[1 - t.channel.index()]);
        let label = t.label();
        // Presence first (D530 item 4): a channel without a tone gets no
        // other verdict, a swap least of all.
        let measured = x.chunks(w).map(rms).fold(0.0, f64::max) * SQRT_2;
        let found = if measured / SQRT_2 >= 4.0 * floor { segment(x, t.hz, measured) } else { None };
        let Some((start, end)) = found else {
            p.ok = false;
            p.lines.push(format!("{label}: no tone found above the noise floor"));
            continue;
        };
        let len = end + 1 - start;
        let inset = ms_frames(PEAK_INSET_MS as u32);
        let interior = if len > 2 * inset + 1 { &x[start + inset..=end - inset] } else { &x[start..=end] };
        let span = interior.len().min(ms_frames(FREQUENCY_SPAN_MS as u32));
        let f = frequency(&interior[..span]);
        let pure = purity(interior, f.unwrap_or(f64::from(t.hz)));
        if pure < TONE_SHARE_MIN {
            p.ok = false;
            p.lines.push(format!("{label}: no tone found above the noise floor (a sound, not a tone)"));
            p.evidence.push(format!(
                "{label}: a sound {:.1} dB above the noise floor with {:.1} % of its energy at one frequency",
                db(measured / SQRT_2 / floor),
                pure * 100.0
            ));
            continue;
        }
        if let Some(o) = expect.iter().find(|o| o.channel != t.channel)
            && purity(interior, f64::from(o.hz)) >= TONE_SHARE_MIN
            && goertzel(interior, f64::from(o.hz)) > goertzel(interior, f64::from(t.hz))
        {
            p.ok = false;
            p.lines.push(format!(
                "{label}: holds the {} Hz tone declared for {} (channels swapped)",
                o.hz,
                o.channel.name()
            ));
            continue;
        }
        spans.push((start, end));
        let mut bad = Vec::new();
        let onset = ms(start);
        if onset < f64::from(t.start_min_ms) || onset > f64::from(t.start_max_ms) {
            bad.push(format!("starts at {onset:.1} ms, outside {}..{} ms", t.start_min_ms, t.start_max_ms));
        }
        let want = ms_frames(t.duration_ms);
        if len.abs_diff(want) > DURATION_TOLERANCE {
            bad.push(format!(
                "lasts {len} frames, {want} declared (limit {DURATION_TOLERANCE} frames, one SDL device buffer)"
            ));
        }
        match f {
            Some(f) => {
                let off = (f - f64::from(t.hz)) / f64::from(t.hz);
                if off.abs() > FREQUENCY_LIMIT {
                    bad.push(format!("frequency off by {:+.2} % (limit {} %)", off * 100.0, FREQUENCY_LIMIT * 100.0));
                }
            }
            None => bad.push("no frequency found".into()),
        }
        let longest_ok = ((f64::from(RATE) / f64::from(t.hz)) / 8.0).floor().max(3.0) as usize;
        let level = (0.1 * measured) as f32;
        let (mut run, mut gaps, mut longest) = (0usize, 0usize, 0usize);
        for &v in &x[start..=end] {
            if v.abs() < level {
                run += 1;
                if run == longest_ok + 1 {
                    gaps += 1;
                }
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }
        if gaps > 0 {
            bad.push(format!("{gaps} gap(s) inside the tone, the longest {longest} frames"));
        }
        let amp = rms(interior) * SQRT_2;
        let crosstalk = db(amplitude_at(&y[start..=end.min(y.len().saturating_sub(1))], f64::from(t.hz)) / amp);
        if crosstalk > CROSSTALK_LIMIT_DB {
            bad.push(format!(
                "the other channel holds it at {crosstalk:+.1} dB (crosstalk limit {CROSSTALK_LIMIT_DB} dB)"
            ));
        }
        let snr = db(amp / SQRT_2 / floor);
        let gain = amp / t.peak;
        p.gains[t.channel.index()] = Some(gain);
        let mut ev = format!("{label}: SNR {snr:.1} dB; crosstalk {crosstalk:.1} dB; purity {pure:.5}; ");
        match cal.gains {
            Some(g) => {
                let off = db(gain / g[t.channel.index()]);
                if off.abs() > LEVEL_LIMIT_DB {
                    bad.push(format!(
                        "level off by {off:+.2} dB from its declared peak through the reference's gain (limit \
                         {LEVEL_LIMIT_DB} dB)"
                    ));
                }
                ev.push_str(&format!("level {off:+.2} dB from the declared peak through the reference's gain; "));
                if snr < SNR_MIN_DB {
                    levels(
                        &mut p,
                        format!(
                            "{label} only {snr:.1} dB above the noise floor (at least {SNR_MIN_DB} dB); raise the \
                             headphone volume or the line-in level"
                        ),
                    );
                }
            }
            None => {
                ev.push_str(&format!("gain {:+.2} dB; ", db(gain)));
                if amp > LOUD_MAX {
                    levels(
                        &mut p,
                        format!(
                            "{label} at {:+.2} dBFS leaves less than 1 dB of headroom; lower the headphone volume \
                             or the line-in level",
                            db(amp)
                        ),
                    );
                }
                let weakest = snr + db(cal.weakest / t.peak);
                if weakest < SNR_MIN_DB {
                    levels(
                        &mut p,
                        format!(
                            "a tone at {} on the {} channel would be only {weakest:.1} dB above the noise floor (at \
                             least {SNR_MIN_DB} dB); raise the headphone volume or the line-in level",
                            cal.weakest,
                            t.channel.name()
                        ),
                    );
                }
            }
        }
        ev.push_str(&format!("onset {onset:.1} ms on the recording's clock"));
        p.evidence.push(ev);
        if x.iter().any(|v| v.abs() >= CLIP) {
            levels(
                &mut p,
                format!("{label} clipped (a sample at full scale); lower the headphone volume or the line-in level"),
            );
        } else if pure < PURITY_MIN {
            levels(
                &mut p,
                format!(
                    "{label} distorted ({:.1} % of its energy at its frequency, at least {} %); lower the headphone \
                     volume or the line-in level",
                    pure * 100.0,
                    PURITY_MIN * 100.0
                ),
            );
        }
        if bad.is_empty() {
            p.lines.push(format!("{label}: ok"));
        } else {
            p.ok = false;
            p.lines.extend(bad.into_iter().map(|b| format!("{label}: {b}")));
        }
    }
    // Silence: every 10 ms window outside the tones (and their guards),
    // after the recorder's start, stays within 6 dB of the noise floor.
    let guard = ms_frames(PHYSICAL_GUARD_MS);
    for (c, x) in [Channel::Left, Channel::Right].into_iter().zip(&chans) {
        let loud = (from..x.len().saturating_sub(w - 1))
            .step_by(w)
            .filter(|&i| !spans.iter().any(|&(s, e)| i + w > s.saturating_sub(guard) && i <= e + guard))
            .filter(|&i| rms(&x[i..i + w]) > threshold)
            .count();
        if loud == 0 {
            p.lines.push(format!("{}: silent outside the tones: ok", c.name()));
        } else {
            p.ok = false;
            p.lines.push(format!(
                "{}: {loud} windows of {WINDOW_MS} ms outside the tones rise more than 6 dB above the noise floor",
                c.name()
            ));
        }
    }
    p
}

// ------------------------------------------------------------ the quiet probe (D530)

/// The probe's frequency: 25 Hz from every harmonic of 50 and 60 Hz.
pub const PROBE_HZ: u32 = 1225;
/// The probe's peak (-40 dBFS), on both channels.
pub const PROBE_PEAK: f64 = 0.01;
/// The probe's length.
pub const PROBE_MS: u32 = 400;
/// The least amplitude at which the probe reached the input (-80 dBFS): a
/// path gain of -40 dB from [`PROBE_PEAK`]. A cable from a headphone output
/// at 30 to 50 % into a microphone input is about -5 to +8 dB; the room path
/// from worn headphones to a microphone was under -89 dB in r1 and r2.
pub const PROBE_MIN: f64 = 1e-4;
/// How far the probe must stand above the noise at its frequency, in dB.
pub const PROBE_MARGIN_DB: f64 = 20.0;
/// The Goertzel window the probe is looked for in.
const PROBE_WINDOW_MS: u32 = 200;

/// The probe as played: both channels, from the start.
pub fn probe_tones() -> Vec<Tone> {
    [Channel::Left, Channel::Right]
        .into_iter()
        .map(|channel| Tone {
            channel,
            hz: PROBE_HZ,
            peak: PROBE_PEAK,
            duration_ms: PROBE_MS,
            start_min_ms: 0,
            start_max_ms: 0,
        })
        .collect()
}

/// The verdict on the probe's recording.
#[derive(Debug, PartialEq)]
pub struct Probe {
    /// One relation per channel: reached the input, or did not.
    pub lines: Vec<String>,
    /// Both channels reached the input.
    pub ok: bool,
    /// The measured levels, evidence only (D468).
    pub evidence: Vec<String>,
}

/// Whether the quiet probe reached the input (D530 item 3). `samples` were
/// recorded with a `lead_ms` lead-in before the probe played. On each
/// channel, the amplitude at [`PROBE_HZ`] over [`PROBE_WINDOW_MS`] windows
/// in [`WINDOW_MS`] steps: the largest over the lead-in is the noise at
/// the probe's frequency, the largest after it the probe's level, which
/// must reach [`PROBE_MIN`] and stand [`PROBE_MARGIN_DB`] above that noise.
pub fn detect_probe(samples: &[f32], lead_ms: u32) -> Probe {
    let mut p = Probe { lines: Vec::new(), ok: true, evidence: Vec::new() };
    let (win, step) = (ms_frames(PROBE_WINDOW_MS), ms_frames(WINDOW_MS));
    let hz = f64::from(PROBE_HZ);
    let largest = |x: &[f32], from: usize, to: usize| -> Option<f64> {
        (from..to.min(x.len()).saturating_sub(win - 1))
            .step_by(step)
            .map(|i| amplitude_at(&x[i..i + win], hz))
            .reduce(f64::max)
    };
    for c in [Channel::Left, Channel::Right] {
        let x = channel(samples, c);
        let label = format!("{} {PROBE_HZ} Hz probe", c.name());
        let noise = largest(&x, ms_frames(NOISE_SKIP_MS), ms_frames(lead_ms));
        let level = largest(&x, ms_frames(lead_ms.saturating_sub(ORIGIN_SLACK_MS)), x.len());
        let (Some(noise), Some(level)) = (noise, level) else {
            p.ok = false;
            p.lines.push(format!("{label}: the recording is too short to look for it"));
            continue;
        };
        p.evidence.push(format!(
            "{label}: at {:.1} dBFS (a path gain of {:+.1} dB); the noise at its frequency at {:.1} dBFS",
            db(level.max(NOISE_MIN)),
            db(level.max(NOISE_MIN) / PROBE_PEAK),
            db(noise.max(NOISE_MIN))
        ));
        if level >= PROBE_MIN && db(level / noise.max(NOISE_MIN)) >= PROBE_MARGIN_DB {
            p.lines.push(format!("{label}: reached the input"));
        } else {
            p.ok = false;
            p.lines.push(format!(
                "{label}: did not reach the input (at least {:.0} dBFS and {PROBE_MARGIN_DB} dB above the noise at its \
                 frequency)",
                db(PROBE_MIN)
            ));
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(c: Channel, hz: u32, peak: f64, ms: u32, at: u32) -> Tone {
        Tone { channel: c, hz, peak, duration_ms: ms, start_min_ms: at, start_max_ms: at }
    }

    fn expect(c: Channel, hz: u32, peak: f64, ms: u32, from: u32, to: u32) -> Tone {
        Tone { channel: c, hz, peak, duration_ms: ms, start_min_ms: from, start_max_ms: to }
    }

    /// `lead` ms of silence, then the tones, then `tail` ms of silence.
    fn capture(lead: u32, tones: &[Tone], tail: u32) -> Vec<f32> {
        let mut out = vec![0f32; ms_frames(lead) * 2];
        out.extend(generate(tones, tail));
        out
    }

    fn pair() -> Vec<Tone> {
        vec![expect(Channel::Left, 1000, 0.5, 500, 200, 400), expect(Channel::Right, 1500, 0.25, 500, 200, 400)]
    }

    fn played(left_hz: u32, right_hz: u32) -> Vec<Tone> {
        vec![tone(Channel::Left, left_hz, 0.5, 500, 0), tone(Channel::Right, right_hz, 0.25, 500, 0)]
    }

    fn failing(a: &Analysis, label: &str, what: &str) -> bool {
        !a.ok && a.lines.iter().any(|l| l.starts_with(label) && l.contains(what))
    }

    #[test]
    fn bytes_round_trip_and_drop_a_partial_frame() {
        let s = vec![0.5f32, -0.25, 1.0, 0.0];
        let mut b = to_bytes(&s);
        assert_eq!(from_bytes(&b), s);
        b.extend([1, 2, 3, 4, 5]);
        assert_eq!(from_bytes(&b), s);
    }

    #[test]
    fn generated_tones_start_at_phase_zero_with_their_offsets() {
        let s = generate(&[tone(Channel::Left, 1000, 0.5, 100, 0), tone(Channel::Right, 500, 0.5, 100, 50)], 200);
        assert_eq!(s.len(), ms_frames(150 + 200) * 2);
        let (l, r) = (channel(&s, Channel::Left), channel(&s, Channel::Right));
        assert_eq!(l[0], 0.0);
        assert!(l[1] > 0.0);
        assert!(r[..ms_frames(50)].iter().all(|&v| v == 0.0));
        assert!(r[ms_frames(50) + 1] > 0.0);
        assert!(l[ms_frames(100)..].iter().all(|&v| v == 0.0), "the tail is silent");
    }

    #[test]
    fn the_goertzel_scan_finds_the_frequency() {
        for hz in [100, 440, 1000, 1500, 9000] {
            let x = channel(&generate(&[tone(Channel::Left, hz, 0.5, 300, 0)], 0), Channel::Left);
            let f = frequency(&x).unwrap();
            assert!((f - f64::from(hz)).abs() / f64::from(hz) < 0.0005, "{hz}: {f}");
        }
        assert_eq!(frequency(&[0.0; 100]), None);
    }

    #[test]
    fn a_clean_capture_passes_with_relations_only() {
        let a = analyse(&capture(300, &played(1000, 1500), 400), &pair());
        assert!(a.ok, "{:?}", a.lines);
        assert_eq!(a.lines, ["left 1000 Hz: ok", "right 1500 Hz: ok"]);
        // The first sample of a phase-0 sine is 0; the onset is the next one.
        assert_eq!(a.onsets, [(Channel::Left, ms_frames(300) + 1), (Channel::Right, ms_frames(300) + 1)]);
    }

    #[test]
    fn a_swapped_pair_fails_as_a_swap() {
        let a = analyse(&capture(300, &played(1500, 1000), 400), &pair());
        assert!(failing(&a, "left 1000 Hz", "channels swapped"), "{:?}", a.lines);
        assert!(failing(&a, "right 1500 Hz", "channels swapped"), "{:?}", a.lines);
    }

    #[test]
    fn a_gap_fails() {
        let mut s = capture(300, &played(1000, 1500), 400);
        // 256 frames of silence in the middle of the left tone: an underflow.
        let at = ms_frames(300 + 250);
        for i in at..at + 256 {
            s[i * 2] = 0.0;
        }
        let a = analyse(&s, &pair());
        assert!(failing(&a, "left 1000 Hz", "gap"), "{:?}", a.lines);
        assert!(a.lines.contains(&"right 1500 Hz: ok".to_string()), "{:?}", a.lines);
        // Even 8 frames are a gap at 1000 Hz (an eighth of a period is 6).
        let mut s = capture(300, &played(1000, 1500), 400);
        for i in at..at + 8 {
            s[i * 2] = 0.0;
        }
        assert!(failing(&analyse(&s, &pair()), "left 1000 Hz", "gap"));
    }

    #[test]
    fn a_wrong_frequency_fails() {
        let a = analyse(&capture(300, &played(1010, 1500), 400), &pair());
        assert!(failing(&a, "left 1000 Hz", "frequency off by +1.0"), "{:?}", a.lines);
        // Within the limit: 0.3 %.
        let a = analyse(&capture(300, &played(1003, 1500), 400), &pair());
        assert!(a.ok, "{:?}", a.lines);
    }

    #[test]
    fn a_wrong_level_fails() {
        let tones = [tone(Channel::Left, 1000, 0.47, 500, 0), tone(Channel::Right, 1500, 0.25, 500, 0)];
        let a = analyse(&capture(300, &tones, 400), &pair());
        assert!(failing(&a, "left 1000 Hz", "peak off by -0.54 dB"), "{:?}", a.lines);
        let tones = [tone(Channel::Left, 1000, 0.49, 500, 0), tone(Channel::Right, 1500, 0.25, 500, 0)];
        assert!(analyse(&capture(300, &tones, 400), &pair()).ok, "-0.18 dB is within the limit");
    }

    #[test]
    fn a_truncated_tone_fails() {
        let tones = [tone(Channel::Left, 1000, 0.5, 450, 0), tone(Channel::Right, 1500, 0.25, 500, 0)];
        let a = analyse(&capture(300, &tones, 400), &pair());
        assert!(failing(&a, "left 1000 Hz", "lasts 21599 frames, 24000 declared"), "{:?}", a.lines);
        // 20 ms short is within one device buffer.
        let tones = [tone(Channel::Left, 1000, 0.5, 480, 0), tone(Channel::Right, 1500, 0.25, 500, 0)];
        assert!(analyse(&capture(300, &tones, 400), &pair()).ok);
    }

    #[test]
    fn the_start_window_and_the_silence_around_are_checked() {
        let a = analyse(&capture(100, &played(1000, 1500), 400), &pair());
        assert!(failing(&a, "left 1000 Hz", "starts at 100.0 ms, outside 200..400 ms"), "{:?}", a.lines);
        let mut s = capture(300, &played(1000, 1500), 400);
        s[ms_frames(50) * 2] = 0.01; // a click well before the tone
        let a = analyse(&s, &pair());
        assert!(failing(&a, "left 1000 Hz", "1 samples outside the tone"), "{:?}", a.lines);
        // A channel declared silent must be.
        let only_left = [expect(Channel::Left, 1000, 0.5, 500, 200, 400)];
        let a = analyse(&capture(300, &played(1000, 1500), 400), &only_left);
        assert!(!a.ok && a.lines[1].starts_with("right: "), "{:?}", a.lines);
        let a = analyse(&capture(300, &[tone(Channel::Left, 1000, 0.5, 500, 0)], 400), &only_left);
        assert_eq!(a.lines, ["left 1000 Hz: ok", "right: silent: ok"]);
    }

    #[test]
    fn tones_in_turn_on_one_channel() {
        // Two tones on the left at different times, one on the right.
        let played = [
            tone(Channel::Left, 440, 0.5, 400, 100),
            tone(Channel::Right, 660, 0.5, 400, 100),
            tone(Channel::Left, 550, 0.5, 300, 1200),
        ];
        let s = capture(0, &played, 300);
        let want = [
            expect(Channel::Left, 440, 0.5, 400, 0, 300),
            expect(Channel::Right, 660, 0.5, 400, 0, 300),
            expect(Channel::Left, 550, 0.5, 300, 1000, 1400),
        ];
        let a = analyse(&s, &want);
        assert!(a.ok, "{:?}", a.lines);
        assert_eq!(a.lines.len(), 3);
        let late = [
            expect(Channel::Left, 440, 0.5, 400, 0, 300),
            expect(Channel::Right, 660, 0.5, 400, 0, 300),
            expect(Channel::Left, 550, 0.5, 300, 1250, 1400),
        ];
        assert!(failing(&analyse(&s, &late), "left 550 Hz", "starts at"));
    }

    #[test]
    fn silence_has_no_tone() {
        let a = analyse(&vec![0f32; ms_frames(1000) * 2], &pair());
        assert!(failing(&a, "left 1000 Hz", "no tone found"), "{:?}", a.lines);
        assert!(analyse(&[], &[]).ok, "nothing expected, nothing checked");
    }

    // ---------------------------------------------------------- physical (D529)

    /// A deterministic noise source: uniform in ±`a`.
    struct Noise(u64);

    impl Noise {
        fn next(&mut self, a: f32) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0) * a
        }
    }

    /// What an analog path makes of `tones` played `delay` ms after a
    /// `LEAD_MS` lead-in: each channel scaled by its gain, the other
    /// channel's signal leaked in at `crosstalk`, noise of `noise` added,
    /// clipped at full scale.
    fn path(tones: &[Tone], delay: u32, gains: [f32; 2], crosstalk: f32, noise: f32, tail: u32) -> Vec<f32> {
        let clean = capture(LEAD_MS + delay, tones, tail);
        let mut n = Noise(7);
        let mut out = Vec::with_capacity(clean.len());
        for f in clean.chunks_exact(2) {
            for c in 0..2 {
                let v = f[c] * gains[c] + f[1 - c] * gains[1 - c] * crosstalk + n.next(noise);
                out.push(v.clamp(-1.0, 1.0));
            }
        }
        out
    }

    fn reference_tones() -> Vec<Tone> {
        vec![tone(Channel::Left, 1000, 0.5, 1000, 0), tone(Channel::Right, 1500, 0.5, 1000, 0)]
    }

    /// The fixtures' pair: left 880 Hz at 0.5, then right 1320 Hz at 0.25.
    fn fixture_tones(right_peak: f64) -> Vec<Tone> {
        vec![tone(Channel::Left, 880, 0.5, 600, 0), tone(Channel::Right, 1320, right_peak, 600, 900)]
    }

    fn fixture_expect() -> Vec<Tone> {
        [expect(Channel::Left, 880, 0.5, 600, 0, 500), expect(Channel::Right, 1320, 0.25, 600, 600, 1500)]
            .iter()
            .map(|t| on_recording_clock(t, LEAD_MS))
            .collect()
    }

    fn reference_expect() -> Vec<Tone> {
        reference_tones()
            .iter()
            .map(|t| on_recording_clock(&expect(t.channel, t.hz, 0.5, 1000, 0, 0), LEAD_MS))
            .collect()
    }

    fn calibrated(gains: [f64; 2]) -> Calibration {
        Calibration { gains: Some(gains), weakest: 0.25 }
    }

    fn uncalibrated() -> Calibration {
        Calibration { gains: None, weakest: 0.25 }
    }

    #[test]
    fn recording_clock_windows_move_by_the_lead_in_and_widen() {
        let t = on_recording_clock(&expect(Channel::Left, 880, 0.5, 600, 0, 2500), 1000);
        assert_eq!((t.start_min_ms, t.start_max_ms), (950, 4000));
    }

    #[test]
    fn the_reference_gives_each_channels_gain_through_a_noisy_delayed_path() {
        let s = path(&reference_tones(), 80, [0.3, 0.27], 0.001, 0.00003, 400);
        let p = analyse_physical(&s, &reference_expect(), LEAD_MS, &uncalibrated());
        assert!(p.ok && p.levels_ok, "{:?}", p.lines);
        assert_eq!(
            p.lines,
            [
                "left 1000 Hz: ok",
                "right 1500 Hz: ok",
                "left: silent outside the tones: ok",
                "right: silent outside the tones: ok"
            ]
        );
        let (l, r) = (p.gains[0].unwrap(), p.gains[1].unwrap());
        assert!((l - 0.3).abs() < 0.003 && (r - 0.27).abs() < 0.003, "{l} {r}");
        assert!(p.evidence.iter().all(|e| !e.contains(": ok")), "evidence holds measurements only");
    }

    #[test]
    fn fixture_levels_are_judged_against_the_reference_gain() {
        let gains = [0.3, 0.27];
        let s = path(&fixture_tones(0.25), 120, [0.3, 0.27], 0.001, 0.00003, 400);
        let p = analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated(gains));
        assert!(p.ok, "{:?}", p.lines);
        // 0.2 instead of 0.25 is -1.94 dB: outside the limit.
        let s = path(&fixture_tones(0.2), 120, [0.3, 0.27], 0.001, 0.00003, 400);
        let p = analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated(gains));
        assert!(!p.ok && p.levels_ok, "{:?}", p.lines);
        assert!(p.lines.iter().any(|l| l.starts_with("right 1320 Hz: level off by -1.9")), "{:?}", p.lines);
        // 0.24 is -0.35 dB: within it.
        let s = path(&fixture_tones(0.24), 120, [0.3, 0.27], 0.001, 0.00003, 400);
        assert!(analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated(gains)).ok);
    }

    #[test]
    fn crosstalk_is_bounded() {
        let s = path(&fixture_tones(0.25), 120, [0.3, 0.3], 0.05, 0.00003, 400);
        let p = analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated([0.3, 0.3]));
        assert!(!p.ok, "{:?}", p.lines);
        assert!(p.lines.iter().any(|l| l.contains("crosstalk limit")), "{:?}", p.lines);
    }

    #[test]
    fn clipping_and_a_hot_reference_are_levels_verdicts() {
        let s = path(&reference_tones(), 80, [2.2, 2.2], 0.0, 0.00003, 400);
        let p = analyse_physical(&s, &reference_expect(), LEAD_MS, &uncalibrated());
        assert!(!p.levels_ok, "{:?}", p.lines);
        assert!(p.lines.iter().any(|l| l.starts_with("levels: left 1000 Hz clipped")), "{:?}", p.lines);
        let s = path(&reference_tones(), 80, [1.85, 1.85], 0.0, 0.00003, 400);
        let p = analyse_physical(&s, &reference_expect(), LEAD_MS, &uncalibrated());
        assert!(p.lines.iter().any(|l| l.contains("less than 1 dB of headroom")), "{:?}", p.lines);
    }

    #[test]
    fn a_weak_path_is_a_levels_verdict() {
        // A tone at 0.25 would be about 25 dB above this noise.
        let s = path(&reference_tones(), 80, [0.003, 0.003], 0.0, 0.0001, 400);
        let p = analyse_physical(&s, &reference_expect(), LEAD_MS, &uncalibrated());
        assert!(!p.levels_ok, "{:?}", p.lines);
        assert!(p.lines.iter().any(|l| l.contains("would be only") && l.contains("raise")), "{:?}", p.lines);
    }

    #[test]
    fn a_gap_and_a_stray_sound_fail_on_a_physical_path() {
        let mut s = path(&fixture_tones(0.25), 120, [0.3, 0.3], 0.0, 0.00003, 400);
        let at = ms_frames(LEAD_MS + 120 + 300) * 2;
        s[at..at + 400].iter_mut().step_by(2).for_each(|v| *v = 0.0);
        let p = analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated([0.3, 0.3]));
        assert!(p.lines.iter().any(|l| l.starts_with("left 880 Hz:") && l.contains("gap")), "{:?}", p.lines);
        let mut s = path(&fixture_tones(0.25), 120, [0.3, 0.3], 0.0, 0.00003, 400);
        let late = s.len() - ms_frames(100) * 2;
        s[late] = 0.05; // a click after the tones
        let p = analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated([0.3, 0.3]));
        assert!(!p.ok && p.lines.iter().any(|l| l.starts_with("left: 1 windows")), "{:?}", p.lines);
    }

    #[test]
    fn swapped_late_and_missing_tones_fail() {
        let swapped = [tone(Channel::Left, 1320, 0.25, 600, 900), tone(Channel::Right, 880, 0.5, 600, 0)];
        let p = analyse_physical(
            &path(&swapped, 120, [0.3, 0.3], 0.0, 0.00003, 400),
            &fixture_expect(),
            LEAD_MS,
            &calibrated([0.3, 0.3]),
        );
        assert!(p.lines.iter().any(|l| l.contains("channels swapped")), "{:?}", p.lines);
        // 1100 ms late is past the window and its latency slack.
        let p = analyse_physical(
            &path(&fixture_tones(0.25), 1100, [0.3, 0.3], 0.0, 0.00003, 400),
            &fixture_expect(),
            LEAD_MS,
            &calibrated([0.3, 0.3]),
        );
        assert!(p.lines.iter().any(|l| l.starts_with("left 880 Hz: starts at")), "{:?}", p.lines);
        let quiet = vec![0f32; ms_frames(4000) * 2];
        let p = analyse_physical(&quiet, &fixture_expect(), LEAD_MS, &calibrated([0.3, 0.3]));
        assert!(p.lines.iter().any(|l| l.ends_with("no tone found above the noise floor")), "{:?}", p.lines);
        let p = analyse_physical(&[], &fixture_expect(), LEAD_MS, &calibrated([0.3, 0.3]));
        assert!(!p.ok && p.lines == ["no lead-in to measure the noise floor on"]);
    }

    #[test]
    fn a_digital_path_passes_the_physical_analysis() {
        // The rehearsal records a null sink's monitor: no noise at all.
        let s = path(&fixture_tones(0.25), 60, [1.0, 1.0], 0.0, 0.0, 400);
        let p = analyse_physical(&s, &fixture_expect(), LEAD_MS, &calibrated([1.0, 1.0]));
        assert!(p.ok, "{:?}", p.lines);
    }

    /// A microphone's recording with nothing played: uniform noise of
    /// `noise`, 50 Hz hum of `hum` and, as hum harmonics do, a little
    /// energy at 1000 and 1500 Hz, more of 1500 Hz on the left and of
    /// 1000 Hz on the right (r1's reference, D530 items 4 and 5).
    fn microphone(ms: u32, noise: f32, hum: f64) -> Vec<f32> {
        let mut n = Noise(11);
        let sine = |hz: f64, a: f64, i: usize| a * (2.0 * PI * hz * i as f64 / f64::from(RATE)).sin();
        let mut out = Vec::with_capacity(ms_frames(ms) * 2);
        for i in 0..ms_frames(ms) {
            let common = sine(50.0, hum, i) + sine(100.0, hum / 10.0, i) + sine(150.0, hum / 10.0, i);
            let left = common + sine(1500.0, 1e-4, i) + sine(1000.0, 2e-5, i);
            let right = common + sine(1000.0, 1e-4, i) + sine(1500.0, 2e-5, i);
            out.push(left as f32 + n.next(noise));
            out.push(right as f32 + n.next(noise));
        }
        out
    }

    #[test]
    fn noise_without_a_tone_is_never_a_swap() {
        // As r1's: about -49 dBFS of noise and hum, peaks about 0.006.
        let s = microphone(LEAD_MS + 2700, 0.005, 0.0012);
        let peak = s.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!((0.005..0.007).contains(&peak), "{peak}");
        let p = analyse_physical(&s, &reference_expect(), LEAD_MS, &uncalibrated());
        let floor = p.evidence[0].clone();
        assert!(floor.starts_with("noise floor: 49.") || floor.starts_with("noise floor: 50."), "{floor}");
        assert!(!p.ok, "{:?}", p.lines);
        assert_eq!(
            p.lines[..2],
            ["left 1000 Hz: no tone found above the noise floor", "right 1500 Hz: no tone found above the noise floor"]
        );
        assert!(p.lines.iter().all(|l| !l.contains("swapped")), "{:?}", p.lines);
        // The comparison D529 made first, over the whole channel, picks the
        // other tone's frequency on both channels of this recording.
        let (l, r) = (channel(&s, Channel::Left), channel(&s, Channel::Right));
        assert!(goertzel(&l, 1500.0) > goertzel(&l, 1000.0) && goertzel(&r, 1000.0) > goertzel(&r, 1500.0));
    }

    #[test]
    fn a_burst_of_noise_is_a_sound_not_a_tone() {
        let mut s = microphone(LEAD_MS + 2700, 0.005, 0.0012);
        let mut n = Noise(3);
        let at = ms_frames(LEAD_MS + 100) * 2;
        s[at..at + ms_frames(300) * 2].iter_mut().for_each(|v| *v += n.next(0.2));
        let p = analyse_physical(&s, &reference_expect(), LEAD_MS, &uncalibrated());
        for label in ["left 1000 Hz", "right 1500 Hz"] {
            let want = format!("{label}: no tone found above the noise floor (a sound, not a tone)");
            assert!(p.lines.contains(&want), "{:?}", p.lines);
        }
        assert!(p.lines.iter().all(|l| !l.contains("swapped")), "{:?}", p.lines);
    }

    // ---------------------------------------------------------- the quiet probe (D530)

    /// The probe played `delay` ms after the lead-in through a path of
    /// `gain`, with `noise` added.
    fn probed(gain: f32, noise: f32) -> Vec<f32> {
        path(&probe_tones(), 70, [gain, gain], 0.0, noise, 1500)
    }

    #[test]
    fn the_probe_is_quiet_on_both_channels() {
        let t = probe_tones();
        assert_eq!(t.len(), 2);
        assert!(t.iter().all(|t| t.peak == 0.01 && t.hz == PROBE_HZ && t.duration_ms == PROBE_MS));
        assert!(PROBE_HZ % 50 == 25 && (PROBE_HZ % 60).min(60 - PROBE_HZ % 60) >= 25, "away from mains harmonics");
    }

    #[test]
    fn a_cable_passes_the_probe() {
        // A headphone output at 30 % into a microphone input: about -5 dB.
        let p = detect_probe(&probed(0.56, 0.0003), LEAD_MS);
        assert!(p.ok, "{:?} {:?}", p.lines, p.evidence);
        assert_eq!(p.lines, ["left 1225 Hz probe: reached the input", "right 1225 Hz probe: reached the input"]);
        // Into a line input at 30 %: about -31 dB.
        assert!(detect_probe(&probed(0.028, 0.00003), LEAD_MS).ok);
        // The rehearsal's null sink: the probe exactly, no noise.
        let p = detect_probe(&probed(1.0, 0.0), LEAD_MS);
        assert!(p.ok && p.evidence[0].starts_with("left 1225 Hz probe: at -40.0 dBFS (a path gain of +0.0 dB)"));
    }

    #[test]
    fn noise_alone_stops_before_the_reference() {
        let p = detect_probe(&microphone(LEAD_MS + 2700, 0.005, 0.0012), LEAD_MS);
        assert!(!p.ok, "{:?} {:?}", p.lines, p.evidence);
        assert!(p.lines.iter().all(|l| l.contains("did not reach the input")), "{:?}", p.lines);
        assert!(!detect_probe(&vec![0f32; ms_frames(3000) * 2], LEAD_MS).ok, "silence");
    }

    #[test]
    fn a_faint_acoustic_leak_stops_before_the_reference() {
        // The room path from worn headphones: -60 dB leaves the probe at
        // -100 dBFS, clear of the noise but under the cable's limit.
        let p = detect_probe(&probed(0.001, 0.0), LEAD_MS);
        assert!(!p.ok, "{:?} {:?}", p.lines, p.evidence);
        // Above the limit but not clear of a noisy input's noise: stopped too.
        let mut s = microphone(LEAD_MS + 2700, 0.005, 0.0012);
        let tone = probed(0.012, 0.0);
        s.iter_mut().zip(&tone).for_each(|(v, t)| *v += t);
        let p = detect_probe(&s, LEAD_MS);
        assert!(!p.ok, "{:?} {:?}", p.lines, p.evidence);
        // One channel only (a mono plug): stopped, and the silent one named.
        let mut s = probed(0.56, 0.0003);
        s.iter_mut().skip(1).step_by(2).for_each(|v| *v = 0.0);
        let p = detect_probe(&s, LEAD_MS);
        assert!(!p.ok && p.lines[0].ends_with("reached the input") && p.lines[1].contains("did not reach"));
        assert!(!detect_probe(&[], LEAD_MS).ok);
    }
}
