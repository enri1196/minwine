Evidence for D869 (the reactor's wake after the NT-layer lock is released).

Measurement host: cachyos-pc (Ryzen 7 9800X3D), revision 3bc17f908a4d.
Work dirs on btrfs under target/ (not tmpfs). Paths of the checkout are
written as <repo>; nothing else is edited.

Builds (release, same toolchain):
  base  = 3bc17f90 (the tree before the change)
  a1    = base + A1 only: fast_transfer binds the outcome before it takes the
          lock, so a call that falls back does not lock twice
  cand  = A1 + A2 with the deferral state in NtLayer fields (rejected)
  tls   = A1 + A2 with a thread-local, deferral on every request (rejected)
  a3    = A1 + A2 gated to ReadFile/WriteFile, the executor returned as an
          Option<Arc> tuple (rejected)
  a4    = A1 + A2 gated to ReadFile/WriteFile with a thread-local owed wake,
          flushed by wake_deferred after the lock (the committed shape)
  bdum  = base + an unused #[inline(never)] function in crates/gateway
          (layout control, D324)

ab-iocp.txt: cargo xtask bench --engines minwine --samples 25 iocp-pipes,
  base and cand (the first A2 shape) alternated, 5 runs.
ab-multi.txt: the same command over file-open-close, file-read-4k-overlapped,
  file-read-write, iocp-pipes, iocp-read, nt-query, pipe-ping-pong,
  pipe-stream; base and a4 alternated, 3 runs each.
foc-ab.txt: bench_file_open_close.exe run directly, 15 interleaved rounds of
  base, bdum, a4, a1 (MWBENCH lines: ns/op = ticks * 100 / operations).
*-probe.txt: tests/guest-progs/probe_nt_lock_scaling.exe (modes broker stat,
  control, close; threads 1 to 16), interleaved rounds of the builds named
  in each "### round=N build=X" header: candA-probe (base, cand), A1-probe
  (base, a1, cand), A2tls-probe (base, a1, tls), A3-probe (base, a1, a3),
  layout-probe (base, bdum, a3), A4-probe (base, bdum, a4).
lockstat-*.txt: base with lockstat-instrumentation.diff applied (timing of
  every NT-layer lock acquisition by caller line; 90x tags = dispatch hold by
  request: 900 other, 901 RemoveIoCompletion, 902 ReadFile, 903 WriteFile,
  904 Close; wait and hold in ns, summed). lockstat-iocp.txt holds three
  iocp-pipes runs of the first instrumentation and one of the second, whose
  lines are L166 reply relock, L181 reactor io publish, L206 reactor
  complete_request, L268 fast_io, L273 the fallback's complete_transfer
  relock. lockstat-probe.txt is the lock-scaling probe under the same build.

Profile (not filed: 9.6 MB perf.data, deleted): prof-fp build, 20 iocp-pipes
runs, perf record -e cycles:u --call-graph fp --user-callchain, 81,696
samples. Guest threads: 36.1% of samples in lock_contended, 16.2% under the
lock; reactor: 31.2% contended, 21.8% under it.
