# D1318. ole32's structured storage and property sets

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Package P14 of the broad API work (D1270) gives ole32 compound files, byte
arrays, the class and format stamps of embedded objects and property sets of
its own, over host-tested format code in `crates/ole-core`. The rest of the
package (monikers, the running object table, the OLE clipboard, embedding) is
D1319. Decided by the agent building the package and is flagged for review in
the pull request.

The sources are Microsoft Learn, the SDK's prototypes, \[MS-CFB\],
\[MS-OLEPS\] and \[MS-OLEDS\]. No Wine or ReactOS file was opened. Where a
rule below says *inferred*, no source states it and a native run should
settle it; the guest programs print the open ones on `observe` lines.

## Where things are

- `crates/ole-core` holds the formats and rules, without any call to Windows:
  `cfb` (the file), `doc` (open elements, modes, transactions), `propset`,
  `oleds` (`\1CompObj`, `\1Ole`), `names`, `path`, `dosdate`. A count or size
  in a file is checked against the bytes that are there before memory is taken
  for it, chains are bounded by the file's sectors, and a damaged file is
  `STG_E_DOCFILECORRUPT` or another `STG_E_*` error, never a panic. Its tests
  cut and change files at every place.
- `guest-common`'s `object` module is what COM objects of guest DLLs are made
  with: owned interface pointers, method calls by name, counted objects with
  several interfaces and aggregation, checked vtables, enumerators.
- `nt-types` has the vtables and structures of these interfaces.
- `ole32` has the interfaces and exports: `storage`, `source`, `lockbytes`,
  `stamps`, `propset`, `variant`.

## Compound files

- **Transactions.** A transacted opening that lets others write works on a
  copy of the file in memory; `Commit` writes it back, and
  `STGC_ONLYIFCURRENT` compares the header's save counter. A transacted
  creation leaves an old file as it is until the first commit. Direct files,
  and transacted ones nobody else may write, are changed in place.
- **Sharing** (inferred): exclusive shares nothing, deny-write shares reading,
  deny-read shares writing, deny-none both.
- **`StgCreateStorageEx`, `StgOpenStorageEx`** take `STGFMT_DOCFILE`,
  `STGFMT_STORAGE` and, to open, `STGFMT_ANY`. Property sets of a plain file
  (`STGFMT_FILE`) need NTFS alternate streams, which minwine's file system
  does not have: `STG_E_INVALIDFUNCTION`.
- **`StgOpenStorage`** releases `pstgPriority` after it took its file's name.
- **`IStorage::CopyTo`** applies `snbExclude` to the top level only
  (inferred). A copy into itself or a part of itself is
  `STG_E_ACCESSDENIED`.
- **Range locks** are `STG_E_INVALIDFUNCTION`, as Learn says of the compound
  file implementation.
- **Inferred:** when a direct file's tables are written, zeros where
  `SetSize` makes a stream longer, the case folding of names beyond ASCII, a
  file that is no compound file (`STG_E_FILEALREADYEXISTS`), a byte array
  opened to create without `STGM_CREATE` (the same).

## Stamps

- `GetConvertStg` answers `S_OK` or `S_FALSE`, and `STG_E_FILENOTFOUND`
  without `\1Ole`. The bit it reads is value 4 of that stream's flags
  (inferred).
- `ReadOleStg`, `WriteOleStg`, `ReadStringStream` and `WriteStringStream` are
  not on Learn. Their arguments are the old SDK's, their behaviour is inferred
  from \[MS-OLEDS\].
- A stream too short for a class is `STG_E_READFAULT` (inferred).

## Property sets

- An open set is in memory. It is written at `Commit`, when it is released
  unless it is transacted, and at every change with
  `PROPSETFLAG_UNBUFFERED`. What cannot be written is refused by the call that
  changes it, and that call then changes nothing.
- A nonsimple set is a storage with the stream `CONTENTS`; its streams and
  storages are `prop` and the property's number. In a simple set they are
  `STG_E_PROPSETMISMATCHED`.
- The user-defined properties are the second set in the document summary's
  stream. Creating them makes an empty summary when there is none (inferred).
- A set above 1 MB is refused (Learn); the error is `STG_E_MEDIUMFULL`
  (inferred).
- **Inferred:** strings in a vector are not padded in a set with a code page,
  1252 is the code page of a set that names none, a name longer than 255 units
  and a `propidNameFirst` out of its range are `STG_E_INVALIDPARAMETER`, a
  deleted property's name stays in the dictionary.

## Left out

- `StgOpenStorageOnHandle`, `StgPropertyLengthAsVariant`,
  `ReadStorageProperties` and `WriteStorageProperties`: neither Learn nor the
  SDK documents their arguments.
- `PropVariantChangeType`: Learn documents propsys' function of that name,
  whose arguments ole32's need not share; a wrong count of them breaks the
  caller's stack in 32-bit.
- `StgConvertPropertyToVariant`: its input has no size, and it takes its
  memory from a C++ object of the program's.
