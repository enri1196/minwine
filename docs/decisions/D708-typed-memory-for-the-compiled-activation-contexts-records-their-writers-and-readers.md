# D708. Typed memory for the compiled activation context's records: their writers and readers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The records of D313's compiled context (amended by D319)
become `#[repr(C)]` structs with one definition that its writer and its
readers use (D688 rules 5 and 8). This entry names each record, its bytes,
its writer and its readers. No byte changes: every record keeps today's
size and offsets, and `manifest::compile` writes the bytes it wrote
before. This is the step 7 audit's part 2 §G unit 10.

The blob is a format (D688 rule 12): its readers check it with
`manifest::blob::Blob::new` before they read a record, and they read each
record from bytes with `Plain::read_from`, never as a view of guest
memory. The writer writes each record with `Plain::write_to`.

**minwine's records, in `manifest::blob`.** Strings are a `Str` (8 bytes:
`off` at 0, `len` at 4, in bytes, offsets from the blob's start).
- **`Header`, 80 bytes:** `magic` (`mwAC`) at 0, `version` (1) at 4,
  `total` at 8, `sections` (8) at 12, then eight `SectionTable`s (8 bytes:
  `off` at 0, `count` at 4) from 16.
- **`AssemblyRecord`, 48 bytes:** `flags` at 0, `identity` at 4,
  `directory` at 12, `manifest` at 20, `name` at 28, `version` (two words,
  `a << 16 | b` and `c << 16 | d`) at 36, a reserved zero word at 44.
- **`SettingRecord`, 24 bytes:** `namespace` at 0, `name` at 8, `value` at
  16.
- **`RunLevelRecord`, 8 bytes:** `level` at 0, `ui_access` at 4.
- **`KeyedRecord`, 20 bytes** (DLL redirection, window classes, ProgIDs):
  `key` at 0, `roster` at 8, `data` at 12.
- **`ComRecord`, 40 bytes:** `clsid` at 0, `roster` at 16,
  `threading_model` at 20, `progid` at 24, `dll` at 32.

**Windows' records, in `nt_types::abi`,** which ntdll copies to the
program or points it at:
- **`CompatibilityContextElement`, 32 bytes** (`winnt.h`
  `COMPATIBILITY_CONTEXT_ELEMENT`): `id` (`GUID`) at 0, `kind` (`Type`)
  at 16, a zero hole at 20, `max_version_tested` at 24. The compatibility section
  holds these as Windows returns them (run r1: type 3 for
  `maxversiontested`).
- **`ActCtxDataDllRedirection`, 20 bytes, and its path segment, 8
  bytes**, the DLL redirection's `lpData`; **`ActCtxDataWindowClassRedirection`,
  24 bytes**, the window class's. The names are ReactOS's and phnt's
  (`ACTIVATION_CONTEXT_DATA_DLL_REDIRECTION` and so on), not the SDK's.
  Run r1 shows `ulLength` 20 for a DLL entry and a versioned class name
  read through the window class data; the other fields' meanings are
  inferred from those headers, as D313 took them.

**Writers.** `manifest::compile::compile`, run by:
- the runtime's `actctx.rs`, for the process default context it puts in
  `PEB.ActivationContextData`;
- kernelbase `actctx.rs`, for `CreateActCtx`.

**Readers,** all through `Blob`:
- ntdll `actctx.rs` (section lookups, the query classes, and
  `RtlCreateActivationContext`'s header check before its copy);
- kernelbase `actctx.rs`;
- combase `guid.rs` and `activate.rs` (COM servers and ProgIDs, D319);
- comctl32 `lib.rs` (the assemblies);
- the runtime's `actctx.rs` (settings), and `manifest::policy` (the
  compatibility section and the code page setting).

guest-common `ptr::activation_context_total` still reads the header's
`total` as the third `u32` (D689), since guest-common does not depend on
`manifest`.

**Context.** D688 rule 8 lists D313/D319 as already recorded and asks
each such entry to name its structs when they land, as D690 did for D168
and D693 for D321. D313 describes the format but names no struct, writer
or reader.

**Rules out.** A second definition of any of these records (no byte
offsets in the writer or a reader), and a change to their sizes or
offsets without bumping the header's `version` under a new entry. Host
tests may still spell the bytes by hand, as an independent check.
