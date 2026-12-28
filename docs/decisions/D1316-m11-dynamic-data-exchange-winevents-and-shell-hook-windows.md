# D1316. M11: Dynamic Data Exchange, WinEvents and shell hook windows

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1410, D1419, D1499
- **Superseded by:** —

Package P13 of the broad API work (D1270) gives user32 Dynamic Data Exchange
(DDE) with its management library (DDEML), WinEvent hooks, shell hook windows
and the hook functions older than SetWindowsHookEx. All of them work between
the threads and between the processes of one prefix, of either width. The rest
of the package is D1317. Decided by the agent building the package and is
flagged for review in the pull request.

The sources are Microsoft Learn, the SDK and phnt. No Wine or ReactOS file was
opened. Where a rule below says *inferred*, no source states it and a native
run should settle it.

This amends D538, which ruled DDE between processes out, and D442, which ruled
WinEvent hooks out and left SetWindowsHookA/W unexported.

## DDE

- `crates/dde` holds the rules that need no window, tested on the host: the
  packing of a WM_DDE_* `lParam`, the record that carries a message to another
  process, and the string and flag rules of DDEML.
- **Between processes** a WM_DDE_* message is a record of names and bytes
  (`docs/abi.md`): the receiving user32 makes atoms and memory blocks of its
  own. Atoms and string handles are per process (inferred: programs may only
  pass them in DDE messages, which translate them). A record holds about
  64 KiB; a larger one fails, and so does a format whose data is a handle
  (a bitmap, a metafile, a palette), with ERROR_NOT_SUPPORTED and a log line.
- `hConvPartner` is 0 for a partner in another process (inferred).
- `APPCLASS_MONITOR` is refused with `DMLERR_SYS_ERROR` and logged: nothing
  collects other programs' DDE traffic.
- Execute strings are converted between A and W partners. A service's
  instance-specific name is `base:(hwnd in hex)`, and an own name is shown as
  its base name. The code page of a string function, not of the instance, says
  how a string is read. (All inferred.)
- An asynchronous transaction still open when its conversation ends gets
  XTYP_XACT_COMPLETE with no data. DdeUninitialize does not wait for partners.
  A function called from another thread than the instance's fails.
  DdeFreeDataHandle in a callback leaves the library's own handle alone.
  UnpackDDElParam accepts NULL outputs. (All inferred.)
- A partner whose process died is found by a timer of one second. A broadcast
  WM_DDE_INITIATE waits 5 s for each window (inferred).
- DdeSetQualityOfService keeps the value for the window, and
  DdeImpersonateClient succeeds without a token change: all programs of a
  prefix are one user.

## WinEvents

- user32 raises an event where it makes the change the event is about. A hook
  out of context is called on the thread that set it, from its message loop;
  one in context is called at once on the raising thread, in its own process.
  minwine loads no DLL into another process (D442), so an in-context hook gets
  other processes' events out of context, which Learn allows.
- **Raised:** the sound of MessageBeep, the foreground, capture, menus and
  popup menus, scrolling, dialogs and minimizing; a window's creation, end,
  showing, hiding, order, focus, state (enabled or not), place, text and
  parent; the caret's creation, end, showing, hiding and place; and what
  programs give NotifyWinEvent.
- **Not raised:** the move/size loop of a top-level window (the compositor
  runs it; a child's raises both events), drag and drop, context help, Alt+Tab,
  the desktop switch, cloaking, alerts, the cursor, and changes of
  value, selection and state inside controls. WH_SHELL hooks are still never
  called (D442).
- A process asks at most every 500 ms whether another one listens to LOCATIONCHANGE
  or REORDER, so a listener can miss these events for that long.
- Each process's tick count starts with it (D53), so an event goes to another
  process with the system time, and its hook gets it on that process's count.
- The error codes are 1426, 1427, 1428, 87 and 126 for bad arguments and
  ERROR_INVALID_HANDLE from UnhookWinEvent. The order of the events of one
  change is minwine's. (Both inferred.)

## Shell hook windows

RegisterShellHookWindow's windows get the registered SHELLHOOK message for the
creation, end, activation, new text and flashing of windows that would have a
taskbar button: top-level, without an owner and not a tool window (Learn has
"top-level, unowned"; the tool window is inferred). No other code is sent.

## Older hook functions

SetWindowsHookA/W is SetWindowsHookEx on the calling thread, and
UnhookWindowsHook removes the calling thread's hook with that type and
procedure (inferred; Learn calls them obsolete). CallMsgFilterA/W calls the
WH_SYSMSGFILTER chain and, when that returns 0, the WH_MSGFILTER chain
(Learn).

## Left out

- `DdeGetQualityOfService`: no prototype in Learn, the SDK or phnt; only the
  import library's word count is known.
