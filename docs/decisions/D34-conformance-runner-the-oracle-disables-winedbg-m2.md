# D34. Conformance runner; the oracle disables winedbg (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** —
- **Superseded by:** —

`cargo xtask conformance [case...]` runs each case under `minwine run --unsandboxed` from a fresh working directory and compares the result with the oracle's goldens. It runs in the CI guest job after `guest-progs`.

- `case.txt` gains a required `since = M<n>` key. Cases whose milestone is above `conformance::IMPLEMENTED` (2) are listed as skipped. `hello` is `since = M4`.
- `exit`, `stdout` and `stderr` are compared, or the subset named by an optional `compare` key. Lines minwine writes to stderr itself (`minwine: ...`) are dropped first. A `work/` golden tree must match the working directory.

**winedbg.** On an unhandled exception Wine starts `winedbg --auto`. It writes registers, host library addresses and the host kernel version to stdout, and that must not end up in goldens (as in D17). Deleting the `AeDebug` `Debugger` value doesn't help, because Wine falls back to winedbg. The oracle therefore sets `WINEDLLOVERRIDES=...;winedbg.exe=d`. hello's goldens are unchanged by this.

**Wine and Windows differ here.** Wine also prints "wine: Unhandled page fault on read access to ... (thread NNNN), starting debugger..." to stderr. Windows prints nothing, and the thread id depends on the order cases run in. Following Windows, `null_deref` compares `exit` and `stdout` only. The exit code matches: 5, the low byte of `0xC0000005`, since Unix statuses keep 8 bits.
