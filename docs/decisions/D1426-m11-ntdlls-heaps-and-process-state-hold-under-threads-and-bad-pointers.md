# D1426. M11: ntdll's heaps and process state hold under threads and bad pointers

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** What ntdll.dll keeps for the process (heaps, environment, current directory, process parameters, paths, DLL directories, UI languages) takes and gives typed pointers, handles and statuses. Under the PEB's lock ntdll touches nothing of the program's, uses no heap and makes no NT call: it copies what it needs before, and gives answers after. It is the second of eight groups of ntdll (D1425 to D1432). It amends D48, D56, D908, D1277 and D1416.

**What was wrong.** Each was shown on the DLL before, in both widths unless it says otherwise:
- *The current directory* was read without the lock it is changed under. A full path, or a DLL's load, could be made of half of the old directory and half of the new one.
- *A bad pointer* in a call for the environment, the current directory or the process parameters kept the PEB's lock for ever, once the program had caught the fault. An exception handler that waited for a thread which needs the same state waited for ever.
- *A thread that holds the process heap* and one that asks for a variable could wait for each other.
- *`RtlValidateProcessHeaps`* used a heap that another thread was destroying. A process could have 64 heaps and no more.
- *32 bits:* the call for a relative NT path wrote 16 bytes behind the program's `RTL_RELATIVE_NAME_U`, and a heap above 2 GB could not be used.
- *32 bits, a full address space:* a freed block was kept for its own size only, so a small block could be refused while megabytes were free.
- *Answers* unlike Windows': see below.

**The heap when memory is out.** Only when no more memory is to be had, a free block of a larger class is cut; without one, free blocks side by side become one; and a new segment is asked for at a smaller size. The usual allocation does nothing more than before. A segment that is wholly free is not given back to the system: a thread's cache looks at the segments without the heap's lock (D393), so that needs another design. A request of more than 512 KB therefore still fails when only small blocks are free.

**Answers as native runs A22 and A27 to A30 show them** (`docs/m11-evidence/typed/`):
- *Heaps:* the process heap is a low-fragmentation heap (2), another growable heap once it is set to 2, one of fixed size or without a lock never. `RtlEnumProcessHeaps` ends at the first status that is no success.
- *Environment:* the lengths of a short buffer and of a value with nothing in it; a value with a NUL in it is refused (it damaged the block); a variable that is set again keeps the name it was first written with; an expansion that does not fit leaves the part that does; which flags `RtlCreateEnvironmentEx` takes with a source, and which without.
- *Paths:* `C:` alone is the current directory without a `\` at its end; dots and spaces before a last `.` go with it; a name of spaces is none; a path that is too long is `STATUS_OBJECT_NAME_INVALID`; so is a device in a directory that is not there, but for `RtlGetFullPathName_U`; a short buffer gets an empty text. `RtlGetFullPathName_UEx` answers a status and gives the size at its last argument. D56 had it from Wine and ReactOS that it answers the size.
- *Searches:* an empty part before a `;` is the current directory; `RtlDosSearchPath_U` adds no extension to a name with a `.` anywhere.
- *DLL directories:* `LdrSetDllDirectory` refuses a `;`, `LdrAddDllDirectory` a directory that is not there.

**Different from Windows, and left so.**
- minwine raises less: NULL for a place that Windows does not check, a NULL heap, `RtlUsageHeap`, a second `LdrRemoveDllDirectory` (which ends the process there).
- Paths of more than 260 characters need no manifest (D1277).
- `RtlSetHeapInformation` refuses the classes 3 and 99, which Windows accepts. `LdrSetDefaultDllDirectories` refuses 0x2000.
- `LdrGetDllDirectory` counts no NUL in the size needed, `LdrSetDllDirectory` answers 0 and not 1: kernelbase reads both so.
- After an expansion that does not fit Windows leaves more in the buffer: later values, and no NUL.
- For a short buffer Windows sometimes asks for more bytes than a path needs, if the name was not in its normal form.
- `COM` and `LPT` with a superscript 1, 2 or 3 are devices on Windows, not here yet: nt-layer must take such a name first.
- A relative NT path is always given whole, never against the current directory's handle.

**Inferred.** What a program sees that writes into its environment block itself, without the PEB's lock, while another thread reads it: nothing is promised here.

**Tests.** `m11_ntdll_state`, `m11_wow64_ntdll_state`, `m11_wow64_ntdll_high_heap` and `m11_wow64_ntdll_full_heap`. `m11_ntdll_values_probe` and `m11_ntdll_follow_probe` asked for the rest.
