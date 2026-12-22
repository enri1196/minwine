# D741. Target runs use the release engine; GDI blit fast paths and presenting a frame copy

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D821, D1063
- **Superseded by:** —

**Decision.** `cargo xtask targets run --engine minwine` builds and runs the
release engine (`target/release/minwine`) unless `--debug` is given;
`--release` is still accepted and changes nothing, and `--debug` with
`--engine proton` is refused. GDI's blits keep their generic path and gain
fast paths that give the same pixels, the same changed rectangle and the
same errors, each proven equal to the generic path by unit tests on varied
inputs; the platform owner presents a copy of a window's frame taken under
the frame's lock instead of presenting while holding it. The user made
both calls on 2026-12-07: target runs use the optimized engine from now
on, and a performance slice removes the real bottlenecks of Chocolate
Doom's timedemo without changing behaviour.

## Context

M9 Task 46 step 2 (D738) got Chocolate Doom 3.1.1's scripted timedemo
(`tests/targets/chocolate-doom/case.txt`) to pass only with `--release`,
in about 2,440 realtics; GE-Proton 11-7 takes about 244
(`docs/m9-evidence/task45-runs/`). The debug engine did not finish within
the case's 300 s. The program draws through SDL2's software renderer
(`SDL_RENDER_DRIVER=software`): every frame is a 1280x800 BitBlt (SRCCOPY)
from a memory DC holding a 32 bpp DIB section to the window's DC, then the
owner thread presents the window's frame through SDL3. A profile of the
guest's main thread (`docs/m9-evidence/task46-doom-perf/README.md`) put
about 89% of it in `gdi::blit::gather`, `apply`, `format::read_row` and
`write_row`: per-pixel unpacking and packing, a `HashMap` (SipHash) lookup
per pixel for the source row, a brush value and ROP per pixel, one `Vec`
per destination column and row in the plan, and a fresh 4 MB value buffer
per frame.

## The fast paths (`crates/gdi`)

1. **Rows of whole bytes** (8, 16, 24 and 32 bpp) are unpacked and packed a
   pixel's bytes at a time (`format::read_row_into`, `write_row_with`),
   with buffers the caller reuses across rows; 1 and 4 bpp keep the
   per-pixel path. Every byte of a whole-byte span is written, as before.
2. **`gather` converts through a per-call converter**: the same format is
   the raw mask; a source of at most 8 bpp keeps each value's conversion in
   a table, filled as values are met, or whole up front when the gather
   has more pixels than filling costs (a palette destination's nearest
   colour is searched once per index); other formats convert as before.
   The source rows of a stretch are kept in a list indexed by row, not a
   hash map: no hasher, std only, no dependency. The mask of absent pixels
   is made only when a pixel is absent.
3. **A plan whose every destination pixel takes one source pixel** (a
   copy, or a stretch that does not shrink) skips combining (the stretch
   mode changes nothing for one pixel) and makes its values row after row
   without zeroing them first: each column's place in the source row is
   worked out once, a row of ascending neighbouring columns converts as a
   slice, and a row taking the same source row as the one above repeats
   its values.
4. **`apply`** prepares the brush once per call (a constant, the
   monochrome dither, or a pattern's cells encoded once); SRCCOPY from a
   source with no absent pixel writes the gathered row, masked, without
   reading the destination.
5. **Same-format copies** (`blit::gather_rows`, `put_rows`): SRCCOPY
   through a copy plan (`blit::copy_offset`: each pixel takes the source
   pixel at one fixed offset) between formats that are equal and of whole
   bytes, with every pixel's source inside the source bitmap, reads the
   source rows' bytes into a buffer and writes them as they are. Every row
   is read before anything is written, so unreadable bits still draw
   nothing (run r3, noaccess-setdibits and noaccess-stretchdib), and a blit
   within one bitmap still behaves as if the source were copied first (run
   r1, bitblt-overlap-*). The buffer is kept in the object table for the
   next copy, up to 64 MiB. BitBlt/StretchBlt from a memory DC,
   SetDIBitsToDevice and StretchDIBits use it; anything else (another ROP,
   a format change, a source partly outside, a window DC as the source)
   takes the generic path.
6. **Plan axes are stored flat** (`blit::Axis`, `stretch::flat`): one list
   of coordinates, and group ends only when some pixel takes more than
   one, so a copy's or an enlarging stretch's plan is one allocation per
   axis instead of one per pixel column and row.
7. **A copy over a whole owned surface exchanges buffers**: when a same-
   format copy's rows are the whole destination, top-down at its stride,
   and one clip rectangle holds it, every byte would be replaced, so owned
   bits (a window's frame, a bitmap the engine owns) take the rows' buffer
   and hand theirs back for the next copy (`format::Bits::swap_whole`).
   Guest memory is always written row by row.

## Presenting a copy (`crates/platform`)

The owner thread presented a frame while holding its lock, so a BitBlt to
the window waited for SDL's blit and window-surface update. It now copies
the frame (size, dirty rectangle, dirty time, fit, shape, pixels) into a
buffer it keeps, cleans the frame, releases the lock and presents the
copy. What is presented is the frame as it was when the copy was taken,
as before.

## Measured

Chocolate Doom's timedemo, release builds, median of three runs each
(`docs/m9-evidence/task46-doom-perf/README.md`): 2,449 realtics before;
220 after; GE-Proton 11-7 on the same host the same day 245 (Task 45: 242
to 245). The debug engine now ends it in 267. Switching items off one at
a time in a build before item 7 (235): without the frame copy 265, without
item 5 257, without item 6 237, without all three 292. On the guest's main
thread what is left of the host is the one copy out of guest memory
(about 10%); the rest is the program's and SDL's own code.

## Benchmarks

Two common workloads time the blits against Wine and Proton:
`gdi-bitblt` (a 640x480 32 bpp DIB section copied to another by BitBlt)
and `gdi-stretchdib-8bpp` (a 320x200 8 bpp DIB with a colour table
stretched by StretchDIBits onto a 640x400 32 bpp DIB section). Memory DCs
need no display. They may import gdi32, which joins the DLLs D547 allows
the window-message workloads (user32): the `gdi-*` workloads only. Before
this decision an operation took about 27 ms and 23 ms; now about 39 µs
and 92 µs, against Wine's and Proton's 18 µs and 78 µs. `gdi-bitblt`
writes guest memory, which item 7 cannot exchange: its two copies (out of
the source, into the destination) are the difference from Wine's one.

## Ruled out

- **A faster hasher** (a new crate) or an std `HashMap` with another
  hasher: no map is needed on the path at all.
- **One copy from guest memory straight into the destination** (a guest
  DIB section, or a window frame not wholly replaced). It writes while
  still reading the source, so a fault part way would leave a partial
  draw where the generic path draws nothing, and probing the source's
  pages first costs about as much as the copy it saves.
- Anything that changes what a blit draws, clips or answers.
