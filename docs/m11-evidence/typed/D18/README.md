# Native run D18 of the typing work

Run 52260275409 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit c364871c2 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: what does each function answer to a value that is none for it (`operands`)? Both widths answer alike, and
pass the checks of the other parts:

- `VT_UNKNOWN`, whether the operand itself or what a default property gives: `VarAdd`, `VarSub`, `VarMul`,
  `VarDiv` and `VarCmp` are `DISP_E_BADVARTYPE`, all others `DISP_E_TYPEMISMATCH`.
- An array, a reference to one, a record and a NULL `VT_DISPATCH`: `DISP_E_TYPEMISMATCH`.
- `VT_NULL` beside a `VT_DISPATCH`, NULL or not, is Null in the first four, whatever the object is.
