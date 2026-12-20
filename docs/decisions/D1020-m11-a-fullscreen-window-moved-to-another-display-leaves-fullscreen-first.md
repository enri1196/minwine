# D1020. A fullscreen window moved to another display leaves fullscreen first

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When minwine asks SDL for fullscreen on a display and the window is already
fullscreen on a different one, it first leaves fullscreen and waits for the
compositor (`SDL_SyncWindow`), then sets the target display and goes
fullscreen there.

Context: the user reported on 2026-12-20 that switching God of War Ragnarök
from screen 1 to screen 2 in its settings did nothing. The window trace showed
the game placing its window on the second monitor's rectangle and minwine
asking for fullscreen on that output, with no answer from the compositor.
SDL counts a fullscreen request on a window that is already fullscreen as
done, so the window stayed. Leaving fullscreen alone was not enough: without
the sync, SDL merged the leave and the new request into nothing. Checked
with two outputs on a headless sway, then by the user on COSMIC (display 3 to
4), where the game moved and came back.

This rules out moving a fullscreen Wayland toplevel by position alone: SDL
refuses positions for toplevels on Wayland.
