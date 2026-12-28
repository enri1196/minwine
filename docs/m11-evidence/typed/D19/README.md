# Native run D19 of the typing work

Run 52260592581 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit fc5a8db6f of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: which of two operands is asked for its default property, and when (`pairs`: eleven values beside each other,
with a property that is a number, an object or a failure)? Both widths print the same:

- `VarAdd` and `VarSub` (and by run D18's answers `VarMul` and `VarDiv`) look at both types before they ask: an
  array or a record is `DISP_E_TYPEMISMATCH`, then a `VT_UNKNOWN` `DISP_E_BADVARTYPE`, then `VT_NULL` beside a
  `VT_DISPATCH` is Null, in `VarAdd` beside a string too.
- `VarCmp` refuses the same first, but asks an object beside `VT_NULL`.
- Then the left operand has its value taken, a string as a number unless it is `VarAdd`, `VarCat` or `VarCmp`; a
  failure ends it, and the right one is not asked. `VarIdiv`, `VarAnd` and `VarCat` do only this.
- `VarCat` loses the object that a property gives.
