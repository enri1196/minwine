# D1156. Memory calls answer as a native run shows: partial writes, offered pages without access, the lock limit (amends D1111)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1260
- **Superseded by:** —

**Decision.** `VirtualLock`, `WriteProcessMemory`, `DiscardVirtualMemory`,
`OfferVirtualMemory`, `ReclaimVirtualMemory`, `PrefetchVirtualMemory` and the
`FromApp` mapping functions answer as Windows Server 2025 did in run
51620172278 (`docs/m11-evidence/three-games/run-51620172278`,
`m11_k32_procmem_probe`). D1111 had inferred these answers; the user asked for
the native run.

## What the run shows

| call | D1111 | the run, and now minwine |
|---|---|---|
| most pages one lock takes | minimum working set less 8 | less 6 (44 of 50, 94 of 100) |
| write that starts in a read-only, inaccessible, free or NULL page | 998 or 487, count 0 | 998, the count left as it was |
| write that runs into a page it cannot write | nothing written, 998 | what comes before that page is written and counted, 299 (`STATUS_PARTIAL_COPY`) |
| write that starts in a code page | opened for the write | the same |
| write that runs from a data page into a code page | opened | not opened: partial, as above |
| discard | last error left alone | success, with 158 (`ERROR_NOT_LOCKED`) as the last error unless the pages were locked |
| discard of locked pages | contents kept | they read as zero |
| offered page | contents and access stay | `PAGE_NOACCESS`: a read is 299, a lock 998, a second offer and a discard 87 |
| offer or reclaim of a read-only page, reclaim of a page not offered | success | 87 |
| discard or offer of a reserved page | 487 | 87 |
| prefetch with a flag; with a size of 0 | 87; success | success; 87 |
| `UnmapViewOfFileEx` with `MEM_PRESERVE_PLACEHOLDER` on a plain view | 50 | 487 |
| `CreateFileMappingFromApp` with an executable protection | 87 | success |
| `MapViewOfFileFromApp` with execution, of a section without | 87 | 5 |

## What stays inferred

- A write opens the run of pages that have the first page's protection.
- A lock, a prefetch or a write checks its arguments in the order D1111 gives.
- An offer ends when a page gets another protection or is freed.
- The view stays after a refused `UnmapViewOfFileEx`.
- A reclaim never answers `ERROR_BUSY`: the host keeps the contents (D1111).

## What still differs

`PAGE_GUARD` is not emulated (D36, D42, D98). Windows consumes the guard:
`VirtualLock` of such a page fails with 0x80000001, and a write that starts in
one with 299 and a count of 0; both leave the page `PAGE_READWRITE`. In minwine
the protection cannot be set, so the page keeps the one it had.

## What it rules out

Writing all or nothing, which a program that reads the count would take for a
failure at the first byte, and offered pages that a program can go on using
without noticing that Windows would stop it.

Cases `m11_k32_memory` and `m11_wow64_k32_memory`.
