# D443. M9 Task 46: layered windows, window regions, GetDCEx, InvalidateRgn and message filters (amends D336, D337, D366, D376, D401, D430)

- **Status:** active
- **Recorded:** 2026-11-25
- **Milestone:** M9
- **Amended by:** D1314, D1419
- **Superseded by:** —

user32 exports SetLayeredWindowAttributes, GetDCEx, InvalidateRgn,
SetWindowRgn and ChangeWindowMessageFilterEx, and with them
GetLayeredWindowAttributes, ValidateRgn, GetWindowRgn and GetWindowRgnBox,
which fall out of the same state. GetDC and GetWindowDC become GetDCEx
calls. The state is the host's (`nt_layer::windows::Window`'s `layered`,
`region`, `msg_filter` and `native`, behind the new window-bridge
operation 111 and a wider operation 35). A top-level window's layering
reaches the compositor as its SDL window's opacity and its frame's alpha
channel; the limits are restriction lines.

**Context.**
- *What stopped the targets.* The task's rule is that functions an earlier
  task left out are implemented now. These five user32 rows were POST with
  no M9 owner, and the targets import them statically
  (`target/m9/left-behind/targets-missing.tsv`): SetLayeredWindowAttributes
  (Notepad++ 8.9.9, SumatraPDF 3.6.1, Chocolate Doom's SDL2), GetDCEx and
  ChangeWindowMessageFilterEx (Notepad++), InvalidateRgn (SumatraPDF),
  SetWindowRgn (SDL2). A call to a missing import ends the process through
  a fail-closed thunk.
- *How they use them.* From memory of their public sources: Notepad++ makes
  dialogs translucent with `SetWindowLongPtr(GWL_EXSTYLE, ... |
  WS_EX_LAYERED)` then `SetLayeredWindowAttributes(..., LWA_ALPHA)`, and
  allows WM_COPYDATA and the drag-and-drop messages through the message
  filter for an elevated instance; SDL2's `WIN_SetWindowOpacity` does the
  same LWA_ALPHA dance and its shaped windows use SetWindowRgn. All of
  them use LWA_ALPHA only.
- *Sources.* Learn: the GetDCEx, GetDC, GetWindowDC, ReleaseDC,
  InvalidateRgn, ValidateRgn, RedrawWindow, SetWindowRgn, GetWindowRgn,
  GetWindowRgnBox, SetLayeredWindowAttributes, GetLayeredWindowAttributes,
  ChangeWindowMessageFilterEx and CHANGEFILTERSTRUCT pages, "Window
  Classes" (CS_OWNDC, CS_CLASSDC, CS_PARENTDC), "Window Features" and
  "Layered Windows", "Extended Window Styles" (WS_EX_LAYERED), and WM_NCPAINT
  (its example passes its screen region to GetDCEx). Rules no page settles
  are marked "(memory)". SDL 3.4.20's source (`target/deps/SDL-release-
  3.4.20`): `Wayland_SetWindowOpacity` sets wp_alpha_modifier_v1's
  multiplier and fails without the protocol; SDL_SetWindowShape needs
  SDL_WINDOW_TRANSPARENT, the Wayland driver has no UpdateWindowShape (the
  renderer only multiplies the shape into the buffer), and no API sets a
  toplevel's input region; SDL_WINDOW_TRANSPARENT is fixed at creation
  (EGL alpha size 8, no opaque region). Wine was not consulted; it needs a
  display for every window here and stubs ChangeWindowMessageFilterEx, so
  there are no goldens.

**Decision: GetDCEx.**
- GetDC is GetDCEx with the clipping the window's styles give
  (WS_CLIPCHILDREN, WS_CLIPSIBLINGS) and its class's CS_PARENTDC;
  GetWindowDC the same with DCX_WINDOW. GetDCEx itself takes the clipping
  from its flags alone (Learn lists them as the choices). A top-level
  window's window DC still draws over its children (D366).
- DCX_WINDOW: the window rectangle, origin its top-left. DCX_CACHE: a cache
  DC even for a CS_OWNDC or CS_CLASSDC class. DCX_CLIPCHILDREN and
  DCX_CLIPSIBLINGS: as the styles. DCX_PARENTCLIP: the parent's visible
  region, the origin the window's, the parent's WS_CLIPCHILDREN ignored
  (Learn). CS_PARENTDC makes a child's GetDC a parent-clipped DC unless
  the parent has WS_CLIPCHILDREN (Learn's class style; the exception is
  memory); BeginPaint keeps the window's own clipping.
- DCX_INTERSECTRGN and DCX_EXCLUDERGN: hrgnClip is in screen coordinates
  (WM_NCPAINT's example), intersected with or taken from the visible region.
  The system owns it once the call succeeds (Learn) and deletes it at
  ReleaseDC (memory: "when it is no longer needed"). A NULL or non-region
  handle intersects to nothing and excludes nothing (memory). A failed call
  leaves the region the caller's.
- DCX_INTERSECTUPDATE and DCX_EXCLUDEUPDATE (Learn: reserved): the update
  region, in the DC's coordinates. DCX_VALIDATE with DCX_INTERSECTUPDATE
  validates it (memory: BeginPaint's own use).
- DCX_LOCKWINDOWUPDATE draws though LockWindowUpdate holds the window
  (amends D401).
- DCX_NORESETATTRS: ReleaseDC keeps the cache DC's attributes and clip, and
  the next GetDC of the window, which takes the same handle again (D336's
  cache), finds them. Without it the attributes reset as before.
- CS_CLASSDC stays modelled as one DC per window (D336), declared.

**Decision: InvalidateRgn and ValidateRgn.** InvalidateRect's path (D336,
D366's children): the region in client coordinates joins the update
region, clipped to the client; NULL is the whole client; children follow
RedrawWindow's rule (included unless WS_CLIPCHILDREN). InvalidateRgn
answers nonzero always (Learn) and an error is only the last error, as
InvalidateRect does (D336). An HRGN that is no region is
ERROR_INVALID_HANDLE for all of operation 39's callers, RedrawWindow
included, which took it as the whole window before (memory; amends D336).

**Decision: SetWindowRgn.**
- The region is in window coordinates (Learn). After a successful call the
  host keeps a copy and the handle, which it deletes when another region
  replaces it or the window goes (Learn: "The system deletes the region
  handle when it no longer needed"). minwine reads the region once; later
  changes to the handle, which Learn forbids, are not seen. NULL removes
  the region. A failed call (no window, ERROR_INVALID_WINDOW_HANDLE; a
  handle that is no region, ERROR_INVALID_HANDLE, memory) leaves it the
  caller's.
- user32 then calls SetWindowPos with SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER,
  SWP_NOACTIVATE and SWP_FRAMECHANGED, and SWP_NOREDRAW unless bRedraw
  (Learn: WM_WINDOWPOSCHANGING and WM_WINDOWPOSCHANGED are sent). Task 25's
  SetWindowPos sends no WM_WINDOWPOSCHANGED for a call that changes
  nothing, so SWP_FRAMECHANGED makes it send both, and WM_NCCALCSIZE with
  them (memory: Windows' own sequence is not documented).
- With bRedraw a visible window is invalidated with its frame and children,
  and so is the part of its parent it uncovers.
- The region clips every DC of the window and of its descendants (amends
  D366): a window's visible region is within its own and each ancestor's
  window region, and a sibling or child cuts out only its region's area.
- Hit testing: a point outside a window's region is not the window's
  (amends D430, below).
- GetWindowRgn copies the region into the caller's handle and answers its
  type; ERROR without one (Learn). GetWindowRgnBox answers its bounds.

**Decision: layered windows.**
- SetLayeredWindowAttributes needs WS_EX_LAYERED; unknown flags or a window
  without it are ERROR_INVALID_PARAMETER (memory). Child windows may be
  layered: minwine models Windows 10 (Learn: "Windows 8: The WS_EX_LAYERED
  style is supported for top-level windows and child windows"). Windows
  asks the program's manifest to declare Windows 8 for a layered child
  (memory); minwine does not check. Dropping WS_EX_LAYERED drops the
  attributes, so a window layered again needs the call again (memory).
  GetLayeredWindowAttributes answers them, and fails with
  ERROR_INVALID_PARAMETER before the first call (Learn: it "can be called
  only if the application has previously called
  SetLayeredWindowAttributes"; the code is memory). CS_OWNDC and CS_CLASSDC
  classes are not refused (Learn says the style "cannot be used" with them
  and names no error), declared.
- Not shown before its attributes (Learn, "Layered Windows": it "will not
  become visible until the SetLayeredWindowAttributes or
  UpdateLayeredWindow function has been called"). IsWindowVisible answers
  TRUE meanwhile. A top-level window's native show waits and happens at
  the call, with the activation the show asked for. A child draws nothing
  and covers nothing for its parent's and siblings' clipping. A window that
  gains WS_EX_LAYERED while shown keeps its last pixels until the call
  (Windows hides it, memory): unmapping a Wayland toplevel would lose its
  place and focus.
- Presentation of a top-level window (amends D337):
  - LWA_ALPHA is the SDL window's opacity, SDL_SetWindowOpacity through the
    compositor's wp_alpha_modifier_v1, for any window. Without the protocol
    a window made with an alpha channel carries the alpha in its buffer
    (premultiplied), any other shows opaque: restriction `layered-alpha`.
  - A window created with WS_EX_LAYERED gets an SDL window with an alpha
    channel (SDL_WINDOW_TRANSPARENT). Its frame's shape makes colour-keyed
    pixels and pixels outside the window region transparent: the platform
    owner presents it as premultiplied ARGB, copied without blending. Only
    those windows: every toplevel made transparent would lose the
    compositor's opaque region and direct scanout of fullscreen games.
  - A colour key or window region on a top-level window made without
    WS_EX_LAYERED is kept for drawing and hit testing, but the compositor
    shows those pixels: restriction `shape-opaque-window`.
- Child layered windows: alpha 0 and no attributes draw nothing (exact);
  alpha 255 is opaque (exact). A colour key or a partial alpha is kept,
  answered and hit-tested, but the child's pixels are drawn opaque into its
  top-level frame, logged once as `limit layered-child`: compositing them
  needs a surface of their own, which the child-window model (D366) does
  not have.
- UpdateLayeredWindow and UpdateLayeredWindowIndirect stay POST: no target
  imports them and per-pixel alpha needs its own surface.

**Decision: hit testing (amends D430).** Learn, "Layered Windows": "the
areas of the window that are color-keyed or whose alpha value is zero will
let the mouse messages through", and WS_EX_TRANSPARENT with WS_EX_LAYERED
lets all of it through. The same holds outside a window region. A window
that does not take the point is skipped by WindowFromPoint and by user32's
mouse hit test (no WM_NCHITTEST; the window beneath, then the parent, as
for HTTRANSPARENT). The colour key is matched against the pixel in the
window's frame. ChildWindowFromPoint(Ex) keep their rectangles; user32's
hit test asks with `CWP_HITTEST`, a flag of minwine's own above the 32
bits programs pass. A point a top-level window does not take is nowhere:
restriction `shape-input`.

**Decision: ChangeWindowMessageFilterEx.** minwine has no integrity
levels: every process of a prefix runs at one level, and UIPI only blocks a
lower level sending to a higher one, so no message is ever blocked and the
filter changes no delivery (within one process Windows does not filter
either). The window's list is kept so the function answers as Windows does
for its own changes: MSGFLT_ALLOW of an allowed message answers
MSGFLTINFO_ALREADYALLOWED_FORWND, MSGFLT_DISALLOW of a disallowed one
MSGFLTINFO_ALREADYDISALLOWED_FORWND, anything else MSGFLTINFO_NONE;
MSGFLT_RESET empties the list. MSGFLTINFO_ALLOWED_HIGHER is never answered:
the system-wide list of messages UIPI always passes is not documented, and
the process-wide ChangeWindowMessageFilter is not exported. A cbSize other
than 8 or an action above MSGFLT_DISALLOW is ERROR_INVALID_PARAMETER
(memory); no window is ERROR_INVALID_WINDOW_HANDLE.

**The restrictions (amends D376).** Each is logged once, as
`restriction <row> <category>: <detail>`:

| Windows behaviour | Category | What minwine does |
|---|---|---|
| Constant alpha of a layered window | Policy (`layered-alpha`) | SDL_SetWindowOpacity through wp_alpha_modifier_v1; without it the buffer's alpha (WS_EX_LAYERED at creation) or opaque |
| Colour key or region shape at the compositor | Absent (SDL) (`shape-opaque-window`) | Only for windows created with WS_EX_LAYERED; SDL_WINDOW_TRANSPARENT is fixed at creation |
| The mouse passing through transparent parts to what is beneath | Absent (SDL) (`shape-input`) | SDL 3.4.20 sets no Wayland input region: the surface still takes the pointer; minwine drops it as no hit |
| A window region clipping the frame | Absent (protocol) (`region-frame`) | The compositor's decorations are not clipped; the window's own drawing and hit testing are |

**The bridge.** Operation 35 becomes `[hwnd, flags, hrgnClip,
use_style]`; operation 111 (`SHAPE`) carries the layered, region, hit and
filter selectors; `RELATION`'s CHILD_FROM_POINT takes `CWP_HITTEST`; the
platform's Create gains `transparent` and a new `Opacity` command; a
frame gains `shape` (docs/abi.md).

**Out of scope.** Raw input (Task 28), SendInput and mouse_event (post-M9),
DDE, UpdateLayeredWindow. RegisterDeviceNotificationW, which SDL2 imports,
has no M9 owner in the ledger; the nearest task is Task 29 (SDL gamepads
and hotplug).

**Evidence.** Case `m9_shape` (self-checking, nested-wayland and physical
desktop): GetDCEx's flags read back with GetPixel, InvalidateRgn and
ValidateRgn with GetUpdateRgn, SetWindowRgn's messages, ownership,
clipping and WindowFromPoint, layered attributes and their errors, layered
children and the mouse through them, ChangeWindowMessageFilterEx. Unit
tests: `regions_and_layering_clip_and_hit_test` (nt-layer),
`getdcex_keeps_attributes_and_deletes_its_region` (gdi),
`layered_windows_wait_for_their_attributes_and_reach_the_compositor`
(runtime), `shapes_make_premultiplied_argb` (platform). No native run yet.

**Rules out:** making every toplevel transparent; a compositor-side shape
for windows made opaque; filtering messages without integrity levels;
treating a non-region HRGN as the whole window.
