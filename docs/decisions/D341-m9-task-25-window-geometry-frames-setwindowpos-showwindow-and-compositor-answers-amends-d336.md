# D341. M9 Task 25: window geometry, frames, SetWindowPos, ShowWindow and the compositor's answers (amends D336)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D366, D379, D994, D1101, D1205, D1206, D1652
- **Superseded by:** —

**Context.** D336 made the client the whole SDL window and left
SetWindowPos, minimized windows and the frame to Task 25. The user chose
(2026-11-16) Windows geometry for frames: the window rectangle is the
client plus the frame Windows computes. Native probe runs r2 and r3 of
`m9_dpi_probe` (D339) traced creation, ShowWindow, SetWindowPos,
MoveWindow, SetWindowPlacement, ShowWindowAsync and DeferWindowPos on
Windows Server 2025; the rules below are their lines.

**Decision.**
- *Frames.* A window's rectangle is its client plus the frame
  AdjustWindowRectEx gives (D343); WM_NCCALCSIZE decides the client
  (DefWindowProc: the rectangle less the frame; a minimized window has no
  client). The SDL window shows the client; the compositor draws the
  decorations; nothing draws the frame area (GetWindowDC still draws into
  the client, D336). WM_NCPAINT is sent as Windows sends it.
- *Creation* (create-trace-*, cs-*): WM_GETMINMAXINFO before WM_NCCREATE
  for overlapped windows and sizing borders, whose size it bounds (a zero
  size becomes the minimum track size, a huge one the maximum); then
  WM_NCCREATE, WM_NCCALCSIZE(FALSE), WM_CREATE. A popup gets WM_SIZE then
  WM_MOVE right after WM_CREATE; an overlapped window at its first
  WM_WINDOWPOSCHANGED of a visible window. WS_MAXIMIZE or WS_MINIMIZE
  apply next, then WS_VISIBLE's ShowWindow. CW_USEDEFAULT: an overlapped
  window cascades from (104, 104) by 26 and gets three quarters of the
  work area; any other window gets 0. Negative sizes are 0; a popup's size
  is not bounded.
- *SetWindowPos* runs in user32 in Windows' order: WM_WINDOWPOSCHANGING
  (not under SWP_NOSENDCHANGING), WM_GETMINMAXINFO when sizing an
  overlapped or sizing-border window (not under SWP_NOSENDCHANGING), the
  track bounds (not for a window being minimized), WM_NCCALCSIZE(TRUE)
  when the size or frame changes, then WM_NCPAINT and WM_ERASEBKGND over
  the client when a visible window's size or frame changes, and
  WM_WINDOWPOSCHANGED, whose DefWindowProc sends WM_MOVE (the client's
  origin) unless SWP_NOCLIENTMOVE and WM_SIZE unless SWP_NOCLIENTSIZE
  (both while the window still needs them, then WM_SIZE first). When
  nothing changes after WM_WINDOWPOSCHANGING and WM_GETMINMAXINFO, nothing
  more is sent. WM_WINDOWPOSCHANGED's flags gain SWP_NOCLIENTSIZE and
  SWP_NOCLIENTMOVE as they hold, SWP_NOREDRAW for a window hidden before
  and after, and Windows' internal bits 0x10000000 (shown), 0x40000000
  (shown with SWP_NOACTIVATE) and 0x20000000 with SWP_NOZORDER (hidden) for
  windows other than tool windows; a state change to maximized and an
  HWND_TOP without show or hide gain SWP_NOZORDER. Flags outside 0xFFFF are
  ERROR_INVALID_FLAGS. The area gained stays invalid (D336); SWP_NOCOPYBITS
  invalidates the whole client. Another thread's window is moved on its
  own thread (a private sync send). MoveWindow is SetWindowPos with
  SWP_NOZORDER | SWP_NOACTIVATE and SWP_NOREDRAW without repaint.
  DeferWindowPos runs every window's first steps, then every repaint,
  then every WM_WINDOWPOSCHANGED (defer-trace); an invalid window frees
  the HDWP.
- *ShowWindow* (sw-*): WM_SHOWWINDOW when the visibility changes (and
  always for SW_SHOWNA), WM_QUERYOPEN before restoring a minimized window,
  WM_GETMINMAXINFO before maximizing, then one SetWindowPos with Windows'
  flags (0x43 show, 0x83 hide, 0x8170 minimize, 0x8160 show minimized,
  0x8020 maximize or restore from maximized, 0x8120 restore from
  minimized, SWP_NOACTIVATE for the no-activate commands). The value is 24
  for a window that was visible and 0 otherwise; a command above 11 is
  ERROR_INVALID_PARAMETER. A minimized window is 160 by 28 at -32000; a
  maximized one covers the work area with the frame outside it unless
  WM_GETMINMAXINFO changed the maximized size or position, within the
  track sizes. SW_FORCEMINIMIZE and ShowWindowAsync act later on the
  window's thread. WPF_RESTORETOMAXIMIZED changes only when the window is
  minimized. A visible window is hidden (SetWindowPos 0x97) before
  WM_DESTROY. Get/SetWindowPlacement follow the placement lines
  (GetWindowPlacement writes 44 bytes whatever the length says;
  SetWindowPlacement needs 44).
- *The compositor answers later.* SDL sizes, outputs and states arrive as
  events after the requests that caused them, two per configure, and
  after a hidden window is shown SDL reports its first size before the
  size asked again. minwine keeps the sizes and states it asked for; a
  report that answers one is an acknowledgement; another report while
  requests are outstanding answers the oldest and counts only when it was
  the last and the compositor decides the size (a maximized window); a
  shown window ignores reports until the size asked again arrives (at most
  8). A report that counts becomes geometry work: a private notify send
  user32 runs as SetWindowPos (with the compositor as its source, which
  asks nothing back of SDL), and the host reads SDL's size and state
  again when user32 does it, dropping work already stale. Wayland has no
  minimized state: SDL's reports about a minimized window are ignored, and
  a restore by the user cannot be seen.
- *Activation* (WM_ACTIVATE, WM_NCACTIVATE, WM_ACTIVATEAPP, focus, and the
  SWP_NOZORDER and WM_NCPAINT that depend on it in state changes) is Task
  26's; the fixture leaves them out by rule.

**Amends D336:** the client is no longer the whole window; SetWindowPos and
minimized windows are provided; a compositor resize is geometry work on
the window's thread, not a posted WM_SIZE.

**Rules out:** posting WM_SIZE or WM_MOVE; sending a window's procedure
anything from the host; taking a compositor report that answers a
request for a user's resize.
