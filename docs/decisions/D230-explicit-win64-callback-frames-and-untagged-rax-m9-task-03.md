# D230. Explicit Win64 callback frames and untagged RAX (M9 Task 03)

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-08 before implementation. The bridge accepts an owned,
explicit frame of 0–16 eight-byte argument slots (four register slots, up to
12 declared stack slots). Scalar FP arguments in positions 0–3 also populate
XMM0–3; vararg duplication uses the same bits in general registers. Larger
aggregates use caller-owned guest storage and an explicit pointer, including
hidden result/this arguments for COM. Vectorcall and FP/aggregate return
adaptation belong to the consumer that needs them; this bridge returns integer
or pointer RAX. Invalid argument counts fail rather than truncating.

Normal RAX is an untagged u64. A separate SysV return word carries Returned,
process-exit or thread-exit kind. Only explicitly narrow consumers (DLL BOOL,
thread DWORD, NTSTATUS) truncate to u32. The existing gate status encoding
remains 32-bit plus private exit tags; tags never share a callback value.
Nested calls retain the existing guest-stack switch, host-stack reserve,
MAX_NESTING, gate preservation of RSI/RDI/XMM6–15, GS and guest SEH path.
Exceptions cannot unwind Rust frames; nested terminal outcomes propagate.

Authority: [Microsoft x64 ABI](https://learn.microsoft.com/en-us/cpp/build/x64-calling-convention)
and the pinned SDL 3.4.20 headers. No Wine implementation is used.
