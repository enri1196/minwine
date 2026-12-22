# D1071. A process still takes its runtime apart at its end

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When a process ends and no other thread holds it, the runtime object is taken
apart as before: every table is freed, every descriptor closed and the clock
thread joined, just before the kernel would do the same. Leaving it whole was
tried, to end faster, and rejected: it saves less than 3%, and several of its
parts have an effect outside the process.

## What it would save

A build that leaves the whole runtime object alone, which is more than any
correct version could leave out. Release builds, two copies of each, medians
of interleaved samples, against the build of D1070:

| | taken apart | left whole |
|---|---|---|
| `minwine run` of `bench_startup` (150 samples each) | 1.711 to 1.713 ms | 1.661 to 1.683 ms |
| `bench_create_process`, per process (40) | 1.539 to 1.548 ms | 1.526 to 1.527 ms |

The large cost at a process's end was the walk of the share catalog, which
D1067 removed.

## What was read, and what it does outside the process

- **Must run:** a registry hive writes what is not flushed (`Hive`); a section
  that was never shared unlinks its file, a shared one gives back its
  reference (`SectionCore`); the proxy of a family object gives back its
  reference (`ObjRef`); a job with kill-on-close ends its processes (`Job`);
  the server end of a named pipe gives its instance back (`NamedEnd`); an open
  file's share record goes (`Rec`, `Catalog`); a console detaches and lets go
  of its screen buffers (`Console`, `ScreenRef`); a pseudoconsole closes
  (`PseudoConsole`); a half-made child leaves the family (`ChildExport`); open
  requests are closed (`http::Objects`).
- **Waits for work in flight:** the io_uring thread is stopped and joined
  (`Reactor`).
- **Inside the process only:** the clock thread (`Clock`), the HID twin
  counts (`Reader`), the platform client (`Owner`), the guest's shared pages,
  the module and handle tables.

Several of these also run earlier, when the last thread ends, and the prefix's
shared tables recover from a process that was killed. That is for a process
that cannot clean up, not a reason to stop doing it.

## Rules out

- Leaving the runtime object whole at exit, or a second, shorter list of
  things to do at exit beside the destructors.
