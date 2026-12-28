# Native run D15 of the typing work

Run 52184841496 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 3602f8219 of `typed/d-com-gui`. The files are as the run made them, `SHA256SUMS` included.

Asked: does Windows' oleaut32 pass the test of what the typing of VARIANTs, arrays and BSTRs found, and four questions
that run D12 left. Both widths answer alike, and pass every check up to the last part's end:

- `VarBstrCmp` with locale 0 counts an odd last byte: three bytes are more than the two they start with, one byte is
  more than none and less than a unit that starts with it (`odd-texts`). In English it does not count.
- `SafeArrayPutElement` in an array without data is `E_INVALIDARG` (`without-data`).
- A text whose out-parameter is a bad address is lost: `VarBstrCat` and `VariantChangeType` make it first
  (`bad-places`, "nothing-lost: no"). So are locks when two threads take them at once (`lock-race`).
- After `SysReAllocString` in a variable that is read only has crashed, the test's look at the old text ends the
  process: the old text is freed before the new one is stored. The test asks that of ours alone since.
