# D303. M9 Task 17: the volume reports sparse support, CopyFile2's first chunk size, and zeros written, not reserved (amends D302 and D58)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Three points that writing and testing D302's code settled.
(1) The virtual volume reports `FILE_SUPPORTS_SPARSE_FILES` (0x40) in its
file system attributes, now 0x46, since its files take the sparse flag
(D302); D58's set had only the case-preserved and Unicode bits. (2) A
`CopyFile2` started-chunk message reports a chunk size of 1 MiB, or the
file's size when the whole file is smaller: r1 printed 5 for the 5-byte
copy and 1 MiB for the 1-byte last chunk of the 4 MiB + 1 copy. D302's
"reports 1 MiB even when it is the short last one" holds for a file of
1 MiB or more and is corrected here for a smaller one. (3) Where D302 says
a range is "written with zeros" or holes are "allocated" (zeroing an
ordinary file, clearing the sparse flag), minwine writes zero bytes, never
`fallocate` reservations: ext4's unwritten extents, btrfs's preallocated
extents and tmpfs's reserved pages all still count as holes to `SEEK_DATA`,
so a file made sparse later would report them unallocated, where Windows
reports them allocated (r2).

## Evidence

- (1) and (2): the r1/r2 probe (`docs/m9-evidence/task17-probe-r1-windows/`,
  `task17-probe-r2-windows/`) against the probe under minwine
  (`target/m9/task-17/logs/impl-probe-vs-native.diff`, then `-2.diff` after
  the change): `volume-flags`, `c2-5-1 ... chunk-size=5`.
- (3): `m9_copyfile` passed in a tmpfs work directory and failed in a btrfs
  one (`target/m9/task-17/logs/m9-check-1.log`: `sparse-full` gave two
  ranges after an ordinary file's zeroed range was made sparse); with zeros
  written it passes on both (`m9-check-2.log`), and so do the `sys` and
  `nt-layer` tests run with `TMPDIR` on btrfs.

## Recorded difference

`CreateFileW` of an empty name gives `ERROR_INVALID_NAME` (123) under
minwine where Windows' `CopyFileExW` with an empty destination gave
`ERROR_PATH_NOT_FOUND` (3, r1). It is `CreateFileW`'s path conversion, not
the copy's, and stays as it is; the fixture does not check it.

D302 and D58 are amended by header only.
