# D66. Exit, crashes, diagnostics and the gateway choice (decided before M5)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** D89

**Supervision.** A supervisor thread in the broker polls the child's pidfd (D62). When the child exits it cancels the workers, wakes their futexes, joins them, and then reaps (D65). The broker never waits for the child to answer anything: a guest that computes or sleeps forever is a legitimate program, and CPU and wall-clock limits are M9's. Hangs in CI, in either direction, are caught by a per-case timeout in `cargo xtask conformance`.

**Exit codes.**
- Every orderly exit goes through the broker: when the entry point returns, the runtime sends `NtTerminateProcess` itself, so the broker always records the full status first (plan §4.1).
- The fault stopgap cannot make a gate call from a signal handler, and the child has no stderr. It stores `{signal, rip, fault address, exit code}` in the header's exit record (plain stores, safe in a handler) and calls `exit_group`. The broker prints the message the stopgap prints today ("minwine: unhandled SIGSEGV at rip=…, fault address …; exiting with 0xC0000005").
- Order of precedence: the status the broker recorded, then the exit record, then a signal death as `128 + signal` with "minwine: guest killed by SIG…". The record is guest-writable, so a guest can choose its own exit code, as `ExitProcess` lets it anyway.
- A ring protocol violation kills the child (`pidfd_send_signal(SIGKILL)`) and exits with `STATUS_FAIL_FAST_EXCEPTION` (0xC0000602), the nearest Windows meaning.
- The parent survives a guest crash, so under the ring gateway it removes the temporary work directory then too, which lifts D50's limit.

**Broker death.** `PR_SET_PDEATHSIG` (D63) kills the child. The test makes itself a child subreaper (`PR_SET_CHILD_SUBREAPER`), runs `minwine` on a guest blocked reading stdin, SIGKILLs the broker, then reaps the orphaned child and checks it died of SIGKILL promptly.

**Diagnostics.** The child has no stderr, so the runtime's own messages (missing DLLs, fail-closed thunks) go through a broker call, `MinwineLog(ptr, len)`, bounded to 512 bytes and rate-limited because guest code can call it. After M9 the runtime is as untrusted as the guest, so the broker prints these as `minwine[guest]: …`, apart from its own `minwine: …` lines; conformance drops both prefixes from stderr comparisons.

**Choosing the gateway.** `--gateway=inproc|ring` (plan §2). The default is `ring` once M5's exit criterion passes: it is the production architecture and M9 needs it. `inproc` stays as the reference and for debugging the guest and broker in one process; from M9 it requires `--unsandboxed`. `cargo xtask conformance --gateway both` runs every case under both and requires identical results, and the CLI tests run under both.

**Benchmark.** 10^6 trivial calls under each gateway (`NtClose` of an invalid handle), and a call that reads a few hundred bytes of guest memory (`NtWriteFile` to the null device), in ns per call, recorded in the decision log. M6 decides the `futex_waitv` question (D62) and spinning (D64) from these numbers.

**Left for later.** Moving `KUSER_SHARED_DATA` into the ring memfd, so that M9's "mmap only the ring memfd" rule holds without exception and the clock can run in the broker, is M9's to decide.
