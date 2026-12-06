# Task 52 slice 1: write watches, host and native evidence

D729 left the host mechanism and the Windows behaviour open until this slice.
This file answers each of its open questions from the evidence below, gives
the recommendation, and drafts the text a follow-up D entry needs. It records
no decision.

| evidence | what |
|---|---|
| `task52-host-probe/` | `uffd_wp_probe.c`, its output (`output.txt`) and README: Linux 7.3.6, unprivileged, the guest-private-memory backing replicated |
| `task52-r1-windows/` | native run r1, [47693931395](https://github.com/enri1196/minwine/actions/runs/47693931395), revision `2c56b239` |
| `task52-r2-windows/` | native run r2, [47694833061](https://github.com/enri1196/minwine/actions/runs/47694833061), revision `b2b99311`: r1's families again (identical lines) plus first-touch, pre-faulted kernel writes, region information, misc |
| `task52-r3-windows/` | native run r3, [47695812491](https://github.com/enri1196/minwine/actions/runs/47695812491), revision `51e9b6de`: r2 with the overlapped waits fixed, so `kio2` completes |

All three native runs: `windows-2025`, Windows Server 2025 Datacenter 24H2
`10.0.26100.33828`, workflow `m9-inherit-windows`, fixture
`tests/guest-progs/m9_write_watch_probe.c`. "rN `name`" below means the
line `observe name ...` of run rN's stdout. Lines are the same in every run
that has them unless a run is named.

## D729's open questions

### Host

| question | answer | where |
|---|---|---|
| Can an unprivileged process open a userfaultfd? | Observed: `userfaultfd(UFFD_USER_MODE_ONLY \| O_CLOEXEC)` yes; `userfaultfd(O_CLOEXEC)` `EPERM`; `/dev/userfaultfd` `EACCES` (`crw------- root`). `vm.unprivileged_userfaultfd = 0`. | `output.txt` `open-*` |
| `UFFD_FEATURE_WP_ASYNC` (and `WP_UNPOPULATED`) | Observed: offered (`features=0x7ffff`) and granted on the user-mode-only fd. | `api-*` |
| Does the backing minwine gives guest private memory support write-protect? | Observed: yes. It is anonymous `MAP_PRIVATE` (`crates/sys/src/mm.rs`), registered on the `PROT_NONE` reservation, committed later by `mprotect`; the one-`mmap` `reserve_committed` path works too. 4 KiB granularity even with THP `always` (a THP-backed region splits on the first tracked write). | `basic-*`, `rc-*`, `thp-*` |
| Does a user-mode-only userfaultfd in async mode record a write by the kernel? | Observed: yes, every case: `read()` from a pipe and a file, `pread`, `O_DIRECT` (btrfs), io_uring (inline, `IOSQE_ASYNC`, `O_DIRECT`, pipe), `process_vm_writev`, `/proc/self/mem`, `recv`, `getrandom`, into populated, unpopulated and zero-page targets. In async mode the kernel resolves the fault before the user-mode-only check. | `kio-*` |
| Interactions | Observed: bits survive `mprotect` to read-only, `PROT_NONE` and back; decommit (`MADV_DONTNEED`) drops the uffd-wp markers, after which the empty PTEs report as written, until `UFFDIO_WRITEPROTECT` is applied again (then exact); `munmap` and a new mapping need a new registration; `PM_SCAN_CHECK_WPASYNC` fails with `EPERM` on an unregistered VMA. | `mprotect-*`, `decommit-*`, `remap-*` |
| Threads during scan-and-reset | Observed: no write lost (`never=0`, 5 cases, 16384 pages); 1 to 4 pages reported by two consecutive scans when a write's fault races the reset. Windows does the same: r3 `threads-more 7` of 4096 (r1, r2: 0). | `threads-*`; r3 `threads-*` |
| Cost of a scan and a reset | Observed (table in `task52-host-probe/README.md`): 64 MiB all written, scan 43 µs, scan+reset 121 µs; 1 GiB 1% written, scan 141 to 301 µs, scan+reset 195 to 370 µs; first write after a reset 215 ns per page; ordinary writes unchanged (9.6 ns against 9.9 ns). | `cost`, `write-cost-*` |
| Quirk | Observed: a `PAGEMAP_SCAN` returning more than 512 regions may report `walk_end` before the end of its last region; resuming at `walk_end` duplicates pages. | `walkend-*` |

### Windows

| question | answer | where |
|---|---|---|
| A write by the kernel (`ReadFile` into a watched buffer) | Observed: recorded, on pages written and reset first: synchronous and overlapped `ReadFile`, `FILE_FLAG_NO_BUFFERING` synchronous and overlapped, anonymous pipe, named-pipe completion, `NtQueryVirtualMemory` and `NtQuerySystemInformation` output, `WriteProcessMemory` target, `ReadProcessMemory` destination. Moreover the whole buffer of the request is recorded, not only the bytes transferred (below). Kernel reads (`WriteFile` source, `ReadProcessMemory` source) are not. | r3 `kio2-*`, r2/r3 `touch-writefile-*`; r1 `kio-*` (pages never touched before) |
| Page granularity | Observed: 4096 (`gran=4096`, `page-size 4096`, `allocation-granularity 65536`). | r1 `info`, every `gw-*` |
| `WRITE_WATCH_FLAG_RESET` | Observed: returns and resets the pages returned, only those (a short buffer resets only the first `count` pages); without it nothing is reset. | r1 `short-2*`, `reset`, `big-1m-*` |
| `MEM_WRITE_WATCH` with and without `MEM_COMMIT` | Observed: accepted only with `MEM_RESERVE` (reserve only, any reservation protection, or reserve and commit); `MEM_COMMIT \| MEM_WRITE_WATCH` without `MEM_RESERVE` is `STATUS_INVALID_PARAMETER` (87) everywhere, also on a watched reservation; a plain `MEM_COMMIT` in a watched reservation is watched. Documented: "If you specify this value, you must also specify MEM_RESERVE." | r1 `alloc` |
| On non-private memory | Observed: `STATUS_INVALID_PARAMETER` for a commit with the flag in a mapped view (SEC_COMMIT, SEC_RESERVE) and in the image, and for `NtMapViewOfSection` with it; `GetWriteWatch` on a view or the image: `STATUS_INVALID_PARAMETER_1`. | r1 `view-*`, `image-*`, `nmvs-*` |
| Error answers | Observed: listed in the draft below. | r1 `basic`, `others`; r2 `misc` |
| Decommit and protection changes | Observed: decommit clears a page's bit, and decommitted or reserved pages in the range are allowed and never reported; recommit alone reports nothing; the watch lasts through decommit of the whole region; bits survive protection changes, a reset under read-only holds, a protection change reports nothing. | r1 `decommit`, `protect` |
| Count and order of addresses | Observed: one address per page, page aligned, ascending, whatever the order or number of writes; a write across a boundary reports both pages. | r1 `after-writes`, `big-*` |
| Visible in a query? | Observed: not in `VirtualQuery`; yes in `QueryVirtualMemoryInformation(MemoryRegionInfo)` and `NtQueryVirtualMemory` class 7: region flags `0x401` against `0x1` for plain private memory (bit 10, which Microsoft's `WIN32_MEMORY_REGION_INFORMATION` lists as `Reserved`; phnt's name `MappedWriteWatch` is inferred). | r1 `vq-*`; r2/r3 `qvmi-*`, `region2-*-class7` |

Not asked by D729 but observed and needed: a read that first touches a
committed writable page is reported (below).

## Recommendation

Confirm the mechanism: a userfaultfd per process opened with
`UFFD_USER_MODE_ONLY | O_CLOEXEC`, features `UFFD_FEATURE_WP_ASYNC |
UFFD_FEATURE_WP_UNPOPULATED`, read and reset with `PAGEMAP_SCAN`. The host
probe shows nothing that rules it out: it works unprivileged, on minwine's
backing, records kernel writes, is exact at 4 KiB, loses no concurrent write,
and costs less than Windows on the same sizes (64 MiB all written: scan
43 µs against 127 to 176 µs on the runner; scan+reset 121 µs against 632 to
862 µs; first write after a reset 215 ns per page against 810 to 910 ns).
The fallback (write-protection with SIGSEGV handling) is not needed and
would be worse: a kernel write into a protected page fails with `EFAULT`
instead of faulting, so it could not record the kernel writes Windows
records, and each first write would cost a signal.

What the implementation must add around it, from the evidence:

1. Register and write-protect the whole reservation at `MEM_RESERVE |
   MEM_WRITE_WATCH`, while it is `PROT_NONE`; until it is write-protected
   every page reads as written (host `basic-reserved-before-protect`).
2. Re-apply `UFFDIO_WRITEPROTECT` to the range after every decommit's
   `MADV_DONTNEED`, or decommitted pages report as written (host
   `decommit-recommit-p6-read` against `decommit-reprotect-p12*`).
3. `MEM_RESET` on watched pages clears their bits on Windows (r1
   `after-mem-reset-5`), while minwine's `MEM_RESET` is a no-op today
   (`crates/runtime/src/local.rs`, `allocate`): reset the range (a scan with
   `PM_SCAN_WP_MATCHING`) there.
4. Resume a scan at the larger of `walk_end` and the end of the last region
   returned (host `walkend-*`).
5. A short address buffer maps to `max_pages`, which also limits what
   `PM_SCAN_WP_MATCHING` resets: the Windows rule (host `basic-max2-reset`,
   r1 `short-2-reset`).
6. First touch by a read. Windows reports a page that a read faults in
   while it is committed writable (r1 `gw-after-reads`, r2
   `touch-read-0-3`, `touch-first-read-4-after-reset`,
   `touch-reserved-commit-read-5`, `touch-decommit-recommit-read-0`), not
   one read while read-only or execute-read (r2 `touch-ro-read-0-1`,
   `touch-xr-read-0`), and not a later read of the same page after a reset
   (r2 `touch-reread-0-3-after-reset`). On Linux such a read maps the shared
   zero page under the uffd-wp marker and reports nothing (host
   `basic-after-reads`). `PAGEMAP_SCAN` can find exactly these pages
   (`PAGE_IS_PRESENT | PAGE_IS_PFNZERO` in a write-protected range: read,
   never written). To report them once, as Windows does, the runtime needs a
   per-region record of zero-page pages already reported and reset (cleared
   on decommit). The read-only-then-writable case (r2
   `touch-ro-read-0-1-then-rw`: not reported) cannot be told apart from a
   read while writable without tracking protection at fault time; the D
   entry should either accept that difference or leave first-touch reads
   out and record the difference. Recommended: report them, with the
   read-only corner recorded as a difference.
7. Writes the runtime makes for the guest: minwine's NT layer never lets the
   kernel write guest memory; it copies into it in user mode
   (`GuestAccess::write`), which the watch records exactly where bytes land
   (host `kio-*` covers the kernel paths too). Windows records more: the
   whole buffer of a read request whatever was transferred (r3
   `kio2-sync-read-short-20-23`: 4096 bytes into 16 KiB, four pages;
   `kio2-sync-read-eof-6`, `kio2-ov-read-eof-9`,
   `kio2-nobuf-ov-read-eof-28`: zero bytes, page reported;
   `kio2-npipe-while-pending-14`: the buffer is reported at submission and
   again at completion), and an output buffer of a call that then fails
   (`kio2-nqsi-short-30`, `STATUS_INFO_LENGTH_MISMATCH`). To match, the NT
   layer would mark each page of such a buffer with a write that changes
   nothing and cannot lose a concurrent guest store (an atomic `lock or
   byte [p], 0`) where Windows records it. Not recorded: a zero-length read,
   a read refused for the handle or access (r3 `kio2-read-no-access-29`,
   r1 `kio-read-bad-handle`), the copy-in of a cancelled read
   (`kio2-npipe-cancelled-15`).
8. Not needed: `MADV_NOHUGEPAGE` (host `thp-*`), a full userfaultfd, a fault
   handler.

Out of Task 52's scope, for the D entry to place: Windows accepts
`MEM_RESERVE | MEM_PHYSICAL | MEM_WRITE_WATCH` (r2 `va-physical-ww`;
minwine refuses `MEM_PHYSICAL`); the region-information flag (bit 10) needs
`QueryVirtualMemoryInformation` / information class 7 in minwine.

## Draft for the follow-up D entry (not recorded)

Labels: **observed (run, line)**; **documented (URL)**; **inferred**.
Learn pages: [VirtualAlloc](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualalloc),
[GetWriteWatch](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-getwritewatch),
[ResetWriteWatch](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-resetwritewatch),
[WIN32_MEMORY_REGION_INFORMATION](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/ns-memoryapi-win32_memory_region_information).

**Mechanism.** userfaultfd in write-protect async mode and `PAGEMAP_SCAN`, as
D729 intended, with the additions of the recommendation (items 1 to 6), from
`task52-host-probe/` (Linux 7.3.6).

**Allocation (`NtAllocateVirtualMemory`).**
- `MEM_WRITE_WATCH` requires `MEM_RESERVE`: documented (VirtualAlloc) and
  observed (r1 `va-commit-only-rw`, `va-ww-alone-rw`: `STATUS_INVALID_PARAMETER`).
- Reserve-only watched regions take any reservation protection
  (`PAGE_READWRITE`, `PAGE_NOACCESS`, `PAGE_READONLY`): observed (r1
  `va-reserve-*`). Reserve and commit take every protection a plain private
  commit takes, `PAGE_WRITECOPY` and 0 failing with
  `STATUS_INVALID_PAGE_PROTECTION` as without the flag: observed (r1
  `va-reserve-commit-*`).
- `MEM_COMMIT | MEM_WRITE_WATCH` on an existing reservation, watched or not,
  and on committed pages: `STATUS_INVALID_PARAMETER`: observed (r1
  `va-plain-reserve-commit-ww`, `va-ww-reserve-commit-ww`, `va-ww-recommit-ww`).
- A plain `MEM_COMMIT` inside a watched reservation is watched: observed (r1
  `gw-va-after-ww-reserve-commit`).
- With `MEM_RESET`, `MEM_LARGE_PAGES` or an unknown bit:
  `STATUS_INVALID_PARAMETER`: observed (r1). With `MEM_TOP_DOWN`: accepted
  (r1). With `MEM_RESERVE | MEM_PHYSICAL`: accepted, watched (r2
  `va-physical-ww`, `gw-physical-ww`).
- Mapped views and images: a commit with the flag, and
  `NtMapViewOfSection` with it, `STATUS_INVALID_PARAMETER`: observed (r1
  `va-view-*`, `nva-view-*`, `nmvs-*`, `va-image-commit-ww`).
- `VirtualAlloc2`: placeholder with the flag fails (87); reserve and commit
  with it works: observed (r1 `va2-*`).
- The watch lasts until the region is freed: documented (VirtualAlloc) and
  observed through decommit of the whole region (r1 `after-recommit-all-write-7`).

**What is recorded.**
- User-mode writes, per 4 KiB page: observed (r1 `basic`).
- The first touch of a demand-zero page by a read while it is committed
  writable; not under read-only or execute-read; not a read of a page
  already touched: observed (r1 `gw-after-reads`; r2 `touch-*`). That it is
  the demand-zero fault making the page dirty is inferred.
- Kernel writes into the region, including a read request's whole buffer
  whatever it transferred, a buffer at end of file, a pending read's buffer
  at submission and again at completion, and an output buffer of a call
  failing for its length: observed (r3 `kio2-*`). That it is the system
  service's probe of the buffer for write is inferred; that every NT call
  with an output buffer behaves so is inferred from the three families seen
  (`NtReadFile`, `NtQuerySystemInformation`, `NtQueryVirtualMemory`, and
  `NtGetWriteWatch`'s own array, r2/r3 `gw-array-in-region`).
- Not recorded: reads of touched pages, kernel reads, `VirtualLock` of
  touched pages (touching untouched ones is a first touch), protection
  changes, commit, recommit, a write that faulted on a read-only page, a
  zero-length read, a read refused before transfer, a cancelled read's
  completion: observed (r1, r2, r3 as cited above).
- Decommit and `MEM_RESET` clear a page's bit; `MEM_RESET_UNDO` reports
  nothing: observed (r1 `after-decommit-3`, `after-mem-reset-5`; r2
  `touch-mem-reset-*`).

**`NtGetWriteWatch(Process, Flags, Base, Size, Addresses, Count, Granularity)`.**
- Range: `Base` rounded down and `Base + Size` rounded up to pages; it must
  lie in one watched allocation; reserved and decommitted pages inside are
  allowed and never reported: observed (r1 `base+1`, `base+4095`, `size1`,
  `size4097`, `past-end-1byte`, `decommitted-only`, `reserved-only`).
- Output: the written pages' addresses ascending, at most `*Count`;
  `*Count` set to the number returned; `*Granularity` 4096: observed (r1).
  Documented: "lpdwCount ... On output, the variable receives the number of
  page addresses that are returned".
- `WRITE_WATCH_FLAG_RESET` (1) resets exactly the pages returned: observed
  (r1 `short-2-reset`, `big-1m-all-cap255-reset`). No reset when the call
  fails: observed (r1 `count0-reset`, `null-addrs-reset`).
- Errors, in the order observed: `Size` 0 `STATUS_INVALID_PARAMETER_4`
  (before the range check, r1 `plain-size0`); `Flags` other than 0 and 1
  `STATUS_INVALID_PARAMETER_2`; `*Count` 0 (with or without `Addresses`)
  `STATUS_INVALID_PARAMETER_5`; a kernel-space `Base`
  `STATUS_INVALID_PARAMETER_3`; a range not in one watched allocation
  (plain, freed, NULL, past the end, before the start, across two
  allocations, a view, the image, a huge size) `STATUS_INVALID_PARAMETER_1`;
  NULL `Addresses`, `Count` or `Granularity` `STATUS_ACCESS_VIOLATION`; a
  NULL process handle `STATUS_INVALID_HANDLE`, a thread handle
  `STATUS_OBJECT_TYPE_MISMATCH`, a process handle without
  `PROCESS_VM_OPERATION` `STATUS_ACCESS_DENIED`: observed (r1 `basic`,
  `others`; r2 `misc`). Which check wins between the others is inferred.
- On failure `*Count` and `*Granularity` are not written: observed (r1).
- `ZwGetWriteWatch` is the same export as `NtGetWriteWatch`: observed (r1
  `ntdll-Zw-is-Nt`).

**`NtResetWriteWatch(Process, Base, Size)`.** The same range rule and range
error; `Size` 0 `STATUS_INVALID_PARAMETER_3`; a kernel-space `Base`
`STATUS_INVALID_PARAMETER_2`; NULL `Base` `STATUS_INVALID_PARAMETER_1`; the
same handle answers; a range wholly decommitted or reserved succeeds:
observed (r1 `rw-*`, `nrw-*`; r2 `nrw-*`).

**kernel32/kernelbase.** `GetWriteWatch` and `ResetWriteWatch` return 0 on
success and `(UINT)-1` on failure with the last error from the status (87
for the parameter statuses, 998 for `STATUS_ACCESS_VIOLATION`): observed (r1
`gw-*`, `rw-*`); "nonzero" on failure is documented. Both are exported by
kernel32 and kernelbase; kernel32's export is not kernelbase's address:
observed (r1 `info`). Concurrent writes are not lost by a scan with reset,
and a page may be reported by two consecutive scans: observed (r3
`threads-more 7`). The documented warning about `ResetWriteWatch` after
`GetWriteWatch` (writes in between are lost) follows from the rules above.

**Queries.** `VirtualQuery` shows nothing of the watch (r1 `vq-*`); region
information (`QueryVirtualMemoryInformation`, class 7) sets bit 10 (`0x400`)
of the region flags: observed (r2/r3 `qvmi-*`, `region2-*-class7`); the bit
is `Reserved` in the documented structure; its phnt name is inferred.

**Rules out.** A success stub (D729); reporting a read of a read-only commit
as a write; claiming the "probe for write" mechanism as observed.

## Not run or not verified

- A full (kernel-fault) userfaultfd: not obtainable unprivileged, and not
  needed (async mode records kernel writes on the user-mode-only fd).
- Kernel writes from another process into a watched page (`process_vm_writev`
  from a child, `WriteProcessMemory` from another process): only this
  process's own were run.
- Windows client builds and Windows 10: only Server 2025 build 26100 ran.
- Large pages (`MEM_LARGE_PAGES`) cannot be watched (r1); THP on the host is
  covered, hugetlbfs is not (minwine does not use it).
- The Windows timings come from a 2-processor hosted runner and the Linux
  ones from this desktop; they bound the cost, they are not a benchmark.
- The fixture was smoke-run under Wine before each native run, only to catch
  crashes; nothing from those runs is evidence and none is kept.
