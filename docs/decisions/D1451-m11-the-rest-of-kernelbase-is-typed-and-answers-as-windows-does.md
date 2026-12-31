# D1451. M11: the rest of kernelbase is typed, and answers as Windows does

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** D1453
- **Superseded by:** —

**Decision.** What D1444 to D1450 left of kernelbase.dll is converted as they did it: `FormatMessage`, the console, and the single places in the other files. The list of ntdll's functions that take plain numbers (`imports.rs`, 808 places) is gone but for six that do take a number. FormatMessage, bad pointers of the console calls, user-specific registry values and the ends of a key answer as native runs B43 and B44 show (`docs/m11-evidence/typed/`). It amends D183 and D1115 (what a message is made of), D654 (the limit of 64 control handlers) and D1324 (which texts are a Boolean).

**Types.** A console call takes `Handle`, `GuestPtr` of its structure and `Coord` as such; a pseudoconsole is an `HPcon`. `nt::take`, `nt::give` and `nt::writable` are for memory whose absence is error 998 and no fault: 64-bit code copies under the handler that `lstr*` have, 32-bit code asks ntdll, since nothing catches there. The process parameters are reached by `ptr::process_parameters`; `base.rs` is gone.

**Shared code.** `crates/rtl`'s message engine is repaired and takes its options as a structure; ntdll's `RtlFormatMessage` only follows the signature and has the repairs with it. 17 structures of the console are `Pod` in guest-common. `uskey::truth` of `crates/shell` takes `0` and `1` alone for numbers: its test expected any number and expects run B43's answer now.

**Defects of the DLL before.** Each is a part of `m11_kernelbase_rest` that fails on that DLL in both widths:
- `GetConsoleTitleA` told a length past its own block when the title grew during the call, and gave the program what lay there; `SetConsoleTitleA` made a title of an unset block when its text changed (`T-title`).
- `FormatMessageA` of a UTF-8 process took its texts for code page 1252, compared the room in characters, and told a success with nothing written when the bytes did not fit (`T-utf8`).
- A bad pointer left blocks behind in all 12 ways to give `FormatMessage` one (`L-format`), in 7 console calls, and a whole pseudoconsole in `CreatePseudoConsole` (`L-console`).
- `ReadConsoleInput` with a bad buffer lost the record; the 65th control handler was refused; bad pointers that fault on Windows were errors and the other way round (`C-answers`).
- `FormatMessage` printed nothing for a conversion that it did not know, read one slot for `%I64` in 32 bits, had no `*` width, and `FormatMessageA` ignored a line width (`F-answers`).
- `SHRegDeleteUSValue` read its flags by rules of its own, `SHRegGetBoolUSValue` took "00", "2" and a QWORD for Booleans, and `RegEnumValueW` and `RegEnumKeyExW` past the end left the type and the class's length alone (`R-answers`).

**What answers otherwise now**, besides these: a message without a character is error 235; `%b` is a blank; `FORMAT_MESSAGE_IGNORE_INSERTS` leaves an escape as it is that is no blank, tab or line break; the place of `FORMAT_MESSAGE_ALLOCATE_BUFFER` has NULL after an error; the W form leaves what fits in a room that is too small. `GetConsoleTitleA` gives a title without its NUL where only that does not fit. The default of `SHRegGetBoolUSValue` becomes 0 or 1 when there is no value, and stays as it is for a value that is no Boolean. The A forms of the two `RegEnum` functions leave all places alone past the end.

**Where minwine still differs from Windows:**
- `FormatMessage` with a line width when an insert holds blanks or tabs; `%#p`, and `%016p` in 32 bits; `%1!tS!` and `%1!s%!` in the A form; `%.0s` of a bad pointer; a room of the A form of 65,537, 0x7FFFFFFF or 0xFFFFFFFF; in 32 bits a module that is nowhere (Windows faults, minwine gives 1812).
- An insert of the A form in a UTF-8 process: Windows refused `é %1` with error 122 in run B44, where the text fits. minwine gives the text.
- A binary value of less than four bytes as a Boolean: Windows looks at bytes behind it, and its two forms and widths differ. minwine takes them for 0 (`R-short`).
- Windows leaves blocks behind for a bad pointer in `FormatMessageA`, `ReadConsoleOutputW` and `WriteConsoleOutputW`; minwine does not.
- `CancelIo` and `CancelIoEx` do not know what ws2_32 has pending (D914, D1441); that is ws2_32's. `SetFileApisToOEM` is kept and has no effect.

**Speed** (nanoseconds a call, best of 3 rounds in turns, old, new):

| | 64-bit | 32-bit |
|---|---|---|
| `FormatMessageW`, a system message | 125, 153 | 235, 144 |
| `FormatMessageA`, a system message | 139, 226 | 255, 249 |
| `FormatMessageW` in a new block | 150, 226 | 288, 249 |
| `FormatMessageW`, three inserts | 203, 196 | 339, 229 |
| `FormatMessageA`, three inserts | 114, 425 | 171, 523 |
| `GetConsoleMode` | 198, 199 | 425, 335 |
| `WriteConsoleW`, 80 characters, and `SetConsoleCursorPosition` | 1,588, 1,571 | 2,325, 1,834 |
| `WriteConsoleOutputCharacterW`, 80 | 1,316, 1,304 | 1,929, 1,804 |
| `ReadConsoleOutputW`, 80 by 25 | 78,205, 68,371 | 84,009, 66,171 |
| `WriteConsoleOutputW`, 80 by 25 | 20,229, 19,634 | 20,636, 16,725 |
| `PeekConsoleInputW` | 348, 285 | 626, 1,320 |
| `WriteConsoleInputW` and `ReadConsoleInputW` | 2,598, 1,816 | 3,753, 5,896 |
| `GetConsoleTitleA` | 912, 544 | 1,497, 1,186 |
| `RegEnumValueW` | 720, 565 | 1,171, 898 |

The machine is a shared one: calls that did not change moved by up to a quarter in the same rounds, and most of the gains in 32 bits are that. The losses are real. `FormatMessageA` makes the whole text before it writes a byte, and with the engine that `FormatMessageW` has. Input records in 32 bits pay a question about their place, without which a record is lost.

**What it rules out.** A record, a handler or a title that is taken before the program's memory for it is known to be there. A second engine for `FormatMessageA`. A function of ntdll's that is imported with plain numbers where a type can say what they are.

**Checks**, on release sets:
- 197 conformance cases of kernelbase, the console, messages and their neighbours, in both widths: 193 pass. `m11_shlwapi_strict` and its 32-bit twin fail at checks of dialogs, on a machine without a window manager; `m11_k32_cpu_sets` and its twin fail with the DLL before too, in the same lines, on that machine.
- The same 100,000 calls each of the console, titles and `FormatMessage` with random arguments answer alike on the old and the new DLL in both widths, but for the changes named above.
- On a set whose heap overwrites freed memory all parts of `m11_kernelbase_rest` hold.
- 7 kinds of misuse are refused by the compiler, an `HKEY` for a console's handle and a `HANDLE` for a pseudoconsole among them.
- The tests of `crates/rtl` and `crates/shell`, `guest-clippy` for both targets, `check-guest-unsafe`, `check-lints` and `check-guest-binaries` pass.
