# Task 52 slice 1: host probe of userfaultfd write-protect and PAGEMAP_SCAN

D729's host questions, answered on this machine by `uffd_wp_probe.c` (source
kept here, binary not committed). `output.txt` is the probe's unedited
output of the recorded run. The answers and the recommendation are in
`../task52-README.md`.

## The run

| item | value |
|---|---|
| date | 2026-12-06 |
| `uname -a` | `Linux cachyos-pc 7.3.6-3-cachyos #1 SMP PREEMPT_DYNAMIC Thu, 26 Nov 2026 16:11:45 +0000 x86_64 GNU/Linux` |
| kernel config | `CONFIG_USERFAULTFD=y`, `CONFIG_HAVE_ARCH_USERFAULTFD_WP=y`, `CONFIG_PTE_MARKER_UFFD_WP=y` (`/proc/config.gz`) |
| `vm.unprivileged_userfaultfd` | `0` |
| `/dev/userfaultfd` | `crw------- root root` |
| `kernel.io_uring_disabled` | `0` |
| THP | `enabled = [always] madvise never`, `defrag = always defer [defer+madvise] madvise never` |
| user | uid 1000, unprivileged, no capabilities |
| compiler | gcc 16.2.1 20261122, linux-api-headers 7.1, liburing 2.15 |
| working directory | `target/task52-host-probe/` on btrfs (the scratch file for the file and `O_DIRECT` reads lives there; `/tmp` is tmpfs) |
| source SHA-256 | `11e7c2d8939f623ddbc4855d78e39281d5681f495acd5adf48856c67c2fc5133  uffd_wp_probe.c` |

Commands:

```sh
mkdir -p target/task52-host-probe && cd target/task52-host-probe
gcc -O2 -Wall -o uffd_wp_probe ../../docs/m9-evidence/task52-host-probe/uffd_wp_probe.c -luring -lpthread
timeout 900 ./uffd_wp_probe > output.txt 2>&1   # exit 0
```

`./uffd_wp_probe quick` skips the 1 GiB cost cases. Earlier runs from `/tmp`
(tmpfs) during development gave the same non-timing lines; they are not kept.

## What it replicates

The backing of guest private memory, read with codegraph from
`crates/sys/src/mm.rs` and `crates/runtime/src/lib.rs` (`LinuxHost`):

- reserve: `mmap(addr, len, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED_NOREPLACE)` (`map_fixed_noreplace`);
- commit: `mprotect(addr, len, prot)` (`protect`);
- reserve and commit at once: the same `mmap` with the protection (`reserve_committed`);
- decommit: `mprotect(PROT_NONE)` then `madvise(MADV_DONTNEED)` (`decommit`);
- release: `munmap` (`unmap`).

Guest private memory is anonymous private memory, so userfaultfd
write-protect applies to it without `UFFD_FEATURE_WP_HUGETLBFS_SHMEM`. The
probe's watched region is: reserve, `UFFDIO_REGISTER` with
`UFFDIO_REGISTER_MODE_WP`, `UFFDIO_WRITEPROTECT` over the reservation (on
`PROT_NONE`), then commit by `mprotect`.

The runtime itself never lets the kernel write guest memory today: the NT
layer reads into host buffers (`nt_layer::files::read_file` takes a `Vec`,
`sys::uring::Op::Read` owns its buffer) and the gateway copies the bytes in
with `sys::guest_copy::GuestAccess::write` (`minwine_guest_copy`, a user-mode
copy in the same process). The kernel-write cases below cover the paths
minwine does not use yet (zero-copy reads) and the program's own system
calls.

## Results, by line prefix of `output.txt`

- `open-*`, `api-*`: `userfaultfd(UFFD_USER_MODE_ONLY | O_CLOEXEC)` succeeds
  unprivileged; `userfaultfd(O_CLOEXEC)` fails with `EPERM` (1);
  `/dev/userfaultfd` fails with `EACCES` (13). `UFFDIO_API` offers
  `0x7ffff`, including `UFFD_FEATURE_WP_ASYNC`, `WP_UNPOPULATED` and
  `WP_HUGETLBFS_SHMEM`; asking for `WP_ASYNC | WP_UNPOPULATED` succeeds; a
  second `UFFDIO_API` on the same fd fails with `EPERM`.
- `basic-*`: on the minwine backing, registering a `PROT_NONE` reservation
  and write-protecting it succeed; a scan then reports nothing until a page
  is written; reads (zero page under a uffd-wp marker) are not reported;
  written pages come back in ascending order, one per 4 KiB page (a write
  across a page boundary reports both pages); a scan does not reset; a
  scan with `PM_SCAN_WP_MATCHING` returns and resets; `max_pages` returns
  the first pages in address order and resets only those. A start address
  that is not page aligned is `EINVAL`; an end that is not is rounded up.
  Unknown scan flags are `EINVAL`.
- Registered but not yet write-protected pages, and pages whose PTE is
  empty with no uffd-wp marker, are reported as written
  (`basic-reserved-before-protect`, `noprotect-*`, `scanprotect-reset-untouched`).
  `UFFDIO_WRITEPROTECT` with `WP_UNPOPULATED`, or a first scan with reset,
  installs the markers.
- `rc-*`: the one-`mmap` `reserve_committed` path behaves the same once
  registered and protected.
- `unregistered-*`, `remap-*`: `PM_SCAN_CHECK_WPASYNC` fails with `EPERM` on
  a range with an unregistered VMA; without it such pages are skipped. A
  range part of which was unmapped is fine (holes are skipped). A new
  mapping in a hole must be registered and protected again.
- `mprotect-*`: a written page stays reported through `PROT_READ`,
  `PROT_NONE` and back; a reset while read-only holds after the page is
  made writable again; protection changes alone report nothing;
  `PROT_EXEC` pages behave the same.
- `decommit-*`, `recommit-*`: minwine's decommit (`MADV_DONTNEED`) drops the
  markers, and a page whose PTE is then empty reports as written whether or
  not anything wrote it (`decommit-recommit-p6-read`). `UFFDIO_WRITEPROTECT`
  on the decommitted range right after the `MADV_DONTNEED`
  (`decommit-reprotect-p12*`) restores exact behaviour: nothing reported
  after the decommit, after the recommit or after a read; a write reported.
  `PAGE_IS_PFNZERO` (`*-nozero`) only hides zero-page mappings, not empty
  PTEs.
- `dontneed-p8`, `madv-free-p9`: `MADV_DONTNEED` alone on a written page
  leaves it reported (empty PTE); `MADV_FREE` leaves it reported.
- `kio-*`: every kernel write is recorded, on the user-mode-only fd, into a
  populated write-protected page, an unpopulated page (marker), and a
  zero-page mapping, with the right data: `read()` from a pipe and from a
  file, `pread`, `O_DIRECT` `pread` (btrfs), io_uring `READ` (inline, with
  `IOSQE_ASYNC` on io-wq, `O_DIRECT`, from a pipe), `process_vm_writev` on
  this process, `pwrite` to `/proc/self/mem`, `recv` on a socketpair,
  `getrandom`. A 100-byte transfer across a page boundary reports both
  pages. In async mode the kernel resolves the write fault itself, so
  `UFFD_USER_MODE_ONLY` does not exclude kernel-mode faults. A full fd
  (kernel faults) was not obtainable unprivileged and was not needed.
- `thp-*`, `nothp-*`: with THP `always`, a region protected before it is
  populated gets no huge pages (0 4 KiB pages in huge pages); a region
  populated with huge pages (2048 pages in THPs) and then protected still
  reports a single 4 KiB page per write: the granularity is 4 KiB in every
  case.
- `threads-*`: one or four writers writing each of 16384 pages once while
  the main thread scans with reset in a loop: no page is ever missed
  (`never=0`); 1 to 4 pages of 16384 are reported by two consecutive
  scans (`more`). A write whose fault races the reset is reported in both
  scans: the store completes only after the re-protection, so the second
  report is a real write after the reset. Lost writes: none.
- `walkend-*`: a single `PAGEMAP_SCAN` that returns more than 512 regions
  (the kernel's bounce buffer) can report a `walk_end` before the end of
  the last region it returned (2622 regions, `walk_end` page 256000, last
  region ending at 262101). A caller that resumes at `walk_end` gets
  duplicates; resume at the larger of `walk_end` and the last region's end.
  With `vec_len` 511 to 513 `walk_end` is consistent.

## Costs (medians of 5, microseconds; 4 KiB pages)

Scan = `PAGEMAP_SCAN` for `PAGE_IS_WRITTEN`; scan+reset adds
`PM_SCAN_WP_MATCHING`. "fresh" pages were never touched (markers);
"populated" pages were written and reset before (present, write-protected).

| region | written | fresh scan | fresh scan+reset | populated scan | populated scan+reset | scan after reset |
|---|---|---|---|---|---|---|
| 1 MiB | 0% | 0.5 | 0.5 | 0.4 | 0.4 | 0.4 |
| 1 MiB | 1% (3 pages) | 0.6 | 0.8 | 0.4 | 0.7 | 0.4 |
| 1 MiB | 100% | 1.0 | 2.4 | 1.0 | 2.3 | 0.4 |
| 64 MiB | 0% | 17.0 | 17.1 | 7.5 | 7.7 | 7.5 |
| 64 MiB | 1% (164) | 18.4 | 23.2 | 8.8 | 12.3 | 7.5 |
| 64 MiB | 100% | 43.3 | 120.9 | 43.1 | 120.9 | 7.6 |
| 1 GiB | 0% | 274.0 | 275.5 | 122.0 | 119.2 | 122.7 |
| 1 GiB | 1% (2622) | 301.2 | 369.5 | 140.7 | 195.1 | 119.5 |
| 1 GiB | 100% | 649.6 | 1948.5 | 639.2 | 1935.6 | 118.3 |

Write-protecting a fresh reservation (`UFFDIO_WRITEPROTECT` with
`WP_UNPOPULATED`, which allocates page tables for the markers): 1 MiB
2.4 µs (+12 KiB `VmPTE`), 64 MiB 37.9 µs (+136 KiB), 1 GiB 631 µs
(+2056 KiB). `UFFDIO_REGISTER` itself: 0.1 to 1.7 µs.

Writes, ns per page over 64 MiB without THP: first touch of an ordinary
page 477; a write to an ordinary present page 9.9; first touch of a watched
page (marker) 674; first write to a watched present page after a reset
(the async write-protect fault) 215; later writes to it 9.6. A watched
region costs ordinary writes nothing until the next reset, then one minor
fault per page (about 0.2 µs) on its first write.
