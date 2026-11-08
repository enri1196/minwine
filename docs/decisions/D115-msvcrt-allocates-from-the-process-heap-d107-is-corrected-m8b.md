# D115. msvcrt allocates from the process heap; D107 is corrected (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Decided with the user on 2026-10-28, and reworded on 2026-10-28 after the Task
07 review. D107 says msvcrt has "its own state (heap, `errno`, ...)". The
decision keeps that state separate, and makes msvcrt allocate from the process
heap.

Basis, and what it does not establish:

- `_get_heap_handle` is documented as returning "the handle to the Win32 heap
  used by the C run-time system" (Microsoft Learn). That documents the CRT in
  general. It does not prove which heap `msvcrt.dll`'s `malloc` uses.
- The UCRT (`ucrtbase.dll`) was probed under the pinned oracle Wine (probe
  `target/m8b/probe/heap.c`, linked against `api-ms-win-crt-*`). Its
  `_get_heap_handle()` equals `GetProcessHeap()`, and its `malloc` blocks
  validate in the process heap. That is the observation behind the choice.
- The probe did not link `msvcrt.dll`. The Task 07 review found that msvcrt's
  own blocks are not process-heap blocks under the same oracle (`HeapSize`
  returns -1). Wine's msvcrt uses a separate small-block heap (its 2014 change),
  so Wine is not evidence for Windows here, and Windows' msvcrt was not observed.

Consequences:

- msvcrt's `malloc`, `free`, `realloc` and `calloc` use the process heap through
  ntdll. Its `errno`, `_iob`, descriptors, argv and environment, exit tables and
  locale state stay in msvcrt's own storage.
- Freeing a block with another CRT's `free` is not a promised operation (D107 and
  Task 07), and no test may rely on the heap a block came from.
- The `__dllonexit` self-check (`msvcrt_selfcheck`, D49) must not depend on
  heap placement. Its premise is not established by D115.
- The msvcrt subset and its exports are in `docs/m8b-msvcrt-subset.md`.
