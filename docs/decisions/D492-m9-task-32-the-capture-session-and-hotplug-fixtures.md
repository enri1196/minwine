# D492. M9 Task 32: the capture, session and hotplug fixtures

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D517
- **Superseded by:** —

**Decision.** Slice 5 adds three self-checking guest programs, each with a
case under the `audio-loopback` profile (D470, D476), `oracle = no`, and
updates two. Like `m9_wasapi` (D487) they reach WASAPI through COM only
(ole32 loaded at run time), check only what Microsoft's pages state and
what D488 to D491 decided, and print relations, never names, pointers,
times, counts or pids. Each family prints `<family>: ok` or `FAIL <family>
<detail>`, then `m9 <program>: pass|fail`; the exit code is the failures
(at most 255). Points the decisions mark "to check" are checked as
minwine's decisions, and each case's header says so: Wine's mmdevapi is
not Windows', and the native probe has not run (D477 item 2).

**1. `m9_wasapi_capture`** (D488). Case: `audio-inject = left 1000 0.5 800
1500` and `audio-inject = right 1500 0.5 800 3500` into `minwine mic
feed`, so `minwine test mic` carries them.
- *client:* the mic found by FriendlyName is the capture default; a client
  on it; `GetService(IAudioRenderClient)` is
  `AUDCLNT_E_WRONG_ENDPOINT_TYPE`; IAudioCaptureClient is given.
- *sequence:* before `Start`, `GetNextPacketSize` and `GetCurrentPadding`
  agree; an empty `GetBuffer` is `AUDCLNT_S_BUFFER_EMPTY` with 0 frames
  and the pointer untouched, and `ReleaseBuffer(0)` after it is `S_OK`;
  `ReleaseBuffer(0)` again is `AUDCLNT_E_OUT_OF_ORDER`; NULL pointers are
  `E_POINTER`.
- *capture:* event-driven, the mix format. Every wait ends with the event
  within 2 s. At each wake, while packets remain: `GetCurrentPadding`,
  then `GetNextPacketSize`, then `GetBuffer`'s frames name the same packet
  (D488 item 3). An SDL callback that delivers data between two of these
  calls can only lengthen a partial packet, so each later answer is at
  least the earlier one, and equal to it once the earlier was a whole
  period. Packets are at most one engine period (D488 item 2); the device
  position of each packet is the previous one plus its frames, unless the
  packet is flagged `DATA_DISCONTINUITY` or `TIMESTAMP_ERROR`, when it is
  larger; no `SILENT` flag. Once, a packet is released with 0 and must
  come back the same (frames, flags, position, contents); once a release
  of the wrong size is `AUDCLNT_E_INVALID_SIZE` and a second `GetBuffer`
  `AUDCLNT_E_OUT_OF_ORDER`. The clock's position never decreases.
- *tone:* before `Start` the stream's right channel volume is set to 0.5
  (IAudioStreamVolume, D488 item 9). The program keeps up to 7 s of both
  channels and finds each injected tone itself: the active span by RMS,
  its duration within 50 ms of 800 ms, its frequency by zero crossings
  refined by a Goertzel scan within 0.5 % (1000 Hz left, 1500 Hz right),
  and its peak 10 ms inside each end within 0.5 dB: 0.5 on the left, and
  0.25 on the right, the injected 0.5 halved by the stream volume. Each
  channel is below -60 dBFS outside its tone, 5 ms clear of its edges.

**2. `m9_wasapi_session`** (D489, D490). Case: `audio-record-ms = 5000`,
`audio-tone = left 660 0.5 500 0..2000` and `audio-tone = right 990 0.25
500 500..3500`.
- *objects:* GetService gives ISimpleAudioVolume, IChannelAudioVolume and
  IAudioSessionControl; QI gives IAudioSessionControl2 on the same object;
  the session manager (Activate IAudioSessionManager2) gives the same
  session's control for GUID_NULL (same identifier) and a different
  session for another GUID; defaults (1.0, unmuted, channel levels 1.0,
  empty display name, GUID_NULL grouping); the refusals of items 3, 4
  and 6; the identifier is a prefix of the instance identifier; the
  process id is the program's; `IsSystemSoundsSession` `S_FALSE`; the
  enumerator `E_NOTIMPL`.
- *events:* an IAudioSessionEvents client is registered (its `AddRef`
  seen), then `SetMasterVolume(0.5, &ctx)` delivers
  `OnSimpleVolumeChanged(0.5, FALSE)` with `ctx`'s value, on a thread
  other than the caller's, within 2 s; the same level again delivers
  nothing; `SetChannelVolume` delivers `OnChannelVolumeChanged` with the
  channel and `SetAllVolumes` with `(DWORD)-1`; `Start` and `Stop` deliver
  `OnStateChanged` active and inactive; `SetDisplayName` delivers its
  name. After `Unregister` (its `Release` seen) no callback comes for a
  further change within 300 ms; `Unregister` again is `E_NOTFOUND`.
- *tone:* one 48000 Hz float client in the session plays left 660 Hz
  written at 1.0 with the master at 0.5 (xtask measures 0.5), drains, then
  right 990 Hz written at 1.0 with the master back at 1.0 and the session's
  right channel at 0.25 (measured 0.25), drains, then left 660 Hz again
  with the session muted, which must not reach the sink: D476 item 3's
  silence check on the left channel outside its one tone proves the mute.

**3. `m9_wasapi_hotplug`** (D490, D491). Case: `audio-hotplug = add 1500`,
`remove 4500`, `add 7500`, `remove 9000`.
- *notify:* an IMMNotificationClient is registered first. When the sink
  appears: `OnDeviceAdded` then `OnDeviceStateChanged(ACTIVE)` for one ID,
  on a thread other than the program's, whose FriendlyName is `minwine
  hotplug sink`; `OnDefaultDeviceChanged`, if WirePlumber moves the
  default, comes in threes (one per role, D481). A client on the new endpoint is initialised and
  started, and its session control gets an IAudioSessionEvents client.
- *loss:* when the sink goes, `OnDeviceStateChanged(NOTPRESENT)` for the
  same ID and `OnSessionDisconnected(DisconnectReasonDeviceRemoval)` come
  within 3 s; `OnDeviceRemoved` never comes (D481); the client's
  `GetCurrentPadding`, `Start` and the render client's `GetBuffer` answer
  `AUDCLNT_E_DEVICE_INVALIDATED`, `Stop` succeeds, the session control's
  `GetState` answers it too; `GetDevice` with the ID still finds the
  device, in `DEVICE_STATE_NOTPRESENT`, and `Activate` on it is
  `AUDCLNT_E_DEVICE_INVALIDATED`.
- *after unregister:* both clients are unregistered; the program then
  waits until the second `add` makes the endpoint active again (polled by
  `GetState` with the same ID, which D472 keeps) and the second `remove`
  makes it absent, and checks that no callback reached either client
  after its `Unregister` returned.

**4. Updated.** `m9_wasapi`: the `buffer` family's
`GetService(ISimpleAudioVolume)` now succeeds, and the case's
`stderr-has` of D486's restriction line is gone (the case keeps
`stderr-lacks` for any `mmdevapi:` line). `m9_mmdevice`: Activate of
IAudioSessionManager and IAudioSessionManager2 now succeeds; the case's
`stderr-has` of D480's restriction line is gone.

**Rules out.**
- Judging the played sound in the guest (D476): the session tones are
  xtask's; only the captured tone, which the program itself received, is
  judged in the guest, as D470 says for captured samples.
- A timer-paced capture loop.
- Printing a time, count, pointer, name or pid.
