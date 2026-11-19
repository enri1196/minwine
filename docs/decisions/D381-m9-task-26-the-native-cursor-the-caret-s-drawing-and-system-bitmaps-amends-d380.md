# D381. M9 Task 26: the native cursor, the caret's drawing and system bitmaps (amends D380)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** D380 left three parts of D369 to slice 4b: system bitmaps,
the caret's drawing and the native cursor. This entry records how they
were built.

**Decision.**
- *The native cursor* follows the logical one whenever SetCursor or
  ShowCursor changes it: while ShowCursor's count is 0 or more and a
  cursor is set, the platform owner makes it SDL's cursor, else hides
  SDL's cursor. A system cursor maps to SDL's system cursor of the
  desktop theme (arrow DEFAULT, I-beam TEXT, wait WAIT, cross CROSSHAIR,
  app-starting PROGRESS, the four sizing cursors their RESIZE shapes,
  size-all MOVE, no NOT_ALLOWED, hand POINTER); IDC_UPARROW, IDC_HELP and
  every own cursor become a colour cursor from the object's pixels, the
  inverting pixels of a monochrome cursor black (D369, D376). SDL cursors
  are made once per object on the owner thread and freed with the object.
- *The caret's drawing*: user32 inverts the caret rectangle (DSTINVERT,
  1 pixel wide for a width of 0) in its window's DC. A caret timer
  (`cursor::CARET_TIMER`, 530 ms) on the caret's window blinks it;
  message retrieval consumes that timer, also for a peek that does not
  remove, and hands user32 a caret record instead, so the program never
  sees it. The host tracks whether the caret is drawn: ShowCaret draws it
  when its count reaches 0, HideCaret, SetCaretPos, DestroyCaret and a
  replacing CreateCaret erase it first, and BeginPaint erases the caret of
  the window it paints. A caret bitmap is drawn as its rectangle.
- *System bitmaps*: LoadBitmap(NULL, OBM_*) gives minwine's own images of
  OBM_CHECK, OBM_CHECKBOXES, OBM_MNARROW, OBM_COMBO, the four scroll
  arrows, OBM_CLOSE and OBM_SIZE, as new 32-bpp device bitmaps; another id
  is ERROR_RESOURCE_DATA_NOT_FOUND. A module's RT_BITMAP (a packed DIB of
  1 to 32 bits, uncompressed) becomes a 32-bpp device bitmap; LoadImage
  of IMAGE_BITMAP is LoadBitmap. Compressed DIBs are ERROR_NOT_SUPPORTED,
  as is LoadImage from a file and a PNG icon image (D380).
- *A child's window text* does not name an SDL window (a child has none,
  D366).

**Amends D380:** the three parts it deferred are as above.
