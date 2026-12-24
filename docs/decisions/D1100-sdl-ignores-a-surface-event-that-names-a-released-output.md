# D1100. SDL ignores a surface event that names a released output, a second patch to the pinned SDL (amends D497)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** The pinned SDL 3.4.20 gets a second patch,
`xtask/patches/sdl-3.4.20-wayland-released-output.patch`. Its handlers of
`wl_surface.enter` and `wl_surface.leave` return at once when the output is
NULL. The archive pin does not change.

**Why.** Under sway 1.12 both programs measured below ended with 0xC0000005 when
the display changed its mode. At each display change minwine binds the outputs a
second time to read their names and order, and releases them (D1035). The
compositor announces the window's output on that second object. The event arrives
after the release, and libwayland passes NULL for an object that is gone.
`handle_surface_enter` read the user data of that NULL output (gdb:
`wl_proxy_get_user_data` from `handle_surface_enter`, in `Wayland_PumpEvents`; the
Wayland log: `wl_output#101.release()`, then `wl_surface#60.enter(nil)`).

SDL's own output object stays bound, and its events are not affected. The patch
only drops an event about an object SDL does not own.

**Measured.** Headless sway 1.12, the output's mode changed while the program runs:

| Program | Before | After |
|---|---|---|
| OpenTTD 15.3 (OpenGL) | 14 of 14 runs crash at the first change | 5 runs, 3 changes each, none |
| a Direct3D 11 program (DXVK) | 1 of 1 crashes at the first change | 5 runs, 4 changes each, none |

The crash is older than this milestone's last commits: the build of 2fd8d690 has
it. Other compositors were not tried. No automated case covers it, as the
conformance runner does not change the output's mode.

**Ruled out.** Not releasing the second object: it would have to live as long as
the display and be tracked at each hotplug. Any client that releases an output
can meet the same event, so the handler is the place to fix.
