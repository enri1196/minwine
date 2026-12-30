# D1639. M11: pdh.dll has the counters whose values minwine has, and refuses the others

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has a `pdh.dll`, in both widths, with ten functions: open and close a
query (`W`, `A`), add a counter by its path (`W`, `A`, and the English ones), remove one,
collect, and give a formatted value. A counter exists only if minwine has its real
value. Any other path fails when it is added, with the status Learn gives for it. No
value is made up.

**Why.** Crimson Desert's exe imports `PdhCloseQuery` and `PdhRemoveCounter`, and a DLL that
is not there stops the load. Its functions are general; nothing in them is the game's.

**The counters.**
- `\Processor(n)`, `\Processor(_Total)` and the same in `\Processor Information` (`0,n`):
  `% Processor Time`, `% User Time`, `% Privileged Time`, `% Idle Time`, from ntdll's times
  of each processor.
- `\Process(name)` for the calling process only: `% Processor Time`, `% User Time`,
  `% Privileged Time`, `Thread Count`, `Handle Count`, `ID Process`. The process list has no
  times for the others, so their instances are not there.
- `\System\Processes` and `\System\Threads`: those of minwine's processes.
- `\Memory` is refused: minwine's `GlobalMemoryStatusEx` gives the memory that is available as all
  there is, so `Available Bytes` would be false.

**The rules, from Learn.** A rate needs two readings; with one, the value is `PDH_INVALID_DATA`
and `CStatus` is `PDH_CSTATUS_INVALID_DATA`. An instance that is not there is found when the value
is read (`PDH_CSTATUS_NO_INSTANCE`). A query without a value to collect is `PDH_NO_DATA`. A
value is at most 100 unless `PDH_FMT_NOCAP100` asks for more. Closing a query closes its
counters.

**Inferred; no native run.** That both `PdhAddCounter` functions take English names (minwine's
Windows is English); that the counter types are `0x21510500`, `0x20510500` and `0x00010000`; that a
processor's share stays at most 100 with `PDH_FMT_NOCAP100`; which status wins when two things are
wrong. The limit of 4096 queries and 4096 counters is minwine's.

**Ruled out.** Log files as a data source and paths with `*` are `PDH_NOT_IMPLEMENTED`. The
other exports of Windows' `pdh.dll` stay missing in `api/status.txt`.

Cases `m11_pdh` and `m11_wow64_pdh`.
