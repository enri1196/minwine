# D499. M9 Task 33: scope, the waveOut and time subset, MIDI without a device, and PlaySound

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D510, D518
- **Superseded by:** —

**Decision.** Task 33 provides every `waveOut*` export, all five callback
modes, the seven time functions and `mmsystemGetVersion` in a new guest
`winmm.dll`. It also answers the `midiOut*`/`midiStream*` calls that the
selected targets import as a Windows machine with no MIDI device answers,
and it plays PCM WAV data through `PlaySound` and `sndPlaySound` within the
bounds below, in its last slice. waveIn, mixer, aux, joy, mci and mmio stay
`POST`. The user chose this on 2026-11-28, answering question Q1 of the
slice 0 orientation (Task 33's execution record;
`target/m9/task-33/orientation.md`), before any code. D500 to D503 record
the user's other answers of the same day.

**Context.** Rule `winmm-wave-timers` of `docs/m9-scope-rules.tsv` gave
Task 33 36 `winmm.dll` rows (23 waveOut, 7 time, the five PlaySound forms,
`mmsystemGetVersion`), all `later`, `missing`, `M9-bounded`. The other 173
winmm rows were `POST`. winmm.dll is a known DLL (`docs/known-dlls.txt`),
so today every import of it is a fail-closed thunk that ends the process
when called (`crates/loader/src/thunks.rs`). The import tables of the
selected targets (D242, read with `llvm-objdump -p` from Task 22's copies,
nothing run; `target/m9/task-33/logs/s1-target-winmm-imports.log`) show
that both games' music paths call midiOut/midiStream functions:
- `openttd.exe` 15.3: midiOutOpen, midiOutClose, midiOutGetNumDevs,
  midiOutGetDevCapsW, midiOutShortMsg, midiOutLongMsg,
  midiOutPrepareHeader, midiOutUnprepareHeader, midiOutReset;
- `chocolate-doom.exe` 3.1.1: midiOutGetDevCapsA, midiOutGetErrorTextW,
  midiOutGetNumDevs, midiOutPrepareHeader, midiOutUnprepareHeader,
  midiStreamOpen, midiStreamClose, midiStreamOut, midiStreamProperty,
  midiStreamRestart, midiStreamStop;
- `chocolate-doom-setup.exe`: midiOutGetDevCapsA, midiOutGetNumDevs;
- the bundled `SDL2_mixer.dll`: midiOutPrepareHeader,
  midiOutUnprepareHeader, midiOutSetVolume, midiStreamOpen,
  midiStreamClose, midiStreamOut, midiStreamPause, midiStreamProperty,
  midiStreamRestart, midiStreamStop.
The bundled `libfluidsynth-3.dll` imports midiIn functions; they stay
`POST` (MIDI input is not part of this subset).

**1. waveOut.** All 23 waveOut rows:
- the five callback modes, `CALLBACK_NULL`, `CALLBACK_FUNCTION`,
  `CALLBACK_EVENT`, `CALLBACK_WINDOW` and `CALLBACK_THREAD`;
- the open flags `WAVE_FORMAT_QUERY`, `WAVE_MAPPED`, `WAVE_FORMAT_DIRECT`
  and `WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE`;
- loops (`WHDR_BEGINLOOP`, `WHDR_ENDLOOP`, `dwLoops`) and
  `waveOutBreakLoop`;
- a real volume (`waveOutGetVolume`/`waveOutSetVolume`, D500 item 5);
- pitch and playback rate answered as Windows answers them (the probe's
  `pitch-*` and `rate-*` lines; Windows' audio engine is expected to clear
  `WAVECAPS_PITCH` and `WAVECAPS_PLAYBACKRATE` and refuse with
  `MMSYSERR_NOTSUPPORTED`, **to check**);
- `waveOutMessage` limited to the documented driver messages (device
  interface and function instance ID queries, the preferred-device and
  console voice-communication queries); any other message answers as the
  probe shows Windows answering, **to check**.

**2. Time.** `timeBeginPeriod`, `timeEndPeriod`, `timeGetDevCaps`,
`timeGetSystemTime`, `timeGetTime`, `timeSetEvent`, `timeKillEvent` (D502)
and `mmsystemGetVersion`.

**3. MIDI without a device.** Task 33 owns exactly the 19 rows the targets
import (the union above):
- midiOut: `midiOutClose`, `midiOutGetDevCapsA`, `midiOutGetDevCapsW`,
  `midiOutGetErrorTextW`, `midiOutGetNumDevs`, `midiOutLongMsg`,
  `midiOutOpen`, `midiOutPrepareHeader`, `midiOutReset`,
  `midiOutSetVolume`, `midiOutShortMsg`, `midiOutUnprepareHeader`;
- midiStream: `midiStreamClose`, `midiStreamOpen`, `midiStreamOut`,
  `midiStreamPause`, `midiStreamProperty`, `midiStreamRestart`,
  `midiStreamStop`.

They answer as Windows answers on a machine with no MIDI output device:
`midiOutGetNumDevs` 0; `midiOutGetDevCaps*` for device 0 and for
`MIDI_MAPPER` the error Windows gives (expected
`MMSYSERR_BADDEVICEID`); `midiOutOpen` and `midiStreamOpen` the error
Windows gives with no device (expected `MMSYSERR_BADDEVICEID` or
`MIDIERR_NODEVICE`) with the handle written as Windows writes it; every
call on a handle (none can exist) `MMSYSERR_INVALHANDLE`;
`midiOutGetErrorTextW` Windows' texts. Each answer is **to check** against
the probe's `midi-*` lines (D503). Nothing pretends to succeed: no open
ever succeeds, so no program can believe a synthesizer exists. Their
status in `api/status.txt` is `partial` once the code exists (until then
`missing`), with the reason "no MIDI device: answers as Windows without
one". A real synthesizer, MIDI input and the other midiOut/midiStream
exports stay `POST`.

Why this subset: with the rows `POST`, a target that starts its music
reaches a fail-closed thunk and ends. "No MIDI device" is a real Windows
state that both games handle by playing without music, and it fails
visibly rather than terminating.

The probe may not see a Windows without a MIDI device: Windows normally
has the in-box Microsoft GS Wavetable Synth. Whether the hosted runner has
it is part of what the probe records (`midi-numdevs`). If it does, the
no-device answers are taken from the out-of-range device ID (the first ID
past the count) and from bogus handles, which Windows answers through the
same checks, and the difference "minwine has no synthesizer" is recorded.

**4. PlaySound, bounded, in the last slice.** `PlaySound`, `PlaySoundA`,
`PlaySoundW`, `sndPlaySoundA` and `sndPlaySoundW` play PCM WAV (RIFF
`WAVE` with a PCM or IEEE float `fmt ` chunk) from memory (`SND_MEMORY`), a
file (`SND_FILENAME`) or a resource (`SND_RESOURCE`) over the same waveOut
path (`WAVE_MAPPER`), with `SND_SYNC`, `SND_ASYNC`, `SND_LOOP`,
`SND_NOSTOP`, `SND_PURGE` and `SND_NODEFAULT`. Aliases (`SND_ALIAS`,
`SND_ALIAS_ID`, a name resolved through `HKCU\AppEvents\Schemes`) answer
as the probe shows Windows answering (minwine seeds no sound scheme);
**to check**. Compressed WAV data is refused as D501 refuses compressed
formats.

**5. Stays `POST`.** waveIn (only bundled libraries import it, for
backends used when WASAPI fails), midiIn, the other midiOut and midiStream
exports, mixer, aux, joy, mci, mmio, the driver functions, gfx and the WOW
and `*32Message` entries.

**6. The ledger.** A rule `winmm-midi-no-device` (owner T33, family
`winmm-midi-no-device`) is added to `docs/m9-scope-rules.tsv` ahead of
the catch-all `POST` rule, with an exact name list (first match wins), and
the ledger is regenerated with `docs/m9-ledger.awk`. Before: T33 36 rows,
`POST` 17,804. After: T33 55 rows, `POST` 17,785; the 19 rows move from
`POST`/`post-M9` to `T33`/`M9-bounded`, every other row unchanged (Task
33's execution record, slice 1).

**Rules out.**
- A MIDI open that succeeds, a fake device count or fake capabilities.
- Making waveIn, mixer, aux, joy, mci or mmio part of M9 without a new
  entry.
- Disabling the targets' music in their scripts to avoid the thunk (D242's
  scripts stay as they are).
- PlaySound of compressed data through a codec of minwine's own.
