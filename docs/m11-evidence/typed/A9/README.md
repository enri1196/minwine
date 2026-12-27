# Native run A9 of the typing work

Run 52168810602 of `m11-three-games-windows.yml`, 2026-12-27, on GitHub's windows-2025 runner (Windows Server
2025), from commit 414fb4509 of `typed/a-nt`. The files are as the run made them, `SHA256SUMS` included.

`m11_advapi32_rest_probe` with more questions than in run A8. Both widths answer the same (D1421):

- `StartServiceCtrlDispatcher`: whatever the first call gets, a fault included, uses up the one try. No name is
  error 87, a name without a function or an empty name 1063.
- `LogonUserEx` leaves the token as it was, `LogonUserExExW` clears it.
- `LookupAccountSid` and `LookupAccountName`: a NULL or invalid SID is error 87, a NULL or empty name is `BUILTIN`.
  The counts are touched only for an account that was found and `*peUse` only by a success; NULL is a fault then.
