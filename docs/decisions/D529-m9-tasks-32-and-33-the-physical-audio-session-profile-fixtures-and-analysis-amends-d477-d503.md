# D529. M9 Tasks 32 and 33: the physical audio session's profile, fixtures and analysis (amends D477, D503)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D530, D531
- **Superseded by:** —

**Decision.** The supervised physical session of D477 item 3 and D503
item 3 runs as a new `m9-check` profile, `physical-audio`, which runs only
with `--allow-physical-audio` and the names of the sink and the source:

```sh
cargo xtask m9-check --profile physical-audio --allow-physical-audio \
  --sink alsa_output.pci-0000_0e_00.6.analog-stereo \
  --source alsa_input.pci-0000_0e_00.6.analog-stereo
```

Before anything plays, it checks the user's session read-only and refuses
to run unless the setup is right. It plays an independent reference
signal through the cable, then two new tone fixtures under minwine, one
per task: `m9_wasapi_physical` (Task 32, WASAPI on the default render
endpoint) and `m9_waveout_physical` (Task 33, waveOut on `WAVE_MAPPER`).
Each is recorded from the analog input with `pw-record` and judged by a
physical variant of D476's analysis. It uses relative levels, calibrated
on the reference, in place of D476's absolute peak. No stream it starts
leaves anything in WirePlumber's state, and the profile checks that by
hashing that state before and after the run. With `--rehearse`, the same
flow runs inside an owned `audio-loopback` instance instead, for
development. The user changed the cable on 2026-11-29 (item 1); the rest
was decided by the implementing agent within D477 and D503.

**1. The cable and the ports (the user's answer, 2026-11-29).** The
cable runs from the front headphone jack into the rear line input, not
from the rear line-out as D477 item 3 says. The user unplugs their
headphones for the few minutes of the session. Jack detection reports
the cable as headphones, so the sink's active port stays
`analog-output-headphones`, and the user changes no output setting. The
user selects Line In (`analog-input-linein`) as the source's port for
the session and switches back to the rear microphone afterwards. So the
preflight requires these active ports by default:
- `--sink-port`, default `analog-output-headphones`;
- `--source-port`, default `analog-input-linein`.

Both are arguments, as are the node names. No node name is built into the
logic. The node names of the developer's desktop (Realtek ALC1220 on the
Ryzen HD Audio Controller) appear only in the command above and in the
task records.

The headphone amplifier drives a line input. Its level depends on the
headphone volume, which the user sets, so a moderate headphone volume is
recommended (around 30 to 50 %). The analysis does not depend on an
absolute level. Its levels verdict (item 5) reports a clipped,
distorted, too loud or too weak path before any fixture runs, so the user
can adjust the volumes and run again.

**2. Why a profile.** It mirrors `physical-desktop` (D241). It never runs
unattended: without `--allow-physical-audio` (or `--rehearse`) the profile
is absent and every result is `not-run`. Its cases declare it in
`case.txt`, and it writes D241's `results.json`, `environment.json` and
`commands.jsonl` like every other profile. A dedicated subcommand would
duplicate the case runner, the result schema and the selection.
`--sink` and `--source` are required, and these options are refused with
any other profile. `--rehearse` takes no node names and needs no
`--allow-physical-audio`, because it never joins the user's session.

**3. The fixtures.** `m9_wasapi`, `m9_wasapi_session` and `m9_waveout`
find `minwine test sink` by its friendly name under minwine, and fail
without it. `m9_waveout`, `m9_wasapi_activate` and `m9_wasapi_fixed` also
need the harness's hotplug and default changes. `m9_audio_service` needs
the owned instance's named nodes and its microphone feed. None of them can
run unmodified in the user's session. Changing their sources would also
drop the `native-windows` claims they hold (D521). `m9_playsound` does
not depend on a name, but its tone is PlaySound's rather than a waveOut
stream's. Its timing checks have never met real hardware. So the session
uses two small new fixtures, each self-checking, with documented calls
only, the default device only and no device name:
- `m9_wasapi_physical` (Task 32). COM on an MTA thread,
  `GetDefaultAudioEndpoint(eRender, eConsole)`, shared mode,
  event-driven:
  - tone A is left 880 Hz at 0.5 for 600 ms, in the mix format (32-bit
    float, D484);
  - tone B is right 1320 Hz at 0.25 for 600 ms, from a 44100 Hz 16-bit
    stereo client through `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`.
- `m9_waveout_physical` (Task 33, D503: through `WAVE_MAPPER`):
  - tone A is left 440 Hz at 0.5 for 600 ms, 44100 Hz 16-bit stereo;
  - tone B is right 770 Hz, written at 0.5 with
    `waveOutSetVolume(0x80008000)` on its handle, so it plays at 0.25,
    for 600 ms, 48000 Hz 16-bit stereo.

Each WASAPI client waits 100 ms after its padding reaches 0 before it
calls `Stop` and releases. The first version stopped and released at
once, and its `audio-loopback` run lost the last 1154 frames (24 ms) of
tone B, the converted client. That is more than one device buffer.
Windows plays what the engine has already read, so this is left to
Task 32 to check as a possible difference (`Stop` or `Release` dropping
what SDL's converter holds); the fixture does not depend on it.

Both cases also declare `audio-loopback`, as a release profile, so every
automated run checks them in the owned instance, where the default is
`minwine test sink`. A new `case.txt` key, `physical-evidence =
<folder>`, names the evidence folder of a `physical-audio` case. It is
required with that profile and refused without it.

**4. The run.** Each step records the source while something plays:
- *Preflight.* It is read-only and runs before anything plays. It needs
  `pactl`, `pw-record` and `pw-cat` on `PATH`. `LC_ALL=C` keeps
  `pactl`'s output unlocalized. It asks `pactl get-default-sink`,
  `pactl list sinks`, `pactl list sources` and `pactl list sink-inputs`,
  each bounded to 5 s. It refuses to run when:
  - the sink is not the default sink;
  - the sink's or the source's active port is not the required one;
  - an active port reports `not available` (nothing plugged in);
  - the sink or the source is muted;
  - another program's uncorked stream plays to the sink;
  - WirePlumber's state does not settle within 10 s (see item 6).

  The report goes to `preflight.txt`. It holds what was found: the
  ports, their availability, the volumes and the base volumes as `pactl`
  prints them. These are evidence only; nothing is changed. A refusal
  plays nothing and files nothing under `docs/`.
- *A step* (the reference, or one case):
  1. `pw-record --raw` (f32, stereo, 48000 Hz, `tone::RATE`) starts on
     the source (`--target <source>`).
  2. Once its file holds data, 1000 ms of lead-in pass, which gives the
     noise floor.
  3. Then the player or minwine starts.
  4. The recorder runs for the case's `audio-record-ms`, plus 500 ms of
     latency slack, plus D476's 1000 ms margin.
  5. It is stopped by its exact PID (SIGTERM, then SIGKILL after 5 s), as
     in `loopback.rs`. Its process group's leftovers are killed by exact
     PID.
- *The reference* plays before the fixtures. `pw-cat` plays left 1000 Hz
  and right 1500 Hz, both at 0.5, together for 1000 ms, into the sink
  (`--target <sink>`). This is a stream D477 item 3 did not list; this
  entry adds it (it amends D477). It is a stream like the fixture's, to
  the output the user selected, and it is independent of the code under
  test. It gives each channel's gain, the levels verdict and a check of
  the path, before minwine is judged. If it fails, no fixture runs.
- *The fixtures* run through the conformance runner, with the display
  variables removed and `PIPEWIRE_PROPS` set (item 6). minwine's SDL
  connects as a PipeWire client to the default output, as in any other
  run. The case clock's start windows are moved by the lead-in. They open
  50 ms earlier, for the error of the capture's time origin, and close
  500 ms later, for the latency of a real device.
- *Duration:* about 2 s of preflight, about 4 s of reference, about 10 s
  per fixture, and 5 s of state settling at the end. That is under a
  minute, plus the build of `cli` and the staged guest programs.

**5. The physical analysis** (`xtask/src/tone.rs`, `analyse_physical`).
D476 item 5's checks are kept where an analog path can meet them; the
absolute ones become relative.
- *Noise floor.* The largest RMS of any 10 ms window of the lead-in,
  from 100 ms to its end, over both channels. The silence threshold is
  twice that (+6 dB), and never below 1e-5 (-100 dBFS), so a digital
  path (the rehearsal) is judged too.
- *Segmentation, onset window, duration (one SDL device buffer) and
  frequency (Goertzel, 0.5 %)* are unchanged. The amplitude used for
  segmentation and gaps is measured: √2 times the largest RMS of a 10 ms
  window.
- *Gaps.* As D476 item 5, relative to the measured amplitude.
- *Swap.* As D476 item 5.
- *Crosstalk.* Over each tone's span, the other channel's amplitude at
  the tone's frequency (Goertzel) must be 40 dB or more below the tone.
- *Silence.* Outside every tone's span, with 20 ms kept clear at each
  edge, no 10 ms window may exceed the threshold.
- *Purity.* At least 0.99 of the tone's interior energy must lie at its
  frequency, which bounds THD+N to -20 dB. This catches clipping and
  distortion that a peak check would miss.
- *Level, replacing the absolute peak.* The amplitude is √2 times the
  interior's RMS, which noise disturbs less than a peak does. The
  reference sets each channel's gain: measured amplitude over declared
  peak. Each fixture tone's amplitude must be within ±1.0 dB of its
  declared peak times its channel's gain. That is the relative check:
  tone A at 0.5 against tone B at 0.25 is 6.02 dB through the same path,
  and a channel's gain is taken from the same channel. The analog path
  (DAC and ADC on one codec clock, a flat line band at these frequencies)
  stays well inside that limit. D476's 0.25 dB still applies in the
  owned instance.
- *Levels verdict* (`levels:` lines), from the reference:
  - *clipped*: a sample at or above 0.99;
  - *distorted*: purity below 0.99;
  - *too loud*: the reference's amplitude above 0.89 (-1 dBFS) on a
    channel, since it plays at the fixtures' highest peak;
  - *too weak*: the weakest declared peak of the selected cases, times
    the channel's gain, less than 40 dB above the noise floor.

  The verdict says which volume to change: "lower the headphone volume
  or the line-in level", or "raise" them. Clipping and weakness are
  checked in every step, not only in the reference.
- *Output.* `results.json` stays deterministic (D241): passing lines are
  relations (`left 880 Hz: ok`), and failing lines name the relation that
  broke. The measured relations go to `<step>-analysis.txt` as evidence
  only. They are the level in dB against the reference's gain, the
  signal-to-noise ratio, the crosstalk, the purity, and the onset on the
  recording's clock. They are never an API answer (D468).

**6. Nothing left in WirePlumber's state.**
- *What WirePlumber stores.* WirePlumber 0.5's `node/restore-stream`
  hooks store a stream's volume, mute and channel map in the
  `stream-properties` state file, and its target when the `default`
  metadata names one. They skip a stream whose properties hold
  `state.restore-props = false` and `state.restore-target = false`,
  respectively. The same properties stop a stored volume for a
  "minwine" key from being applied to the fixture's stream. This was
  read in `/usr/share/wireplumber/scripts/node/state-stream.lua`
  (WirePlumber 0.5.19, the installed copy).
- *The recorder and the reference player.* Both get
  `-P '{ node.dont-reconnect = true state.restore-props = false
  state.restore-target = false }'`, and both target their node by name.
  `pw-cat`'s manual documents `-P` as "extra stream properties".
- *minwine.* minwine's process gets `PIPEWIRE_PROPS='{
  state.restore-props = false state.restore-target = false }'`.
  `pipewire(1)` (PipeWire 1.6.11, installed) documents `PIPEWIRE_PROPS`
  as adding "extra properties to a stream or filter". minwine forces
  SDL's PipeWire driver with no fallback (`sys::sdl::audio`). The pinned
  SDL 3.4.20 creates its stream with `pw_stream_new_simple`
  (`src/audio/pipewire/SDL_pipewire.c`) and sets neither property itself.
  The rehearsal proved it end to end (item 7).
- *The hash check.* The tool lists `$XDG_STATE_HOME/wireplumber` (default
  `~/.local/state/wireplumber`) with each file's name, size,
  modification time and SHA-256:
  - before the run, every 2 s until two snapshots agree. If they still
    differ after 10 s, the run is refused as "still being written", for
    instance just after the user changed a port. The owned instance's
    WirePlumber writes `stream-properties` for its null sinks just after
    it starts, so the rehearsal needs this wait too;
  - after the last stream, 5 s later, which leaves time for WirePlumber's
    delayed save (its timeout default was not read from source).

  Any change fails `host:wireplumber-state`, which names the files but
  not their contents. A change the user made during the run fails too.
  That is conservative. The listing goes to `wireplumber-state.txt`.

**7. The rehearsal** (`--rehearse`). It starts an owned instance (D470)
and runs the same steps inside it:
- the recorder takes the monitor of `minwine test sink`
  (`stream.capture.sink`);
- the reference plays into that sink, and the fixtures play to it as the
  default;
- the state watched is the instance's own `state/wireplumber`;
- there is no preflight of ports (null sinks have none).

The rehearsal files nothing under `docs/`. It is how the tool was
tested. With every property in place, the instance's WirePlumber wrote
nothing. Three control runs, each with properties removed, made it write
`stream-properties`:
- without any of them;
- without `PIPEWIRE_PROPS` alone, which shows that it reaches SDL's
  stream;
- without the `-P` properties of `pw-record` and `pw-cat` alone.

The task record has the commands.

**8. Evidence.** A run that got past the preflight (something played)
takes the next free number `r<N>`, shared by both folders. It is filed
whole, whether it passed or failed. A failed run keeps its number (as
the native runs do). For each case, the run is filed to
`<physical-evidence>/r<N>/` (`docs/m9-evidence/task32-physical/r<N>/`
and `task33-physical/r<N>/`), with:
- `preflight.txt`;
- `reference-analysis.txt`;
- `wireplumber-state.txt`;
- `m9-check-results.json`, `m9-check-environment.json` and
  `m9-check-commands.jsonl`;
- `captures-SHA256SUMS.txt`;
- for each of the folder's cases, `<case>-stdout.txt`,
  `<case>-stderr.txt` and `<case>-analysis.txt`.

The raw captures (f32, about 2 MB each) stay under
`target/m9/task-05/check/physical-audio/`, with their hashes filed. D470
rules out committing raw captures.

**Amends.**
- *D477 item 3:*
  - the cable runs from the headphone jack (item 1);
  - a reference stream joins the fixture's (item 4);
  - the streams carry properties that keep WirePlumber's state untouched
    (item 6);
  - `pactl` reads the session before the run (item 4).

  Its prohibitions all stand. The tool never starts, stops, signals or
  reconfigures `pipewire`, `pipewire-pulse` or `wireplumber`. It changes
  no default, volume, profile, port or route. It loads no module, and it
  creates or destroys no sink or source. It never uses `pkill`, `killall`
  or a process name.
- *D503 item 3:* Task 33's tone is `m9_waveout_physical`'s, through
  `WAVE_MAPPER`. Its evidence goes to `task33-physical/r<N>/`.

**Rules out.**
- Running the physical profile without `--allow-physical-audio` and the
  user present.
- Changing any setting of the user's session to make the run pass.
- Judging an analog path by an absolute peak.
- Running a claimed fixture with a changed source.
- Committing raw captures.
- A run in the user's session that leaves WirePlumber's state changed and
  reports a pass.
