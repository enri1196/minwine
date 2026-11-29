# D524. M9 Task 32: what native run r7 settled for m9_wasapi's four differs, unexplained (amends D522)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D526
- **Superseded by:** —

**Decision.** Native run r7 refutes D522 item 3's reading: the refused
Initialize calls do not leave the half-initialised client. r7's checked
client, which no refusal touched, gave the same four `differs` lines, and
every client of the probe's `refused-state` family, after each refusal
alone and after all six, answered as a clean client does. The cause is not
recorded: two runs (r6, r7) have shown the state on two clients, and both
had two things no clean client had, which r7 cannot tell apart. The
difference stays recorded and unexplained; minwine's code does not change
(D483: a client is complete after a successful Initialize). The fixture's
checked client no longer has either of the two; they move to a client of
their own whose later answers are observed natively, and the probe gains a
`fixture-replay` family that replays the client step by step without each
one, so a run can say which, if either, makes the state. Task 32's slice
12, taken by the agent within the task's instructions and D477 item 2.

Evidence (read, never edited): run r7, 46203353579, `audio=vbcable` (the
same three endpoints as r4 to r6: render "CABLE In 16 Ch", render
"Speakers", the render default, and capture "CABLE Output";
`task32-wasapi-probe-r7-windows/audio-setup/diagnostics.txt`), built from
f91dfce: `docs/m9-evidence/task32-wasapi-probe-r7-windows/` (the probe's
lines, cited by name) and `docs/m9-evidence/task32-wasapi-r7-windows/m9_wasapi/`
(exit 4). Microsoft Learn's "IAudioClient::Initialize" and
"IAudioClient::GetStreamLatency" (both updated 2025-09-05) were re-read on
2026-11-29.

**1. Refuted: the refusals (corrects D522 item 3).** r7's `m9_wasapi`
made the six refused Initialize calls last, on a client of their own
(`family_refused`, D522 item 4). Its initialize family's client had none,
and still gave `differs initialize GetStreamLatency got 0x88890004`
(`AUDCLNT_E_DEVICE_INVALIDATED`), `differs buffer ISimpleAudioVolume (D489)
got 0x88890001`, `differs buffer a session volume got 0x0 want 0x1` and
`differs buffer IAudioClockAdjustment (D517) got 0x88890001 want
0x80070057` (`AUDCLNT_E_NOT_INITIALIZED`), with every other check on it
passing (Initialize 200 ms `S_OK`, Initialize again
`AUDCLNT_E_ALREADY_INITIALIZED`, the buffer size, SetEventHandle without the
flag, Reset, the render client and its sequencing). In the probe, each
refusal on a fresh client, then Initialize 200 ms on the same client, gave
`refused-<kind>-self-init 0x0`, `-latency 0x0`, `-simplevol 0x0`,
`-clockadj 0x80070057`, and the same for the client activated at once after
it (`-next-*`) and a second later (`-later-*`), for all six kinds and for the
six together on one client in `m9_wasapi`'s old order (`refused-all-0` to
`-5`, then `refused-all-self-*` clean).

**2. `observe stream-latency 0x0` is no second answer.** The fixture sets
its variable to 0, calls GetStreamLatency once, and prints the variable
natively. The line is what the failed call left there (D522 item 3 said
so); nothing ran between the `differs` line and it.

**3. What the two clients with the state share.** The clients that gave
`0x88890004` and `0x88890001`: r7's initialize-family client (`m9_wasapi`,
f91dfce) and the `refused-then` client of r7 (`observe refused-then-latency
0x88890004`, `-simplevol 0x88890001`, `-clockadj 0x88890001`), as r4 to
r6's checked client before them. Each had, in this order:
- (a) at least one call refused with `AUDCLNT_E_NOT_INITIALIZED` before the
  Initialize that succeeded: the initialize client had eight (GetBufferSize,
  GetCurrentPadding, GetStreamLatency, Start, Stop, Reset, SetEventHandle,
  GetService), `refused-then` had GetBufferSize after its refusals;
- (b) a second Initialize, answered `AUDCLNT_E_ALREADY_INITIALIZED`, after
  that one and before the latency and the services were asked (r4's client
  also had two: the loopback Initialize succeeded first).

No clean client had either: r7's `refused-next-*` and `after-loopback-*`
(Initialize, then the answers), the tone and convert families' clients
(event-driven, no second Initialize), the probe's `clean-*`,
`loopback-then-*`, `refused-*-self/next/later-*` (refusals of Initialize,
which are not (a), then one Initialize), and its `initialize` family's
`init-*` clients, which asked the latency before their `-again` line and
nothing after it. Everything else was the same on bad and clean clients,
so none of it is the difference alone: the endpoint (both programs take
`GetDefaultAudioEndpoint(eRender, eConsole)`, "Speakers"; the fixture's
`the sink is the render default` passed), the MTA thread, the IMMDevice
object (`refused-next` reused the fixture's), the mix format from the
client's own GetMixFormat, timer-driven 200 ms, no stream flag, no
AUTOCONVERTPCM. The initialize client also called GetDevicePeriod before
Initialize; `refused-then` did not, so it is not what both share.

Labelled inference, not recorded as the cause: (a), (b), or the two
together, or something not yet seen. Microsoft describes neither sequence's
effect. Its Initialize page says a client "must successfully call
**Initialize** once and only once", that a subsequent call after success
"will fail and return error code E_ALREADY_INITIALIZED", and that the
client "should call the following methods only *after* calling
**Initialize**" (GetBufferSize, GetCurrentPadding, GetService,
GetStreamLatency, Reset, SetEventHandle, Start, Stop); GetStreamLatency's
page gives `AUDCLNT_E_DEVICE_INVALIDATED` only for a device made
unavailable. Both (a) and (b) are therefore outside the documented use,
which also means a program that follows the documentation meets neither.

**4. minwine (keeps D483 and D522 item 3's rule).** A refused call before
Initialize and a second Initialize change nothing; the client stays
complete. Implementing a half client now would put one of two candidates
in minwine on a guess. The four lines remain a recorded difference, now
unexplained.

**5. The fixture (amends D522 item 4).** `m9_wasapi`'s initialize family
makes the calls before Initialize (checked as before), Initialize 200 ms
and Initialize again on a client of its own, then asks its latency and
its two services through `after_refusals`: checked under minwine (`S_OK`,
`S_OK`, `E_INVALIDARG`), printed natively as `observe again-then-*`. That
client is released, and a new one, with Initialize 200 ms only, is the
checked client the buffer family keeps. `family_refused` is unchanged, so
its `refused-then-*` lines repeat r7's sequence natively. The case claims
no native-windows profile (r7 failed, the fixture changed, D521).

**6. The probe (D477 item 2).** A `fixture-replay` family, last, on the
default render endpoint, half a second between replays, prints every
call's HRESULT: `replay-exact` (the initialize client's calls as built at
f91dfce, with its buffer family's GetService order after them),
`replay-no-again`, `replay-no-uninit`, `replay-neither`,
`replay-again-only` (Initialize, Initialize again, then the answers),
`replay-buffersize-only` (one refused GetBufferSize, Initialize, the
answers), `replay-steps` (the answers between the two Initialize calls,
`replay-steps-early-*`, and after them), `replay-again-null` (a second
Initialize with a NULL format) and `replay-exact-last`. How r8 is read,
decided now: the candidate whose removal leaves the client clean while it
alone reproduces the state is the rule, and only that is recorded; if both
removals leave it clean and only the full sequence reproduces it, the rule
is the pair; if `replay-exact` is clean in the probe, the sequence alone is
not the cause and the fixture's `again-then-*` and `refused-then-*` lines
are compared before anything is recorded.

**7. Still to check.** Item 3's cause (r8's `replay-*` lines); D522 item
6's other points: the capture discontinuity after a Reset; the session
event count (two per call natively); when a session expires; a mix format
with another channel count; GetBufferSizeLimits and SetClientProperties; a
capture volume and the capture time relation; D516's remaining points; the
physical session (D477 item 3).

**Rules out.**
- Reading `m9_wasapi`'s four lines as the effect of refused Initialize
  calls (D522 item 3) or of a loopback stream (D519 item 3).
- Recording a cause for them before a run that isolates it.
- A fixture check, natively, on a client after calls refused before
  Initialize or after a second Initialize.
