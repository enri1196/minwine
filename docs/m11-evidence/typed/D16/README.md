# Native run D16 of the typing work

Run 52187753115 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit edff1e60a of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: what oleaut32 does with a default property that fails and has put an object in its result (`failed-invoke`).
Both widths answer alike, and pass every check of `m11_typed_oleaut32`:

- `VariantChangeType` clears the result, so that the object is released, and is `DISP_E_TYPEMISMATCH`
  whatever `Invoke` answered.
- `VarAdd` and `VarCmp` do not release it, and give `Invoke`'s own answer. They do not hold the object with the
  default property for the call either.
