# Native run A8 of the typing work

Run 52166444813 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit c7f8d5edb of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

- `m11_advapi32_races`: Windows passes all 40 checks in both widths, the new ones too: a key replaced while a call
  uses it, and the store functions beside threads that change the environment (D1421).
- `m11_advapi32_rest_probe`: when the one try of `StartServiceCtrlDispatcher` is used up, what the longer forms of
  `LogonUser` do to the token, and which NULL arguments of the account lookups are an error and which a fault. Both
  widths answer the same. Run A9 asks the same and more.
