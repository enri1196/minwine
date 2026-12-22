# D1068. A complete prefix is recognised by one look per directory

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`minwine run` checks at every start that the prefix has its directories (D97).
`ensure_dir` now asks first whether the directory is there under its exact
names. If it is, that is the answer. If not, the check goes component by
component as before: it lists the parent, reuses a name that differs only in
case and makes what is missing.

The result is the same, because the exact name always won over another case.
On a directory with case folding turned on, the exact name also finds a
directory stored in another case; the path then has minwine's spelling and not
the stored one, and names the same directory.

The assembly store's manifests (D316, D605) are read only when their size is
that of an older minwine's text. Only such a file is ever rewritten.

## Numbers

One start of `bench_startup.exe` makes 831 system calls instead of 972. Medians
of 100 interleaved samples: 1.885 ms (IQR 0.073) before, 1.835 ms (IQR 0.068)
after. `minwine-child` does not check the prefix, so create-process does not
change.
