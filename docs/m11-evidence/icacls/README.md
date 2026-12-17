# Native runs of m11_icacls_probe (icacls.exe, D951)

Each run of `.github/workflows/m11-three-games-windows.yml` with
`-f probes=m11_icacls_probe` is filed unedited under its run id, with the
workflow's own SHA256SUMS lines for those files.

- `run-50122810967/` (8361865b): the probe on Windows Server 2025, as an
  elevated administrator (RID 500), exit 0. It prints LookupAccountSidW over
  the well-known SIDs and LookupAccountNameW over a list of names
  (`names.*`), ConvertStringSidToSidW and ConvertSidToStringSidW
  (`sidstr.*`), descriptor strings written back (`sddl.*`), and 600-odd
  icacls.exe runs (`case.*`): each command line, exit code, stdout and
  stderr line with its line end, and the descriptors left as SDDL. Paths,
  the machine's and user's names and the machine's SIDs are printed as
  tokens (`<B>` for `C:\ProgramData\MinwineIcacls`, `<PD>`, `<T>`, `<U>`,
  `<USER>`, `<COMPUTER>`, `S-1-5-21-<M>`). D951's rules come from it;
  `cargo test -p acl-text` replays its grant, deny, remove, trustee and
  command-line cases.
