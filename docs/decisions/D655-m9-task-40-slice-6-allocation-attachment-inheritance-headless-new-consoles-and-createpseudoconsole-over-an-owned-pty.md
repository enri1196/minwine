# D655. M9 Task 40 slice 6: allocation, attachment, inheritance, headless new consoles, and CreatePseudoConsole over an owned PTY

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D658, D662
- **Superseded by:** —

**Decision.** Slice 6 applies r1's `alloc` and `inherit` families
(`docs/m9-evidence/task40-console-r1-windows/`) and builds D650 item 2's
`CreatePseudoConsole`. It replaces D280's and D328's "a new console is the
host streams until Task 40". Recorded before slice 6's code. "(r1 <key>)"
names the evidence line.

**1. Which console a child gets (r1 `inherit-grand-*`).**
- **Flags 0, or `CREATE_NEW_PROCESS_GROUP`.** The child attaches to its
  creator's console, with or without `bInheritHandles`. It sees the
  console's current modes (`grand-zero-std-in mode=0x81`, the mode its
  creator set), and `GetConsoleProcessList` counts both processes.
  `CREATE_NEW_PROCESS_GROUP` also sets the ignore bit (D654 item 2).
- **`DETACHED_PROCESS`.** The child has no console. Its std handles are
  NULL, as D328 had, and its `ConsoleHandle` is NULL.
- **`CREATE_NEW_CONSOLE`.** The child gets a new console with defaults:
  input `0x1F7`, output `0x7`, process list 1.
- **`CREATE_NO_WINDOW`.** The child gets a new console with no window, and
  its output default is `0x3` (`grand-nowindow-std-out mode=0x3`: no VT
  processing).
- **`STARTF_USESTDHANDLES`.** The given handles are used as they are, and
  the child still attaches to the creator's console
  (`grand-stdhandles-std-out type=3`, stdin a console handle). A
  redirected handle is never made a console handle.

**2. New consoles are headless unless the user names a terminal.**
- **What starts one.** `CREATE_NEW_CONSOLE`, `CREATE_NO_WINDOW`,
  `AllocConsole` and `AllocConsoleWithOptions`.
- **Without a terminal it is headless.**
  - A full console record (modes, code pages, title, the shadow buffer of
    D653, the input queue of D652) with no TTY.
  - Output updates only the shadow. Input arrives only through
    `WriteConsoleInput`.
  - `GetConsoleWindow` is NULL. Windows gives `CREATE_NEW_CONSOLE` and
    `AllocConsole` a visible window (`alloc-alloc-window null=no
    visible=1`). minwine makes no window and does not start the user's
    terminal application on its own: a recorded difference (Task 40
    instruction 3).
- **An explicit launcher.**
  - A user option, `--new-console-terminal=<command>`, with the
    environment variable `MINWINE_NEW_CONSOLE_TERMINAL` as its default,
    names a terminal command. `{}` in it is replaced by a relay command.
  - minwine opens an owned PTY for the new console and runs the command.
    The relay, `minwine console-relay <socket>`, connects to the console's
    owner, receives the PTY master and copies bytes between its own
    terminal and the master until either side closes.
  - Nothing is launched unless the user set this.
- **`GetConsoleWindow` of a terminal-backed console** is NULL too.
  Windows' pseudoconsole has a hidden pseudo-window there (`size-window
  null=no`); minwine invents no window (Task 40 instruction 3), a recorded
  difference.

**3. `AllocConsole`, `AttachConsole`, `FreeConsole` (r1 `alloc-*`).**
- **While attached.**
  - `AllocConsole` fails with `ERROR_ACCESS_DENIED` (5) (`alloc-attached`).
  - `AllocConsoleWithOptions` returns `S_OK` with result 2, the existing
    console (`alloc-options-attached`).
  - `AttachConsole` fails with 5.
- **`FreeConsole`.**
  - It closes the process's console handles and detaches. The std handle
    slots keep their old values, which now name nothing: type unknown,
    every call 6 (`after-free-std-*`, `-same`).
  - `ConsoleHandle` becomes NULL, and every console call is 6, `CONOUT$`
    included.
  - A second `FreeConsole` succeeds.
  - The last process to detach from a TTY console restores its termios
    (D652 item 1).
- **`AttachConsole(pid)`.**
  - `ATTACH_PARENT_PROCESS` means the creator. The target must be a family
    member attached to a console.
  - minwine reopens that member's console record and TTY through
    `/proc/<host pid>/fd/<n>`; the member table records the two descriptor
    numbers.
  - A pid that names no process is 87 (`attach-bogus`). A process with no
    console is 6.
  - After attaching, the console's state is visible (`attach-holder-cp
    437`, `-process-list 2`, `CONOUT$` opens).
- **`AllocConsole` after `FreeConsole`** succeeds with a new console
  (item 2). `AllocConsoleWithOptions` returns result 1 (new) for a new
  console, whatever its mode.
- **Std handles across Alloc and Attach.** A non-NULL std handle is kept,
  stale or not (`alloc-alloc-same`, `attach-holder-same`). A NULL std
  handle gets the new console's handle, as Microsoft documents. That case
  is not in r1: "to check (probe r2, alloc-null-std)".
- **`GetConsoleProcessList`** lists the attached processes' ids, newest
  first. A buffer too small returns the count needed and writes nothing.

**4. `CreatePseudoConsole` over an owned PTY.**
- **Creation.** `CreatePseudoConsole(size, hInput, hOutput, flags,
  &hpc)` opens a host PTY in raw mode (no user terminal is involved), sets
  its size, and starts two relay threads in the calling process's runtime:
  the input pipe to the master, and the master to the output pipe. The two
  pipe handles must be pipe or file objects whose descriptors the runtime
  can read or write.
- **Its console.** A console record is made with the PTY's slave as its
  TTY. minwine writes D653's start sequence, so the shadow starts blank at
  0,0. With `PSEUDOCONSOLE_INHERIT_CURSOR` it queries the cursor instead.
- **Children.** A child started with `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`
  attaches to that record instead of its creator's console.
- **`ResizePseudoConsole`** sets the PTY's size and the record's, and
  queues `WINDOW_BUFFER_SIZE_EVENT` when the input mode asks for it (D652
  item 4). No signal is needed: the record is shared.
- **`ClosePseudoConsole`** sends `CTRL_CLOSE_EVENT` to the processes still
  attached (D654). It drains the output for at most 5 s, closes the
  master, and returns.
- **`HPCON`** is an opaque value owned by the creating process. Its exit
  closes the pseudoconsole.
- **Errors.** A NULL out pointer, a zero size, or a non-pipe handle gives
  `E_INVALIDARG`.
- **Use as a test vehicle.** This is how `m9_console` runs the r1 probe
  under minwine (D650 item 2), and how the host tests own every terminal
  they use.
