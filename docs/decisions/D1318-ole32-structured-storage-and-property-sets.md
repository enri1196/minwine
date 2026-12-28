# D1318. ole32's structured storage and property sets

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1403, D1419, D1482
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
  `STG_E_DOCFILECORRUPT` or another `STG_E_*` error, never a panic. Nor can a
  small file ask for much memory by naming the same bytes many times: streams
  that share sectors, a table's sector listed twice and property values that
  share an offset are errors. One factor stays: a vector of one-byte values
  takes about 88 bytes of memory for each. The tests cut and change files at
  every place.
- `guest-common`'s `object` module is what COM objects of guest DLLs are made
  with: owned interface pointers, method calls by name, counted objects with
  several interfaces and aggregation, checked vtables, enumerators.
- `nt-types` has the vtables and structures of these interfaces.
- `ole32` has the interfaces and exports: `storage`, `source`, `lockbytes`,
  `stamps`, `propset`, `variant`.

## Compound files

- **Transactions.** Changes stay in memory until `Commit`. An opening that
  lets others write also reads what it needs of the file when it opens, and
  keeps seeing that state (Learn's snapshot).
- **How a commit works.** The file on disk is at every moment the whole old
  state or the whole new one:
  1. the file is made long enough for everything (`STG_E_MEDIUMFULL` here has
     changed nothing);
  2. changed streams, the directory and the tables go to sectors that are
     free in the committed state, or new; no sector of that state is written;
  3. the file is flushed;
  4. the header is written, which alone says which tables count, and flushed;
  5. only then are the old state's sectors free.

  A commit that fails leaves the old state on disk and everything uncommitted
  in the object: the program can commit again, or revert. If the header's own
  write fails, the old header is written back. The header is one write of 512
  bytes; a disk that tears a sector of that size is beyond what the format can
  survive. The tests of `ole-core` stop after every write, also with the
  writes between two flushes reordered, lost or half done.
- **`STGC_ONLYIFCURRENT`** compares the file's header and size with those this
  opening last read or wrote, so another's commit is seen whatever its count.
  The comparison and the switch are one step under a byte-range lock on the
  file, far past its end. Without the flag the last commit wins, and rewrites
  the file from this opening's view. A byte array of the program's is locked
  the same way if its `Stat` says it supports `LOCK_ONLYONCE`.
- **`STGC_DANGEROUSLYCOMMITMERELYTODISKCACHE`** leaves the flushes out.
  `STGC_CONSOLIDATE` moves data down into free sectors in a second commit.
  `STGC_OVERWRITE` only allows what is not done.
- **Two limits.** A version 4 file (`STGFMT_DOCFILE` with 4096-byte sectors)
  that was once larger than 2 GB does not get smaller than 2 GB again, not by
  `STGC_CONSOLIDATE` either: its table then has the range-lock sector, which
  \[MS-CFB\] places just below 2 GB and which stays marked as used. And a
  transacted opening that lets others write holds every sector the file uses
  in memory, so the file's size is limited by the program's address space: a
  32-bit program cannot open one of 2 GB that way.
- **What a commit costs.** 1 KB changed in a 50 MB file, on an NVMe disk with
  btrfs: 1.2 ms at best, 3 to 12 ms in the median, where changing the file in
  place took 0.6 to 0.9 ms: two flushes instead of one, and 23 writes instead
  of 8. Without flushes it is 0.03 to 0.17 ms.
- **Direct mode** promises nothing of this in Learn. The changes are written
  as they are made, the tables at a commit or release. Until then the file
  opens in the last state whose tables were written, with every stream that
  was not changed since; a changed stream's bytes may be old or new.
- **Making files.** A new transacted file is a valid, empty storage at once,
  so a release without a commit leaves one (Learn: it is created
  immediately). A transacted creation or conversion of a file that exists
  leaves it as it is until the first commit. A direct creation empties the old
  file first (Learn). A direct conversion makes its room first and changes the
  file only when it has it.
- **A first commit over another file's bytes** (a replacement or conversion)
  appends the new state and switches with the header. A program killed before
  that leaves the old bytes, with unused ones after them.
- **`IRootStorage::SwitchToFile`** writes the whole state to the new file and
  leaves the old one in its last state. A NULL name is a temporary file
  (Learn).
- **Sharing** (inferred): exclusive shares nothing, deny-write shares reading,
  deny-read shares writing, deny-none both. An exclusive opening is refused
  while anyone has the file open; Learn says there can be no other access,
  Wine lets a reader stay.
- **`STGM_PRIORITY`** keeps others from committing (Learn). Their commit is
  `STG_E_LOCKVIOLATION` (inferred), and can be repeated later.
- **`STGM_DIRECT_SWMR`** is `STG_E_INVALIDFLAG`: there is no
  `IDirectWriterLock`, without which its readers would see half-written files.
- **An element without `STGM_SHARE_EXCLUSIVE`** is `STG_E_INVALIDFUNCTION`, as
  Learn says; Wine differs, so a native run should confirm it.
- **`StgCreateStorageEx`, `StgOpenStorageEx`** take `STGFMT_DOCFILE`,
  `STGFMT_STORAGE` and, to open, `STGFMT_ANY`. Property sets of a plain file
  (`STGFMT_FILE`) need NTFS alternate streams, which minwine's file system
  does not have: `STG_E_INVALIDFUNCTION`.
- **`StgOpenStorage`** releases `pstgPriority` after it took its file's name.
- **`IStorage::CopyTo`** applies `snbExclude` to the top level only
  (inferred). A copy into itself or a part of itself is
  `STG_E_ACCESSDENIED`, unless the part is a storage inside and
  `rgiidExclude` leaves the storages out.
- **`EnumElements`** lists the elements there were when it was called; Learn
  leaves open what later changes do to an enumerator.
- **Range locks** of streams and of byte arrays in global memory are `STG_E_INVALIDFUNCTION`, as Learn says of the compound
  file implementation.
- **Inferred:** zeros where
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
- `WriteClassStg` answers what `SetClass` does, for a NULL class
  `STG_E_INVALIDPOINTER`, and `E_INVALIDARG` without a storage; Learn names no
  errors. `PropStgNameToFmtId` with a NULL argument is `E_INVALIDARG`, as
  Learn says; Wine answers `STG_E_INVALIDNAME` for the name.

## Property sets

- An open set is in memory. It is written at `Commit`, when it is released
  unless it is transacted, and at every change with
  `PROPSETFLAG_UNBUFFERED`. What cannot be written is refused by the call that
  changes it, and that call then changes nothing: the streams and storages it
  made are removed again, and those they replaced come back. A write to the
  set's stream makes its room first and puts the old bytes back if it fails.
  That is no protection from a program that is killed: only a transacted
  storage gives one.
- `IPropertySetStorage::Create` takes `STGM_READWRITE` only, `Open` also
  `STGM_READ`; others are `STG_E_INVALIDFLAG` (Learn: write-only is not
  supported; the error is known only from Wine). A creation that fails leaves
  the storage as it was. If the set it replaces is open, that set is gone,
  as with `CreateStream`.
- A `VT_BSTR` keeps NULs within it.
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
