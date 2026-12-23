# D1079. The heap releases nothing once process exit has begun (amends D48, D393)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Once `RtlExitUserProcess` has ended the other threads, no heap of
the process gives memory back. `HeapFree` of a busy block succeeds and leaves
the block busy, with its contents; a second `HeapFree` of it therefore succeeds
too. A large block stays mapped, a `HeapReAlloc` that moves leaves the old block
as it was, and `HeapDestroy` ends the heap but keeps its memory. A pointer that
is no busy block still fails, as in D48. The user made the call on 2026-12-23.

**How.** The heap's layout sequence (D393) turns odd for good. A thread cache
already refuses a block while the sequence is odd, so every free reaches the
locked path, and only that path tests for the exit: the caches' path has no new
instruction. A heap created during the exit starts out odd.

**Context.** DXVK-NVAPI v0.9.3 frees a block twice in its static destructors
after a D3D11 device was used and `NvAPI_Unload` was not called. The second
destructor walks a list through the freed block. minwine had given the block out
again in between, so the walk read another object's data as a pointer:
0xC0000005 after `main` had returned.

**What is known, and from where.**
- Observed under minwine, on an AMD card with DXVK-NVAPI's test overrides: the
  double free, and that all exit cases of v0.9.3 and of Proton Experimental's
  build end with 0 with this change.
- Observed under Wine 11.23: the same block is freed twice. Its first word is
  still 0 there, so the walk ends by luck.
- Not known: what Windows does with the second free. D393 says that Windows
  overwrites the first word of a freed block; that is inferred, and this
  decision does not rest on it.

**Measured** (25 interleaved samples each, release build, one PC, 2026-12-23):

| workload | before | after |
|---|---:|---:|
| `heap-alloc-free` (one thread) | 13.38 ns | 13.37 ns |
| `heap-contention` (four threads) | 46.25 ns | 46.70 ns (+1.0%) |

The second difference is within what code layout alone moves (D324).

**Consequences.**
- A DLL that allocates and frees in a loop during its detach grows the process
  until it ends.
- `HeapSize` and `HeapValidate` of a block freed during the exit still find it.

**Rejected, each measured in a scratch build.** Encoding the free-list link so
that it is never 0, and moving it into the block header so that freed contents
stay: neither fixes the case, because the block is reused. Calling
`NvAPI_Unload` for the program: a rule for one DLL in the core.

Rests on D48, D73, D115, D393.
