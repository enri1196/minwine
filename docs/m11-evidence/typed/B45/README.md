# Native run B45 of the typing work

Run 52954935833 of `m11-three-games-windows.yml`, 2026-12-31, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit. The files are as the run made them, `SHA256SUMS` included. It is for
D1452, the table of `HashData` and `UrlHash`.

`m11_kernelbase_hash_probe` and its 32-bit twin print the same in both widths:

- `H-bytes`: the hash of each byte alone, 16 places of it.
- `H-places`: 600 places of the hash of four bytes. The line of the byte 0 begins with the 256 bytes of the table.
- `H-texts`: 32 places for texts of 0 to 1,000 bytes, and 64 pairs of bytes in both orders.
- `H-over`: the data and the hash in memory that they share, which shows the order of reading and writing.
- `H-urls`: `UrlHashW` and `UrlHashA` of 12 addresses, and `HashData` of their bytes in code page 1252.

What is read from it: place `i` begins as the byte `i`, and for each byte of the data, the last one first, becomes the
table's entry at itself XOR that byte. In `H-bytes` this holds for all 4,096 places, in `H-texts` for all 167 texts, and
not with the first byte first (17 of 167). In `H-over` it holds when the last place is done first and the byte is read again for each
place.
