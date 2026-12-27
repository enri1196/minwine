# D1254. MiniDumpWriteDump writes every thread (amends D782, D786, D1193)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1358
- **Superseded by:** —

The thread list of a minidump has every thread of the calling process, each with
its registers and its stack, in both widths. D782 wrote one thread. The others
are stopped for the time of the call (inferred), and the calling one comes first.

Native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`) has five threads in the
list of a five-thread program, all with the full `CONTEXT`
(`m11_wow64_context_probe`, section `dump`).

- **The writer's registers in the list are its own**, those inside the call. The
  exception stream has the ones of the exception, in a context of its own.
  On Windows the two differ too (`m11_wow64_dbghelp`, "an x86 CONTEXT"). That the
  list's are the writer's own is inferred.
- **Exception information is sign-extended** in a 32-bit dump
  (0x80000001 becomes 0xFFFFFFFF80000001); the exception's address is
  zero-extended. D1193 had inferred zero extension for both.
- A thread that starts or ends while the list is made may be missing. At most
  256 threads are written (minwine's own limit).

Each stack runs from ESP (RSP) to its base. On Windows the failed lines "its
stack", "the stack's contents" and "in the memory list" show that something
differs there, and do not say what. The program now prints the observed ranges.

Windows writes more streams (21 and 22, and a longer misc information). They are
left out, as in D786.

"another process is refused (rule)" failed too: Windows does something other than
fail there with minwine's error. minwine keeps D782's refusal, and the program
prints the answer.
