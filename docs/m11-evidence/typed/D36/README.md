# Native run D36 of the typing work

Run 52349405936 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 94dc45c27 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

What run D35 left open about user32: the observation-only `m11_typed_user_probe2`, in both widths, whose answers differ
only in PrintWindow's last error. Its answers are the second source of D1499. Three parts and more end in "FAIL" as they
should: where a procedure's exception would have to go through Windows' kernel, Windows ends the process, and GetMessage
with an address nobody may write never returns.

- A procedure's exception reaches the caller of SetWindowText, not the one of GetWindowText (0), and ends the process in
  SendMessage across the character sets, CreateWindowEx, DestroyWindow and hooks.
- WM_GETTEXT across the character sets works with 65536 bytes and more. Run D35 saw it refused because its buffer was smaller
  than the size it gave: Windows looks at the whole buffer first, and answers 0 without a call when it cannot be written.
- WM_GETTEXTLENGTH across the character sets asks the window for its text, with the length it said and one more.
- An unconditional DestroyWindow in WM_DESTROY or WM_NCDESTROY nests, 31 deep at most.
- A low-level hook that is late 14 times is called every time. What a hook passes to CallNextHookEx is not what a hook of
  another thread gets: that one gets the system's event.
- WinEvent hooks are called from the newest to the oldest; one that is set during an event gets the next event.
- The answers for handles that name no window, and for the desktop window.
- WS_CLIPSIBLINGS stays with a top-level window, WS_EX_WINDOWEDGE follows the styles, WS_EX_TOPMOST is not set by
  SetWindowLong; a style of a window whose thread sleeps waits for that thread.
