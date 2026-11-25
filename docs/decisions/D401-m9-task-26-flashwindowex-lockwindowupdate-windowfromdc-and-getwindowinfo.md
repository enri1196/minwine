# D401. M9 Task 26: FlashWindowEx, LockWindowUpdate, WindowFromDC and GetWindowInfo

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D443
- **Superseded by:** —

**Context.** D365 put these four in Task 26's scope ("window relations and
activation"), and the targets import them. They were still missing when
the `m9_focus` fixture's rules were drawn up: native run r3's `desk-*`
lines answered ERROR_PROC_NOT_FOUND here. A fixture should not write a gap
into its rules, so they are built first. With them, all of the `desk-*`
lines of `m9_focus_probe` match r3 but one. That one,
`desk-lock-a-trace`, is the shell's WM_GETICON, which the comparisons
leave out.

**Decision: FlashWindowEx.**
- *Checks.* FLASHWINFO's cbSize must be 32 and its window a window: else
  FALSE with ERROR_INVALID_PARAMETER, for a bad window too
  (`desk-flash-bad-size`, `desk-flash-garbage 0 87`).
- *With FLASHW_CAPTION* the window gets WM_NCACTIVATE with its own
  state (`desk-flash-trace B.ncact:0` for an inactive window). With
  FLASHW_CAPTION or FLASHW_TRAY the compositor is asked for attention,
  as for D367's foreground lock (SDL's FlashWindow).
- *The value* is 0 when the window was flashing, else 0x8000
  (`desk-flash 32768`, `desk-flash-stop 0`). Windows' documentation
  speaks of the caption's state, but r3's inactive window answered
  0x8000; minwine reproduces r3.
- *Stopping.* FLASHW_STOP ends the flashing; a count running out does
  not.

**Decision: LockWindowUpdate.**
- *One window at a time,* in the process's window table. Locking while
  one is locked, and unlocking when none is, are FALSE with
  ERROR_INVALID_PARAMETER; a bad window is ERROR_INVALID_WINDOW_HANDLE
  (`desk-lock-*`). A destroyed locked window unlocks.
- *While locked,* DCs of the window and its descendants (GetDC,
  GetWindowDC, BeginPaint) have an empty visible region, so drawing does
  not show.
- *On unlock,* a window whose DC was handed out during the lock is
  invalidated and erased with its children. One that was not gets
  nothing (`desk-unlock-trace -`).
- The DCX_LOCKWINDOWUPDATE drawing of a drag image is not provided:
  GetDCEx is not in minwine.

**Decision: WindowFromDC** answers a window DC's window, the screen DC's
desktop window, and NULL for a memory DC or a handle that is no DC, with
no error (`desk-windowfromdc-*`).

**Decision: GetWindowInfo** fills WINDOWINFO from the window's own calls:
- the window and client rectangles on the screen, and the styles;
- WS_ACTIVECAPTION when the window is the active one
  (`desk-windowinfo-b-status 0x0` for an inactive window);
- the left and bottom border sizes from the two rectangles;
- the class atom, and 0x0400 as the creator version.

A cbSize that is not 60 is still filled and answers TRUE with
ERROR_INVALID_PARAMETER (`desk-windowinfo-bad-size 1 87`). A bad window
is ERROR_INVALID_WINDOW_HANDLE.

**Decision: AllowSetForegroundWindow** (D367 kept its in-process meaning)
now checks its process id. ASFW_ANY and the process's own id answer TRUE.
Another id answers TRUE when OpenProcess finds the process, else FALSE
with ERROR_INVALID_PARAMETER (`desk-allowfg-garbage 0 87`).

**Decision: two fixes the fixture's triage found.**
- *A top-level window clips its siblings.* CreateWindowEx gives every
  top-level window WS_CLIPSIBLINGS, as Windows does (run r3
  `act-windowinfo-a-style 0x14cf0000` for WS_OVERLAPPEDWINDOW; Task 25's
  `setparent-desktop-style`). minwine gave it only on SetParent to the
  desktop (D379).
- *CloseClipboard keeps the caller's error.* Publishing the clipboard to
  the Wayland selection no longer resets it (`cb-close 1 12345`).

**Not changed: SWP_NOZORDER after an activating show.** Windows' show of
a WS_EX_NOACTIVATE or disabled window ends with WM_WINDOWPOSCHANGED flags
0x1847 where minwine sends 0x1843 (`act-show-noactivate-style-trace`,
`act-show-disabled-trace`). Adding the bit when the activation's nested
z-order step moved the window broke four traces that matched
(`act-bringtotop-b`, `act-swp-top-a`, `act-restore`,
`act-show-hidden-again`), so the cause is something else. The fixture
leaves the bit out of those two lines (D402).

**The bridge.**
- op::FOCUS gains FLASH (17) and LOCK_UPDATE (18).
- op::RELATION gains FROM_DC (10).
