# D375. M9 Task 26: app identity: app id, title, icon and an opt-in desktop entry

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D400
- **Superseded by:** —

**Context.** The task asks for the app id, title, icon and desktop-entry
metadata to come from a declared prefix or app identity, with no automatic
global installation, and for the actual identity to be observable in
diagnostics (Appendix A: "xdg-toplevel-icon / app-id / desktop entry").
Until now every minwine window had SDL's default app id. SDL 3.4.20 reads
the app id (`SDL_HINT_APP_ID`) once per window at creation and sets it on
the `xdg_toplevel`; `SDL_SetWindowIcon` uses `xdg-toplevel-icon-v1` when
the compositor offers it.

**Decision.**
- *The identity* of a process is an app id, a display name and an icon
  source. The app id is declared with `minwine run --app-id <id>` (letters,
  digits, `.`, `-` and `_`, at most 255 bytes; anything else is refused at
  launch) and otherwise derived from the program: `minwine.` followed by
  the executable's file stem in lower case with every other character
  replaced by `_` (`notepad++.exe` gives `minwine.notepad__`). The display
  name is the version resource's FileDescription, else the file stem. A
  child process started by the program derives its own from its own
  executable; the declaration does not pass to it.
- *Applied once, before any window:* the platform owner sets
  `SDL_HINT_APP_ID` and `SDL_SetAppMetadata` (name, and the version
  resource's ProductVersion) before it initializes video, so every
  toplevel of the process carries it; popups (D370) have none, as Wayland
  defines.
- *The title* of a toplevel is its window text (D344).
- *The icon* of a toplevel is the window's big icon (WM_SETICON), else its
  class's icon (D369), converted to ARGB at its native sizes (the small icon
  too when it differs) and set with `SDL_SetWindowIcon` whenever the
  window's or class's icon changes; a compositor without
  `xdg-toplevel-icon-v1` keeps showing the desktop entry's icon or a
  generic one.
- *The desktop entry* is never installed automatically. `minwine
  desktop-entry --prefix <dir> [--app-id <id>] <program> [--output <file>]`
  writes one to standard output or to the file the user names: Name from
  the display name, Exec running the program through minwine with the same
  prefix and app id, StartupWMClass the app id, Icon a PNG extracted from
  the program's first RT_GROUP_ICON next to the output file (or none).
  Installing it under `~/.local/share/applications` is the user's act.
  Without a matching entry the compositor's launcher and task list may show
  a generic icon: that is the documented limit.
- *Diagnostics.* When the first window is created the runtime logs one
  line with the app id, whether it was declared or derived, the display
  name, and whether `xdg-toplevel-icon-v1` is present; each icon set that
  fails is logged once per window. The `m9_focus` fixture prints the
  identity it was launched with so the physical run can compare it with
  what the compositor shows.

**Rules out:** writing desktop files, icons or MIME associations outside
the paths the user names; an app id shared by unrelated programs by
default; a different app id per window of one process.
