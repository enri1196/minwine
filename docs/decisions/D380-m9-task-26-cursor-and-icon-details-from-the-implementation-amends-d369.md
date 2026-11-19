# D380. M9 Task 26: cursor and icon details from the implementation (amends D369)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D381
- **Superseded by:** —

**Context.** Implementing D369's cursors, icons and caret and comparing
`m9_focus_probe` under minwine with native run r3 (run 44389690549) settled
points D369 left open or read differently. The work is split: this slice
(4a) has the object table, the system images, lifetime, loading from
modules, the current cursor, class and window icons, DrawIconEx and the
caret's state; slice 4b has system bitmaps (LoadBitmap, OBM_*), the
caret's drawing and the native SDL cursor.

**Decision.**
- *A destroyed current cursor* answers FALSE and stays current; it goes
  when SetCursor replaces it, and that SetCursor answers NULL as its
  previous cursor (`cur-destroy-current 0`, then `cur-set-null 0`).
- *LoadImage of a system image* needs LR_SHARED (Windows'
  documentation; `cur-loadimage-unshared zero`, `icon-loadimage-16`) and
  then answers the shared object at its own size, or a new object at
  another size; LoadImage of a bitmap or from a file is
  ERROR_NOT_SUPPORTED until slice 4b; another image type is NULL with no
  error (`icon-loadimage-bad-type 0 12345`).
- *Module resources* load through kernelbase's FindResource: the group
  directory's entry closest to the size asked (default 32 by 32), the
  deepest colour among equals (LookupIconIdFromDirectoryEx's
  documentation), then CreateIconFromResourceEx. An image in Windows 3.x
  format (BITMAPINFOHEADER, palette, image rows, AND mask) is supported at
  1, 4, 8, 24 and 32 bits; a 32-bit image with a clear mask takes its mask
  from alpha; a 1-bit image is monochrome. A PNG image is
  ERROR_NOT_SUPPORTED for now; data too short is NULL with no error
  (`icon-from-resource-short 0 12345`). CreateIconFromResource makes the
  default size (`icon-info-from-resource`: a 16 by 16 image gives 32 by 32).
- *CreateIcon* takes monochrome planes; colour planes are
  ERROR_NOT_SUPPORTED. CreateIconIndirect copies a 1-bit mask and a 32-bit
  colour bitmap; other depths are ERROR_NOT_SUPPORTED for now.
- *The current cursor* is per process; it starts as NULL (r3's runner had
  a cursor set before the probe ran: `cur-get-start other`).
- *MessageBeep* comes with this slice (D374's rule: TRUE with
  ERROR_NOT_SUPPORTED), since DefWindowProc's WM_SETCURSOR calls it for
  HTERROR (`cur-wm-setcursor-error 0 50`).
- *Class values*: a cursor or icon index given a value that is no such
  object keeps the class's value, answers it and sets the error
  (`cur-class-set-garbage 0x10005 1402`).

**Differences kept:** Windows leaves error 6 after some icon calls that
succeed (`icon-from-resource-bad-version 1 6`, `icon-wm-seticon-big 0x0
6`), which minwine does not reproduce; SetClassLongPtr(GCLP_HICON) with a
cursor (`icon-class-set-cursor-as-icon 0x0 1814`) stores it here.

**Amends D369:** SetCursor's previous cursor and the time an own cursor
destroyed while current goes.
