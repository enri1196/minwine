# D993. user32's CloseWindow minimizes through ShowWindow

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

user32 exports `CloseWindow`. For a window, it is
`ShowWindow(hWnd, SW_MINIMIZE)`: the same hooks, messages and activation
change, and the window is kept. The call returns TRUE, also for a window
that is already minimized. For a handle that is no window (NULL or
destroyed), it returns FALSE with `ERROR_INVALID_WINDOW_HANDLE`.

## Context

- **Learn's contract.** `CloseWindow` "minimizes (but does not destroy)"
  the window. It returns nonzero on success, or zero with the error in
  `GetLastError`. Learn names neither the error code nor the treatment of
  a child window.
- **Inferred.** The error code and the TRUE for an already minimized window
  are not observed in any native run. minwine sets
  `ERROR_INVALID_WINDOW_HANDLE` because every other user32 call does so for
  a handle that is no window. A child window is minimized as `ShowWindow`
  minimizes it, with no special rule.
- **Why now (observed under minwine, 2026-12-19).** The PS PC SDK packer in
  God of War Ragnarok's `runtime.dll` imports `CloseWindow` and resolves
  it. While the export was missing, the packer's child process (D991)
  called a null pointer at `runtime.dll+0x426190`. A bisection over
  user32's 529 missing exports found that this export alone ends that
  stop. The packer never called the function in those runs: a logging
  export recorded no call. It only needs the export to exist.

## Consequences

- `tests/guest-progs/m11_closewindow.c` checks itself, and so does the
  conformance case `m11_closewindow`, which needs a Wayland display. There
  is no golden, because there is no native run.
- `CloseWindowStation` and the rest of user32's missing exports stay
  missing until a program needs them.
