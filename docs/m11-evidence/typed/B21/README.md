# Native run B21 of the typing work

Run 52184860305 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 0130b9599 of `typed/b-kernel`. The files are as the run made them, `SHA256SUMS` included.

Asked (`m11_kernel32_damaged_probe`): what do the LZ functions do with a compressed file that ends before its size,
and how many bits of a string's id count (D1443)?

- `LZRead` answers -3, but the program's buffer has a part of the bytes there are, and the next read goes on behind
  that part: 1010 of 2000 bytes, 5046 of 6000. Why it is those numbers is not known.
- `LZCopy` answers -3 too, after it wrote all the bytes there are.
- `LoadStringBaseW`, and `LoadStringW` of kernelbase and user32, take the low 16 bits of the id. Without such a
  string they answer 0 with error 1814 and empty the buffer. (Id 0xFFFFF asks for the last string of a block that the
  probe made one entry too short; Windows reads past its end there.)
- `m11_kernel32_edges`, both widths: all 9 parts asked hold, as in B20. The `FAIL` lines are of the parts that are
  minwine's own.
