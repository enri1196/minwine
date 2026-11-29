# D530. M9: the physical audio session moves to Task 48, with a quiet probe, the rear mic input and no swap verdict on noise (amends D477, D503, D529)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The supervised physical audio session leaves Tasks 32 and
33 and moves to Task 48's release matrix, which already lists "physical
audio and independent loopback capture". Tasks 32 and 33 close without
physical evidence. The `physical-audio` profile, its two fixtures and
D529's rules stay in the tree for Task 48 to run, with three changes made
now:
- the cable goes into the rear microphone jack, so
  `analog-input-rear-mic` is the default `--source-port`;
- a quiet probe must reach the input before anything loud plays;
- the analysis never reports an absent tone as swapped channels.

Runs r1 and r2 of 2026-11-29 had no cable connected. They are recorded
below as what they were.

**1. The session moves to Task 48 (the user's decision, 2026-11-29).**
After runs r1 and r2, the user decided: "No no, we will leave everything
to task 48". So:
- *Tasks 32 and 33* close without physical evidence. This amends D477
  item 3 and D503 item 3, which held the physical tone evidence for these
  tasks. Their completion items on independently captured output are met
  by the `audio-loopback` profile's independent capture (D470, D476) and
  by the native Windows runs. The physical session is no longer a
  condition of either task.
- *Task 48* owns the physical-audio session of D477 item 3, D503 item 3,
  D529 and this entry. Its rules stand: a client of the user's session
  only, nothing reconfigured, the user present. The profile, the fixtures
  `m9_wasapi_physical` and `m9_waveout_physical`, and the evidence folders
  `docs/m9-evidence/task32-physical/` and `task33-physical/` stay as they
  are. Their names keep the tasks whose APIs they exercise, and their run
  numbers continue from r2.

**2. The cable goes into the rear microphone jack (the user's answer,
2026-11-29).** The cable runs from the front headphone jack into the rear
microphone jack, not into Line In as D529 item 1 says. The source's
active port is then `analog-input-rear-mic`, which is the port the user
already uses, so no input setting changes either. The `--source-port`
default becomes `analog-input-rear-mic`. The option stays, for a later
setup with Line In. `--sink-port` keeps its default,
`analog-output-headphones`.

A microphone input differs from a line input in two ways:
- *More gain.* The source's preflight report on 2026-11-29 shows the
  volume at 27 % (-33.69 dB) against a base volume of -60 dB, so the
  input gain is about 26 dB above the codec's unity, before any boost
  stage. A headphone output at 30 to 50 % into it can clip at the
  fixtures' 0.5. D529 item 5's levels verdict already reports a clipped
  or distorted reference before any fixture runs, and names the volume to
  lower. Nothing new is needed.
- *Plug-in bias.* The jack carries a microphone bias voltage. The
  codec's input coupling blocks it from the recording. A DC step or a
  click at plug-in comes before the run, and the lead-in's noise floor
  shows any that remains.

**3. A quiet probe before anything loud (hearing safety).** Jack detection
cannot tell a cable from headphones: both report the headphone port as
`available`. So the preflight passes when the user's headphones are in
the output jack, and D529's reference then plays at 0.5 into them. That
happened in r1 and r2 (item 5). From now on, a probe step runs after the
preflight and before the reference:
- *The probe.* Both channels, 1225 Hz, at 0.01 (-40 dBFS), for 400 ms.
  It is recorded like any other step (`physical::take`, with the 1 s lead-in).
  1225 Hz is 25 Hz from every harmonic of 50 Hz and of 60 Hz, so mains
  hum does not read as the probe. At the user's 49 % headphone volume it
  is 34 dB quieter than the reference heard in r1 and r2: audible as a
  faint beep, not loud.
- *The detection.* On each channel, the amplitude at 1225 Hz (Goertzel,
  as a sine's peak) is measured over 200 ms windows, in 10 ms steps:
  - over the lead-in (from 100 ms), the largest gives the noise at the
    probe's frequency;
  - from the lead-in's end, less D529's 50 ms origin slack, to the
    recording's end, the largest is the probe's level.

  The probe reached the input when, on both channels, its level is at
  least 1e-4 (-80 dBFS) and at least 20 dB above the noise at its
  frequency. 1e-4 is a path gain of -40 dB from the probe's 0.01.
- *Why -40 dB of path gain.* A cable from the headphone output at 30 to
  50 % (about -31 to -18 dB of software volume) into the microphone
  input (about +26 dB) gives a path gain of about -5 to +8 dB: the probe
  arrives at about -45 to -32 dBFS, 35 dB or more above the limit. Into
  a line input (0 dB) the same cable gives -31 to -18 dB, still above
  the limit. The room path from headphones on someone's ears to a desk
  microphone is far weaker. In r1 and r2 the reference at 0.5 (-6 dBFS)
  reached the microphone below the recording's noise at 1000 and
  1500 Hz: below about -95 dBFS narrowband, a path gain under -89 dB.
  That is about 50 dB under the limit. The 20 dB margin over the noise
  at the probe's frequency keeps a noisy input from passing on its own
  noise.
- *When it fails.* The run stops before the reference. The result
  `host:probe` fails, with the message "the quiet probe did not reach the
  input: is the cable connected from the output jack to the input jack?
  (headphones or a microphone plugged in instead hear only this quiet
  tone)". The reference and every case are `not-run`, and nothing loud
  plays. The WirePlumber state check still runs, and the run is filed
  like any run that played something (D529 item 8), with
  `probe-analysis.txt`.
- *Only after the probe passes* may the reference and the fixtures play.
- *The reference's level stays at 0.5.* It sets each channel's gain at
  the fixtures' highest peak, and its "too loud" check (-1 dBFS) catches
  a path that would clip the fixtures before any fixture runs (D529
  item 5). Lowering it would not protect anyone: the fixtures play at
  0.5 anyway. Once the probe passed, a cable is in the jack, not
  headphones. The probe is what protects the listener.
- *The rehearsal* runs the probe too. On the owned null sink's monitor,
  the probe arrives at 0.01 exactly and passes.

**4. No swap verdict on noise.** D529 item 5's swap check compared
Goertzel powers at the two tones' frequencies over the whole channel
before it looked for a tone. On a recording with no tone, both are noise
(and hum harmonics: 1000 and 1500 Hz are the 20th and 30th of 50 Hz),
and one is larger by chance. r1's reference analysis said "holds the
1500 Hz tone declared for right (channels swapped)" on both channels of
a recording with no tone at all. r2, with different noise, happened to
say "no tone found above the noise floor". The physical analysis now
checks in this order, on each channel:
1. *Presence.* A tone is found above the noise floor (as D529: the
   largest 10 ms RMS at least 12 dB above the floor, then segmented), or
   the line is "no tone found above the noise floor".
2. *A tone, not noise.* Over the found span's interior, at least half of
   the energy lies at one frequency (the measured one), or the line is
   "no tone found above the noise floor (a sound, not a tone)". A knock
   or a burst of noise is not a tone. A tone at a wrong frequency still
   reaches the frequency check, and a distorted one the purity check.
3. *Swap.* Only now, and only when at least half of the span's energy
   lies at the other tone's frequency and more than at the tone's own,
   is the line "holds the <hz> Hz tone declared for <channel> (channels
   swapped)".

The `audio-loopback` analysis (`tone::analyse`, D476) is unchanged. Its
path is digital, a channel without a tone is exactly zero there, and
the swap comparison cannot fire on it.

**5. Runs r1 and r2 (2026-11-29): no cable connected.** Both were run in
the user's session with `--source-port analog-input-rear-mic`. Through a
misunderstanding, no cable was connected: the user's headphones were in
the front jack and the user's microphone in the rear jack. The
preflight passed, because jack detection cannot tell headphones from a
cable. The reference (left 1000 Hz, right 1500 Hz, both at 0.5, 1 s)
played into the user's headphones at their 49 % volume, loudly. The
recordings hold only the microphone's noise:
- the noise floor was -48.8 dBFS in r1 and -42.8 dBFS in r2;
- both tones were absent, more than 80 dB below full scale;
- r1's analysis wrongly reported swapped channels (item 4);
- r2's said "no tone found above the noise floor".

In both runs the reference failed, so no fixture ran. They are filed
unedited in `docs/m9-evidence/task32-physical/r1/`, `r2/` and
`task33-physical/r1/`, `r2/`. Neither run is evidence of anything about
the audio path. They show why the probe of item 3 is needed. r1's raw
capture was overwritten by r2's. Its SHA-256 is in r1's
`captures-SHA256SUMS.txt`.

**Amends.**
- *D477 item 3 and D503 item 3:* the physical session is no longer part
  of Tasks 32 and 33. It moves to Task 48, with the same rules (item 1).
- *D529:*
  - item 1: the source port's default is `analog-input-rear-mic` (item 2);
  - item 4: a probe step comes between the preflight and the reference
    (item 3);
  - item 5: the swap check comes after presence and needs a tone at the
    other's frequency (item 4);
  - item 8: `probe-analysis.txt` is filed with the shared files.

  Its other rules stand.

**Rules out.**
- Playing the reference or a fixture in the user's session before the
  quiet probe has reached the input on both channels.
- Reporting swapped channels, or any verdict about a tone, for a channel
  where no tone was found.
- Holding Tasks 32 or 33 open for the physical session.
- Treating r1 or r2 as evidence about the audio path.
