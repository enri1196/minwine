# D1111. VirtualLock locks, WriteProcessMemory writes code, and what discarded and offered pages hold

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1156
- **Superseded by:** —

**Decision.** `VirtualLock` and `VirtualUnlock` lock the pages on the host (`mlock2`), within
the process's working set minimum. `WriteProcessMemory` writes this process's memory, code
pages included. `DiscardVirtualMemory`, `OfferVirtualMemory`, `ReclaimVirtualMemory` and
`PrefetchVirtualMemory` act on the host's pages. The user agreed the scope on 2026-12-24.

New NT calls: `NtWriteVirtualMemory` (200), `NtLockVirtualMemory` (201),
`NtUnlockVirtualMemory` (202), `NtSetInformationVirtualMemory` (203), and the private
`MinwineAdviseVirtualMemory` (205). `docs/abi.md` has their arguments.

## What a program finds in its pages

| after | minwine | Windows (Learn) |
|---|---|---|
| `DiscardVirtualMemory` | private pages read as zero and their memory goes back to the host; locked pages, write-watched pages and mapped views keep their contents | contents undefined |
| `OfferVirtualMemory` | contents and access stay; the pages lose their lock and are the first the host reclaims (`MADV_COLD`), into swap and not into nothing | must not be accessed; may be discarded |
| `ReclaimVirtualMemory` | the contents of before the offer, always `ERROR_SUCCESS` | `ERROR_SUCCESS` with them, or `ERROR_BUSY` when they were discarded |

Every row is an outcome Windows allows, so a program that follows Learn works. The cost:
offered memory is given back only by swapping.

## Locking

- **Documented:** every page must be committed and not `PAGE_NOACCESS`; one unlock
  undoes any number of locks; unlocking a page that is not locked is
  `ERROR_NOT_LOCKED`; more than the minimum working set less "a small overhead" is refused.
  `SetProcessWorkingSetSize` raises that minimum (D1112).
- **Chosen:** the overhead is 8 pages, so 42 can be locked at the default of 50.
- **Inferred:** `ERROR_NOACCESS` for a page that cannot be locked, checked before the
  limit; a call locks or unlocks all of its range or nothing.
- **The host's limit.** `RLIMIT_MEMLOCK` (8 MiB on most systems) may be lower than what the
  program raised its minimum to. The call then fails with `ERROR_WORKING_SET_QUOTA`.
- Decommitting or freeing locked pages unlocks them.

**Observed** (`docs/m9-evidence/task52-r3-windows`, lines `touch-virtuallock-*`): locking
touched pages of a write watch records nothing, locking untouched ones records them, as a
first touch. `mlock` writes to every writable page it brings in, which the watch would
record. So a watched range is locked with `MLOCK_ONFAULT` and read in with
`MADV_POPULATE_READ`. Untouched pages are then not recorded, the difference D730 has for a
first read.

## Writing

- **Observed** (same run, `kio-wpm*`): a write to a read-only page is `ERROR_NOACCESS`
  with 0 bytes written, and the page's protection stays. A write to a watched page is
  recorded.
- **Documented:** the handle needs `PROCESS_VM_WRITE` and `PROCESS_VM_OPERATION`.
- **Inferred:** pages of `PAGE_EXECUTE` and `PAGE_EXECUTE_READ` are opened for the write and
  given their protection back, by `WriteProcessMemory` itself; `NtWriteVirtualMemory`
  does not open them and is `STATUS_PARTIAL_COPY`. `ERROR_INVALID_ADDRESS` for a page
  with nothing committed. A range with one page that cannot be written writes nothing.
- **Another process** is `ERROR_NOT_SUPPORTED`, the rule of `ReadProcessMemory` and
  `NtReadVirtualMemory` (D771, D988). This keeps `WriteProcessMemory` partial.

## The other calls

- `PrefetchVirtualMemory` starts reading the ranges in (`MADV_WILLNEED`). Learn calls it a
  hint; a range with nothing committed is passed over.
- The `FromApp` and `Numa` mapping functions are the plain ones with their argument checks.
  A NUMA node is checked and has no effect. `UnmapViewOfFileEx` with
  `MEM_PRESERVE_PLACEHOLDER` is `ERROR_NOT_SUPPORTED`: minwine has no placeholders (D838).

The probe `tests/guest-progs/m11_k32_procmem_probe.c` asks what is inferred here.

## What it rules out

A lock that is only recorded, and `ERROR_BUSY` from a reclaim while the pages still hold their
contents.

Cases `m11_k32_memory`, `m9_write_watch`.
