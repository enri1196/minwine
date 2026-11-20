# D389. A host stat is one statx relative to the directory, not an O_PATH open

- **Status:** active
- **Recorded:** 2026-11-20
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

`sys::fs::stat_in(dir, name)` reads a name's metadata with one `statx`
relative to `dir`, following symlinks. It used to open an `O_PATH`
descriptor, read its metadata and close it: three system calls. Its
result is now `sys::fs::Stat`, a plain copy of the fields the NT layer
reads (device, inode, mode, link count, size, blocks, the access, write
and change times, the birth time when the host has one).
`Stat::from(&std::fs::Metadata)` gives open files the same type. The NT
layer's information builders (`times`, `attributes`, `sizes`, `file_id`,
the `FILE_*_INFORMATION` classes, directory entries) take a `Stat`. A host
whose `statx` is missing or refused (`ENOSYS`, or `EPERM` from a seccomp
filter) gets the `O_PATH` path. The user asked for the change on
2026-11-20.

**Context.** `directory-list` (one `FindFirstFileW`/`FindNextFileW`/
`FindClose` pass over 2,000 files) was a narrow win over Wine 11.22:
6.89 ms against 7.44 (1.08x) in a full run on a 4-vCPU cloud VM. Per
entry and pass, minwine made four system calls (`openat`, `statx`,
`close`, `getxattrat` for the D302 sparse flag); Wine makes three
(`newfstatat` and two `getxattr`). The `openat` alone was 24% of the
run's samples, most of it allocating and freeing a `struct file`.

**Measured** (20 rounds, variants rotated per round, pinned to one CPU;
master 3224324 against this change; evidence in
`docs/m9-evidence/dir-list-statx-arch-vm/`):

| workload | before: median (p10) | after: median (p10) | Wine 11.22 |
|---|---:|---:|---:|
| `directory-list`, ms | 7.12 (6.46) | 5.65 (4.92) | 7.75 (7.11) |
| `file-open-read-close` (control), µs | 8.91 (8.29) | 8.96 (8.27) | 119.9 (110.8) |

System calls of one run fell from 1,687,501 to 884,636. In a standalone
test over the same 2,000 files, the old sequence cost 1,390 to 2,020 ns
per entry, `statx` with the sparse-flag read 880 to 1,220, and `statx`
alone 400 to 440.

**The sparse-flag read stays.** Skipping `getxattrat` while the prefix
has never marked a file sparse would save about another 450 ns per entry,
but a file that carries `user.minwine.sparse` without the prefix knowing
(copied in with its xattrs, or marked by another prefix on the same
files) would be listed without `FILE_ATTRIBUTE_SPARSE_FILE` and with the
wrong allocation size. That needs its own decision on how the hint is
kept, so it is not part of this one.

**Consequences.** What programs see does not change. The `dev` of a
`Stat` from `statx` is built as std builds it, so file ids from a
listing and from an open handle still agree; a unit test in `sys`
checks every field of both sources on a file, a directory and a
symlink. A birth time before the epoch still counts as none (creation
reports the last write), as it did through `Metadata::created`. The
directory-listing, attribute, copy, share and notification conformance
cases pass unchanged.
