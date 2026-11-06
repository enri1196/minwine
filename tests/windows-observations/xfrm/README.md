# wcsxfrm observations (D204/D211/D212)

The authoritative key capture is `run-42259262682-probe-stdout.txt`, unmodified:
Windows Server 2025 build 26100, probe source 326310c (locale probe unchanged
since 0fe29ef), SHA-256
`6351b74ced19497f584e2a7bf3039d8e026aa7ebb788947e75b75dbb8dd6a864`.
Its `XFRM collate_set=1 count=40` section records English-US keys from
`wcsxfrm(key, input, 64)` and sizing from `wcsxfrm(NULL, input, 0)`.
Keys exclude the terminating NUL; this capture does not print the NUL or guard
units, or test exact-size/short destinations. Those writes remain unverified.

`sample-run-42213276670-probe-stdout.txt` is superseded for keys: its three
strings (apple, Banana, café) are a subset of the full capture, not separate
key evidence. The sample preserves the original D204 keys from Windows Server
2025 build 26100.33674, source 108fac4; its normalized header/indices are
metadata and `required=ret` was derived, not an observed sizing call.

`cargo xtask xfrm-table [probe-stdout.txt]` generates `keys.tsv`;
`cargo xtask xfrm-table [probe-stdout.txt] --check` verifies freshness.
The default input is the full run. The parser requires the header count to
equal the number of sequential rows, matching required/ret/key lengths, and
at most 64 key units. Tests compare all 40 parsed rows with the generated
table and verify the superseded sample is a subset.

D212 records the implementation STOP: the existing DUCET table has different
weights, ordering and equivalences, so an encoding change cannot reproduce
these Windows keys. The table remains observation data, with no runtime
consumer; wcsxfrm remains identity and Task 18 remains PROGRESS. Analysis and
per-row mismatches: `target/m8b/wcsxfrm/analyze.py` and `analysis.log`.
