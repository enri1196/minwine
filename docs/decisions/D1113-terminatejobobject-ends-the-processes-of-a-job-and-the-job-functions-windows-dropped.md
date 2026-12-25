# D1113. TerminateJobObject ends the processes of a job, and the job functions Windows dropped (amends D798)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1157, D1260
- **Superseded by:** —

**Decision.** `NtTerminateJobObject` (204) ends every process of the job with the code
given: the member children, the processes they created in turn, and last the calling
process, when it is in the job. The user agreed the scope on 2026-12-24.

## Which processes

A process is found in the prefix's process family (D534) by its creator. Learn has a
child belong to its creator's job.

- **Only minwine's.** The walk starts at the job's member children, which this process
  started, and goes on through the family's table. A slot of the table is reused, so a
  creator must still hold its slot generation, and a child must have started after it.
  A process outside the family is never looked at, nor signalled.
- **Left out:** the processes a member had already created when it was assigned. They are
  not in the job.
- **Not found:** a process whose creator in the job has already ended
  (`limit job-orphans`).
- **Breakaway.** When the job allows breakaway, only the direct members end: which
  descendant broke away is not known.
- The handle needs `JOB_OBJECT_TERMINATE` (Learn). A job without processes is a success.

A job handle that closes with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` still ends the
direct members only (D798): this decision does not change it.

`CreateProcess`'s job list attribute (D1110) adds a child to its jobs, and a child whose
parent attribute names another process joins the jobs of that one that are known here.

## The others

- `CreateJobSet`: `ERROR_NOT_SUPPORTED` for a set, `ERROR_INVALID_PARAMETER` for fewer than two jobs
  or a flag (inferred). minwine has no job hierarchy.
- `QueryIoRateControlInformationJobObject` and `SetIoRateControlInformationJobObject`: a failure.
  Learn: not supported since Windows 10 version 1607. The error, 50, is inferred.
- `FreeMemoryJobObject` frees a heap block.
- `WinExec` is `CreateProcessA`, and does not wait for the program's first
  `GetMessage`. A file that is no program is `ERROR_BAD_FORMAT` (Learn); 33 for a success and 0
  for errors Learn does not list are inferred.

The probe `tests/guest-progs/m11_k32_procmem_probe.c` asks what is inferred here.

## What it rules out

Ending a job through host process groups, sessions or cgroups, and any search of the
host's processes.

Case `m11_k32_create`.
