# D1070. A path spelled as on the host is walked in one open

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`Vfs::walk`, which reaches the directory a guest path names, first asks the
host for the whole path below the root in one `openat`. When that opens, it is
the directory the walk would reach, because the walk takes the exact name
before any other case at every level (D97). When it does not open, for whatever
reason, the walk goes name by name as before and gives the status it gave
before. Until now every start opened each directory above the program twice,
four times over: for the program, for a DLL looked up beside it, for its
`.manifest` and for the current directory.

The number of processors is asked of the host once per process, not once for
the guest and once for the wait engine's polls: `available_parallelism` reads
the CPU quota of every level of the cgroup. So is whether the kernel's
clocksource is the TSC, which each clock asked for itself.

## Consequence

A directory above the wanted one that may be passed through but not listed
(mode `0711`) no longer refuses the open, when the path is spelled as on the
host. Microsoft documents the same for Windows, where the right to traverse a
folder is not checked for a user with `SeChangeNotifyPrivilege`, which
everyone has by default; no filed native run of ours shows it.

## Effect

Release builds, interleaved samples, medians against the build of D1069. Each
build ran as two copies in two prefixes; the ranges are those of the copies.
The programs lie nine directories below the root, and what is saved grows
with that depth.

| | before | after |
|---|---|---|
| `minwine run` of `bench_startup` (200 samples each, run alone) | 1.683 to 1.686 ms | 1.640 to 1.645 ms |
| `bench_create_process`, per process (50) | 1.609 to 1.613 ms | 1.530 to 1.548 ms |
| `bench_file_open_close`, per open and close (40) | 6.96 to 6.97 µs | 2.14 to 2.15 µs |
| `bench_dir_list`, per listing (40) | 2.02 to 2.03 ms | 2.01 ms |

One start makes 724 system calls instead of 895.
