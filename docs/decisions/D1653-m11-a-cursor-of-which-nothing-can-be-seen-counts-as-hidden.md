# D1653. M11: a cursor of which nothing can be seen counts as hidden (amends D432)

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A cursor whose image is transparent everywhere counts as hidden, like a null
cursor and a ShowCursor count below 0. So a clip inside the window's client
with such a cursor starts relative mode (D432), and a focused fullscreen
window with one holds the pointer (D995).

**Context.** SDL3 on Windows does not call `SetCursor(NULL)` to hide the
cursor: it sets a cursor whose mask is all transparent. In its relative mode
it registers for raw input and clips the cursor to a small place in the
client's middle. minwine did not take that for relative mode. It held the
pointer in one pixel, and as Wayland then sends no motion, the program's mouse
was dead. Chocolate Doom 3.1.1, whose SDL2 runs on the SDL 3.2.20 beside it,
could not look around with the mouse, in SDL's windows or in minwine's own.
With this it can, in both (seen with a scripted mouse under sway, 2026-12-31).

**What does not change.** ShowCursor's count and what GetCursor answers. A
cursor with inverting pixels is not transparent: Windows shows them.

**Rules out:** relative mode for a program whose cursor can be seen.
