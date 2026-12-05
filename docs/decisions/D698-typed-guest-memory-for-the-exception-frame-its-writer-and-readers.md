# D698. Typed guest memory for the exception frame: its writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The frame the signal handler writes on the guest stack for
`KiUserExceptionDispatcher` (D76, `docs/abi.md` "Exceptions") is one
`#[repr(C, align(16))]` struct, `nt_types::abi::ExceptionFrame` (0x5C0
bytes): the `CONTEXT` (`abi::Context`) at 0, 0x20 zero bytes of room for a
`CONTEXT_EX` at 0x4D0, the `EXCEPTION_RECORD` (`abi::ExceptionRecord`) at
0x4F0, 8 zero bytes at 0x588, the `MACHINE_FRAME` (`abi::MachineFrame`,
five quadwords: RIP, CS, EFLAGS, RSP, SS) at 0x590, and 8 zero bytes at
0x5B8. This is the D entry D688 rule 8 asks for a layout minwine shares
between the host and a guest DLL, written with the commit that types it
(the step 7 audit's part 2 §I unit 9). No byte or offset changes: the
struct was asserted at the literals `layout::exception_frame` and
`layout::machine_frame` held before they were retired, and the zero bytes
are named fields, so a whole write covers only bytes the frame always had
(D688 rule 10).

**Writer.**
- `sys` `signals.rs`: `build_frame` fills an `ExceptionFrame` (the
  faulting registers, the FXSAVE image in `FltSave` up to the XMM
  registers' end, its last 96 bytes zero, the record, the machine frame)
  and `on_fault` writes it whole, in one copy, at `(RSP - 0x5C0) & ~15`
  before it returns through `sigreturn` with RSP at the frame, as before.
  Nothing else in the frame is written later.

**Readers.**
- ntdll `except.rs` `KiUserExceptionDispatcher` (assembly): the record's
  address is RSP plus `offset_of!(ExceptionFrame, record)`, the context's
  is RSP, and its unwind information (`.seh_pushframe`, then
  `.seh_stackalloc` of `offset_of!(ExceptionFrame, machine_frame)`)
  describes the machine frame, so every unwinder walks from the dispatcher
  to the faulting frame. These were the literals 0x4F0 and 0x590.
- rtl `unwind.rs` `virtual_unwind` (in ntdll and in the host tests): a
  `UWOP_PUSH_MACHFRAME` reads RIP and RSP at `MachineFrame`'s offsets (0
  and 0x18). ntdll's `minwine_consolidate` writes a machine frame of its
  own (D168) at the same offsets.
- The program: its handlers get the record and the context by address,
  and its own unwinders read the machine frame through the dispatcher's
  unwind information, as on Windows.

**What this rules out.** A second definition of the frame, a field
written after the whole copy, or a change of an offset or of the frame's
size without changing the writer, every reader, `docs/abi.md` and this
entry.
