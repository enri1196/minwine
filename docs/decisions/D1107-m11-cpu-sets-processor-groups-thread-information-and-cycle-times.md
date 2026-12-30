# D1107. M11: CPU sets, processor groups, thread information and cycle times (amends D75, D777)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1645
- **Superseded by:** —

**Decision.** kernel32 gets the 19 thread and process functions the user's scope of
2026-12-24 names, over new classes of the existing NT calls. The CPU sets a thread selects,
the process's default ones, the affinity update mode and the memory priority are recorded
and reported back. They change nothing on the host, as the affinity mask and the priority
do not (D75). A program that sets them reads them back, but its threads run where Linux
puts them.

This changes D777: `SetThreadSelectedCpuSets` and `SetThreadInformation`'s memory priority
were only checked. The power throttling state still is.

## CPU sets and groups

- **One mask a holder.** Every processor is one CPU set and there is one group, so a
  selection is a bit per processor. The id forms and the `GROUP_AFFINITY` forms read the
  same one.
- **Documented** (Learn): the count needed is always given; nothing selected is success
  with 0; a short buffer is `ERROR_INSUFFICIENT_BUFFER`; NULL or 0 clears; the mask forms
  mean the CPU sets whose home processor is in a mask; the access rights.
- **Observed** (run 48535403403, D781): an id that is no CPU set is
  `ERROR_CPU_SET_INVALID`.
- **Inferred:** `ERROR_INVALID_PARAMETER` for a group other than 0, a nonzero reserved
  word, masks with no processor there is, and a NULL pointer that is needed.
- **Affinity update mode.** Learn: off by default, and it cannot be turned on again once
  turned off. That the refusal is `ERROR_ACCESS_DENIED` is inferred. With one group there
  is nothing to update.
- **Another process** answers its group and its cycle time. Its CPU sets and update mode
  are `STATUS_NOT_SUPPORTED`: each process holds its own.

## Thread information

`GetThreadInformation` answers the three classes Learn lists. The absolute CPU priority is
the thread's dynamic priority (inferred), and the dynamic code policy is 0, as minwine has
no arbitrary-code guard. `ThreadPowerThrottling`, which Learn gives only
`SetThreadInformation`, is `ERROR_INVALID_PARAMETER` (inferred).

## Cycle times

- **Threads and processes.** Linux counts CPU time in nanoseconds. minwine converts it at
  the time-stamp counter's rate, measured once per process. That Windows counts at that
  rate on a processor with an invariant counter is inferred. Learn says only that the unit
  is CPU cycles, not to be converted to time. Without an invariant counter the rate is the
  nominal clock.
- **The process's count holds the runtime's own threads'.** Leaving them out would lose the
  time of the guest threads that ended.
- **Processors.** The idle and the interrupt cycles are the host's, from `/proc/stat`, of
  the Linux CPU behind each processor (D777). They move in clock ticks, usually 10 ms.
- **`QueryIdleProcessorCycleTime(Ex)`** gives the number of elements on success, as Learn
  says, and the bytes needed on failure. Windows may give bytes in both cases:
  `m11_k32_threads_probe` asks.

`EnableProcessOptionalXStateFeatures` succeeds only for features that are already enabled.
minwine's contexts carry no AMX state, so any other is `ERROR_NOT_SUPPORTED` (the code is
inferred), and a program takes its path without AMX.

## What is not known

The class numbers and layouts are phnt's (thread 23, 24, 39, 42; process 38, 45, 47, 66;
system 83, 108) and their statuses are inferred. `m11_k32_threads_probe` asks all of it and
has not run on Windows.

## Ruled out

- Applying CPU sets with `sched_setaffinity`: D75 stands for every kind of placement.
- Measuring cycles with `rdpmc` or perf events: both need rights a user may not have.
