# D1208. M11: SendInput, keybd_event and mouse_event reach the process's own windows (amends D405, D428, D431, D442, D448, D905 and D1201)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1263
- **Superseded by:** —

`SendInput` inserts keys and pointer events into the process's own windows, and
`keybd_event` and `mouse_event` take its path. An event for another program is
refused with ERROR_ACCESS_DENIED and one line in the log. D405, D428, D905 and
D1201 left the three out; Batman: Arkham City calls `SendInput` at its start.

**Why only the process's own windows.** A Wayland client can give input to no
other client. The ways around that (uinput, a virtual keyboard or pointer)
stay ruled out as in D405: they would press keys in whatever the user has in
front of them.

**The way of an event** (`crates/runtime/src/inject.rs`). It is that of the
compositor's events: the low-level hooks (D442), DirectInput (D463), raw input
(D431), then the queues. So the key state, the characters, the double clicks,
the capture and the menus need nothing of their own.

## The rules, and where each comes from

`doc` is Microsoft's documentation, `run` a native run that is filed (the
keyboard probe's r4, `docs/m9-evidence/task27-keyboard-probe-r4-windows`, `si-*`;
the mouse probe's r1 to r5, `docs/m9-evidence/task28-mouse-probe-r*-windows`),
`inferred` neither: `m11_sendinput` prints those as `observe` lines, for a
native run.

| rule | from |
|---|---|
| the answer is the number of events inserted, in the array's order | doc |
| a `cbSize` that is not `sizeof(INPUT)` fails | doc |
| its error is 87; no inputs is 87, no array 998 | inferred |
| the last error stays as it was when all went in | run (`si-send 1 0`) |
| INPUT_HARDWARE stops the call with 120, an unknown type with 87; the events before it stay inserted | inferred |
| KEYEVENTF_SCANCODE takes the key from the scan code and ignores `wVk`; KEYEVENTF_UNICODE is VK_PACKET, and TranslateMessage posts its unit | doc |
| the scan code in the message is `wScan`, also when it is not the virtual key's | run |
| VK_SHIFT, VK_CONTROL and VK_MENU are the left or the right key by the scan code and the extended flag | run |
| GetAsyncKeyState has the key as soon as the call returns, before its message is read | run (`si-async-a-before-get 1`) |
| GetMessageExtraInfo is `dwExtraInfo`; so is the raw record's extra information | doc, run |
| the raw record has device 0, and the motion as given | run |
| `time` 0 is the time of the call; another value is the message's time | doc for 0, inferred for the other |
| LLKHF_INJECTED and LLMHF_INJECTED in the low-level hooks, with `dwExtraInfo` | doc |
| the hooks see an event before the call returns; one that a hook refuses still counts as inserted | inferred |
| the hook's scan code for a KEYEVENTF_UNICODE event is the unit | inferred |
| an absolute coordinate is 0 to 65535 over the primary monitor, or over the virtual desktop with MOUSEEVENTF_VIRTUALDESK | doc |
| its pixel is rounded down | run (`t-raw-abs` lands at 139 for a value just below 140's) |
| one mouse input with several flags is the move, then the buttons, then the wheels | inferred |
| XBUTTON1 and XBUTTON2 in one input are two buttons | doc |
| DirectInput sees a relative move and nothing of an absolute one | run |

## What is not as on Windows

- *The pointer over the process's surface* goes where the event says
  (`wp_pointer_warp_v1`, as SetCursorPos). A move to another window of the
  process is delivered while the visible pointer stays where it is
  (`restriction injected-pointer-apart`). A relative move past the surface's
  edge stops there; raw input and DirectInput get the whole of it.
- *No pointer acceleration.* Windows applies the user's speed and acceleration
  to a relative move (r1: a move by 5 went 3). Those are the compositor's here,
  and it tells nobody; the move is taken as given.
- *A key needs a foreground window of the process.*
- *The compositor's locks.* An injected Caps Lock or Num Lock changes the
  process's key state until the compositor next reports its own; no light on
  the keyboard changes.
- MOUSEEVENTF_MOVE_NOCOALESCE is ignored, and scan codes with an E1 prefix are
  not supported.

## What it changes in the older decisions

- D405, D428, D905 and D1201: the three functions are no longer left out or
  refused. Their other parts stand.
- D431: injected input has device 0 here too.
- D442: the low-level hooks see injected events, with the injected flags.
- D448: its rule MOVES applies to minwine too, as it said for the time when
  SendInput exists.

The fixtures `m9_keyboard`, `m9_mouse_raw` and `m9_dinput` replay the probes'
injected families since D905 exported `SendInput`, and still fail: the
`sendinput` family now agrees with r4 except for one queue status, and the
menu bar's traces agree but for the marks of grayed system menu items and one
doubled WM_MENUSELECT; but the probes end an open menu by `GetGUIThreadInfo`,
which minwine does not have, and need `SetForegroundWindow` for a window that
is not the compositor's focus (D367 refuses it). Both are outside this
decision.
