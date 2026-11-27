# D472. M9 Task 31: endpoint occurrences, defaults by name and the failed start (amends D467)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Three rules of D467's endpoint table change, found while
implementing it (Task 31 slice 2):
1. A device takes the lowest free occurrence, not its place in
   instance-id order.
2. The default endpoint is resolved again from SDL's default *name* after
   every pump.
3. The platform remembers a failed audio start, and the runtime logs the
   restriction.

The GUID's input and its namespace are now fixed exactly. The rest of D467
stands.

**1. Occurrence.** D467 gave a device's occurrence as "its place, from 0,
among the present devices with the same direction and name, in SDL's
instance-id order". That rule can give a newcomer the GUID of a device
that is still present:
- devices A and B share a name, so A gets 0 and B gets 1;
- A is unplugged and comes back as A', which has a higher instance id;
- among the present devices A' is now second, so it gets occurrence 1:
  B's GUID.

Instead, a device that arrives takes the **lowest occurrence, from 0, that
no active endpoint with its direction and name holds**.
- *At start*, devices arrive in instance-id order, so this gives the same
  occurrences as D467's rule.
- *Later*, it also gives the same result, unless a same-named device left
  in between. In that case the newcomer takes the freed occurrence, and
  with it the GUID of the device that left. This is Windows' behaviour for
  a replugged device: its endpoint ID comes back.
- *Its limit:* when two same-named devices both leave and only the second
  comes back, it takes the first one's GUID. SDL gives nothing beyond the
  name to tell them apart (D466 item 2).

**2. Defaults by name.** SDL reports the default device of a direction
only by name (`SDL_GetAudioDeviceName` on the default id). The default
endpoint is the active endpoint of that direction with that name. Among
several with that name it is the one with the lowest occurrence, a guess
that SDL cannot settle.
- The default is resolved again after every pump. A removal or an arrival
  that changes which endpoint the name means therefore counts as a default
  change.
- A pump queues at most one default-change notification per direction, for
  the net change. A removed default that is replaced in the same pump gives
  "removed" and then "default changed" to the new endpoint, with no
  intermediate "no default".

**3. The failed start.** `platform` has no log. When the first audio start
fails (no PipeWire, or another driver), the platform remembers the failure
and answers every later start with it, without initialising SDL again. The
endpoint table stays empty. The runtime logs
`restriction audio-unavailable: <error>` once per process, from the first
failed answer (as the gamepad start does), and answers the guest as D467
says.

**The GUID, exactly.** The input to D467's version-5 UUID is:

```text
direction ++ 0x00 ++ name ++ 0x00 ++ occurrence
```

- `direction` is the ASCII `playback` or `recording`.
- `name` is SDL's UTF-8 bytes, not normalised.
- `occurrence` is ASCII decimal, with no sign and no leading zeros.

The namespace is `34187a81-641e-4a37-8855-b14b89202ce0`, a random version-4
UUID drawn once and never to change. The guest sees the UUID as a Windows
`GUID`: Data1 to Data3 come from the UUID's big-endian fields and Data4 is
its last 8 bytes. The SHA-1 is original safe code in `platform`, tested
against the FIPS 180 vectors. The UUID is tested against RFC 9562's
example.

**Rules out.**
- Two active endpoints with one GUID.
- A newcomer taking an active device's GUID.
- Re-initialising SDL's audio on every start after a failure.
- A GUID that depends on anything except the direction, the name and the
  occurrence.
