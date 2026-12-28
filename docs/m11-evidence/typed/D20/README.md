# Native run D20 of the typing work

Run 52261537163 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 332a11bff of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: does Windows pass `operands` and `pairs`, now that they are checks, and what is beside an object whose default
property is a DECIMAL (`beside-decimal`)? Both widths pass every check and print the same:

- A string beside the object is a DECIMAL when the property is one, on either side.
- `VarAdd`, `VarSub`, `VarMul` and `VarDiv` refuse an error (`DISP_E_TYPEMISMATCH`) and an integer that Basic has not
  (`DISP_E_BADVARTYPE`) on either side before the object is asked. `VarCmp` refuses the integers so, not the error.
- The other functions refuse an error on the left before they ask, and one on the right after.
