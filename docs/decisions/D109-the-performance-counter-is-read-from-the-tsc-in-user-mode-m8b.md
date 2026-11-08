# D109. The performance counter is read from the TSC in user mode (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

`qpc` (1,000,000 `QueryPerformanceCounter` calls, each checked monotonic)
took 79.2 ns per call against Wine's 56.3. Counting (a temporary counter,
removed): every call was one gate round trip, 1,000,002 gate calls by the
millionth `NtQueryPerformanceCounter`. Replacing only the host's clock read
(`Instant::now` and a `u128` division, about 21 ns in a host
microbenchmark) by `lfence; rdtsc` and a multiply (about 13 ns) measured 67
ns per call: about 54 ns of the 79 is the round trip itself (the stub, the
gate's stack switch and register saves, the dispatcher's thread-locals, the
`RawCall` copy, decode, the output `Vec` and copy-out) and about 25 ns the
clock. A cheaper clock read alone could not reach Wine; a cheaper gate for
every call is a separate question for `docs/abi.md`, not taken here.

Windows 10 reads the counter in user mode: `RtlQueryPerformanceCounter`
uses `rdtsc`/`rdtscp` and the counter fields of `KUSER_SHARED_DATA` when
they enable it, with the TSC frequency fixed at boot, and the kernel's
`NtQueryPerformanceCounter` returns the same counter. minwine now does the
same.

- **Host.** At process start the time base checks that the TSC is invariant
  (`CPUID.80000007H:EDX[8]`) and is the kernel's clocksource
  (`/sys/devices/system/clocksource/clocksource0/current_clocksource` is
  `tsc`: the kernel has checked that all CPUs' TSCs agree). If so, it takes a
  TSC/`CLOCK_MONOTONIC` pair (the midpoint of the tightest of four `lfence;
  rdtsc`, `clock_gettime`, `lfence; rdtsc` brackets, about 20 ns wide) at
  start and another when 2 ms have passed, on the clock thread. From those
  it fixes `counter = (tsc * Scale >> 64) + Offset` (`Scale` the 100 ns
  units per cycle as a 0.64 fraction), with `Offset` chosen so that the
  counter at the second pair is the `CLOCK_MONOTONIC` count read there.
  Until then, every `CLOCK_MONOTONIC` read of the counter and the switch
  itself hold one mutex, so no value read before the switch is later than
  the first one after it. From then on `NtQueryPerformanceCounter`, the
  interrupt time and the tick count of `KUSER_SHARED_DATA` all come from
  that one function and cannot
  drift apart. The rate is fixed, like Windows' TSC frequency: eight
  calibrations measured -5.6 to +4.8 ppm against `CLOCK_MONOTONIC` over
  500 ms. The process origin and the 10 MHz frequency are unchanged.
- **Shared page.** The host then writes `Scale` and `Offset` at
  `KUSER_SHARED_DATA + 0xF00`, past the end of Windows' structure, and a
  non-zero `Sequence` last. The layout and the reader are those of
  Hyper-V's reference TSC page, which Windows reads the same way: sequence 0
  means no mapping, and a reader retries if the sequence changed during its
  read. The runtime writes it once; a later remapping would need no guest
  change. Windows' own fields (`QpcBypassEnabled`, `QpcShift`, `QpcBias`)
  stay zero: their formula `(tsc + QpcBias) >> QpcShift` divides only by a
  power of two, which cannot give 10 MHz from this TSC, and zero there
  sends a program that reads them itself to the system call.
- **Guest.** `ntdll!RtlQueryPerformanceCounter` (and through it
  `kernelbase!QueryPerformanceCounter`, as on Windows, and
  `RtlGetInterruptTimePrecise`) reads the mapping, `lfence; rdtsc`
  (`guest_common::ptr::rdtsc_ordered`) and computes the counter with the
  same `kuser_shared_data::qpc_from_tsc` as the host, so the guest never
  returns a value the host would not. Without a mapping (the first 2 ms of
  every process, a TSC that is not invariant or not the clocksource, a
  failed calibration) it calls `NtQueryPerformanceCounter` as before.
  `NtQueryPerformanceCounter` itself is unchanged: still a gate call,
  still the probe, the status and the optional frequency.
- **Output pointer.** The counter is written in user mode, as on Windows:
  an output page that is reserved or read-only now raises
  `STATUS_ACCESS_VIOLATION` instead of returning FALSE. The pinned Wine
  returns TRUE for any pointer. A null or misaligned pointer still takes
  the system call and returns FALSE with `ERROR_NOACCESS`, as before. The
  new `k32_qpc` case (`oracle = no`, D49) checks the faulting pages, the
  counter's monotonicity on one thread across the switch and between two
  threads handing values to each other, and the rate against `Sleep`.

Quick runs (`--warmups 2 --samples 10`, minwine only): `qpc` 79.55 ns
(IQR 0.87) before, 14.06 to 14.08 ns (IQR 0.07 to 0.14) after;
`startup-entry` 1.98 ms to entry. The TSC is not watched after start: if
the kernel's watchdog later moves the clocksource off the TSC, the counter
stays on it.
