# C50

Run 52386731631 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

What gdi32 answers, asked before gdi32 is typed: `m11_gdi32_probe`, `m11_gdi32_races` and `m11_gdi32_strict`, each in
both widths.

- The probe stops in its last part, `two_threads`, with 0xC0000374 (a corrupted heap): Windows does not bear two threads
  that draw on one metafile's DC.
- A metafile without a frame rectangle has a frame that ends at the last pixel, not one behind it: played, it fills one
  pixel more to the right and below than minwine's does.
- A bad pointer never gives `ERROR_NOACCESS`: the function faults, or answers 0 and leaves the last error.
- After a fault while an enhanced metafile is recorded, the metafile is whole and records what is drawn next.
- `GetObjectType` of a deleted object still gives its type. A font's character set asked as 300 is 44.
- The `D3DKMT` functions answer `STATUS_INVALID_PARAMETER` for NULL and for a bad pointer.
- The checks of races and strict that say FAIL here are minwine's own promises, not Windows' answers.
