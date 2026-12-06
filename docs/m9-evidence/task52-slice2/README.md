# Task 52 slice 2: the cost of write watches under minwine

What a watched region costs a program under minwine once D730's mechanism
is in place, against the host probe of slice 1 (`../task52-host-probe/`,
the raw `PAGEMAP_SCAN` and userfaultfd calls) and native run r3
(`../task52-r3-windows/`, the same sizes on the Windows runner). The
numbers bound the cost; they are not a benchmark (no `cargo xtask bench`
workload yet). Correction (2026-12-06): the reason first given here, that
Wine has no write watches to compare, is wrong. Wine has had write watches
for a long time (write-protection and SIGSEGV), and since Wine 10.7 (2025)
it uses userfaultfd for them when the kernel has it (Linux 6.7), so a
comparison against Wine is possible; it belongs with Task 49's benchmarks.

## The run

| item | value |
|---|---|
| date | 2026-12-06 |
| host | `Linux cachyos-pc 7.3.6-3-cachyos` x86_64, AMD Ryzen 7 9800X3D (16 threads), THP `[always]` |
| revision | `935926ef` plus the slice-2 working tree (not committed when measured) |
| minwine | `cargo build --release -p cli`; guest DLLs from `cargo xtask guest-dlls` (dev profile) |
| program | `tests/guest-progs/m9_write_watch_cost.c` (SHA-256 `0857fc75a32f1a3412ffdc1077c1aa7f37aeac002e15a069bdfe847de8248166`), built by `cargo xtask guest-progs` |

Command, three times, each in a fresh process:

```sh
target/release/minwine run --prefix /tmp/wwprefix --system32 target/guest/system32 m9_write_watch_cost.exe
```

Each figure is the median of 9 reps inside one run; the three runs' medians
are given. The region is 64 MiB (16384 pages) `MEM_RESERVE | MEM_COMMIT |
MEM_WRITE_WATCH`, every page written once and reset before the scans, so
the scans walk present, write-protected pages (the host probe's
"populated" column). "1%" is every 100th page (164 pages).

## GetWriteWatch over 64 MiB (microseconds, the whole call through the gate)

| written | without reset | with `WRITE_WATCH_FLAG_RESET` | host probe, scan / scan+reset (populated) | Windows r3, without / with reset |
|---|---|---|---|---|
| 0% | 7, 7, 7 | 7, 7, 7 | 7.5 / 7.7 | 129 (`big-64m-none`) / — |
| 1% (164 pages) | 7, 7, 8 | 12, 12, 12 | 8.8 / 12.3 | 130 (`big-64m-every100`) / — |
| 100% (16384 pages) | 34, 37, 33 | 124, 125, 124 | 43.1 / 120.9 | 176 (`big-64m-all`) / 862 (`big-64m-all-reset`) |

The call costs what the scan costs: the gate, the argument checks, the
probe of the outputs and the copy of 16384 addresses add nothing visible
at these sizes. Windows' numbers come from a 2-processor hosted runner and
are single samples.

## Writes (nanoseconds per page, 64 MiB written page by page)

| write | minwine | host probe | Windows r3 |
|---|---|---|---|
| first write to a fresh watched page | 643, 667, 636 | 674 | 1933 (`big-64m-ww-first-write-all-us` 31673 µs / 16384) |
| first write after a reset (the async write-protect fault) | 224, 230, 224 | 215 | 909 (`big-64m-ww-rewrite-all-after-reset-us` 14899 µs) |
| a later write to the same page | 9, 9, 9 | 9.6 | 18 (`big-64m-ww-rewrite-all-no-reset-us` 289 µs) |
| first write to a plain (unwatched) region | 100, 124, 116 | 477 (without THP) | 466 (`big-64m-plain-first-write-all-us` 7640 µs) |

A watched region costs ordinary writes nothing until its next reset; then
one minor fault per page (about 0.2 µs) on its first write. A fresh watched
page's first write costs about 0.5 µs more than a plain one's here: the
plain region is backed by transparent huge pages (THP `always`), the
watched one by 4 KiB pages, since it is write-protected before it is
populated (host probe `thp-*`).

## Raw output

Run 1 (runs 2 and 3 differ only in the figures above):

```
cost scan-0 median=7 min=7
cost pages-0 0
cost scan-0-reset median=7 min=7
cost scan-1 median=7 min=7
cost pages-1 164
cost scan-1-reset median=12 min=12
cost scan-100 median=34 min=33
cost pages-100 16384
cost scan-100-reset median=124 min=122
cost first-write-fresh-ns-per-page median=643 min=632
cost first-write-after-reset-ns-per-page median=224 min=220
cost later-write-ns-per-page median=9 min=8
cost plain-first-write-ns-per-page median=100 min=76
cost done
```
