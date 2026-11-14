# Status

This page tracks where the project stands. The milestone definitions and
exit criteria are in [`plan.md`](plan.md), and each decision is in
[`decisions/`](decisions/README.md).

## Milestones

- **M0 to M8: done.** The runtime runs in one process with guarded direct
  guest memory, typed startup and full-status reporting, with no ring
  transport.
- **M9 in progress.** Tasks 02 and 03 are done; Task 04 (first real window) is
  in progress, waiting on a native Windows run. Windowing, input and audio
  (rest of M9), graphics (M10), and game compatibility (M11) are not started.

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
- Share modes, delete-on-close, the delete disposition and the replace check
  of a rename coordinate across minwine processes in one prefix through its
  share catalog (D293, D295, M9 Task 15 step 4); byte-range locks do too
  (D289, step 3). A directory with a file open inside can still be renamed
  (D293).
