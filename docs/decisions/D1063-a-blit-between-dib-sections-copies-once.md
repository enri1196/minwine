# D1063. A blit between DIB sections copies once

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A SRCCOPY from one DIB section to another whose formats are the same and of
whole bytes per pixel copies guest memory straight to guest memory, without
the buffer of D741 between. D741's guarantee holds: a source that cannot be
read draws nothing. The user approved the work on 2026-12-22. This amends
D741, whose "Ruled out" had rejected a direct copy.

## Why D741 ruled it out, and what changed

D741 gave two reasons: a fault in the middle of the copy leaves a partial
draw, and probing the source's pages first costs about as much as the copy it
saves. The second is not so. For 640x480x4 on the development host, two
copies took 32.7 µs, one 16.5 µs, and reading one byte of each source page
0.43 µs. The first is met by making the probe's answer hold until the copy
ends.

## Rules

`GuestMemory::copy_direct` takes the source's whole range and the runs to
copy. It answers `None`, with nothing written, whenever the result could
differ from reading the whole source and then writing; the caller then does
that, with D741's code. It copies when all of these hold:

- **Nothing written can be read again.** No run's destination overlaps the
  source range, and the source is private anonymous memory. Two views of one
  section, or a view and its file, have the same bytes at two addresses, so a
  source in a view (CreateDIBSection with an `hSection`) never qualifies.
  `sys::mm` keeps a ledger of the guest's views for this, changed under the
  ownership lock like the ledger of mappings.
- **No read can fail after a write.** Under one ownership lease, which keeps
  every mapping, and with guest protection changes held off by a lock that
  `protect` and `decommit` share, each page the source range touches is read
  once. If one faults, nothing was written, and D741's code reports it. The
  range is that of every row the blit takes, also of rows the clip leaves out,
  as D741 reads them.
- **The probe is cheap.** The bytes between the runs are at most 32 KiB per
  run.

A destination that faults stops the copy with the earlier bytes written, as
D741's row writes do. A fault of either operand is recovered at the copy
instruction.

Runs that follow each other in both bitmaps are joined, and copied in pieces
of at most 256 KiB: on this host (a Zen 5 with 96 MiB of L3) one `rep movsb`
of 8 MiB took 208 µs and the same bytes in pieces of 1 MiB or less 102 µs.
Without that rule a 1920x1080 blit became 9 % slower than before.

## What stays on the buffered path

- Overlapping bitmaps, a bitmap drawn onto itself, views, and every blit that
  converts, stretches or combines.
- A source or destination that is a compatible bitmap or a window: one side is
  minwine's own memory, so the copy through the buffer is not the same second
  copy. Not measured here.
- StretchDIBits, SetDIBits and SetDIBitsToDevice.

## Consequences

- While a direct copy runs, a VirtualProtect or decommit on another thread
  waits for it (at most about 0.15 ms for 1920x1080 here).
- Another thread that writes the source during the blit can be seen in the
  result, as it could while D741 read it.
- A page that the kernel itself can no longer supply during the copy (a swap
  or memory error) ends the copy part way, with the call failing. The guest
  cannot cause this.

## Numbers

Builds of the commit before and of this one, run interleaved, medians.

| workload | before | after |
|---|---|---|
| `gdi-bitblt` (640x480x4), 25 runs, µs per blit | 39.3 (IQR 0.7) | 20.2 (IQR 0.3) |
| 16x16, µs | 0.68 | 0.29 |
| 64x64, µs | 2.76 | 0.50 |
| 256x256, µs | 9.00 | 2.64 |
| 512x512 of a 1920 wide bitmap, µs | 34.9 | 26.4 |
| 1920x1080, µs | 256 | 135 |

The rows below the first are four interleaved runs of a scratch program and
are indicative. Wine's figure for `gdi-bitblt`, from an earlier comparison, is
18 µs.

## Tests

- `sys`: `direct_copies` (rows, what is declined, an unreadable page at the
  source's start, middle and end, a destination that faults, two views of one
  section, a run of several pieces), `direct_copies_see_no_protection_change`
  (a thread that takes a source page away and gives it back: each copy is
  whole or not done), the recovery cases, `views_are_not_private_memory`.
- `gdi`: `a_direct_copy_draws_what_the_buffered_one_does`, 4000 blits with
  random sizes, strides, orientations, offsets, clips and formats, a quarter of
  them between bitmaps that share memory, and some with bits that end early,
  each compared with the buffered path.
