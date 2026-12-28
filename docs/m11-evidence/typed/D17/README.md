# Native run D17 of the typing work

Run 52256940612 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit 598704551 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: does Windows pass `failed-invoke`, which run D16 answered, and what do the other functions do with a default
property (`more-invokes`)? Both widths answer alike, and pass every check:

- A default property that fails: `VarNeg`, `VarCat` and `VarFormat` answer as `VarAdd` does, with `Invoke`'s own error
  and without a look at the result. `VarI4FromDisp`, `VarBstrFromDisp` and `VariantChangeType` to `VT_BOOL` and
  `VT_BSTR` clear the result and are `DISP_E_TYPEMISMATCH`. `VARIANT_NOVALUEPROP` asks nothing.
- One that gives an object (`VT_UNKNOWN`): `VarAdd` and `VarCmp` are `DISP_E_BADVARTYPE` and release it; `VarNeg`,
  `VarCat` and `VarFormat` are `DISP_E_TYPEMISMATCH` and lose it; the others are `DISP_E_TYPEMISMATCH` and release it.
- A `VT_DISPATCH` that is NULL is `DISP_E_TYPEMISMATCH` to all that were asked.
