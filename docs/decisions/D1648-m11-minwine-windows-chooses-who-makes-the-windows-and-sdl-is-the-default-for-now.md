# D1648. M11: MINWINE_WINDOWS chooses who makes the windows, and SDL is the default for now

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The host variable `MINWINE_WINDOWS` chooses the windows of a process: `own`
for minwine's (D1647), `sdl` or nothing for SDL's. Any other value ends the
start with an error that names the two. SDL is the default until minwine's own
windows have passed the plan's step 8, and the variable goes with SDL's window
code in step 9. This amends D217. The user agreed to the plan on 2026-12-30.

There is **never an automatic fallback** from one to the other. If the
compositor lacks something minwine cannot do without (`wl_compositor`,
`xdg_wm_base`, `wl_shm`, `wl_seat`, `wl_output`), or the connection is lost,
the log says so and window calls fail. A silent change to SDL would hide exactly the faults the
setting is there to find.

With `own`, the log gets one line with the protocols the compositor offers and
one with those it lacks and what is lost without them. A window command that is
not built yet is refused, and the log names it once. Gamepads and sound do not
depend on the setting.

It replaces part by part replacement of SDL in the running path, which would
have needed two owners on one connection, with two seats and two cursors.
