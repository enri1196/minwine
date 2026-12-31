# Native run B43 of the typing work

Run 52923301276 of `m11-three-games-windows.yml`, 2026-12-31, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit. The files are as the run made them, `SHA256SUMS` included. It is for
D1451, what was left of kernelbase.

`m11_kernelbase_rest_probe` and its 32-bit twin print what `FormatMessageW` and `FormatMessageA` make of printf
formats, escapes, line widths, sizes and places; which console functions fault and which answer 998 for a pointer that
leads nowhere, how many control handlers there can be and what a short room for a title gets; what
`SHRegGetBoolUSValue` calls true and false, which root `SHRegDeleteUSValue` deletes from under each flag; and what
`RegEnumValue` and `RegEnumKeyEx` write past the last one.
