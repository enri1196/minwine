# D336. M9 Task 24: the paint lifecycle, update regions, erasing and window DCs (amends D330)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** D341, D366, D443, D1123
- **Superseded by:** —

**Context.** D330 kept paint as a whole-window flag for Task 23 and said
Task 24 replaces it. Native probe runs r1 to r3 of `m9_gdi_probe`
(`docs/m9-evidence/task24-gdi-probe-r*-windows`) measured update regions,
WM_ERASEBKGND, BeginPaint/EndPaint, RedrawWindow and window DCs on a
WS_POPUP window.

**Decision.**
- *The client is the whole window.* minwine draws no non-client frame: the
  compositor decorates the SDL window, so GetClientRect, GetWindowDC and the
  window's frame all cover the SDL window's size (a WS_POPUP window on
  Windows). AdjustWindowRectEx and the frame metrics are Task 25's.
- *Update regions* are banded regions in client coordinates (`gdi::region`),
  with NULLREGION/SIMPLEREGION/COMPLEXREGION as Windows reports them.
  InvalidateRect and RedrawWindow add the area clipped to the client
  (reversed corners normalized); a hidden window keeps nothing and hiding
  drops what it had; InvalidateRect of an invalid window answers TRUE with
  ERROR_INVALID_WINDOW_HANDLE; RedrawWindow's flags outside 0xFFF are
  ERROR_INVALID_FLAGS, RDW_INVALIDATE wins over RDW_VALIDATE, RDW_FRAME and
  RDW_INTERNALPAINT are kept, and a WM_PAINT retrieved for a window with no
  update region ends its internal paint, removed or not.
- *Erasing.* An invalidation with bErase marks the region's background.
  WM_ERASEBKGND (wParam a DC clipped to the update region) is sent by
  BeginPaint, by ShowWindow of a hidden window before it returns (with
  WM_NCPAINT first, the whole client invalid), after a visible creation,
  and by RDW_ERASENOW/RDW_UPDATENOW and GetUpdateRect/GetUpdateRgn with
  bErase. DefWindowProc fills it with the class background (a brush or
  `COLOR_* + 1`, from Windows' default system colours, run r2) and answers
  1, or 0 without one; a 0 from a WM_ERASEBKGND sent outside BeginPaint
  makes BeginPaint set fErase without sending another (run r1,
  nobrush-ps). DefWindowProc's WM_PAINT is BeginPaint and EndPaint.
- *BeginPaint* takes the update region (the window is valid at once), sends
  WM_NCPAINT after RDW_FRAME, gives a DC clipped to the region (drawing
  elsewhere is dropped, run r1 clip-*), and rcPaint its bounds; with nothing
  invalid the region and rcPaint are empty. EndPaint answers TRUE and
  releases the DC (ERROR_DC_NOT_FOUND for one it cannot release).
  UpdateWindow sends WM_PAINT only for a visible window with an update
  region.
- *Window DCs* belong to the thread that got them (another thread's
  ReleaseDC is ERROR_DC_NOT_FOUND); a released one returns to its window's
  cache and the next GetDC or BeginPaint of that window gets the same
  handle (run r1: ShowWindow's erase DC is the later BeginPaint's);
  DeleteDC of one succeeds; a window's DCs go with it. CS_OWNDC and
  CS_CLASSDC windows have one DC that ReleaseDC keeps and BeginPaint clips.
  Drawing through a window DC never invalidates.
- *Resize* comes from the compositor (SDL's size event): the frame keeps its
  top-left pixels, the area gained is invalid and marked for erasing, the
  whole client for CS_HREDRAW (width) or CS_VREDRAW (height) classes, as run
  r1's SetWindowPos family showed; the erase comes at BeginPaint, not
  during the size change, since no user32 call is running then.
  SetWindowPos itself is Task 25's.
- *Not modelled:* child windows (WS_CHILD creation is refused until Task 26,
  so child clipping, WS_CLIPCHILDREN and RDW_ALLCHILDREN/RDW_NOCHILDREN have
  nothing to act on), minimized windows (Task 25), the caret, WM_SYNCPAINT.

**Rules out:** posting WM_PAINT or WM_ERASEBKGND; validating a window because
BeginPaint returned a DC without taking its region; erasing on the host
side of a window procedure's call.
