# D1205. M11: a fullscreen window in an emulated mode has the mode's size, and the compositor scales it (amends D341, D342, D754)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1228
- **Superseded by:** —

A window that covers its monitor while the process runs in an emulated mode
(D342) is fullscreen in that mode: its SDL window, its Vulkan surface and its
GDI frame have the mode's size, and the compositor scales the picture to the
output with its aspect kept. The output's own mode does not change.

**Context.** Before this, only GDI's frame was scaled. The Vulkan surface
under a program in 1280x720 had the output's 1920x1080, so a Direct3D
picture filled the top left corner and the rest stayed black (Batman: Arkham
City's introduction film; `m11_d3d9_fullscreen` and its 32-bit twin show it
too: both widths had the fault).

**What Windows does.**
- *Documented:* a fullscreen Direct3D 9 device takes a mode of the
  adapter's list and changes the display to it. The Vulkan specification makes
  `currentExtent` of a Win32 surface the client's size. How a mode smaller
  than the panel is shown is a setting: `DISPLAYCONFIG_SCALING` names
  identity, centred, stretched, aspect ratio kept and centred, custom and
  preferred, and `dmDisplayFixedOutput` names default, stretch and centre.
- *Inferred:* which of these a computer uses when nobody has chosen is the
  graphics driver's or the panel's matter. minwine keeps the aspect, as D342
  did for GDI.

**How.**
- SDL's Wayland driver shows a mode with a `wp_viewport`. minwine picks the
  mode from SDL's list: the program's size, else the largest mode of the
  closest shape. SDL has no 1366x768, so that size uses 1920x1080 on a
  1920x1080 output, and the 0.05% between the two shapes is stretched.
- The surface has the mode's size whichever SDL mode shows it, so the program
  and the driver see no scaling.
- The pointer is mapped over the picture shown. A Vulkan surface fills the
  native window, so only GDI's frame has borders inside it.
- A change of the mode is a change of the fullscreen window that covers the
  monitor in it, also when no window moves. A window that no longer covers its
  monitor after a mode change stays as it is until the program moves it.
- Between modes of different shape the window leaves fullscreen first, as
  between outputs (D1020): sway 1.12 answers a smaller fullscreen surface of a
  floating window with a configure of that size, and SDL fits the next
  mode into it.
- A compositor may answer a size when the program has already asked for
  another. An answer within 250 ms to a size since replaced is no resize by
  the user: the window goes to the last size asked (D341 took the last
  report as the compositor's wish).
- The display list keeps the output's own mode while a window is fullscreen in
  another.

**Unchanged.** A window in the desktop's own mode, fullscreen or not, has the
size it had. When a process ends, its mode ends with it (D342).

**Limits.** The compositor places the picture and draws the black around it.
sway 1.12 centres a 4:3 picture of a tiled window, but leaves that of a
floating one at the left edge. The pointer follows the picture in both.

**Rules out** changing the output's mode, and a second scaling pass in minwine
for Vulkan surfaces.
