# D1065. A module's export names lie in one text

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1069
- **Superseded by:** —

`pe::Exports` keeps the export names and forwarder strings of a module in one
byte buffer, with a compact address table and an index of the names sorted by
bytes. A forwarder is split into its module and symbol when it is asked for.
Before, each name and each half of a forwarder was a string of its own, and
the names were a `BTreeMap`: for ntdll, kernelbase and kernel32 that was
several thousand allocations at every process start, 14.5% of its user cycles,
and as many frees at its end.

## Rules

- What is refused and what is left out stays exactly as it was (D969):
  the same `PeError` for every malformed directory, in the same order; a name
  that is no name is left out; a repeated name keeps its first entry; the
  lookup is exact and case-sensitive. A forwarder string no split accepts is
  refused when the directory is parsed, not when it is asked for.
- The file's name table is normally sorted. That is checked, not trusted: a
  table out of order is sorted here, stably, so the first of equal names wins.
- `by_name`, `by_ordinal` and `get` give an `ExportTarget` by value.
- The fuzz target `pe_parse` checks that the names are sorted, that each is
  found, and that the directories read from the file (D1064) are those of the
  laid-out image.

## Effect

Release builds, interleaved samples, medians (interquartile range), against
the build of D1064:

| | before | after |
|---|---|---|
| `minwine run` of `bench_startup` (100 samples, run alone) | 2.34 ms (0.09) | 2.18 ms (0.08) |
| `bench_create_process`, per process (60) | 2.07 ms (0.02) | 1.80 ms (0.02) |

Start-up measured alone reads lower than in D1064's table, where each start
followed a run of 200 child processes: the build before D1064 gives 3.62 ms
this way.

## Ruled out

- Searching the guest's own name table at each lookup: guest code can change
  it, and the first entry of a repeated name could not be kept.
