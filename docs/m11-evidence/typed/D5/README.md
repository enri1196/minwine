# Native run D5 of the typing work

Run 52157632873 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 78d3fce79 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

The self-checking tests of D1480 and D1481 as they are at the end of the work on combase: `m11_typed_com`,
`m11_typed_object` and `m11_typed_combase` say `failures: 0` in both widths. The parts that Windows' own COM does
not pass (runs D1 and D2) run only with the argument `ours`, which the workflow does not give.
