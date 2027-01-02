# D1228. M11: the picture of a smaller mode is in the middle, on black, also where the compositor leaves it at the corner (amends D1205)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1651, D1652
- **Superseded by:** —

On KWin and on sway, minwine puts a black surface of the output's size below a
fullscreen window whose picture has another shape than the output, so that the
picture is in the middle of it. Everywhere else the compositor places the
picture, as D1205 has it.

**What the protocol says.** `xdg_toplevel.set_fullscreen` (xdg-shell): "If the
surface doesn't cover the whole output, the compositor will position the
surface in the center of the output and compensate with with border fill
covering the rest of the output. The content of the border fill is undefined,
but should be assumed to be in some way that attempts to blend into the
surrounding area (e.g. solid black)." The place is thus the compositor's to
give, and SDL 3.4.20 relies on it: its hint for the mode's scaling chooses the
size, never the place.

**What compositors do.**

| compositor | place | border | known from |
|---|---|---|---|
| cosmic-comp 1.0.0 | the middle | its own dark grey | runs, nested in a private headless sway |
| sway 1.12, tiled window | the middle | black | runs |
| sway 1.12, floating window | the left edge | black | runs |
| Mutter from 43 | the middle | — | SDL's comment only |
| KWin 6 | the corner | none | its source and KDE bug 461063, open; no run |

**KWin is untested.** It is not installed on the machine this was made on. That
it needs the black rests on: its `XdgToplevelWindow::handleRoleCommit`, which
moves a fullscreen window's frame to the output's top left corner whatever its
size; the open bug report; and SDL's main branch, which does the same as this
decision on KDE. That the black works there rests on that branch, too. A run
on a KDE desktop should confirm it.

**How.**
- One black pixel, scaled by a `wp_viewport` to the output's size, in a
  subsurface below SDL's surface, begins left of it or above it. A window that
  sets no geometry has the rectangle around its surfaces, so the compositor
  places the whole on the output.
- SDL's surface stays the program's own, with its Vulkan swapchain or GDI
  buffers and its coordinates. No frame is copied, and the pointer needs no
  other mapping. The black takes no pointer input.
- The black waits for the next commit of SDL's surface, as SDL's viewport
  does, so both change together.
- A window that leaves fullscreen from such a picture waits for the
  compositor's answer before its next frame. Otherwise sway takes that frame's
  size as the one a floating window wants, and answers with it.
- A menu over the picture opens at its place in the picture, in its own size.
- KWin is known by its global `kde_output_order_v1` (D1035), sway by
  `SWAYSOCK`. `viewporter.xml` is vendored from SDL 3.4.20's own copy and
  generated as D1035 has it; no crate is added.

**Rejected: the black everywhere.** cosmic-comp centres by the size of the
rectangle around the surfaces, but then puts SDL's surface, not that rectangle,
at the result (`fullscreen_geometry_for_surface`): with the black the picture
stood at the left edge, without it in the middle. SDL's comment warns of such
compositors as well, and masks on KDE only.

**Rejected: `xdg_surface.set_window_geometry`.** It gave the same picture, but it
cannot be taken back, and each later size of the window had to be asked again.

**Limits.** On cosmic-comp the border is its grey. A compositor without
`xdg-decoration` (GNOME, where SDL uses libdecor), `viewporter` or
subsurfaces places the picture itself. An SDL that masks on KDE itself (its
3.6) makes the KWin half unnecessary: remove it with that update.

**Tests.** `sdl::bars`' unit tests (4:3 on 16:9, 16:9 on 16:10, 4:3 on 5:4) and
`m11_d3d9_fullscreen` with its 32-bit twin, whose pointer checks follow the
picture. The pictures were looked at on 1920x1080 and 1920x1200.
