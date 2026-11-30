# D580 evidence: message-wait polls and the CPU they burn

Recorded 2026-11-30 in an Arch Linux container (Rust 1.97.0, llvm-mingw
20261006, the pinned SDL3 and FAudio builds) on a 4-vCPU KVM guest (Intel
Xeon @ 2.10GHz, kernel 6.18.44); noisy, not the reference PC. Builds:

- **before D579**: commit 519a31d;
- **D579**: commit 0537b6b (long poll 200 µs after a message wait of at
  most 200 µs);
- **D580**: this change (long poll 8 measured wake-ups, 2 to 50 µs, after
  a message wait within it).

Each build ran from its own directory with its own `minwine-child` and
release guest DLLs, alternating within each round.

## CPU against the partner's work time

`cpu_probe.c` (this folder; built from `tests/guest-progs/` for these runs
and removed) with 3,000 sends: `<build>/minwine run --prefix <own prefix>
--system32 <build>/system32 cpu_probe.exe <work_us> 3000`. Per message is
wall time over sends; processors used is CPU time over wall time; idle CPU
is the process's CPU time in the half second after the exchange.

```text
v-base    work=    0 us  per-op=   31.7 us  cores=1.18  cpu/op=   37.5 us  idle-cpu=  1.7 ms
v-final   work=    0 us  per-op=    6.6 us  cores=1.91  cpu/op=   12.7 us  idle-cpu=  3.0 ms
v-8       work=    0 us  per-op=    6.9 us  cores=1.86  cpu/op=   12.8 us  idle-cpu=  4.3 ms
v-base    work=    5 us  per-op=   44.2 us  cores=1.03  cpu/op=   45.4 us  idle-cpu=  2.1 ms
v-final   work=    5 us  per-op=   12.6 us  cores=1.95  cpu/op=   24.6 us  idle-cpu=  2.6 ms
v-8       work=    5 us  per-op=   12.5 us  cores=1.76  cpu/op=   22.1 us  idle-cpu=  3.4 ms
v-base    work=   20 us  per-op=   67.2 us  cores=0.97  cpu/op=   64.9 us  idle-cpu=  1.9 ms
v-final   work=   20 us  per-op=   29.9 us  cores=1.92  cpu/op=   57.4 us  idle-cpu=  3.0 ms
v-8       work=   20 us  per-op=   29.7 us  cores=1.83  cpu/op=   54.3 us  idle-cpu=  3.0 ms
v-base    work=   50 us  per-op=   97.7 us  cores=0.98  cpu/op=   96.0 us  idle-cpu=  1.9 ms
v-final   work=   50 us  per-op=   62.8 us  cores=1.88  cpu/op=  118.1 us  idle-cpu=  5.1 ms
v-8       work=   50 us  per-op=   87.0 us  cores=1.02  cpu/op=   88.9 us  idle-cpu=  1.8 ms
v-base    work=  100 us  per-op=  143.7 us  cores=1.01  cpu/op=  145.8 us  idle-cpu=  1.9 ms
v-final   work=  100 us  per-op=  112.6 us  cores=1.96  cpu/op=  220.3 us  idle-cpu=  3.9 ms
v-8       work=  100 us  per-op=  134.9 us  cores=1.02  cpu/op=  138.0 us  idle-cpu=  2.1 ms
v-base    work=  150 us  per-op=  202.1 us  cores=0.98  cpu/op=  197.4 us  idle-cpu=  1.9 ms
v-final   work=  150 us  per-op=  194.0 us  cores=1.70  cpu/op=  330.2 us  idle-cpu=  5.4 ms
v-8       work=  150 us  per-op=  184.1 us  cores=1.05  cpu/op=  192.4 us  idle-cpu=  1.7 ms
v-base    work=  250 us  per-op=  349.1 us  cores=0.91  cpu/op=  316.3 us  idle-cpu=  1.7 ms
v-final   work=  250 us  per-op=  325.2 us  cores=1.06  cpu/op=  344.0 us  idle-cpu=  1.6 ms
v-8       work=  250 us  per-op=  342.5 us  cores=0.93  cpu/op=  319.8 us  idle-cpu=  2.0 ms
```

(`v-base` is before D579, `v-final` D579, `v-8` D580.) The variant tried
first, a poll of 4 measured wake-ups (at most 100 µs) on every wait with no
condition on the last one (`v-7`), in the same kind of run:

```text
v-7       work=  100 us  per-op=  124.8 us  cores=1.57  cpu/op=  196.2 us  idle-cpu=  1.9 ms
v-7       work=  150 us  per-op=  175.1 us  cores=1.38  cpu/op=  241.8 us  idle-cpu=  1.8 ms
v-7       work=  250 us  per-op=  283.2 us  cores=1.29  cpu/op=  364.9 us  idle-cpu=  1.8 ms
```

## Wake-up cost on this guest

`nt-layer`'s `a_woken_sleeper_measures_its_wake_up` (a waiter asleep for
20 ms, then signalled), three runs, the sample printed by a temporary line:
52.1 µs, 94.2 µs, 34.7 µs. In a running exchange a wake-up costs about
13 µs here (`send-message-thread` before D579: 26.2 µs for two).

## Benchmarks

Seven interleaved rounds of the common workloads, medians, ns per
operation (before D579 / D579 / D580):

```text
send-message-process  81170.2 / 8910.7 / 16310.3
copydata-process      78466.5 / 10992.9 / 11036.3
send-message-thread   26990.5 / 6762.8 / 6398.9
post-message           1885.6 / 904.9 / 929.0
event-ping-pong         760.0 / 807.7 / 707.7
```

`send-message-process` under `perf stat -e task-clock,context-switches`,
two runs each (per operation):

```text
v-base   per-op=  80.7 us  cpu/op=  78.5 us  ctxsw/op=4.08
v-base   per-op=  80.4 us  cpu/op=  78.6 us  ctxsw/op=4.03
v-final  per-op=  10.4 us  cpu/op=  41.5 us  ctxsw/op=0.01
v-final  per-op=  10.1 us  cpu/op=  40.5 us  ctxsw/op=0.01
v-8      per-op=  19.2 us  cpu/op=  43.3 us  ctxsw/op=0.59
v-8      per-op=  26.5 us  cpu/op=  45.8 us  ctxsw/op=1.05
```

## The guard

`m9_message_cpu.exe` run directly under each build's release binaries:

```text
== v-base
steady: ok
thread-idle: ok
process-idle: ok
exit=0
== v-final
FAIL steady: CPU time per 100 units of wall time 194
thread-idle: ok
process-idle: ok
exit=1
== v-8
steady: ok
thread-idle: ok
process-idle: ok
exit=0
```

`cargo xtask m9-check --profile no-display m9_message_cpu` (debug build of
D580): pass.
