# D338. M9 Task 24: pixel rules taken from native runs

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `crates/gdi` follows what Windows Server 2025 (build
10.0.26100.33674) printed in probe runs r1 to r3, which agree line for line,
and `gdi::evidence` replays 440 of their pixel lines through the crate:
- *ROPs* are ternary truth tables (bits 16 to 23 of the code; the low word,
  CAPTUREBLT and NOMIRRORBITMAP change nothing) applied bit by bit to raw
  destination-format values: on 32 bpp the top byte takes part (DSTINVERT
  turns 0xAA into 0x55; WHITENESS writes 0xFFFFFFFF), and a source is first
  converted to the destination's format, raw when the formats are equal (a
  32 bpp copy keeps the top byte). PatBlt, and BitBlt without a source DC,
  refuse a ROP that reads the source.
- *Colours:* channels of 5 or 6 bits expand by repeating their top bits and
  truncate on the way back; brushes on monochrome DDBs are dithered with an
  8x8 ordered matrix on `(30R + 59G + 11B) / 100` (white where the value is
  above `4m + 2`); a monochrome DDB takes 1 only for the exact background
  colour; colour tables take the nearest entry (D335 for 256 entries).
- *BitBlt* normalizes a negative extent by moving both rectangles, and
  leaves destination pixels without a source pixel alone. *Stretching* in
  the BLACKONWHITE mode ANDs the source pixels a destination pixel covers:
  shrinking maps source `s` to `(s * dw + (sw - 1) / 2) / sw` (pixels mapped
  past the end are dropped), enlarging takes `(x * sw + sw / 2) / dw`; a
  negative extent covers the pixels before its origin and the origin, and
  on one side only mirrors through that mapping of the reversed source.
  StretchBlt alone has a one-pixel rule: a size one pixel larger or smaller
  repeats or drops only the last source pixel, horizontally always and
  vertically unless the width shrinks by more than one pixel. StretchDIBits
  maps generally.
- *DIB transfers:* source rectangles count rows from the DIB's bottom
  whatever its row order; SetDIBitsToDevice's scans `start..start+lines`
  are counted from the bottom too and answer how many lie inside the DIB;
  StretchDIBits answers the DIB's height (1 for a ROP without a source);
  GetDIBits writes whole rows (padding zero), its DIB lies over the
  bitmap's top rows, and it answers the scans written (1 for none); its
  description of a 32 bpp bitmap is BI_BITFIELDS with the 8-8-8 masks.
- *DIB sections* report a positive height, a 40-byte header, 16 bpp BI_RGB
  as BI_BITFIELDS 5-5-5 and the full table size in biClrUsed.

**Why a decision.** These are behaviours documentation does not state and a
reimplementation could reasonably do otherwise (rounded resampling, colour
ROPs, top-down scans from the top). Wine is not the reference for any of
them.
