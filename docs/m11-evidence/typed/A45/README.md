# Native run A45 of the typing work

Run 52550382965 of `m11-three-games-windows.yml`, 2026-12-29, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1429: `m11_ntdll_sd_probe` and its 32-bit form, `RtlCreateAndSetSD` with SIDs that it cannot read. Three entries, of
which the first or the last has the bad SID, or a bad owner or group. The two widths answer the same.

- An entry's SID raises 0xC0000005 when it has no page, when only its header can be read, and when it is NULL, in the first
  entry as in the last. The place for the descriptor is not written.
- An owner and a group are not looked at: without a page, with the header alone and NULL the call succeeds and writes the
  place.

What the descriptor has then, and which form, the probe does not print.
