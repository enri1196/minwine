# D494. M9 Task 32: following clients from the default device interfaces (amends D483, D486, D489)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A client that `ActivateAudioInterfaceAsync` makes from
`DEVINTERFACE_AUDIO_RENDER` or `DEVINTERFACE_AUDIO_CAPTURE` (D493 item 6)
is a *following* client: it is bound to "the default" of its flow, not to
an endpoint. Its `Initialize` opens a following operation 114 stream
(OPEN with no endpoint GUID, D468, D475), which the runtime reroutes when
the default changes or the default device goes (D474 item 5). The stream
keeps playing or recording on the new default and is never invalidated by
a device loss. Every other client (`IMMDevice::Activate`, an endpoint's
SWD path) stays fixed, as D483 item 1 decided. This is D477 item 4's
following stream, taken by the agent in Task 32's slice 6 from Microsoft
Learn's "Automatic Stream Routing" and "DEVINTERFACE_XXX GUIDs" pages,
read on 2026-11-28.

**Why.** "Automatic Stream Routing": "whenever the default audio device
changes, an app's audio playback stream is seamlessly transferred from the
previous default audio device to the new default audio device", and from
Windows 10 version 1607 a WASAPI program takes part by activating through
`ActivateAudioInterfaceAsync` with `DEVINTERFACE_AUDIO_RENDER` or
`DEVINTERFACE_AUDIO_CAPTURE`: "it will participate in the automatic stream
routing feature". Its example is a device that arrives (headphones) and
goes again, the audio moving each time. DEVINTERFACE_XXX GUIDs: passing
either GUID "activates the requested interface on the default audio
[render or capture] device". SDL migrates a following stream's logical
device the same way (D468 "Default migration", D474 item 5's evidence).

**1. The client (amends D483 items 1 and 5).** The object, its vtable,
its states and every check stay D483's to D488's. Only what "the endpoint"
means changes: for a following client it is the default of its flow at
the time of each call.
- `GetMixFormat`, `IsFormatSupported` (its FORMAT names no endpoint, so
  operation 114 checks against the default), `GetDevicePeriod`,
  `GetBufferSizeLimits` and IAudioClient3's queries answer for the
  current default.
- `Initialize` checks the format against the current default's mix format
  (D484) and sizes the buffer from its SDL device buffer (D483 item 5).
  The stream's format, buffer size, latency and period then stay fixed for
  the client's life, as for a fixed client: GetStreamLatency's page says
  the value "will not change for the lifetime of the IAudioClient object".
  After a reroute SDL converts to the new device (D468).
- With no default of the flow, these calls answer
  `AUDCLNT_E_DEVICE_INVALIDATED`, the code each of these pages gives for a
  device "made unavailable", as a fixed client's endpoint that is gone.
  **To check:** no probe line; a native observation with no device left.

**2. Rerouting (amends D486 item 6).**
- A following stream is never invalidated: the runtime invalidates only
  the fixed stream a device loss names (D474 item 5). So a following
  client never answers `AUDCLNT_E_DEVICE_INVALIDATED` because a device
  went, and no `AUDCLNT_E_DEVICE_INVALIDATED` recovery (D486 item 6) is
  needed: that is the point of the routing page.
- A reroute keeps the stream's format, counters and epoch (D468): the
  padding, the clock and the capture packets go on without a step. The
  relay sets the stream's event at a reroute (D474 item 5's notice), so an
  event-driven client wakes and refills.
- After a reroute, the endpoint queries of item 1 answer for the new
  default. **To check:** no probe line covers a default change; a native
  observation (Windows may keep the mix format the client initialized
  with).
- While no default exists, the stream stays open and plays or records
  nothing; padding may stop draining. **To check:** a native observation.

**3. The session (amends D489 item 1).** The client joins the session
keyed by the endpoint that is the default at its `Initialize`, with its
session GUID and cross-process flag, as a fixed client on that endpoint
would. The session does not move with a reroute. If that endpoint is
later removed, D490 item 2 disconnects the session
(`OnSessionDisconnected(DisconnectReasonDeviceRemoval)`, its objects then
`AUDCLNT_E_DEVICE_INVALIDATED`) while the stream itself follows the
default. **To check:** Microsoft does not document what happens to a
routed stream's session; a native observation with a removed default.
The session's volumes keep applying to the stream (GAIN, D489 item 5)
until then.

**4. Testing.** The `m9_wasapi_activate` fixture (D496) plays through a
following render client while the profile's own PipeWire instance moves
the default to `minwine hotplug sink` and back, with the `audio-default`
key (D495), and xtask's capture of `minwine test sink` shows which tones
reached it.

**Rules out.**
- A following client invalidated by a device loss, or one that needs the
  program to re-activate after a default change.
- An `IMMDevice`-activated or SWD-path client that follows the default.
- Treating any "to check" point above as Windows' behaviour in a test that
  compares with Windows.
