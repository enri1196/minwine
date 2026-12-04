# D692. Typed guest memory for the console call's request and reply blocks: their writers and readers

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The blocks that kernelbase and nt-layer pass through
`MinwineConsole` (syscall 154, D651) become `#[repr(C)]` structs in
`nt_types::console`, with one definition that both sides use (D688 rules 5
and 8). The console structures of the SDK that they embed or carry join
`nt_types::abi`. No block changes: each keeps today's size, offsets and
reserved words. The host keeps today's length checks and statuses. This is
the step 7 audit's §C unit 9 together with part 2's §H unit 2.

**Who writes and who reads.** These layouts are private to minwine. No
program sees the request blocks: kernelbase builds them on its stack or in
a private `HeapBlock`, and nt-layer reads them from the input bytes the
gateway copies in. The replies go back into kernelbase's buffers or into
the program's own structures.
- **The writer of every request** is kernelbase `console.rs`.
- **The readers of the requests** are nt-layer `console.rs` (`request`),
  `console/input.rs`, `console/output.rs` and `console/pseudo.rs`.
- **The replies** are written by nt-layer and read by kernelbase, or by
  the program when kernelbase passes the program's pointer through.

**The request blocks.** Each row gives the operation, the struct and its
size, kernelbase's writer and nt-layer's reader.

| Operation | Struct, size | Writer (kernelbase) | Reader (nt-layer) |
|---|---|---|---|
| `input_op::READ` (15) | `ReadHeader`, 24, then `initial` UTF-16 units | `read_console` | `input.rs` `read` |
| `READ_INPUT` (17) | `InputHeader`, 16 | `input_records` | `input.rs` `read_input` |
| `WRITE_INPUT` (19) | `WriteInputHeader`, 4, then whole `INPUT_RECORD`s | `write_input` | `input.rs` `write_input` |
| `output_op::READ_CHARS` (22) | `ReadCharsRequest`, 12 | `read_output` | `output.rs` `request` |
| `READ_ATTRS` (23) | `ReadAttrsRequest`, 8 | `read_output` | `output.rs` `request` |
| `WRITE_CHARS` (24) | `WriteCharsHeader`, 8, then units or bytes | `write_output` | `output.rs` `request` |
| `WRITE_ATTRS` (25) | a `Coord`, 4, then `u16` attributes | `write_output` | `output.rs` `request` |
| `FILL` (26) | `FillRequest`, 16 | `fill_output` | `output.rs` `request` |
| `READ_RECT` (27) | `RectRequest`, 12 | `rect_io` | `output.rs` `request` |
| `WRITE_RECT` (28) | `RectRequest`, 12, then the region's `CHAR_INFO`s | `rect_io` | `output.rs` `request` |
| `SCROLL` (29) | `ScrollRequest`, 32 | `scroll` | `output.rs` `request` |
| `CREATE_SCREEN_BUFFER` (32) | `CreateScreenBufferRequest`, 12 | `CreateConsoleScreenBuffer` | `output.rs` `create_screen_buffer` |
| `op::SET_CP` (4) | `SetCpRequest`, 8 | `set_cp` | `console.rs` `request` |
| `SET_WINDOW_INFO` (12) | `WindowInfoRequest`, 12 | `SetConsoleWindowInfo` | `console.rs` `request` |
| `SET_CURSOR_INFO` (10) | the program's `CONSOLE_CURSOR_INFO`, 8 | `SetConsoleCursorInfo` | `console.rs` `request` |
| `SET_CURSOR_POSITION` (8), `SET_BUFFER_SIZE` (11) | a `Coord`, 4 | the by-value argument | `console.rs` `request` |
| `ctrl_op::GENERATE` (33) | `GenerateRequest`, 8 | `GenerateConsoleCtrlEvent` | `console.rs` `request` |
| `alloc_op::ALLOC` (35) | `AllocRequest`, 8 | `alloc` | `console.rs` `request` |
| `ATTACH` (36) | `AttachRequest`, 8 | `AttachConsole` | `console.rs` `request` |
| `CREATE_PSEUDO` (39) | `CreatePseudoRequest`, 24 | `CreatePseudoConsole` | `pseudo.rs` `request` |
| `RESIZE_PSEUDO` (40) | `ResizePseudoRequest`, 12 | `ResizePseudoConsole` | `pseudo.rs` `request` |
| `CLOSE_PSEUDO` (41) | `ClosePseudoRequest`, 8 | `ClosePseudoConsole` | `pseudo.rs` `request` |

The operations whose input is one `u32` or `u64` keep it as a scalar:
`GET_CP`, `SET_MODE`, `GET_TITLE`, `SET_TEXT_ATTRIBUTE` and
`REGISTER_ROUTINE`. `SET_TITLE`, `WRITE` and `WRITE_A` carry bare units or
bytes.

**The replies.**
- **`AllocReply`, 32 bytes,** for `ALLOC` and `ATTACH`: the result, a zero
  word, then three `u64` handles. nt-layer `console.rs` `handles_reply`
  writes it. kernelbase `alloc` and `AttachConsole` read it.
- **`GET_SCREEN_INFO`** writes an `abi::ConsoleScreenBufferInfoEx` of 96
  bytes whole, with `cbSize` set. nt-layer `output.rs` `screen_info` writes
  it.
  - `GetConsoleScreenBufferInfoEx` lets it land in the program's
    structure.
  - `GetConsoleScreenBufferInfo` and `buffer_width` read it from a local.
    The first writes the 22-byte `ConsoleScreenBufferInfo` made from its
    fields, the same bytes it copied before.
- **`READ_RECT` and `WRITE_RECT`** reply with the region clipped to the
  buffer, an `abi::SmallRect`. `READ_RECT` then sends the clipped region's
  `CHAR_INFO`s, row by row.
- **`GET_CURSOR_INFO`** writes an `abi::ConsoleCursorInfo` into the
  program's structure.
- **`GET_LARGEST_WINDOW`** writes a `COORD`. **`CREATE_SCREEN_BUFFER` and
  `CREATE_PSEUDO`** write a `u64` handle.

**The checks the structs must keep.**
- **Reserved words.** The host rejects a nonzero reserved word with
  `STATUS_INVALID_PARAMETER`. The words are `ReadHeader.reserved` at 12
  (until now an unnamed word) and `InputHeader.reserved` at 4. Both are
  named fields, and kernelbase writes them as 0. Before this entry,
  kernelbase wrote `InputHeader`'s `flags` zero-extended as a `u64`.
- **`ResizePseudoRequest` is `packed(4)`.** It holds a `u64` `HPCON` and
  then a `COORD`. Unpacked, that would be 16 bytes, but the host checks
  for exactly 12. Its size is asserted as 12.
- **Lengths.** The host reads each block only at its exact size, or at
  its size plus the data after it, as before. A short or long block is
  still `STATUS_INVALID_PARAMETER`.

**The SDK structures, in `nt_types::abi`.** They need no entry of their
own (D688 rule 5).
- **The structs:** `Coord`, `SmallRect`, `CharInfo`, `ConsoleCursorInfo`,
  `ConsoleReadConsoleControl`, `ConsoleScreenBufferInfo`,
  `ConsoleScreenBufferInfoEx`, `KeyEventRecord` and `InputRecord`.
- **`InputRecord`** replaces `nt_types::console::InputRecord`, the 20-byte
  newtype.
  - Its `Event` union stays 16 bytes, and the two bytes before it are a
    named field. A record a program writes therefore reads back byte for
    byte.
  - The console record's input queue keeps each record as its 20 bytes,
    at the same offsets.

**What goes.**
- `nt_types::console::{screen_info, read_header, input_header}` and the
  constants `SCREEN_INFO_SIZE`, `SCREEN_INFO_BASIC_SIZE` and
  `INPUT_RECORD_SIZE`.
- The hand-written copies on both sides: kernelbase's `read_rect` and
  `write_rect`, its `+ 4`, `+ 8` and `+ 12` offsets, and its `u32` and
  `u64` arrays; nt-layer's `rect_arg`, `rect_bytes`, `coord`, `two_u32`
  and its literal offsets.

**Out of scope.** The console record shared between processes and its
slots: `console.rs` `at` and `slot`, D651 to D655, D688 rule 11, and the
audit's §H unit 10. Their offsets and `VERSION` do not change. The VT
parser and writer are out of scope too.

**Context.** D688 rule 8 lists the console request blocks as a shared
layout with no entry naming its readers and writers. D651 to D655 and
D658 describe the operations, and `docs/abi.md` describes their bytes;
neither names the code that writes and reads each block. Those entries
stay as decided. This entry adds the struct names and the code on each
side.

**Rules out.**
- A second definition of any of these blocks in kernelbase or nt-layer.
  Host tests may still spell a block's bytes by hand, as an independent
  check of the wire.
- A request with a reserved word kernelbase does not write as 0.
- A size change to any block without a new entry. `RESIZE_PSEUDO` in
  particular stays 12 bytes.
