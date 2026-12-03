# D676. M9 Task 42: native probe run r3 applied, and the build slices (amends D675)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** This entry applies run r3 of `m9_crtproc_probe` to D675's
open points and splits the rest of Task 42 into build slices.
- **The run.** Run 47080069744, windows-2025, 10.0.26100.33828, built
  from bc9d0f60. It printed 1,003 lines and exited 0, and is filed as
  `docs/m9-evidence/task42-crtproc-r3-windows/`.
- **Comparison with r2.** r3's first 702 lines equal r2's, except
  `modes-cwait-event`, which now prints its handle as `same`. Each new
  case ran in its own child.

**1. A wide or explicit `envp` with a wide environment (D675 item 3).**
- **What r3 observed.**
  - Every `_wspawnve` with a non-NULL `envp` ended its process with
    `0xC0000005`: ASCII-only, non-ASCII and empty lists alike.
  - So did a narrow `_spawnve` with an explicit `envp` once the child had
    called `_wgetenv`.
  - `envp` NULL, `_wspawnv`, and narrow `_spawnve` without a wide
    environment worked.
- **The likely cause.** The runner's environment has no `=X:` variables
  (r2 `env-parent eqvars=0`). The faulting step is UCRT's own block
  construction with a wide environment present. Copying the drive
  variables into the block is the likely part, since every interactive
  Windows session has them. That is not confirmed.
- **What minwine builds.** minwine does not reproduce a fault. It builds
  the block exactly as the narrow path does on 26100 (D675 item 3, and
  item 6 below). It copies `=X:` variables first if the process has any,
  which minwine processes do not.
- **The case's native run.** The slice-3 case runs this family natively
  with an `=C:` variable set through `SetEnvironmentVariableW`. If the
  fault remains with one, the difference is recorded as a 26100 fault
  minwine does not copy. If it goes, the drive variables are confirmed as
  the trigger.

**2. `system` with `ComSpec` (D675 item 8, corrected).**
- **r2's `ENOMEM` was the probe's own state.** It came from the
  interpreter family running in a process whose descriptor table and
  handles `pipe-full` had just exhausted. In fresh children (r3 `sysenv`)
  `system` works with `ComSpec` set by inheritance, by `_putenv` or by
  `_wputenv`.
- **How `system` runs a command.** It starts `<ComSpec> /c <command>`,
  unquoted, as `_popen` does, with the parent's std handles inherited.
  It returns the interpreter's exit code (3, 5).
- **`system(NULL)`** is 1 when `ComSpec` names an existing file.
- **Which environment each form reads.**
  - Narrow `system` reads `ComSpec` from the CRT's narrow environment.
  - `_wsystem` reads it from the wide one.
  - A variable set only with `SetEnvironmentVariableW` is invisible to
    the narrow environment created at startup. A wide environment created
    later on first use sees it (r3 `sysenv-setenv`: `system` ran the
    runner's `cmd.exe`, `_wsystem` ran the probe).
  - minwine's ucrtbase already keeps the two tables (`startup.rs`), and
    `system`/`_wsystem` read them the same way.
- **`ComSpec` naming a missing file.**
  - UCRT then searches for `cmd.exe` on `PATH` (D674 item 2). r2's fresh
    `_o_` twins found the runner's `cmd.exe` that way.
  - Under minwine no `cmd.exe` exists, so such a call is -1 with
    `ENOENT`, as when `ComSpec` is unset with an empty `PATH` (r2
    `nocomspec-unset`).

**3. The OS-mode environment (D675 item 8, the twins).**
- **`_o_system`.** It ran the runner's `cmd.exe` in every case: after
  `_wputenv`, after `SetEnvironmentVariableW` alone, and after `_wputenv`
  with the OS value restored.
- **`_o_getenv`** returned NULL for a variable set by `_putenv` and for
  one set by `SetEnvironmentVariableW`.
- **`_o__wgetenv`** saw both.
- **The model.** Each global state (D154) has its own narrow environment
  table, made at startup from the process environment, and its own wide
  table, made from the process environment on first use. `_putenv` and
  `_wputenv` change only the calling state's tables, and the process
  environment.
- **What minwine builds.**
  - The OS state gets its own narrow table, a copy taken at startup, and
    its own wide table, made on first use.
  - The `_o_` spawn, exec, `system` and `_popen` twins search and read
    `ComSpec`, `PATH` and `SystemRoot` there.
  - `envp` NULL children still inherit the process environment (D675
    item 3).
  - Further OS-mode environment exports are not Task 42 rows and are not
    added.

**4. Exec (D675 item 5, settled).**
- **What r3 observed.** Before the calling process ends, `_execv` and
  `_spawnv(_P_OVERLAY)` flush every stream: an `fopen` file's buffered
  data reaches the file, and buffered stdout arrives. The process then
  ends with exit code 0, running neither `atexit` nor `_onexit`
  handlers. The control child that exits normally runs both, `_onexit`
  first (registration order reversed), and flushes.
- **What minwine builds.** Exec starts the target. On success it flushes
  every stream and ends the process with code 0 through `exit.rs`'s
  path that skips the on-exit tables (`_exit` semantics after a flush).
  On failure it returns -1 with errno.

**5. Batch files (D675 item 6, settled).**
- **Windows.** CreateProcessW itself runs a `.bat` target, with or without
  `ComSpec` and with an empty `PATH` (r3 `batch`: exit 9 by application
  name and by command line). UCRT adds nothing.
- **minwine's CreateProcessW.** It refuses a batch target with 216
  (`ERROR_EXE_MACHINE_TYPE_MISMATCH`), the code for a file that is not an
  image, because no `cmd.exe` exists (D674 item 2). Task 42 does not
  change kernelbase's answer.
- **The CRT's result.** It maps the code (`EINVAL`, D675 item 7). The
  row limit names this.

**6. `SystemRoot` (D675 item 3, settled).** CreateProcessW and
CreateProcessA pass an explicit block unchanged (r3 `sysroot`). The
`SystemRoot` that r2's `env-explicit` and `env-empty` children saw was
therefore added by UCRT. When an `envp` lacks `SystemRoot`, UCRT appends
`SystemRoot=<the process value>` after the list. A `SYSTEMROOT=x` in the
list counts as present (compared ignoring case). minwine does the same.

**7. The build slices.** Each slice runs in an Opus/high subagent and
records its entry before its code where it decides something new. Native
case runs follow slice 3 and slice 4.
- **Slice 2: descriptor inheritance (D674 item 7, D675 item 8).**
  - **The ABI.** The 144-byte request block, flag 32, the bootstrap's
    `RUNTIME_DATA` section and version 6, and `RuntimeData` in the
    child's process parameters.
  - **Guest DLLs.** `GetStartupInfoA/W` report it, and `lowio::init`
    installs the inherited table.
  - **Other parts.** `docs/abi.md`, host tests in runtime and loader, and
    the table's encoding and decoding in `crates/crt`.
- **Slice 3: spawn, exec, `_cwait`, `_pipe` and the module helpers, with
  their `_o_` twins.**
  - **What it builds.** The `crates/crt` host logic (join, block,
    search, `_pipe` modes, errno) and the ucrtbase exports. The OS
    state's environment tables.
  - **The ledger.** The 76 rows retargeted in `api/scope.txt`, and the
    ledger regenerated.
  - **The case.** `m9_crtproc`, comparing native lines.
- **Slice 4: `system`, `_wsystem`, `_popen`, `_wpopen`, `_pclose` and
  their twins.**
  - **What it builds.** The no-`ComSpec` results, and the interpreter run
    through `ComSpec`.
  - **The case.** The fixture acts as its own interpreter.
- **Close-out.** Ledger counts, the limits, release `ci`, and the D673
  pattern.
