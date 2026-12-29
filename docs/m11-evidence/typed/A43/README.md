# Native run A43 of the typing work

Run 52518990533 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1429: `m11_ntdll_security` and its 32-bit form, the parts that are about Windows' own answers. All checks pass in both
widths but one, whose test was wrong and is put right since:

- `sd.list-of-31-bytes`: `RtlQuerySecurityObject` makes 52 bytes of a header of 20 and a list of 31, and reads the byte
  behind the list too. The test had no byte there, so that Windows raised. The size was 52, as ours.
