# Native runs of the broad API packages

`r1`: run 51923981536 of `m11-three-games-windows.yml` (input `probes` = `waves`), 2026-12-26, on GitHub's
windows-2025 runner (Windows Server 2025), from commit e81994a9 of `wp/probe-wip`.

- `r1/probes`: the output of the observation programs `m11_waves_*_probe`, both widths.
- `r1/cases`: the output of the packages' own conformance programs `m11_b_p*`, both widths, each run in a folder of its
  own. They were written to pass under minwine. A `got`/`want` line, a non-zero exit or an early end is an answer of
  Windows, not a broken run.

The files are as the run made them; `SHA256SUMS` in each folder is the run's. The run used an administrator's token.
Not run, because they would change the machine as administrator: `m11_b_p04_system_checks`, `m11_b_p05_calls`,
`m11_b_p06_user`.
