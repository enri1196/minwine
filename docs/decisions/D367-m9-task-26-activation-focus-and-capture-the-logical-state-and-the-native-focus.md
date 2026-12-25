# D367. M9 Task 26: activation, focus and capture: the logical state and the native focus

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D377, D397, D406, D430, D442, D809, D1206
- **Superseded by:** —

**Context.** D341 left activation (WM_ACTIVATE, WM_NCACTIVATE,
WM_ACTIVATEAPP, focus, and the SWP_NOZORDER and WM_NCPAINT that depend on
it) to Task 26, and the `m9_dpi` fixture drops those messages by rule. The
task asks for activation orders that match native traces, Wayland
activation through SDL where SDL exposes it, and a logical Windows state
kept apart from the native state, with refusals reported and focus never
stolen. Native run r3 of `m9_focus_probe` (run 44389690549,
`docs/m9-evidence/task26-focus-probe-r3-windows`) traced the `act-*`,
`thr-*` and `cap-*` families; the pinned SDL 3.4.20 source was read for its
Wayland focus and activation paths.

**Decision: the logical state** (Windows-local logic, kept by the runtime
per process).
- Each *input state* has an active window, a focus window and a capture
  window; each thread has one, and AttachThreadInput merges two threads
  into one shared state until detached (`thr-attach`, `state-other-thread-4`
  sees A). Detaching leaves the detaching thread's state empty and the other
  thread's as it was (`state-thr-after-detach active=0 focus=0`). Attaching
  a thread to itself, to 0 or to a thread that does not exist, and
  detaching threads not attached, are ERROR_INVALID_PARAMETER (`thr-*`).
- The process has one *foreground* input state; GetForegroundWindow is its
  active window, or 0 when no state of the process is foreground (Windows
  would name another process's window, which is not a window here, D334).
  GetActiveWindow, GetFocus and GetCapture answer from the calling thread's
  own state: another thread's windows are invisible to them
  (`state-other-thread-1`).
- *SetFocus* of a window of the calling state: when its top-level window
  is not active, that window is activated first (whose DefWindowProc
  WM_ACTIVATE gives it the focus) and then the focus is set again, so the
  window sees WM_KILLFOCUS and WM_SETFOCUS naming itself
  (`act-setfocus-b-trace`, `act-setfocus-from-child-to-a-trace`).
  SetFocus(NULL) removes the focus and keeps the activation
  (`act-setfocus-null`); a window of another state is ERROR_ACCESS_DENIED
  (`thr-setfocus-other 0 5`, also the desktop window); a disabled window
  gives 0 and ERROR_INVALID_PARAMETER (`act-setfocus-disabled`); a bad
  window ERROR_INVALID_WINDOW_HANDLE. It returns the previous focus.
- *SetActiveWindow* activates a top-level window of the calling state and
  returns the previous active window; it does nothing for the window
  already active, a child (`act-setactive-child`), a window of another
  thread (`thr-setactive-other 0 12345`) or the desktop window, and
  SetActiveWindow(NULL) returns 0 and changes nothing
  (`state-after-setactive-null`).
- *SetForegroundWindow* of a window of another thread of the process
  makes that thread's state foreground and activates the window there; the
  caller's own state keeps its active window
  (`state-thr-after-setforeground-other active=A fg=O`); when it moves
  away from a state, that state's windows get WM_NCACTIVATE(FALSE),
  WM_ACTIVATE(WA_INACTIVE, 0), WM_ACTIVATEAPP(FALSE) and WM_KILLFOCUS(0),
  and its active and focus windows become 0 (`thr-setforeground-a-trace`,
  `state-other-thread-3`). NULL or a bad window is
  ERROR_INVALID_WINDOW_HANDLE. BringWindowToTop of a top-level window is
  SetWindowPos(HWND_TOP) plus activation (`act-bringtotop-b-trace`).
- *The activation order* (`act-show-a-trace`, `act-setfocus-b-trace`,
  `act-setforeground-a-trace`, `act-hide-active-trace`,
  `act-minimize-active-trace`, `act-destroy-active-trace`):
  old.WM_NCACTIVATE(FALSE, new), old.WM_ACTIVATE(WA_INACTIVE, new);
  new.WM_WINDOWPOSCHANGING(0x3) and, if the z-order changed,
  WM_WINDOWPOSCHANGED(0x1803); WM_ACTIVATEAPP to both when the threads
  differ, with the other thread's id; new.WM_NCACTIVATE(TRUE, old),
  new.WM_ACTIVATE(WA_ACTIVE, old); then the focus change: old.WM_KILLFOCUS,
  old.WM_IME_SETCONTEXT(FALSE), new.WM_IME_SETCONTEXT(TRUE),
  old.WM_IME_NOTIFY(IMN_CLOSESTATUSWINDOW), new.WM_IME_NOTIFY
  (IMN_OPENSTATUSWINDOW), new.WM_SETFOCUS(old). A focus change inside one
  top-level window has no IME notifications
  (`act-setfocus-child-trace`). The first activation of a thread's window
  starts with WM_ACTIVATEAPP(TRUE). The IME messages are sent in this order
  with DefWindowProc answering 0; what an IME does with them is Task 27's.
- *What moves the activation:* hiding, minimizing or destroying the active
  window activates the next visible, enabled top-level window of the
  state in z-order, or none (`act-destroy-last-trace`: WM_NCACTIVATE,
  WM_ACTIVATE(WA_INACTIVE, 0), WM_ACTIVATEAPP(FALSE), WM_KILLFOCUS(0)). An
  owned window's owner is preferred (`dlg-modal-trace`, the dialog's end
  activates A). Showing a window with SW_SHOW activates it even with
  WS_EX_NOACTIVATE or WS_DISABLED (`act-show-noactivate-style`,
  `act-show-disabled`); SW_SHOWNOACTIVATE, SW_SHOWNA and SWP_NOACTIVATE do
  not. Minimizing sends the r3 values as they are (WM_NCACTIVATE wParam
  0x200000, WM_ACTIVATE with the minimized word set).
- *EnableWindow(FALSE)* of the focus window or one of its ancestors sends
  WM_CANCELMODE, removes the focus (WM_KILLFOCUS(0) and the IME pair) and
  keeps the activation (`act-disable-focus-trace`, amends D344, which moved
  no focus). Hiding or destroying the focus child gives the focus to its
  parent (D366).
- *Capture* is recorded, nothing more (D365): SetCapture returns the
  previous capture window of the calling state and sends
  WM_CAPTURECHANGED(new) to it, even when it is the same window
  (`cap-set-a-again-trace A.capchg:A`); ReleaseCapture and SetCapture(NULL)
  send WM_CAPTURECHANGED(0) to the holder and return TRUE (also with no
  holder, sending nothing). The desktop window, a bad window
  (ERROR_INVALID_WINDOW_HANDLE) and another thread's window cannot take it.
  A hidden window keeps it; a destroyed one loses it without a message;
  DefWindowProc's WM_CANCELMODE releases it; an activation change keeps it
  (`cap-*`). Confinement and the mouse routing capture implies are Task
  28's.
- *Shell and DWM traffic is not reproduced.* WM_GETICON, the registered
  message 0xC0C3, WM_DWMNCRENDERINGCHANGED and the undocumented 0x90 to 0x94
  messages in r3's traces come from the shell, the DWM or the theme engine,
  not from the user32 call; minwine sends none of them, and fixtures drop
  them by name.

**Decision: the native focus** (Wayland, observed through SDL).
- SDL reports keyboard focus per SDL window (`SDL_EVENT_WINDOW_FOCUS_GAINED`
  and `_LOST`, from `wl_keyboard.enter`/`leave`); these become a new
  `WindowEvent::Focus(id, bool)` from `sys`. A popup (D370) never takes the
  native focus; SDL gives it keyboard focus internally only.
- *Focus gained* on a toplevel whose window is the logical foreground
  window acknowledges it; on another of the process's toplevels it is the
  user's choice and becomes activation work on that window's thread (a
  private notify send, as D341's geometry work): SetForegroundWindow of
  the window, or of its last active popup when it is disabled (the modal
  dialog in front of its owner).
- *Focus lost* with no other toplevel of the process gaining it means the
  foreground left the process: the foreground state is deactivated as in
  the SetForegroundWindow rule above, with WM_ACTIVATEAPP's thread id 0 (the
  other client has none), and menus and drop-downs close (D370).
- *Logical changes ask, never assume.* When the process holds the native
  focus and the logical foreground moves to another of its toplevels, the
  runtime asks SDL to raise it (`SDL_RaiseWindow`: an xdg-activation token
  carrying the last input serial). The logical change happens at once, as
  on Windows; keyboard input that keeps arriving at another of the
  process's surfaces is routed to the logical focus window (Task 27). A
  grant shows up as focus gained (an acknowledgement); a denial shows no
  event at all, so the diagnostics record the request as pending and the
  outcome as unconfirmed.
- *The foreground lock.* A process that does not hold the native focus
  may not take the foreground (Windows refuses a background process the
  same way): SetForegroundWindow returns FALSE and changes nothing, and the
  window's toplevel asks for attention instead (an xdg-activation token
  without a serial, which compositors show as urgency), as Windows flashes
  the taskbar button. AllowSetForegroundWindow and LockSetForegroundWindow
  keep their in-process meaning only.
- *Startup.* A new process is treated as Windows treats a program launched
  by the foreground process: its first activation is allowed, and SDL
  activates the first shown window with the launcher's
  `XDG_ACTIVATION_TOKEN` (SDL consumes and clears it). Until the first
  native focus event the logical foreground is the program's own; if the
  compositor never focuses the window, no event says so, and the
  diagnostics report "native focus not seen".
- *Shows that must not activate.* SDL activates every shown window by
  default (`SDL_HINT_WINDOW_ACTIVATE_WHEN_SHOWN`); the platform owner sets
  the hint per show to whether Windows activates that show (false for
  SW_SHOWNA, SW_SHOWNOACTIVATE, SWP_NOACTIVATE and owned windows shown
  without activation).

**Differences kept.** WM_ACTIVATEAPP names thread 0 for another client; a
denied activation leaves the logical state as the program set it; z-order
between the process's toplevels is logical only (Wayland has no stacking
request); GetForegroundWindow is 0 while another client has the focus.

**Rules out:** a forced focus request or any success reported for an
activation the compositor did not confirm; activating a window from the
host on the main thread; reading another client's focus.
