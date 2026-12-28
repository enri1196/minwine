# Native run D22 of the typing work

Run 52270444598 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit in `source-revision.txt` of `typed/d-com-gui`. The files are as the run made them,
`SHA256SUMS` included.

Asked: which of two operands that are none is refused first (`two-refused`)? Both widths print the same, and pass the
checks of the other parts:

- `VarCmp` takes a `VT_INT` on the left alone: on the right it is `DISP_E_BADVARTYPE` beside anything.
- An integer that Basic has not is refused before a string beside it is read, in the sums.
- An error beside a string that is too large a number: `VarAdd` refuses the error, `VarSub`, `VarMul` and `VarDiv`
  the number, and the others the left one of the two.
