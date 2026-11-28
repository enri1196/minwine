# D478. Expected failures in self-checking conformance cases

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A self-checking case (`oracle = no`) may list the checks it is
expected to fail, as `xfail = <id> ...` in its `case.txt`.
- The fixture prints one line per check: `check <id> pass`, or
  `check <id> fail <detail>`.
- With `xfail` present, the runner judges the case from those lines instead of
  the exit code:
  - a listed check that fails is reported as `xfail`;
  - a listed check that **passes** fails the case, with the message
    "unexpected pass: remove it from xfail";
  - an unlisted check that fails fails the case.
- The user chose this on 2026-11-26, over skip lines in fixtures.

## Context

The `m9_launcher` fixture (launcher plan phase 2, `docs/launcher-plan.md`)
checks behaviours that minwine does not support yet (D477). The alternatives
were:
- skipping those checks, which hides the moment they start to pass;
- leaving the case failing, which hides new regressions behind known failures.

"Fail visibly" (D89) favours a list that has to be shrunk by hand.

## Consequences

- `xtask/src/oracle.rs` takes the key. Each id is a word of letters, digits,
  `-` and `_`, and the same id may not be listed twice.
- A case with `xfail` whose output has no `check` line for a listed id fails
  ("xfail id never reported").
- The exit code is not part of the verdict when `xfail` is present, because the
  fixture exits with its failure count. `expect-exit` and `xfail` cannot both be
  given.
- The conformance report prints `xfail` and `unexpected-pass` counts.
- `api/status.txt` may not claim `tested` from a check that is listed in
  `xfail`.
- `xfail` applies only to minwine's profiles. Under `native-windows` it is
  ignored and the exit code decides, because Windows is the reference and
  nothing is expected to fail there. A case whose only profile is
  `native-windows` may not give `xfail`.

## Rules out

- Skip lines in fixtures standing in for unsupported behaviour.
- An expected failure that is not tied to a named check id.
- A whole-case "known failing" flag.
