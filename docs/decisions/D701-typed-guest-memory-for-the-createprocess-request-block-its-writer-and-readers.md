# D701. Typed guest memory for the CreateProcess request block: its writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The request block of the private
`MinwineCreateProcess(Request)` call (D278, D655 item 4, D674 item 7) is
one `#[repr(C)]` struct, `nt_types::create_process::CreateProcessRequest`
(144 bytes, no implicit padding, 8-byte aligned): `Image` (`u64`) at 0,
`ImageLength` (`u32` units) at 8, `CreationFlags` at 0xC, `CommandLine` at
0x10, its length at 0x18, `STARTUPINFO.dwFlags` at 0x1C, `Environment` at
0x20, its length at 0x28, `Flags` (`FLAG_*`) at 0x2C, `CurrentDirectory` at
0x30, its length at 0x38, `HandleCount` at 0x3C, `HandleList` at 0x40, the
three standard handles (`[u64; 3]`) at 0x48, then the outputs, process
handle at 0x60, thread handle at 0x68, process id (`u32`) at 0x70 and thread
id at 0x74, then `Pseudoconsole` at 0x78, `RuntimeData` at 0x80, its length
in bytes (`u32`) at 0x88 and a reserved `u32` at 0x8C. This is the D entry
D688 rule 8 asks for a layout minwine shares between a guest DLL and the
host, written before the commit that types it (the step 7 audit's part 2
§I unit 11, with part 1's §C row for kernelbase `create.rs`). No byte,
offset, bound or check changes: the struct is asserted at the literals
`layout::create_process` held, and that module's flags, bounds and creation
flags move unchanged to `nt_types::create_process`, which replaces it.

**Writer.**
- Kernelbase `create.rs` `create` (behind `CreateProcessW` and
  `CreateProcessA`): builds the whole block on its own stack, every field
  it does not set zero as the zeroed `[u64; 18]` it replaces left it, and
  passes its address as the call's one argument. After the call it reads
  the four outputs back through `GuestPtr` field reads into
  `PROCESS_INFORMATION`.

**Readers.**
- nt-abi `local.rs` `decode_create_process`: checks the block's address
  (NULL is `STATUS_ACCESS_VIOLATION`, not 8-aligned
  `STATUS_DATATYPE_MISALIGNMENT`), copies the 144 bytes in once with one
  read, and checks and follows only that copy (the flags, the bounds, the
  reserved word, then the strings, the handle list and the runtime data).
- Runtime `dispatch.rs` (`LocalRequest::CreateProcess`) and `launch.rs`
  use the decoded copy only.

**Output writers.**
- Runtime `dispatch.rs`: on success four writes in this order, the process
  handle, the thread handle, the process id and the thread id, at the
  struct's field offsets; nothing else in the block is written.

**What this rules out.** A second definition of the block, offsets written
by hand on either side, reading the block again after the copy, or a change
of an offset, of its size or of a bound without changing the struct, its
writer, its readers, `docs/abi.md` ("M9 CreateProcess") and this entry.
