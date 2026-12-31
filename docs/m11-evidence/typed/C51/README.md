# C51

Run 52994991865 of `m11-three-games-windows.yml`, 2026-12-31 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/guest-dlls` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

What gdi32's typing left inferred: `m11_gdi32_probe`, whose parts `texts` and `late` are new, and `m11_gdi32_races`, each
in both widths. Both widths answer alike.

- A metafile on which nothing was drawn has a frame that ends one pixel before it begins. It is not played (error 13), and
  gives no Windows metafile, without an error.
- A pixel in an empty or flat frame is not played, but its records are shown. A frame that is turned counts as empty.
- `SetEnhMetaFileBits` reads no more than the metafile: a size that reaches over the end of the page does no harm.
- A DIB of 4 bits whose table of numbers has 3 entries up to the page's end is refused with error 87.
- A text at NULL and a length of -1 are error 87. `StartDoc`, `SetAbortProc` and `ResetDC` on a memory DC leave the last
  error; `StartPage`, `EndPage`, `EndDoc` and `AbortDoc` say 6. `ColorMatchToTarget` without colour management is 2018.
- An escape of 65,536 bytes is recorded in a Windows metafile, one of -1 bytes is not.
- The checks of the races that say FAIL here (polygons, the gradient and the two metafiles that change) are minwine's own
  promises, not Windows' answers. Those of the frame, the palette, the deleted DCs and the bitmaps in a mapping are ok.
