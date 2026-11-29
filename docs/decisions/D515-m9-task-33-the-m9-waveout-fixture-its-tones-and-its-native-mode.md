# D515. M9 Task 33: the m9_waveout fixture, its tones and its native mode

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D520
- **Superseded by:** —

**Decision.** waveOut with devices (D513, D514) is checked by a
self-checking fixture, `m9_waveout` (`tests/guest-progs/m9_waveout.c`,
case `tests/conformance/m9_waveout/case.txt`), `oracle = no`, in the
`audio-loopback` profile (D470, D476), with D496's native mode. It is Task
33's waveOut tone fixture that D503 item 3's shared physical session waits
for. Taken by the agent as Task 33's slice 4, as D487 and D496 did for
Task 32's fixtures.

**1. What it checks.** Every expected value is Windows' answer in native
run r4 (D513's evidence), named in the source by its `m9_winmm_probe` line;
the lines marked `[minwine]` check D513's recorded differences (the
formats the audio service cannot carry, the ACM tags on the mapper) and
are only observed natively. Families, in order:
- `devices`: the count, the mapper's and the test sink's capabilities,
  the A form, sizes and NULL, `waveOutMessage` (function instance ID and
  its size, the mapper's empty one, `DRVM_MAPPER_PREFERRED_GET`,
  mappable, unknown messages, an ID past the count);
- `formats`: a `WAVE_FORMAT_QUERY` sample of r4's matrix on the mapper and
  the test device, the extensible `cbSize` 0 case, ADPCM, the
  communications flag, the 9-channel opens, a float open, a 16-byte
  PCMWAVEFORMAT, unknown flags and callback types;
- `tone`, `follow` (item 2);
- `header`: r4's `hdr-*` lifecycle and errors, the zero-length and
  unaligned headers, reset with three queued headers, the closed handle;
- `callbacks`: `CALLBACK_NULL`, `_FUNCTION`, `_EVENT`, `_WINDOW` (a
  message-only window with a message loop) and `_THREAD` (a thread with a
  queue): `WOM_OPEN`, `WOM_DONE` for two played and two reset headers in
  order, `WOM_CLOSE`, the handle, header and instance, the function
  callbacks' threads and their place against the open, reset and close
  returns; the targets nothing refuses and the bogus window;
- `control`: pause before and during play, restart, the `MMTIME` types and
  sizes, a monotonic position exact once done, reset while paused,
  `waveOutGetID`, messages and capabilities through a handle, pitch,
  rate, `waveOutBreakLoop` with no loop;
- `loops`: r4's `loop-*` cases and `waveOutBreakLoop`;
- `volume`: r4's `vol-*` relations through handles, the device ID and the
  mapper, restored to full volume.
Every family plays silence except `tone` and `follow`.

**2. The tones and the harness.** xtask records `minwine test sink`'s
monitor (`audio-record-ms = 11000`):
- `audio-tone = left 440 0.5 600 0..4000`: a 44,100 Hz 16-bit stereo
  stream on `WAVE_MAPPER` writes 600 ms of 440 Hz at 0.5 on the left, the
  right silent, as six 100 ms headers queued at once;
- `audio-tone = right 770 0.25 600 500..5000`: a 48,000 Hz 16-bit stream
  on the test sink's device ID writes 770 Hz at 0.5 on the right with
  `waveOutSetVolume(h, 0x80008000)`, so the session halves it (D513 item
  7);
- `follow`: the harness adds `minwine hotplug sink` (5,000 ms) and makes it
  the default (5,500 ms, D491, D495). Two streams kept busy with silence
  by an event-callback feeder, one on `WAVE_MAPPER` and one on the test
  sink's device ID, run while the program polls `DRVM_MAPPER_PREFERRED_GET`
  until the default is the hotplug sink; the mapper stream then plays left
  330 Hz at 0.5 for 500 ms, which must not reach the test sink (the left
  channel's silence outside its one tone checks it), and both streams must
  keep returning headers (the device stream on the test sink, D497). The
  harness removes the hotplug sink (8,500 ms) and makes the test sink the
  default again (9,000 ms); both streams must still return headers.
The frequencies are distinct from the other audio cases' (660, 880, 990,
1000, 1320, 1500 Hz).

**3. Stderr.** `stderr-has` the two restrictions the format family meets
(`winmm-acm`, `winmm-format`, D513 item 4); `stderr-lacks` any
`minwine[guest]: winmm:` or `mmdevapi:` line.

**4. Native mode (D496 item 2).** Without combase's `minwine_com_set_pump`
the program prints `observe native yes`, takes device 0 as the test device,
prints each failed check as `differs <family> <what> got <x> want <y>`,
prints the `[minwine]` values as `observe` lines and skips `follow`. With
no wave device it prints `observe no-device` and passes. The case claims
no `native-windows` profile until a native run of it is filed.

**5. Where a family cannot run.** The `audio-loopback` profile removes the
display variables, and minwine makes no window without a display, so the
`_WINDOW` delivery is skipped there (`observe callbacks window skipped`);
the bogus-window refusal and the NULL window still run. The window
delivery is the `_THREAD` delivery's `PostMessageW` twin and runs in the
native mode; a profile with both a display and the owned audio sink is
**to check**.

**Rules out.**
- Real audio outside the profile's own PipeWire instance.
- A fixture expectation that no run showed, presented as Windows'.
