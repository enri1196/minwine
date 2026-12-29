# Native run A48 of the typing work

Run 52625631772 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1431: `m11_ntdll_except_probe` and its 32-bit form, and the self-checking test `m11_ntdll_except` as it was then.
What the function tables, `RtlVirtualUnwind`, the backtraces, the vectored handlers and the calls with a thread's context
do when a place is bad, and what happens to an exception while a table of the program cannot be read. Each part is a
process of its own.

- **Function tables (64 bits).** `RtlLookupFunctionEntry` without an entry leaves `ImageBase` as it is.
  `RtlAddFunctionTable` reads the first entry also for a count of 0. `RtlGrowFunctionTable` reads no entry, takes more
  than the maximum, and raises 0xC000000D for fewer than before. `RtlDeleteFunctionTable` takes a growable table too.
- **A table that cannot be read.** The lookup raises 0xC0000005, and then another thread cannot use the list any more. An
  exception in the code of such a table, or of one whose unwind information cannot be read, is followed by one of the
  dispatcher after the other, without an end.
- **After the delete.** Windows reads a table that `RtlDeleteFunctionTable` has taken out (`a lookup raised in round
  27709`), and each `RtlAddFunctionTable` that raises leaves a block of the heap behind. These two parts of the test
  failed, and are in the part `own` since.
- **Unwinding (64 bits).** `RtlVirtualUnwind` reads any memory, another thread's stack too, and raises where it cannot.
- **Backtraces.** A bad place for the addresses gives 0. A count of 0 writes no hash. A bad place for the hash raises.
- **Vectored handlers.** One that an earlier one takes out during an exception is not called. There may be 300. A NULL
  handler gets a handle. Taking out one that runs does not wait for it.
- **The contexts of threads.** `NtGetContextThread`, `NtSetContextThread`, `NtContinue` and `NtRaiseException` answer
  0xC0000005 for a bad place. A bad handle comes first (0xC0000008).
- **`RtlCopyContext`** touches only what the flags select, so a CONTEXT that ends before the other parts will do.
  The length of an extended context is 0x4FF in 64-bit code and 0x2EF in 32-bit code.
- **Registrations (32 bits).** A chain that goes round, one with a bad link and one outside the stack end the process with the
  exception's code.
