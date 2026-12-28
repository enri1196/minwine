# Native run D43 of the typing work

Run 52383746399 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit ab69d3e54 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_d3dreflect_shaders`, the probe with all sources corrected, in both widths: no failure. The shaders in
  `tests/guest-progs/m11_d3dreflect_shaders.h` are those that Microsoft's compiler made in this run, and the answers in
  it are Windows'. The probe ends with an exception of Windows' own, as in run D42.
- `m11_typed_small`, the test of D1506, in both widths: no failure.
