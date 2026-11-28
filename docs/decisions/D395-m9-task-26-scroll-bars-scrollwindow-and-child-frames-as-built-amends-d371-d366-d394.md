# D395. M9 Task 26: scroll bars, ScrollWindow and child frames as built (amends D371, D366, D394)

- **Status:** active
- **Recorded:** 2026-11-21
- **Milestone:** M9
- **Amended by:** D442, D449
- **Superseded by:** —

**Context.** Slice 7c starts with D371's scroll bars: a window's own bars
(WS_VSCROLL, WS_HSCROLL), the ScrollBar class, their functions, and
ScrollWindow(Ex). Compared with native run r3 (run 44389690549), 40 of the
42 `ctl-sb-*`, `ctl-win-*`, `ctl-classinfo-scrollbar` and
`ctl-dlgcode-scrollbar` lines of `m9_focus_probe` match, traces included.
The two that differ are:
- the class atom's value;
- `ctl-win-setinfo-trace`, where Windows sends three WM_GETICON, which the
  comparison ignores.

**Decision: the state.**
- *Where it is kept.* A window's two bars and a scroll bar control's own
  bar live with the window in the NT layer, so any thread sees them.
  Bridge operation 102, op::SCROLL, has these selectors:
  - INFO, SET, SHOW, ENABLE and TRACK;
  - REGION, which sets a region handle to a union of rectangles (for
    ScrollWindowEx).
- *The rules* are in `controls::scroll`, host-tested with r3's values.
  - A window's bars start at 0 to 100 once its style shows one; both
    exist then (`ctl-win-hscroll-absent`).
  - A control's bar starts all zero (`ctl-sb-default`).
  - The page fits the range. The position stays in `min` to
    `max - page + 1`, and the tracking position follows it
    (`ctl-sb-after-set`, `ctl-sb-after-setrange`).
- *Errors.* A window with no bars is ERROR_NO_SCROLLBARS (1447), and so is
  a window bar of a scroll bar control (`ctl-sb-wrong-bar`).
- *Showing and hiding.* A new range or page shows a window's bar that can
  scroll and hides one that cannot (`ctl-win-*-trace`).
  - The style bit changes with no WM_STYLECHANGING.
  - The frame is recalculated with SetWindowPos 0x37.
  - Under SIF_DISABLENOSCROLL a shown bar is disabled instead, and a
    hidden one stays hidden (`ctl-win-style-disablenoscroll`).
- *ShowScrollBar* changes the style bits and recalculates the frame only
  when they change.
- *EnableScrollBar* sets the disabled arrows.
- *SetScrollInfo* checks no size field (`ctl-sb-setinfo-bad-cbsize`).
  - On a window's bar it ends with last error 0 (`ctl-win-setinfo 30 0`).
  - On a control it sends SBM_SETSCROLLINFO (`ctl-sb-setinfo-trace`).
  - SetScrollPos and SetScrollRange go through it; SetScrollPos answers
    the old position.
  - The control functions send SBM_*, as Windows' do.
- *GetScrollBarInfo* answers the bar's screen rectangle, its arrow size,
  its thumb and the parts' states. It takes OBJID_VSCROLL, OBJID_HSCROLL,
  or OBJID_CLIENT of a control through SBM_GETSCROLLBARINFO; cbSize must
  be 60.

**Decision: the frame.**
- *Room for the bars.* DefWindowProc's WM_NCCALCSIZE takes SM_CXVSCROLL
  from the client's right and SM_CYHSCROLL from its bottom.
  AdjustWindowRectEx still leaves them out, as documented.
- *The native rectangle* of a top-level window (D366) holds its bars too,
  as it holds the menu bar: `Geometry.scroll`.
  - The SDL window is the client, the menu bar and the bars.
  - The menu bar spans the vertical bar.
- *What DefWindowProc's WM_NCPAINT draws* through the window DC, after
  the menu bar:
  - the bars: arrows, a track in COLOR_SCROLLBAR, a thumb, and the corner
    in COLOR_3DFACE;
  - a child window's frame: WS_BORDER's line in COLOR_WINDOWFRAME, a
    dialog or sizing frame raised, WS_EX_CLIENTEDGE sunken and
    WS_EX_STATICEDGE sunken outer.

  Nothing drew child frames before; a top-level frame stays the
  compositor's (D366).
- *A child's window DC* (GetWindowDC) now reaches its whole window
  rectangle, frame included, within its ancestors' clients and less the
  siblings and children its DCs leave out (`Windows::window_dc_place`).
  Before, it was clipped to the child's client area, so a child's
  WM_NCPAINT drew nothing.
- *Clicks.* WM_NCHITTEST answers HTVSCROLL and HTHSCROLL over the bars,
  and WM_NCLBUTTONDOWN there tracks the bar. Tracking is Windows' modal
  loop:
  - the first WM_VSCROLL or WM_HSCROLL;
  - repeats every 50 ms after 400 ms while the part is held;
  - SB_THUMBTRACK as the thumb moves;
  - SB_THUMBPOSITION and SB_ENDSCROLL at the end.

  The thumb's smallest size, eight pixels, is minwine's. Mouse delivery
  itself is Task 28's.
- *WM_WINDOWPOSCHANGED's default.* A window that has not had its first
  WM_SIZE and WM_MOVE always gets WM_SIZE. It gets WM_MOVE too unless only
  SWP_NOCLIENTMOVE holds it back:
  - under both flags it gets both, WM_SIZE first (run r2);
  - under SWP_NOCLIENTSIZE alone it gets both (Task 25 run r5
    cs-trace-minimize);
  - under SWP_NOCLIENTMOVE alone, as for a hidden window's frame change,
    it gets WM_SIZE alone (`ctl-win-setinfo-hidden-bar-trace`).

**Decision: the ScrollBar class.**
- It is registered as a system class: style 0x88, 80 extra bytes, the
  arrow (`ctl-classinfo-scrollbar`). WM_GETDLGCODE is DLGC_WANTARROWS
  (`ctl-dlgcode-scrollbar 0x1`).
- It paints asking its parent with WM_CTLCOLORSCROLLBAR.
  - DefWindowProc answers COLOR_SCROLLBAR's brush.
  - A change with redraw draws at once (`ctl-sb-setinfo-trace`:
    ctlcolor:5).
- Its arrows, track and thumb track the mouse as a window's bar does,
  telling its parent with the control as LPARAM. The arrow keys, Page Up,
  Page Down, Home and End send one scroll code and SB_ENDSCROLL.
- SBS_SIZEBOX and SBS_SIZEGRIP draw a plain face.

**Decision: the caret while drawing.** A control hides its caret while it
redraws or changes text, as Windows' controls do. HideCaret and ShowCaret
on a window without the caret fail with ERROR_ACCESS_DENIED, and that is
the last error r3 shows:
- after the scroll bar control's set functions (`ctl-sb-setinfo 91 5`,
  `ctl-sb-setpos 91 5`);
- after EM_UNDO (`ctl-edit-undo 1 5`).

D394's undo now hides and shows the caret rather than setting the error.
ScrollWindow(Ex) keeps the caller's error (`ctl-win-scrollwindow 1
12345`).

**Decision: ScrollWindow(Ex).**
- *The pixels.* The client's pixels in the scroll rectangle, within the
  clip rectangle, move with a same-surface BitBlt (gdi gathers before it
  writes). The caret is hidden meanwhile.
- *The update area* is what is left behind, at most two rectangles:
  - invalidated under SW_INVALIDATE and erased under SW_ERASE;
  - given in the region and the rectangle;
  - answered as NULLREGION, SIMPLEREGION or COMPLEXREGION;
  - a pending update region makes the whole area the update.
- *SW_SCROLLCHILDREN* moves the children.
- *ScrollWindow* invalidates and erases, and moves the children when
  given no scroll rectangle (`ctl-win-scrollwindow-trace`: paint, erase).
- *A bad window* is ERROR (0) with ERROR_INVALID_WINDOW_HANDLE
  (`ctl-win-scrollwindow-garbage`).

**Decision: the Edit control's bars** (amends D394). A multi-line Edit
with WS_VSCROLL or WS_HSCROLL keeps its bars in step with its view:
- the vertical bar over its lines, a page of the lines it shows;
- the horizontal bar over its widest line.

They stay shown and are disabled when nothing scrolls
(SIF_DISABLENOSCROLL): r3's multi-line traces show no frame change.

**Differences kept:**
- the class atom's value;
- the thumb's minimum size;
- the bars' look, which is classic with frame-control glyphs, not
  Windows' bitmaps.

**Amends D371** (the scroll bars' details above), **D366** (the native
rectangle holds a top-level window's scroll bars; WM_NCPAINT draws child
frames) and **D394** (the undo's last error, the Edit's bars).
