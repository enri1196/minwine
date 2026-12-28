# Native run D38 of the typing work

Run 52373089038 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 761c2d9f9 of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

`m11_typed_user32`, the test of D1499, in both widths, with what run D37 had answered: is that all of it right? All but
one part, `made-error`, which expected a child with WS_VSCROLL or WS_HSCROLL to leave the last error. It leaves 0, as a
top-level window with one does. The test and user32 follow. The process ends with 1 for that part.
