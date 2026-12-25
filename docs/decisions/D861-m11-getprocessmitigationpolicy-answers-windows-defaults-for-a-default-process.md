# D861. M11: GetProcessMitigationPolicy answers Windows' defaults for a default process

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D1110, D1199
- **Superseded by:** —

**Decision.** kernelbase gains `GetProcessMitigationPolicy`. kernel32
forwards it to kernelbase; on Windows it forwards to
`api-ms-win-core-processthreads-l1-1-1`, which D860 maps to kernelbase. The
function answers, for any process, what Windows Server 2025 (26100)
answers for a process that asked for no mitigation. These values were
observed in native run 49113584341 of `m11_exports_probe` (`mitig-*`
lines, `docs/m11-evidence/three-games/run-49113584341/`).

## Observed answers

| policy | answer |
|---|---|
| DEP (0) | 8 bytes: `Enable | DisableAtlThunkEmulation` (3), `Permanent` TRUE; bytes 5 to 7 untouched |
| ASLR (1) | 5: `EnableBottomUpRandomization`, `EnableHighEntropy` (the probe exe has `DYNAMIC_BASE` and `HIGH_ENTROPY_VA`) |
| dynamic code, strict handle, system call disable, extension points, CFG, signature, font, image load, system call filter, payload restriction, child process, side channel, redirection trust (2 to 4, 6 to 14, 16) | 0 |
| options mask (5) | two ULONG64s `0x3333333333333303`, `0x0333333333333330`; 16 and 20 bytes succeed, 2 bytes fail with 87 |
| user shadow stack (15) | `0x100` (`CetDynamicApisOutOfProcOnly`) |
| user pointer auth (17) | FALSE, `ERROR_NOT_SUPPORTED` (50) |
| SEHOP (18) | 1 |
| 19, 20, 100, -1 | FALSE, `ERROR_INVALID_PARAMETER` |

- **Length.** Every other policy wants its structure's exact size; four
  bytes more or two bytes fewer gives FALSE with 87, and the buffer is left
  alone.
- **Handle.** A NULL or invalid process handle gives FALSE with
  `ERROR_INVALID_HANDLE`.
- **Buffer.** A NULL buffer faults (`0xC0000005`); there is no check.
- **Last error.** Success leaves the last error unchanged.

## Inferred, not observed

- The ASLR answer for an exe without both `DYNAMIC_BASE` and
  `HIGH_ENTROPY_VA` (minwine answers 1, bottom-up only).
- The options mask for 8 to 15 bytes (minwine writes one ULONG64) and for 24
  bytes or more (minwine writes two).
- The order of the checks: policy and length first, then the handle.
- That another process answers the same. minwine answers alike for every
  process and takes the ASLR flags from the calling process's exe.
- That client Windows answers the same. The run is Server; SEHOP in
  particular is on by default on Server and off by default on client
  editions.

## Honesty and D89

minwine enforces none of these mitigations. Its DEP is the host's NX, and
its ASLR is wherever the loader puts images. CFG, CET and the rest are not
checked at all. minwine is not a sandbox (D89), and no mitigation is a
security boundary in it.

The answers are still reported, because a program that reads them is asking
"what does a normal Windows process look like". The usual callers are
anti-tamper code, crash reporters, game launchers and runtime checks.
Answering FALSE or `ERROR_NOT_SUPPORTED` would make the process look broken
or hardened in a strange way, not more honest. A program that reads "DEP
on" and then relies on non-executable data finds that true on the host. A
program that reads "CFG off" or "dynamic code allowed" finds that true too.
The answer that does not hold is "SEHOP on". It is a statement about how the
system would treat a corrupt SEH chain, which x64 does not use for dispatch,
so no x64 program can observe the difference.

`SetProcessMitigationPolicy` stays absent. Accepting a request to enforce a
policy minwine does not enforce would be a fake success (invariant 5), and
reading it back would then have to lie.

## Rules out

- Per-process mitigation state.
- Changing the answers to describe minwine rather than Windows.
- Implementing `SetProcessMitigationPolicy` without a program that needs it
  and a plan for what it enforces.
