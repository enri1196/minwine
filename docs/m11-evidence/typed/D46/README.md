# Native run D46 of the typing work

Run 52385841967 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit ef117e5df of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_dwm_values`, the probe without those values: the answers for the attributes 38 to 48.
- `dwm_attrs`, with the expectations changed by runs D40 and D45: two more were wrong, both
  `DwmExtendFrameIntoClientArea` for a window that does not exist, which is `E_INVALIDARG`.
