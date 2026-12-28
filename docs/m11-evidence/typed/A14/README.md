# Native run A14 of the typing work

Run 52182584742 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit b10e74603 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_ntdll_locks` (D1425) passes all 12 checks in 64 bits and 11 in 32 bits, as in run A13: `slist-freed` does not
end within its minute, and its guard of 20 seconds for one round does not speak either. Run A15 asks again, with
fewer rounds and a watcher that says which call stands.

`m11_ntdll_locks_probe`, what it showed beyond A13:

- An exclusive release of a free SRW lock raises nothing and leaves the word 0xFFFFFFFF: the lock cannot be taken
  any more. A shared release of an exclusively held lock raises nothing and leaves 0xFFFFFFF1, which only shared
  acquisitions pass. An exclusive release of a shared lock lets go of it.
- `RtlInitializeCriticalSectionAndSpinCount` takes the low 24 bits of the spin count, 0 for the default;
  `InitializeCriticalSectionEx` refuses more than 24 bits with error 87.
- A held section has `LockCount` -2 with `RecursionCount` 1; a deleted one is all zeroes.
- `RtlWaitOnAddress` takes 1, 2, 4 and 8 bytes, misaligned ones too, and refuses other sizes with 0xC000000D.
- Run-once: a complete before a begin, or after the end, answers 0xC0000001; flags that do not fit the state
  0xC00000F0; a context with low bits set 0xC00000F1; `CHECK_ONLY` of a pending one 0xC0000001.
- A callback that always sets its value again is called without end by `FlsFree` (50 times, where the probe
  stops) and once at a thread's end.
- `FlsFree` of an index inside its own callback never comes back, at a thread's end and inside `FlsFree` alike.
