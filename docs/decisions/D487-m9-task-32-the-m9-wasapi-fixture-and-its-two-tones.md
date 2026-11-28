# D487. M9 Task 32: the m9_wasapi fixture and its two tones

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D517
- **Superseded by:** —

**Decision.** `tests/guest-progs/m9_wasapi.c` is slice 4's self-checking
fixture, case `tests/conformance/m9_wasapi` under the `audio-loopback`
profile (D470, D476), `oracle = no`. It reaches WASAPI through COM only
(ole32 loaded at run time, as `m9_mmdevice`), never through operation 114
or SDL. It checks the relations D483 to D486 decided; xtask's independent
capture checks two tones that reached `minwine test sink`: one written by
a 48000 Hz float client, then one by a 44100 Hz 16-bit client through
`AUTOCONVERTPCM`. No xtask key is added: D476's keys already describe
one tone per channel, so the two clients play on different channels.

**Why self-checking.** Wine's mmdevapi is not Windows', and the native
probe has not run (D477 item 2). The program checks only what
Microsoft's pages state and what D483 to D486 decided; points those
entries mark "to check" are checked as minwine's decision, never as
Windows' behaviour, and the case's header says so.

**The families.** Each prints `<family>: ok` or `FAIL <family> <detail>`
(the first failure's detail), then `m9 wasapi: pass|fail`; the exit code
is the failures (at most 255). Names, pointers, times and counts are
compared, never printed (D241's deterministic output).
- *activate.* The sink is found by FriendlyName and is the render
  default. `Activate` gives IAudioClient; `QueryInterface` gives
  IAudioClient2 and IAudioClient3 on the same object.
- *format.* `GetMixFormat` twice gives two fresh blocks (different
  pointers) with D484 item 1's fields, each freed with `CoTaskMemFree`;
  NULL is `E_POINTER`. `IsFormatSupported`: the mix format `S_OK` with
  NULL; ADPCM `AUDCLNT_E_UNSUPPORTED_FORMAT` with NULL; 44100 Hz 16-bit
  stereo `S_FALSE` with a fresh closest match at the mix rate and
  channels; exclusive mode `AUDCLNT_E_UNSUPPORTED_FORMAT`; NULL format,
  NULL closest in shared mode and a bad mode refused.
- *initialize.* Before `Initialize` the eight methods answer
  `AUDCLNT_E_NOT_INITIALIZED`; `GetDevicePeriod` works, with the minimum
  at most the default, and NULL for both is `E_POINTER`. Exclusive mode
  is `AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED`, 44100 Hz without
  `AUTOCONVERTPCM` `AUDCLNT_E_UNSUPPORTED_FORMAT` and leaves the client
  uninitialised, the loopback flag `E_INVALIDARG`; then the mix format
  succeeds, and a second `Initialize` is `AUDCLNT_E_ALREADY_INITIALIZED`.
  The buffer holds at least two periods (D483 item 5) and a 200 ms request
  at least 9600 frames; the latency is positive. An event-driven client's
  `Start` without an event is `AUDCLNT_E_EVENTHANDLE_NOT_SET`, NULL is
  `E_INVALIDARG`, and a client without the flag answers
  `AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED`.
- *buffer.* D485's sequence: `GetService` refusals (NULL out, a capture
  client on a render endpoint, an unknown IID, a slice 5 service), then
  too large, zero frames (the pointer untouched), release without get,
  get twice, release more, bad flags, a partial silent release of 8 of 16
  frames (padding 8), NULL `ppData`, `Reset` (`S_OK`, padding 0) and
  `Reset` again (`S_FALSE`).
- *tone.* One client in the mix format, event-driven, with a duration of
  0 (the page's way). Left channel volume 0.5 through IAudioStreamVolume
  (`SetChannelVolume`, read back by `GetChannelVolume` and
  `GetAllVolumes`; an index past the count, a level of 1.5, a wrong count
  and NULL refused). The buffer is filled, `Start` is called, and the
  program then waits on its event and refills the free space until it has
  written 600 ms of left 880 Hz at peak 1.0 with a silent right channel;
  then it waits for the padding to drain. Every wait must end with the
  event within 2 s; at least three quarters of the wakes must find the
  padding below what the last refill left (data were taken: an event
  wake, not a timer). `Start` again and `Reset` while running are
  `AUDCLNT_E_NOT_STOPPED`. The clock, read at every wake: the frequency is
  `nAvgBytesPerSec`; the position never decreases, never passes the
  frames written, and is a whole number of frames; its QPC value lies
  between the program's `QueryPerformanceCounter` readings around the
  call, give or take 1 ms (D471). IAudioClock2's `GetDevicePosition`
  answers `AUDCLNT_S_POSITION_STALLED` before `Start` and `S_OK` after.
  After the drain: `Stop` `S_OK`, again `S_FALSE`, the position frozen
  across 50 ms and equal to the frames written, `Reset` `S_OK` and the
  position 0.
- *convert.* A second client, 44100 Hz 16-bit stereo with
  `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`, event-driven, plays right
  1320 Hz at peak 0.25 for 600 ms with a silent left channel, the same
  way. Its clock frequency is 44100 × 4.
- *release.* With a render client and a clock taken, the program's last
  IAudioClient `Release` answers a non-zero count; the render client still
  works (`GetBuffer` of 0 and a silent release); releasing the services
  frees everything, and `DllCanUnloadNow` is then `S_OK` (no notification
  worker in this program, D481).

**The case.** `profiles = audio-loopback`, `release-profiles =
audio-loopback`, and:
- `audio-record-ms = 6000`;
- `audio-tone = left 880 0.5 600 0..2500`: the volume of 0.5 halves the
  written 1.0, so the measured peak checks IAudioStreamVolume
  independently;
- `audio-tone = right 1320 0.25 600 600..4500`: after the first tone's
  600 ms, its drain and the second client's set-up;
- each channel must be silent outside its tone (D476 item 3), which
  checks that each client's other channel stayed silent and that no
  channel was swapped. The frequency checks the 44100 Hz client's rate
  conversion; the duration and gap checks its event-driven refill.
- `stderr-has` the slice 5 restriction line (D486 item 1), and
  `stderr-lacks` any `mmdevapi:` line (no pending status reached).

**Rules out.**
- Judging the sound in the guest (D476: xtask's capture judges it).
- A timer-paced refill.
- Printing a time, count, pointer or name.
