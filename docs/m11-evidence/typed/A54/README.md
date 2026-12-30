# Native run A54 of the typing work

Run 52780876757 of `m11-three-games-windows.yml`, 2026-12-30, on GitHub's windows-2025 runner (Windows Server
2025), from the commit of `typed/a-nt` that `source-revision.txt` names. The files are as the run made them,
`SHA256SUMS` included.

For D1432: `m11_ntdll_calls` as it was at that commit, in both widths. 151 checks pass. The part `rules` does not
end: after "rules.an-alert-before-a-change" comes a call that expects the change which was there before the alert, and it
waits for ever.

- **On Windows a change is lost with the call that an alert ended,** when the change was there before the call. minwine
  keeps it for the next call. The checks of that moved to the part `own`, which Windows is not asked about; A55 ran the rest.
