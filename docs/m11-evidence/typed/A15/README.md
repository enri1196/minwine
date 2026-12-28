# Native run A15 of the typing work

Run 52185122867 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit dd6fc51e3 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_ntdll_locks` (D1425) with the checks of the section flags, the SRW release, run-once and `FlsFree`: all 18
pass in 64 bits. In 32 bits 17 do; `slist-freed` stands in `InterlockedPopEntrySList` in the main thread, while
the thread beside it is stopped. Run A16 asks why.
