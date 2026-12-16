# D552. M9 Task 34: validation and evidence

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D553, D554, D562, D898
- **Superseded by:** —

**Decision.** Task 34's evidence is a self-checking tone fixture in the
`audio-loopback` profile, a native observation probe, FAudio's own
upstream test program built unmodified, stress cases for the voice and
engine lifecycle, and a provenance check of what is linked and shipped.
Physical playback is Task 48's (D530 item 1). Each native run, push and
download waits for the user's yes in the chat (D503's practice). Recorded
before any code of the task.

**1. `m9_xaudio2`** (validation matrix row 34): a guest program and its
conformance case, profile `audio-loopback`, `oracle = no` (Wine's XAudio2
is not Windows'), self-checking.
- Tones through source → submix → mastering voice, recorded from the test
  sink's monitor and judged by xtask's tone analysis (`audio-tone` keys,
  `xtask/src/tone.rs`, D470, D476), as `m9_waveout` does: at least one
  tone per channel through the output matrix, one with a voice volume
  below 1, one with a frequency ratio other than 1 (its pitch checked by
  the analysis' frequency), and one from a 44100 Hz source into a 48000 Hz
  mastering voice.
- The callback order and the thread identity: the program records its
  callbacks (kind, arguments, calling thread) and checks them against the
  relations the native probe's `callbacks` family showed (one engine
  thread, never the program's own thread, OnBufferStart before
  OnBufferEnd, OnLoopEnd per loop, OnStreamEnd after the last
  OnBufferEnd, the engine callbacks around each pass), never against
  timings.
- Once the program passes natively, the case claims `native-windows`
  under D521 (its `stderr-has` and `stderr-lacks` lines stay; a native
  replay skips them).

**2. `m9_xaudio2_probe`** (`tests/guest-progs/m9_xaudio2_probe.c`): an
observation-only program in `m9_wasapi_probe`'s style (kernel32 is its
only import; xaudio2_9, ole32 and the rest resolved at run time;
`observe` lines; each family in its own thread, at most 60 s, its own
watchdog where a call may hang; no address, pid, thread id, device name
or ID). It is run natively through `.github/workflows/m9-inherit-windows.yml`
(`programs=m9_xaudio2_probe`), on a plain runner and on a runner with the
pinned virtual audio driver (`audio=vbcable`, D511). Its families settle
D549's and D550's points marked "to check (probe, ...)". Its outputs go
unedited to `docs/m9-evidence/task34-xaudio2-probe-r<N>-windows/`, and the
entries that apply them are recorded after each run and before their code.
It has no conformance case, as `m9_wasapi_probe` and `m9_winmm_probe` have
none.

**3. FAudio's upstream test program**, `tests/xaudio2.c` of FAudio 26.11
(commit `0c423758079863fc3044ba26dd00fc89c41f469e`, zlib, with its
`FAudio_compat.h`), used unmodified and with its provenance recorded:
- (a) built on the host against the pinned FAudio core (D550 item 3) and
  run as evidence of the native library itself, as minwine links it;
- (b) if feasible, built unmodified as a Windows program against
  llvm-mingw's `xaudio2.h` and run under minwine against `xaudio2_9.dll`,
  and natively. Feasibility (whether the program builds that way
  unmodified, and whether it needs anything outside D549's scope) is
  checked in its own slice; if it is not feasible, the slice records why
  and (a) stands alone.

**4. Stress.** Repeated source voice creation and destruction while other
voices play (hundreds of cycles, bounded by a timeout), and DestroyVoice
and IXAudio2 Release from inside callbacks (D550 item 7): no deadlock, no
callback to a destroyed voice's callback object afterwards, and no fault.
These run in `audio-loopback` and as host tests over the runtime's tables.

**5. Provenance check** (an xtask check): `libFAudio-core.a` holds exactly
the objects of D550 item 3's 14 sources of the pinned FAudio archive,
compiled by FAudio's CMake; no object is a Wine XAudio2 wrapper or any
source outside that list; and the guest `system32` ships `xaudio2_9.dll`
only among XAudio2's DLLs (no `xaudio2_7.dll`, `xaudio2_8.dll`,
`x3daudio1_7.dll`, `xapofx1_5.dll` or other XAudio2-family DLL).

**6. Native runs.** Each native run of the probe or of `m9_xaudio2` needs
the user's explicit yes, as does each push it needs. The physical session
(a real output device) is Task 48's, which inherits the task's tone.

**What this rules out.**
- A mock or an API return as evidence of sound.
- Expected values made up instead of taken from Windows or the analysis.
- Editing FAudio's test program to make it pass.
- Native runs, pushes or downloads without the user's yes.
