# Native run D35 of the typing work

Run 52347185547 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 46d52a133 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

What a window procedure, a hook, an enumeration's callback or another thread may do while a call of user32 works: the
observation-only `m11_typed_user_probe`, in both widths. Its answers are the source of D1499. The part `exceptions` stops
where a window procedure's exception goes through SetWindowText: Windows ends the process there, although the program
catches the exception, so what comes after it in that part was not asked.

- A window that goes during its own creation: NULL, and the last error stays what the program made it for the messages after
  WM_CREATE (77), 1400 for WM_NCCREATE, WM_NCCALCSIZE and WM_CREATE. A successful CreateWindowEx leaves the last error alone.
- What a procedure writes in WM_NCCREATE's CREATESTRUCT is not in WM_CREATE's, and does not count for the window.
- DestroyWindow from the window's own WM_DESTROY or WM_NCDESTROY runs the whole sequence once more, inside.
- A message above 0x1FFFF is refused by every sending and posting call.
- WM_GETTEXT across the character sets with a size larger than the buffer that is there: 0, without a call and with the buffer
  untouched (run D36 gives a buffer of the full size, and it works).
- A thread's WinEvent hooks go with it, those that are called in the event's process too.
- GetMessage answers by the MSG that a WH_GETMESSAGE hook left. EnumProps goes from the oldest property to the newest.
- A style can be set on a window of another thread and of another process; the messages about it are sent to its thread.
