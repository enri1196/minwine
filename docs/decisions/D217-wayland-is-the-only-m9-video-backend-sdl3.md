# D217. Wayland is the only M9 video backend (SDL3)

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D1647, D1648
- **Superseded by:** —

Recorded 2026-11-07 from the user's M9 plan (§1, §4).

- SDL3 is built with Wayland and without X11. Production windows are native
  Wayland surfaces. The pinned SDL3 version and its full revision are fixed in
  Task 02.
- No X11, XWayland, SDL2 or old-kernel fallback is built or accepted.
- Mock and dummy video drivers are test doubles, selected only by explicit test
  configuration, never as automatic fallback.
- A missing mandatory facility gets a capability diagnostic, not emulation.

Rules out: an XWayland window as evidence of a passing GUI profile (Task 04
states this explicitly).
