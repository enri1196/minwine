//! `cargo xtask private-sink --dir DIR [--seconds N]`: D470's owned PipeWire
//! instance (null sinks, no hardware monitor, no D-Bus) for a game run that
//! must be heard by a recorder only, never by the user (D815).
//!
//! - The instance starts in `DIR/pw` (replaced). `DIR/env` then lists the
//!   variables a process needs to join it, one `KEY=VALUE` per line; a
//!   headless compositor started with the same `XDG_RUNTIME_DIR` shares
//!   its runtime directory.
//! - `pw-record` records the monitor of `minwine-test-sink`, the
//!   instance's default sink, from the start.
//! - It runs until `DIR/stop` exists or `N` seconds (default 600) pass.
//!   Then the recorder and the instance stop by their exact PIDs, and it
//!   writes `DIR/sink.wav` (32-bit float stereo, 48000 Hz) and
//!   `DIR/stats.txt`: the duration, then each second's RMS and peak per
//!   channel in dBFS.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::loopback::{self, Instance, Recorder};
use crate::tone;
use crate::util::{self, Result};

/// A level below this is shown as silence.
const FLOOR_DB: f64 = -120.0;

fn db(x: f64) -> f64 {
    if x <= 0.0 { FLOOR_DB } else { (20.0 * x.log10()).max(FLOOR_DB) }
}

/// Per second of interleaved stereo `samples` at [`tone::RATE`]: the RMS and
/// the peak of the left and right channels, in dBFS.
pub fn per_second(samples: &[f32]) -> Vec<[f64; 4]> {
    let frames = tone::RATE as usize;
    samples
        .chunks(frames * 2)
        .map(|s| {
            let mut sum = [0f64; 2];
            let mut peak = [0f64; 2];
            for f in s.as_chunks::<2>().0 {
                for c in 0..2 {
                    let v = f64::from(f[c]);
                    sum[c] += v * v;
                    peak[c] = peak[c].max(v.abs());
                }
            }
            let n = (s.len() / 2).max(1) as f64;
            [db((sum[0] / n).sqrt()), db(peak[0]), db((sum[1] / n).sqrt()), db(peak[1])]
        })
        .collect()
}

/// The statistics file for `samples`.
pub fn stats(samples: &[f32]) -> String {
    let frames = samples.len() / 2;
    let mut s = String::new();
    let _ = writeln!(s, "# cargo xtask private-sink (D815): the monitor of minwine-test-sink");
    let _ = writeln!(
        s,
        "format: 32-bit float, 2 channels, {} Hz; {frames} frames, {:.3} s",
        tone::RATE,
        frames as f64 / f64::from(tone::RATE)
    );
    let _ = writeln!(s, "second\tleft_rms_db\tleft_peak_db\tright_rms_db\tright_peak_db");
    for (i, r) in per_second(samples).iter().enumerate() {
        let _ = writeln!(s, "{i}\t{:.1}\t{:.1}\t{:.1}\t{:.1}", r[0], r[1], r[2], r[3]);
    }
    s
}

/// A WAV file of interleaved stereo 32-bit float `samples` at
/// [`tone::RATE`].
pub fn wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 4) as u32;
    let rate = tone::RATE;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes()); // WAVE_FORMAT_IEEE_FLOAT
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 8).to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for v in samples {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}

pub fn run(args: &[String]) -> Result<()> {
    let usage = || "usage: private-sink --dir DIR [--seconds N]".to_string();
    let mut dir: Option<PathBuf> = None;
    let mut seconds = 600u64;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--dir" => dir = Some(PathBuf::from(it.next().ok_or_else(usage)?)),
            "--seconds" => seconds = it.next().and_then(|s| s.parse().ok()).ok_or_else(usage)?,
            _ => return Err(usage()),
        }
    }
    let dir = dir.ok_or_else(usage)?;
    let dir = if dir.is_absolute() { dir } else { std::env::current_dir().map_err(|e| e.to_string())?.join(dir) };
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for f in ["stop", "ready", "env", "sink.f32", "sink.wav", "stats.txt"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    if let [first, ..] = loopback::missing_tools().as_slice() {
        return Err(format!("private-sink: {first} is not on PATH"));
    }
    let mut inst = Instance::start(&dir.join("pw"), &dir.join("logs"), "private-sink")?;
    let recorder = match Recorder::start(&inst, loopback::SINK, true, &dir.join("sink.f32")) {
        Ok(r) => r,
        Err(e) => {
            inst.stop();
            return Err(e);
        }
    };
    let mut env = String::new();
    for (k, v) in inst.env_set() {
        let _ = writeln!(env, "{k}={v}");
    }
    util::write(&dir.join("env"), &env)?;
    util::write(&dir.join("ready"), "")?;
    println!("private-sink: ready; join it with the variables in {}", dir.join("env").display());
    let start = Instant::now();
    while !dir.join("stop").exists() && start.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let (rec_stop, samples) = recorder.stop();
    let inst_stop = inst.stop();
    let samples = samples?;
    write_outputs(&dir, &samples)?;
    let leaked = rec_stop.leaked.len() + inst_stop.leaked.len();
    println!(
        "private-sink: stopped after {:.0} s; {} s recorded in {}{}",
        start.elapsed().as_secs_f64(),
        samples.len() / 2 / tone::RATE as usize,
        dir.join("sink.wav").display(),
        if leaked == 0 { String::new() } else { format!("; {leaked} leaked process(es) killed") }
    );
    Ok(())
}

fn write_outputs(dir: &Path, samples: &[f32]) -> Result<()> {
    std::fs::write(dir.join("sink.wav"), wav(samples)).map_err(|e| format!("{}: {e}", dir.display()))?;
    util::write(&dir.join("stats.txt"), &stats(samples))?;
    let _ = std::fs::remove_file(dir.join("sink.f32"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_per_second_and_the_wav_header() {
        // One second of a full-scale square wave on the left, silence on the
        // right, then half a second of half-scale on both.
        let mut s = Vec::new();
        for i in 0..tone::RATE {
            s.push(if i % 2 == 0 { 1.0 } else { -1.0 });
            s.push(0.0);
        }
        for _ in 0..tone::RATE / 2 {
            s.extend([0.5, -0.5]);
        }
        let p = per_second(&s);
        assert_eq!(p.len(), 2);
        assert!(p[0][0].abs() < 0.01 && p[0][1].abs() < 0.01 && p[0][2] == FLOOR_DB);
        assert!((p[1][0] + 6.02).abs() < 0.01 && (p[1][3] + 6.02).abs() < 0.01);
        let w = wav(&s);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([w[20], w[21]]), 3);
        assert_eq!(u32::from_le_bytes([w[24], w[25], w[26], w[27]]), 48000);
        assert_eq!(w.len(), 44 + s.len() * 4);
        assert!(stats(&s).contains("72000 frames, 1.500 s"));
    }
}
