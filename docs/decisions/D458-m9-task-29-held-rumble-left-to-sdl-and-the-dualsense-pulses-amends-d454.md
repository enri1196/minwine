# D458. M9 Task 29: held rumble left to SDL, and the DualSense's pulses (amends D454)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine keeps a held vibration alive only as D454 says. It
sends one `SDL_RumbleGamepad` request with SDL's longest duration when the
setting changes, and the runtime re-arms it every 30 s. Between those
requests SDL is in charge: it re-sends the held values to its driver
every 2 s (`SDL_RUMBLE_RESEND_MS`). minwine adds no device-specific
keep-alive. As a result, a held rumble on a DualSense over USB comes out
as pulses about 2 s apart rather than continuous vibration. This is a
known limitation of the pinned SDL with that pad. The user chose this on
2026-11-26, against a 100 ms keep-alive for PS5 pads (first recorded in
this entry's draft and implemented, then withdrawn before any commit) and
against the same keep-alive for every pad. The user objected to
device-specific code beside SDL and will report the behaviour to SDL
upstream themselves.

**Evidence** (the physical session of 2026-11-26,
`docs/m9-evidence/task29-physical-wayland`: a DualSense, 054c:0ce6, on USB
through SDL 3.4.20's HIDAPI PS5 driver; a Steam Controller through its
dongle, 28de:1304).
- *Through minwine:* `m9_xinput.exe hands` and the scratch guest
  `xrumble.c` (one XInputSetState for 5 s). The DualSense gave a short
  pulse; the Steam Controller rumbled for as long as A was held.
- *SDL alone* (the scratch programs in that folder, no minwine): one held
  request gave separate pulses about 2 s apart (SDL's resend). The same
  request re-sent every 100 ms, with the value alternating by 1 so that SDL
  passed each one to the driver, gave continuous vibration. SDL alone with
  each of minwine's habits added in turn gave the same pulses. Each
  request to this pad fades within about a second; SDL passes an
  unchanged value to no driver (`SDL_joystick.c` 2052 to 2056) and
  resends only every 2 s (2779 to 2785).

**Consequences.** XInputSetState's status line names the limitation.
Programs that set a vibration once and hold it get pulses on a DualSense
over USB. Programs that refresh their vibration with changing values get
continuous rumble. A Steam Controller, and pads whose rumble lasts until
it is changed, are unaffected. If a later SDL pin changes this, the
physical check is to be repeated.

**What this rules out.** Patching SDL (it is used unmodified, D89),
device-type checks in minwine's rumble path, and a re-send of every
held vibration at a short interval.
