# D490. M9 Task 32: notification delivery, the device format property and endpoint loss end to end (amends D480, D481, D484, D486)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** mmdevapi's one notification worker (D481) also delivers the
session events (D489 item 7). It starts at the first successful
`RegisterEndpointNotificationCallback` or
`RegisterAudioSessionNotification`. An endpoint removal gives the
registered IMMNotificationClients D481's callbacks and gives the sessions
on that endpoint `OnSessionDisconnected(DisconnectReasonDeviceRemoval)`. A
format record gives `OnPropertyValueChanged` with
`PKEY_AudioEngine_DeviceFormat` when that property's value changes. The
property store gains `PKEY_AudioEngine_DeviceFormat`: a `VT_BLOB` holding
the endpoint's mix format. This follows Microsoft Learn's pages
"IMMNotificationClient", "PKEY_AudioEngine_DeviceFormat",
"IAudioSessionEvents::OnSessionDisconnected" and the pages D481 cites, read
on 2026-11-28. It is slice 5 of Task 32, taken by the agent within the
task's instructions; what the pages leave open is marked **to check**.

**1. The worker (amends D481).**
- *Start.* The first successful registration of either kind starts it, as
  D481 describes (pinned, MTA, owns operation 114's NOTIFY, drops what was
  queued before it). A program that never registers still has no extra
  thread. D479's `DllCanUnloadNow` rule (no unload once it started) holds.
- *Wake.* It waits on its one auto-reset event. Operation 114 sets it
  through NOTIFY when a notification waits (D475 item 6); the DLL sets it
  with `SetEvent` when it queues a session event. On each wake it drains
  `NOTIFICATIONS`, then the session events, until both are empty.
- *Locks.* The endpoint clients' list keeps D481's SRW lock. The session
  registrations have their own SRW lock with the same rule: held shared
  while one event's clients are called, exclusive in Register and
  Unregister. The session table's lock (D489) is never held during a
  callback, so a callback may change a volume (which queues an event; it
  never waits for delivery).

**2. The callbacks of each record** (operation 114's kinds; D481's list
stands, with these additions):
- *Added:* `OnDeviceAdded(id)`, then `OnDeviceStateChanged(id,
  DEVICE_STATE_ACTIVE)`.
- *Removed:* `OnDeviceStateChanged(id, DEVICE_STATE_NOTPRESENT)`. Then
  every session on that endpoint is marked disconnected (D489 item 10) and
  its registered clients get `OnSessionDisconnected` with
  `DisconnectReasonDeviceRemoval` (0): "The user removed the audio
  endpoint device". Each session gets it once. `OnDeviceRemoved` is still
  never called: the endpoint stays in the table, absent (D480, D481).
- *Default changed:* `OnDefaultDeviceChanged(flow, role, id)` for
  `eConsole`, `eMultimedia` and `eCommunications`, as D481.
- *Format changed (amends D481 and D484 item 7):* `OnPropertyValueChanged(id,
  PKEY_AudioEngine_DeviceFormat)` when the property's value (item 3)
  differs from the last one the worker saw for that endpoint. The worker
  reads the table once when it starts to know them. A PROPERTYKEY is
  passed by value; the Windows x64 calling convention passes a 20-byte
  structure as a pointer to a copy, which the worker provides.
- **To check (a native observation; the probe has no hotplug):** the
  methods and their order for an added, a removed and a returning device,
  and whether Windows calls `OnDeviceRemoved` for a removed USB device.

**3. PKEY_AudioEngine_DeviceFormat (amends D480 item 7 and D484 item 7).**
The page: the property "specifies the device format, which is the format
that the user has selected for the stream that flows between the audio
engine and the audio endpoint device when the device operates in shared
mode", with `vt` `VT_BLOB` and `blob.pBlobData` pointing at a
`WAVEFORMATEX`.
- *The value* is the endpoint's mix format (D484 item 1), as the 40-byte
  `WAVEFORMATEXTENSIBLE` GetMixFormat gives: 48000 Hz, 32-bit float, SDL's
  channel count and its mask. In minwine the shared-mode engine (SDL with
  PipeWire, whose graph runs at 48000 Hz in float, D473) hands the device
  side that format. SDL's own device format is a transient choice that
  follows the first stream opened (D473); reporting it would make the
  property change under a program for no reason it could see.
- *Allocation.* `blob.cbSize` is 40 and `pBlobData` a `CoTaskMemAlloc`
  block, so `PropVariantClear` frees it (combase's, from Task 21, frees a
  `VT_BLOB`'s data with `CoTaskMemFree`).
- *The store* now holds two keys, in `GetAt` order:
  `PKEY_Device_FriendlyName`, then `PKEY_AudioEngine_DeviceFormat`
  (`{f19f064d-082c-4e27-bc73-6882a1bb8e4c}`, 0).
- **To check (r2 `props-render-key`, `props-render-value`,
  `props-capture-*`):** Windows' value (often a PCM format at the device's
  rate rather than the float mix format), its size, and the other keys.

**4. Endpoint loss end to end (completes D486 item 6).**
- *What the program sees.* The worker's callbacks above; every call of a
  client on the lost endpoint that needs its stream answers
  `AUDCLNT_E_DEVICE_INVALIDATED` (D486 item 6), its capture client's too
  (D488); its session's objects answer the same (D489 item 10);
  `IMMDevice::GetState` gives `DEVICE_STATE_NOTPRESENT` and `Activate` on
  it `AUDCLNT_E_DEVICE_INVALIDATED` (D480).
- *Order.* A client learns the loss from operation 114 (a STATUS or a
  refused call), the callbacks come from the worker. Neither waits for the
  other, so no order between them is promised. **To check:** a native
  observation.
- *Recovery.* As D486 item 6: release the client, take the default (or a
  returning endpoint, whose ID is unchanged, D472) and make a new client,
  which opens a new session (D489 item 10).

**Rules out.**
- A callback from a thread other than the worker, or after Unregister
  returned.
- `OnSessionDisconnected` with a reason minwine cannot have.
- A device format property that changes when nothing a program can see
  changed.
