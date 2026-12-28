# Native run D41 of the typing work

Run 52382745155 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit c783a079e of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_typed_small`, in both widths: no failure.
- `m11_d3dreflect_shaders`, the probe with more shaders, in both widths: it ended with an exception before anything of
  its output was written, so it says nothing. Run D42 asks again.
