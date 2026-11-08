# D68. The M5 gateway benchmark (M5)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** M5
- **Amended by:** —
- **Superseded by:** D89

`cargo xtask bench` (D67) on the development machine: AMD Ryzen 7 9800X3D (8 cores, 16 threads), Linux 7.2.10 (CachyOS), release build, 10^6 calls each, three runs that agreed within 5%:

| call | inproc | ring | ring overhead |
|---|---:|---:|---:|
| `NtClose` of an invalid handle | 193 ns | 2,390 ns | ~2,200 ns |
| `NtWriteFile` of 256 bytes to `\??\NUL` | 570 ns | 2,960 ns | ~2,400 ns |

- A trivial call costs about 2.2 µs more over the ring. That is two cross-process futex wake-ups (request, then response) and the scheduler moving each thread on and off a CPU; no spinning (D64).
- The guest-memory part costs about the same under both gateways: the extra ~370 ns of the small write over `NtClose` is mostly one `process_vm_readv` of 256 bytes plus the `IO_STATUS_BLOCK` copy-out, against our own pid in-process and the child's over the ring.
- So a broker call costs about 2.4 µs, and the ring hop is ~90% of that.

These are the inputs M6 asked for (D62, D64). Nothing is decided here: whether object state moves into shared memory (`futex_waitv`), and whether a short spin before the futex wait pays off, are M6's decisions.
