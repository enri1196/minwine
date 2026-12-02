# D651. M9 Task 40 slice 2: console probe r1 applied: the console record, handles, names, modes, code pages, title and size (amends D650)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D658
- **Superseded by:** —

**Decision.** Native run r1 of `m9_console_probe` is filed in
`docs/m9-evidence/task40-console-r1-windows/m9_console_probe/`: GitHub run
46831425291, windows-2025, Windows Server 2025 10.0.26100.33828, built from
c66dc39. Every family ran with no timeout and exit 0. This entry applies the
part of r1 that slice 2 builds: the console object and its record, its
handles and names, modes, code pages, title and size. It also corrects D57's
no-console errors. Input, output conversion, control events, allocation,
inheritance and conio are r1's later slices; each gets its own entry before
its code. Recorded before slice 2's code. "(r1 <key>)" names the line.

**1. The console record (minwine's design; Windows does this in conhost).**
- A console's state lives in one memfd, mapped `MAP_SHARED` by every
  process attached to it, under one process-shared robust mutex. Layout and
  locking follow the family arena (D272). The magic is `MWCONSL1`.
- The record holds:
  - the input buffer's mode, and each screen buffer's mode and size;
  - the input and output code pages;
  - the title and the original title;
  - the terminal's last known size;
  - the attached processes;
  - the saved termios, and who owns the terminal's state.
- An attached process holds the record and a descriptor of the console's
  TTY. Neither is a family object: a child gets them through the bootstrap
  as a new tag. The record outlives any one process, as a console outlives
  the process that made it.
- The host side lives in two places:
  - **`crates/sys/src/tty.rs`** (new): `isatty`, `tcgetattr`/`tcsetattr`,
    `TIOCGWINSZ`, and opening an owned PTY. Through `libc` (already a
    dependency), because the workspace's rustix lacks the termios feature.
  - **The NT layer:** a new `console` module owns the record, and the
    handles' object is `Object::Console`.
- **Input or output.** A console handle is an input handle (the input
  buffer) or an output handle (a screen buffer). Every handle to the same
  buffer shares its mode (r1 `modes-shared-in`, `-shared-out`).
- **Std handles at startup.** The rule is D650 item 1's: a TTY fd becomes a
  console handle, anything else stays a std stream. Console std handles are
  inheritable (r1 `handles-std-* hflags=0x1`). The three handles have
  distinct values (`std-rel other`), and the PEB's `ConsoleHandle` is
  non-NULL.
- **Writes and reads** to a console handle go to the console's terminal.
  Output conversion and input are slice 3's (D652). Until then, a console
  handle writes the raw bytes to the TTY and reads it the way the std stream
  does today.

**2. Names (r1 `handles-open`, `-rtl-*`, `-ntopen`).**
- **`CONIN$` and `CONOUT$`.** Any case, `\\.\` forms included, and a
  trailing space, which RTL drops. They open the input buffer or the active
  screen buffer, whatever the access (0, read, write, read+write), share
  mode or disposition (`OPEN_EXISTING` and `CREATE_ALWAYS` alike, error 0).
- **`CON`.** Also `CON:`, `\\.\CON` and `\\?\CON`. `GENERIC_READ` opens
  the input buffer and `GENERIC_WRITE` the screen buffer. Access 0, or read
  and write together, is `ERROR_INVALID_PARAMETER` (87).
- **Through `NtCreateFile`.**
  - `\??\CON`: read opens the input; read+write is
    `STATUS_INVALID_PARAMETER`.
  - `\??\CONIN$`, `\??\CONOUT$`, `\Device\ConDrv\CurrentIn` and
    `\Device\ConDrv\CurrentOut` open their buffer.
  - `\Device\ConDrv\Console` read is a handle the input calls accept, and
    read+write is `STATUS_INVALID_PARAMETER`. minwine treats it as
    `\??\CON`.
- **No console.** Every one of these names is `ERROR_INVALID_HANDLE`
  (`STATUS_INVALID_HANDLE`) (r1 `nocons-open`, `-ntopen`), as D57 had.
- **DOS device names in a path.** On 26100, `CON.txt` and `C:\Windows\CON`
  are ordinary files: `RtlIsDosDeviceName_U` answers 0, and the NT path
  keeps the directory. Bare `CON`, `CONIN$`, `CONOUT$` and `CON:` answer
  offset 0 and their byte length. minwine's `rtl::path::dos_device`
  matches these three names only as a bare name, optionally followed by a
  colon or trailing spaces.
  - NUL, AUX, PRN, COM*n* and LPT*n* in a path were not probed. They keep
    today's rule until a probe family observes them ("to check (probe r2,
    dosnames)").

**3. Object queries (r1 `handles-object-*`, `-fs-device-*`, `-final-path-*`
and following).**
- **What a console handle reports.**
  - `GetFileType` is `FILE_TYPE_CHAR`.
  - `NtQueryObject` gives type `File` and name `\Device\ConDrv`.
  - `FileFsDeviceInformation` is device type `0x50` (`FILE_DEVICE_CONSOLE`)
    with characteristics `0x20000`.
- **Calls that fail or succeed on it.**
  - `GetFinalPathNameByHandleW` and `GetFileInformationByHandle` fail with
    `ERROR_INVALID_FUNCTION` (1). `GetFileSize` returns `INVALID_FILE_SIZE`
    with error 1. `SetFilePointer` returns 0 with error 0.
  - `FlushFileBuffers` succeeds on an input handle and fails with 6 on an
    output handle.
  - `DuplicateHandle` gives a working handle. A closed handle is 6 in every
    console call.
- **A std stream that is a TTY no longer reports `device::CONSOLE`.** In
  that case it is a console handle. A character device that is not a TTY
  keeps today's answers.

**4. Modes (r1 `modes-*`).**
- **Defaults.** Input `0x1F7`, output `0x7`. The output default includes
  `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, as a pseudoconsole has it: minwine's
  terminal is a VT terminal.
- **Input `SetConsoleMode` stores the value first, then validates it.**
  - Defined bits are `0x3FF`. A value with an undefined bit, or with
    `ENABLE_ECHO_INPUT` without `ENABLE_LINE_INPUT`, fails with 87, but the
    value is stored and `GetConsoleMode` returns it (`set-in-0x4`,
    `-0x400`, `-0x80000000`, `-0x5`, `-0x84`).
  - A value with `0x20`, `0x40` or `0x100` reads back with `0x80` added
    (`set-in-0x20 now=0xa0`, `-0x40 now=0xc0`, `-0x100 now=0x180`).
- **Output `SetConsoleMode`.** Defined bits are `0x1F`. Any other bit fails
  with 87 and leaves the mode unchanged.
- **Bits across handle kinds.**
  - On an input handle, output-only bit values are just input bits
    (`set-outbits-on-in-0x10`, `-0x1f` succeed).
  - On an output handle, bits above `0x1F` fail with 87, unchanged.
- **A file, pipe or NUL handle** fails every mode call with 6.
- **`CreateConsoleScreenBuffer`** succeeds natively, with its own mode
  `0x7` (`modes-new-buffer`). minwine has no second screen: it stays as D57
  classifies it until slice 3's entry decides what an inactive buffer is.

**5. Code pages (r1 `cp-*`).**
- **Defaults.** Input and output are both `GetOEMCP()` (437 beside ACP 1252
  on the runner).
- **`SetConsoleCP` and `SetConsoleOutputCP`** accept any code page
  `IsValidCodePage` accepts, 65001 included. 1200 (UTF-16), 0 and 12345
  fail with 87 and leave the value unchanged.
- **The last error after a successful call is not compared.** It is not
  part of the contract. 26100 leaves 187 after `SetConsoleOutputCP`, and 6
  after `FreeConsole`. minwine leaves it untouched, and the case compares
  the error only when a call fails.
- **Output conversion (`cp-wca-*`, `-wf-*`, the `-screen-` lines), for
  slice 3.**
  - Bytes convert through the output code page: `C3 A9` is "├⌐" under 437
    and "é" under 65001; `82` is "é" under 437 and U+FFFD under 65001.
  - The count is in bytes.
  - Under 65001 a UTF-8 sequence split across two writes is joined.

**6. Title (r1 `title-*`, the pseudoconsole's output).**
- **`GetConsoleTitleW(buf, n)`.**
  - It returns the full title's length whatever `n` is, and copies at most
    `n - 1` characters plus a NUL.
  - `n == 0` returns 0, with nothing written.
- **`GetConsoleTitleA`** converts through the input code page. A buffer too
  small for the whole title returns 0, with error 0 and an empty,
  NUL-terminated buffer.
- **Edge cases.** An empty title reads back as 0. A 1000-character title
  reads back whole.
- **The original title** is the image path the process was started with
  (48 characters on the runner), and it is kept across `SetConsoleTitle`.
- **`SetConsoleTitle` sends the terminal `OSC 0`.** The pseudoconsole
  writes `ESC ] 0 ; <title in UTF-8> BEL`, and minwine writes the same to
  its TTY.
- **Without a console** every title and code-page call fails with 6
  (`nocons-title-*`, `-cp-*`), and so does `GenerateConsoleCtrlEvent`
  (`nocons-gen-*`). D57 gave 12 (`ERROR_INVALID_ACCESS`; 998 in an earlier draft of this entry was a slip), taken from the
  oracle. 26100's 6 replaces it, and kernelbase's no-console stubs change
  accordingly.

**7. Size (r1 `size-*`).**
- **`GetConsoleScreenBufferInfo`.** The buffer size, window and maximum
  window are the terminal's size (`TIOCGWINSZ`), and attributes are `0x7`.
  `GetConsoleScreenBufferInfoEx` adds popup `0xF5`, fullscreen 0 and the
  sixteen colours r1 prints (the console's documented default table).
- **`GetLargestConsoleWindowSize`.** r1's 1008×42 comes from the runner's
  display and font, a machine value. minwine answers the terminal's size
  (D607: no copied machine values).
- **The cursor.** minwine does not know the terminal's cursor before it has
  written anything, so cursor positions are slice 3's entry (`-screen-`
  lines, D650 item 4). `GetConsoleCursorInfo` answers size 25, visible.
- **`SetConsoleCursorPosition`.** A position outside the buffer fails with
  87 (`set-cursor-2..5`). A position inside the buffer succeeds; the
  terminal escape it sends is slice 3's.
- **A terminal resize.** It updates the record (`SIGWINCH` on the owning
  process, or the next query). With `ENABLE_WINDOW_INPUT` set, it also
  queues a `WINDOW_BUFFER_SIZE_EVENT` record with the new size
  (`resize-rec-0 type=0x4 size=100,30`).
- **`SetConsoleScreenBufferSize` and `SetConsoleWindowInfo`** change
  minwine's record and what it reports, never the user's terminal.
  `SetConsoleScreenBufferSize` smaller than the window fails with 87
  (`set-buffer-size-smaller`). `SetConsoleWindowInfo` is accepted as r1
  shows.

**8. What the case will compare.**
- **`m9_console`** will run the probe under minwine through its own
  pseudoconsole (D650 item 2). It needs slice 5's `CreatePseudoConsole`,
  and it embeds r1's lines.
- **Fields the case does not compare:**
  - `pty-out` lines (D650);
  - the error of a call that succeeded (item 5);
  - `GetLargestConsoleWindowSize` (item 7);
  - the `info=` field of `handles-ntopen`. The probe prints the open's
    IOSB `Information` there, which on 26100 is a kernel address. The
    probe should not print it: it is removed in the next probe revision.
- **Recorded differences:** every `-screen-` line the console record cannot
  reproduce.
