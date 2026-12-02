# D57. No console object (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** D665
- **Superseded by:** —

Plan §4.4 leaves the console open. minwine has none: the process behaves as a Windows process without a console, with its std handles redirected (the oracle's std handles are files too, D61).

- `CON`, `CONIN$` and `CONOUT$` fail with `ERROR_INVALID_HANDLE` (`STATUS_INVALID_HANDLE`).
- The console calls fail as under the oracle without a console, probed one by one: most with `ERROR_INVALID_HANDLE`; the code-page and title calls (`Get`/`SetConsoleCP`, `Get`/`SetConsoleOutputCP`, `Get`/`SetConsoleTitle`) and `GenerateConsoleCtrlEvent` return 0 with `ERROR_INVALID_ACCESS`; `AttachConsole` with `ERROR_ACCESS_DENIED`; `CreateConsoleScreenBuffer` returns `INVALID_HANDLE_VALUE`; `FreeConsole` succeeds; `AllocConsole` fails with `ERROR_ACCESS_DENIED` (no terminal window is made).
- `SetConsoleCtrlHandler` keeps its list, though no control event ever arrives; removing a handler that is not there is `ERROR_INVALID_PARAMETER`.
- The undocumented console-host internals (IME, OS/2, VDM, fonts, palette, NLS mode) are `wontfix` in `api/scope.txt`.
