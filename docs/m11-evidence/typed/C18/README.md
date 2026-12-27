# Native run C18 of the typing work

Run 52186387988 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 6a95decf1 of `typed/c-crt`. The files are as the run made them, `SHA256SUMS` included.

`m11_crt_state_probe7` and `m11_wow64_crt_state_probe7` ask ucrtbase and msvcrt about:

- formats that end inside a specification, characters that are no conversion, sizes that do not go together (parts 0
  to 2), in the plain functions, the `_s` ones, with `_TRUNCATE`, and on streams, and which width a letter has
  (part 3);
- the sizes, widths and sets of a scan (parts 4 to 6);
- how a text in a buffer ends for each options word, buffer size and count, with a character that the locale has
  not or a bad format in it (parts 7 and 8), and what stands before such a character (part 9);
- narrow texts in wide output (parts 11 to 15): Windows faults for `%5.2hs` and writes a whole character for `%.1hs`;
- the years that `_mktime64` and its like refuse (part 16).

Every part ended with 0, and so did both programs. What follows from it is in the decisions that name this run.
