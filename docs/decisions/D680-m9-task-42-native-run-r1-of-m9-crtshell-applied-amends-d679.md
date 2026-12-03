# D680. M9 Task 42: native run r1 of m9_crtshell applied (amends D679)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run r1 of `m9_crtshell` failed two checks. It ran as
run 47096371227, on windows-2025, build 10.0.26100.33828, built from
33af7c1f. Its output is filed as
`docs/m9-evidence/task42-crtshell-case-r1-windows/`. The families
`interp`, `popen` and `twins` passed natively. This entry applies the two
failures.

**1. `_popen` falls back to `cmd.exe` only when `ComSpec` is unset.**
- **What r1 observed.** With a copy of the program named `cmd.exe` on
  `PATH`, `system` and `_wsystem` found and ran it both with `ComSpec`
  unset and with `ComSpec` naming a missing file. `_popen` found it only
  with `ComSpec` unset. With the missing `ComSpec` it returned NULL.
  Probe run r2 had already shown the same result
  (`nocomspec-missing-popen`: NULL, `EBADF`, the handler, with the
  runner's real `cmd.exe` on `PATH`).
- **What this corrects.** D679 item 1 gave `_popen` the same fallback as
  `system`. ucrtbase's `interpret` now takes `retry`. `system` and
  `_wsystem` pass true, and `_popen` and `_wpopen` pass false: a
  `ComSpec` that fails to start is `_popen`'s result (NULL, `EBADF`, the
  handler).

**2. When 26100 makes the wide environment tables is not settled.**
- **The failed check.** In the `osnone` child, `SetEnvironmentVariableW`
  set `ComSpec` after the child had called `_o__wsystem` and
  `_o__wpopen`. After that, `_wsystem` did not run the new `ComSpec`.
  r3's `sysenv-setenv` had run it, in a child that made no other CRT call
  first.
- **What the earlier runs show.** r3's `twins-_o__wsystem` ran the
  runner's `cmd.exe` after `_wputenv`. D676 item 3's "made from the
  process environment on first use" fits `osenv-getenv`, but not these
  two.
- **The likely model, not confirmed.** The first wide-table call of
  either state makes both states' wide tables.
- **What the case checks now.** The `sysenv-setenv` checks moved to their
  own fresh child (`split`), which reproduces r3's order exactly. No check
  asserts a wide table made after another state's wide call.
- **What stays.** minwine keeps D678's tables. The point is a named limit
  of the `_o__wsystem` and `_o__wpopen` rows (the close-out lists it).
