# D920. The MSI reader (installer slice 2) starts ahead of WoW64, in crates/msi-package (amends D874, D875, D885)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 2 of D874, the MSI reader, starts now, in parallel with the WoW64 work of D875 and D876 and ahead of slice 1 (NSIS and Inno Setup). The user chose this on 2026-12-15, when asked whether to start the MSI reader, to draft the WoW64 design entries, or both. The reader is a new host crate, `crates/msi-package`. It reads a package through the `msi` crate (D885). It reads the package's embedded cabinets through `crates/redist`'s cabinet reader (`redist::cab`, D859), not through a second cabinet parser. Slices 1 and 3 to 5 keep the order D874 and D875 gave them.

**Why it can run ahead.** Slice 2 is host-side and runs no guest code, so it needs neither 32-bit support nor any design that D876 holds back. D875's order exists because slice 1's real installers are i386 programs. The reader has no such dependency. Slice 3 still needs the reader first, so starting it now shortens the path to slice 3 without changing what slice 3 waits on.

**What the crate reads.** These are the parts of the package that the engine (slice 3) and a host unpacking tool (D800's choice b) both need. The rules are taken from Microsoft's Windows Installer documentation for each table, and each rule that is inferred rather than stated is marked "inferred" in the code.
- The summary information's Word Count flags: short or long source names (bit 0), and compressed or uncompressed sources (bit 1).
- The Property table, as name and value pairs.
- Every table and its rows, generically, for the tables that slice 3 will read and this slice does not type.
- The Directory table, resolved to target paths and source paths. A directory's path is the value of the property with the directory's key, when the caller supplies one. Otherwise it is the parent's path plus the directory's `DefaultDir` name: the `target[:source]` part, and within it the `short|long` name. A name of `.` adds nothing. A root directory (no parent, or itself as its parent) starts the path with its own name. A cycle, a missing parent or an empty name is an error, not a guess.
- The Component, File and Media tables, joined into one record per file: its file key, its long and short names, its size, its directory, and its source. A file's Media row is the one with the smallest `LastSequence` that is at least the file's `Sequence`. The file is compressed according to the Word Count bit, unless its own `msidbFileAttributesCompressed` (0x4000) or `msidbFileAttributesNoncompressed` (0x2000) attribute says otherwise.
- The bytes of compressed files whose Media row names an embedded cabinet (`#` followed by a stream name). Inside that cabinet, each file is the entry named by its File table key.

**Not in this slice.**
- **External cabinets and uncompressed source files.** They are named and located (cabinet name, source path), but not read. Reading a file beside the package is the engine's or the tool's job, through their own file access.
- **Cabinet sets spanning several files, and LZX or Quantum data.** `redist::cab` refuses these with an error (D859, D885). Neither appears in the packages inspected so far.
- **Standard folder properties.** Examples are `ProgramFiles64Folder` and `SystemFolder`. Their values are the engine's: the caller supplies them as property values, and this crate never invents a host path for them.
- **Conditions, features, actions and transforms (`.mst`), and patches (`.msp`).** These belong to slice 3.
- **The command-line tool.** A host tool that unpacks a package needs D800's choice (b) from the user first. This slice builds only the library it would use.

**Exit.** The crate's tests build packages with the `msi` crate's writer, and cabinets with `redist`'s fixtures. On those packages the tests show the reader's directory paths, its file records, its file bytes, and its error for each malformed input above. The reader is also run once, by hand, on the Visual C++ redistributable's `vc_runtimeMinimum_x64.msi` (sha256 in `docs/m11-evidence/vc-redist/observation.txt`). That run's text output is filed under `docs/m11-evidence/msi-reader/`. No package binary is filed or downloaded by minwine (D874).

**Amends.**
- **D874.** That entry's consequence "`api/scope.txt` gets an `msi.dll` tier and targets when slice 2 starts" moves to slice 3. Its own slice-3 text already keeps `msi.dll` unplanned until slice 3 starts, and this slice adds no `msi.dll` code. Its order "slices, in order" no longer holds for slice 2.
- **D875.** WoW64 still comes before slice 1, but no longer before slice 2.
- **D885.** The crate that holds the reader is now chosen: `crates/msi-package`. D885 expected `cfb` 0.17. `msi` 0.11.1 requires `cfb` 0.16, so the lock file pins the 0.16 release `msi` resolves to. `msi`'s direct dependencies are `byteorder`, `cfb`, `encoding_rs` and `uuid`; `fnv` and `web-time`, which D885 also listed, come in through `cfb`. The closure as pinned is in `docs/dependencies.md` §1i.

**Rules out.**
- A second cabinet parser next to `redist::cab`.
- Putting the reader in `crates/redist`, whose scope is the redistributables Steam downloads (D859), or in any guest crate.
- Treating an unreadable or inconsistent table as empty, instead of returning an error.
