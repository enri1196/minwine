# D489. M9 Task 32: audio sessions, the session volumes and the session managers (amends D480, D483, D486)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D494, D517, D519
- **Superseded by:** —

**Decision.** mmdevapi keeps one session table for the process. A session is
found by its endpoint, its session GUID and whether it is cross-process.
Each initialised client joins one. IAudioSessionControl and
IAudioSessionControl2, ISimpleAudioVolume and IChannelAudioVolume act on a
session, and IAudioSessionManager and IAudioSessionManager2 give the first
three by session GUID. The session volumes reach the samples through
operation 114's GAIN for render streams and through the DLL's own copy for
capture streams (D488 item 9). Session events are delivered to registered
IAudioSessionEvents clients on the notification worker (D490). This
follows Microsoft Learn's pages "IAudioClient::Initialize",
"ISimpleAudioVolume" with "SetMasterVolume" and "SetMute",
"IChannelAudioVolume" with "SetChannelVolume",
"IAudioSessionControl::GetState", "::GetDisplayName", "::SetDisplayName",
"::GetGroupingParam", "::RegisterAudioSessionNotification",
"::UnregisterAudioSessionNotification",
"IAudioSessionControl2::GetSessionIdentifier", "::GetProcessId",
"IAudioSessionEvents", "IAudioSessionEvents::OnSessionDisconnected",
"::OnChannelVolumeChanged", "IAudioSessionManager::GetAudioSessionControl"
and "::GetSimpleAudioVolume", read on 2026-11-28. What they leave open is
marked **to check** with the `m9_wasapi_probe` line that settles it (run
r2), or says that no line does. This is slice 5 of Task 32, taken by the
agent within the task's instructions and D477 item 1's interface set.

**1. What a session is.**
- *Its key* is the endpoint (flow and GUID), the session GUID and the
  cross-process bit. `Initialize`'s `AudioSessionGuid` names it: "If the
  GUID identifies a session that has been previously opened, the method
  adds the stream to that session. If the GUID does not identify an
  existing session, the method opens a new session". NULL is GUID_NULL,
  the default session. `AUDCLNT_STREAMFLAGS_CROSSPROCESS` sets the
  cross-process bit (amends D483 item 4 step 5, where the flag changed
  nothing). A stream stays in its session for its life.
- *One process.* minwine has no audio service shared by processes, so a
  cross-process session holds only this process's streams, and no other
  process sees its volume. That is a difference from Windows, where
  audiosrv shares it; it is recorded here and not hidden.
- *The table* holds at most 32 sessions. A 33rd is `E_OUTOFMEMORY` from
  `Initialize`, `GetAudioSessionControl` and `GetSimpleAudioVolume`.
- *Lifetime.* An entry lives while a client, a session-control or a
  volume object refers to it, or while it has a registration (item 6).
  When it goes, its display name, icon path and grouping parameter go
  with it ("The display name does not persist beyond the lifetime of the
  IAudioSessionControl object").
- *Persistence.* Windows persists session volumes across restarts unless
  `AUDCLNT_STREAMFLAGS_NOPERSIST` is given. minwine persists none: every
  session starts at master 1.0, unmuted, channels 1.0 (the pages' defaults
  "at the initial activation of a session"). D483 item 4 already records
  that `NOPERSIST` changes nothing.
- *`AUDCLNT_SESSIONFLAGS_*`* (expire when unowned, display hide, hide when
  expired) shape how Sndvol shows a session. minwine has no Sndvol: they
  are accepted and change nothing.

**2. The session's state** (GetState): *active* when one of its clients is
running ("The state is active if the session has one or more streams that
are running"); *inactive* when it has clients and none runs; *expired*
when it has no client, "when the client destroys the last stream in the
session by releasing all references to the stream object". A session
opened by a session manager before any stream is therefore expired. **To
check (r2 `sess-control-state`, `client-session-state-stopped`,
`client-session-state-started`):** the empty session's state.

**3. ISimpleAudioVolume.** From `IAudioClient::GetService` (the client's
session) or `IAudioSessionManager::GetSimpleAudioVolume` (by GUID, the
session created if absent; "the call opens a new but empty session").
- `SetMasterVolume(level, ctx)`: a level outside 0.0 to 1.0, NaN included,
  is `E_INVALIDARG`. An event only when the level changes ("generates a
  volume-change event only if the method call changes the volume level").
- `SetMute(mute, ctx)`: any non-zero BOOL is TRUE; an event only when the
  state changes. Muting applies to every channel ("There are no
  IChannelAudioVolume methods for setting the muting states of individual
  channels").
- `GetMasterVolume`, `GetMute`: NULL is `E_POINTER`.
- **To check (r2 `sess-simplevol-*`).**

**4. IChannelAudioVolume.** From `GetService` only (the page names no other
way).
- *Its channels* are the session's: the mix format's channel count of the
  session's endpoint (D484 item 1) when the session is made. The session
  submix is in the mix format ("the number of channels in the stream
  format for the audio session").
- `SetChannelVolume(i, level, ctx)`: `i` at or past the count, or a level
  out of range, is `E_INVALIDARG`; it "generates a channel-volume-change
  event regardless of whether the new channel volume level differs".
- `SetAllVolumes(n, levels, ctx)`: `n` other than the count, or a level
  out of range, is `E_INVALIDARG`, and nothing changes; NULL is
  `E_POINTER`; one event with `ChangedChannel` `(DWORD)-1`.
- `GetChannelCount`, `GetChannelVolume`, `GetAllVolumes` mirror those
  checks; NULL is `E_POINTER`.
- **To check:** the probe has no channel-volume line.

**5. The effective volume (amends D486 item 4).** The pages give the
effective level of a channel as "the product of" the stream's channel
level, the session's channel level, the session's master level and the
policy level. minwine has no policy (no ducking), so that factor is 1.0;
a muted session is 0.
- *Render.* GAIN's per-channel factors are the stream's level times the
  session's level for that channel, applied by WRITE's copy (frames
  released after the change). GAIN's scalar, SDL's stream gain, is the
  master level, or 0 when muted. SDL applies it to whatever it has not yet
  mixed, queued frames included. D486 item 4 left the scalar at 1.0 for
  this slice. Every client of the session gets a new GAIN when a session
  level changes.
- *Capture.* The same product, applied by the DLL to its packet copy
  (D488 item 9).
- *A stream whose channel count differs from the session's* (only with
  `AUTOCONVERTPCM`, D484): the session's channel levels have no speaker
  map onto it. When they are all equal they act as one more scalar;
  otherwise they are not applied to that stream, and the first such case
  is logged once as `restriction wasapi-session-channel-volume absent:
  ...`. A channel matrix is not invented.

**6. IAudioSessionControl and IAudioSessionControl2.** One object, one
reference count, with IAudioSessionControl2's vtable (it begins with
IAudioSessionControl's); QueryInterface answers IUnknown and both
interfaces with the same pointer. From `GetService(IAudioSessionControl)`
(the client's session) or `GetAudioSessionControl` (by GUID).
- *GetState*: item 2; NULL is `E_POINTER`.
- *GetDisplayName, GetIconPath*: a fresh `CoTaskMemAlloc` copy, the caller
  frees it ("The caller is responsible for freeing the storage [...] by
  calling the CoTaskMemFree function"); empty until set ("If the client
  has not called [...] SetDisplayName [...] the string will be empty").
  The icon path follows the same rule. NULL is `E_POINTER`.
- *SetDisplayName, SetIconPath*: NULL value is `E_POINTER`; the session
  keeps a copy; an event when the value changes. **To check:** whether
  Windows sends the event when the value is unchanged (no probe line).
- *GetGroupingParam*: GUID_NULL until set ("the session's grouping
  parameter value is GUID_NULL by default"); NULL is `E_POINTER`.
  *SetGroupingParam*: NULL is `E_POINTER`; an event when it changes.
- *RegisterAudioSessionNotification(client)*: NULL is `E_POINTER`; the
  method calls the client's `AddRef` ("If the method succeeds, it calls
  the AddRef method"), and a successful `Unregister` calls `Release`,
  after its lock is dropped. Not registered is `E_NOTFOUND`. One list for
  the process, at most 64 registrations (`E_OUTOFMEMORY` past that, as
  D481); a pointer registered twice takes two entries. **To check (r2
  `sess-control-register-null`, `-unregister-null`):** the NULL codes;
  no line registers twice.
- *Delivery* follows D481's rule: the worker holds the registration lock
  shared while it calls one session's clients, and Register and
  Unregister take it exclusive, so no callback reaches a client after its
  `Unregister` returned. A session's clients are called only while "at
  least one of these two objects" exists: one of its IAudioSessionControl
  objects, or an IAudioSessionManager of its endpoint.
- *GetSessionIdentifier, GetSessionInstanceIdentifier*: `CoTaskMemAlloc`
  strings. The pages define no format. minwine's, opaque like D480's
  endpoint IDs: the identifier is `<endpoint ID>|<image path>%b<session
  GUID>`, the image path being `GetModuleFileNameW(NULL, ...)`'s, and
  empty for a cross-process session (which "has no identifying
  information, such as an application name"); the instance identifier is
  the identifier, then `|` and the process id in decimal. Two instances of
  one program with one session GUID share the identifier, and only the
  instance identifier is unique, as the page requires. **To check:** no
  probe line can print them (they hold a path and a pid).
- *GetProcessId*: `GetCurrentProcessId()`, `S_OK`; minwine's sessions never
  span processes, so `AUDCLNT_S_NO_SINGLE_PROCESS` is never answered.
- *IsSystemSoundsSession*: `S_FALSE`; minwine has no system sounds session.
- *SetDuckingPreference(optOut)*: `S_OK`, kept. minwine never ducks a
  session, so opting out changes nothing that could be observed.

**7. Session events** (IAudioSessionEvents' slots 3 to 9).
- *Delivered:* `OnSimpleVolumeChanged`, `OnChannelVolumeChanged`,
  `OnStateChanged` (inactive to active, active to inactive, and to expired
  when the last client goes), `OnDisplayNameChanged`, `OnIconPathChanged`,
  `OnGroupingParamChanged`, each from a call in this process; and
  `OnSessionDisconnected(DisconnectReasonDeviceRemoval)` when the
  session's endpoint is removed (D490).
- *Never delivered:* `OnSessionDisconnected` for the other reasons. There
  is no audio service to stop (`DisconnectReasonServerShutdown`), no WTS
  session (`SessionLogoff`, `SessionDisconnected`), no exclusive mode
  (`ExclusiveModeOverride`), and no device-format change that ends a
  stream (`FormatChanged`): SDL keeps streams running across its own
  format change (D473), and the mix format does not change. No other
  process or Sndvol changes a session either.
- *How.* The call that causes an event queues it and wakes the worker,
  which calls the clients after the call returned or concurrently with
  it, in the order the events were queued. The event-context pointer
  points at the DLL's copy of the caller's GUID ("The session manager
  includes the EventContext pointer value"; the value is preserved, the
  copy lives for the call), or is NULL when the caller gave NULL. Strings
  and volume arrays are copies valid for the call ("Assume that the array
  remains valid only for the duration of the call"). At most 64 events
  wait; past that the oldest is dropped and `mmdevapi: session events
  lost` is logged once. **To check:** whether Windows calls in the
  caller's thread or another; no probe line.

**8. IAudioSessionManager and IAudioSessionManager2 (amends D480 item 6).**
`IMMDevice::Activate` with either IID on an active endpoint gives one
object with IAudioSessionManager2's vtable and the free-threaded marshaler
aggregated (D320, as the device objects). D480 item 6's temporary
`E_NOINTERFACE` and its restriction line end.
- `GetAudioSessionControl(guid, flags, out)`, `GetSimpleAudioVolume(guid,
  flags, out)`: NULL `out` is `E_POINTER`; `*out` is NULL on every
  failure; NULL or GUID_NULL is the default session; the session is made
  when absent. `flags` is cross-process when it has
  `AUDCLNT_STREAMFLAGS_CROSSPROCESS` (GetAudioSessionControl: "the status
  of the flags for the audio stream") or is non-zero
  (GetSimpleAudioVolume: "Set to TRUE if the session is cross-process").
  The endpoint gone or absent is `AUDCLNT_E_DEVICE_INVALIDATED`. **To check
  (r2 `sess-manager2`, `sess-simplevol-default`, `sess-control-default`).**
- `GetSessionEnumerator`, `RegisterSessionNotification`,
  `UnregisterSessionNotification`, `RegisterDuckNotification` and
  `UnregisterDuckNotification` answer `E_NOTIMPL`, with NULL in the out
  pointer where there is one, and log once `restriction
  wasapi-session-enumeration absent: ...`. D477 item 1 leaves out the
  session enumerator and IAudioSessionNotification. A duck notification
  could never fire in minwine, and accepting it would be a success stub.
  The pages document no code for an absent feature, so the one that says
  so is used. **To check:** no probe line calls them.

**9. GetService (amends D486 item 1).** On an initialised, live client,
render or capture: `ISimpleAudioVolume`, `IChannelAudioVolume` and
`IAudioSessionControl` give new objects of the client's session, each
holding a reference on its session entry (not on the client: they outlive
it, as Windows' session objects do). D486 item 1's restriction line ends.

**10. Disconnected sessions.** A session whose endpoint was removed is
marked disconnected (D490) and taken off its key, so a client made later
on a returning endpoint opens a new session. Its objects then answer
`AUDCLNT_E_DEVICE_INVALIDATED` from every method whose page lists it,
except `UnregisterAudioSessionNotification`, which still works so the
client can release its registration.

**Rules out.**
- A cross-process session presented as shared with other processes.
- A session volume the samples do not show, or a channel matrix invented
  for a stream of another channel count.
- A callback into a session client after its `Unregister` returned.
- Session enumeration or duck notifications answered as if supported.
