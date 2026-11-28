//! Tones for the `audio-loopback` profile (M9 Task 31, D470, D476): the
//! expected and injected tones a case declares, the signals the harness
//! generates, and the analysis of a recorded capture. Everything here is
//! pure: 32-bit float stereo at [`RATE`], interleaved left, right.
//!
//! Per channel, the analysis checks the tone's start window, duration
//! (within [`DURATION_TOLERANCE`]), frequency (Goertzel, within 0.5 %),
//! peak (within 0.25 dB), that it is not the other channel's tone, the
//! silence around it and that it has no gaps. It returns relations only
//! (`left 1000 Hz: ok`), as D241 asks.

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
    /// The tones expected in the sink's monitor, at most one per channel.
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

/// Check one channel against its expected tone; `other` is the other
/// channel's expected tone, if any. Returns the relation lines and whether
/// all held.
fn check_tone(x: &[f32], t: &Tone, other: Option<&Tone>) -> (Vec<String>, bool) {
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
    let onset = ms(start);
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

/// Analyse an interleaved capture against the expected tones. A channel
/// without a tone must be silent when any tone is expected.
pub fn analyse(samples: &[f32], expect: &[Tone]) -> Analysis {
    let mut a = Analysis { lines: Vec::new(), ok: true, onsets: Vec::new() };
    if expect.is_empty() {
        return a;
    }
    for c in [Channel::Left, Channel::Right] {
        let x = channel(samples, c);
        match expect.iter().find(|t| t.channel == c) {
            Some(t) => {
                let other = expect.iter().find(|o| o.channel != c);
                let (lines, ok) = check_tone(&x, t, other);
                a.lines.extend(lines);
                a.ok &= ok;
                if let Some((start, _)) = segment(&x, t.hz, t.peak) {
                    a.onsets.push((c, start));
                }
            }
            None => {
                let loud = x.iter().filter(|v| v.abs() >= SILENCE).count();
                if loud == 0 {
                    a.lines.push(format!("{}: silent: ok", c.name()));
                } else {
                    a.lines.push(format!("{}: {loud} samples reach -60 dBFS on a channel declared silent", c.name()));
                    a.ok = false;
                }
            }
        }
    }
    a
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
    fn silence_has_no_tone() {
        let a = analyse(&vec![0f32; ms_frames(1000) * 2], &pair());
        assert!(failing(&a, "left 1000 Hz", "no tone found"), "{:?}", a.lines);
        assert!(analyse(&[], &[]).ok, "nothing expected, nothing checked");
    }
}
