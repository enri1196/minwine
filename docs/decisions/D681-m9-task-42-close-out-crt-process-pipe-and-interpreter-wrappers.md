# D681. M9 Task 42 close-out: CRT process, pipe and interpreter wrappers

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 42 is done. This entry lists what exists, the evidence,
the ledger's counts, the limits that keep rows partial, and the
follow-ups.

**1. What exists.**
- **Scope.** The 140 `crt-process` rows of ucrtbase and its
  `api-ms-win-crt-*` sets. The 76 that targeted `later` were retargeted
  to M9 by the user's decision (D674 item 1).
- **Spawn and exec.** Every form: `v`, `ve`, `vp`, `vpe`, the variadic
  `l` forms, narrow and wide. Their behaviour follows 26100 (D675, D676,
  D678):
  - the unquoted join;
  - the `envp` block with `SystemRoot` appended and the drive variables
    first;
  - the `.com`, `.exe`, `.bat`, `.cmd` search over the working directory
    and `PATH`;
  - the five modes;
  - exec that flushes every stream and ends the caller with 0, skipping
    the on-exit tables.
- **Other wrappers.** `_cwait`, `_pipe` with its modes, `FNOINHERIT` and
  rollback, and `_loaddll`, `_unloaddll` and `_getdllprocaddr`.
- **The interpreter.** `system`, `_wsystem`, `_popen`, `_wpopen` and
  `_pclose` run whatever program `ComSpec` names, as `<ComSpec> /c
  <command>`, with UCRT's `cmd.exe` fallback on `PATH` (D679, D680). No
  command interpreter ships and nothing reaches a host shell (the user's
  decision, D674 item 2). Without one, the results are 26100's
  no-interpreter results.
- **The `_o_` twins.** Every twin runs the shared code on the OS CRT state
  (D154): its errno, `_doserrno`, invalid-parameter handler and its own
  environment tables (D676 item 3, D678).
- **Descriptor inheritance** (D674 item 7, D677). UCRT's
  `lpReserved2` table reaches a minwine child through a 144-byte
  `MinwineCreateProcess` request, bootstrap section 11 (version 6) and
  `RuntimeData`. `GetStartupInfoA/W` report it, and the child's lowio
  installs it.
- **One DOS-error → errno table.** `crt::dosmap`, used by lowio as well.

**2. Evidence.**
- **Native probe runs.** Three runs of `m9_crtproc_probe` on
  windows-2025, Windows Server 2025 10.0.26100.33828, filed under
  `docs/m9-evidence/task42-crtproc-r{1,2,3}-windows/`:
  - r1, run 47076252023;
  - r2, run 47077733406;
  - r3, run 47080069744.
- **Native case runs.** Each case below lists its native evidence; all
  three pass natively and under minwine:
  - **`m9_runtimedata`** (self-checking, D677): r1, run 47091178559.
  - **`m9_crtproc`:** 598 lines of 13 probe families compared with r3,
    plus the `l` forms (D678). r1 (47091178559) found two case defects,
    which were fixed; r2, run 47092325946, is its evidence.
  - **`m9_crtshell`:** self-checking, acting as its own interpreter
    (D679). r1 (47096371227) found two differences, applied in D680;
    r2, run 47098151984, is its evidence.
- **Host tests.** `crt::fdinherit`, `crt::spawn` and `crt::dosmap`; the
  bootstrap's round trip, truncation and corruption; the request block's
  arguments; the process parameters' `RuntimeData`.
- **Release CI.** `cargo xtask ci --release` on the final code; item 6
  gives the result.

**3. The ledger.** 140 T42 rows: 16 tested, 124 partial, 0 missing. M9's
core tier has no missing rows left. The ledger awk reports 0 errors.

**4. The limits, each named on its partial rows.**
- **Batch files.** A `.bat` or `.cmd` target fails: minwine's
  CreateProcessW gives 216, so the CRT gives `EINVAL`. On Windows,
  CreateProcess starts `cmd.exe` itself, and no `cmd.exe` ships (D676
  item 5).
- **The interpreter rows.** `system`, `_wsystem`, `_popen`, `_wpopen`,
  `_pclose` and their twins have no command interpreter unless the
  program supplies one through `ComSpec` (D674 item 2).
- **The wide environment tables.** When 26100 makes them, after another
  state's wide call, is not settled (D680 item 2). This is a limit of
  `_o__wsystem` and `_o__wpopen`.
- **`_pipe` and `_o__pipe`.** `EMFILE`'s rollback is not reached, because
  the NT layer's 4,096-handle limit stops `CreatePipe` first (1450).
- **`_unloaddll` and `_o__unloaddll`.** `FreeLibrary(NULL)` gives 6 where
  26100 gives 126 (kernelbase).
- **Accepted differences.**
  - minwine does not reproduce 26100's faults: an explicit `envp` in a
    process without drive variables (D676 item 1, confirmed by
    `m9_crtproc` r1's `wenvdrive`), and `_getdllprocaddr` with a NULL
    name and ordinal -1 (D678 item 6).
  - `GetLastError` after a failed spawn is the Win32 error, where 26100
    often leaves 6 (D678 item 3).
  - The order of an exec waiter's line and its target's line is not
    fixed natively; the case orders them.
- **`_P_DETACH`'s standard handles.** minwine's CreateProcessW still gives
  a detached child its standard handles; only the CRT table closes 0 to 2
  (D678 item 4).

**5. Follow-ups and owners.**
- **A guest command interpreter** with provenance, if a later milestone
  needs `system` without a program's own `ComSpec`. Not scheduled; the
  user's decision (D674 item 2).
- **Kernelbase.**
  - `FreeLibrary(NULL)`'s error.
  - Batch targets' error once an interpreter exists.
  - `DETACHED_PROCESS` standard handles.
- **The NT layer's handle limit** against 26100's, before `EMFILE` can
  be tested.
- **Task 47.** It reconciles the 76 retargeted rows and the `process-crt`
  rule.
- **msvcrt.dll's process names** stay POST rows; they are not Task 42's.

**6. Release CI.**
- **The run.** `cargo xtask ci --release` ran on c840ad3c, the final
  code. Every build and test step passed: 104 test results ok, none
  failed.
- **Where it stopped.** It stopped at its decisions step, because this
  entry was in the working tree before the index was regenerated.
- **The rest.** After `decisions --index`, the eleven steps that follow
  in `ci` were run one by one on the same code, and all exit 0:
  `decisions --check`, the guest-unsafe, nt-layer and platform dependency
  checks, `faudio-check`, `bench --check`, `targets --check`, the apiset,
  ctype, collation, xfrm and keyboard table checks, and
  `api-status --strict`.
- **Native check.** `m9-check --profile native-windows` passes for
  m9_crtproc, m9_crtshell and m9_runtimedata.
