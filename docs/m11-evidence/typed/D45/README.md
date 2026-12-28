# Native run D45 of the typing work

Run 52385505542 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 8c8d064c8 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_dwm_values`, then a probe: what does `DwmSetWindowAttribute` answer for each attribute with zeros of several
  sizes, and with several values? It ends with an exception of Windows' own at attribute 38 with the value 0x80000000;
  run D46 has the rest.
- `dwm_attrs`, again as in run D40.
