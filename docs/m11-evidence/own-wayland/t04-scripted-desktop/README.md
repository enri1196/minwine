# T04: the scripted desktop with SDL

Recorded 2026-12-30 on the machine of T01, sway 1.9 headless. Task T04 of
`docs/plans/wayland-without-sdl-tasks.md`.

`cargo xtask scripted-desktop --repeat 3` (`sdl.txt`): all 14 steps passed in all three rounds. A step passes
when `scripted_desktop.exe` printed exactly its lines and then nothing. The steps are a key, Shift with a key, a
click, a double click, the wheel both ways, a menu by keys, by the mouse and closed by Escape, a context menu,
typing in an edit control, copying, pasting, and leaving by the menu.

- The expected lines are minwine's with SDL, read against Windows' documentation. They are no native run.
- **Not in it:** what another program puts on the clipboard, input methods, touch and pen, dragging and
  resizing a window, and how anything looks. Later tasks have cases of their own for those.
