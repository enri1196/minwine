# D851. Guest diagnostics fit a game run: 4096 lines, a host variable, repeats dropped, and Steam's notices folded (amends D804)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Guest diagnostics (`MinwineLog`, printed as
`minwine[guest]: ...`) stop at 4096 lines per process instead of 64. The
host environment variable `MINWINE_GUEST_LOG_LIMIT=<n>` sets the limit, and
`0` removes it. A message whose text is identical to one already printed is
dropped and not counted. The line that ends the output says how many lines
were printed, how many repeats were dropped, and names the variable. The
Steam layer's D804 notices name all the variables one call put back in one
line. The user asked for the limit to be fixed on 2026-12-13.

## Why

The cap of 64 came from D67 (now superseded by D89, in
`docs/decisions/archive/`), when the guest was untrusted and its output had
to be bounded against a hostile process. D89 removed the sandbox; the cap
stayed. In a run of The Last of Us Part I under `--steam`, about 30 of the 64
lines were D804 notices, one per host variable the Steam client changed
(`steam: the client changed the host environment's NAME; put back (D804)`).
The game's last messages, the most useful ones, were dropped.

## The rules

- **The default limit is 4096 lines** (`nt_layer::diag::DEFAULT_LIMIT`).
  It is the bound D745 already uses for distinct lookup misses. A game run
  produces tens to a few hundred distinct diagnostics, so the limit is not
  reached in normal use. It still stops a runaway loop whose messages
  differ (a counter, an address) after at most about 2 MiB of stderr
  (4096 lines of at most 512 bytes, `MinwineLog`'s bound, D66). A loop that
  repeats one message costs nothing, by the next rule.
- **Repeats are dropped and not counted.** The broker keeps a 64-bit hash
  of each printed line's sanitized text (`DefaultHasher::new`, fixed keys)
  and drops a message whose hash it has seen. At most 65,536 hashes are kept
  (`MAX_REMEMBERED`, about 0.5 MiB), which bounds the memory when there is
  no limit; a message past that bound is printed but not remembered. Two
  different texts with the same hash would drop the second; at 64 bits that
  is not a practical concern.
- **No summary at process exit.** The repeat count goes in the closing
  "suppressed" line instead:
  `(further guest messages suppressed after N lines and M repeats;
  MINWINE_GUEST_LOG_LIMIT raises the limit, 0 removes it)`. A summary at exit
  would need an exit hook in the NT layer that runs on every path out of a
  process. A run that never reaches the limit therefore does not report its
  repeats.
- **The variable** is read by the runtime when it builds a process's NT
  layer (`runtime::nt_layer` and `run_child`), the way D745 and
  `MINWINE_VULKAN_GATE_COUNTS` are read in the runtime. The runtime hands
  the value to `Diagnostics::with_limit`; the NT layer only parses
  (`nt_layer::diag::parse_limit`). Unset or empty is the default. A value
  that is not a decimal `u32` keeps the default and prints one line saying
  so. That line, like D537's lock diagnostic (`line_writer`), is not
  counted.
- **D804's notices, folded** (amends D804's "Each name put back is logged
  once"). `Engine::call` takes the names `restore_environment` returns,
  keeps those not reported before (still once per name per process) and
  logs them in one line:
  `steam: the client changed the host environment's A, B, C; put back
  (D804)`. A line that would pass 512 bytes (`MinwineLog`'s bound, past
  which the runtime cuts a message) is split between names, so no name is
  cut.

## Consequences

- Conformance comparisons are unchanged: `xtask conformance` drops every
  `minwine[guest]: ` line from stderr before it compares (D66,
  `guest_stderr`). `stderr-has` still matches a repeated line, because the
  first occurrence is printed. No golden, case file or xtask check names
  the suppression text or the 64.
- D745's entry gives the 64-message cap as one reason for a separate file.
  That reason was valid when it was recorded; the file stays.
- `docs/abi.md` (`MinwineLog`) and `docs/status.md` state the new rules.

## Ruled out

- Keeping a per-process cap of 64 and only removing the Steam notices: any
  verbose DLL could still use up the budget.
- No limit by default: one loop with varying text could fill a log file
  or a terminal without bound.
- Storing the texts instead of their hashes: up to 512 bytes per message
  instead of 8.
