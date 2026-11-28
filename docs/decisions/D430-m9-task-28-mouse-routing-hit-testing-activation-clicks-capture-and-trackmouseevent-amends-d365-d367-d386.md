# D430. M9 Task 28: mouse routing, hit testing, activation clicks, capture and TrackMouseEvent (amends D365, D367, D386)

- **Status:** active
- **Recorded:** 2026-11-24
- **Milestone:** M9
- **Amended by:** D442, D443, D446, D447, D449
- **Superseded by:** —

**Decision.** A pointer record (D429) is completed by the thread that
retrieves it, as follows:
1. GetMessage or PeekMessage meets it at the head of its input list and
   gets it as a new retrieval record, **POINTER** (record kind 10).
2. user32 hit-tests with WM_NCHITTEST in that thread.
3. For a press, it sends the WM_MOUSEACTIVATE chain and activates.
4. It sends WM_SETCURSOR.
5. It hands the result back through window-bridge operation 107's
   **COMPLETE** selector.

The host then puts the finished message where the record was, or drops
it, and the retrieval goes on with its filters. The orders and parameters
are those of native runs r1 to r3 (D429's evidence). Capture routes every
pointer message to the capture window, as on Windows, within what the
compositor delivers. TrackMouseEvent's leave and hover follow the
pointer as SDL reports it.

**Decision: the window a record goes to before hit testing.**
- *Capture.* When the foreground input state has a capture window, the
  record goes to it, with no WM_NCHITTEST and no WM_SETCURSOR. r1
  `t-drag-a-to-b-capture`: A.move and A.lup at (460, 100), beyond its
  client. A press on another window of the process under that capture
  goes to the capture window without activating anything (r1
  `t-click-b-capture-a`).
- *Otherwise* the record goes to the toplevel (or popup) SDL reported the
  event for, in that window's thread. Its children are hit-tested in that
  thread during completion. A child owned by another thread gets the
  record moved to that thread's list.
- Without a capture, a drag goes to the window under the pointer: a press
  in A, a move onto B, the release on B (r1 `t-drag-a-to-b-no-capture`).
  Windows has no automatic capture.

**Decision: completion** (a new step of retrieval).
1. *Hit test.* user32 finds the deepest visible child at the point, z
   order first. A disabled child is skipped, so its parent takes the
   point, as WindowFromPoint skips disabled windows. user32 sends it
   WM_NCHITTEST with the screen point. HTTRANSPARENT (-1) passes the test
   to the next window beneath it in the same thread, and finally to the
   parent: r1 `t-click-static`, a Static without SS_NOTIFY, gives A the
   click. HTNOWHERE drops the record. The send happens while the record
   is completed; Windows' second and third WM_NCHITTEST per event (r1)
   are not copied.
2. *A disabled top-level window* gets only WM_SETCURSOR(itself, HTERROR,
   the mouse message). No hit test, no button messages: r3
   `t-click-disabled-b` B.setcur:B,-2,0x201 and 0x202. DefWindowProc's
   HTERROR with a press beeps (D369).
3. *Activation by a press* (any button, client or non-client), unless a
   capture holds:
   - WM_MOUSEACTIVATE(top-level window, MAKELPARAM(hit, message)) goes to
     the target when the target is a child, or when its top-level window
     is not the active window. r1 `t-dbl-child`: C.mact even with A
     active; a press on the active A sends none.
   - A child's DefWindowProc asks its parent first (`A.mact` follows
     `C.mact`).
   - Before it, a child's press sends its ancestors WM_PARENTNOTIFY
     (WM_xBUTTONDOWN, the point in the parent's client coordinates),
     unless WS_EX_NOPARENTNOTIFY (r1 `A.pnot:0x201,51,51`).
   - MA_ACTIVATE and MA_ACTIVATEANDEAT activate the top-level window as
     SetActiveWindow does, with WA_CLICKACTIVE (2). The order is the old
     window's WM_NCACTIVATE(0) and WM_ACTIVATE(0, new), the new one's
     WM_NCACTIVATE(1) and WM_ACTIVATE(2, old), then WM_KILLFOCUS and
     WM_SETFOCUS (r3 `t-click-activates-b`,
     `t-click-activates-a-via-child`). This all happens before
     WM_SETCURSOR and the press.
   - Within one process there is no WM_ACTIVATEAPP. A click that takes
     the native focus from another client goes through D367's native
     focus path; the compositor focuses the surface the user clicked.
   - MA_NOACTIVATE delivers the press without activation (r3
     `t-click-b-noactivate`). MA_NOACTIVATEANDEAT and MA_ACTIVATEANDEAT
     drop the press; the matching release is still delivered (r3
     `t-click-b-eat`: B.lup only).
4. *WM_SETCURSOR*(target, MAKELPARAM(hit, message)) for every record not
   under capture: moves (0x200) and each press and release. A child's
   DefWindowProc asks its parent first (D369; r1 C.setcur then A.setcur).
5. *The message.*
   - HTCLIENT gives the client message with client coordinates.
   - Any other hit code gives WM_NC* with the hit code in wParam and the
     screen point (r1 `t-click-child-border`: ncldown 0x12 for
     HTBORDER).
   - Double clicks are decided here (D429): the window and its class
     style are known now.
   - WM_MOUSEMOVE and WM_NCMOUSEMOVE of a pointer that stays at one point
     are not repeated.

**Decision: DefWindowProc's hit test** (extends the scroll-bar answer,
D395).
- *A top-level window* has no non-client area of its own; the compositor
  decorates it (D336, D343). Its native rectangle answers:
  - HTMENU over the menu bar's band;
  - HTVSCROLL and HTHSCROLL over its scroll bars (D395);
  - HTCLIENT elsewhere.
- *A child* answers over its own frame:
  - HTBORDER (18) over a WS_BORDER edge (r1 `C.nchit:s-1,49=18`);
  - the sizing codes over a WS_THICKFRAME border, and HTCAPTION over a
    caption;
  - its scroll bars;
  - HTCLIENT inside.
- A point outside the window rectangle is HTNOWHERE.
- *DefWindowProc's WM_NCLBUTTONDOWN.* Over a scroll bar it sends
  WM_SYSCOMMAND(SC_VSCROLL or SC_HSCROLL plus the hit code, the point):
  r1 `C.syscmd:0xf080`. The command runs D395's tracking. Over the menu
  bar, WM_SYSCOMMAND(SC_MOUSEMENU plus HTMENU) runs D370 and D386's menu
  loop: a click on the bar opens it (D386's "once Task 28 delivers the
  input").
- *Releases.* DefWindowProc's WM_RBUTTONUP sends WM_CONTEXTMENU(hwnd,
  screen point) (r1 `A.ctxmenu:A,s250,150`). WM_XBUTTONUP sends
  WM_APPCOMMAND(hwnd, MAKELPARAM(0, APPCOMMAND_BROWSER_BACKWARD (1) or
  FORWARD (2) with FAPPCOMMAND_MOUSE)): r1 `A.appcmd:A,0x80010000` and
  0x80020000.

**Decision: capture** (amends D367).
- SetCapture, ReleaseCapture and WM_CAPTURECHANGED stay as D367 built
  them (r2 `t-capture-c-then-a`: C.capchg:A). A destroyed capture window
  loses the capture without a message (r2 `capture-after-destroy 0`).
- *A button's release does not end the capture* (r2
  `capture-negative-after-getcapture A`).
- *Beyond the process's surfaces.* With a button held, the compositor's
  implicit grab keeps delivering motion and the release to the surface
  where the press began, so the capture window gets coordinates outside
  its client, negative ones included (r2 `capture-negative-pt -30,-20`).
  With no button held, Wayland delivers nothing over another client, and
  Windows delivers nothing there either (r1 `capture-negative-lparam
  none`: SetCapture routes another process's area only while a button is
  down). Over the process's other surfaces, motion is routed to the
  capture window as on Windows (r1 A.move at 460,100 over B).
  `SDL_CaptureMouse` is not supported on Wayland and is not used.
- A press beginning a drag on one surface and a capture set on a window
  of another surface: Wayland's grab follows the first surface, and
  records are re-addressed to the capture window by the routing above.

**Decision: TrackMouseEvent** (the native function; comctl32's
`_TrackMouseEvent` becomes a forwarder to it, D365).
- *Errors.* A cbSize other than 24 is 87. A missing window, a null one or
  another process's is 1400. A flag outside TME_HOVER, TME_LEAVE,
  TME_NONCLIENT, TME_QUERY and TME_CANCEL is 1004 (r1 `tme-*`; comctl32
  answers alike). No flags is TRUE.
- *TME_QUERY* fills the structure with the calling thread's tracking:
  flags, window and hover time (r1 `tme-query-*`). One tracking per
  thread; a new request for another window replaces it.
- *TME_LEAVE.* WM_MOUSELEAVE (WM_NCMOUSELEAVE with TME_NONCLIENT) is
  posted when the pointer leaves the window's client (or its non-client
  part):
  - when it enters a child (r1 `t-tmeleave-a-to-child`);
  - when it enters another window or leaves the process's surfaces
    (SDL's pointer leave);
  - at once, if the pointer is not there when tracking starts (r1
    `t-tmeleave-outside`).

  The tracking then ends.
- *TME_HOVER.* WM_MOUSEHOVER(MK_* flags, client point) is posted once the
  pointer has stayed in the hover rectangle (SPI_GETMOUSEHOVERWIDTH and
  HEIGHT, 4 by 4) for the hover time. HOVER_DEFAULT and 0 both mean
  SPI_GETMOUSEHOVERTIME, 400 ms (r1 `t-tmehover-default`, r2
  `t-tmehover-0`). The hover request then ends; a leave request stays.
- TME_CANCEL removes the given part only (r1 `tme-query-after-cancel`
  flags 0x2). Tracking ends when its window is destroyed.
- *SystemParametersInfo* answers the hover time, width and height, and
  SPI_GETMOUSE (6, 10, 1) and SPI_GETMOUSESPEED (10), from r1's table
  (D343's rule). minwine applies no pointer acceleration of its own: the
  compositor's is already in the pointer's position. Setting these
  changes the process's answers only.

**Amends D365** (comctl32 `_TrackMouseEvent` forwards to user32),
**D367** (capture now routes pointer messages; releases do not end it)
and **D386** (a click on the menu bar or on TrackPopupMenu's popups runs
the menu loop).

**Rules out:** hit testing on the platform's thread; WM_NCHITTEST sent
by the main thread; activation by a press under capture; global
capture outside the compositor's implicit grab.
