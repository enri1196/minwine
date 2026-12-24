# D1105. SDL ends a window's tiled state when it hides it, a third patch to the pinned SDL (amends D497)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** The pinned SDL 3.4.20 gets a third patch,
`xtask/patches/sdl-3.4.20-wayland-hidden-tile.patch`. `Wayland_HideWindow` clears
the window's `tiled` flag. The archive pin does not change.

**Why.** A program that hid its window in a tile, sized it while hidden and showed
it again kept the size it asked for, and the rest of the tile stayed empty. SDL
keeps the size of a window that floats apart from the one it has in a tile, and
does not store a size as the floating one while `tiled` is set. The flag stayed set
while the window was hidden, so the floating size was an older one: the tile's,
stored by an earlier show. The next show assumed that older size, and SDL
drops a compositor's size equal to the one it last assumed. The tile's was equal, so
nobody was told of it.

An unmapped window has no tile, so a size set then is its floating size.

Under sway the fault shows only since D1101: before, a client 19 rows short of the
tile made the two sizes differ by chance. Under COSMIC's tiling it was there before.

**Measured.** A program that shows, hides, sizes and shows an overlapped window, in a
headless sway 1.12 of 1280x800. Client after the show of a window sized to
624x441 while hidden:

| | tiled | floating |
|---|---|---|
| D1101 without the patch | 624x441 (4 of 4 runs) | 624x441 |
| with it | 1280x800 (3 of 3 runs) | 624x441 |

All other steps of the program give the same messages with and without the patch.
Under COSMIC with tiling on, nested in the headless sway, that client was 624x441
before and is the tile's 1264x748 with the patch, in 2 of 2 runs. No automated case
covers it, as it needs a tiling compositor.

**Ruled out.** Setting SDL's own `floating` flag of the window as well: it would also
change windows hidden while maximized or full screen, and the fault does not need it.
