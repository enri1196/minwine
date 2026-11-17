# Status

This page tracks where the project stands. The milestone definitions and
exit criteria are in [`plan.md`](plan.md), and each decision is in
[`decisions/`](decisions/README.md).

## Milestones

- **M0 to M8: done.** The runtime runs in one process with guarded direct
  guest memory, typed startup and full-status reporting, with no ring
  transport.
- **M9 in progress.** Tasks 02 and 03 are done; Task 04 (first real window) is
  in progress, waiting on a native Windows run. Windowing, input and audio
  (rest of M9), graphics (M10), and game compatibility (M11) are not started.

## Implemented

- Persistent `C:` and `Z:` prefixes, RWX memory and W+X images (D98).
- The benchmark runner against the installed Wine and GE-Proton (D99, D101,
  D102). Runs are local under `target/bench/`; the `bench-results` branch holds
  the runs published so far.
- Painting and GDI's clear/blit subset (M9 Task 24, D335 to D338): a new
  `gdi32.dll` over the host's object table (`crates/gdi`), user32's
  BeginPaint/EndPaint, update regions, window DCs and FillRect, and real
  pixels on screen: each window's frame is presented by the original-main
  SDL owner through SDL's window framebuffer. Text, fonts, pens and palettes
  are not in the subset.
- DPI, monitors, display modes and window geometry (M9 Task 25, D339 to
  D343): DPI awareness from manifests and setters, the metrics and frames
  Windows reports at every DPI (`crates/display`), monitors as a virtual
  desktop per awareness view, SetWindowPos/ShowWindow/placements with
  Windows' message order, compositor resizes and states taken as geometry
  work, WM_DPICHANGED, compositor fullscreen and per-process emulated
  display modes; a new `shcore.dll`. Activation and focus are Task 26's.
- Cancelling synchronous I/O (D361, D362): a synchronous pipe read,
  `ConnectNamedPipe`, a directory change wait and a file's flush wait on the
  io_uring reactor once they would block, so `CancelSynchronousIo`,
  `NtCancelSynchronousIoFile` and `CancelIoEx` from another thread reach
  them. Regular-file reads and writes stay on the calling thread and are not
  cancellable: moving them to the reactor measured 3 to 25 times slower
  (D360). Natively compared (D363): the fixture's output under minwine is
  the same as Windows', which made a cancelled call write its status block
  and the last close wait for a synchronous call in progress.
- API targets up to M11 are declared (D100). Coverage is in
  [`api-coverage.md`](api-coverage.md) and [`../api/STATUS.md`](../api/STATUS.md).

## Open

- The programs and games for the target set are chosen once minwine can run
  them (D99).
- Share modes, delete-on-close, the delete disposition and the replace check
  of a rename coordinate across minwine processes in one prefix through its
  share catalog (D293, D295, M9 Task 15 step 4); byte-range locks do too
  (D289, step 3). M9 Task 15 is done; its open differences from Windows
  (a directory renamed with a file open inside, a dead process's pending
  delete carried out late, a file left by a full catalog, processes outside
  the prefix) are listed under "Recorded differences" in
  [`m9-implementation-tasks.md`](m9-implementation-tasks.md) (D293, D295).
- The prefix registry storage exists (M9 Task 18, D304): `<prefix>/registry/`
  holds the machine, user and user-classes hives as checkpoints plus
  journals; every process of the prefix commits under a file lock and sees
  others' commits through a shared change sequence; volatile keys last until
  the host reboots; `minwine run` creates the store with its seeds and a
  per-prefix user SID. No program reaches it yet: the key APIs are Task 19.
  Format: [`registry.md`](registry.md).
- Directory change notifications (`ReadDirectoryChangesW`/`ExW`,
  `FindFirst/Next/CloseChangeNotification`, `NtNotifyChangeDirectoryFile(Ex)`)
  run over inotify, read in the background by the reactor (D297, D298, D299,
  M9 Task 16); the extended records of `ReadDirectoryChangesExW` too (D300,
  not yet compared natively). M9 Task 16 is done; its open differences from
  Windows (an inherited directory handle's own watch, the
  first subtree walk under the NT-layer lock, no `MODIFIED` for a
  subdirectory's contents, the reactor-time race inside a new subdirectory,
  no order between two waiting requests, one inotify instance per watching
  handle) are listed under "Recorded differences" in
  [`m9-implementation-tasks.md`](m9-implementation-tasks.md).
