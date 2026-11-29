# D510. M9 Task 33: MIDI and waveOut answers without a device, from native runs r1 to r3 (amends D499, D503, D505)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D513
- **Superseded by:** —

**Decision.** minwine's `winmm.dll` now exports D499's 19 midiOut and
midiStream functions and all 23 waveOut functions, each answering as the
native runs show Windows answering where no device answers: no MIDI device
ever (D499 item 3), and, until Task 33's waveOut device slice, no wave
device. The answers' logic is in `crates/winmm` (`mme`, `text`), host
tested. Every export takes Windows' ordinal. The probe gains a few lines
for the next run, and a new self-checking fixture, `m9_winmm_nodevice`,
checks the answers. This is Task 33's slice 3, taken by the agent within
the task's instructions, D499 item 3 ("each answer to check against the
probe") and D504 (waveOut work before Task 32 is [DONE]); D509 records the
time functions from the same runs.

**The evidence.** Runs r1, r2 and r3 of `m9_winmm_probe` (D509 names
them; `docs/m9-evidence/task33-winmm-probe-r<N>-windows/`): their `dlls`,
`midi`, `wave-nodevice` and `wave-errors` families are identical in the
three runs. A line is cited as "r1 `<name>`". The runner has one MIDI
device, the in-box synthesizer (r1 `midi-numdevs 1`, `midi-caps-w-0 0 mid=1
pid=27 tech=7`), and no wave device (`wave-numdevs 0`). So, as D499 item 3
anticipated, the MIDI answers without a device come from the first ID past
the count (`numdevs`) and from NULL and bogus handles; the waveOut answers
are Windows' own with no device.

Microsoft Learn pages re-read on 2026-11-28 (mmeapi.h): midiOutGetDevCapsW
(updated 2024-11-20), midiOutOpen, midiStreamOpen, midiOutLongMsg
(2024-02-22), midiOutGetErrorTextW (2024-11-20), waveOutOpen,
waveOutUnprepareHeader, waveOutGetVolume, waveOutGetErrorText (2024-02-22)
and waveOutGetDevCapsW (2025-10-31).

**1. The order of the checks, common to both families.** Windows checks
the caller's pointers and headers before the device or the handle, and
answers with the device ID's error when a handle argument is not a handle
but a function also takes a device ID:
- *Capabilities* (`midiOutGetDevCaps*`, `waveOutGetDevCaps*`): a size of 0
  answers `MMSYSERR_NOERROR` and copies nothing, for any ID (r1
  `midi-caps-w-size0-numdevs 0`; both pages: "If cbmoc is zero, nothing is
  copied"); then a NULL structure `MMSYSERR_INVALPARAM` (11) for any ID
  (`midi-caps-w-null-numdevs 11`); then an ID that names no device
  `MMSYSERR_BADDEVICEID` (2), also with 4 bytes (`midi-caps-w-size4-numdevs
  2`). The wave run had no device to show the size and NULL answers
  (`wave-devices skipped`), so waveOut takes MIDI's order, **to check**.
  Which comes first for NULL with size 0 is not observed; minwine answers
  the size, as the pages put it.
- *Error texts* (`waveOutGetErrorTextW/A`, `midiOutGetErrorTextW`): a size
  of 0 answers `MMSYSERR_NOERROR` and writes nothing (r1 `errtext-size-0 0
  untouched`, and the pages); a NULL buffer `MMSYSERR_INVALPARAM`
  (`errtext-null 11`, `errtext-midi-null 11`); a code with no text
  `MMSYSERR_BADERRNUM` (9); otherwise the text, cut to the size less one
  and always NUL-terminated (`errtext-size-1 0` empty, `errtext-size-5 0 A
  de`). Whether a code with no text writes anything is not observed (the
  probe's buffer was already zero): minwine writes nothing, **to check**
  (item 8).
- *Headers*: `midiOutLongMsg` and `waveOutWrite` check the header first: an
  unprepared one answers `MIDIERR_UNPREPARED` (64) and `WAVERR_UNPREPARED`
  (34) even with a NULL or bogus handle (r1 `midi-handle-null-long 64`,
  `wave-handle-null-write 34`); `waveOutUnprepareHeader` of a header that
  is not prepared answers `MMSYSERR_NOERROR` before looking at the handle
  (`wave-handle-null-unprepare 0`, `-bogus-unprepare 0`; the page:
  "Unpreparing a buffer that has not been prepared has no effect, and the
  function returns zero"). `midiOutPrepareHeader`, `midiOutUnprepareHeader`,
  `midiStreamOut` and `waveOutPrepareHeader` check the handle first
  (`midi-handle-*-prepare 5`, `-unprepare 5`, `-stream-out 5`,
  `wave-handle-*-prepare 5`). A NULL header or a size below the structure's
  (MIDIHDR 112 bytes, WAVEHDR 48, as the SDK packs them) is not observed;
  minwine answers `MMSYSERR_INVALPARAM` (the midiOutLongMsg page's "The
  specified pointer or structure is invalid") at the header step, **to
  check**.
- *Handle or device ID* (`midiOutSetVolume`, `waveOutGetVolume`,
  `waveOutSetVolume`, `waveOutMessage`): a value that is not a handle is
  taken as a device ID, so NULL is device 0 and a bogus value an ID out of
  range: `MMSYSERR_BADDEVICEID` (r1 `midi-handle-bogus-setvolume 2`,
  `midi-setvolume-id-numdevs 2`, `wave-handle-null-getvolume 2`,
  `wave-handle-*-setvolume 2`, `wave-handle-*-message 2`,
  `wave-getvolume-id-0 2 0xcccccccc`, `-mapper 2`, the value untouched).
  On the runner NULL reached its synthesizer, device 0, which has no volume
  (`midi-handle-null-setvolume 6`, `midi-setvolume-id-0 6`); minwine has no
  device 0, so it answers 2 there.
- *Every other handle call* answers `MMSYSERR_INVALHANDLE` (5) for NULL and
  bogus handles: `midiOutShortMsg`, `midiOutReset`, `midiOutClose`,
  `midiStreamPause`, `midiStreamRestart`, `midiStreamStop`,
  `midiStreamProperty`, `midiStreamClose` (`midi-handle-*`), and
  `waveOutReset`, `waveOutPause`, `waveOutRestart`, `waveOutBreakLoop`,
  `waveOutGetPosition`, `waveOutGetPitch`, `waveOutSetPitch`,
  `waveOutGetPlaybackRate`, `waveOutSetPlaybackRate`, `waveOutGetID`
  (`wave-getid-null-handle 5`) and
  `waveOutClose` (`wave-handle-*`).

**2. MIDI (amends D499 item 3).** No MIDI device, ever:
- `midiOutGetNumDevs` 0.
- Capabilities of any ID, `MIDI_MAPPER` included, after item 1's size and
  NULL steps: `MMSYSERR_BADDEVICEID`. On the runner the mapper and device 0
  answered (`midi-caps-w-mapper 0`), because a device existed; Windows with
  no wave device answers `WAVE_MAPPER` with `MMSYSERR_BADDEVICEID`
  (`wave-caps-mapper 2`), and minwine answers the MIDI mapper the same way
  with no MIDI device: an analogy, **to check** on a Windows without a
  synthesizer, which the hosted runner is not.
- `midiOutOpen`: a NULL `phmo` is `MMSYSERR_INVALPARAM`
  (`midi-open-null-handle 11`); `CALLBACK_WINDOW` with a value that is not
  a window is `MMSYSERR_INVALPARAM` before the device
  (`midi-open-bad-window 11` with the out-of-range ID); otherwise
  `MMSYSERR_BADDEVICEID` with `*phmo` set to NULL (`midi-open-numdevs 2
  null`), an unknown callback type included (`midi-open-bad-flag 2`). The
  window test is user32's `IsWindow`, loaded on first need (D500 item 7).
  Whether `*phmo` is written when the window is refused is not observed:
  minwine writes NULL whenever it fails with a non-NULL `phmo`. The runner's
  device 0 and mapper answered `MMSYSERR_ERROR` (`midi-open-0 1 null`):
  its synthesizer could not open without a wave device; minwine has no
  device to try. `MIDIERR_NODEVICE`, which the page names for the mapper,
  was not seen.
- `midiStreamOpen`: a NULL `puDeviceID`, and `cMidi` other than 1, are
  `MMSYSERR_INVALPARAM` before the device (`midi-stream-open-null-id 11`,
  `-cmidi0 11`, `-cmidi2 11`, with the mapper, which would otherwise have
  answered 1); a NULL `phms` is `MMSYSERR_INVALPARAM` (the page; not
  observed); the window test as for `midiOutOpen` (not observed for
  streams); otherwise `MMSYSERR_BADDEVICEID` with `*phms` NULL
  (`midi-stream-open-numdevs 2 null`). Windows also changes `*puDeviceID`
  when it fails (`id-changed`, for every ID tried); the probe did not print
  the new value, so minwine leaves it untouched, a recorded difference
  **to check** (item 8).
- Handle calls as item 1. `midiOutGetErrorTextW` as item 1 with the MIDI
  texts (item 4). Their status is `partial`, "no MIDI device", as D499
  item 3 says.

**3. waveOut without a device.** All 23 exports answer as r1 to r3 show
Windows answering with no wave device, and the answers are built on a
device count and a handle table that the device slice fills:
- `waveOutGetNumDevs` 0 (`wave-numdevs 0`).
- Capabilities: item 1; with no device every ID is `MMSYSERR_BADDEVICEID`:
  `WAVE_MAPPER`, 0, the count, the count + 1 and 0xFFFFFFFE
  (`wave-caps-*`).
- `waveOutOpen`: a NULL format, or a NULL `phwo` without
  `WAVE_FORMAT_QUERY`, is `MMSYSERR_INVALPARAM` before the device
  (`wave-open-null-format 11`, `-null-handle 11`); otherwise, with or
  without `WAVE_FORMAT_QUERY` and whatever the flags (0x20, 0x40, 0x8000,
  0x60000, 0x70000 and 0x80000000 answered the same), `MMSYSERR_BADDEVICEID`
  with `*phwo` NULL (`wave-open-*`, `wave-open-query-*`,
  `wave-open-flag[-query]-*`). Callback targets are not checked here: the
  runs had no device to show where Windows checks them (`cb-bad-*` were
  skipped); the device slice decides them from evidence with a device.
- Volume, message and handle calls: item 1.
- `waveOutGetErrorTextW` and `waveOutGetErrorTextA`: item 1 with the wave
  texts (item 4); the ANSI text is the same characters (`errtext-wave-a-*
  same-as-w`).
- What changes with a device is the device slice's (D500, D501): the count,
  numbered IDs and the mapper, real handles. Until then their status is
  `partial`, "no wave device yet". Under minwine every profile answers
  without a device for now, the `audio-loopback` one included.

**4. The texts.** The 33 texts are Windows' own, taken from r1's
`errtext-*` lines (identical in r2 and r3): `MMSYSERR` 0 to 20 for both
families (21 has none, `errtext-wave-w-21 9`); `WAVERR` 32 to 35 for wave
only (36 has none); `MIDIERR` 64 to 71 for MIDI only (72 has none); every
other code tried (96, 97, 98, 255, 1000, and a family's codes in the other
family) is `MMSYSERR_BADERRNUM`. They are compiled into `crates/winmm`
(`text`), from evidence, not from Wine (D1).

**5. Exports and ordinals (amends D505 item 1).** Windows' `winmm.dll`
table starts at 2 and has 181 slots with 180 names in alphabetical order
(r1 `exports-winmm 2 181 180`, `export-winmm <n> <name>`). As for mmdevapi
(D507 item 5), minwine's exports take Windows' ordinals: the time functions
(134, 137 to 143), the 19 MIDI functions (69 to 92) and the 23 waveOut
functions (160 to 182). minwine's table starts at 69; the other names stay
absent (invariant 5).

**6. Profiles.** The new fixture runs in `no-display`. Its answers hold
whether or not a device exists where they are about out-of-range IDs,
bogus or NULL handles, headers and texts; the answers about device 0 and
the mappers are checked only when the count is 0, so the fixture stays
true when the device slice gives the `no-display` and `audio-loopback`
profiles wave devices through the user's or the owned PipeWire. Under
minwine the MIDI count is always 0 (D499). Natively the synthesizer makes
the MIDI count 1, and those checks are skipped there.

**7. The fixture `m9_winmm_nodevice`** (`oracle = no`, `no-display`,
D496's native mode as D506 item 3 gives it): families `midi` (count,
capabilities, opens, stream opens, the handle calls), `wave` (the same for
waveOut) and `text` (every code of item 4 for the three text functions,
the size and NULL answers). It checks only what r1 to r3 show, and calls
nothing Windows was not seen to answer without a fault (D507 item 6's
rule): no NULL header, no NULL out pointer that the probe did not pass.
It imports only functions minwine's winmm exports, so that no call
reaches a fail-closed thunk.

**8. The probe for the next run (amends D503).** New lines, each printing
what the runs left open: `period-end-max+1-never` and
`period-end-ffffffff-never` (an end past `wPeriodMax` without a begin);
`event-set-and-pulse-fires` (which action SET with PULSE takes);
`midi-stream-open-<b>-id` (what `*puDeviceID` became: `same`, `zero`,
`mapper`, `numdevs`, a small number, or `other`);
`midi-open-bad-window-handle` (`*phmo` after the window refusal);
`errtext-bad-fill` (the buffer after a code with no text); and
`errtext-size0-null`, `midi-caps-w-size0-null` (NULL with size 0). The
probe stays observation only (D503).

**Still to check:** the MIDI mapper without any MIDI device; the waveOut
size and NULL answers of capabilities with a device; NULL and short
headers; the window test of `midiStreamOpen`; the item 8 lines; everything
with a wave device (the device slice).

**Rules out.**
- A MIDI device, a fake synthesizer or a MIDI open that succeeds (D499).
- A waveOut device count above 0 before the device slice's mmdevapi path.
- Texts from anywhere but the native runs.
- A fixture check of an answer no run has shown, presented as Windows'.
