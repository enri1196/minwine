# D369. M9 Task 26: cursors, icons, images and the caret (amends D344)

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** D380, D432, D441, D1314
- **Superseded by:** —

**Context.** D344 refused every class cursor or icon value but 0 because
minwine had no cursor or icon objects. The task asks for cursor shapes,
custom cursor lifetime, ShowCursor counts and real cursor and icon
objects; D365 adds LoadImageW, CopyImage, CreateIconIndirect,
CreateIconFromResource, GetIconInfo, DrawIconEx, LoadBitmapW and the caret.
Native run r3 of `m9_focus_probe` (run 44389690549) traced the `cur-*`,
`icon-*`, `bitmap-*` and `caret-*` lines.

**Decision: USER objects.** Cursors, icons and menus (D370) are USER
objects in a per-process table in the runtime, with handles
`0x4d55 << 48 | generation << 16 | index + 1` (D234's layout with its own
marker, so no USER handle equals an HWND). A cursor or icon object holds
its kind, hot spot, an AND mask and an optional colour bitmap (copies, as
GDI bitmaps of gdi32's table, D335), a shared flag, and the module and
resource it came from. Truncated handles are not accepted, as for HWNDs
(D344).

**Decision: the rules from r3.**
- *System resources.* LoadCursor(NULL, IDC_*) and LoadIcon(NULL, IDI_*)
  return shared objects, the same handle on every call and from the A and
  W forms (`cur-arrow-again same`); the 14 cursors (32512 to 32516 and
  32642 to 32646, 32648 to 32651) are distinct and the 7 icons (32512 to
  32518) exist. An
  unknown id is ERROR_RESOURCE_NAME_NOT_FOUND (1814) for cursors and
  ERROR_RESOURCE_TYPE_NOT_FOUND (1813) for icons, and a module with no such
  resource ERROR_RESOURCE_DATA_NOT_FOUND (1812). GetIconInfo follows
  `cur-info-*` and `icon-info-*`: the arrow is 32 by 32 with a colour
  bitmap and hot spot (0, 0), the I-beam is monochrome (a 32 by 64 mask)
  with hot spot (8, 9), the application icon 32 by 32 with hot spot
  (16, 16).
- *Images.* minwine draws its own system cursor and icon images, with
  Windows' sizes, kinds and hot spots and its own pixels (D1: nothing is
  copied from Windows, Wine or ReactOS). Module resources (RT_GROUP_CURSOR,
  RT_GROUP_ICON, RT_BITMAP) are read with the closest size to the request
  and the display depth, as LookupIconIdFromDirectoryEx documents;
  CreateIconFromResource(Ex), CreateIconIndirect (copying the bitmaps,
  `icon-info-indirect-after-delete-bitmaps`), CreateCursor, CopyImage
  (with resizing, `icon-info-copy16`) and LoadImageW (LR_SHARED gives the
  shared object) make objects as the lines show.
- *Lifetime.* DestroyCursor and DestroyIcon of a shared object return TRUE
  and leave it alive (`cur-destroy-shared`, `cur-info-arrow-after-destroy`);
  of an own object they free it, and a second destroy is
  ERROR_INVALID_CURSOR_HANDLE (1402), as is any bad handle. Destroying the
  current cursor returns FALSE and keeps it (`cur-destroy-current 0`). An
  own object outlives the window and class that used it
  (`cur-info-class-after-unregister`); objects go with the process.
- *SetCursor* returns the previous cursor; a bad handle is 1402 and keeps
  the current one; NULL removes the cursor. *ShowCursor* keeps a display
  count starting at 0 when a mouse is present: FALSE lowers it, TRUE raises
  it, and the cursor shows while it is 0 or more (`cur-show-*`).
- *Class values* (amends D344). SetClassLongPtr(GCLP_HCURSOR, GCLP_HICON,
  GCLP_HICONSM) now accept cursor and icon objects; a value that is none is
  refused with ERROR_INVALID_CURSOR_HANDLE or ERROR_INVALID_ICON_HANDLE
  (1414) as before (`cur-class-set-garbage`, `icon-class-set-garbage`). A
  class registered without a small icon reports a small icon made from the
  large one (`icon-class-iconsm other`).
- *DefWindowProc's WM_SETCURSOR* sets the class cursor over the client
  (`cur-after-wm-setcursor-client class`), the arrow over the frame, and
  for HTERROR with a button press beeps (MessageBeep, D374) and sets the
  arrow (`cur-wm-setcursor-*`). A window's WM_SETICON and WM_GETICON keep
  per-window big and small icons over the class's (`icon-wm-*`).
- *DrawIconEx* draws through the masks into any DC (D335's blits, D337's
  frame); a cursor draws like an icon (`icon-draw-cursor`).

**Decision: the native cursor.** The platform owner turns the current
cursor into an SDL cursor: a system cursor becomes the matching
`SDL_SystemCursor` (SDL uses the desktop's cursor theme, through the
cursor-shape protocol when the compositor offers it), and so looks like the
user's other applications rather than like Windows; IDC_UPARROW and
IDC_HELP, which SDL lacks, and every own cursor become
`SDL_CreateColorCursor` from the object's masks converted to ARGB (the
"invert screen" pixels of a monochrome cursor have no Wayland equivalent
and become black, the restriction matrix says so). SDL cursors are made on
the main thread, kept per object and freed with it. The cursor shows only
over the process's own surfaces; outside them the other client chooses
(D376). ShowCursor's count below 0 hides it there (`SDL_HideCursor`).

**Decision: the caret.** One caret per input state (D367): CreateCaret
makes it hidden for a window of the calling state (another thread's
window: FALSE, no error), replacing the previous one; ShowCaret and
HideCaret keep a hide count and return TRUE for the caret's window or
NULL, FALSE for another window; SetCaretPos and GetCaretPos move and read
it (GetCaretPos with no caret gives (0, 0) and TRUE); DestroyCaret,
ShowCaret, HideCaret and SetCaretPos with no caret are ERROR_ACCESS_DENIED
(`caret-*-none`). The caret goes with its window. GetCaretBlinkTime is 530
ms. user32 draws it: while visible, the thread's message retrieval inverts
the caret rectangle in the owner window's DC every blink period (a
user32-internal timer the program never sees), and hides it before the
window is painted and when the caret moves or goes.

**Rules out:** copying Windows' or Wine's cursor or icon images; a success
answer for a destroy that did nothing but for shared objects; a native
cursor set outside the platform owner.
