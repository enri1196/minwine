# Native run A22 of the typing work

Run 52263261089 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from commit bcb7bc76c of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_ntdll_state` and `m11_wow64_ntdll_state` (D1426) pass every check but `handler.query-value` in both widths: when
a variable's value faults in the program's buffer, a handler that waits for another thread which looks a variable up
waits for ever, so Windows writes the value while it holds the PEB's lock. `m11_ntdll_state_probe` and its 32-bit
form say how each call ends when one of its pointers is bad, and what may be done to the heaps while
`RtlEnumProcessHeaps` calls back or `RtlValidateProcessHeaps` waits for a held heap.
