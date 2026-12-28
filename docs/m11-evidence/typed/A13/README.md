# Native run A13 of the typing work

Run 52181799007 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 159153c20 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_ntdll_locks` (D1425): waits, sections, barriers, lists and FLS whose memory another thread takes meanwhile.
Windows passes all 12 checks in 64 bits. In 32 bits (under WOW64) it passes 11, and the part `slist-freed` did not
end within its minute; the program did not say where it stood. Run A14 asks again.

`m11_ntdll_locks_probe`, what it showed, the same in both widths but for the misaligned list head:

- `FlsFree` waits for a callback of its index that a thread's end is running. `FlsAlloc`, `FlsGetValue`,
  `FlsSetValue` and the threads that end wait for no callback, that of an `FlsFree` included.
- The index is not given again while `FlsFree`'s callbacks run, and a value can still be set there: it gets its
  own callback (`fls.free-callback calls=2`; `fls.order free 20:gone 21:gone`). `FlsSetValue-freed waits` is not
  about the call: the thread that set the value ends inside its callback, which the probe holds. A second `FlsFree`
  of the index waits; its answer is not in this run.
- At a thread's end a value is still there while its callback runs, and what the callback sets there is dropped.
- 1100 threads can have FLS values.
- `ReleaseSRWLockShared` of a free lock raises 0xC0000264; `ReleaseSRWLockExclusive` raises nothing.
- `InitializeSListHead` of a head that is not aligned raises 0x80000002 in 64 bits only.
- `RtlInitializeCriticalSectionEx` keeps its flags in the spin count, whose default is 2000 with the flag of the
  dynamic spin (0x020007D0); it refuses unknown flags with 0xC00000F1 and a spin count over 24 bits with
  0xC00000F0, and with the static flag (0x04000000) it changes nothing. `RtlSetCriticalSectionSpinCount` answers
  the 24 bits and leaves the flags.
- A thread that leaves a free section gives it the recursion count -1. One that leaves another's frees it.
- `RtlRunOnceComplete` before a begin answers 0xC0000001; wrong flags, or a begin of the other kind, 0xC00000F0.
