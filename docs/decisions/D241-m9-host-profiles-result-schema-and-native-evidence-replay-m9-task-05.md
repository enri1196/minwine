# D241. M9 host profiles, result schema and native evidence replay (M9 Task 05)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D317, D470
- **Superseded by:** —

M9 cases declare the host profiles they are valid under in `case.txt`
(`profiles`, `release-profiles`, `windows-evidence`), and `cargo xtask m9-check
--profile <name>` runs one profile and writes `results.json`
(`minwine-m9-results/1`) and `environment.json` (`minwine-m9-environment/1`).
Each result is one of `pass`, `fail`, `timeout`, `error`, `skip-feature-absent`
or `not-run`. A result that a release needs and that did not pass makes the
verdict `incomplete`, which is never a pass and fails the command.

**Context.** Plan Task 05 asks for explicit profiles, versioned machine-readable
results, environment manifests, and a guarantee that missing displays, devices
or Windows runs cannot be mislabelled as passing (`docs/m9-validation-matrix.md`
§3.1). xtask takes no new dependency (D10), so the JSON is written by a small
renderer whose output depends only on its inputs.

**Consequences.**
- `conformance` is unchanged in what it selects and compares (`IMPLEMENTED`
  stays 8). Its runner now starts minwine in a process group of its own and
  treats a process left in that group as a leak, killed by exact PID, as well as
  one left in the work directory.
- `nested-wayland` starts cosmic-comp (D238) only with `--start-compositor`, in
  an owned `XDG_RUNTIME_DIR` with X11 and the session bus removed; otherwise the
  profile is absent. The first such run must still be on a spare VT or session.
- `physical-desktop` runs only with `--allow-physical-desktop`. The harness never
  injects input and never captures a display.
- `audio-loopback` stays absent until an owned PipeWire instance exists (Task 31).
- `native-windows` never executes here. It replays a recorded run whose folder
  under `docs/m9-evidence/` has `SHA256SUMS`, an OS build capture and an
  `observation.txt` (`minwine-m9-observation/1`); inconsistent evidence is an
  `error`.
- `cargo xtask targets` validates `tests/targets/manifest.txt`; a `selected`
  entry needs a recorded D entry, so the target set still grows only through D
  entries (D99).

**Rules out.** Counting a skipped, absent or not-run profile as a pass;
manufacturing a native Windows result; starting a compositor or audio sink in
the user's session without an explicit flag.

Evidence: `docs/m9-implementation-tasks.md` Task 05 execution record.
