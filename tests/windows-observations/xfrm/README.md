# wcsxfrm observations (D204/D211)

`sample-run-42213276670-probe-stdout.txt` is only a three-string sample
(apple, Banana, café), Windows Server 2025 build 26100.33674, source 108fac4.
It preserves the three original D204 lines and their keys exactly, excluding
NUL and guard units. The normalized XFRM header/indices are sample metadata;
`required=ret` is derived from successful output, not an observed sizing call.
Do not use these three rows as a complete collation implementation.

`cargo xtask xfrm-table [probe-stdout.txt]` generates `keys.tsv`;
`cargo xtask xfrm-table [probe-stdout.txt] --check` verifies freshness.
The default input is the committed sample. The generated data is not linked
into a runtime. Once the full 40-row locale_time capture arrives, commit its
unmodified probe-stdout.txt here, switch the default input, and regenerate.
The parser requires the header count to equal the number of sequential rows,
matching required/ret/key lengths, and at most 64 key units. Full collation
implementation and validation follow that capture; wcsxfrm stays identity.
