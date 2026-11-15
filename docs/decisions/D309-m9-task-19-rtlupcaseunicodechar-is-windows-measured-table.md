# D309. M9 Task 19: RtlUpcaseUnicodeChar is Windows' measured table

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `rtl::case::upcase`, and so `RtlUpcaseUnicodeChar` and every
case-insensitive comparison built on it, maps exactly the 973 UTF-16 units
that Windows' `RtlUpcaseUnicodeChar` maps, to the same units. Those
comparisons include registry names (D304, D305), object
names, resource names and the `Rtl*` string functions. The virtual file
system's own name folding (`vfs::fold`, over host names) is not changed.
The table is
the one native run r4 of M9 Task 19 printed, unit by unit:
`docs/m9-evidence/task19-probe2-r1-windows/m9_registry_probe2-stdout.txt`,
run `43706208473`, Windows Server 2025 build 26100.33674.

## Why

The old function took each unit's Unicode simple uppercase from Rust's
`char::to_uppercase`, keeping it only when that was one BMP unit. It agreed
with Windows on the ranges the M3 oracle checked (ASCII, Latin-1, Greek,
Cyrillic, Latin Extended-A), and differed elsewhere in 252 units:

- **225 units Windows leaves alone.** Among them are U+00B5 (µ), U+0131
  (dotless i), U+017F (long s), U+03C2 (final sigma), the titlecase
  digraphs (U+01C5 …) and many letters added to Unicode after Windows'
  table was made. Registry run r3 showed the effect: `ı` and `I`, `σ` and
  `ς`, `ǅ` and `ǆ` are different keys on Windows.
- **27 units Windows maps and Rust's full mapping does not give as one
  unit.** These are the Greek letters with ypogegrammeni (U+1F80 to
  U+1FB3 …), which Windows maps to their titlecase forms (U+1F88 …).

## How

The table lives in `crates/rtl/src/case.rs` as a sorted array of 973
(unit, upper) pairs, looked up by binary search, with ASCII kept as a fast
path. It is shared with the guest DLLs (`no_std`).
`crates/rtl/tests/upcase_windows.rs` compares all 65,536 units with the
evidence file. `RtlDowncaseUnicodeChar` is not measured and stays as it is.

**Rules out:** keeping a Unicode-version-dependent mapping; Wine's case
tables.

Rests on D304, D305, D49.
