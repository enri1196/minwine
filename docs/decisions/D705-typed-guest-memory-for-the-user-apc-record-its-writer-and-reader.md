# D705. Typed guest memory for the user APC record: its writer and reader

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The record that `MinwineNextUserApc(Apc)` (Local call 87,
D249) fills is one `#[repr(C)]` struct, `nt_types::abi::UserApcRecord`
(32 bytes, no padding): `routine` (`u64`) at 0, `context` at 8,
`argument1` at 16 and `argument2` at 24, the `ApcRoutine` and the three
arguments (`ApcArgument1` to `ApcArgument3`) that `NtQueueApcThread` took.
This is the D entry D688 rule 8 asks for ("the APC record"), written with
the commit that types it (the step 7 audit's part 2 §I unit 4). No byte or
offset changes: the struct is asserted at the literals of the `[u64; 4]`
both sides used, positionally, before.

**Writer.**
- Runtime `apc.rs` `next_user_apc`. It first writes the 32 bytes as zero,
  the probe that the record is writable before any APC is taken (a bad
  pointer loses none, D249). Then, with an APC taken, it writes the whole
  record once. With none queued it writes nothing more and answers
  `STATUS_NO_MORE_ENTRIES`.
- nt-abi `local.rs` decodes the call's one argument as a
  `GuestPtr<UserApcRecord>` (`out_ptr`, 8-byte alignment): NULL is
  `STATUS_ACCESS_VIOLATION`, a misaligned record
  `STATUS_DATATYPE_MISALIGNMENT`.

**Reader.**
- ntdll `stubs.rs` `run_user_apcs`: the record is a local on its stack,
  passed by address; after each `STATUS_SUCCESS` it calls
  `routine(context, argument1, argument2)` through
  `minwine_call_user_apc` (D251) and asks again. Nothing else reads it.

**Rules out.** A second definition of the record on either side (no
`[u64; 4]`, no host byte offsets), and a size or offset change without a
new entry and a change to both sides in one commit. Host tests read it
through the struct.
