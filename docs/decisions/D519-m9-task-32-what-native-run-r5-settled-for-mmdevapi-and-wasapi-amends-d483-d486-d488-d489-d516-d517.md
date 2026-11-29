# D519. M9 Task 32: what native run r5 settled for mmdevapi and WASAPI (amends D483, D486, D488, D489, D516, D517)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D522, D527
- **Superseded by:** —

**Decision.** The "to check" points of D516 and D517 that native run r5
answers are settled as below: where Windows agrees the point is closed;
where it differs minwine now answers as Windows does. `m9_wasapi`'s six
`differs` lines in r5 are resolved: two are Windows' answer (Reset is
`S_OK` on a stream that is already reset), four come from a client state
the fixture made only natively (a render client activated from an
IMMDevice on which a loopback stream had been opened, which minwine
refuses by D477 item 1), so the fixture observes the loopback answer last
instead. Task 32's slice 10, taken by the agent within the task's
instructions and D477 item 2.

Evidence (read, never edited): run r5, 46196453484, `audio=vbcable`
(VB-CABLE Driver Pack 46; render "CABLE In 16 Ch", render "Speakers", the
default, and capture "CABLE Output"), built from a3e2e6d:
`docs/m9-evidence/task32-wasapi-probe-r5-windows/` (the probe's lines,
cited by name) and `docs/m9-evidence/task32-wasapi-r5-windows/<program>/`
(`m9_mmdevice`, `m9_wasapi_activate`, `m9_wasapi_capture` and
`m9_wasapi_session` exit 0; `m9_wasapi` exit 6). Microsoft Learn's
"IAudioClient::Reset" (updated 2024-02-22) and
"IAudioClient::GetStreamLatency" (2025-09-05) were re-read on 2026-11-28.

**1. Settled: Windows agrees.**
- *The capture endpoint's device lines (D516's first point).* Its ID
  `{0.0.1.00000000}.<GUID>`, 55 units, lower case (`capture-id`);
  GetDevice of its own ID another object for the same endpoint
  (`capture-getdevice-own-id 0x0 other`, `-equal yes`); state active;
  IMMEndpoint another pointer, data flow 1; IAgileObject and IPropertyStore
  `E_NOINTERFACE`; Activate's interfaces, `E_POINTER` for a NULL out and a
  fault for a NULL IID (`capture-activate-null-iid fault 0xc0000005`), all
  as the render endpoint's in r4. minwine's IMMDevice is flow-independent;
  IMarshal stays the kept difference D516 records.
- *`default-again`.* `other`: GetDefaultAudioEndpoint gives a new object
  each call, D480 item 1's rule.
- *GetService twice for the capture client* gives the same object while it
  lives (`capture-getservice-twice same`), D517's rule by inference.
- *The endpoints family.* Three active endpoints, the two render ones with
  the same mix format (float, 48000 Hz, stereo, mask 3) and device format
  (24-bit stereo PCM), periods 10 ms/2 ms and engine periods 480/1/128/480;
  the capture endpoint 10 ms/3 ms and 480 for every engine figure. These are
  the device's own figures; D517 item 3 stands. VB-CABLE's "16 Ch" endpoint
  is configured stereo (`endpoint-0-mix ... ch=2`), so the mix format of an
  endpoint with another channel count stays open.

**2. Changed: Windows differs.**
- *Reset is `S_OK` whenever it succeeds (amends D483 item 3 and D517).*
  On a fresh stream (`render-reset-fresh 0x0`) and again after a Reset
  (`m9_wasapi`'s `Reset again got 0x0`), although the page says "If the
  method succeeds and the stream was already reset, the method returns
  S_FALSE". No run has shown `S_FALSE` from Reset. minwine still skips the
  stream reset when nothing changed since the last one, and answers `S_OK`.
- *GetService gives the same IAudioClock while it lives (amends D486
  item 1).* `clock-getservice-twice same`, as the render and capture
  clients (D517). minwine keeps the live clock per client and makes a new
  one after the last release; its IAudioClock2 is the same object's second
  interface, as before.
- *The first capture packet carries `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY`
  (amends D488 item 4).* `capture-discontinuity-first 1` (r4 showed one
  discontinuity in 50 packets without saying which). minwine flags the
  first packet a client hands out after Initialize, besides the data it
  lost; whether Windows flags the first packet after a Reset again is to
  check. (r5 also had a second discontinuity and a 96-frame packet,
  `capture-discontinuities 2`, `capture-packet-min-max 96 480`: a glitch of
  the hosted runner's device, which D488's "at most one period" covers.)
- *One grouping parameter per session (amends D517 item 2).* Two sessions of
  one process have different grouping parameters
  (`sess2-grouping-two-sessions other`, neither GUID_NULL). minwine makes a
  new GUID (`CoCreateGuid`) for each session it creates.
- *A session stays inactive after its last stream went (amends D489 item 2
  and D517 item 2).* `sess2-state-after-last-stream 0` with no state event
  (`sess2-state-events-at-release 0`). minwine no longer answers
  `AudioSessionStateExpired` from GetState, and sends no event when the last
  stream leaves a stopped session; a running stream that goes still makes
  the session inactive with an event (D489 item 6). When Windows answers
  expired is to check.
- *The NULL value pointers of the session objects (amends D517 item 2).*
  `GetDisplayName(NULL)` and `GetIconPath(NULL)` are `E_POINTER`
  (`sess2-null-getdisplayname`, `-geticonpath 0x80004003`), not D517's
  inferred `RPC_X_NULL_REF_POINTER`. The other inferred answers are
  confirmed: `SetIconPath(NULL)`, `GetGroupingParam(NULL)`,
  `SetGroupingParam(NULL)`, `GetMute(NULL)`, and IChannelAudioVolume's
  `GetChannelCount(NULL)`, `GetChannelVolume(i, NULL)` and
  `GetAllVolumes(n, NULL)` are `0x800706F4`; IAudioSessionControl2's
  `GetSessionIdentifier`, `GetSessionInstanceIdentifier` and
  `GetProcessId` with NULL are `E_POINTER`, as minwine answered.
- *Session volume events on every call (amends D489 items 3 and 6).* One
  registration got two `OnSimpleVolumeChanged` calls per
  `SetMasterVolume`, also when the level did not change
  (`sess2-events-changed 2`, `-same-level 2`, `-null-context 2`;
  `m9_wasapi_session`'s `events-simple-before-same-level 0x2`,
  `-after-same-level 0x4`; r4's fixture counted three per call). minwine
  now queues an event for every successful `SetMasterVolume` and `SetMute`,
  changed or not, and one per call: why Windows calls twice (or three
  times) is not known, so the count is a recorded difference, to check.
  A NULL event context reaches the callback as a non-NULL pointer
  (`sess2-events-null-context-given 1`): minwine passes a pointer to
  GUID_NULL for every event of a call made with a NULL context; the value
  Windows passes is to check (the probe's new
  `sess2-events-null-context-value` line).

**3. `m9_wasapi`'s `differs` lines in r5.**
- `initialize a fresh stream is already reset got 0x0 want 0x1` and
  `buffer Reset again got 0x0 want 0x1`: Windows' answer (item 2); the
  fixture now wants `S_OK`, and minwine answers it.
- `initialize GetStreamLatency got 0x88890004 want 0x0`, `buffer
  ISimpleAudioVolume (D489) got 0x88890001 want 0x0`, `buffer a session
  volume got 0x0 want 0x1` and `buffer IAudioClockAdjustment (D517) got
  0x88890001 want 0x80070057`: natively the fixture's client was activated
  from the same IMMDevice object right after a client initialised with the
  loopback flag (`observe initialize-loopback 0x0`, D517 item 5) was
  released. In r4 the loopback client itself gave the same three answers
  (`GetStreamLatency got 0x88890004`, `ISimpleAudioVolume got
  0x88890001`). On clients of a device object no loopback stream touched,
  Windows answers what the fixture wants (`render-getservice-simplevol 0x0
  set`, `render-getservice-clockadj 0x80070057 null`; `m9_wasapi_session`
  passed with a timer-driven 200 ms client). The state is outside
  minwine's scope (loopback is refused, D477 item 1), so this is a fixture
  fault in native mode: the fixture now observes the loopback flag's answer
  at the end of the run, after every checked family, and then prints what a
  fresh client of the same device answers (`observe after-loopback-*`), so
  the next run confirms the cause. The probe asks the same on a clean device
  object and after a loopback stream (`loopback-state` family).

**4. Still to check.** Reset after a Reset on a clean client and the
capture discontinuity after a Reset; the session event count and the
context value; when a session expires; a mix format with a channel count
other than 1, 2, 4, 6 or 8; GetBufferSizeLimits and SetClientProperties;
a capture volume and the capture time relation; and D516's remaining
points (DllCanUnloadNow with a registration and the enumerator released, a
non-administrator's write store, the per-apartment enumerator, an
IMarshal-only handler, a default change, device loss and the
notification order, the physical session).

**Rules out.**
- `S_FALSE` from Reset.
- A new IAudioClock object for each GetService while one lives.
- `AudioSessionStateExpired` for a session whose last stream went, or one
  grouping parameter shared by every session of a process.
- `RPC_X_NULL_REF_POINTER` from `GetDisplayName(NULL)` or
  `GetIconPath(NULL)`.
- Suppressing a session volume event because the level did not change, or
  a NULL context pointer in a session event.
- Reading a Windows answer off a client in a state minwine cannot reach.
