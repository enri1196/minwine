# D522. M9 Task 32: what native run r6 settled, and the cause of m9_wasapi's four differs (amends D519)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D524
- **Superseded by:** —

**Decision.** D519 item 3 attributed `m9_wasapi`'s four remaining
`differs` lines to a client activated after a loopback stream; native run
r6 refutes that. The four lines come from the fixture's own client, on
which six Initialize calls had been refused before the 200 ms Initialize
that succeeded: natively such a client answers `S_OK` to that Initialize
but stays half initialised. Which refusal does it, and how long the state
reaches the next client, is not settled, so minwine's code does not change
(a client stays fully usable after a refused Initialize, as D483 decided):
the state is a recorded difference, to check. The fixture stops checking a
client after refusals: the refusals move to a client of their own, at the
end, whose later answers are observed natively; the probe gets a
`refused-state` family that isolates each refusal. The other points r6
answers are settled below; `m9_wasapi_session` claims its r6 run. Task 32's
slice 11, taken by the agent within the task's instructions and D477
item 2.

Evidence (read, never edited): run r6, 46200099519, `audio=vbcable` (the
same three endpoints as r4 and r5), built from 6fd6c77:
`docs/m9-evidence/task32-wasapi-probe-r6-windows/` (the probe's lines,
cited by name) and `docs/m9-evidence/task32-wasapi-r6-windows/<program>/`
(`m9_wasapi_session` exit 0, `m9_wasapi` exit 4). Microsoft Learn's
"IAudioClient::Initialize" (updated 2025-09-05) was re-read on 2026-11-29.

**1. Settled: Windows agrees.**
- *A loopback stream leaves the next client alone.* On a clean device
  object, on the same IMMDevice right after a loopback client was
  released, and on another IMMDevice object of the endpoint, a 200 ms
  timer-driven client answers the same: Initialize, GetStreamLatency and
  GetService(ISimpleAudioVolume) `S_OK`, GetService(IAudioClockAdjustment)
  `E_INVALIDARG` (`clean-*`, `loopback-then-*`,
  `loopback-then-other-device-*`); `m9_wasapi`'s own `observe
  after-loopback-initialize 0x0`, `-latency 0x0`, `-simplevol 0x0`,
  `-clockadj 0x80070057` say the same. These are minwine's answers for a
  fresh client.
- *Reset on a clean client, twice.* `S_OK` both times
  (`clean-reset-fresh 0x0`, `clean-reset-twice 0x0`, and on the other two
  clients): D519 item 2's rule on a client no refusal touched.
- *The value of a NULL event context.* The session callback gets a pointer
  to GUID_NULL (`sess2-events-null-context-value-null 1`;
  `m9_wasapi_session`'s `observe events-null-context-value-null 0x1`), as
  minwine passes (D519 item 2).
- *The first capture packet's discontinuity.* r6 had one discontinuity and
  every packet 480 frames (`capture-discontinuities 1`,
  `capture-packet-min-max 480 480`): r5's second one was the runner's
  glitch, as D519 said.
- *`m9_wasapi_session` natively.* `m9 wasapi session: pass`, exit 0, no
  `differs` line, with the source unchanged since 6fd6c77: by D521's rule
  the case claims the run
  (`docs/m9-evidence/task32-wasapi-r6-windows/m9_wasapi_session`) and lists
  `native-windows`.

**2. Unchanged: the session event count.** Two `OnSimpleVolumeChanged`
calls per `SetMasterVolume` again (`sess2-events-changed 2`,
`-same-level 2`, `-null-context 2`; `events-simple-before-same-level 0x2`,
`-after-same-level 0x4`). minwine's one event per call stays the recorded
difference of D519 item 2; why Windows calls twice is still not known.

**3. `m9_wasapi`'s four `differs` lines (corrects D519 item 3).** r6 ran
the fixture with no loopback stream before its checked client and the same
four lines came back: `initialize GetStreamLatency got 0x88890004 want 0x0`
(`AUDCLNT_E_DEVICE_INVALIDATED`; `observe stream-latency 0x0` is the value
the fixture had set before the call), `buffer ISimpleAudioVolume (D489)
got 0x88890001 want 0x0`, `buffer a session volume got 0x0 want 0x1` and
`buffer IAudioClockAdjustment (D517) got 0x88890001 want 0x80070057`
(`AUDCLNT_E_NOT_INITIALIZED`). Every other check on that client passed:
Initialize 200 ms `S_OK`, Initialize again `AUDCLNT_E_ALREADY_INITIALIZED`,
the buffer size, SetEventHandle without the flag, Reset, the render client
and its whole sequencing, the padding. What the client had that no clean
client had: six refused Initialize calls first, in this order: exclusive
mode (`AUDCLNT_E_UNSUPPORTED_FORMAT`), stream flag 0x1
(`AUDCLNT_E_INVALID_STREAM_FLAG`), `SRC_DEFAULT_QUALITY` alone and a
negative duration (`E_INVALIDARG`), a NULL format (`E_POINTER`), and 44100
Hz without AUTOCONVERTPCM (`AUDCLNT_E_UNSUPPORTED_FORMAT`). The three runs
read so:
- r4: the same refusals, then the loopback flag accepted on the same
  client; that client gave `0x88890004` and `0x88890001`.
- r5: the same refusals, the loopback flag accepted on the same client,
  that client released, a new client activated at once from the same
  IMMDevice: the new client gave the four lines.
- r6: the same refusals, then 200 ms on the same client: the four lines. A
  client made seconds later (after the tone families, `after-loopback-*`)
  is clean.

So the cause is the state Windows leaves after a refused Initialize, not a
loopback stream. Microsoft documents the hazard without its form: "If the
initial call to Initialize fails, subsequent Initialize calls might fail
and return error code E_ALREADY_INITIALIZED, even though the interface has
not been initialized. If this occurs, release the IAudioClient interface
and obtain a new IAudioClient interface from the MMDevice API before
calling Initialize again." Natively the later Initialize did not fail; it
gave a client half initialised. Not settled, and labelled as inference:
which of the six refusals leaves the state (the probe's `initialize`
family uses a fresh client per call and never re-initialises one, so no
run has isolated a refusal; the exclusive-mode attempt is the one refusal
the probe never makes, a guess only); and whether the state belongs to the
refused client, reaches a client activated right after it (r5) or lasts a
while (r6's later client was clean). minwine keeps D483's rule: a refused
Initialize leaves the client uninitialised and a later Initialize gives a
complete client. A program that follows Microsoft's text never meets the
state, and implementing a half client from three runs that cannot tell its
trigger would be a guess.

**4. The fixture (amends D519 item 3).** `m9_wasapi`'s initialize family
now checks a client no refusal touched (activate, the checks before
Initialize, then Initialize 200 ms). The refused Initialize calls move to a
`refused` part of the initialize family that runs last, after the release
family and before the native loopback observation, on a client of their
own: each refusal's code is still checked (r6 answered every one as
minwine), then that a refused Initialize leaves the client uninitialised,
then Initialize 200 ms and Initialize again. After that, the client's
GetStreamLatency, GetService(ISimpleAudioVolume) and
GetService(IAudioClockAdjustment), and the same of a client activated at
once after it was released, are checked under minwine (minwine's choice of
item 3) and printed natively as `observe refused-then-*` and `observe
refused-next-*`.

**5. The probe (D477 item 2).** A `refused-state` family, last: for each of
the six refusals, on its own fresh client, the refusal's code
(`refused-<kind>`), then on the same client Initialize 200 ms, the stream
latency, the two services and Reset (`refused-<kind>-self-*`), then a client
activated at once after its release (`refused-<kind>-next-*`) and one a
second later (`refused-<kind>-later-*`); the exclusive-mode attempt last;
then the six refusals together on one client, as `m9_wasapi` made them
until now (`refused-all-*`). Each kind waits a second before the next.

**6. Still to check.** The state after a refused Initialize (item 3); the
capture discontinuity after a Reset; the session event count; when a
session expires; a mix format with a channel count other than 1, 2, 4, 6 or
8; GetBufferSizeLimits and SetClientProperties; a capture volume and the
capture time relation; and D516's remaining points (DllCanUnloadNow with a
registration and the enumerator released, a non-administrator's write
store, the per-apartment enumerator, an IMarshal-only handler, a default
change, device loss and the notification order, the physical session).

**Rules out.**
- Reading `m9_wasapi`'s four lines as the effect of a loopback stream.
- A fixture check on a client after a refused Initialize, natively.
- A half-initialised client in minwine before a run isolates the refusal
  that makes it.
