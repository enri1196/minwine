# D678. M9 Task 42 slice 3: spawn, exec, `_cwait`, `_pipe` and modules as built (amends D675 and D677)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 3 builds D676 item 7's third slice. This entry records
the choices the native runs left open, and two corrections to earlier
entries.

**What exists.**
- **Pure logic in `crates/crt`** (no_std, host-tested):
  - `spawn`: the join, the environment block, the program search with
    injected checks, and the `_pipe` mode;
  - `dosmap`: the one DOS-error → errno table, which ucrtbase's
    `lowio::errno_of` now uses.
- **ucrtbase's `process.rs`:**
  - every spawn and exec form, the `l` forms through a `variadic_list!`
    `global_asm!` thunk (D103);
  - `_cwait`, `_pipe`, `_loaddll`, `_unloaddll` and `_getdllprocaddr`;
  - the `_o_` twins of the spawn and exec forms, of `_cwait` and of
    `_pipe`, running the shared core on the OS state (D154).
- **Aliases.** The module twins and `_o__execute_onexit_table` touch no CRT
  state, so they are `exports.def` aliases of the plain names.
- **The OS state's environment tables** (`startup.rs`, D676 item 3):
  - the narrow table is built on first use from a copy of the process
    block taken at `DLL_PROCESS_ATTACH`;
  - the wide table is built from the live environment on first use.
- **Scope.** The 38 ucrtbase rows D674 item 1 retargets are `plan ... M9`
  lines in `api/scope.txt`, and the set rows follow their host. The ledger
  is regenerated (errors 0).
- **T42 now:** 16 rows tested, 104 partial, 20 missing. The missing rows
  are slice 4's.

**1. The search** (D675 item 6, the edges).
- **Separators.** `:` counts as a separator beside `\` and `/`, so a
  drive-relative name is not searched on `PATH`.
- **Extensions.**
  - A trailing `.` counts as an extension.
  - A name with an extension is started as given.
  - A name without one is tried with `.com`, `.exe`, `.bat` and `.cmd`,
    in that order.
- **Missing programs.** A directory counts as missing. The `PATH` walk
  goes on while the errno would be `ENOENT`, and the result is the last
  error: 2 when nothing is found.
- **Which table.** `PATH` and `SystemRoot` are read from the calling
  state's table of the caller's width: narrow forms read the narrow
  table, wide forms the wide one, as `system` does (D676 item 2).

**2. The block and the command line.**
- **The `=` strings.** Every `=`-prefixed string of the process block, at
  most 64, is copied first in block order, then the list, then
  `SystemRoot` if the list lacks it (D676 item 6).
- **An entry without `=` anywhere** is refused before `CreateProcessW`,
  with `_doserrno` 87 and `EINVAL`, without the handler. That is r2's
  result, which on 26100 comes from CreateProcess.
- **A line over 32,766 units** is refused before `CreateProcessW` with
  206 and `ENOENT` (r2 `errno-long`).

**3. Results.**
- **`GetLastError` after a failure** is the Win32 error itself. 26100's
  UCRT often leaves 6 (D675 item 7); the case masks it. After a success
  the caller's value is restored, matching r3's `gle=0`.
- **`_cwait`.** A failed wait writes -1 to `*termstat` (r3's 0xffffffff).
- **`_pipe`** sets `pfds` to -1, -1 before the mode check.
- **The errno table** adds 206 → `ENOENT`, 10 → `E2BIG`, and 11 and
  188–202 → `ENOEXEC`. A file call that fails with 206 now sets `ENOENT`
  where it set `EINVAL`. That follows the same Windows table.

**4. The descriptor table a spawn passes.**
- **Its size** is max(64, highest descriptor in use + 1) entries, at most
  7,281.
- **`_P_DETACH`** passes descriptors 0 to 2 as closed. r3's detached child
  printed nothing, so it had no inherited output descriptor. minwine's
  `CreateProcessW` itself still gives such a child its standard handles.

**5. `FNOINHERIT` (amends D677 item 5).**
- **Where lowio sets it.** lowio now defines `FNOINHERIT` (0x10). It is
  set by `_pipe`, by `_open`/`_sopen` with `_O_NOINHERIT`, and by
  `_open_osfhandle` with `_O_NOINHERIT`.
- **What a spawn passes.** Such a descriptor goes as flag 0 with handle -1.
- **The child.** It still does not install the bit (`KEPT` is unchanged).

**6. Modules (corrects D675 item 8).**
- **Where 26100 faulted.** The access violation in r2 and r3 came after
  `dll-proc-both`. That is the next step, `_getdllprocaddr` with a NULL
  name and ordinal -1, not a bad module handle. The bad-handle step never
  ran.
- **What minwine returns.** It returns NULL for a NULL name with an
  ordinal outside 0 to 65,535 (including -1), where 26100 faults.

**7. The case `m9_crtproc`.**
- **What it runs.** It compiles the probe in and runs it as a child with
  run.ps1's handles.
- **What it compares.** 598 lines of 13 families against r3, embedded
  verbatim and kept equal to the filed file by nt-layer's
  `the_crtproc_case_embeds_r3`.
- **Other checks.** It self-checks the `l` forms the probe never calls. It
  prints the new `wenvdrive` family (D676 item 1: the `envp` cases with
  `=C:` set) for the native run to settle.
- **The differences it names, each skipped or masked on both sides:**
  - slice 4's names;
  - the 26100 envp faults (D676 item 1), and the variables they left
    behind;
  - batch targets (D676 item 5);
  - the trailing-dot module name (the loader's normalisation, not the
    CRT's);
  - `pipe-full` and the `_pipe` twin's `EMFILE`: the NT layer's
    4,096-handle limit is reached first (1450), and
    `GetProcessHandleCount` is absent;
  - `FreeLibrary(NULL)`'s 6 against 26100's 126 (kernelbase);
  - the `dll` fault above;
  - environment counts above 24;
  - `GetLastError` after a failure.
- **Partial rows.** Each partial row's limit is one of these.
