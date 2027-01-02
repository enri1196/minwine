# D1652. M11: minwine draws a small title bar where the compositor draws none (amends D341, D1228)

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

In the windows minwine makes itself (D1647), a window that is to have a title
bar gets one of minwine's own where the compositor leaves that to the program:
it has no `xdg-decoration`, as GNOME's Mutter, or answers `client_side`. The
user chose this on 2026-12-30 over libdecor, which wants to make the window
itself, and over no title bar at all.

- The bar is 32 logical units high, on a subsurface above the window's own
  surface. It has the title in the caption's font, cut with "…" when it is too
  long, and the signs to minimize, maximize and close. Its picture has the
  screen's pixels.
- The program's part keeps its size, and the program is told nothing of the
  bar, as with a compositor's title bar (D341). For the compositor the bar is a
  part of the window: of a size it gives, the program's part is 32 units less
  high. The frame that `GetWindowRect` reports stays Windows' own.
- A fullscreen window has no bar, so a smaller mode's picture is in the middle
  of the whole monitor as before (D1228). Menus have none, nor has any window
  under gamescope, which shows one window alone.
- The bar is not drawn by the program's frames: a title or a focus that
  changes is shown without waiting for the program's next frame.
- While the compositor's answer is not there yet, minwine takes it that the
  compositor draws the bar, so none flashes up.

`sys` has no fonts. The runtime gives it a function that draws a title with the
fonts the program's own text has.

It does not look like GNOME's own title bars, and there is no shadow.
SDL's windows keep libdecor's bars as long as they exist.
