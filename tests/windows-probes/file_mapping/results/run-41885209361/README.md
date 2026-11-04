# File-mapping probe, GitHub Actions run 41885209361

Raw output of `tests/windows-probes/file_mapping/probe.c` on real Windows, from
one manual dispatch of `.github/workflows/file-mapping-probe.yml` at commit
`e15e9ca13b6f293fe83d17c358fa6b7826a67019` (the `source.txt` of both jobs). The
probe source's SHA-256 there is `8CBDE5C5…50917` in both, which is the
committed `probe.c` with CRLF line ends, as the runners check it out.

This is evidence for D170's "Windows checks (question 2)". It is not a gate
and not a golden: nothing builds or runs from this directory, and no test reads
it. The review of these results is the draft decision D173 in
`docs/decisions.md`.

| directory | runner image | OS | build | ntdll | compiler |
|---|---|---|---|---|---|
| `windows-latest/` | win25-vs2026 20261030.294.1 | Windows Server 2025 Datacenter (24H2) | 26100.33674 | 10.0.26100.33648 | cl 19.51.36260 |
| `windows-2022/` | win22 20261026.347.1 | Windows Server 2022 Datacenter (21H2) | 20348.5761 | 10.0.20348.5622 | cl 19.44.35229 |

Both jobs exited 0 (`probe-exit.txt`), wrote nothing to stderr, and printed
829 lines ending `END groups=25 nonzero=0`: every check group's child process
exited 0.

## Files

- `windows-*/`: the artifact's text files, byte for byte as uploaded (CRLF
  line ends). `SHA256SUMS` is the workflow's own list and is kept unchanged.
  It also names `probe.exe`, which is deliberately not in the repository, so
  `sha256sum -c SHA256SUMS` reports that one file missing and every other
  file `OK`.
- `normalised/windows-2022.txt`, `normalised/windows-latest.txt`: each
  `probe-stdout.txt` with LF line ends, absolute addresses (`base=`, `ret=`,
  `q.base=`, `q.alloc=`, `addr_in=` values of 0x100000 or more) replaced by
  `P`, and the non-zero `ret=` handle values of `CreateFileMappingW` and
  `OpenFileMappingW` lines replaced by `H`. Nothing else is changed.
- `normalised/diff.txt`: `diff -U0` of the two normalised files. 25 `CHECK`
  lines differ (plus the `INFO os` build line); D173 explains each.
- `normalised/protect-matrix.txt`: the 256 `3.protect` lines condensed into
  one row per section and view protection. Identical on both kernels.
