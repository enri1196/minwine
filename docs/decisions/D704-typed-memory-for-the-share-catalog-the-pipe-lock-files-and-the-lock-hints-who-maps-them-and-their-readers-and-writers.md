# D704. Typed memory for the share catalog, the pipe lock files and the lock hints: who maps them, and their readers and writers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** nt-layer's last three regions shared between processes are
described by `#[repr(C)]` structs in the files that own them. This is the
D entry that D688 rule 8 asks for these regions. It is written with the
commit that types them (the step 7 audit's part 2 §H unit 12).

Every offset is today's. The structs assert the literals that the old
constants held, and those constants are now the fields' `offset_of!` and
the entries' `size_of`. A printed table of every constant, taken before and
after the change, matches, so no `VERSION` changes (D688 rule 11).

**The share catalog** (D292 to D295, `MWSHARE1`, version 1) is
`<prefix>/share-catalog`. It is described in `share.rs`:
- `ShareIdentity` (32 bytes): the magic, the version and the five
  capacities.
- `ShareHeader` (4096): the identity, the next-record hint at 32 and the
  robust mutex at 64.
- `ShareProc` (16), `ShareFile` (32) and `ShareRecord` (16): a process
  slot, a file entry and a record.
- `ShareCatalog` (2,641,920 bytes, `LEN`): the whole file. The process slots
  are at 4096, the file entries at 20480, the records at 544768 and the
  1024-byte name slots at 1593344.

Every minwine process of the prefix maps it (`Catalog::attach`), whichever
build it is. A joining process reads the identity with one `pread` of 32
bytes, now decoded as a `ShareIdentity`, and joins only when the magic, the
version, every capacity and the length match. A catalog of another layout
gives `STATUS_DEVICE_NOT_READY` (D294 point 4). The creator stores the
header's words (relaxed), initialises the mutex, then stores the magic
(`SeqCst`). Every other word is relaxed and read or written under the
catalog's lock.

**A pipe's lock file** (D284 to D286, D347; magic `0x5050574D`, version 1)
is `<prefix>/named-pipes/<key>/lock`. It is described in `named.rs`:
- `PipeSettings` (32): the magic, the version, the message flag, the
  configuration, the instance limit, a zero word, and the default timeout
  at 24.
- `Record` (20): a slot's five words, the value type the code already used.
- `SlotRecord` (32): the `Record`, then the server's and the client's
  process ids at 20 and 24.
- `FlowDir` (48) and `FlowBlock` (128): one direction of a connection's
  flow, and a slot's generation and its two directions.
- `LockFile` (49,152 bytes, `FILE_LEN`): the whole file. The settings are at
  0, 255 slot records at 64 and 255 flow blocks at 16384. The byte-range
  lock bytes (`LOCK_SLOTS`, `LOCK_CREATE`) lie past its end and stay
  constants.

Every process that creates, opens or waits for the pipe opens the file:
servers and clients in any process of the prefix, of any build.
- **Settings.** The first instance writes them whole with one `pwrite`,
  now encoded from a `PipeSettings`, the same 32 bytes. Readers decode
  them and ignore a file whose magic or version differs.
- **Records.** A record's five words are read and written together with one
  `pread`/`pwrite` of 20 bytes, now a `Record`. The writes never cover the
  process ids. Each process id is read and written alone, 4 bytes at
  `SlotRecord`'s field.
- **Flow blocks.** They are a `SharedMap` of the file. Their `SeqCst`
  atomics and futex wakes are unchanged: a new connection's block is
  zeroed, its directions reset and woken, then its generation stored.

**The lock hints** (D289) are `<prefix>/byte-range-locks`, one `u32` word
per hash bucket. In `locks.rs`, its length is now `size_of` of
`HintTable` (`[u32; 16384]`, 65536 bytes). Every process of the prefix maps
it and reaches a bucket's word through `SharedMap`. The file has no magic or
version, so its size and stride must never change.

**Readers and writers.** Each region is read and written only by the
nt-layer file that owns it: `share.rs` (`Catalog`), `named.rs` (`PipeDir`,
`Flow`) and `locks.rs` (`Hints`). The rest of nt-layer and the runtime go
through those types. No guest code and no program sees these regions.

**What this rules out.** Moving an offset, resizing an entry or a file,
changing a capacity, or widening a partial write such as the record's 20
bytes, without bumping the region's `VERSION`, changing every reader and
updating this entry. The same goes for changing a store's order or
ordering. The hint file cannot change at all without adding a version. A
second definition of any of these layouts is ruled out too.
