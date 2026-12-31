# Native run B44 of the typing work

Run 52950185158 of `m11-three-games-windows.yml`, 2026-12-31, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit. The files are as the run made them, `SHA256SUMS` included. It is for
D1451, what was left of kernelbase.

`m11_kernelbase_rest2_probe` and its 32-bit twin print what `SHRegGetBoolUSValue` answers for each default when the key
or the value is not there and when the value is no Boolean, and what `RegEnumValue` and `RegEnumKeyEx` write past the
last one in the A form and with single places. A default is 0 or 1 for a missing value and comes back as it is for one
that is no Boolean; only the W forms write past the end.

`m11_kernelbase_rest` and its twin are the test itself as of that commit. `F-answers` and `C-answers` hold on Windows.
`R-answers` fails there for a binary value of one byte or none, for which the two widths and the A and W forms differ:
Windows looks at bytes that are not the value's. Those two rows are an own part of the test since (`R-short`). The own
parts are only told: Windows leaves blocks behind for a bad pointer in `FormatMessageA`, `ReadConsoleOutputW` and
`WriteConsoleOutputW`, and refuses with 122 an insert of the A form in a process whose code page is UTF-8.
