# D180. The printf fprintf-to-file throughput workload (M8b Task 20)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-05 before implementation or making `printf` ready. The user
explicitly authorized starting Task 20 while Task 19 remains PROGRESS: its
required stream path is already covered by `crt_corpus19`. This waives the
task-order dependency only; Task 19's status and remaining obligations stay.

- **Workload.** Define the first ready `printf` workload, previously deferred
  in D91/D99. Use the CRT fixture level and llvm-mingw's normal UCRT startup.
  Before timing, select `setlocale(LC_ALL, "C")`, open `printf-output.bin` with
  `fopen(..., "wb")` in the runner-owned working directory, and install a
  static 65,536-byte buffer with `setvbuf(..., _IOFBF, ...)`, checking both
  results. No I/O occurs on that stream before `setvbuf`.
- **Timed boundary.** With the existing QPC clock, time exactly 100,000
  `fprintf` calls, including loop/return checks, followed by one checked
  `fflush`. Each call uses `%08u %s %.6f\n`, `(unsigned)i`, `"minwine"`,
  `1.25`, for i=0..99,999 and must return 26. UCRT startup, locale selection,
  opening, buffer installation, readback, closing and reporting are outside
  the guest-timed batch. This measures fprintf-to-file throughput: userspace
  formatting and buffered file writes, not durable-storage synchronization.
  Do not link COMMODE.OBJ, enable commit mode, or add `FlushFileBuffers`.
- **Validation.** After timing and before closing the writer, open a separate
  binary read stream. Read and compare all 100,000 records (2,600,000 bytes),
  then require EOF with no read error and check both closes. Generate the
  eight decimal digits using division/remainder only and compare the fixed
  suffix ` minwine 1.250000\n` directly. Expected bytes never come from a
  printf implementation or Wine. Reading while the writer remains open
  demonstrates the checked flush's file-visible effect without letting
  fclose supply a missing flush. Keep the output file as run-owned evidence.
  One operation is a record passing both the timed return check and final
  content validation; failure anywhere exits nonzero without a result.
- **Protocol and imports.** Keep manifest schema 2, guest timing, and result
  protocol 1 unchanged: `MWBENCH 1 printf operations=100000 ticks=T
  frequency=F checksum=100000` on a single line through `bench.h`'s WriteFile
  reporting path. Add an optional diagnostic-output hook so this fixture's
  failures go to stderr; default ready workloads retain their output paths.
  Remove the M8a-only printf deferral guard. Extend common-import admission
  only for `printf` to standard `ucrtbase.dll` and `api-ms-win-crt-*.dll`
  imports; all workloads still reject empty/private `Minwine*` imports and
  other DLLs. Existing ready workloads retain their Windows-only admission,
  parameters and behavior. The guest builder already discovers `*.c` with
  `// level: crt`; no new build system or dependency is needed.
- **Measurement scope.** Smoke is correctness/protocol evidence only. D99's
  byte-identical workload, sampling and failure rules, D101's GE-Proton
  launch/pin and publication rules, and D102's installed Wine reference
  remain in force for future comparisons. This task performs no Wine oracle
  run, engine download, comparison or publication and makes no speed claim.
  Changing this ready workload later requires a new ID or protocol version.

Microsoft Learn sources actually read on 2026-11-05 (article bodies were
available despite the site's generic authorization banner):

- [fprintf](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fprintf-fprintf-l-fwprintf-fwprintf-l?view=msvc-170):
  formats arguments into a stream, returns bytes written or a negative error;
  the plain form uses the current locale.
- [setvbuf](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/setvbuf?view=msvc-170):
  call before stream I/O, full buffering uses the supplied array/size, and
  success returns zero. The chosen even size is within its documented range.
- [fflush](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fflush?view=msvc-170):
  transfers buffered output to the underlying file/device, retains the open
  stream, and returns zero on success or EOF on failure; operating-system
  buffering and the separate commit-to-disk option limit durability claims.
- [fopen / wb](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fopen-wfopen?view=msvc-170):
  `w` creates/truncates for writing, `b` suppresses CR/LF translation; the
  default commit flag is off unless explicitly changed or COMMODE.OBJ linked.

These are documented Windows contracts, not a claim of a native Windows
benchmark execution in this session. No Wine output supplies expected bytes.
