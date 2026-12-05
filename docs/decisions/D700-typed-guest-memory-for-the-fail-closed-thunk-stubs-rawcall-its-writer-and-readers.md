# D700. Typed guest memory for the fail-closed thunk stub's RawCall: its writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The `RawCall` that the fail-closed thunk stub (D54) builds in
machine code is `nt_types::RawCall` (136 bytes, D3): `nr` (`u32`) at 0,
`argc` (`u32`) at 4, `args` (16 `u64`s) at 8, asserted at these literals
in `nt-types` `syscall.rs`. The stub's displacements are computed from the
struct (`offset_of!`) and `MAX_ARGS`, with const asserts that they are the
bytes written by hand before: the record at `rsp+0x20` above the 32-byte
shadow space, `nr` at `rsp+0x20`, `argc` at `rsp+0x24`, `args[0]` at
`rsp+0x28`, `rep stosq` of 15 qwords from `rsp+0x30` to the record's end,
and a 0xB8-byte frame that leaves `rsp` 16-byte aligned. This is the D
entry D688 rule 8 asks for (its "the fail-closed thunk stub's use of
`RawCall`"), written with the commit that types it (the step 7 audit's
part 2 §I unit 3). No byte of the stub changes; a loader test compares it
with the hand-written bytes.

**Writer.**
- Loader `thunks.rs` `stub`: the machine code, placed by runtime
  `modules.rs` at the start of each thunk region (`ThunkPool`). It stores
  `nr` (`MinwineFailClosedThunk`), `argc` 1 and `args[0]` (the thunk's id,
  ECX zero-extended), zeroes the other 15 arguments, and passes the
  record's address to the gate entry in RCX.
- The record's other writers are not new here: ntdll's stubs,
  guest-common `ptr::gate_call`, every DLL's `call_e` and the C guest
  programs build the same `#[repr(C)]` struct or its C copy (D3).

**Readers.**
- Runtime `dispatch.rs` `dispatch`: copies the first 120 bytes, reads
  `argc` at its `offset_of!`, copies the rest only for a call with more
  arguments than fit (D312), and decodes the copy with
  `RawCall::from_bytes`.
- nt-abi `local::decode` (`MinwineFailClosedThunk(id)`: the id is
  `args[0]`'s low 32 bits), then runtime `dispatch.rs` logs the import's
  name and ends the process with `STATUS_NOT_IMPLEMENTED`.

**What this rules out.** Hand-written displacements in the stub, or a
change of `RawCall`'s layout, of the stub's frame or of the argument count
it zeroes without changing the struct's asserts, the stub, its test and
this entry. A change that moves a byte of the stub is a guest ABI change
and goes in `docs/abi.md`.
