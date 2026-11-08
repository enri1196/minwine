# D53. The live `KUSER_SHARED_DATA` page and time (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** —
- **Superseded by:** —

Answered by the user: the time fields are live now, not M6.

- The page is a `memfd` (`sys::mm::SharedPage`) mapped read-only into the guest at `0x7FFE0000` over the VA manager's reservation, and read-write in the host. A clock thread rewrites it every 15.625 ms (the Windows tick).
- `KSYSTEM_TIME` fields are written High2, Low, High1, as the kernel does, so a reader that compares High1 and High2 never sees a torn value.
- Interrupt time, the tick count (`TickCountMultiplier` 0x0FA00000) and the QPC count run from process start. System time is the host's `CLOCK_REALTIME`. The time zone is UTC only: the bias is 0 and local time is system time.
- QPC frequency is 10 MHz, the value Windows 10 reports on most hardware and the oracle's. `NtQueryPerformanceCounter` (24) and `NtQuerySystemTime` (23) are `Local` calls on the same clock.
- The processor-feature bits come from host CPUID detection, with FSGSBASE (22) and RDTSCP (32) reported absent: the guest cannot rely on them.
- The process cookie (`ProcessCookie`, used by `RtlEncodePointer`) is random per process.
