# Status

This page tracks where the project stands. The milestone definitions and
exit criteria are in [`plan.md`](plan.md), and each decision is in
[`decisions.md`](decisions.md).

## Milestones

- **M0 to M8a: done.** The runtime runs in one process with guarded direct
  guest memory, typed startup and full-status reporting, with no ring
  transport.
- **M8b (C runtime): in progress.** The math library, the msvcrt subset and
  the vcruntime and msvcp140 exports are landing. Progress is in
  [`m8b-progress.md`](m8b-progress.md).
- **M9 to M11: not started.** Windowing, input and audio (M9), graphics (M10),
  and game compatibility (M11).

## Implemented

- Persistent `C:` and `Z:` prefixes, RWX memory and W+X images (D98).
- The benchmark runner against the installed Wine and GE-Proton (D99, D101,
  D102). Runs are local under `target/bench/`; the `bench-results` branch holds
  the runs published so far.
- API targets up to M11 are declared (D100). Coverage is in
  [`api-coverage.md`](api-coverage.md) and [`../api/STATUS.md`](../api/STATUS.md).

## Open

- The programs and games for the target set are chosen once minwine can run
  them (D99).
- Separate minwine processes do not yet coordinate sharing or byte-range
  locks (D97).
