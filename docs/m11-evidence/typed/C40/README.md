# C40

Run 52343760193 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included.

All programs ran in both widths, with the same answers in both:

- `m11_shcore_repairs`, the self-checking test of shcore's repairs, passes on Windows.
- `m11_shcore_probe4` asks what was left open: rooms below 0, `FILE_FLAG_*` in the place of attributes,
  `STGM_DELETEONRELEASE` with a file that is made, and keys deleted by an empty name.
- `m11_b_p17_streams` and `m11_b_p17_registry_learn` pass.
- `m11_b_p17_streams_learn` fails 11 lines. `write-only` and `fault-*` are where minwine does better on purpose: Windows
  answers a read from a file that is open for writing with `S_FALSE`, and leaves a stream locked for good after a bad
  address. `shared-empty` was wrong: Windows makes shared memory of 0 bytes. It belongs to shlwapi.

What follows from it is in the decisions that name this run.
