# D675. M9 Task 42: native probe runs r1 and r2 applied, and probe r3 (amends D674)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D676, D678, D1461
- **Superseded by:** —

**Decision.** This entry applies the answers that native runs r1 and r2 of
`m9_crtproc_probe` give to D674's "to check" points. Where D674's model
differs, this entry corrects it. The points r2 leaves open go to probe
r3 (item 9). A slice cites this entry, and r3's entry, before its code.
- **The runs.** Both ran on windows-2025, Windows Server 2025 Datacenter
  24H2, build 10.0.26100.33828.
  - **r1** is run 47076252023, built from 7f12028c. It printed 297 lines,
    then the probe itself ended with `0xC0000005` (filed as
    `docs/m9-evidence/task42-crtproc-r1-windows/`).
  - **r2** is run 47077733406, built from b2dbea7e, with each family
    guarded. It printed 703 lines and exited 0 (filed as
    `docs/m9-evidence/task42-crtproc-r2-windows/`).

**1. Exports.** All 140 rows exist on 26100. Every `api-ms-win-crt-*` name
resolves into ucrtbase.dll.

**2. The command line (D674 item 5).**
- **Joining.** UCRT joins `argv` with single spaces and adds no quoting,
  not even around `argv[0]`. An argument with a space reaches the child as
  two arguments. Quotes and backslashes pass through unchanged, so the
  child's own parsing decides what they mean.
- **`argv[0]`.** It is written as given, not replaced by the program
  path. An empty `argv[0]`, a NULL `argv`, a NULL `argv[0]`, a NULL name
  and an empty name are each -1 with `EINVAL` through the invalid-parameter
  handler.
- **Narrow children.** A narrow child sees characters outside its code page
  as `?`. That is the child's conversion, not the spawn's.
- **What minwine builds.** It builds exactly this join. D674's "lossless
  quoting" is not Windows' behaviour and is dropped. The fixture's
  contract is that a caller's own quoting reaches the child byte for byte.

**3. The environment (D674 item 5).**
- **`envp` NULL.** The child inherits the process environment, including
  changes made by `_putenv`, `_wputenv` and `SetEnvironmentVariableW`.
- **An explicit `envp`.**
  - The block is that list in the caller's order: unsorted, with
    duplicates and names differing only in case kept, and `=X:` entries
    passed as given.
  - A `SystemRoot` the list lacks is appended. Whether UCRT or
    CreateProcess appends it is r3's (item 9).
  - An entry without `=` makes the call -1 with `EINVAL` (`_doserrno` 87):
    CreateProcess refuses the block.
- **The `=X:` strings.** The runner has no `=X:` variables, so whether
  UCRT copies them into an explicit block is not observed. minwine has
  none either (r0), so nothing is built for them.
- **A wide `envp`.** `_wspawnve` with a wide `envp` ended the probe with
  `0xC0000005` in both runs. That is r3's (item 9).

**4. Modes and `_cwait` (D674 item 5, confirmed).**
- **`_P_WAIT`** returns the full 32-bit exit code: 0x12345678, and
  0xC0000005 as -1073741819.
- **`_P_NOWAIT` and `_P_NOWAITO`** return the process handle.
- **`_P_DETACH`** returns 0, and the child runs.
- **Modes 99, -1 and 5** are -1 with `EINVAL` through the handler.
- **`_cwait`.**
  - It stores the exit code in `*termstat`, closes the handle and returns
    it. `action` is ignored.
  - A closed handle or NULL is -1 with `ECHILD` (10), `_doserrno` 6.
  - An event handle is waited on, closed and returned, with `*termstat`
    0. UCRT does not check that the handle is a process.

**5. Exec (D674 item 6, the first answers).**
- **The waiter's view.** The caller's waiter sees exit code 0, not the
  target's 42, for both `_execv` and `_spawnv(_P_OVERLAY)`.
- **Stdout and `atexit`.** The caller's buffered stdout reaches its output
  before it ends, but its `atexit` handler does not run. r3 confirms this
  for an `fopen` stream and for `_onexit` (item 9).
- **A failed exec** (missing program) is -1 with `ENOENT`, and the caller
  continues.

**6. Search (D674 item 5, corrected).**
- **Extensions.** A name without an extension is tried with `.com`,
  `.exe`, `.bat` and `.cmd` appended, in that order. This holds for the
  plain forms as well as the `p` forms. `PATHEXT` plays no part.
- **Explicit extensions.** A name with an extension runs as given, even an
  unknown one (CreateProcess runs a PE image whatever its extension).
- **Where it searches.** The working directory is searched before `PATH`,
  and is searched even when `PATH` is empty. A name with a separator (`\`
  or `/`) is not searched on `PATH`, but still gets the extensions.
- **Failures.**
  - A directory is skipped, so a missing program is `ENOENT` (`_doserrno`
    2), and a missing directory in the name is `ENOENT` (`_doserrno` 3).
  - A directory named as the program in the plain forms is `EACCES`
    (`_doserrno` 5).
- **Batch files on Windows.** A `.bat` or `.cmd` target runs, because
  CreateProcess starts `cmd.exe` for it. That happens even with `ComSpec`
  unset (r3 checks which layer, item 9).
- **Batch files under minwine.** It has no `cmd.exe` (D674 item 2), so a
  batch target fails under minwine. Its errno is set in the slice that
  builds search, from r3.

**7. Errno.**
- **The mapping.** `_doserrno` holds the Win32 code. errno comes from the
  CRT's DOS-error table:
  - 2 and 3 → `ENOENT`;
  - 5 → `EACCES`;
  - 206 (a command line of 32,767 units or more) → `ENOENT`;
  - 216 (a file that is not an image, as Task 14's r1 found) → `EINVAL`,
    the table's default;
  - 87 → `EINVAL`.
- **The longest line.** A command line of 32,766 units runs.
- **`GetLastError` afterwards.** After a failed CreateProcess, UCRT's
  cleanup leaves `GetLastError` at 6. minwine matches this only if its own
  cleanup does the same; it is not a promised contract.

**8. Descriptors, pipes, `_popen` and the twins.**
- **The inheritance table (D674 item 7, confirmed and fixed).**
  - `cbReserved2` is 580: a `u32` count of 64, then 64 flag bytes, then 64
    eight-byte handles. The count is the descriptor table's first block,
    not the highest open descriptor.
  - Each open descriptor's flags are passed as they are, for example
    0x89 (`FOPEN|FPIPE|FTEXT`), 0x81, 0xA1 (with `FAPPEND`) and 0x09.
  - A closed descriptor, or one opened `_O_NOINHERIT`, is flag 0 with
    handle -1.
  - The child installs every passed descriptor with the same handle and
    mode. A child started by CreateProcessW without a table has only 0 to
    2.
  - minwine's request-block and bootstrap design (D674 item 7) stands.
- **`_pipe` (D674 item 8, settled).**
  - **Modes.** `textmode` 0, `_O_TEXT`, `_O_BINARY` and each with
    `_O_NOINHERIT` succeed, on consecutive descriptors.
  - **Refused modes.** `_O_WTEXT`, `_O_U16TEXT`, `_O_U8TEXT`, text with
    binary, an unknown bit and `_O_RDWR` are -1 with `EINVAL` through
    the handler, as is a NULL `pfds`.
  - **Size 0** works.
  - **Text mode** turns `\n` into CR LF when writing, and CR LF into `\n`
    when reading.
  - **End of file** comes once the write end, every duplicate and every
    child copy are closed.
  - **A full table** is `EMFILE` and leaves the handle count unchanged.
- **`_popen` and `_pclose` (D674 item 9, settled where r2 ran them).**
  - **The interpreter's command line.** `_popen` starts `ComSpec` with the
    command line `<ComSpec> /c <command>`, unquoted. The interpreter's
    stdin and stdout are a pipe and the parent's stream.
  - **`_pclose`** returns the full status (3, 0x12345678).
  - **Bad streams.** `_pclose` of a stream from `fopen` is -1 with
    `EBADF`; of NULL, -1 with `EINVAL` through the handler.
  - **Modes.** `r`, `w`, `rt`, `rb`, `wt` and `wb` work. Text mode
    translates as for `_pipe`. `r+` returns a stream but runs the handler
    (`EINVAL`). `x` and an empty mode return NULL with `EINVAL` through
    the handler.
- **`system` without `ComSpec`.**
  - **`ComSpec` unset, `PATH` empty.** `system(NULL)` is 0. A command is -1
    with `ENOENT`, and `_popen` is NULL with `EBADF`.
  - **What minwine builds.** minwine has no `ComSpec` and no `cmd.exe`, so
    these are the results it builds (D674 item 2).
  - **`ComSpec` set.** `system` with a command was -1 with `ENOMEM`,
    whether `ComSpec` named the probe or a missing file. That is r3's
    (item 9) before `system` is built.
- **Modules (D674 item 10, settled).**
  - `_loaddll` is `LoadLibraryA`: NULL on failure, with errno untouched.
  - `_getdllprocaddr` with a name and ordinal -1, or a NULL name and an
    ordinal, finds the function; a name with another ordinal is NULL.
  - With a bad module handle, the access violation `GetProcAddress` raises
    reaches the caller. minwine does not need to catch it.
  - `_unloaddll` of a bad handle returns `GetLastError` (126).
- **The twins (D674 item 4, confirmed).** Every `_o_` twin that fails sets
  the OS errno and leaves the application's `errno` and `_doserrno`
  untouched. For `_pipe`, the plain name sets the application's.
  - `_o_system`, `_o__wsystem`, `_o__popen` and `_o__wpopen` ran a real
    `cmd.exe` although the child had changed `ComSpec` with `_wputenv`.
    The OS-mode state appears to keep its own environment, which r3
    checks (item 9).

**9. Probe r3.** New families are added, and every r2 family and line is
kept, except that `modes-cwait-event` prints its returned handle as
`same`, `inv` or `other` (r2 printed the raw value). Each risky call runs
in its own child, so a crash is that child's exit code.
- **Wide `envp`.** `_wspawnve` with ASCII and non-ASCII wide `envp`, an
  empty one, NULL, and after `_wgetenv`/`_wputenv`; `_spawnve` beside it.
- **`system` with `ComSpec`.** `ComSpec` set by inheritance, by `_putenv`,
  by `_wputenv` and by `SetEnvironmentVariableW` alone. It prints
  `getenv`, `_wgetenv` and `GetEnvironmentVariableW` (as `set`, `self`,
  `unset` or `other`) and each `system`'s result.
- **The OS-mode environment.** `_o_system` after `_wputenv` and after
  `SetEnvironmentVariableW` only, and `_o_getenv`/`_o__wgetenv` if present.
- **Exec.** Unflushed `fopen` data, `_onexit` beside `atexit`, and
  `_P_OVERLAY`.
- **Batch files.** With `ComSpec` unset and `PATH` empty, through
  `_spawnl` and through CreateProcessW directly.
- **`SystemRoot`.** CreateProcessW and CreateProcessA with explicit blocks
  without it, with `SYSTEMROOT=x`, and empty.
