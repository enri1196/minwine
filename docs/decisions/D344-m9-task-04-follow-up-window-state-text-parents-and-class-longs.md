# D344. M9 Task 04 follow-up: window state, window text, parents and class longs

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D366, D367, D369, D1103, D1499
- **Superseded by:** —

**Decision.** user32 exports the eleven Task 04 rows the ledger still had
`missing` (`IsWindow`, `GetParent`, `SetParent`, `EnableWindow`,
`IsWindowEnabled`, `IsWindowVisible`, `GetWindowTextW`, `SetWindowTextW`,
`GetWindowThreadProcessId`, `SetClassLongW`, `SetClassLongPtrW`) and, as the
same code, the post-M9 companions `GetWindowTextA`, `SetWindowTextA`,
`GetWindowTextLengthW/A`, `SetClassLongA` and `SetClassLongPtrA`. The host
window record keeps the window's text in UTF-16; DefWindowProc's
WM_NCCREATE, WM_SETTEXT, WM_GETTEXT and WM_GETTEXTLENGTH read and write it,
and a new text names the SDL window (a `Title` command of the platform
service, run on the original main thread like every SDL call, D220). Four
bridge operations carry it (`QUERY`, `ENABLE`, `TEXT`, `SET_PARENT`,
`docs/abi.md`); SetClassLong uses the existing `CLASS_LONG` operation's set
form, which refused every set before. The user asked on 2026-11-17 for every
row a done task left `missing` to be implemented; targets stay `later`
until Task 47 (D224).

**Evidence.** Native runs r1 and r2 of `m9_wnd_state_probe` (workflow
`m9-inherit-windows`, Windows Server 2025 24H2, build 10.0.26100.33674):
r1 run 44077468717 from 8699809 (its stdout is complete up to a fault the
probe itself caused, DefWindowProcW(WM_GETTEXT) with a NULL buffer; the run
failed later, at another probe, so the folder has no SHA256SUMS) and r2 run
44079918869 from 6a56425, the case's evidence
(`docs/m9-evidence/task04-wnd-state-probe-r{1,2}-windows`). Every rule below
is a line of r2 unless it says otherwise.

**Rules taken from the runs.**
- *IsWindow* is TRUE for a window of any thread of the process and for the
  desktop window, FALSE for NULL, garbage, a destroyed window and a stale
  value after the slot is reused; it never changes the last error.
- *IsWindowVisible* is WS_VISIBLE of the window: no window has a parent or
  an owner yet, so the ancestor walk Windows does has nothing to walk. A
  style set with SetWindowLong counts. The desktop window is visible. A bad
  window: FALSE and ERROR_INVALID_WINDOW_HANDLE.
- *EnableWindow* sends WM_CANCELMODE whenever it disables, even a window
  already disabled; when the state changes it sets or clears WS_DISABLED
  (no WM_STYLECHANGING) and then sends WM_ENABLE with the new state. It
  returns nonzero if the window was disabled. Another thread's window gets
  both messages as sent messages. *IsWindowEnabled* is the absence of
  WS_DISABLED. Bad windows: 0 and ERROR_INVALID_WINDOW_HANDLE. Disabling the
  focus window moves no focus: minwine has none yet (Task 26).
- *GetWindowThreadProcessId* gives the owning thread and process, the ids
  GetCurrentThreadId and GetCurrentProcessId report; a bad window gives 0,
  ERROR_INVALID_WINDOW_HANDLE and leaves `*lpdwProcessId` alone.
- *Text.* CreateWindowEx's name becomes the text only through
  DefWindowProc's WM_NCCREATE (a procedure that answers WM_NCCREATE itself
  leaves it empty). DefWindowProc's WM_GETTEXT copies at most `wParam - 1`
  characters and a NUL and returns the characters copied; `wParam` 0 copies
  nothing; a NULL buffer faults. WM_SETTEXT stores (NULL is empty) and
  returns TRUE; WM_GETTEXTLENGTH is the length. DefWindowProcA works in the
  ANSI code page, in bytes. GetWindowTextW sends WM_GETTEXT with the
  caller's buffer and count; a count of 0 sends nothing and leaves the
  buffer alone, any other count starts the buffer empty, also for a bad
  window (0, ERROR_INVALID_WINDOW_HANDLE) and for the desktop window (0, no
  error); a negative count is a large one. The A/W conversion of WM_GETTEXT
  is Task 23's (D332): GetWindowTextW of an ANSI window with a short buffer
  returns the ANSI procedure's count with the converted text cut and
  unterminated, as Windows does. SetWindowTextW sends WM_SETTEXT and
  returns TRUE whatever the procedure answers, also for a bad window, where
  it sets ERROR_INVALID_WINDOW_HANDLE. GetWindowTextLengthW of an ANSI
  window sends WM_GETTEXTLENGTH and then WM_GETTEXT with that many bytes
  plus one, and measures the converted text (r1's trace). Text is kept up to
  2^20 units.
- *GetParent* is 0 for every window (no child or owned windows exist), with
  ERROR_INVALID_WINDOW_HANDLE for a bad one. *SetParent* of a top-level
  window to NULL or GetDesktopWindow returns the desktop window, its previous
  parent. SetParent of the desktop window returns NULL with no error; a
  window as its own parent, or a descendant, is ERROR_INVALID_PARAMETER; a
  bad window or parent is ERROR_INVALID_WINDOW_HANDLE.
- *SetClassLong(Ptr)* returns the old value and leaves the last error alone
  on success. Settable: the menu name (a string is copied, a resource
  ordinal kept), the background brush, the module, the window extra size
  (windows made later get the new size), the procedure (later windows; the
  setter's character set, as SetWindowLongPtr's, D332), the style, and class
  extra bytes in bounds. GCL_CBCLSEXTRA and GCW_ATOM are
  ERROR_INVALID_PARAMETER; an unknown index or bytes past the extra size,
  ERROR_INVALID_INDEX; SetClassLongW of a pointer-sized index,
  ERROR_INVALID_INDEX. A cursor or icon value must be a cursor or icon
  object: minwine has none (Task 26), so any value but 0 is refused with
  ERROR_INVALID_CURSOR_HANDLE or ERROR_INVALID_ICON_HANDLE, as Windows
  refuses a value that is not one. The desktop window: ERROR_ACCESS_DENIED.
- CreateWindowEx and DestroyWindow leave the last error 0 when they succeed
  (r2, `destroy` and `created-no-nccreate`); Task 04's code did not.

**Differences kept, and why.**
- *Truncated HWNDs.* Windows' window handles are 32-bit values whose upper
  bits are ignored (IsWindow of the low 32 bits, or of the low word with
  0xFFFF above it, is TRUE). minwine's carry D234's process marker in the
  upper bits, so a truncated value is not a window here. Accepting it would
  mean canonicalizing every HWND the bridge receives; no program in the
  target set is known to truncate.
- *The desktop window's owner.* Windows' belongs to another process;
  minwine's belongs to none, so GetWindowThreadProcessId answers 0 and
  process id 0, with no error.
- *SetParent.* Windows hides a visible window, re-parents it and shows it
  again (with activation messages). minwine changes nothing for a
  top-level window set to the desktop and sends nothing: on Wayland an unmap
  and map loses the compositor's placement, and activation is Task 26's.
  A real parent needs the child-window model (Task 26), so SetParent to a
  window is refused with ERROR_INVALID_PARAMETER, the error Windows gives for
  an impossible parent; `SetParent` stays `partial`.
- *SetClassLongPtr(GCLP_MENUNAME)* keeps the process heap copy for the
  process's lifetime (Windows frees its copy with the class).
- Windows of other processes are not visible (D334): IsWindow is FALSE for
  them.

**Rules out.** No success stub: every refused case returns Windows' error.
No child, owned or popup-owner model is added here (Task 26), and no focus
or activation.
