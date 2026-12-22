# D1067. The shared tables are walked only as far as they are used

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Every table of the prefix object region (`run/objects`, D272, D537) that is
searched entry by entry has a mark in the region's header: no entry at or past
the mark is in use. A walk of the table stops at the mark. The tables are the
members, objects, waiters, associations, names, windows and posted records.
This is layout version 8 (`MWFAMLY8`, `docs/abi.md`).

- The mark is raised before the entry past it is taken, and lowered past the
  free entries at the table's end by a sweep that reaped a member. Both happen
  under the region's lock. A process that dies between the two steps leaves a
  mark that is too high, which costs time and nothing else.
- `release_removers` reads the waiters' mark without the lock, as it reads the
  waiters. The mark's stores and loads are sequentially consistent, so a call
  that misses a new remover comes before that remover's own look at the port.
- A mark read from a damaged region is cut at the table's size (D537).

A process's leave from the share catalog (D293) stops at its last record. The
process counts its live records under the catalog's lock, and the walk goes
from the newest record back. The count is never too low; if a repair dropped a
record it is too high, and the walk covers the whole table as before. The
catalog's layout does not change.

## Why

A process that ends is not taken out of the region by itself: the next sweep
reaps it, and a start always sweeps. The reap looked at every entry of every
table, 34,000 of them in 3.3 MB of shared memory, for each dead member. One
start with one dead member spent about 0.17 ms there (a trace with time
stamps; most of it page faults); a start after a program that ran 200 child
processes spent 3.5 ms. The leave from the catalog read 65,536 records, 1 MB, at
every exit.

## Numbers

Medians of interleaved runs, release builds, s3 is the build of D1066:

| workload | s3 | this change |
|---|---|---|
| start-up, 100 samples | 1.921 ms (IQR 0.061) | 1.874 ms (IQR 0.047) |
| start-up right after `bench_create_process` (200 children), 40 samples | 5.777 ms (IQR 0.240) | 2.309 ms (IQR 0.162) |
| create-process, 60 samples | 1.704 ms per child (IQR 0.013) | 1.731 (IQR 0.020) |
| create-process again, 40 samples, s3 in a second prefix too | 1.758 and 1.740 | 1.728 |

Create-process does not change: the same build in two prefixes differs by as
much as the two builds do.

## Consequences

A process of an older build that still runs in the prefix makes a new one
refuse to start (`STATUS_DEVICE_NOT_READY`), as with every layout change
(D537). The region is made again once no older process is left.
