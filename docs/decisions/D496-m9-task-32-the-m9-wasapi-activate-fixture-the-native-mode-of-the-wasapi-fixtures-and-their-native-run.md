# D496. M9 Task 32: the m9_wasapi_activate fixture, the native mode of the WASAPI fixtures and their native run

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D503, D507, D512, D516, D517
- **Superseded by:** —

**Decision.** Slice 6 adds the self-checking guest program
`m9_wasapi_activate` with its case under the `audio-loopback` profile
(D470, D476, D491, D495), `oracle = no`, for D493 and D494. It also gives
`m9_mmdevice`, `m9_wasapi`, `m9_wasapi_capture`, `m9_wasapi_session` and
`m9_wasapi_activate` a *native mode*, so that they can run on Windows
through `.github/workflows/m9-inherit-windows.yml` with `audio=scream` as
native evidence, next to the probe's run. Nothing is run natively in this
slice: each push and each run needs the user's yes (D477). Taken by the
agent within Task 32's instructions and slice 6's brief.

**1. `m9_wasapi_activate`.** Like the other WASAPI fixtures (D487, D492) it
reaches mmdevapi through COM and `GetProcAddress` only (ole32 and
mmdevapi loaded at run time), prints relations, never names, pointers,
times, counts or pids, and prints `<family>: ok` or `FAIL <family>
<detail>`, then `m9 wasapi activate: pass|fail`; the exit code is the
failures (at most 255). D493's and D494's "to check" points are checked
as minwine's decisions, and the case's header says so. The families:
- *call:* a NULL path, IID, handler or operation pointer is `E_POINTER`,
  `*activationOperation` NULL, and the handler is never called nor kept.
- *complete:* the render default with IAudioClient: `S_OK` and an
  operation; one completion within 3 s and no second one 300 ms later; on
  a thread other than the caller's, in the MTA (`CoGetApartmentType`
  inside the handler, the page's "worker thread in the COM Multi-threaded
  Apartment"); inside the handler `GetActivateResult` gives `S_OK`, a
  result of `S_OK` and an interface. A `GetActivateResult` made right
  after the call answers `E_ILLEGAL_METHOD_CALL` with both outputs
  untouched, or (if the completion already came) `S_OK`; after the
  completion it answers `S_OK` twice with the same object, NULL pointers
  `E_POINTER`. The operation answers IUnknown (the same pointer) and
  IMarshal, and `E_NOINTERFACE` for another IID; the handler's reference
  count is back to the program's own once the operation is released.
- *paths:* the lower-case render GUID, the capture GUID and the SWD path
  built from the test sink's `GetId` all give a client (the fixed one
  initializes on its endpoint); the same SWD path in upper case too; refused, each completing once with no
  interface: `bogus` and an empty string (`E_NOTFOUND`), the bare endpoint
  ID, the SWD path with the capture class, the render GUID without braces
  (`E_NOTFOUND`), and `VAD\Process_Loopback` (`E_INVALIDARG`).
- *interfaces:* IAudioClient2 and IAudioClient3 give the one object;
  IAudioSessionManager, IAudioEndpointVolume and an unknown IID are
  `E_NOINTERFACE`.
- *params:* `VT_EMPTY` and AUDIOCLIENT_ACTIVATION_PARAMS with
  `AUDIOCLIENT_ACTIVATION_TYPE_DEFAULT` give a client; the process-loopback
  type, an unknown type, a size of 8, NULL data and `VT_I4` are
  `E_INVALIDARG`.
- *capture:* a client from the capture GUID initializes event-driven in
  the mix format, starts, and delivers a packet with frames within 2 s.
- *follow* (D494): a client from the render GUID, event-driven in the mix
  format, plays tone A (left 880 Hz at 0.5, 500 ms) on `minwine test
  sink`. The program then polls `GetDefaultAudioEndpoint` until the
  default is `minwine hotplug sink` (the harness's `audio-default`),
  waits 500 ms and plays tone B (left 660 Hz at 0.5, 500 ms): the padding
  drains to 0 there (the hotplug sink consumes it), but none of it may
  reach `minwine test sink`, which xtask's check of the left channel's
  silence outside tone A shows. Then the harness removes the hotplug sink
  (the default device goes) and sets `minwine test sink` again; the
  program polls until the default is the test sink, waits 500 ms and plays
  tone C (right 1320 Hz at 0.25, 500 ms), which xtask must find. Through
  both moves every `GetCurrentPadding` answers `S_OK` (never
  `AUDCLNT_E_DEVICE_INVALIDATED`), the events keep coming, and the clock's
  position never decreases.

The case: `audio-record-ms = 12000`, `audio-tone = left 880 0.5 500
0..2500`, `audio-tone = right 1320 0.25 500 6500..11000`, `audio-hotplug =
add 3000`, `audio-default = hotplug 3500`, `audio-hotplug = remove 6000`,
`audio-default = test 6500`; `stderr-has` the process-loopback restriction
line (D493 item 6) and `stderr-lacks` any `mmdevapi:` line.

**2. The native mode.** A program finds out where it runs from combase:
minwine's combase exports the private `minwine_com_set_pump` (D320), and
Windows' combase does not. Natively (`observe native yes` is printed
first):
- the render and capture endpoints are the defaults (`eConsole`), not
  `minwine test sink` and `minwine test mic`, which only the profile's
  instance has; a program with no endpoint of a flow it needs prints
  `<family>: skipped native no-default-<render|capture>` for those
  families;
- every failed check also prints its own line, `differs <family> <what>
  got <x> want <y>`, as it happens, not only the family's first: natively a
  failure *is* the evidence, a difference between Windows and a minwine
  decision (or the fixture's reading of a page). The run job makes no
  verdict, and the exit code stays the failure count;
- the families that depend on the harness print `<family>: skipped native
  (needs the audio-loopback harness)`: the injected-tone analysis of
  `m9_wasapi_capture`, the `follow` family of `m9_wasapi_activate`, and the
  checks that name the harness's endpoints. Tones are still played
  (nothing records them natively; the `audio-tone` checks are xtask's).
- `m9_wasapi_hotplug` has no native mode: it waits for the harness's
  hotplug sink, so it is not part of the native run.

Under minwine nothing changes: the programs still require the profile's
named endpoints, and a missing one is a failure, not a native run.

**3. The native run, prepared, not run.** The workflow already takes the
programs as its `programs` input and the device as `audio`, so it is not
edited, and Scream's pin rules (D477 item 2, `docs/dependencies.md` §1e)
stay as they are. The commands go into Task 32's execution record. In
order, each after the user's yes and a push of the commits:
1. r1, the probe on a plain runner (`audio=none`).
2. A `scream` run: while `SCREAM_ZIP_SHA256` is `UNPINNED` it checks the
   blob ids, prints the archive's SHA-256 and stops by design; the user
   pins that value in the workflow and in §1e, and the run keeps its
   number and evidence (claude.md, "Filing evidence").
3. r2 with Scream: the probe and the five fixtures with a native mode in
   one run, `audio=scream`.
Each run's output is filed unedited under
`docs/m9-evidence/task32-wasapi-probe-r<N>-windows/` (the probe, D477) and
`docs/m9-evidence/task32-wasapi-r<N>-windows/` (the fixtures); a case
names its folder with `windows-evidence` only after that. Windows' answers
to the "to check" points come from the probe's lines, not from the
fixtures' `differs` lines, which only show where a fixture's relation
does not hold on Windows; each is then settled by a new decision.

**Rules out.**
- A native run, a push or a workflow dispatch without the user's yes.
- A fixture that silently switches to native mode under minwine.
- Reading the fixtures' native output as Windows' answer to a "to check"
  point without the probe's line.
- Judging the played sound in the guest (D476): the following tones are
  xtask's.
