# D731. M9 Task 52: write watches, minwine's choices where the native runs are silent (amends D730)

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Where Task 52's native runs (r1 to r3, and r4, run
47701998149, which passes the `m9_write_watch` case on Windows Server 2025
24H2) do not fix an answer, minwine chooses as below. None of these is
Windows behaviour; each is minwine's choice until a native run shows
otherwise.

1. **Order of the argument checks** of `NtGetWriteWatch` where the runs do
   not order them: `Size` 0, then `Flags`, then reading `*Count`, then a
   kernel-space `Base`, then the process handle, then the range, then the
   output probe. The orders the runs show (`Size` 0 before the range, for
   example) hold.
2. **The kernel-space threshold** of `Base` is Windows' user-space end,
   `0x7FFF_FFFE_FFFF`, not minwine's lower guest end.
3. **The outputs are probed for writing** before the scan, outside the VA
   manager's lock: one 8-byte window per page of the address array, for at
   most min(entries, pages in the range) entries, with no alignment check.
   An array inside the watched region is therefore recorded as written
   before the scan, which gives r3's `gw-array-in-region` lines.
4. **`MEM_RESET_UNDO | MEM_WRITE_WATCH`** is `STATUS_INVALID_PARAMETER`, as
   `MEM_RESET | MEM_WRITE_WATCH` is on Windows (not run natively).
5. **A host that refuses the userfaultfd or `PAGEMAP_SCAN`** answers a
   watched allocation with `STATUS_NOT_SUPPORTED`, minwine's answer for the
   flag before Task 52, and writes a runtime diagnostic naming the refused
   call. No `doctor` check is added: every supported host (Linux 7.3, D216)
   has both, and the diagnostic names the cause (the user's call,
   2026-12-06).
6. **Process handles.** Only the current-process pseudo handle is
   accepted, as for minwine's other virtual-memory calls; a NULL handle is
   `STATUS_INVALID_HANDLE`, the current-thread pseudo handle
   `STATUS_OBJECT_TYPE_MISMATCH` (both as on Windows), and any other handle
   `STATUS_INVALID_HANDLE`. Windows accepts a real handle to the calling
   process with `PROCESS_VM_OPERATION`; that difference is listed in
   `api/status.txt` and `docs/abi.md`.
7. **Memory cost.** A watched reservation is write-protected whole when it
   is reserved (D730), which allocates its page tables then: about 2 MiB per
   GiB reserved (`docs/m9-evidence/task52-host-probe/`).

**Evidence.** `docs/m9-evidence/task52-r4-windows/` (the native pass);
`docs/m9-evidence/task52-slice2/README.md` (costs under minwine: a 64 MiB
scan 7 µs with nothing written and 33 to 37 µs with everything written,
scan and reset 124 µs, the first write after a reset 224 to 230 ns per page).
