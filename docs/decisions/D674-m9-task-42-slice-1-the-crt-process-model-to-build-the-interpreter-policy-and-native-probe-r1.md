# D674. M9 Task 42 slice 1: the CRT process model to build, the interpreter policy and native probe r1

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D675, D886, D888, D1329
- **Superseded by:** —

**Decision.** Task 42 owns the 140 `crt-process` rows of the M9 ledger
(rule `process-crt`): spawn and exec in every form, `_cwait`, `_pipe`,
`_popen`, `_wpopen`, `_pclose`, `system`, `_wsystem`, `_loaddll`,
`_unloaddll`, `_getdllprocaddr` and their `_o_` twins, in ucrtbase and its
`api-ms-win-crt-*` sets. Before any of their code, slice 1 adds one
observation-only probe and runs it natively (run r1, windows-2025, build
26100). This entry records the user's scope decisions, fixes the model the
later slices build, and designs the probe. Each point the probe has not yet
observed reads "to check (probe, <family>)". The entry is recorded before
the probe's source. Each later slice applies r1, or a later run, in an
entry written before its code.

**1. Scope (the user's decisions, 2026-12-03).**
- **The 76 `later` rows move to M9.** The plain spawn, exec, `_popen`,
  `_wpopen`, `_pclose`, `system` and `_wsystem` rows target `later`, while
  their `_o_` twins target M9. The user confirmed retargeting all 76 to M9,
  as D224 requires. They share one implementation with their twins, and the
  task says the names are not optional. The retargeting is made in
  `api/scope.txt` with the first code slice, and Task 47 reconciles it.
- **What stays out.**
  - `_o__initialize_onexit_table` and `_o__register_onexit_function` stay
    `later` and POST. `_o__execute_onexit_table` is the only on-exit row
    Task 42 owns.
  - msvcrt.dll's process names (`_cwait`, `_exec*`, `_pclose` and the
    rest) are POST rows, not Task 42's.
- **Native runs.** The user authorized pushes to master and native workflow
  runs for all of Task 42 (2026-12-03).

**2. The command interpreter: no `cmd.exe`, honestly (the user's decision).**
- **What minwine ships.** minwine ships no command interpreter.
  `BASE_ENVIRONMENT` (`crates/loader/src/process.rs`) keeps no `ComSpec`.
  A `ComSpec` naming a `cmd.exe` that does not exist would only move the
  failure.
- **Nothing reaches a Linux shell.** No path in Task 42 hands a command
  string to `/bin/sh` or any host program.
- **The interpreter is any program `ComSpec` names.** `system`, `_wsystem`,
  `_popen` and `_wpopen` start whatever `ComSpec` names, with the arguments
  UCRT gives it (to check (probe, `interp`)). A program that sets `ComSpec`
  to a guest interpreter of its own therefore gets a working `system` and
  `_popen`, as on Windows. The fixtures use exactly this, with the probe or
  fixture acting as its own interpreter, so the pipe, wait and status paths
  are tested for real.
- **Without `ComSpec`.** `system(NULL)`, a command string, and `_popen`
  return what UCRT returns when no interpreter can be found, with its
  errno: to check (probe, `nocomspec`). r1 runs these natively with
  `ComSpec` removed and a `PATH` that holds no `cmd.exe`.
- **The rows.** `system`, `_wsystem`, `_popen`, `_wpopen`, `_pclose` and
  their twins stay `partial`, with the limit "no command interpreter ships
  (D674 item 2)". Shipping an original guest `cmd.exe` is a later task's
  prerequisite, not Task 42's.
- **Batch files.** A `.bat` or `.cmd` target is likewise not run: what
  `_spawn*` returns for one without an interpreter is to check (probe,
  `search`).

**3. Where the code lives.**
- **Host-tested logic** goes in `crates/crt` (no_std, no unsafe, D103):
  - the command line built from `argv`;
  - the environment block built from `envp`;
  - the program search;
  - the `lpReserved2` encoding and decoding;
  - the `_pipe` mode check;
  - the errno mapping.
- **The exports and process state** go in `guest-dlls/ucrtbase`, which
  calls kernelbase (`CreateProcessW`, `WaitForSingleObject`,
  `GetExitCodeProcess`, `CreatePipe`, `LoadLibraryA`, `FreeLibrary`,
  `GetProcAddress`), and no new private call.
- **Variadic forms.** The `l`, `le`, `lp` and `lpe` forms take their
  arguments through `global_asm!` thunks that collect the list up to its
  NULL (and, for `e` forms, the `envp` after it), as D103 does for
  `_execl`.
- **Narrow and wide.** Narrow forms convert with the CRT's current code page
  (ACP, or UTF-8 under a UTF-8 locale), as stdio's `widen` does, and run
  the wide core.

**4. The `_o_` twins.** D154 says an error-capable `_o_` alias must not
share the application's CRT state. Each `_o_` twin is therefore its own
export that runs the shared core with `errno::State::Os`, which is the OS
errno, `_doserrno` and invalid-parameter state. The plain name uses
`State::App`. Whether a twin leaves the application's `errno` untouched
when it fails is to check (probe, `twins`). The probe calls twins only
with inputs that fail without the invalid-parameter handler, because the
OS state's default handler ends the process.

**5. Spawning, the model.**
- **Command line.** UCRT joins `argv` with single spaces and adds no
  quoting of its own, so a caller that wants an argument with a space
  quotes it. Whether 26100's UCRT quotes, and how it treats `argv[0]`, is
  to check (probe, `argv`). Windows' behaviour is what minwine builds,
  even where the task's "lossless quoting" would differ. The fixture checks
  arguments that the caller quotes.
- **Environment.**
  - With `envp` NULL, the child inherits the process environment as
    `_putenv` has changed it.
  - With an `envp`, the block is that list. Whether UCRT adds the `=X:`
    drive strings, sorts the list, or sets the Unicode flag is to check
    (probe, `env`).
- **Search.**
  - The `p` forms search the current directory and then each `PATH` entry
    for a name without a path separator.
  - A name without an extension is tried with appended extensions.
  - The extension order, whether `PATHEXT` matters (believed not), and the
    errno of every failure are to check (probe, `search`).
- **Modes.**
  - `_P_WAIT` waits and returns the full 32-bit exit code.
  - `_P_NOWAIT` and `_P_NOWAITO` return the process handle.
  - `_P_DETACH` starts the child with `DETACHED_PROCESS` and returns 0.
  - `_P_OVERLAY` is exec (item 6).
  - A bad mode is `EINVAL` through the invalid-parameter handler.
  - Each is to check (probe, `modes`).
- **`_cwait(termstat, handle, action)`.** It waits, stores the exit code,
  closes the handle and returns the handle. `action` is ignored. A bad
  handle is `ECHILD` or `EINVAL`: to check (probe, `modes`).
- **Errno.** A `CreateProcessW` failure goes through the CRT's DOS-error
  table (`_doserrno` holds the Win32 code): `ENOENT` for a missing file,
  `ENOEXEC` for a file that is not an image, `E2BIG` for a command line or
  environment that is too long. Each is to check (probe, `errno`).

**6. Exec (`_exec*`, `_P_OVERLAY`).** Windows has no in-place image
replacement. UCRT starts the child and then ends the calling process.
minwine does exactly that through the same CreateProcess transport, with
no detached child left behind as a "success".
- **To check (probe, `exec`):**
  - the parent's exit code as its own waiter sees it (believed 0, not the
    child's);
  - whether `atexit` handlers and stream flushes run before the parent
    ends;
  - that a failed exec returns -1 with errno and the caller continues.

**7. Descriptor inheritance (the ABI change).**
- **The format.** UCRT passes its descriptor table to a child in
  `STARTUPINFO.lpReserved2` and `cbReserved2`: a `u32` count, then one
  flag byte per descriptor, then one handle per descriptor (unaligned,
  8 bytes each). A descriptor opened `_O_NOINHERIT`, or one that is
  closed, is passed as flag 0 and handle -1. The exact flags, the count
  (up to the highest open descriptor?), and the treatment of 0 to 2 are to
  check (probe, `fdinherit`).
- **The guest ABI grows; this entry fixes it.**
  - **The request block.** `MinwineCreateProcess`'s request block grows
    from 128 to 144 bytes. A new flag 32 says runtime data is present:
    its pointer (`u64`, 0x80) and its length (`u32`, 0x88, at most 65,535
    because `cbReserved2` is a WORD), with a reserved `u32` (0x8C) that
    must be 0. Kernelbase's `CreateProcessW` sets them from
    `STARTUPINFO.cbReserved2` (offset 66) and `lpReserved2` (offset 72)
    when `cbReserved2` is not 0.
  - **The bootstrap.** It carries the bytes in a new optional critical
    section, tag 11 `RUNTIME_DATA`, and its version goes from 5 to 6.
  - **The child.** It receives them in
    `RTL_USER_PROCESS_PARAMETERS.RuntimeData` (0xE0, a `UNICODE_STRING`
    whose Length is the byte count), as Windows places them.
    `GetStartupInfoA/W` report `cbReserved2` and `lpReserved2` from
    there (NULL and 0 without it).
  - **Documentation.** `docs/abi.md` gains these fields.
- **Handle values.** Inherited handles keep their values in the child
  (D271's records carry the value), so the handles in the table stay
  valid there.
- **The child's side.**
  - ucrtbase's `lowio::init` reads the table before filling descriptors 0
    to 2 from the std handles.
  - A table entry with a valid handle and `FOPEN` is installed with its
    flags.
  - For 0 to 2 an invalid entry falls back to the std handle.
  - Which flags the child keeps (`FPIPE`, `FDEV`, `FTEXT`, `FAPPEND`) is to
    check (probe, `fdinherit`).

**8. `_pipe(pfds, size, textmode)`.**
- **What it does.** It runs `CreatePipe` with the size, inheritable unless
  `textmode` has `_O_NOINHERIT`, and allocates two descriptors with
  `FOPEN | FPIPE`, plus `FTEXT` in text mode.
- **The mode.** `textmode` 0 takes `_fmode`. `_O_BINARY`, `_O_TEXT`,
  `_O_WTEXT`, `_O_U16TEXT` and `_O_U8TEXT` are accepted or refused as 26100
  does (to check (probe, `pipe`)). The Unicode modes are refused today by
  `_setmode` (D105).
- **Errors.** NULL `pfds` is `EINVAL` through the handler. A full table is
  `EMFILE`, and both pipe handles are closed so nothing leaks (rollback).
  The probe counts the process's handles.
- **End of file.** It arrives once every write descriptor, every duplicate
  and every child copy is closed (D282's broken pipe reads as end of file in
  `lowio::read_raw`).

**9. `_popen`, `_pclose`, `system` (with an interpreter, item 2).**
- **`_popen(command, mode)`.**
  - It makes a pipe whose parent end is non-inheritable.
  - It starts `ComSpec` with `/c` and the command, with the child's
    stdout (mode `r`) or stdin (mode `w`) on the other end and the other
    std handles inherited.
  - It returns a stream in text or binary mode as the mode says.
- **`_pclose(stream)`** closes the stream, waits for that child and
  returns its full exit status. A stream not from `_popen` is -1 with
  `EINVAL`.
- **`system(command)`** spawns `ComSpec /c command` with `_P_WAIT` and
  returns the interpreter's exit code.
- **To check.**
  - The interpreter's exact command line (quoting of `ComSpec` and of the
    command) is to check (probe, `interp`).
  - The modes `_popen` accepts are to check (probe, `popen`).

**10. Modules.**
- `_loaddll(name)` is `LoadLibraryA`.
- `_unloaddll(handle)` is `FreeLibrary`: 0 on success, otherwise a value
  that is to check (probe, `dll`).
- `_getdllprocaddr(handle, name, ordinal)` looks up a name only when the
  ordinal is -1, and an ordinal only when the name is NULL. Any other
  combination returns NULL: to check (probe, `dll`).

**11. The probe.** `tests/guest-progs/m9_crtproc_probe.c`, `level: crt`.
- **One program.** It is observation-only and starts itself
  as every child, interpreter and exec target. The first argument after its
  path selects a role.
- **Line format.** Every line is `observe <family>-<key> <values...>`.
- **What never prints.**
  - Pointers, handle values, process ids, the runner's user name, and
    absolute paths: the probe's directory prints as `<dir>` and the
    working directory as `<cwd>`.
  - Handle values are compared, never printed: `same` (equal to the
    parent's), `inv` (-1 or NULL) or `other`.
- **Run-time resolution.** Every Task 42 name and every `_o_` twin is
  resolved with `GetProcAddress` on ucrtbase (and the `exports` family on
  each `api-ms-win-crt-*` set), so the probe also runs under minwine today.
  An absent name prints `absent` and its family goes on.
- **The invalid-parameter handler.** The probe sets the application's
  invalid-parameter handler to one that returns, so invalid arguments
  report their return value and errno.
- **Exit.** It exits 0 within run.ps1's 300 s.
- **Families.**
  - **`exports`:** each of the 70 ucrtbase names and the sets' names:
    present or absent.
  - **`argv`:** narrow and wide `_spawnv`, `_spawnve`, `_spawnl` and
    `_wspawnv` of the probe with arguments that hold spaces, tabs, quotes,
    backslashes before quotes, an empty string and non-ASCII text (wide
    forms, and narrow under ACP). The child prints its `GetCommandLineW`
    in UTF-16 hex, with the probe's path replaced by `<self>`, and its
    `argv`.
  - **`env`:** `envp` NULL after `_putenv`, an explicit `envp`, an empty
    one, and duplicate names. The child prints its variables whose names
    begin `M9P_`, the names of its `=` variables, whether each matches the
    parent's, and the block's order.
  - **`modes`:**
    - `_P_WAIT` with exit codes 0, 1, 255, 256, 0x12345678 and
      0xC0000005;
    - `_P_NOWAIT` and `_P_NOWAITO`, then `_cwait` (`termstat`, its return
      compared with the handle, the handle afterwards);
    - `_P_DETACH`'s return and whether the child has a console;
    - a bad mode;
    - `_cwait` on a closed handle and on a handle that is not a process.
  - **`exec`:** an intermediate child that registers `atexit`, buffers
    output, then calls `_execv` of a target that exits 42. The probe
    prints the intermediate's exit code as its `_P_WAIT` waiter sees it,
    whether the `atexit` handler ran, whether the buffered output arrived,
    and the order of both children's lines. A failed `_execv` prints its
    return value and errno.
  - **`search`:** in a scratch directory on `PATH`, copies of the probe
    named with no extension and with `.com`, `.exe`, `.bat`, `.cmd` and an
    extension listed only in a changed `PATHEXT`. It prints which copy
    each `_spawnvp` name runs, the result for a name with a path
    separator, a missing name, a directory, an empty `PATH`, and a name
    found only in the working directory.
  - **`errno`:** a file that is not an image, a directory as the program,
    a command line of 32,768 units, and NULL `argv` and `argv[0]`. It
    prints the return value, errno, `_doserrno` and `GetLastError`.
  - **`fdinherit`:** before spawning, the parent opens a file, a
    `_O_NOINHERIT` file, a `_pipe` pair, a `_dup` and a `_dup2` to
    descriptor 9, and closes descriptor 5. The child prints `cbReserved2`,
    the count, every flag byte, `same`, `inv` or `other` for each handle,
    and for each descriptor `_get_osfhandle`'s class, `_isatty`, and a
    write and read across the pipe. The run is repeated with
    `STARTUPINFO` given by the parent's own `CreateProcessW` (no CRT
    table).
  - **`pipe`:**
    - `_pipe` with each `textmode` (0, `_O_BINARY`, `_O_TEXT`,
      `_O_WTEXT`, `_O_U16TEXT`, `_O_U8TEXT`, `_O_NOINHERIT`
      combinations, an unknown bit) and size 0;
    - NULL `pfds`;
    - text-mode CR LF translation in both directions;
    - end of file after the write end closes, after a duplicate also
      closes, and after a child that inherited it exits;
    - a full table, with `GetProcessHandleCount` before and after.
  - **`interp`:** with `ComSpec` set to the probe, `system`, `_wsystem`,
    `_popen` and `_wpopen` of commands that hold spaces and quotes. The
    interpreter role prints its command line (hex, `<self>`), reads or
    writes the pipe, and exits with a chosen status. The family prints
    `system`'s return, `_pclose`'s return for statuses 0, 3 and
    0x12345678, and `_pclose` of a stream from `fopen` and of NULL.
  - **`popen`:** `_popen` modes `r`, `w`, `rt`, `rb`, `wt`, `wb`, `r+`,
    `x` and an empty mode.
  - **`nocomspec`:** with `ComSpec` removed and `PATH` set to an empty
    scratch directory, `system(NULL)`, `system("x")`, `_wsystem`,
    `_popen("x", "r")` and their errno. Then `ComSpec` naming a missing
    file with `PATH` restored, which shows whether UCRT falls back to a
    `cmd.exe` it finds on `PATH`.
  - **`dll`:** `_loaddll` of `kernel32.dll` and of a missing name;
    `_getdllprocaddr` by name with ordinal -1, by ordinal with a NULL
    name, with both, and with a bad handle; `_unloaddll` of a loaded and
    of a bad handle. It prints returns, errno and `GetLastError`.
  - **`twins`:** each `_o_` spawn, exec (failing: missing program),
    `_cwait` (failing), `_pipe`, `system`, `_popen` and module twin on an
    input that fails without the handler. It prints the return and the
    application's `errno` before and after.

**12. Running r1.**
- **The dispatch.** `gh workflow run m9-inherit-windows.yml --ref master
  -f programs="m9_crtproc_probe" -f runner=windows-2025`.
- **Filing.** The output is filed unedited under
  `docs/m9-evidence/task42-crtproc-r1-windows/`.
- **Under minwine.** The probe also runs under minwine for comparison.
  Lines that differ are the later slices' work, not failures of slice 1.
