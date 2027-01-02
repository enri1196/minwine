# T17: the cursors of minwine's own windows

`cursors.c` shows another cursor for every 60 pixels: arrow, I-beam, wait,
cross, NWSE, size all, no, hand, help, the program's own (half red, half blue
at an alpha of 128), and none. `shots.py` starts a headless sway 1.9 (its
`cursor-shape` is there), moves a virtual pointer over each and photographs it
with `grim -c`. The theme is Adwaita. Taken on 2026-12-31 in a container
without a GPU; `MINWINE=target/debug/minwine shots.py out.png own|sdl <scale>
[NAME=value...]`, with `cursors.exe` beside it.

`scale-1.png`, from the top:

1. our windows;
2. SDL's windows: the same pixels as 1;
3. our windows with `MINWINE_WAYLAND_WITHOUT=wp_cursor_shape_manager_v1`, from
   the cursor theme: the same pixels but for the wait cursor, which moves;
4. as 3, without any cursor theme: minwine's own images.

`scale-1.5-and-2.png`: 1 to 3 at a scale of 1.5, then at 2. SDL's are the same
but for the edge of the own cursor's half-transparent part, which SDL blends in
linear light. From the theme a cursor is up to a pixel off sway's.

The wait cursor from the theme moves: 11 pictures of it, half a second apart,
are 11 different ones.
