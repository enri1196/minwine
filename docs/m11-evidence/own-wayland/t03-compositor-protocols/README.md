# T03: what each compositor offers

Recorded 2026-12-30 with `cargo xtask wayland-globals`. Task T03 of `docs/plans/wayland-without-sdl-tasks.md`.
The compositors are Arch Linux's packages of that day, run without a screen or a graphics card.

| file | compositor | started as |
|---|---|---|
| `kwin.txt` | KWin 6.8.4 | `kwin_wayland --virtual` |
| `mutter.txt` | Mutter 51.2 | `mutter --headless --virtual-monitor 1280x800` |
| `sway.txt` | sway 1.12 | `WLR_BACKENDS=headless WLR_RENDERER=pixman` |
| `cosmic.txt` | cosmic-comp 1.12.0 | `COSMIC_BACKEND=winit`, as a window of the sway above |
| `gamescope.txt` | gamescope 3.17.4 | `--backend headless --expose-wayland -W 1280 -H 800` |

- **COSMIC's list lacks `zwp_relative_pointer_manager_v1` only because it ran as a window.** On a real screen it
  has it: version 1.12.0 makes it in `src/backend/kms/mod.rs`, line 287, and nowhere else.
- **Without a graphics card** some globals are not made, such as `zwp_linux_dmabuf_v1` and those of explicit
  synchronisation. None of them is in the plan's table.
- On KWin and Mutter the desktop's own session may add globals of its shell; what minwine uses is the
  compositor's.

## gamescope with input

`scripted_desktop.exe` with SDL (minwine at 64609197), and `eiscript.c` sending through gamescope's libei
socket. gamescope needs exportable memory, which the software Vulkan driver takes from `/dev/udmabuf`; the
container has none, so `udmabuf-shim.c` was preloaded into gamescope.

- **Keys, motion, buttons and menus work.** A key gave WM_KEYDOWN, WM_CHAR and WM_KEYUP; clicks came at the right
  place; File opened by Alt+F and by a click, and an entry chosen by key and by mouse gave its WM_COMMAND.
- **The window's picture does not change, and here stays black.** gamescope makes one texture for each `wl_buffer`
  and never reads its memory again (`import_commit` and `s_BufferMemos`, `src/steamcompmgr.cpp`, 3.17.4).
  minwine's presenter (D1031) reuses its buffers, whose first content is the empty window.
- **A new `wl_buffer` for each commit cures it.** `buffer-reuse.c` paints red, green and blue in turn, one second each.
  With one buffer (`same`), three screenshots a second apart were all red. With a new `wl_buffer` on the same memory
  for each commit (`new`), they were green, blue and red.

Vulkan's frames are not `wl_shm` buffers, so a game's picture is not affected by this.
