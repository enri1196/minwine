# D1468. gdi32 is typed and holds what other threads change

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** gdi32 is converted as `docs/plans/typed-guest-dlls.md` says, the whole DLL in both widths. The defects that
this found are repaired, and where native runs C50 and C51 (`docs/m11-evidence/typed/`) show another answer than ours,
Windows' is taken but for the list below. It amends D1312 (metafiles), D764 (sections), D849 (`D3DKMT`), D335 (objects)
and D1089 (`SwapBuffers`).

**Types.** Each kind of handle has its own (`HDc`, `HBitmap`, `HEnhMetafile`, …), and a function takes the one it means.
`Owned<H>` deletes an object that a call made, `OwnDc` a DC. `Bits` is the bytes of a metafile with a count of their users.
Procedures are typed `FnPtr`s, and OpenGL's functions `GuestFn`s. The calls to the host go through typed functions of
`bridge.rs`. A body that may leave by an exception runs in guest-common's `keeping`, which gives back what it holds; two
functions written in assembly for that are gone.

**Defects, shown on the old DLL** (cases `m11_gdi32_races` and `m11_gdi32_strict`, both widths):
1. Memory of the program was looked at twice: a DIB's header that another thread changed got a bitmap of another shape than
   its place, polygons and gradients were counted once and drawn with a later count, and a metafile's bytes were checked
   before they were copied.
2. After a bad address that the program catches there stayed bitmaps, blocks of text, DCs, `D3DKMT` handles and recorders:
   35 of 42 checks fail. A metafile lost what was drawn after the fault, and lines of two
   threads that drew on one.
3. `D3DKMT` functions held a lock while they read the program's memory, so one bad address stopped every later call. They
   answer `STATUS_INVALID_PARAMETER` now, as Windows does.
4. A metafile that one thread deleted while another played it was read after it was freed.
5. `DeleteDC` on the DC of an open enhanced metafile left the recorder; that of a Windows metafile was deleted, which
   Windows refuses until `CloseMetaFile`.
6. `DeleteObject` deleted a palette that a DC has. Windows refuses (C50).
7. The frame of a metafile without one was one pixel too large, so that it played too small. It ends at the last pixel
   (C50).

By a check that is not in the repository, because it needs an `opengl32.dll` of its own: `SwapBuffers` hung for ever
after an exception in `wglGetSwapIntervalEXT`, whose lock stayed held.
Suspected, not shown: two threads that made and deleted bitmaps in a file mapping could take each other's view. The place
has a lock now; its check passes on the old DLL too.

**What Windows answers for odd arguments** and gdi32 did not (C51): the frame of a metafile of nothing, that it is not
played or converted; the errors of a text at NULL, of lengths of -1, of `TranslateCharsetInfo` without a place, of
`ColorMatchToTarget`, `StartDoc`, `SetAbortProc` and `ResetDC`; and `SetEnhMetaFileBits` reads the metafile's own length
only. `SetMetaFileBitsEx` does the same, which is inferred.

**What stays different.**
- *Better on purpose.* Two threads can draw on one metafile's DC, where Windows corrupts its heap (C50). What a thread
  changes during a call does not reach the drawing, where Windows draws with it (C50, C51). A record procedure that leaves
  by an exception leaves no `SaveDC` level behind.
- *Metafiles with an odd frame* (C51). An empty or flat frame still shows its one pixel here, and a turned frame counts as
  none. A drawing one pixel high or wide is played up to 17 pixels away from where Windows has it, whose
  rule we do not know. A real frame with nothing in it gives a Windows metafile here and none there.
- *Small ones* (C51). A 4-bit DIB with a cut table of 3 numbers is taken; an escape of 65,536 bytes is refused with 87,
  because a record counts them in 16 bits.

**Locks.** One around the numbers of metafiles and their users, one around the views of sections, one around the open
recorders, one around the open `D3DKMT` handles. None is held while program memory is read or a procedure
of the program runs. A fifth, for `SwapBuffers`, is held while OpenGL is asked for its interval, and is given back when that
leaves by an exception.

**Speed**, old and new in turns, 31 calls in both widths: equal within 1.5%, but `CreateDIBSection` with its delete 7%
faster (11% in 32 bits), `Polygon` 3% faster and `GetEnhMetaFileBits` 10% slower (199 to 218 ns; 400 to 417 in 32 bits).
`PatBlt` of 16 pixels measured 9.5% slower in 64 bits and equal in 32. The code grew from 399,430 to 410,582 bytes in 64
bits and from 454,485 to 485,169 in 32.
