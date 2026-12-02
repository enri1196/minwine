# D653. M9 Task 40 slice 4: console output: code-page conversion, processed and VT output, and a shadow screen buffer

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D658, D662
- **Superseded by:** —

**Decision.** Slice 4 gives the console its output side. It applies r1's
`write` and `cp` families and the `-screen-` lines of every family
(`docs/m9-evidence/task40-console-r1-windows/`). minwine keeps a shadow of
the active screen buffer: what conhost holds and renders to a
pseudoconsole's terminal. The cursor, the screen-buffer reads and writes
and the fills all work on it, and its changes are rendered to the TTY. D57's
"screen-buffer operations unsupported" ends for the operations listed in
item 4. Fonts, palette changes, display modes, selection, history and
aliases stay as D57 classifies them. Recorded before slice 4's code.

**1. From the caller's units to the terminal.**
- **`WriteConsoleW`** takes UTF-16 and reports characters.
- **`WriteConsoleA`, and `WriteFile` on an output handle**, convert through
  the output code page and report bytes (`cp-wca-*`, `-wf-*` n=2 for
  `C3 A9`).
- **Code-page conversion.**
  - Under 65001 an incomplete UTF-8 sequence at the end of a write is kept
    per screen buffer and joined with the next write (`wca-split`,
    `wf-split` "é"). Under a DBCS code page the same holds for a lead byte.
  - An invalid sequence is U+FFFD (`wca-82-65001`). Under 437, `C3 A9` is
    "├⌐" and `82` is "é".
- **Counts.**
  - Writing 0 characters succeeds with a count of 0 (`write-zero`).
  - A NULL count pointer is accepted (`null-count`).
  - An input handle fails with 6 (`input-handle`).
  - 64 KiB writes complete whole (`big-a` 65536, `big-w` 32768, `big-file`
    65536).
- **To the terminal.** The terminal gets UTF-8. A write reaches the TTY
  before the call returns.

**2. Processing (r1 `write-screen-*`).**
- **With `ENABLE_PROCESSED_OUTPUT`:**
  - `\n` moves to the next line and to column 0. With
    `DISABLE_NEWLINE_AUTO_RETURN` (`0x8`) it moves down only, keeping the
    column (`lf-0xb-next` six spaces, then "b").
  - `\t` moves to the next multiple of 8 (`tab` cursor 8).
  - `\b` moves left one column without erasing (`bs` cursor 4, "12345"
    kept).
  - `\r` moves to column 0.
  - `\a` rings: BEL goes to the terminal and the cursor stays (`bel` cursor
    5).
- **`ENABLE_WRAP_AT_EOL_OUTPUT` (`0x2`).** On, text past the last column
  continues on the next line (`wrap-0x3` 80 + "wwwww", cursor 5). Off, it
  overwrites the last column and the cursor stays there (`wrap-0x5` cursor
  79; `wrap-0x1` no next line). minwine sends `DECAWM` (`ESC [ ? 7 h`/`l`)
  when the mode changes.
- **`ENABLE_VIRTUAL_TERMINAL_PROCESSING` (`0x4`).**
  - On, VT sequences act on the screen: `ESC[1m` makes the next cell's
    attribute `0xF` (`vt-on-attr 0x7 0xf 0x7`, cursor 3).
  - Off, `ESC` is shown as "←" (U+2190) and the rest as text
    (`vt-off` "A←[1mB←[0mC", cursor 11). minwine writes U+2190 in its
    place.
- **Without processed output**, control characters are shown as glyphs.
  r1 did not observe this: "to check (probe r2, write-unprocessed)". Until
  then minwine shows them as CP437's glyphs, as conhost's raster font
  does.
- **The TTY's output flags.** When minwine takes the TTY's output side, it
  clears `OPOST` and writes every movement itself. It takes it at the first
  output `SetConsoleMode`, or at the first input use (D652 item 1). Until
  then the terminal's own `ONLCR` does `\n`'s carriage return, which looks
  the same unless `DISABLE_NEWLINE_AUTO_RETURN` is set, and setting that
  takes the output side.

**3. The shadow screen buffer and the cursor.**
- **Contents.** The active screen buffer is a grid of cells (character,
  attribute) the size of the buffer (D651 item 7), with a cursor position
  and visibility, and the current attribute (`0x7` at start).
- **What updates it:** minwine's own output, through item 2's processing,
  and these VT sequences when VT processing is on:
  - `CUP`/`HVP`, `CUU`, `CUD`, `CUF`, `CUB`, `CHA`, `VPA`;
  - `ED` and `EL`;
  - `SGR` mapped to the 16-colour attribute (bold or bright is
    `FOREGROUND_INTENSITY`);
  - `DECAWM`, `DECTCEM`, `DECSC`/`DECRC`;
  - `IL`/`DL`, and scrolling at the bottom margin.

  Other sequences pass to the terminal and leave the shadow as it was: a
  recorded limit.
- **Where it starts.**
  - A console created by minwine's `CreatePseudoConsole` starts as conhost
    starts one with flags 0: minwine sends `ESC [ 2 J ESC [ m ESC [ H`, and
    the shadow is blank with the cursor at 0,0.
  - With `PSEUDOCONSOLE_INHERIT_CURSOR`, minwine asks for the cursor
    (`ESC [ 6 n`), as conhost does.
  - A console on the user's TTY is not cleared. The first call that needs
    the cursor asks the terminal for it (`ESC [ 6 n`, 200 ms bound; the
    reply is consumed by the D652 parser). Without a reply the cursor is
    column 0 of the last row.
  - Cells minwine did not write are blank in the shadow: a recorded
    difference from a terminal holding older text.
- **`GetConsoleScreenBufferInfo(Ex)`** reports the shadow's cursor and
  attribute. **`SetConsoleCursorPosition`** moves it and sends `CUP`.
  **`SetConsoleCursorInfo`** sends `DECTCEM`.

**4. Screen-buffer calls on the shadow, rendered to the TTY.**
- **The calls:**
  - `ReadConsoleOutputCharacterW`/`A` and `ReadConsoleOutputAttribute`;
  - `ReadConsoleOutputW`/`A`;
  - `WriteConsoleOutputCharacterW`/`A` and `WriteConsoleOutputAttribute`;
  - `WriteConsoleOutputW`/`A`;
  - `FillConsoleOutputCharacterW`/`A` and `FillConsoleOutputAttribute`;
  - `ScrollConsoleScreenBufferW`/`A`;
  - `SetConsoleTextAttribute`.
- **Semantics.** They change cells without moving the cursor, as
  documented. Their argument rules (clipping to the buffer, counts written,
  `ERROR_INVALID_PARAMETER` cases) follow Microsoft's console reference.
  Where r1 is silent: "to check (probe r2, screen)".
- **Rendering.** A change is sent as `CUP` + `SGR` + text, then the cursor
  is restored.
- **Other screen buffers.** `CreateConsoleScreenBuffer` makes another
  shadow with its own mode `0x7` (D651 item 4).
  `SetConsoleActiveScreenBuffer` switches the terminal to the alternate
  screen (`ESC [ ? 1049 h`) and renders the buffer; switching back leaves
  the alternate screen. Only two levels map to the terminal; a third
  active buffer re-renders over the alternate screen.

**5. Out of this slice.** Ctrl events, slice 5 (D654). Allocation,
attachment, inheritance and `CreatePseudoConsole`, slice 6 (D655).
conio, slice 7 (D656). The `title-*` OSC is D651's.
