# D1612. `minwine run --cwd` starts a program in a given host directory

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `minwine run --cwd DIR` starts the program with the host directory
`DIR` as its current directory, under its ordinary DOS name (`Z:\...`, or
`C:\...` inside the prefix). A relative `DIR` counts from minwine's own
directory. Without the option the exe's directory stays the current directory.

**Context.** Steam's install-script step passes a path relative to the directory
it starts the tool in (D1611). `--work-dir` does something else: it maps a
directory as `C:\work`.

**Consequences.**
- `--cwd` and `--work-dir` together are an error, since both name the initial
  directory. A `DIR` that is no directory is an error.
- Only the install-script step uses it. A game that Steam starts keeps its exe's
  directory.
- That Steam starts the tool in its client folder is inferred: a log of Valve's
  program from a run under Proton lies there, and the script's relative path
  leads there.
