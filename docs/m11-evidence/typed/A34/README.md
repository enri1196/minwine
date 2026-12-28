# Native run A34 of the typing work

Run 52347262135 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1427: **`m11_ntdll_pool`**, **`m11_ntdll_threads`** and their 32-bit forms pass all checks. New since A33 are
`wait-armed-for-same` (a wait armed again and again for the event it waits for hears each signal), the actions of a
callback asked for twice or with NULL, `CallbackMayRunLong` in other states, and the actions that fail at the
callback's return.
