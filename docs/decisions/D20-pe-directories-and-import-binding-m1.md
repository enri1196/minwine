# D20. PE directories and import binding (M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M1
- **Amended by:** D968, D969
- **Superseded by:** —

**Parsing.** goblin still parses and validates the headers. The relocation, export, import and TLS directories are read by our own bounded parsers in `crates/pe`, working on the mapped image, where an RVA is an offset. That keeps every bound explicit (`PeError` for each failure) and makes the whole path a fuzz target (D23). Limits: 65,536 exports or names, 4,096 imported DLLs, 65,536 imports per DLL, 1,024 TLS callbacks, 4,096-byte names of printable ASCII.

**New validation.** `SectionAlignmentTooSmall`, `SectionOverlap`, `SectionOutOfImage` and `SizeOverflow` replace the old catch-all `BadSectionLayout`, which now covers only unaligned or empty sections. Address plus size is checked in 32 bits, as the format stores it.

**Rules where the plan was silent, following Windows:**

- An image with no relocation directory loads at any base, unless `IMAGE_FILE_RELOCS_STRIPPED` is set. Load bases must be 64 KiB aligned. Relocation checks the whole directory before writing anything.
- A forwarder is split at its last `.`, and its module part always names a DLL (`.dll` is appended).
- When a forwarder leads to an API set, the **forwarding module** is the importer for the `importer=host` exceptions. So kernel32 forwarding into `api-ms-win-core-processthreads-*` reaches kernelbase, not kernel32 again.
- An `api-`/`ext-` name the schema doesn't list is looked up as an ordinary DLL name. A contract the schema lists with no host fails (`ApiSetNoHost`).
- Forwarder chains stop after 16 hops (`ForwarderTooDeep`), so cycles fail.
- Binding is all or nothing: every import is resolved before any IAT slot is written. A missing export is an error until M4's fail-closed thunks exist. The delay-load directory is never read.
- `pe::tls` takes the base the image's pointers currently refer to, so it reads the same directory before and after relocation.

**Fuzzing found a bug in M0's `pe::map`.** A section with `SizeOfRawData = 0` may carry any `PointerToRawData`. `parse` correctly ignored it, but `map` still sliced the file there and panicked. Fixed, with a regression test.
