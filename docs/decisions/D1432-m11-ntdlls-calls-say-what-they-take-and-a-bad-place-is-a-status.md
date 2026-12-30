# D1432. M11: ntdll's calls say what they take, and a bad place is a status

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The callers' side of every system call of ntdll.dll takes and gives typed pointers, handles, callbacks and statuses: `stubs`, the raw system calls, the kernel calls that ntdll answers itself (`ntbase`), the system questions, the integer texts, the memory comparisons and debugging. The slots behind the gate stay 64-bit numbers: they are the ABI of `docs/abi.md`, and no number, class or slot changed. It is the last of eight groups of ntdll (D1425 to D1432). It amends D306 and D1127.

**What stays a number.** Outside the nine files of the C runtime, every place in ntdll that still has a raw address ends with its reason (`// raw-address:`, D1407). By the lint's rule 540 places without one are left, 14 made and 526 raw, all in `crtfmt`, `crtnarrow`, `crtnum`, `crtwide`, `crtpath`, `crtsort`, `crtmem`, `crtstr` and `crtctype`, which are a job of their own. Before there were 2,788.

**What was wrong.** Each was shown on the DLL before by `m11_ntdll_calls`, unless it says otherwise:
- *A write into a caller's stack that is gone.* An APC ends a synchronous `NtNotifyChangeKey`. The request stayed armed with the caller's status block. The next change of the key wrote to it after the call had returned, and set the caller's event. `RegNotifyChangeKeyValue` has that block on its stack, so another function's variables were hit.
- *The key answers no more.* After that, the next call on the same key was refused with 0xC000000D until a change came.
- *A handle lost.* An APC that raises, or a status block that goes bad during the wait, left the event of the call open.
- *The place of a found function not cleared.* `LdrGetProcedureAddress` that finds nothing left the caller's place as it was. Windows writes NULL.
- *A value left as it was.* `RtlUnicodeStringToInteger` that refuses a text left the caller's value. Windows writes 0.
- *The instrumentation callback read twice* (by reading only). `NtSetInformationProcess` read it from the program's memory again after the NT layer had taken it, so another thread could install one that was not checked.
- *The heap query of the debug buffer* (by reading only) could give a block back twice, or not at all, when an exception came while it was replaced.

**Rules.**
- A bad place that Windows answers with a status is one here: ntdll writes there through `ntbase::put` (D1301). Where Windows raises, ntdll raises.
- A synchronous notification has a status block and an event of ntdll's own. The caller's block is written by the caller's thread, before the wait and after it. The caller's event and APC routine are not used.
- The NT layer cannot take a request back. One that an APC or an alert ended waits in a list of ntdll's, and the key's next synchronous call goes on with it. When the key is closed, the request completes, and the next call of any key frees it.
- An alert or an APC that is there already comes before a change that is.
- Memory is compared 16 bytes at a time, but no read goes into a page before all that is in the page before it has passed.
- After the table of raw system calls is built, a raw call reads one word and takes no locked instruction.

**Answers as native runs A51 to A56 show them** (`docs/m11-evidence/typed/`), changed here:
- *Integer texts:* `RtlIntegerToChar` fills a field of a negative length with zeros, takes an exact fit and answers a status for a bad place. `RtlCharToInteger` reads only as far as the number goes, and counts bytes from 0x80 on before it as blanks. `RtlUnicodeStringToInteger` refuses odd and empty lengths. `RtlIntegerToUnicodeString` and `RtlInt64ToUnicodeString` need room for the NUL, and leave `Length` when there is none.
- *Bad places:* `NtAllocateLocallyUniqueId`, `NtQueryInstallUILanguage`, `NtQueryDefaultUILanguage`, `NtQueryDefaultLocale` and `NtQuerySystemTime` answer a status.
- *The loader's calls* raise for a bad name, text or place. `LdrLockLoaderLock` writes 0 to both places before it refuses anything, and it and `LdrUnlockLoaderLock` raise with the flag 1.
- *Others:* `RtlQueryPerformanceCounter` answers TRUE and raises for a bad place, `RtlGetSessionProperties` answers 0xC000000D for NULL, and `RtlEncodeRemotePointer` and `RtlDecodeRemotePointer` look at the handle first.
- *`NtAllocateUuids`* writes nothing when one of its places is bad. It wrote those before the bad one.
- *`NtNotifyChangeKey`:* a status block that cannot be written is a status.

**Different from Windows, and left so.** `m11_ntdll_calls own` checks the first four.
- For an empty text `RtlCharToInteger` reads on behind the NUL on Windows. Here it is 0.
- 32-bit `RtlCompareMemory` faults on Windows when a difference comes less than four bytes before the end of memory. Here it finds it.
- `LdrGetDllHandle` with a text without a buffer faults on Windows. Here it finds no DLL.
- A change that is there before a call that an alert ends is lost on Windows (run A54). Here the next call reports it.
- The NT layer holds one armed request for each key handle, and takes the filter and `WatchTree` of each call. On Windows (runs A52 and A53) calls of several threads on one handle wait beside each other, and the first call's filter and tree stay for the later ones. So here a second call beside a waiting one is refused with 0xC000000D, as before; a synchronous call beside an asynchronous one that has completed returns at once; and after a call that watched a second key was left, the next one may return at once. Only a call after one that was left keeps the first filter.
- When a key is closed and a new one gets the same handle, a request that was left and had completed can report one change too many.

**Proof.** Old and new ntdll were given the same 20,000 random calls in each width: integer texts, memory comparisons, events, semaphores, memory, system questions and the loader's calls. In 64 bits 1,541 answers differ and in 32 bits 1,557, all from the functions named above. No process ended. Eighteen wrong uses of the types do not compile.

**Speed.** The least of 10 interleaved runs in each width, in ns:

| what | 64 before | 64 now | 32 before | 32 now |
|---|---|---|---|---|
| a call that a bad handle refuses (`NtClose`) | 117.0 | 115.9 | 265.3 | 266.6 |
| `NtSetEvent` | 175.3 | 174.7 | 326.1 | 327.3 |
| `NtWaitForSingleObject`, no time | 288.6 | 292.3 | 443.3 | 447.8 |
| `NtReadFile`, 4096 bytes | 629.7 | 631.5 | 836.6 | 827.1 |
| `NtAllocateVirtualMemory` and free | 2543.6 | 2549.1 | 3399.9 | 3418.8 |
| `NtQueryVirtualMemory` | 282.3 | 283.2 | 1332.3 | 1353.2 |
| `LdrGetProcedureAddress` | 835.9 | 841.3 | 1163.2 | 1169.7 |
| `RtlCompareMemory`, 16 bytes | 6.6 | 4.4 | 7.5 | 3.7 |
| the same, 8192 | 2619.4 | 343.4 | 3273.1 | 347.0 |
| `RtlCompareMemoryUlong`, 4096 | 626.0 | 180.1 | 329.9 | 285.9 |
| `RtlIsZeroMemory`, 4096 | 2342.1 | 167.1 | 2338.3 | 198.4 |
| `RtlCharToInteger` | 11.2 | 9.3 | 12.4 | 11.0 |
| `RtlUnicodeStringToInteger` | 9.3 | 10.5 | 10.7 | 10.7 |
| `RtlIntegerToUnicodeString` | 11.5 | 11.7 | 27.8 | 27.3 |
| `RtlIntegerToChar` | 12.8 | 13.9 | 31.9 | 34.0 |
| `NtAllocateLocallyUniqueId` | 6.0 | 8.1 | 8.4 | 8.5 |
| a raw `syscall` (`NtClose`, a bad handle) | 1329.1 | 1308.2 | | |

Of the other 30 measures of system calls and loader calls in each width none moved by more than 6 %. In 64 bits 998 of the 1,046 exports have the same machine code as before. Slower are `RtlUnicodeStringToInteger`, `RtlIntegerToChar` and `NtAllocateLocallyUniqueId`, by 1 to 2 ns: their place is written guarded, which gives the status that Windows gives. `rtl`'s `digit`, which the two functions that read numbers use, no longer goes through `char`; its answers are the same for all 65,536 units.

The links of the wait lists got types too. Contended locks with 4 threads and a condition variable with 2 were measured in 14 interleaved runs of 64-bit code. The old and the new DLL spread alike, 1.3 to 15.7 µs for the condition variable, with medians of 6.4 before and 5.9 now. So nothing is claimed for them.

**Tests.** `m11_ntdll_calls`, `m11_ntdll_calls own` and their 32-bit forms. Windows ran the first in both widths (run A56) and passes all 160 checks. The DLL before fails 75 of them. `ntdll_rtl` has a `golden-line` (D1431): Wine writes the length that a number would need.
