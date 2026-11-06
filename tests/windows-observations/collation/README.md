# English-US collation observation (D214)

Windows Server 2025 build 26100, source dc8a15c8e90fc682c58045325ca28bd5d43b81a4,
run 42263530257. The supplied stdout, environment and source records are kept
unmodified. Stdout SHA-256:
`04235c5ac69434f847a5b9f9aa9686d2bc0c4a9662ebad6b17946221afbfcf68`.

The 14 CMP rows are CompareStringW LCID 0409, flags 0, in compare_pairs order
in tests/windows-probes/locale_time/probe.c. The 65536 WSX rows cover one BMP
unit followed by NUL under English-US LC_COLLATE. Required and ret equal the
printed key length in every row. U+0000 therefore observes an empty input.
The units U+0061, U+0041 and U+0062 agree with the earlier 40-string capture
in ../xfrm/keys.tsv (run 42259262682).

Regenerate the runtime table with `cargo xtask collation-table`; check it with
`cargo xtask collation-table --check`. The generator checks the capture hash,
indices, counts, lengths and Latin anchors. Host CRT tests compare every key
against the raw capture, then every adjacent pair and 100000 fixed-seed pairs.
The new oracle=no guest case k32_collation_windows checks all 14 comparisons,
all 40 earlier keys and locale/flag isolation. No Wine data or goldens are used.

D214 in docs/decisions.md records the rule and its limits: per-character
weights alone do not establish contextual contractions, kana sequences or
supplementary characters. Exact-size and short-buffer behavior and NUL/guard
writes were not recorded by these probes. Runtime sizing uses the user's D212
default (required length; bounded copy; NUL only if count > required), tested
as a selected contract, not as additional Windows evidence.
