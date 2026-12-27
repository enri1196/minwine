# D745. A lookup-miss log: every failed procedure lookup named, in a file the host environment names (amends D735)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D1416
- **Superseded by:** —

**Decision.** Every failed procedure lookup in a loaded module is named,
for every DLL, in the *lookup-miss log*: a file named by the host
environment variable `MINWINE_LOOKUP_MISSES`. When the variable is unset
or empty nothing is written, anywhere. The log is minwine's diagnostic
(D66): the program sees exactly what it saw before, NULL from
`GetProcAddress` with `ERROR_PROC_NOT_FOUND` or `ERROR_INVALID_ORDINAL`
(D54). D735's stderr line for a lookup in an absent DLL moves into this
log (amending D735). `cargo xtask targets run` sets the variable for every
run and keeps the log in the run's directory. Decided by the user on
2026-12-07: name every failed lookup, for all DLLs, by `dll!name` or
`dll!#ordinal`, without changing any program's captured output.

**Why.** Before this entry only a lookup in an absent DLL was named
(D735). A lookup that failed in a DLL minwine ships but implements in part
(gdiplus, wininet, crypt32, wintrust, ...) showed nothing, so a run that
stopped on a delay-loaded import ended with a bare `unhandled exception
0xC06D007F` (SumatraPDF's `GdipCreatePen1`,
`docs/m9-evidence/task46-gdiplus/README.md`, which needed a temporary
build to name it).

**Why not stderr.** The D54 thunk line and D735's line reach the host
process's stderr through `MinwineLog` as `minwine[guest]: ...` lines
(`crates/nt-layer/src/diag.rs`, D66). Lookups that fail are ordinary:
programs probe optional functions with `GetProcAddress` (CRTs and
runtimes probe newer kernel32 and API-set functions, SumatraPDF probes
dozens), and Windows writes nothing for them. Putting a line per miss on
stderr would:
- spend the per-process cap of 64 guest messages (`MAX_MESSAGES`, D66)
  on probes, so the line that names a real stop (the D54 thunk line,
  which runs are judged by) could be suppressed;
- change raw stderr, which the conformance runner's `stderr-has` and
  `stderr-lacks` and the target runner's `stderr-line` and
  `stderr-count` checks read as minwine wrote it (only the golden
  comparison drops `minwine[guest]: ` lines first);
- show a user running a program in a terminal lines that are not errors.

A file named by the host environment has none of these effects, and
being off by default it cannot change a run that does not ask for it.
A `minwine run` option was not taken: the variable reaches child
processes unchanged (`CreateProcess` passes the host environment to
`minwine-child`, `crates/runtime/src/launch.rs`), and an option would
need its own channel to them.

**The log.**
- What is named: every `LdrGetProcedureAddress` that fails because the
  export is missing (`STATUS_PROCEDURE_NOT_FOUND` or
  `STATUS_ORDINAL_NOT_FOUND`), whoever asks: `GetProcAddress`, ntdll's
  delay-load resolution (`LdrResolveDelayLoadedAPI`, D667), a program's
  own `__delayLoadHelper2` (through `GetProcAddress`), and a forwarder
  chain that ends in a missing export or is too deep. The DLL named is
  the one whose export table lacked the symbol (a forwarder's target, when
  the lookup was forwarded). A lookup with a handle that is no loaded
  module names no DLL and is not logged; nor is a static import bound to
  a D54 thunk (it is named on stderr if called, as before).
- The line: `pid <host process id>: <dll>!<name>`, or
  `<dll>!#<ordinal>`, and ` (absent DLL, D735)` after it for a DLL of
  `docs/absent-dlls.txt` (` (forwarder chain too deep)` for that
  failure). `minwine run --help` names the variable. Names are sanitized as D66's lines are (control
  characters escaped), so a line cannot be forged.
- Each distinct `dll!symbol` is written once per process, in the order of
  its first miss, so a program probing in a loop does not grow the file.
  After 4,096 distinct misses one line, `pid <n>: further lookup misses
  not logged`, ends that process's part.
- The file is opened at the first miss, created if missing, in append
  mode; each line is a single write, so the processes of one run (a
  program and its children, each inheriting the variable) share one file
  without interleaving inside a line. A relative path is taken from
  minwine's working directory at the first miss. A file that cannot be
  opened is reported once on stderr (`minwine[guest]: MINWINE_LOOKUP_MISSES
  ...`), only when the variable is set, and nothing else is written.
- The writes happen in the runtime, outside the NT layer's lock (D95),
  under the loader lock that the lookup already holds.

**Target runs.** `cargo xtask targets run` sets `MINWINE_LOOKUP_MISSES`
to `<run>/lookup-misses` for each `[run]` section's program and
`<run>/launched-lookup-misses` for a `launch` step's program, both
absolute, under any engine (Wine and Proton ignore the variable), and
names an existing file in `result.json` (`lookup_misses`,
`launched_lookup_misses`). The run's last named miss before an
`unhandled exception 0xC06D007F` is then the delay-load import that
stopped it.

**D735 amended.** D735's "Semantics" said a lookup in an absent DLL
writes `<dll>!<name> was looked up in an absent DLL (D735): not found` to
stderr. That line now goes to the lookup-miss log as
`<dll>!<name> (absent DLL, D735)`, with every other miss, and with the
variable unset it is not written: a lookup in an absent DLL is as quiet as
on Windows. Its static imports, delay loads and `GetProcAddress` answers
are unchanged.

**Proof that captured output is unchanged.** With the variable unset no
code path writes anything new, and the D735 line leaves stderr. The full
corpus (`cargo xtask conformance --corpus`) and the cases touched by
this follow-up pass unchanged against their goldens. The case
`t46_lookup_misses` (`tests/guest-progs/t46_lookup_misses.c`, self-checking)
runs with `host-env = MINWINE_LOOKUP_MISSES=lookup-misses`: it makes misses
by name and ordinal in kernel32, in an absent DLL and twice in a row, reads
the log from `C:\work`, checks each named line and that a repeated miss is
not written again, and its case has `stderr-lacks` for the lines that used
to reach stderr. The runtime's unit tests check the line text, the
deduplication, the cap and the sanitizing.

**What this rules out.** A line per failed lookup on stderr or in any
captured stream; logging lookups that succeed; changing a program's
`GetProcAddress` answer or last error; a default-on log file in the
prefix.
