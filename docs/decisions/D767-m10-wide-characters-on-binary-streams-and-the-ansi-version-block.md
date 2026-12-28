# D767. M10: wide characters on binary streams, and the ANSI version block

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D768, D1446
- **Superseded by:** —

**Decision.** Native run 48496565596 (`m10_dxvk_imports` on windows-2025,
filed unedited in `docs/m10-evidence/dxvk/run-48496565596/`, read in
`docs/m10-evidence/dxvk/README.md`) showed two places where D764 differed
from Windows. minwine now does what the run showed:

1. On a stream in binary mode, `fputwc`/`putwc`/`getwc`/`fgetwc`/`ungetwc`
   move each `wchar_t` as its two UTF-16LE bytes.
2. `GetFileVersionInfoSizeA` is 2n + 4 for a block of n bytes.
   `VerQueryValueA` answers a `\StringFileInfo` string in the ANSI code
   page, from room after the block.

This amends D764 items 1 and 4, and D181's rule that the ANSI functions
copy the exact-size block.

## 1. Wide characters on a binary stream (amends D764 item 1)

**Observed** (`m10_dxvk_imports-stdout.txt`, the I-wchar line):

- The program opens `_wfopen_s(..., L"w+b")` and writes `fputwc('A')`,
  `putwc('z')` and `fputwc(0x263A)`. The file's first 4 bytes were
  `41 00 7a 00`, and `U+263A` was written successfully.
- `getwc` gave `A`. `ungetwc('Q')` then gave `Q`, then `z`, then `0x263A`.

**Rule.** A stream is binary when its descriptor has no text flag (`b`
in the mode, `_fmode`, or `_setmode(_O_BINARY)`). This is the same flag
`_read`/`_write` use for CR-LF translation.

- `fputwc` writes the character's two bytes, low byte first, with no
  conversion. Any `wchar_t` can be written.
- `getwc` reads two bytes. The end of the file, or a lone last byte,
  is `WEOF`.
- `ungetwc` gives back the whole character, so the next `getwc` returns
  it. The two bytes go into the read buffer just before the read
  position (an empty buffer starts again at its base). If there is room
  for only one byte, the first byte takes the stream's one-byte pushback
  slot. If that slot already holds a byte, or the stream is unbuffered,
  `ungetwc` is `WEOF` (inferred: not observed).

**Unchanged.** A stream in ANSI text mode keeps D764's conversion through
the locale's code page, with one pushed-back byte. That is the documented
MSVC behaviour for ANSI text mode. minwine still has no Unicode text modes
(D105).

## 2. The ANSI version block (amends D764 item 4 and D181)

**Observed** (the I-version lines):

- For the program's own 348-byte version resource, Windows'
  `GetFileVersionInfoSizeA` returned 700, which is 2n + 4.
- On the block from `GetFileVersionInfoA`,
  `VerQueryValueA("\StringFileInfo\040904b0\FileDescription")`
  succeeded with the 17-character ANSI string "m10 DXVK imports".

**Rule.**

- `GetFileVersionInfoSize(Ex)A` returns 2n + 4, where n is the size of the
  block the wide functions copy (its `wLength`; for this program that
  equals `SizeofResource`). It returns 0 when the wide size is 0.
- `GetFileVersionInfo(Ex)A` copies the block. If the buffer holds
  2n + 4 bytes, the room after the block gets:
  - 4 bytes of minwine's own mark, then
  - each `\StringFileInfo` string converted to the ANSI code page (D314),
    NUL-terminated, at its wide value's offset in the block. Each string
    therefore has the wide value's own 2 × `wValueLength` bytes of room.
  - The rest of the room is zero.

  A shorter buffer gets the block as the wide functions copy it, with no
  mark.
- `VerQueryValueA` answers a `\StringFileInfo` string with a pointer to
  its ANSI copy. The length is the bytes the wide value's units convert
  to (17 for the observed string, its NUL counted as in
  `wValueLength`).
  - A block without the mark fails, as D764 did. This covers a block from
    the wide functions or from a short buffer.
  - A string whose conversion does not fit its room fails. Only UTF-8 can
    overflow it.
  - The binary values (`\`, `\VarFileInfo\...`) are unchanged.

**Inferred: not observed.** Not observed:

- what Windows writes in the room besides the converted strings (its
  layout, and any mark);
- what the A functions do with a buffer shorter than 2n + 4;
- what `VerQueryValueA` does for a block that lacks the room. minwine
  reads the 4 mark bytes just past `wLength`.

minwine's mark and layout are its own choices, kept minimal.

**Not changed.** `GetFileVersionInfoSize(Ex)W` and `GetFileVersionInfo(Ex)W`
still give the exact block (D181), because only the A size was observed.
`m10_dxvk_imports` now prints, as an observe line, the W size relative to
the A size and to the resource size, so the next native run settles W.

## Consequences

- The program's I-wchar and I-version lines now check what Windows
  showed. The A size is checked as "2 * resource size + 4", with the
  resource found by `FindResource`/`SizeofResource`.
- `k32_file_version_subset` expects the A sizes to be 2n + 4.
- `VerQueryValueA` answers every query `VerQueryValueW` does, but stays
  `partial`, as `VerQueryValueW` does (D740's inferred rules) and because
  its room layout is inferred. The five wide functions of item 1 and
  their `_o_` twins also stay `partial`, because there are still no
  Unicode text modes.

## Rules out

- **Converting through the code page on a binary stream.** Windows
  writes the raw bytes.
- **Changing the W sizes without evidence.**
- **Copying Windows' room layout by guesswork.** Only its size and the
  string answer were observed.
