# D650. M9 Task 40 slice 1: the console model to build, and native console probe r1

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D651
- **Superseded by:** —

**Decision.** Task 40 replaces D57's "no console object" with a console
that a host terminal backs. Before any of that code, slice 1 adds one
observation-only probe, `tests/guest-progs/m9_console_probe.c`, and runs it
natively (run r1, windows-2025, build 26100). This entry fixes the model the
later slices build and the probe's design. Each point not yet observed reads
"to check (probe, <family>)". Recorded before the probe's source. D57 stays
in force until a later entry amends it for the modes r1 proves.

**1. The model: a pseudoconsole whose terminal is a host TTY.**
- On Windows a terminal-backed console is a pseudoconsole: conhost runs
  headless and talks to the terminal over two byte streams, UTF-8 text with
  VT sequences out and VT input in (`CreatePseudoConsole`, the documented
  mechanism behind Windows Terminal and OpenSSH). minwine builds the same
  shape. The console object lives in the runtime, and its terminal is a
  host TTY. Guest console calls see conhost's semantics: input records, line
  editing, echo, code pages and control events. Only the bytes on the
  terminal side are minwine's own.
- **When a process has a console.** minwine starts a process with a console
  when at least one of its host fds 0, 1 and 2 is a TTY. The console's
  terminal is that TTY. Otherwise there is no console, and D57's behaviour
  stays exactly as it is (the conformance runner and CI start guests with no
  TTY, so their results do not change). A `--console=none` option forces
  D57's model.
- **Std handles are classified one by one.** A TTY fd becomes a console
  handle: input for fd 0, output for fds 1 and 2. A non-TTY fd stays the
  redirected file or pipe it is today. So a non-TTY stdout never becomes a
  console just because stdin is a TTY. This is Windows' `prog > out.txt`
  run from a console: stdout is a file, stdin a console handle, and the
  process still has a console. Redirected std handles keep every behaviour
  they have today.
- **The terminal's state.** minwine puts the TTY into raw input mode only
  when the guest first uses console input: a read, peek or count, a wait on
  an input handle, an input mode change, or conio input. Until then it
  leaves the user's termios alone. Output processing follows the output
  mode. minwine restores the saved termios on orderly exit, on the fatal
  path, and on `FreeConsole`. The exact termios mapping is slice 2's entry.
- **Automated tests never touch the user's terminal.** Every PTY test owns
  its PTY. Item 2's pseudoconsole is how guest programs get one.

**2. `CreatePseudoConsole` is minwine's test vehicle as well as an API.**
- minwine will implement `CreatePseudoConsole`, `ResizePseudoConsole` and
  `ClosePseudoConsole` over an owned host PTY. The caller's two pipe ends are
  relayed to the PTY master. A child started with
  `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE` gets the PTY's slave as its
  console's terminal.
- So the r1 probe below runs unchanged under minwine as a self-checking
  case: the same parent drives the same child families, and minwine's
  answers are compared line by line with r1's.
- The bytes the parent reads back from the pseudoconsole are conhost's
  rendering (repaints, cursor moves, timing-dependent chunking), not a
  contract. The probe prints them, and the case will not compare them.
  Every compared line is an API result inside the child.

**3. The probe, `m9_console_probe` (kernel32-only, freestanding, m9probe.h).**
Every line is "observe <family>-<key> <values...>", and the program exits 0.
No verdict, no golden. Its conventions are m9_bcrypt_router_probe's:
NTSTATUS, modes and flags in hex; counts in decimal; text as characters
with others escaped as `\uXXXX`. Handle values, pointers and paths never
print; the probe prints relations instead (`same=yes|no`). Every console,
ntdll and ucrtbase function is resolved at run time, so the probe also runs
where an export is missing.

- **Processes.** The program itself (the parent) prints its own std
  handles' file types and console state (`self` family). For each other
  family it then creates a pseudoconsole of 80×25 (flags 0, so conhost
  sends no cursor query) over two pipes. It starts "<this program> --child
  <family>" on it, with no inherited handles, in the shared working
  directory. It sets `STARTF_USESTDHANDLES` with three NULL handles, as
  Windows Terminal starts its clients; without it, the child would get the
  parent's redirected std handles (D328). If a std handle is not a console,
  the child opens `CONIN$` or `CONOUT$` itself and says which it used
  ("observe <family>-io"). The child writes its lines to `<family>.log`.
  The parent copies them to its stdout after the child exits, followed by
  "observe <family>-child-exit <code>". Then it closes the pseudoconsole,
  bounded at 4 s. A thread drains the pseudoconsole's output for the whole
  run, and its first 16 KiB print last as "observe <family>-pty-out
  <escaped bytes>" lines. Each family is bounded at 20 s, and no family
  starts after 230 s, inside run.ps1's 300 s limit. A hang prints "observe
  <family>-timeout" and the child is terminated.
- **Driving input.** The parent writes VT input bytes at sync points. The
  child signals "ready <n>" through a named event of the parent's pid and
  waits for the parent's "sent <n>" event. A read is therefore never racing
  its input, and typeahead is tested by sending before the child reads.
- **`nocons`** runs in a child started with `DETACHED_PROCESS`, with no
  pseudoconsole. D57's list, probed natively on 26100 rather than under
  the oracle: every console call's result and error without a console;
  `CON`, `CONIN$` and `CONOUT$` through `CreateFileW` and `NtCreateFile`;
  `SetConsoleCtrlHandler` add/remove; `AllocConsole` is left out here and
  goes in `alloc`.

The children's families:
- **`handles`.** `GetStdHandle`'s three handles: their `GetFileType`, their
  console mode, whether each is an input or an output handle, and their
  inherit flag. `CreateFileW` of `CONIN$`, `CONOUT$`, `CON`, lower case,
  `\\.\` forms, `\\?\CON`, `CON:`, `CON.txt`, `C:\Windows\CON`,
  `CONIN$ ` with a trailing space, and `NUL`. Each is opened with access 0,
  read, write and read+write, share none and read+write, and
  `OPEN_EXISTING` and `CREATE_ALWAYS`. For each open: ok or error, and when
  ok, its file type and whether it is an input or output handle.
  `RtlDosPathNameToNtPathName_U` and `RtlIsDosDeviceName_U` of the same
  names. `NtCreateFile` of `\??\CON`, `\??\CONIN$`, `\??\CONOUT$`,
  `\Device\ConDrv\CurrentIn`, `\Device\ConDrv\CurrentOut` and
  `\Device\ConDrv\Console`. `NtQueryObject` type and name of a console
  handle. `FileFsDeviceInformation` (device type and characteristics).
  `GetFinalPathNameByHandleW`, `GetFileInformationByHandle`, `GetFileSize`,
  `SetFilePointer` and `FlushFileBuffers` on console handles.
  `DuplicateHandle` of a console handle, then `CloseHandle`, then the mode
  of the closed handle.
- **`modes`.** Default input and output modes, on the std handles and on
  fresh `CONIN$` and `CONOUT$`. `SetConsoleMode` with each defined bit
  alone, 0, all bits, an undefined bit, `ECHO` without `LINE`, and input
  bits on an output handle and output bits on an input handle. Whether a
  mode set through one handle shows through another handle of the same
  buffer. Modes on a file handle.
- **`cp`.** `GetConsoleCP` and `GetConsoleOutputCP` defaults beside
  `GetACP` and `GetOEMCP`. Setting 65001, 437, 1252, 932, 1200, 0 and
  12345. `WriteConsoleA` and `WriteFile` of `C3 A9` and of `82` under 437
  and 65001, including a UTF-8 sequence split across two calls, with the
  counts reported and the characters that landed
  (`ReadConsoleOutputCharacterW` at the row written).
- **`title`.** `SetConsoleTitleW`; `GetConsoleTitleW` and `GetConsoleTitleA`
  with buffers of 0, 1, 5 and 64 (returns, contents, errors);
  `GetConsoleOriginalTitleW` (length, and whether it is the module path);
  an empty title; a 1000-character title.
- **`size`.** `GetConsoleScreenBufferInfo(Ex)`,
  `GetLargestConsoleWindowSize`, `GetConsoleWindow` (null or not),
  `GetConsoleCursorInfo`. `SetConsoleCursorPosition` inside and outside
  the buffer. `SetConsoleScreenBufferSize` and `SetConsoleWindowInfo`
  results. The parent's `ResizePseudoConsole` to 100×30 mid-family, with
  `ENABLE_WINDOW_INPUT`: the new size, and the `WINDOW_BUFFER_SIZE_EVENT`
  record.
- **`read`.** Line mode: "abc\r" into a 64-character `ReadConsoleW`; a
  short read ("abcdef\r" into 3, then the rest); `ReadFile` of "xyz\r";
  `ReadConsoleA` of "é\r" under 437 and 65001; backspace editing
  ("ab\x7fc\r"); "\x1a\r" through `ReadFile` and `ReadConsoleW`.
  Character mode (processed only): one key per read. Echo on and off (the
  row's characters after the read). Typeahead: input sent before the read,
  then `GetNumberOfConsoleInputEvents` and the first records through
  `PeekConsoleInputW` (event type, key down, virtual key, scan code,
  character, control state). `ReadConsoleInputW` of an arrow key. A read
  control with `dwCtrlWakeupMask` for tab. A wait on the input handle before
  and after input. `FlushConsoleInputBuffer`. `WriteConsoleInputW` records
  read back by `ReadConsoleW`. `ENABLE_VIRTUAL_TERMINAL_INPUT` with an
  arrow key.
- **`write`.** `WriteConsoleW` counts for text, 0 characters, a NULL count
  pointer, and an input handle. The cursor after "a\nb", "\t", "\b", "\r"
  and "\a", with processed output and with `DISABLE_NEWLINE_AUTO_RETURN`.
  An escape sequence with VT processing on and off. Wrapping at 85
  characters with and without `ENABLE_WRAP_AT_EOL_OUTPUT`. A 64 KiB write's
  count.
- **`ctrl`.** Two handlers: which runs first, on which thread, and the
  chain's stop on TRUE. Ctrl-C (`\x03`) from the terminal; `SetConsoleCtrlHandler(NULL, TRUE)`;
  `GenerateConsoleCtrlEvent` of `CTRL_C_EVENT` and `CTRL_BREAK_EVENT` to
  group 0, to the child's own id, and an undefined event. Ctrl-C during a
  line-mode `ReadConsoleW` (return, count, error). Ctrl-C with processed
  input off (read as a character, no handler). The process parameters'
  `ConsoleFlags`. A grandchild with no handler (its exit code), and one
  started with `CREATE_NEW_PROCESS_GROUP`.
- **`conio`** (ucrtbase.dll, resolved at run time). `_kbhit` before and
  after input; `_getch` (no echo) and `_getche` (echo); `_ungetch` then
  `_getch`, a second `_ungetch`, and `_kbhit` after a pushback; `_getwch`
  of "é"; `_getch` of "é" under 437 and 65001; arrow and F1 keys (prefix
  and code). `_putch`, `_putwch`, `_cputs`, `_cputws`, and
  `__conio_common_vcprintf` (`_cprintf`'s entry) returns. `_cgets_s` and
  `_cgetws_s` with a short buffer. `__conio_common_vcscanf`. Whether the
  console mode is the same after each. conio with the child's stdin a pipe
  (it still reads the console). The `_nolock` and `_o_` names on the same
  inputs as their plain names.
- **`alloc`.** `AllocConsole` while attached. `GetConsoleProcessList`.
  `FreeConsole`, then the console calls on the old std handles,
  `CONOUT$`, and the std handle values (`same=yes|no`). A second
  `FreeConsole`. `AttachConsole` of `ATTACH_PARENT_PROCESS`, of a bogus
  id, and of a grandchild that holds the pseudoconsole; the std handles
  after it. `AllocConsole` after `FreeConsole` (a new console: is there a
  window?). `AllocConsoleWithOptions` with no window.
- **`inherit`.** Grandchildren started with 0, `CREATE_NEW_CONSOLE`,
  `DETACHED_PROCESS`, `CREATE_NO_WINDOW` and `CREATE_NEW_PROCESS_GROUP`.
  Each reports whether it has a console, its std handles' file types and
  modes, `ConsoleFlags`, and `GetConsoleProcessList`'s count. One more is
  started with `STARTF_USESTDHANDLES`: a pipe as stdout and the console as
  stdin. An input mode the child set is seen by the grandchild.

Families that read the screen buffer (`ReadConsoleOutputCharacterW`, cursor
positions) print those values on lines of their own, keyed `-screen-`. The
case may set them apart (item 4).

**4. What minwine will claim, and not claim.**
- The console object, its handles, modes, code pages, title, size, input
  records, line editing, echo, control events, inheritance and conio:
  slices 2 to 6, each applying r1 in an entry written before its code.
- The screen buffer's contents, fonts, palette, display modes, selection,
  history and alias internals stay as D57 classifies them, unless r1 shows
  an answer minwine can give truthfully. A terminal's VT support is not a
  screen buffer, and `-screen-` lines that minwine cannot reproduce are
  recorded differences, not passes.
- The `crates/sys` module for the host TTY is a new `tty.rs`. The existing
  `terminal.rs` is the process's terminal-status reporter (D94), a
  different thing despite the task text's file name.

**5. Run.** `gh workflow run m9-iocp-windows.yml --ref master -f
programs=m9_console_probe -f runner=windows-2025`. Its artifacts are filed
unedited under `docs/m9-evidence/task40-console-r1-windows/m9_console_probe/`.
They are applied by the next entry, before any code that depends on them.
