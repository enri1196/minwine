# D94. Dedicated full-status descriptor (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

The user selected an optional inherited descriptor (`--status-fd N`) for the
ring-free runtime's complete 32-bit terminal status. It carries one versioned,
machine-readable record, including fatal faults and host panics. Normal runs
remain quiet; guest stdout/stderr and the Unix low-eight-bit exit behavior
remain unchanged. Launchers must distinguish an absent/invalid record and a
host signal death from a reported NT status. SIGKILL cannot produce a record.

The first implementation is limited to `--gateway=inproc` during the staged
migration. Supplying it with the ring gateway is a usage error; the legacy
ring record stays until the separate transport-deletion checkpoint.

**Framing.** One 16-byte binary record: bytes 0..4 are ASCII `MWST`; offsets
4 and 6 contain little-endian u16 version (1) and record size (16); offsets
8 and 12 contain little-endian u32 terminal kind and full NTSTATUS. Kinds are
1 guest termination/entry return/last-thread exit, 2 fatal signal handler,
3 host panic, and 4 startup failure. Kind describes the reporting path: an
NTSTATUS raised by guest exception dispatch can be kind 1. Startup failures
with an NT error retain it; other host/loader failures use
`STATUS_UNSUCCESSFUL`. Existing Unix startup-error codes 1/2 remain intact.

**Descriptor.** N is an integer >= 3 naming an inherited writable pipe/FIFO
with O_NONBLOCK already set. Reject a blocking or read-only descriptor, a
regular file, device or socket, duplicates of the option, and invalid numbers.
Options stop at the exe as before. Validation failure, malformed CLI arguments
and unsupported gateway combinations are usage errors without a record.
The CLI retains its own F_DUPFD_CLOEXEC duplicate until process exit; it does
not close the inherited original or alter its flags. The launcher must keep
the shared open-file description nonblocking, dedicate the pipe to this run,
and close its own write ends after spawn to observe EOF. This is a one-run
CLI facility, not a reusable embedding API.

**Selection and publication.** A lock-free u64 CAS selects the first terminal
kind/status across NT process termination, last-thread exit, runtime setup
failure, fatal handlers and host panics. A separate atomic permits one
publication attempt of the selected value. Its single nonblocking write is
16 bytes, below PIPE_BUF; no retries, allocations, formatting, Rust stream
locks, NT-layer mutex or gateway calls occur in publication. SIGPIPE is
ignored explicitly so a closed reader yields EPIPE. A full/closed channel or
interrupted/failed publication does not change the selected exit status.
A fatal interruption during the publication attempt, or SIGKILL, may leave
no record; never manufacture a status from an absent record or Unix low byte.
Readers must validate magic, version, size, kind and exact length, and inspect
host wait status separately: WIFSIGNALED is host signal death even if a record
was already observed. Normal/fatal/panic Unix exits use the selected low byte.

The in-process CLI's panic hook selects/publishes STATUS_INTERNAL_ERROR and
exits the host process immediately, without running guest detach or unwinding
across guest frames. Fatal diagnostics use a separately opened nonblocking
stderr description, without Rust's stderr mutex; failed/short diagnostics are
best effort. The optional status pipe is separate from guest stdout/stderr.
Regular redirected diagnostic files still have ordinary filesystem latency.
