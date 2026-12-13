Evidence for D867 (path attribute host lookup outside the NT-layer lock).

Builds: minwine-base = tree before the change (HEAD + the untracked probe);
minwine-stat = the change (option2 patch); minwine-basedummy = HEAD nt-layer
plus an unused #[inline(never)] function in crates/nt-layer/src/lib.rs (layout
control); minwine-newdummy = the change plus the same function. The dummy is
the only difference between each dummy build and its plain build.

stat-ab-all.txt, stat-ab-summary-all.txt: tests/guest-progs/probe_nt_lock_scaling.exe,
20 interleaved rounds (base, stat), threads 1, 2, 4, 8, 16 (mode 0 = broker
GetFileAttributesA of one exact-case name; mode 1 = control; mode 2 = close).
Work dirs on btrfs under target/bench-scratch (not tmpfs: RWF_NOWAIT is refused
on tmpfs and would change the cached-read path).

case-ab.txt: probe_case.c (this folder) = the probe with the stat name in upper
case (PROBE_LOCK.DAT; the file is probe_lock.dat), 8 interleaved rounds, mode 0 only
in the summary. Exercises the name cache with case-mismatched names.

layout-ab.txt: the exact probe, 6 interleaved rounds of base, basedummy, stat,
newdummy; close and control lines.
