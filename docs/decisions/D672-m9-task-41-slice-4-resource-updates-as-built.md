# D672. M9 Task 41 slice 4: resource updates as built (amends D670)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 4 builds kernel32's `BeginUpdateResourceA/W`,
`UpdateResourceA/W` and `EndUpdateResourceA/W` from `m9_resupdate_probe`'s
run r2 (D667 item 5, D668 item 1). It also records how D671's
`RtlGetFileMUIPath` changes D670 item 4. Recorded before the slice's code
is committed.

**1. The writer.** `crates/pe/src/resource_write.rs` is original no_std
code, shared into kernel32 by `#[path]`. Host tests check its output with
goblin, and `pe_parse` fuzzes it. The layout r2's offsets show:
- **The tree's order.** All directory tables come first, in walk order:
  the root, the type tables, then the name tables. Named entries come
  before ids, each sorted by UTF-16 unit or by id value.
- **After the tables.** Next come the data entries, then the name strings,
  packed without alignment (type names first), then the data. The start of
  the data, each item and the end are aligned to 4, and VirtualSize is that
  end.
- **Code page.** Every entry's code page is 1252.
- **Names.** Names are upper-cased. `"#123"` stays a string in both the W
  and the A functions.
- **The image.**
  - `.rsrc` keeps its place, its raw size rounded up to the file alignment.
  - Later sections move by the change in raw and virtual size.
  - SizeOfImage and SizeOfInitializedData follow.
  - A file without `.rsrc` gets a new last section.
  - The overlay, including a certificate table, is dropped. The security
    directory keeps its offset and size (D667 item 5).
  - `CheckSum` is unchanged.

**2. Errors and edge cases.**
- **`BeginUpdateResource`:**
  - a NULL path: 87;
  - a read-only file or a directory: 19;
  - a missing file: 2;
  - an empty file: 1006;
  - no MZ, PE signature or optional-header magic: 193.

  A file cut to 0x100 bytes still opens, because it is read as a
  page-rounded view padded with zeros. When the resource tree lies outside
  the file, the existing resources are dropped. That gives r2's `truncated`
  result, the same bytes as `norsrc`.
- **`UpdateResource`.** It fails with 87 in each of these cases:
  - an unknown handle;
  - NULL data with a size;
  - data with size 0;
  - deleting a key the table lacks.
- **`EndUpdateResource`.**
  - A NULL handle gives 87, and an unknown handle gives 6.
  - **When a deletion empties a name.** If a deletion leaves a name with
    no language, `EndUpdateResource` fails with 1359 and leaves the file
    unchanged. r2's delete case fits this rule. It equally fits "a failed
    `UpdateResource` poisons the handle", which r2 cannot rule out.
  - **Two handles.** Each takes its snapshot at Begin, and the last End
    wins.
- **Commit.** The temporary file comes from `GetTempFileNameW` (prefix
  RCX) in the same directory. It is written, flushed, then renamed with
  `MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`. On any failure the
  temporary file is deleted and the original is untouched. Success leaves
  the last error as it was.

**3. What `m9_resupdate` does not compare.** It compares 353 of r2's 390
lines. Its header names each exclusion, and `EndUpdateResource` stays
`partial` for the last three below.
- **`-find`, `loaded-datafile-load`, `-module-sees` and `-free`.** They
  need `LoadLibraryExW(AS_DATAFILE)`, which minwine refuses until Task 46
  (D445).
- **The `loaded` case's commit.** 26100 refuses it with 5, because the
  loader holds an image record of the file. minwine's loader takes none, so
  the rename succeeds. That record is Task 46's (D668 item 2).
- **`truncated-hdr`'s file and parse lines.** Windows writes a 1,536-byte
  non-PE file whose bytes r2 does not show.
- **`readonly-attrs-after`.** minwine reports the archive bit as well. That
  comes from the file-object layer's attributes, not from resource updates.
- **The `fnv=` hashes** of the committed files and of their `.rsrc`
  sections. Every structure the probe parses matches r2, but the bytes no
  structure holds do not:
  - **The bytes.** These are padding and the directory headers'
    TimeDateStamp and Characteristics.
  - **What minwine writes.** It writes zeros there.
  - **What r2's hashes match.** None of the zero, pattern or old-bytes
    fills tried, nor a full scan of those two header fields.

  A later probe that dumps `.rsrc` in hex would settle them.

**4. `RtlGetFileMUIPath` and `m9_rtlmuipath` (D671; amends D670 item 4).**
- **Where the logic lives.** ntdll's `RtlGetFileMUIPath` holds the logic,
  and kernelbase's `GetFileMUIPath` maps its status (0 to TRUE, 0x80000006
  to 18, the rest through `RtlNtStatusToDosError`).
- **What the run replaces.** The run shows a short language buffer and a
  NULL language length skipping the language and succeeding. So D670's
  choice of 122 for a short language buffer is gone. A size query no
  longer advances the enumerator.
- **What still holds from D670 item 4.** The all-languages table and the
  enumerator encoding.
- **What `m9_rtlmuipath` compares.** It compares every line of the run
  except kernelbase's (Windows' own satellite). It masks the path length of
  a successful size query, which depends on the run directory.

**5. Left as they are.**
- `m9_actctx.c`'s embedded-manifest variants, deferred to Task 41 there,
  need more than resource updates and stay deferred. The task's resource
  rows do not depend on them.
- `api/scope.txt` still plans `RtlGetFileMUIPath` as `later` through
  D181's broad rule. The ledger's owner is T41, and the row is now tested.
  Targets change only at Task 47's reconciliation (D224).
