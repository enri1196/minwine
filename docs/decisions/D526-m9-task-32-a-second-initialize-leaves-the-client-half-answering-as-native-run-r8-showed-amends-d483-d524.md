# D526. M9 Task 32: a second Initialize leaves the client half answering, as native run r8 showed (amends D483, D524)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D527
- **Superseded by:** —

**Decision.** On Windows, a second `IAudioClient::Initialize` on a client
whose first one succeeded is answered `AUDCLNT_E_ALREADY_INITIALIZED`
(0x88890002) and leaves the client changed for the rest of its life: from
then on `GetStreamLatency` answers `AUDCLNT_E_DEVICE_INVALIDATED`
(0x88890004), and `GetService` for `ISimpleAudioVolume` and for
`IAudioClockAdjustment` answers `AUDCLNT_E_NOT_INITIALIZED` (0x88890001),
while every other call observed answers as on a clean client. Calls
refused with `AUDCLNT_E_NOT_INITIALIZED` before the first Initialize have
no part in it. minwine now reproduces that state exactly for those three
calls, following the user's standing rule "Windows, not Wine" (match
Windows' observable behaviour unless matching it is impossible); every
other answer of such a client stays as D483 and its amendments say. This
is the cause D524 left unexplained, read from r8 as D524 item 6 fixed
before the run: the second Initialize alone reproduces the state, and
removing it leaves the client clean. Task 32's slice 13, taken by the
agent within the task's instructions.

Evidence (read, never edited): run r8, 46205436371, `audio=vbcable`
(VB-CABLE, the same three endpoints as r4 to r7: render "CABLE In 16 Ch",
render "Speakers", the render default, and capture "CABLE Output";
`task32-wasapi-probe-r8-windows/audio-setup/diagnostics.txt`), Windows
Server 2025 Datacenter 24H2 (10.0.26100.33828), built from 51778aa:
`docs/m9-evidence/task32-wasapi-probe-r8-windows/` (the probe's
`fixture-replay` lines, cited by name, exit 0) and
`docs/m9-evidence/task32-wasapi-r8-windows/m9_wasapi/` (exit 0, `m9
wasapi: pass`, no `differs` line). Every replay ran on a fresh client of
`GetDefaultAudioEndpoint(eRender, eConsole)`, Initialize shared, no flag,
200 ms, the client's own mix format.

**1. The rule, variant by variant (D524 item 6's reading).**
- `replay-exact` (the eight calls refused before Initialize, each
  0x88890001; GetDevicePeriod three times, `0x0`, `0x80004003` for NULL,
  `0x0`; Initialize `0x0`; Initialize again `0x88890002`): then
  `-buffersize 0x0`, `-latency 0x88890004`, `-seteventhandle 0x88890011`
  (`AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED`, as on a clean client), `-reset
  0x0`, `-getservice-null 0x80004003`, `-capture 0x88890003`
  (`AUDCLNT_E_WRONG_ENDPOINT_TYPE`), `-simplevol 0x88890001`, `-random
  0x80004002`, `-clockadj 0x88890001`, `-render 0x0`. `replay-exact-last`,
  the same sequence last in the run, answered line for line the same.
- `replay-no-again` (the same without the second Initialize): every answer
  clean, `-latency 0x0`, `-simplevol 0x0`, `-clockadj 0x80070057` (D517's
  answer for a client without RATEADJUST).
- `replay-no-uninit` (no call refused before Initialize, the second
  Initialize kept): the same state as `replay-exact`, line for line.
- `replay-neither`: clean, as `replay-no-again`.
- `replay-again-only` (Initialize, Initialize again `0x88890002`, then the
  three answers): `-latency 0x88890004`, `-simplevol 0x88890001`,
  `-clockadj 0x88890001`.
- `replay-buffersize-only` (one GetBufferSize refused before Initialize,
  no second Initialize): clean.
- `replay-steps`: between the two Initialize calls the client is clean
  (`-early-latency 0x0`, `-early-simplevol 0x0`, `-early-clockadj
  0x80070057`); after the second (`-again 0x88890002`) it has the state.
  The state starts at the second Initialize, not at the first.
- `replay-again-null` (the second Initialize with a NULL format): answered
  `0x88890002`, not `E_POINTER` (the already-initialised check comes first,
  as D483 item 4 step 1 already has it), and it leaves the same state.

So the second Initialize is the whole cause, whatever its format pointer,
and the refusals before Initialize are no part of it (D524 item 3's (b),
not (a), nor the pair). `m9_wasapi`'s r8 run agrees: `observe
again-then-latency 0x88890004`, `-simplevol 0x88890001`, `-clockadj
0x88890001` (its initialize family's client after Initialize and
Initialize again); `refused-then-*` the same (refused Initialize calls,
GetBufferSize refused, Initialize, Initialize again); `refused-next-*` and
`after-loopback-*` clean on the next clients; and its checked client, with
Initialize 200 ms only, passed every check r4 to r7 had failed on.

**2. Which calls the state reaches.** After the second Initialize, as
observed:
- changed: `GetStreamLatency` (`AUDCLNT_E_DEVICE_INVALIDATED`),
  `GetService(IID_ISimpleAudioVolume)` and
  `GetService(IID_IAudioClockAdjustment)` (`AUDCLNT_E_NOT_INITIALIZED`);
  they stay changed after a Reset (`replay-exact`'s order: Reset, then the
  two services) and after GetStreamLatency's refusal;
- unchanged: `GetBufferSize`, `SetEventHandle` on a client without
  EVENTCALLBACK, `Reset` (`S_OK`), `GetService` with a NULL out pointer
  (`E_POINTER`), for the capture client on a render endpoint
  (`AUDCLNT_E_WRONG_ENDPOINT_TYPE`), for an unknown IID (`E_NOINTERFACE`)
  and for `IAudioRenderClient` (`S_OK`, after the latency's refusal: the
  stream is not invalidated). r6 and r7's `m9_wasapi` checked client had the
  same second Initialize (D524 item 3) and passed its buffer family's
  other checks on it, so these are unchanged too: `GetCurrentPadding`, the
  render client the same object while it lives, `GetBuffer` and
  `ReleaseBuffer`'s sequencing (more than the free space, `GetBuffer(0)`,
  out of order, too large a release, a bad flag, a partial silent
  release), the padding after it, and Reset twice;
- it stays with the client: the next client activated from the same
  `IMMDevice` is clean (`refused-next-*` in r7 and r8).

**3. minwine (amends D483 item 3 and D524 item 4).** A client gains one
bit of state, set when `IAudioClient::Initialize` is refused
`AUDCLNT_E_ALREADY_INITIALIZED` (every Initialize after one that
succeeded: D483 item 4 step 1 answers it before any other check, so a NULL
format, a bad mode or a bad flag set it too). With it, `GetStreamLatency`
answers `AUDCLNT_E_DEVICE_INVALIDATED` after its NULL check and after the
answers an uninitialised or invalidated client already gives, and
`GetService` answers `AUDCLNT_E_NOT_INITIALIZED` for `IID_ISimpleAudioVolume`
and `IID_IAudioClockAdjustment` after its NULL checks and the same
answers. Nothing else reads the bit: the stream is not invalidated, no
other method, service or session changes, and the bit is not cleared
(nothing re-initialises a client). Matching is possible here and costs
one bit, so the user's rule settles it; leaving a difference a program
can observe is what the rule rules out. Implemented in `crates/wasapi`
(`Client::again`, `Client::check_initialize`, `Client::latency`,
`Client::service`) and `guest-dlls/mmdevapi` (Initialize and
GetStreamLatency), with host tests.

Choices beyond the evidence (labelled, not observed): `InitializeSharedAudioStream`
after Initialize and `SetClientProperties` after it still answer
`AUDCLNT_E_ALREADY_INITIALIZED` without setting the bit (neither was
asked twice natively); the other session services (`IChannelAudioVolume`,
`IAudioSessionControl`), `IAudioClock`, `IAudioStreamVolume`, `Start` and
`Stop` keep their answers (not asked after a second Initialize); a
refused GetStreamLatency writes nothing to its out pointer, as for every
other refusal (the probe never printed the value; r7's `stream-latency
0x0` was the fixture's own zero, D524 item 2).

**4. The fixture (amends D524 item 5 and its third "Rules out" point).**
`m9_wasapi`'s `again-then-*` and `refused-then-*` lines become checks under
minwine and natively, with Windows' answers (`AUDCLNT_E_DEVICE_INVALIDATED`,
`AUDCLNT_E_NOT_INITIALIZED`, `AUDCLNT_E_NOT_INITIALIZED`); `refused-next-*`
becomes a check of a clean client in both modes (`S_OK`, `S_OK`,
`E_INVALIDARG`; a positive latency under minwine only, since VB-CABLE
reports 0). Natively the `observe` lines are still printed. The source
changes, so by D521 the case cannot claim r8 (built from 51778aa) although
that run passed; it claims a native-windows profile once a passing run of
this version is filed. The probe does not change.

**5. What D524 item 7 still leaves open.** Item 3's cause is settled
(above); the rest stays to check: the capture discontinuity after a Reset;
the session event count (two per call natively); when a session expires;
a mix format with another channel count; GetBufferSizeLimits and
SetClientProperties; a capture volume and the capture time relation;
D516's remaining points; the physical session (D477 item 3).

**Rules out.**
- Reading the state as the effect of calls refused before Initialize
  (D524 item 3 (a)) or as an invalidated stream (it is not: GetBufferSize,
  Reset and the render client still work).
- A clean client after a second Initialize in minwine (D483 item 3 and
  D524 item 4's "the client stays complete").
- Extending the state to calls Windows was not seen to change.
