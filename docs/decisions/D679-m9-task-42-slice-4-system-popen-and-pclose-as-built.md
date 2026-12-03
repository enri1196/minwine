# D679. M9 Task 42 slice 4: `system`, `_popen` and `_pclose` as built

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D680
- **Superseded by:** —

**Decision.** Slice 4 builds D676 item 7's last slice: `system`,
`_wsystem`, `_popen`, `_wpopen`, `_pclose` and their `_o_` twins in
ucrtbase, through whatever program `ComSpec` names (D674 item 2). No
`cmd.exe` ships, no `ComSpec` is added to `BASE_ENVIRONMENT`, and no
command string reaches a host shell. The results native run r3 shows
(D675 item 8, D676 items 2 and 3) are built as observed. This entry
records the choices r3 left open.

**What exists.**
- **Pure logic in `crates/crt`** (`spawn`, host-tested):
  - `SWITCH` (`/c`) and `INTERPRETER` (`cmd.exe`);
  - `interpreter_fallback`: which failures fall back to the search;
  - `popen_mode`: the mode parse.
- **ucrtbase's `process.rs`:**
  - The spawn core became `launch`, which returns `None` once `errno` is
    set. A `_P_WAIT` child's exit code can itself be -1, so `system`
    cannot read a failure from the result.
  - `launch` takes optional explicit standard handles. With them it sets
    `STARTF_USESTDHANDLES` and passes no descriptor table.
- **ucrtbase's `stdio.rs`:** a stream remembers its `_popen` child. The
  field is cleared whenever the slot is reused.
- **The case.** `m9_crtshell` (`oracle = no`).
- **T42 after the slice:** 16 rows tested, 124 partial, 0 missing. The 20
  new rows are `partial` with the limit "no command interpreter ships
  (D674 item 2)".

**1. The interpreter.**
- **The command line.** It is `join([ComSpec, "/c", command])`: single
  spaces, nothing quoted, `ComSpec` written as the table holds it.
- **How `ComSpec` is started.** As the plain spawn forms start a program:
  the extensions are tried when it has none, and `PATH` is not searched.
- **The fallback.** When `ComSpec` is unset, or its start fails with
  `ENOENT` or `EACCES`, `cmd.exe` is searched for as the `p` forms search
  (the working directory, then `PATH` from the calling state's table of
  the caller's width).
  - The fallback's `argv[0]`, and so the start of its command line, is
    `cmd.exe`. r3 never shows a fallback's command line, so this is a
    choice.
  - `errno` and `_doserrno` are restored to their values before the call
    ahead of the search. A failed search sets its own.
  - Any other failure of `ComSpec`'s start is the result (for example
    `ENOEXEC`).
- **`system(NULL)`.**
  - It is 1 when `ComSpec` names an existing file or directory
    (`GetFileAttributesW`).
  - It is 0 with the OS error when `ComSpec` names nothing. r3
    `nocomspec-missing-system-null` shows `ENOENT` with `_doserrno` 3.
  - It is 0 with `errno` untouched when `ComSpec` is unset.
  - It never searches `PATH`: r3's `ComSpec`-missing round gave 0 with
    `cmd.exe` on `PATH`.

**2. `system` without an interpreter.** It returns -1, with the error of
the last start: `ENOENT` and `_doserrno` 2 (r3 `nocomspec-unset-*`).
- With `ComSpec` naming a missing file, the result is the fallback
  search's `ENOENT` and 2.
- r3's `ENOMEM` in that round was the probe's exhausted state (D676 item
  2).

**3. `_popen`.**
- **The mode** (`popen_mode`, r3 `popen-*`).
  - The first character is `r` or `w`. Anything else, or an empty mode,
    is NULL with `EINVAL` through the handler.
  - After it, `t` and `b` choose the mode, and the last one counts. With
    neither, `_fmode` chooses.
  - Any other character runs the invalid-parameter handler once with
    `EINVAL` and is otherwise ignored, so `r+` reads as `r` (r3
    `popen-rplus`). Reporting once for several stray characters, and the
    last of `t` and `b` counting, are choices.
- **NULL arguments.** A NULL command or mode is NULL with `EINVAL`
  through the handler. This is not observed.
- **The pipe.**
  - Both ends are created without inheritance. The child's end is then
    duplicated inheritable, with the original closed.
  - The parent's end gets a descriptor with `FPIPE | FNOINHERIT` and
    `FTEXT` in text mode, and a stream for reading or writing.
- **The child's standard handles.** They are explicit
  (`STARTF_USESTDHANDLES`, inheritance on):
  - the pipe's end on standard input (`w`) or output (`r`);
  - the others inheritable duplicates of descriptors 0 to 2's handles, or
    of `GetStdHandle`'s when the descriptor is closed;
  - no descriptor table. A table's entries 0 to 2 would override the
    pipe in a UCRT child (D677).
- **Without an interpreter.** When the interpreter does not start, the
  stream is closed and the call is NULL with `EBADF`, `_doserrno` 0 and
  the handler run (r3 `nocomspec-unset-popen`, `nocomspec-missing-popen`).
  This is the same for every start failure. r3's pattern matches a
  cleanup `_close(-1)` that clears `_doserrno`.

**4. `_pclose`.**
- It closes the stream (flushed, descriptor closed), then waits as
  `_cwait` does and returns the full exit code.
- A failed close, such as a flush to a child that has exited, does not
  change the result. The exit status is still returned. This is a choice.
- NULL is -1 with `EINVAL` through the handler. A stream `_popen` did not
  make is -1 with `EBADF`, without the handler, and stays open (r3
  `interp-pclose-fopen`).
- A `_popen` stream closed with `fclose` loses its child: the process
  handle is not closed, and a later `_pclose` of that pointer is `EBADF`.

**5. The twins.**
- Each runs the same core on `errno::State::Os`. It reads `ComSpec` and
  `PATH` from the OS state's table of its width: `_o_system` and
  `_o__popen` from the startup snapshot, `_o__wsystem` and `_o__wpopen`
  from the OS wide table made on first use (D676 item 3).
- Failures set only the OS `errno` and `_doserrno`, and run only the OS
  handler.
- Allocations inside the stream and descriptor layers still report
  `EMFILE` through the OS state. An `fclose` error during cleanup would
  touch the application's `errno`, as `fclose` always does.

**6. The case `m9_crtshell`.**
- **The program.** It sets `ComSpec` to itself and acts as the
  interpreter. Its role is chosen by `" /c @interp "` in its command line.
- **The interpreter's checks.**
  - It compares its whole command line with `M9S_EXPECT`, which the
    caller sets with `SetEnvironmentVariableW`. A leading `*` compares
    only the end, for the fallback's `argv[0]`.
  - It checks its standard handles and the piped data.
  - It exits with the given status, or with 0x7E57000x on a mismatch.
- **Families.**
  - `interp` and `popen`: r3's statuses, text translation both ways,
    modes, and `_pclose` of `fopen` and NULL.
  - `nocomspec`: the results without an interpreter, then a copy of the
    program named `cmd.exe` on `PATH` for the fallback.
  - `twins`: a child whose snapshot names the program, then `_wputenv`
    of a missing `ComSpec`.
  - `osnone`: a child with no `ComSpec`; the OS failures and r3
    `sysenv-setenv`'s narrow and wide tables.
- **Children.** They inherit `ComSpec` and `PATH` through `_wputenv`
  with `envp` NULL, never an explicit `envp`, because of the 26100 fault
  D676 item 1 records.
- **Not yet run natively.** Its unobserved checks are the NULL arguments,
  the fallback's tail comparison and the twins' wide table. The native run
  would settle them.

**What this rules out.** Quoting `ComSpec` or the command, shipping or
faking a `cmd.exe`, and routing a command to `/bin/sh`. Also giving a
`_popen` child the CRT descriptor table, and treating a `_P_WAIT` status
of -1 as a failure.
