# D652. M9 Task 40 slice 3: console input: the terminal's state, VT input to records, cooked and raw reads, and waits

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D660, D662
- **Superseded by:** —

**Decision.** Slice 3 gives the console of D651 its input side, applying
r1's `read` family and the input half of its `conio` family
(`docs/m9-evidence/task40-console-r1-windows/`). Output conversion, the
cursor and the screen are slice 4's (D653). Control events are slice 5's;
until then a Ctrl-C byte follows item 3's rule for a processed-input
console with no event. Recorded before slice 3's code. "(r1 <key>)" names
the evidence line.

**1. The terminal's state.**
- **When minwine takes the TTY's input side.** It does so on the first use
  of console input by any attached process:
  - a read or peek, a count, a flush, or `WriteConsoleInput`;
  - a wait on an input handle;
  - an input `SetConsoleMode`;
  - conio input (slice 7).
  
  Until then the user's termios is untouched (D650).
- **The termios while minwine owns it.**
  - `ICANON`, `ECHO`, `ECHONL`, `IEXTEN`, `ICRNL`, `INLCR`, `IGNCR`,
    `ISTRIP` and `IXON` are off, and `VMIN` 1, `VTIME` 0. `ISIG` is off:
    a Ctrl-C byte reaches minwine's parser (item 3), as conhost receives it
    from a pseudoconsole.
  - Output flags are slice 4's (D653).
  - The saved termios is in the console record. Whichever attached process
    detaches last, or exits last, restores it, as do the fatal-signal and
    panic paths of the process that owns the TTY state.
- **A host test of a crash** (an owned PTY, a child killed by a fault)
  checks that the saved state is back.

**2. Records from the terminal's bytes (r1 `read-typeahead-*`, `-arrow-*`,
`-vt-*`).**
- **One parser per console.** It turns VT input into
  `INPUT_RECORD`s in the record's input queue. Each byte read from the TTY
  is parsed by whichever attached process reads, under the record's lock.
- **The queue.** It holds at most 4,096 records. Past that, the oldest key
  records are dropped (conhost's buffer grows; minwine's cap is its own
  choice).
- **A printable character.**
  - It becomes a key-down record and a key-up record with repeat 1.
  - The virtual key and scan code come from `VkKeyScanW` of the active
    layout (crates/keyboard, Task 27); the character is the character.
  - `t` is VK `0x54`, scan `0x14`, `ch` `0x74`, state 0
    (`typeahead-rec-0/1`).
  - A character the layout cannot type gets VK 0 and scan 0.
  - UTF-8 sequences are decoded first.
- **`CR`** is `VK_RETURN` (`0x0D`), scan `0x1C`, character `\r`
  (`typeahead-rec-4/5`). **`DEL` (`0x7F`)** is `VK_BACK` with character
  `0x08`.
- **Cursor keys and F-keys.** Cursor keys (`ESC [ A..D`, `H`, `F`) and
  editing keys (`ESC [ n ~`) are enhanced keys: VK, scan, character 0,
  state `ENHANCED_KEY` (`0x100`). `ESC [ A` is VK `0x26`, scan `0x48`
  (`arrow-rec-0/1`). F1 to F4 (`ESC O P..S`) and F5 to F12 (`ESC [ n ~`)
  are plain keys with their VK and scan.
- **Modifiers.** CSI modifier parameters (`;2` shift, `;3` alt, `;5` ctrl)
  set the control-key state.
- **A lone `ESC`** is the Escape key when no byte follows within 50 ms.
- **Ctrl-letter bytes (`0x01`–`0x1A`)** are the letter's VK with
  `LEFT_CTRL_PRESSED` and the control character.
- **Sequences dropped without a record:** focus reports (`ESC [ I`/`O`),
  cursor position reports (`ESC [ r ; c R`, consumed by D653's cursor
  query), and any unparsed sequence.
- **With `ENABLE_VIRTUAL_TERMINAL_INPUT`** every byte of a sequence is a
  key-down record with VK 0, scan 0 and the byte as its character, and no
  key-up (`vt-rec-0..2`). A read returns the sequence as text
  (`vt-read-0`).

**3. Reads.**
- **Line mode (`ENABLE_LINE_INPUT`) edits a line.**
  - With `ENABLE_ECHO_INPUT` set, typed characters are echoed as they are
    consumed. With it off, nothing is echoed (`read-screen-echo-on` "e1",
    `-off` empty).
  - Backspace removes the last character (`read-backspace` "ab\x7fc\r" →
    "ac\r\n").
  - Return ends the line, and `\r\n` is appended (`read-line-64` n=5).
- **What one read returns.**
  - A read shorter than the line returns what fits. The rest is pending
    on the console and returned by the next read before any new input
    (`short-3` "abc", `short-rest` "def\r\n").
  - With `CONSOLE_READCONSOLE_CONTROL.dwCtrlWakeupMask`, a character in the
    mask ends the read at once. The returned text includes it, with no
    `\r\n`; the input after it stays queued (`wakeup-tab` "ab\t",
    `wakeup-rest` "cd\r\n"). `dwControlKeyState` is 0.
- **Ctrl-Z (`0x1A`) as the line's first character.** `ReadFile` returns 0
  bytes, which is EOF to a CRT (`ctrlz-readfile` n=0). `ReadConsoleW`
  returns `\x1a\r\n` (`ctrlz-readconsole` n=3).
- **Character mode (no `ENABLE_LINE_INPUT`)** returns the characters queued
  now, at least one, up to the buffer (`char-q` n=1, `char-rs` n=2). It
  waits for the first.
- **Ctrl-C with `ENABLE_PROCESSED_INPUT` set** never enters a line.
  - Slice 5 raises the event. Until then a line-mode read returns 0
    characters with `ERROR_OPERATION_ABORTED` (995), as r1 shows for a read
    interrupted by Ctrl-C (`ctrl-read-c 1 995 n=0`).
  - With processed input off, Ctrl-C is the character `0x03`
    (`ctrl-proc-off`).
- **A/W and the code page.**
  - `ReadConsoleA` and `ReadFile` convert the returned UTF-16 through the
    input code page: "é" is `82` under 437 and `C3 A9` under 65001
    (`read-a-437`, `-a-65001`). Counts are bytes.
  - A character that does not fit a short `ReadConsoleA` buffer stays
    pending, as in a W short read.
- **Reads are alertable and cancellable.**
  - A read blocks on the TTY and on the record's wakeup, the same
    `ppoll`-and-futex shape as the family arena's waiters, without the
    NT-layer lock.
  - `CancelSynchronousIo` and `CancelIoEx` end it with
    `ERROR_OPERATION_ABORTED`.
  - Process exit ends it.
  - This replaces the std stream's uncancellable read for console handles
    only. Redirected std handles keep today's path.

**4. The queue's calls.**
- **`GetNumberOfConsoleInputEvents`** parses what the TTY has, without
  waiting, then counts the records (typeahead "t1\r" is 6,
  `typeahead-count`).
- **`PeekConsoleInputW`, `ReadConsoleInputW` and the `A` and `Ex` forms.**
  Peek leaves the records. `ReadConsoleInput` waits for at least one record
  unless `CONSOLE_READ_NOWAIT` (`Ex`). `A` converts each character through
  the input code page.
- **`FlushConsoleInputBuffer`** drops the queue and the line pending from a
  short read, and discards the TTY's unread bytes (`tcflush(TCIFLUSH)`)
  (`count-after-flush` 0).
- **`WriteConsoleInputW`/`A`** appends records. They are read like typed
  keys (`write-input-read` "hi\r\n").
- **A wait on an input handle** is satisfied while the queue holds a record
  or the TTY has unread bytes (`wait-before` 258, `-after` 0,
  `-after-flush` 258). Bytes that parse to no record can satisfy a wait
  without a record: a recorded difference.
- **A terminal resize** queues `WINDOW_BUFFER_SIZE_EVENT` when
  `ENABLE_WINDOW_INPUT` is set (D651 item 7; `resize-rec-0`). Mouse input
  (`ENABLE_MOUSE_INPUT`) is out of scope: no mouse records are made, a
  recorded limitation.

**5. Std handles and the CRT.**
- `ReadFile` on a console input handle is a cooked read converted through
  the input code page, as above.
- A redirected stdin never reads the console. conio reads the console
  through its own `CONIN$` even with stdin redirected
  (`conio-pipe-stdin-getch`); that is slice 7's.
