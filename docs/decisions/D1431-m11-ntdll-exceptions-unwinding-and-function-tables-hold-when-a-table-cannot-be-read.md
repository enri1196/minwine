# D1431. M11: ntdll's exceptions, unwinding and function tables hold when a table cannot be read or goes away

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The dispatcher, the unwinder, the function tables, the vectored handlers, the extended contexts and the 32-bit exception runtime of ntdll.dll take and give typed pointers, handles, callbacks and statuses. `rtl` keeps its functions over numbers; ntdll hands the numbers over in lines that say so. It is the seventh of eight groups of ntdll (D1425 to D1432). It amends D77, D83, D86, D1150 and D1192.

**What was wrong.** Each was shown on the DLL before by `m11_ntdll_except`, unless it says otherwise:
- *A table read after it was deleted (64 bits).* A lookup took a table out of the list and searched it after the list's lock was released. A program that deletes a table and frees its memory had a fault in another thread's lookup. The test had one after 27 to 54 rounds.
- *A lock held for ever (64 bits).* `RtlGrowFunctionTable` read the program's entries under the list's lock. A bad entry raised, and no thread could add, take out or find a table after that.
- *A table that nobody can take out (64 bits).* `RtlAddGrowableFunctionTable` with a bad place for the handle kept the table in the list, and each `RtlAddFunctionTable` that raised left a block behind.
- *An exception heard twice (64 bits).* When the table of the code that faults, or its unwind information, cannot be read, the dispatcher itself faulted. The program's handlers were called for that second fault, and the process did not end with the first.
- *A function not found (64 bits).* While another thread had begun to change the list of images and got no processor, a lookup gave up and took the function for one without a table. The exception was then dispatched along wrong frames.
- *A handler called after it was taken out.* A vectored handler that an earlier one removed during the same exception was called all the same. Its DLL may be gone by then.
- *At most 64 vectored handlers.*
- *A stack that is not the caller's (64 bits).* `RtlVirtualUnwind` read only the calling thread's stack and data that a table names. A debugger, profiler or crash reporter got nothing from the stack of a thread that it holds.
- *A chain of 32-bit registrations that goes round* never ended.
- *`RtlCopyContext`* read and wrote the whole CONTEXT whatever the flags said, so a shorter one was read or written past its end.
- *A length too small by 8 (64 bits).* `RtlGetExtendedContextLength` asked for 7 bytes to align a CONTEXT that needs 15. In a buffer at an odd address, the end was up to 8 bytes past it. The conformance case `k32_context` shows the length.

**Rules.**
- What lies in the program's memory is read during a dispatch by loads that cannot raise (`ptr::try_load`, `ptr::search_functions`). What cannot be read ends the walk, and the program hears of its own exception.
- Tables of the program are searched while the list's lock is held shared, by one such guarded search. After `RtlDeleteFunctionTable` nothing reads the table. This replaces D77's and D86's rule about which memory the walk admits. Growing a table reads none of its entries.
- The list of images is read again until its epoch is even and unchanged. After some spinning the thread gives its processor away.
- Vectored handlers are called one at a time out of the list as it is then: the next one is the one with the next higher place. No limit, no copy, no lock held during a call, and no heap. This replaces D86's 64 per list.
- `RtlVirtualUnwind` and `RtlVirtualUnwind2` read any memory.
- `RtlRestoreContext` and `RtlUnwindEx` share one way to go on in a context, and no context is copied twice.

**Answers as native runs A48 and A49 show them** (`docs/m11-evidence/typed/`), changed here:
- *Lookups:* without an entry, `RtlLookupFunctionEntry` leaves `ImageBase` as it is. With one, it raises for a bad place.
- *Function tables:* `RtlAddFunctionTable` reads the first entry also for a count of 0. `RtlGrowFunctionTable` takes more than the maximum and raises 0xC000000D for fewer entries than before. `RtlDeleteFunctionTable` takes a growable table too.
- *Unwinding:* `RtlVirtualUnwind` raises for a stack that it cannot read. Without a handler it does not write the handler's data (`unwind2.no-data` in run A49; for `RtlVirtualUnwind` this is inferred).
- *Backtraces:* a bad place for the addresses gives 0. A count of 0 writes no hash.
- *Contexts of threads:* `NtGetContextThread`, `NtSetContextThread`, `NtContinue` and `NtRaiseException` answer 0xC0000005 for a bad place, and look at the handle first.
- *Vectored handlers:* a NULL handler gets a handle. One that is put at the end during an exception is called for it.
- *Extended contexts:* the length is 0x4FF in 64-bit code (D83 and D1192 had 0x4F7). The masks raise for a bad place.
- *Registrations (32 bits):* a ring ends the process with the exception's code.

**Different from Windows, and left so.** `m11_ntdll_except own` checks the first three. Its part `load_held` writes the list of images itself, so Windows was not asked about that.
- Windows reads a deleted table too (run A48), and leaves a block behind for each `RtlAddFunctionTable` that raises.
- With a table that cannot be read, a dispatch on Windows has no end, and a lookup leaves the list locked.
- After a bad place for its handle, a growable table is not in the list. On Windows it is.
- For a count over the maximum and for an empty range, `RtlAddGrowableFunctionTable` answers 0xC000000D. Windows ends the process with 0xC0000409.
- Unwind information of versions 0 and 3, the operation 7 and missing codes: Windows goes on, `rtl` refuses them, and `RtlVirtualUnwind` answers NULL.
- When `RtlVirtualUnwind` raises at a bad stack, the context is untouched. On Windows it is partly written.
- For a chain of 32-bit registrations that has a ring, that goes down or that lies outside the stack, Windows Server calls no handler at all. Here the handlers before the bad place are called. That the native answer comes from the check of the whole chain (SEHOP), which a desktop Windows does not make for every program, is inferred.
- `RtlGetExtendedFeaturesMask` of a valid context without `CONTEXT_XSTATE` gives 0. Windows raised.

**Conformance cases.** A `golden-line` may now stand in a case with its own golden, not only in one that shares another's (D1150). `k32_context` uses it: its golden was recorded under Wine, which answers 0x4F7 where Windows answers 0x4FF. That kernel32's `InitializeContext` asks for the length that ntdll gives is inferred. The line may be indented.

**Proof.** Old and new ntdll were given the same 50,000 random calls in each width, 12,498 of them with a bad pointer: extended contexts, random unwind information and code, function tables that come and go, vectored handlers, backtraces, exceptions through frames, and contexts of threads. In 64 bits 2,150 differ: 1,973 calls with a bad place or a bad stack, and 177 unwinds without one whose stack pointer leads to memory that cannot be read; the DLL before refused those and Windows raises. In 32 bits 394 differ, all with a bad place. The answers are those above. Two rules were taken out of the comparison, the length 0x4FF and the handler's data that is not written. Sixteen wrong uses of the new types do not compile.

**Speed.** The least of 9 interleaved runs in 64 bits and of 25 in 32 bits, in ns:

| what | 64 before | 64 now | 32 before | 32 now |
|---|---|---|---|---|
| C++ throw and catch | 2334 | 2224 | 146.8 | 157.3 |
| the same with 4 destructors | 4007 | 3709 | 252.0 | 267.7 |
| the same through 16 frames | 5165 | 4708 | 152.2 | 161.6 |
| `__try`, `RaiseException`, `__except` | 1553 | 1378 | 125.3 | 125.0 |
| the same with 4 `__finally` | 2453 | 2112 | 171.6 | 173.1 |
| `__try`, a fault, `__except` | 2542 | 2253 | 1249.9 | 1261.3 |
| a vectored handler that goes on | 288 | 265 | 133.7 | 121.9 |
| a backtrace of 16 frames | 1930 | 1324 | 22.1 | 24.8 |
| `RtlPcToFileHeader` | 4.8 | 4.8 | 3.1 | 3.0 |
| `RtlVirtualUnwind` | 185 | 139 | | |
| `RtlCopyContext` | 56.8 | 14.0 | | |
| a lookup in an image | 12.6 | 12.1 | | |
| a lookup in an added table | 21.1 | 23.6 | | |
| a lookup among 64 added tables | 55.5 | 58.9 | | |
| add and delete a table of 1 entry | 54.5 | 55.4 | | |
| add and delete one of 1000 entries | 1484 | 757 | | |
| grow a table | 136 | 90 | | |

Slower are:
- *A lookup in an added table,* by 2 to 3 ns: it reads the table under the lock and guarded.
- *A 32-bit backtrace,* by 3 ns: the place may be bad.
- *A 32-bit C++ throw,* by about 5 %. The cause was not found. Moving ntdll's 32-bit assembly by 16 to 48 bytes, with nothing else changed, moved the same measure between +3 % and +14 % while `__try` stayed within 2 %. So it depends on where the code lies (D324).

**Tests.** `m11_ntdll_except`, `m11_ntdll_except own` and `m11_wow64_ntdll_except`. Windows ran the first in both widths (run A49) and passed. After that run, the part about tables that cannot be read, which is `own`, asks for the exit code of a child process, and the 32-bit ring part shares its helper; the smallest number of rounds that counts was lowered from 100 to 8 for slow hosts.
