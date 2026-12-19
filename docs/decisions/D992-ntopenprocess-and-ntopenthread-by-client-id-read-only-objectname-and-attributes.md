# D992. NtOpenProcess and NtOpenThread by client id read only ObjectName and Attributes

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When `NtOpenProcess` or `NtOpenThread` gets an `OBJECT_ATTRIBUTES` with no
`ObjectName`, the open goes by client id. Only the structure's
`ObjectName` and `Attributes` are read then. `Length` is not checked, so an
all-zero structure is accepted. With an `ObjectName`, the structure is
checked as every other object open checks it (`Length` must be the
structure's size, or the call fails with `STATUS_INVALID_PARAMETER`). An
unreadable structure is still `STATUS_ACCESS_VIOLATION`.

## Context

- **Observed under minwine.** God of War Ragnarok's PS PC SDK packer
  starts `runtime.dll` as a child process (D991). The child opens its
  creator with `NtOpenProcess(&h, 0x101001, &oa, &cid)`, where `oa` is
  all zero and `cid` names the parent's pid. Before this decision minwine
  checked `Length` and answered `STATUS_INVALID_PARAMETER`. The packer then
  called a null pointer at `runtime.dll+0x4286B1` and the child died
  (stop 1 of the packer work on 2026-12-19).
- **Inferred, not natively probed.** The packer is built for Windows and
  makes this call there, so Windows must accept it. ReactOS's
  `NtOpenProcess` reads only `ObjectName` and `Attributes` from the
  structure, in the same way. No native run of minwine's own observes the
  rule. A probe that opens the current process with a zeroed, a short
  (`Length` 0x10) and a named `OBJECT_ATTRIBUTES`, plus a client id, would
  confirm it.

## Consequences

- `nt_abi::read_open_by_id_attributes` decodes the structure for the two
  calls. `nt_abi::read_object_attributes` keeps its checks for every other
  call.
- The case `nt_abi::tests::open_process_and_get_next_process_decode` covers
  three things: the zeroed structure, a name with `Length` 0
  (`STATUS_INVALID_PARAMETER`) and an unmapped structure.
- The rule is not widened to other opens, which keep their `Length`
  check.
