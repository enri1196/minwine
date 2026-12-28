# Native run A16 of the typing work

Run 52185831819 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit dbe8d5bcd of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.
Run 52185792945 before it was cancelled: the probe did not link.

`m11_ntdll_locks_probe` answers as in run A14. New is `slist.stopped`: one thread pops and pushes an entry and is
stopped again and again, while the main thread pops it, gives its memory back and takes it again.

- 64 bits: all 2000 rounds end.
- 32 bits: the main thread stands in `InterlockedPopEntrySList`, asleep in `ZwWaitForAlertByThreadId`, while the
  stopped thread is in `RtlAcquireSRWLockExclusive`. So the pops of a 32-bit process share a lock on this
  Windows (inferred from the two places), and a program that stops a thread there stands. The test of the freed
  entry (`m11_ntdll_locks`) therefore lets the stopped thread go on when the other one gets no further.
