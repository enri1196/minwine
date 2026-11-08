# D64. The ring: layout and call protocol (decided before M5)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** D89

**The memfd** is created and sized by the broker, then sealed with `F_SEAL_SHRINK | F_SEAL_GROW`: a guest that could `ftruncate` it would make the broker take SIGBUS on its own mapping. Layout, in 4 KiB pages:

| page | contents |
|---|---|
| 0, header | magic, version, slot count and size; the bootstrap area (D65); the exit record (D66) |
| 1 + i, slot i | 0x00 `req_seq` (u32, futex); 0x04 `resp_seq` (u32, futex); 0x08 reply kind (0 return, 1 exit process); 0x0C status; 0x40 the `RawCall` (136 bytes); the rest reserved |

One page per slot keeps threads off each other's cache lines and leaves room for inline buffers later. There are 256 slots (about 1 MiB), a hard ceiling on threads that M9's limits can only lower. The child maps the ring outside the guest range, so a guest pointer into a slot fails the guest-range check (D65) under both gateways.

**A call** uses two counters, one per direction, as shared (not `FUTEX_PRIVATE`) futexes:

- The calling thread writes the `RawCall`, sets `req_seq = n + 1` (release) and wakes it, then waits until `resp_seq == n + 1` (acquire) and reads the kind and status.
- The slot's broker worker waits until `req_seq` changes. A value other than `last + 1` means the guest corrupted its slot: the child is killed (D66). Otherwise it copies the 136 bytes once, decodes and handles the call, writes the kind and status, sets `resp_seq` (release) and wakes it.
- The broker never reads the slot again after the copy, so rewriting it mid-call has no effect (the M9 escape test "rewriting the ring slot during a call").
- No spinning in M5; the M5 benchmark (D66) decides whether a short spin pays off.

**Code.** The shared mapping, its atomics, futex, fork/exec and pidfd are a safe `sys::ring` API (unsafe stays in `sys`). In `gateway`, which stays `forbid(unsafe)`, the child side is a `RingGateway` implementing `NtGateway`, so the runtime is unchanged, and the broker side is a server with one worker per slot under the existing broker lock.
