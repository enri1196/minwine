# C30

Run 52273141157 of `m11-three-games-windows.yml`, 2026-12-28 (UTC), on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/c-crt` in `source-revision.txt`. The files are as the run made them, `SHA256SUMS`
included. Every program ended with 0.

- `m11_crt_state_probe15` and `m11_wow64_crt_state_probe15`: as in run C29, with the double-byte characters of page 932
  from 0x8100 to 0xFD00. The kanji, the Roman numbers and IBM's kanji are letters; the vendors' other signs are printable
  alone, but for "not" and "because" (0x8780, 0x8781, 0xEEFB, 0xEEFC, 0xFA56, 0xFA57), which are punctuation.
- `m11_crt_repairs` and `m11_wow64_crt_repairs`: every line is ok, those of scans that end early and of the character
  functions' values included.

What follows from it is in the decisions that name this run.
