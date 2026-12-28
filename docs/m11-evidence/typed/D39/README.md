# Native run D39 of the typing work

Run 52380236111 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit efbbdc013 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_typed_user32`, the test of D1499, in both widths: is all of it right now? Yes, no failure.
- `m11_typed_small`, the test of D1506, in both widths: what do D3DReflect, dwmapi, winspool, xinput, uiautomationcore,
  usp10 and msacm32 answer to arguments that are wrong, and D3DReflect to a container that claims more than it has?
  The answers are in D1506. Two parts end with an exception of Windows' own: `reflect-claims`, at a type that is in
  itself (the stack), and in 32 bits `bad-arguments`, at `GetPrinter` with the handle 8.
- `m11_d3dreflect` (D807), in both widths, its first native run: four expectations were wrong. They were the answers
  for a buffer that is no container, for no place and for another interface, and that the place is cleared. The rest,
  so the layouts that D807 inferred, is right.
