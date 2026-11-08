# D67. The split gateway as built (M5)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** M5
- **Amended by:** —
- **Superseded by:** D89

D63 to D66 decided the design; this records what M5 refined while building it, and the four points the user answered when asked.

**Answered by the user:**
- **Fatal errors in the child go in the exit record.** The record carries a kind (fault, runtime error, panic), the exit code, the signal, RIP and fault address, and up to 256 bytes of message. A runtime that cannot start the process (guest range taken, exe or DLL refused) writes `<exe>: <reason>` with exit code 1, as `--gateway=inproc` exits 1. A panic hook writes `internal error: ...` with `STATUS_INTERNAL_ERROR`. The stores are plain atomics, so this works before any guest memory exists and from the hook; the broker prints the message, sanitized, as `minwine[guest]: ...`.
- **After the broker records the exit, it serves no more requests** on any slot, and the supervisor SIGKILLs the child if it has not exited within `EXIT_GRACE` (1 s). The recorded status still decides the exit code.
- **`MinwineLog` is capped at 64 messages per process** (`broker::diag::MAX_MESSAGES`); the 65th prints one `(further guest messages suppressed)` line and the rest are dropped. That is deterministic in tests and bounds the output to about 32 KiB.
- **The benchmark is a guest program** (`tests/guest-progs/bench_calls.c`, ntdll-only, timed with `NtQueryPerformanceCounter`), run by `cargo xtask bench` under each gateway with a release CLI. It measures the whole path (stub, gate, dispatcher, gateway, broker) and is not part of CI's pass/fail.

**The ring** (`sys::ring`, layout in `docs/abi.md`):
- The bootstrap area follows the slots (pages `1 + 256` on) instead of sharing page 0, so the slot pages stay where D64 put them and the area can hold a whole environment block. The header records its offset and length; it is at most 4 MiB (`MAX_BOOTSTRAP`).
- Sealed with `F_SEAL_SEAL` as well as `F_SEAL_SHRINK | F_SEAL_GROW`, so the guest cannot add seals (such as `F_SEAL_FUTURE_WRITE`) either. The child checks all three, the size, the magic `MWRN`, the version and the slot layout before it maps anything else, and exits 2 without a usable ring.
- Every access to the mapping is atomic (the other side may write any byte at any time); the `RawCall` is copied as 17 relaxed 64-bit loads after the acquire load of `req_seq`.
- **Both sides start a fresh slot from the counter value 0** (`gateway::ring::FRESH_SEQ`), never from what the slot holds: a worker that read the counter at start-up took a request the child had already posted for the baseline and never answered it (found by the gateway tests).
- A worker waits on its `req_seq` futex with a 1 s timeout as a backstop. Once the child is gone, the supervisor flips bit 31 of every served slot's `req_seq` and wakes it; no request can follow, since nobody else writes the ring then.

**Setup data.** The bootstrap holds the process and main thread ids as well (they were read through `gw.setup` before), the processor count, the exe's file name, the arguments and the environment: three `u32`s and length-prefixed UTF-8 strings, every length checked against what is left, trailing bytes refused. `--gateway=inproc` encodes and decodes the same bytes, and both gateways run the same `runtime::run_guest`. `InProcessGateway::setup` is now `with_broker`, which only the broker side uses. The broker makes the process cookie (`runtime::broker`).

**Identity.** `CallCtx` is the synthetic process 8 and thread 12 under both gateways: the runtime passes the bootstrap's ids to the in-process gateway, and the ring server takes them from the slot. `RingGateway` ignores the `ctx` argument of `NtGateway::call`, so the trait is unchanged. Its busy flag answers a second call while one is outstanding with `STATUS_INTERNAL_ERROR`, without touching the slot.

**The two calls.** `MinwineLog(Message, Length)`: `Length` is a `ULONG`, more than 512 bytes is `STATUS_INVALID_PARAMETER`. The broker prints each message on one line: control characters (newlines included), bidirectional overrides and invalid UTF-8 are escaped, so a message can neither forge a `minwine:` line nor send a terminal escape. `MinwineProcessStarted(Peb)` replaces `Broker::set_peb`. The runtime's own messages (`DllMain` failures, synthesized DLLs, fail-closed thunks, loader errors from `LdrLoadDll`) use `MinwineLog` under both gateways, so they read the same in both. A message needs guest memory for its text, so before the VA manager exists only the exit record can report.

**Exits.**
- `runtime::run_guest` ends every path with `Runtime::finish`: unless the broker already answered a call with `ExitProcess`, it sends `NtTerminateProcess(-1, code)`. That covers the entry point returning, a `DllMain` failure at start, and the gate's panic path.
- The order of D66, extended: the broker's own verdict first (protocol violation, `STATUS_FAIL_FAST_EXCEPTION`; a panic in a broker handler, `STATUS_INTERNAL_ERROR`, plan §8 invariant 10), then the recorded status, the exit record, a plain exit (`minwine: the guest exited without reporting a status (exit code N)`, with that code), and a signal death (`128 + signal`). A record's message is printed whatever decides the code, so a panic's text appears next to the `STATUS_INTERNAL_ERROR` the runtime then reports.
- The fault stopgap prints as before under `--gateway=inproc`; in the child it fills the record and calls `_exit`, and the broker prints the same line from the record's fields.

**The process side** (`sys::ring::process`):
- The broker opens `/proc/self/exe` with `O_PATH` at the start of `run`. That descriptor is often fd 3 itself, and `dup2(ring, 3)` would replace it (the first child exec'd the memfd and failed with `ENOEXEC`), so the child moves it above 3 first. Then `close_range(..., CLOSE_RANGE_CLOEXEC)` on everything but fd 3.
- The child's fds 0 to 2 are closed on exec, and Rust's start-up code reopens closed std descriptors as `/dev/null`, so nothing the child opens later can land on them. Nothing in the child writes to them: the panic hook and the stopgap use the record.
- The supervisor polls the pidfd every 100 ms (the exit grace needs a clock) and reads the status with `waitid(P_PIDFD, WEXITED | WNOWAIT)`, which keeps the zombie. Workers get `WORKER_GRACE` (2 s) to stop. A worker can still be inside a host call, such as a read of a terminal that never ends, and may then still write to the child's pid. In that case the broker reports and exits without reaping: the zombie keeps its pid until the broker is gone.
- The Yama check runs for `--gateway=ring` only, with a message that names `/proc/sys/kernel/yama/ptrace_scope` and `--gateway=inproc`.

**Gateway choice and tests.**
- `ring` is the default.
- `cargo xtask conformance` takes `--gateway inproc|ring|both`, `both` by default as in CI. Each run must pass on its own. Under `both`, the two runs must also agree on exit code, stdout, filtered stderr and `C:\work`, compared field by field and not only against the goldens: `null_deref`, for example, compares only `exit` and `stdout` with its golden. Outputs go to `target/conformance/<gateway>/<case>/`. A case gets 60 s (`CASE_TIMEOUT`), then it is killed and fails. Lines starting with `minwine[guest]: ` are dropped from stderr like `minwine: ` lines.
- The CLI tests run each case under both gateways. The ring-only tests:
  - a crash removes `C:\work` (D50's limit stays for `inproc`);
  - a guest killed by a signal reports it;
  - the slot-corruption test plays a hostile guest thread: it opens the child's `/proc/<pid>/fd/3`, maps it with `Ring::from_fd` and skips a request number, which ends the run with 0xC0000602;
  - the orphan test of D66 runs in its own test binary, `tests/orphans.rs`, because a subreaper collects every orphan of the test process.
