# D1647. M11: minwine owns its Wayland connection, its windows and their input

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine makes its own Wayland connection, creates its own windows on it and
reads their keyboard, mouse, touch and pen itself (`crates/sys/src/wayland.rs`).
SDL3 is kept for gamepads and joysticks only. This amends D217, D220, D228,
D231, D236, D337, D376, D432, D1031 and D1032 wherever they give windows or
their input to SDL.

The user asked for it on 2026-12-30 and called the plan sound the same day
(`docs/plans/wayland-without-sdl.md`; its sections 2 and 3 have the reasons).

- **Input goes with the windows.** A compositor sends keys and mouse events
  only to the client whose surface has the focus. SDL can take a foreign
  `wl_surface`, but only on a connection it shares, and it then still owns the
  seat, the cursor and the focus rules. Keeping SDL for input would keep the
  part that causes the work, so SDL's external windows are not used.
- **What stays.** Wayland is still the only display protocol: no X11, and no
  fallback to it (D217). The connection still belongs to the process's main
  thread and is still driven by commands (D220, D231). GDI frames still go out
  in minwine's `wl_shm` buffers (D1031), from then on for its own surfaces.
- **Until SDL's windows are removed** the entries above describe the default,
  which SDL still draws (D1648). D236 is replaced when they go.

It rules out a shared connection with SDL, two owners of one window, and
libdecor.
