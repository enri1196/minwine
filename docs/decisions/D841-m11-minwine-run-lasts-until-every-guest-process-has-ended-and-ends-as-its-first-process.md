# D841. M11: `minwine run` lasts until every guest process has ended, and ends as its first process

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The process `minwine run` starts stays until the last guest process of the
run has ended, and then exits with the first guest process's exit code, or
is ended by its signal. A launcher that starts the game and exits no
longer ends the run while the game plays, so Steam (through
`steam-compat`), a shell or a test harness sees the game's lifetime, as
Proton's session does.

**How** (`crates/sys/src/supervise.rs`, called first in the CLI's `run`):
- While the process still has one thread, it makes itself a child
  subreaper (`PR_SET_CHILD_SUBREAPER`) and forks. The child (the root)
  runs everything `minwine run` did before; it gets `SIGKILL` if its
  supervisor dies (`PR_SET_PDEATHSIG`), as killing `minwine run` killed
  the program before.
- The supervisor reaps the root, then every child it has; descendants are
  reparented to it as their parents end. It waits while any child runs the
  private child entry (`minwine-child`, D278), the executable every guest
  process but the root runs (`/proc/<pid>/exe`). It wakes on `SIGCHLD`
  (a `signalfd`) and at least once a second.
- `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT` sent to the supervisor alone
  are passed to the root while it runs, then to the guest children; one
  the kernel sent (a terminal's `^C`, a hangup) already reached the whole
  foreground group and is not passed again.
- If the fork fails, the run goes on unsupervised and says so on stderr.

**Long-lived and detached processes.** A guest process that never ends (a
helper, a detached process, a second program) keeps the run open, as it
keeps a Proton session open; it is ended by ending the run (a signal to
`minwine run`, which passes it on). Host processes that are not guest
processes, such as a new console's terminal (D655) and its
`minwine console-relay`, are reaped when they end but not waited for.
Windows itself has no such rule: a program's processes are independent,
and neither `cmd.exe` nor Wine's `wine` waits for children. This is a rule
of minwine's host command, not something a program sees.

**Measured.** `tests/guest-progs/m11_run_waits.c` starts itself as a child
that waits 1 s and exits with 9, and exits with 3 at once. `minwine run`
of it (release, a private prefix, its stdout to a file) returned after
1.01 s with 3, three runs out of three, the file holding the child's
line. It has no conformance case: Wine's golden ends with the root's line.

**Tests.** `sys`'s `supervise` test (its own process, `harness = false`):
the root's code, an orphan that counts waited for (0.6 s), one that does
not count not waited for, the root's signal, a `SIGTERM` to the supervisor
passed to the root. The CLI's run test now finds the guest in `minwine
run`'s one child, the root, and still checks that the root starts no
runtime child (the single-process runtime) and that a `SIGTERM` to
`minwine run` ends it with that signal. Conformance cases that start processes
(`m9_createprocess`, `m9_childpipe`, `m9_crtproc`, `m9_inherit_native`,
`m9_stdinherit`, `m9_console`) pass.

**Rules out.** Killing remaining guest processes when the root ends, and a
wineserver-like process that outlives the run.
