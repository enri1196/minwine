//! `cargo xtask input-delay`: how long a key, a button and a motion of the
//! mouse take to reach a program
//! (`docs/plans/wayland-without-sdl-tasks.md`, T02).
//!
//! `input_delay.exe` waits in GetMessageW on a headless sway and writes a
//! letter for each input message it gets. Here a virtual keyboard and pointer
//! send one event at a time, and the time runs from just before the event is
//! written to the compositor until the letter arrives. So it includes sway's
//! part and a write through a pipe, which are the same for every build.
//!
//! The pauses between events differ, so that they fall evenly on all parts of
//! a poll's period and never in step with it.

use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::bench;
use crate::probe::Probe;
use crate::util::Result;
use crate::wayland::{self, KeyEvent, Keyboard, PointerHold};

const TITLE: &str = "minwine input delay";
const READY: Duration = Duration::from_secs(30);
const SETTLE: Duration = Duration::from_secs(2);
/// An event that takes longer is lost.
const LOST: Duration = Duration::from_secs(2);
const LIMIT: Duration = Duration::from_secs(10);

/// What is sent, and the letters of the messages it makes: the window's own,
/// then WM_INPUT's.
#[derive(Clone, Copy, Debug)]
enum Event {
    Key,
    Button,
    Motion,
}

const EVENTS: [(Event, [(char, &str); 2]); 3] = [
    (Event::Key, [('k', "WM_KEYDOWN"), ('K', "WM_INPUT, key")]),
    (Event::Button, [('b', "WM_LBUTTONDOWN"), ('B', "WM_INPUT, button")]),
    (Event::Motion, [('m', "WM_MOUSEMOVE"), ('M', "WM_INPUT, motion")]),
];

/// The pause before event `n`: 20 ms and a part of 16 ms, spread evenly by
/// the golden ratio, so any number of events covers the period of a poll.
fn pause(n: u32) -> Duration {
    Duration::from_secs_f64(0.020 + 0.016 * (f64::from(n) * 0.618_033_988_75).fract())
}

/// When each of `wanted` first arrives, as a time after `sent`.
fn arrivals(rx: &Receiver<(char, Instant)>, sent: Instant, wanted: [char; 2]) -> Result<[f64; 2]> {
    let mut at = [None; 2];
    while at.contains(&None) {
        let left = LOST.saturating_sub(sent.elapsed());
        let (letter, when) =
            rx.recv_timeout(left).map_err(|_| format!("input-delay: {wanted:?}: only {at:?} arrived"))?;
        if let Some(i) = wanted.iter().position(|w| *w == letter) {
            at[i].get_or_insert(when.saturating_duration_since(sent).as_secs_f64() * 1e3);
        }
    }
    Ok(at.map(|v| v.expect("arrived")))
}

fn line(message: &str, mut ms: Vec<f64>) -> String {
    ms.sort_by(f64::total_cmp);
    let q = |q| bench::quantile(&ms, q);
    format!("{message}\t{:.2}\t{:.2}\t{:.2}\t{:.2}\n", q(0.0), q(0.5), q(0.99), q(1.0))
}

struct Devices {
    keyboard: Keyboard,
    pointer: PointerHold,
}

impl Devices {
    /// The event, or what undoes it, so that the next one is new again.
    fn send(&mut self, event: Event, on: bool) -> Result<()> {
        let key = wayland::key_code("a").expect("a key of the keymap");
        match event {
            Event::Key => self.keyboard.send(&[KeyEvent::Key(key, on)], Duration::ZERO, LIMIT),
            Event::Button => self.pointer.button(0x110, on, LIMIT),
            Event::Motion => self.pointer.motion(if on { 8.0 } else { -8.0 }, 0.0, LIMIT),
        }
    }
}

pub fn run(root: &Path, samples: u32) -> Result<()> {
    if samples == 0 {
        return Err("input-delay: --samples needs at least 1".into());
    }
    let probe = Probe::new(root, "input-delay", "input_delay")?;
    // Before the program, whose seat then has both from the start.
    let socket = probe.sway().socket();
    let mut devices =
        Devices { keyboard: Keyboard::hold(&socket, LIMIT)?, pointer: wayland::hold_pointer(&socket, LIMIT)? };
    let mut program = probe.launch(&[], &[], Stdio::piped())?;
    let mut stdout = program.0.stdout.take().expect("piped");
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut bytes = [0u8; 256];
        while let Ok(n @ 1..) = stdout.read(&mut bytes) {
            let now = Instant::now();
            for b in &bytes[..n] {
                let _ = tx.send((char::from(*b), now));
            }
        }
    });
    let ready = |(c, _)| if c == 'r' { Ok(()) } else { Err(format!("input-delay: the program wrote {c:?}")) };
    rx.recv_timeout(READY)
        .map_err(|_| format!("input-delay: not ready; logs: {}", probe.dir.display()))
        .and_then(ready)?;
    std::thread::sleep(SETTLE);
    if !probe.has_window(TITLE)? {
        return Err("input-delay: the compositor has no window".into());
    }
    // Into the window's middle: the pointer's first place is not known.
    devices.pointer.motion(-10_000.0, -10_000.0, LIMIT)?;
    devices.pointer.motion(400.0, 300.0, LIMIT)?;
    let mut text = format!(
        "# {samples} events of each kind: ms from the event's request to the message\n\
         message\tleast\tmedian\t99th percentile\tmost\n"
    );
    let mut all = String::from("message\tms\n");
    let mut n = 0;
    for (event, messages) in EVENTS {
        let letters = messages.map(|(letter, _)| letter);
        let mut ms: [Vec<f64>; 2] = Default::default();
        for _ in 0..samples {
            for on in [true, false] {
                n += 1;
                std::thread::sleep(pause(n));
                while rx.try_recv().is_ok() {}
                let sent = Instant::now();
                devices.send(event, on)?;
                if on {
                    let at = arrivals(&rx, sent, letters)?;
                    for (i, v) in at.into_iter().enumerate() {
                        ms[i].push(v);
                        let _ = writeln!(all, "{}\t{v:.3}", messages[i].1);
                    }
                }
            }
        }
        for ((_, name), ms) in messages.iter().zip(ms) {
            text.push_str(&line(name, ms));
        }
    }
    crate::util::write(&probe.dir.join("samples.tsv"), &all)?;
    probe.finish("input-delay", &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pauses_fall_evenly_on_an_8_ms_poll() {
        let mut quarters = [0; 4];
        let mut at = 0.0;
        for n in 0..400 {
            at += pause(n).as_secs_f64() * 1e3;
            quarters[(at.rem_euclid(8.0) / 2.0) as usize] += 1;
        }
        assert!(quarters.iter().all(|q| (70..=130).contains(q)), "{quarters:?}");
    }

    #[test]
    fn arrivals_take_the_first_of_each_letter_and_skip_others() {
        let (tx, rx) = channel();
        let t = Instant::now();
        for (c, ms) in [('m', 1), ('K', 2), ('K', 5), ('k', 3)] {
            tx.send((c, t + Duration::from_millis(ms))).unwrap();
        }
        let at = arrivals(&rx, t, ['k', 'K']).unwrap();
        assert!((at[0] - 3.0).abs() < 1e-6 && (at[1] - 2.0).abs() < 1e-6, "{at:?}");
        drop(tx);
        assert!(arrivals(&rx, t, ['k', 'K']).is_err());
    }

    #[test]
    fn a_line_has_the_least_the_median_and_the_percentile() {
        assert_eq!(line("x", vec![3.0, 1.0, 2.0]), "x\t1.00\t2.00\t2.98\t3.00\n");
    }
}
