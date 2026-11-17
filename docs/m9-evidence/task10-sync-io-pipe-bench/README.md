# Synchronous pipe waits on the reactor: interleaved benchmarks (D361)

Host: Linux 7.3.4-1-cachyos, 16 CPUs, btrfs on NVMe, 2026-11-17.
Builds: `master` is release `870a257` (a scratch worktree, its own release
CLI and guest DLLs); `branch` is the release build of `feat/full_io_uring`
at the time of each run. Both ran the same guest programs from
`target/guest-progs/`, 10 rounds, the build order swapped every round:

    python3 -I interleave.py 10 master=<minwine>:<system32> branch=<minwine>:<system32> \
        bench_pipe.exe bench_pipe_stream.exe [bench_file_rw.exe bench_event.exe]

- `r1-reactor-at-once.txt`: a synchronous read that would wait goes to the
  reactor at once. `pipe-ping-pong` 5,214 -> 9,152 ns.
- `r2-caller-wait-1ms.txt`: the calling thread first waits up to 1 ms
  for readiness itself (`CALLER_WAIT`). `pipe-ping-pong` 5,194 -> 4,598 ns.
