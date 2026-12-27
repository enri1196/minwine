# Native run B1 of the typing work

Run 52145632100 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit eeb3dd584 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.

It asks what run L1 left open about the small system DLLs of D1440: `m11_small_probe` only observes, this time
with an image that imagehlp takes, and `m11_small_edges` is the self-checking test as corrected after L1. In both
widths some of its checks fail, so they expected something that Windows does not do:

- `S-shared four threads`: Windows itself reads through the handle's file pointer, and gives wrong answers to
  threads that share a handle.
- `S-pointer after a fault` and `200 faults`: 64-bit Windows answers `ERROR_INVALID_PARAMETER` where the test
  expected a fault; 32-bit Windows faults, and leaves something open.
- `S-handle an empty file`: the error is `ERROR_INVALID_PARAMETER`.
- The 32-bit program ends with 1818 (0x71a), an exception that `WTSUnRegisterSessionNotification` raises there in
  every end after the first call.

What follows from it is in D1442.
