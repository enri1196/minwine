# Native run D40 of the typing work

Run 52382102276 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 57221c31f of `typed/d-com-gui`, `seconds=450`. The files are as the run made them, `SHA256SUMS`
included.

- `m11_typed_small`, the test of D1506, in both widths, with what run D39 had answered: is it right now? In 64 bits yes.
  In 32 bits two parts end with an exception of Windows' own: `reflect-claims`, behind its last answer, at a place for
  a binding at the end of the memory, and `bad-arguments`, at a printer's handle that is none. The test asks neither
  any more.
- `m11_d3dreflect` (D807), in both widths, with the four expectations that run D39 had shown wrong: no failure.
- `dwm_attrs` (D437, D599), its first native run: `DwmSetWindowAttribute` takes more than those decisions had read from
  the documentation. Fourteen answers differ, at sizes above 4 bytes and values that no enumeration has. It ends at
  `DwmExtendFrameIntoClientArea` without margins, which raises an exception on Windows. Run D45 asks for the rules.
- `m11_d3dreflect_shaders`, then a probe: what does D3DReflect say of shaders that Microsoft's compiler makes in the
  run itself? Two sources did not compile; the compiler's messages name the runner's own folder.
