# D1317. M11: window stations, desktops, pointer and touch functions and the shell window

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1419
- **Superseded by:** —

Package P13 of the broad API work (D1270) gives user32 window stations and
desktops as named objects of the prefix with exactly one that has windows and
input, `WinSta0\Default`. It has the pointer, touch and gesture functions of a
PC without a touch screen or pen, the mouse's history, BlockInput, WinHelp and
the shell window. Nothing here reaches the host's session, its screen lock,
its desktops or its input. DDE and hooks are D1316. Decided by the agent
building the package and is flagged for review in the pull request.

The sources are Microsoft Learn, the SDK and phnt. No Wine or ReactOS file was
opened. Where a rule below says *inferred*, no source states it and a native
run should settle it; the guest programs print these on `observe` lines.

This amends D1314, whose descriptor and handle inheritance were the process's
window station's only, and D905, whose window station was an unnamed event with no desktops
(`limit user32-winsta`).

## Window stations and desktops

- A window station is an object directory in
  `\Sessions\1\BaseNamedObjects\MinwineWindowStations`, and a desktop an event
  in it. An HWINSTA or HDESK is that object's handle, so other processes find
  it by name and it can be duplicated and inherited. The access a program asks
  for is not kept: a handle can do everything.
- Every process starts on `WinSta0` and every thread on `Default`. The desktop
  that CreateProcess's `lpDesktop` names is ignored.
- **`SetThreadDesktop` and `SwitchDesktop`** succeed for `WinSta0\Default`
  only, and fail for any other with ERROR_NOT_SUPPORTED and a log line: such a
  desktop has no windows and nothing could show it. A program that makes a
  desktop for a secure prompt sees the failure instead of an invisible window.
- **`SetProcessWindowStation`** changes what GetProcessWindowStation, the
  creation and the listing of desktops use. The process's windows, clipboard
  and atoms stay on `WinSta0` (`limit user32-winsta-scope`).
- `CreateWindowStation` with a name needs an elevated token, else
  ERROR_ACCESS_DENIED (Learn: members of Administrators only). Without a name
  it is `Service-0x<high>-<low>$` of the logon session (Learn).
  `CWF_CREATE_ONLY` fails with ERROR_ALREADY_EXISTS. The new station does not
  become the process's (inferred; Learn is unclear).
- `CreateDesktop` with a device, a mode, unknown flags or a reserved argument
  is ERROR_INVALID_PARAMETER, and without `DESKTOP_CREATEWINDOW`
  ERROR_ACCESS_DENIED. A name with a backslash is ERROR_INVALID_NAME, a missing
  one ERROR_FILE_NOT_FOUND. `OpenInputDesktop` from a process on another window
  station is ERROR_INVALID_FUNCTION. Closing the handle in use is ERROR_BUSY.
  (The codes are inferred.)
- The enumerations list what this process has open and `WinSta0\Default`
  (D1300, `limit directory-listing`). There is no `Winlogon` desktop.
  `EnumDesktopWindows` of another desktop succeeds with no window (inferred).
- Get- and SetUserObjectSecurity (D1314) work on every window station and
  desktop, with Learn's generic rights of each kind. A descriptor stays in the
  process that set it, decides no access, and one given at creation is not
  kept (`limit user32-object-security`).
- `UOI_HEAPSIZE` is 20480 KiB for an interactive desktop and 768 for another
  (the documented defaults of `SharedSection`). `UOI_USER_SID` is
  ERROR_NOT_SUPPORTED.

## Pointers, touch and gestures

- minwine gives a pen or finger of the host as the mouse (D429). So no pointer
  device is listed, no WM_POINTER*, WM_TOUCH or WM_GESTURE is sent, and every
  question about a pointer id fails with ERROR_INVALID_PARAMETER, about a
  device or gesture handle with ERROR_INVALID_HANDLE (inferred).
- `EnableMouseInPointer(TRUE)` fails with ERROR_NOT_SUPPORTED and a log line:
  it would have to turn every mouse message into WM_POINTER*. SDL, Qt and
  others go on with mouse messages then. `FALSE` succeeds.
- RegisterTouchWindow's flags and SetGestureConfig's settings are kept and
  read back. The defaults of the gestures are inferred.

## The mouse's history and BlockInput

- GetMouseMovePointsEx answers from the last 64 moves of the process's pointer,
  injected ones included, newest first from the given point. The point is not
  found: -1 with ERROR_POINT_NOT_FOUND. High-resolution points are the same
  ones scaled to 65536 over the virtual screen; no finer ones are kept.
- **BlockInput** holds back mouse and keyboard events of minwine's own windows
  in the calling process. **It never touches the host's input**, nor another
  process's (`limit block-input-own-process`). While a thread blocks input,
  only its own SendInput acts, another thread's returns 0 with
  ERROR_ACCESS_DENIED; only that thread unblocks, and its end does too (Learn).
  It needs no elevation here (Windows does need it, by Learn's note on
  integrity levels; inferred).

## WinHelp and the shell

- WinHelpA/W fail with ERROR_FILE_NOT_FOUND: Windows 11 has no `winhlp32.exe`.
  `HELP_QUIT` succeeds, as there is nothing to end.
- GetShellWindow is NULL unless this process set one: minwine has no shell
  process. SetShellWindow and SetShellWindowEx have no documentation; the word
  counts are the import library's, the behaviour is inferred, and only the
  process itself sees the window (`limit shell-window-own-process`).
- PaintDesktop fills the clipping region with COLOR_DESKTOP; there is no
  wallpaper.
- DefRawInputProc answers 0 for the right header size, else -1 (Learn).

## Left out

No prototype exists in Learn, the SDK or phnt for these, only the import
library's word count, and what they answer is not known:
`CheckWindowThreadDesktop`, `GetExtendedPointerDeviceProperty`,
`GetPointerFrameArrivalTimes`, `IsThreadDesktopComposited`,
`OpenThreadDesktop`, `SwitchDesktopWithFade`. `LockWindowStation` and
`UnlockWindowStation` are for Winlogon only.
