# D699. Typed guest memory for the inverted function table: its writer and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `KiUserInvertedFunctionTable`, ntdll's data export (D77), is
one `#[repr(C)]` struct, `nt_types::abi::InvertedFunctionTable` (0x3010
bytes): `CurrentSize` (`u32`) at 0, `MaximumSize` at 4, `Epoch` at 8,
`Overflow` at 0xC, then 512 `nt_types::abi::InvertedFunctionTableEntry`
(0x18 bytes: `FunctionTable` `u64` at 0, `ImageBase` at 8, `SizeOfImage`
`u32` at 0x10, `SizeOfTable` in bytes at 0x14) from 0x10. This is the D
entry D688 rule 8 asks for a layout minwine shares between the host and a
guest DLL, written with the commit that types it (the step 7 audit's part
2 §I unit 10). No byte, offset or store order changes: the structs were
asserted at the literals `layout::inverted_function_table` held before it
was retired.

**Where the layout comes from.** D77 chose Windows 10's user-mode
`INVERTED_FUNCTION_TABLE`. No native run has looked at it: these offsets
are the ones D77 and `docs/abi.md` give, which match phnt's declaration as
recalled. phnt declares `Overflow` as a `BOOLEAN` followed by a 3-byte
hole; minwine writes the four bytes as a zero `u32`, the same bytes, and
nothing reads them.

**Writer.**
- Runtime `modules.rs` `write_function_table`, under the loader lock, at
  the end of every load and before an unload releases memory. Four
  separate stores in this order, which readers rely on (D688 rule 10):
  `Epoch` (odd), the entries in use (each encoded from an
  `InvertedFunctionTableEntry`, sorted by image base), the 16-byte header
  (`CurrentSize`, `MaximumSize` 512, `Epoch` still odd, `Overflow` 0),
  then `Epoch` (even). The offsets come from the struct (`offset_of!`); it
  is never written whole.

**Readers.**
- rtl `unwind.rs` `lookup_image` (ntdll's `RtlLookupFunctionEntry`,
  `RtlPcToFileHeader`, the dispatcher's function lookup and its readable
  check): `Epoch` with acquire ordering, `CurrentSize` (clamped to 512),
  a binary search over the entries (each read as an
  `InvertedFunctionTableEntry`), then `Epoch` again, retrying if it was odd
  or changed. No lock.
- ntdll `except.rs` holds the storage: `[AtomicU32; 0x3010 / 4]`, sized
  from the struct, so no Rust reference covers memory the runtime writes
  (D688 rule 1). It reads it only through `lookup_image`.
- A program can read the export too, as on Windows.

**What this rules out.** A second definition of the table, a whole-struct
write of it, or a change of an offset, of its size or of the store order
without changing the writer, every reader, `docs/abi.md` and this entry.
