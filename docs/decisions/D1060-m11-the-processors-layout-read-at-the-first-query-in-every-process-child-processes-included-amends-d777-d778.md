# D1060. M11: the processors' layout read at the first query, in every process, child processes included (amends D777, D778)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Every process, a `CreateProcess` child as well as the first
one, reports the host's processor layout (D777) and clock rates (D778).
sysfs is read at the first query that needs it, not at start-up. The CPUs
the process may run on are taken at start-up.

## Why

Two defects of D777's start-up reading:
- **Children had no layout.** Only `runtime::nt_layer`, the first process's
  path, set it. A child got the count alone: on the 8-core, 16-thread host,
  16 cores, no SMT and no caches, where its parent saw 8 cores, SMT on each
  and 25 caches. A game under `--steam` is a child of the `steam.exe`
  helper, so it takes that path.
- **Every start paid for it.** The reading opens some 40 files per CPU,
  about 1.2 ms on that host, and most programs never ask.

## How

- `NtLayer::set_topology_source` takes an `nt_layer::topology::Source`, a
  function of the processor count, called once at the first query and kept
  for the process. Both start paths install the host's
  (`runtime::host_cpu`). An NT layer without a source reports the count
  alone, so its own tests do not depend on the machine.
- **The affinity is taken at start-up** (`sys::cpu::allowed`, one system
  call), where the processor count is. The first query can come from any
  guest thread, and a host library may have given that thread an affinity
  of its own.
- **The restriction line** `cpu-layout-count-only` is logged when the count
  alone is first reported, once, no longer at start-up. It goes to the
  process's diagnostics (`minwine[guest]: restriction ...`), as the query
  runs under the NT-layer lock.

## When the values are read

What D778 reads is fixed for the machine, with two exceptions, both already
a snapshot:
- `scaling_max_freq` follows the user's frequency policy;
- `/proc/cpuinfo`'s `cpu MHz`, used only on a host without `cpufreq`, is a
  momentary rate.

The snapshot is now of the first query instead of the start. Parent and
child each take their own, so on such a host their `MaxMhz` can differ;
`m11_child_topology` does not compare it.

## Tests

- `m11_child_topology` (new, self-checking): a child compares the count, the
  cores, their SMT flags, the caches, every `RelationAll` byte and every CPU
  set with its parent's. It fails before this change and passes after it.
- `runtime::host_cpu`: nothing is read before the first query, one reading
  after two, the start-up CPUs, the restriction line once in each fallback.
- `sys::cpu`: a thread bound to one CPU still reads all the given ones.

## Measured

`minwine run` of `bench_startup.exe`, release builds, 150 interleaved runs
each on a Ryzen 7 9800X3D: median 8.06 ms before, 6.84 ms after (whole host
process, interquartile range 0.3 ms). `create-process` is unchanged (4.91
and 4.88 ms per operation, 40 runs): a child did not read the layout before
and reads it now only if it asks.

## Rules out

- Passing the parent's layout to the child: the child's own affinity and
  processor count decide its layout.
