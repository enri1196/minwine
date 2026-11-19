# D383. M9 Task 26: the clipboard's Wayland bridge as built (amends D368)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Slice 5b connects the process clipboard (D368, D382) to
other Wayland clients through SDL. It was exercised on the COSMIC desktop
against `wl-copy` and `wl-paste` with a throwaway guest program: text set
in minwine was read by `wl-paste`, text set by `wl-copy` was read by
GetClipboardData, and a delayed CF_UNICODETEXT was rendered by its owner's
WM_RENDERFORMAT for `wl-paste` through the bounded wait, in the runs where
the program's window had the keyboard focus. In a run where it did not,
SDL reported a selection with no types and the compositor ignored the
program's next offer.

**Decision.**
- *The offer* is made before CloseClipboard finishes after a change:
  user32 passes the runtime each format's bytes (CF_UNICODETEXT as
  UTF-16; CF_TEXT or CF_OEMTEXT alone converted to it) or a delayed mark,
  and the runtime offers their MIME types (D368) with
  `SDL_SetClipboardData`. SDL's data callback asks a provider that reads
  that snapshot on the main thread, text served as UTF-8 without its NUL.
- *A delayed format another client reads* is rendered on its owner's
  thread: the provider queues private work (`0x7FFF0009`) there, whose
  WM_RENDERFORMAT stores the data as any render does; user32 adds its
  bytes to the snapshot and ends the wait. The main thread waits at most
  1000 ms and stops at once when the owner thread submits platform work
  or ends; a render with no data answers the peer with none and is logged.
- *Another client's selection* ends the process's ownership as D368 says.
  The handles it releases are freed by user32 at its next OpenClipboard
  (the main thread may not free guest memory). A format is read when
  GetClipboardData asks for it, through `SDL_GetClipboardData` on the
  main thread while the calling thread waits (10 s at most), and kept in
  a global the clipboard owns until the next change.
- *An update with no types* is what a client gets when it loses the
  keyboard focus; it does not change the clipboard, which keeps the last
  offer seen (D368), and the restriction `clipboard-unfocused` is logged
  once (D376). A set made without the focus may be ignored by the
  compositor; nothing reports it (D376's `setting the clipboard without
  recent input`).

**Amends D368:** the places above where D368 described the bridge without
the snapshot's construction, the release of handles and the empty update.
