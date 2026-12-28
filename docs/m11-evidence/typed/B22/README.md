# Native run B22 of the typing work

Run 52185415658 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 5796f67c8 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.

Asked: does `m11_kernel32_edges` hold with its two new parts, `Z-short` and `S-ids` (D1443)?

- All 11 parts asked hold, in both widths (`R-directory` is one of them). The `FAIL` lines are of the parts that are
  minwine's own.
- Of a compressed file with 4000 of its 12000 bytes, `LZRead` hands over 3028 before it answers -3.
