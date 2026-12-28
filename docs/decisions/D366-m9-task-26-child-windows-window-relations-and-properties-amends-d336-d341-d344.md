# D366. M9 Task 26: child windows, window relations and properties (amends D336, D341, D344)

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D379, D384, D395, D403, D443, D1103, D1141, D1142, D1499
- **Superseded by:** —

**Context.** D365 chose the child-window model: a WS_CHILD window is a
window record drawn inside its top-level ancestor's frame, never a native
toplevel. Until now `create_window` refused a parent or WS_CHILD with
ERROR_NOT_SUPPORTED (50), D336 left child clipping unmodelled, D341 made the
SDL window show only the client, and D344 refused SetParent to a real
window. Native run r3 of `m9_focus_probe` (workflow `m9-inherit-windows`
run 44389690549, Windows Server 2025 24H2, build 10.0.26100.33674,
`docs/m9-evidence/task26-focus-probe-r3-windows`) traced the owner family
(`own-*`), the property family (`prop-*`) and child creation, hiding and
destruction in the activation family; every rule below is a line of r3
unless it says otherwise.

**Decision: the window tree.**
- The host window record gains a parent, an owner, an ordered child list
  (the z-order, topmost first) and a control id (the `hMenu` of a child).
  Top-level windows have the desktop window as their parent. The tree is
  per process like every window (D334).
- *Creation.* WS_CHILD without a parent is ERROR_TLW_WITH_WSCHILD (1406,
  `own-child-no-parent`); an invalid parent or owner is
  ERROR_INVALID_WINDOW_HANDLE (`own-child-garbage-parent`,
  `own-popup-garbage-owner`). A child or an owned window may belong to
  another thread of the process; its messages go to its own thread. An owner
  that is a child is replaced by its top-level ancestor
  (`own-popup-owned-by-child-owner`). A new child goes to the bottom of its
  siblings (`own-children-zorder C1 C2`, created in that order); a new
  top-level window goes to the top of the process's top-level list, below
  nothing but windows it owns, which stay above their owner
  (`own-top-zorder P P2 A`).
- *A child's messages* (`own-create-child-visible-trace`): no
  WM_GETMINMAXINFO, then WM_NCCREATE, WM_NCCALCSIZE(FALSE), WM_CREATE,
  WM_SIZE, WM_MOVE; then WM_PARENTNOTIFY(WM_CREATE, id) to the parent
  unless WS_EX_NOPARENTNOTIFY, and to each further ancestor while the
  window below it is a child without WS_EX_NOPARENTNOTIFY; then, for
  WS_VISIBLE, ShowWindow's sequence with SetWindowPos flags 0x57, during
  which the parent's newly covered area is erased (`B.erase` between
  `posing` and `posed`), followed by the parent's WM_PAINT before the
  child's.
- *Relations* (`own-rel-*`): GetParent is the parent of a child, the owner
  of a WS_POPUP (P), and 0 for an owned overlapped window (P2) and a
  top-level without owner; GetWindowLongPtr(GWLP_HWNDPARENT) is the parent
  of a child and the owner of a top-level. GetAncestor(GA_PARENT) of a
  top-level is the desktop window; GA_ROOT is the top-level ancestor;
  GA_ROOTOWNER follows owners from there (P2's own root owner is itself in
  r3, since GetParent of an overlapped window is 0, and Windows' walk uses
  GetParent). An unknown flag is ERROR_INVALID_PARAMETER; the desktop
  window answers 0. GetWindow walks the tree (GW_CHILD, GW_HWNDFIRST/LAST/
  NEXT/PREV, GW_OWNER, GW_ENABLEDPOPUP); an unknown command is
  ERROR_INVALID_GW_COMMAND (1443). IsChild is true only for descendants
  through WS_CHILD links (not owned windows, not the window itself).
  EnumChildWindows is depth first in z-order (`C1 G C2`) and returns FALSE
  with no error when there are no children; EnumThreadWindows lists the
  thread's top-level windows in z-order; for a thread id that is not a
  thread it calls nothing, returns TRUE and sets ERROR_INVALID_PARAMETER
  (`own-enumthread-garbage 1 87`).
  FindWindow(Ex)W match the class and the title (case-insensitive) among
  top-level windows, or among a parent's direct children for FindWindowExW;
  GetDlgItem and GetDlgCtrlID look at direct children by id
  (ERROR_CONTROL_ID_NOT_FOUND, 1421). GetClassName and GetClassInfoEx
  follow `own-classname-*` and `own-classinfo-*` (ERROR_CLASS_DOES_NOT_EXIST
  1411 for an unknown class or another instance's class; a zero-length
  buffer is ERROR_INSUFFICIENT_BUFFER 122; the A form counts bytes).
- *Visibility.* IsWindowVisible is WS_VISIBLE of the window and every
  ancestor up to the top level (`own-child-visible-after-hide 0`); amends
  D344, which had no ancestors to walk. A minimized owner hides its owned
  windows with WM_SHOWWINDOW(FALSE, SW_PARENTCLOSING) and shows them again
  with SW_PARENTOPENING on restore (`own-minimize-owner-trace`,
  `own-restore-owner-trace`); hiding an owner leaves owned windows
  visible (`own-popup-visible-after-hide 1`).
- *Destruction* (`own-destroy-owner-trace`, `ctl-destroy-parent-trace`):
  the window is hidden first (D341), then each owned window is destroyed
  completely (hidden, WM_DESTROY, WM_NCDESTROY), then activation leaves the
  window (D367), then WM_DESTROY goes to the window and its descendants in
  pre-order, and WM_NCDESTROY to them in post-order, the window last. A
  focused child that is destroyed or hidden gives the focus to its parent
  before its WM_DESTROY (`act-destroy-focus-child-trace`,
  `act-hide-focus-child-trace`). WM_PARENTNOTIFY(WM_DESTROY) goes to the
  parent before the child is hidden (`B.pnotify:0x2,11`). Children are
  destroyed with their parent even when owned by other threads.
- *SetParent* (amends D344): a child moves to another parent keeping its
  client position, with SetWindowPos flags 0x5 and WM_CHILDACTIVATE
  (`own-setparent-child-trace`); the previous parent is returned. A child
  set to the desktop window becomes a top-level window and keeps WS_CHILD in
  its style (`own-setparent-to-desktop-style 0x44000000`), as Windows does;
  in minwine it gets an SDL toplevel at that moment. A top-level window set
  to a real parent becomes a child and its SDL window is destroyed (the
  client drawing moves into the new parent's frame). D344's refusal of a
  real parent ends.
- *ChildWindowFromPointEx* (`own-cwfp-*`) tests direct children only,
  CWP_ALL includes hidden and disabled children and static controls, the
  CWP_SKIP* flags drop them, the parent is returned when no child contains
  the point and 0 when the point is outside the parent.
  *WindowFromPoint* returns the deepest visible child at a screen point
  among the process's windows, skipping a child that answers HTTRANSPARENT
  to WM_NCHITTEST when a sibling below it is hit (Windows documentation).
  r3's `own-wfp-*` lines all name a window outside the probe (the runner's
  console covered the probe window), so no rule is taken from them; the
  `m9_focus` fixture checks WindowFromPoint with its windows topmost.
  Screen points are in the caller's view (D340); a point not on one of the
  process's windows gives 0 (other clients' surfaces are not windows here,
  D334).

**Decision: painting and clipping** (amends D336 and D341).
- *The native rectangle.* A top-level window's SDL window shows its
  *native rectangle*: the window rectangle less the caption and outer
  borders that the compositor draws in their place. Everything inside it
  is drawn by minwine into the frame (D337): the menu bar (D370), the
  window's own scroll bars and client edge, and the client. A window with
  none of these has a native rectangle equal to its client, as in D341.
  The frame covers the native rectangle; the client sits at its offset
  inside it.
- *Children share their top-level frame.* A child has no frame and no SDL
  window. Its DCs draw into the top-level frame at the child's origin,
  clipped to its *visible region*: its window rectangle, intersected with
  every ancestor's client, less the rectangles of visible siblings above it
  when it has WS_CLIPSIBLINGS, less its visible children when it has
  WS_CLIPCHILDREN (a parent without WS_CLIPCHILDREN draws over its
  children, as on Windows). A client DC is further clipped to the child's
  client. The visible region is recomputed when a window in the tree moves,
  shows, hides or changes z-order.
- *Update regions* stay per window in client coordinates (D336). Showing,
  hiding, moving or resizing a child invalidates the parent's area it
  covered or uncovered and the child's new area. RedrawWindow's
  RDW_ALLCHILDREN and RDW_NOCHILDREN now act; without either, children are
  included unless the window has WS_CLIPCHILDREN (Windows documentation).
  Generated WM_PAINT goes to a parent before its children (the traces
  above). A child's non-client area (WS_BORDER, WS_EX_CLIENTEDGE, its
  scroll bars) is inside the top-level frame, so DefWindowProc's
  WM_NCPAINT draws it.
- *Geometry.* A child's rectangle is in its parent's client coordinates;
  SetWindowPos, MoveWindow and the D341 orders apply to it without
  activation (a child is never activated) and without any SDL request.
  ScreenToClient and MapWindowPoints add the chain of client offsets up to
  the top level.

**Decision: window properties.** Get/Set/RemovePropW (and the A forms,
EnumProps(Ex)) keep a per-window list of (atom, value) pairs on the host
record. Names are global atoms, matched case-insensitively
(`prop-get-case`); a MAKEINTATOM value names the atom directly. SetProp
replaces a value; a value of 0 is stored (`prop-set-zero`). GetProp of a
name that is not an atom returns 0 and sets ERROR_FILE_NOT_FOUND, the atom
lookup's error (`prop-get-missing 0 2`); a name that is an atom but not
on the window returns 0 with no error (`prop-get-after-remove`). An empty name is
ERROR_INVALID_NAME (123); SetProp with a NULL name is ERROR_INVALID_PARAMETER
and GetProp with one returns 0 with no error. Any thread of the process may
read and write any window's properties (`prop-other-thread-*`), including
the desktop window's. The list goes when WM_NCDESTROY has run; a bad or
destroyed window is ERROR_INVALID_WINDOW_HANDLE. Windows removes no
property itself; nothing frees the values.

**Rules out:** an SDL window, subsurface or popup for a WS_CHILD window; a
second frame per child; WindowFromPoint naming another client's surface.
