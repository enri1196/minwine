# D77. The unwinder and function lookup (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D1431
- **Superseded by:** —

Answered by the user.

- **The logic lives in `rtl`**, `no_std` and tested on the host, generic over a small fallible memory trait. ntdll implements the trait through `ptr.rs`, and the tests use a mock. The logic covers:
  - the unwind-code interpreter behind `RtlVirtualUnwind`;
  - the `.pdata` binary search;
  - the scope-table walk of `__C_specific_handler`;
  - the dispatch and unwind loops of `RtlDispatchException` and `RtlUnwindEx`, including nested exceptions and collided unwinds.

  ntdll supplies context capture and restore, and the assembly that calls handlers (`RtlpExecuteHandlerForException` and `...ForUnwind`, each with its own handler for the nested and collided cases).
- **Hostile tables.** Unwind data is guest-controlled, so every bad input becomes an error status, never a panic or an endless loop:
  - codes that overrun their count;
  - unknown opcodes or versions;
  - chained unwind info more than 32 deep;
  - reads that fail;
  - frames outside the TEB stack limits or misaligned;
  - an RSP that does not grow from frame to frame;
  - more than 4096 frames.

  The dispatcher then treats the exception as unhandled, and `RtlVirtualUnwind` returns what Windows returns for a bad table. The unit tests include each of these cases.
- **Finding a function's table.** ntdll exports `KiUserInvertedFunctionTable`, a data export in ntdll's `.data`, laid out as Windows 10's: `CurrentSize`, `MaximumSize` (512, which covers the 256-module limit of D46), `Epoch` and `Overflow`, then sorted entries of function table, image base, image size and table size. The runtime loader updates it under the loader lock on every image map and unmap, keeping `Epoch` odd while it writes. `RtlLookupFunctionEntry` and `RtlPcToFileHeader` read it without a lock and retry when the epoch changed. An exception on one thread therefore never waits for a `DllMain` that holds the loader lock on another.
- **Dynamic tables.** `RtlAddFunctionTable`, `RtlInstallFunctionTableCallback`, the growable tables and their deletes keep a list in ntdll under an SRW lock. Lookup consults it after the inverted table misses, as Windows does.

**Rejected.** Walking the PEB loader lists from ntdll: the runtime writes them under its own lock, so a concurrent load would hand an exception on another thread a torn list. A `Local` lookup call per frame would cost a gate hop for every frame unwound.
