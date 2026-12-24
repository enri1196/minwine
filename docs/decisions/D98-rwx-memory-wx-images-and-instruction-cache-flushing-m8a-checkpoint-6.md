# D98. RWX memory, W+X images and instruction-cache flushing (M8a, checkpoint 6)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** D1199
- **Superseded by:** —

Supersedes the W^X parts of D35 (`sys::mm` refusing write+execute), D36
(`Protect` without W+X values), D48 (`HEAP_CREATE_ENABLE_EXECUTE` refused)
and plan M1/M2 (`pe::parse` rejecting W+X sections), as D89 scheduled.

- **Protections.** `PAGE_NOACCESS`, `READONLY`, `READWRITE`, `WRITECOPY`,
  `EXECUTE`, `EXECUTE_READ`, `EXECUTE_READWRITE` and `EXECUTE_WRITECOPY` are
  all representable, and the VA manager, the local NT handlers, the host
  mapping (`PROT_READ|PROT_WRITE|PROT_EXEC`) and the mock host carry them
  unchanged. Rounding, reservation/commit accounting, old-protection output
  and the other failure statuses are unchanged. `PAGE_GUARD`, `PAGE_NOCACHE`
  and `PAGE_WRITECOMBINE` are still refused with
  `STATUS_INVALID_PAGE_PROTECTION`: Windows accepts them, but they are not
  emulated (deferred, as before). A host policy that refuses W+X mappings
  (SELinux `execmem`, PaX) surfaces as a host failure, `STATUS_NO_MEMORY`.
- **Private memory** takes `PAGE_EXECUTE_READWRITE` in
  `NtAllocateVirtualMemory` (reserve and commit) and `NtProtectVirtualMemory`.
  Both write-copy values stay refused there with
  `STATUS_INVALID_PAGE_PROTECTION` (`ERROR_INVALID_PARAMETER` from
  VirtualAlloc/VirtualProtect, as the oracle shows).
- **Image and mapped memory** take both write-copy values. Write-copy is a
  reported protection only: writable image pages are host-mapped read-write
  (read-write-execute for `PAGE_EXECUTE_WRITECOPY`) with no sharing to copy
  from. Windows reports a written write-copy page as `PAGE_READWRITE` /
  `PAGE_EXECUTE_READWRITE` afterwards; minwine keeps reporting the write-copy
  value. Tracking the first write needs per-page write faults and is
  deferred; `k32_rwx` queries image pages only before writing them.
- **Images.** `pe::parse` accepts W+X sections; overflow, overlap, bounds,
  alignment, relocation and import validation are unchanged. A W+X section
  maps `PAGE_EXECUTE_WRITECOPY` (host RWX), as Windows reports it; the image
  allocation protection stays `PAGE_EXECUTE_WRITECOPY`. The runtime's own
  memory (import thunks, PEB, LDR, TLS) keeps its RW-then-RX discipline and
  tests still assert none of it is W+X: allowing RWX does not make anything
  RWX that the program did not ask for. Pages without execute or write
  access keep faulting as under Windows DEP (access violation kind 8 for
  an instruction fetch, 1 for a write); `k32_rwx` checks both.
- **Heaps.** `HEAP_CREATE_ENABLE_EXECUTE` is accepted; such a heap commits
  every segment, growth step and large block `PAGE_EXECUTE_READWRITE`.
  Other heaps, the process heap included, stay `PAGE_READWRITE`.
  `IsBadWritePtr` and `IsBadCodePtr` count `PAGE_EXECUTE_READWRITE`.
- **`NtFlushInstructionCache`** returns `STATUS_SUCCESS` for the current-
  process pseudo handle and `STATUS_INVALID_HANDLE` for any other handle.
  The base and length are not validated, probed or touched: a NULL base
  (whole process), a zero length and any range succeed. On x86-64 there is
  no cache maintenance to do: instruction fetch is coherent with stores, and
  the processor detects stores to code the same thread is about to execute
  (Intel SDM vol. 3, "Handling Self- and Cross-Modifying Code"; AMD APM
  vol. 2, "Self-Modifying Code"). Guest code runs natively on the host CPU,
  so this is the behaviour Windows x64 programs get there. Wine also does
  nothing, but accepts any handle. Like the other `Local` memory calls,
  a real (duplicated) handle to the current process is not accepted yet;
  Windows accepts one with `PROCESS_VM_WRITE`. All of them gain real process
  handles together with M9's process objects. Range edge cases are checked
  only against the oracle, which accepts everything; no Windows host was
  available to check them.
- **Cross-thread contract.** A writer stores the code, may flush, then
  publishes it with any synchronizing operation (an event, a release store);
  the executing thread acquires that publication before jumping to the
  code. That holds for new code and for code the other thread ran earlier
  (`k32_rwx` republishes 200 versions to a worker). Rewriting code another
  thread may be executing *at that moment* needs the program's own protocol,
  as on Windows: suspend the thread (as hooking libraries do), or have the
  executing thread run a serializing instruction after the publication, as
  the SDM recommends. `NtFlushInstructionCache` does not serialize other
  CPUs. `membarrier(MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE)` would, but
  it sends IPIs on every call and gives programs a guarantee they cannot
  rely on under Windows, so it was rejected.

No syscall numbers, classes or structure layouts change.
