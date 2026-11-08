# D102. The installed znver4 Wine build is the Wine reference (from M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Decided with the user on 2026-10-27, after the M8a comparison of record.
The pinned vanilla wine-11.20 (D101) and the installed wine 11.20 measured
very differently (startup 44.1 vs 3.84 ms, SEH 694 vs 3201 ns). The
installed one is CachyOS's `cachyos-extra-znver4/wine 11.20-1.1`, built
for `x86_64_v4` (znver4), and is what this host actually runs. It becomes
the Wine reference as installed; the difference is not investigated.

- `bench` uses the installed `wine` again and records its package
  (name, version, repository, architecture) and file hashes in
  `metadata.txt`, and the report labels it a znver4 build. The vanilla pin
  leaves `tests/bench/engines.txt`; Proton stays GE-Proton11-7.
- The published M8a comparison (vanilla Wine, D101) stays as published.
  Later comparisons of record use the installed build. A change of the
  installed Wine package is recorded with the run, not as a new entry.
