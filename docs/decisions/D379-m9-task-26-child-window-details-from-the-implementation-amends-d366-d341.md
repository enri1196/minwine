# D379. M9 Task 26: child-window details from the implementation (amends D366, D341)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Implementing D366's child windows and comparing the
`m9_focus_probe` output under minwine with native run r3 (run 44389690549)
line by line showed where D366 and D341 read r3 too broadly or left a value
unexplained.

**Decision.**
- *WM_PARENTNOTIFY* for creation and destruction goes to the direct parent
  only, unless the child has WS_EX_NOPARENTNOTIFY
  (`own-create-grandchild-trace`: `C1.pnotify:0x1,201`, nothing to A).
  D366's "and to each further ancestor" does not hold for these events.
- *A new owned window* goes just above its owner, below the windows that
  owner already owns (`own-top-zorder P P2 A`, P created first); D366's
  "top of the list" holds for unowned windows.
- *WM_WINDOWPOSCHANGED's bits 0x10000000 (shown) and 0x20000000 (hidden)*,
  which D341 gives every window but a tool window: neither for a child; the
  shown bit not for a WS_EX_NOACTIVATE window without WS_EX_APPWINDOW
  (`act-show-noactivate-style-trace`: `0x1847`), the hidden bit also not
  for an owned window (`own-minimize-owner-trace`: `P.posed:0x1897`, while
  its show is `0x10001857`); 0x40000000 is SetWindowPos's own (D377).
- *DestroyWindow*: the hide inside it hands no activation on; the owned
  windows are destroyed, then activation leaves (`own-destroy-owner-trace`).
  A child gets WM_SHOWWINDOW(FALSE) before its hide, after its
  WM_PARENTNOTIFY (`act-destroy-focus-child-trace`).
- *A child's SetWindowPos* sends WM_CHILDACTIVATE after
  WM_WINDOWPOSCHANGING unless SWP_NOACTIVATE; SetParent to another parent
  is a change even at the same coordinates, with no SWP_NOCLIENTMOVE
  (`own-setparent-child-trace`: `C2.posing:0x5 C2.childact
  C2.posed:0x80d C2.move`). A window set to the desktop gains
  WS_CLIPSIBLINGS (`0x44000000`), and GetParent of a top-level window
  that keeps WS_CHILD is the desktop window (`own-parent-after-desktop`).
- *A child's DCs* draw on the top-level frame at the child's client origin
  within its visible region (D366); the runtime sets this on the DC each
  time it hands it out (GetDC, BeginPaint, the erase DC), so an own DC
  follows a moved child at its next GetDC or BeginPaint.
- *Painting order*: a window shown or resized has its visible descendants
  invalidated too, and a child of a hidden window is not painted.

**Differences kept** (for the fixture's rules): when the owner moves in
z-order Windows sends its owned windows WM_WINDOWPOSCHANGING with the
order chain (`own-owner-to-top-trace`), which minwine does not send; the
class atom's value; WindowFromPoint where r3's runner covered the probe.

**Amends D366** (parent notification, owned windows' place) **and D341**
(the shown and hidden bits).
