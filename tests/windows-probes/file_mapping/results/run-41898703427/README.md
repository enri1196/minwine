# File-mapping probe repeat, GitHub Actions run 41898703427

Run: https://github.com/enri1196/minwine/actions/runs/41898703427

Manual dispatch at `d8e845fa119a9b0f1f3a2d778c0381dd45f641d4`, started
2026-11-04 19:37:17 UTC; both jobs completed successfully. This repeats the
original probe from run 41885209361. It does not run minwine or the new
guest conformance programs, and is not the corrected/expanded probe.

| directory | artifact ID | OS build | ntdll version | exit |
|---|---:|---:|---|---:|
| windows-latest | 13357461630 | Server 2025, 26100 | 10.0.26100.33648 | 0 |
| windows-2022 | 13356343627 | Server 2022, 20348 | 10.0.20348.5622 | 0 |

Both source files identify commit `d8e845f` and probe SHA-256
`8CBDE5C51193931D0BB380EA3BB88015EA020DB46CC1ABAD29D462E6E5E50917`,
identical to the prior run's probe hash (the runners use CRLF source).
Runner images are unchanged: `win25-vs2026 20261030.294.1` and
`win22 20261026.347.1`.

All nine uploaded hashes per artifact were verified, including `probe.exe`,
before archiving the text files byte for byte. The executable remains only
in the local download under `target/m8b/task17/run-41898703427/`; it is not
copied into the repository. The original `SHA256SUMS` still lists it, so a
hash check of this text-only archive will report that executable missing.

Each stdout has 829 lines, 25 `RUN` lines with exit 0, and ends with
`END groups=25 nonzero=0`. Both stderr files are empty. A zero exit means
the probe groups completed; it does not mean that minwine conforms.

## Comparison with run 41885209361

`normalised/windows-*.txt` uses the previous archive's normalization:
LF endings, absolute pointer fields at or above 0x100000 replaced with
`P`, and nonzero CreateFileMappingW/OpenFileMappingW handles with `H`.
The normalization was checked by reproducing both committed prior files
exactly from their raw stdout.

For each kernel, eight normalized lines differ: 445, 625-627, 751,
753-754 and 826. The full differences remain in
`normalised/previous-vs-windows-*.diff`. They are free-region `q.size`
values and the `7.type_info` words w0, w1, w6 and w7 (object counters).
The returned statuses, errors, accesses, protections, mapped sizes, flush
outputs and file-byte observations are unchanged. Both 256-row
`3.protect` matrices repeat exactly.

After excluding the invalid `9.nt_unmap case=p2_free` row and ignoring
only those object counters and free-region sizes, there are zero
differences against the previous run on either kernel.
`normalised/repeat-summary.txt` records the comparison checks;
`normalised/diff.txt` retains the cross-kernel diff (25 CHECK lines differ,
as before). D173's K1/K2/K3 Server 2025/2022 differences reproduce.

The known `p2_free` bug remains: it unmapped the probe's own view and
does not establish the result of unmapping free memory. This rerun adds
no formerly unobserved cases and no Windows 10 evidence. D173 remains a
draft; D174's approved checkpoint and Task 17's prerequisites are unchanged.

## Retrieval

Commands run locally under timeout, both exit 0:

```sh
timeout 30s gh run view 41898703427 --repo enri1196/minwine --json databaseId,headSha,status,conclusion,createdAt,updatedAt,jobs,url
timeout 120s gh run download 41898703427 --repo enri1196/minwine -n file-mapping-probe-windows-latest-41898703427 -n file-mapping-probe-windows-2022-41898703427 -D target/m8b/task17/run-41898703427
```

Downloaded executable and text hashes were verified with Python SHA-256;
normalized and filtered repeat comparisons all passed (exit 0). No runtime,
probe source, test expectation or API status changed with this evidence.
