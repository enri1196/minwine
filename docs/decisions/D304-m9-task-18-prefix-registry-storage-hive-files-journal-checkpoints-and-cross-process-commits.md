# D304. M9 Task 18: prefix registry storage: hive files, journal, checkpoints and cross-process commits

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D305, D306, D311, D595, D604
- **Superseded by:** —

**Decision.** The registry of a prefix is kept in `<prefix>/registry/`. There
are three hives, the machine hive, the prefix user's hive and that user's
classes hive. Each one is a checkpoint file plus an append-only journal in a
new versioned format of our own (`docs/registry.md`). Every minwine process
of the prefix commits a change by appending one checksummed record to the
hive's journal while it holds an open-file-description write lock. This
includes independent roots. A shared change sequence, mapped from a file of
the prefix, tells every process when its cached tree is out of date. There is
no registry server and no IPC: processes meet only through these files. The
code is a new safe crate, `crates/registry`. It depends on `sys` (locks and
the shared map) and `rtl` (the upcase table), and contains no NT semantics.
Task 19's key objects use it. The user chose the four options marked
"(user)" below on 2026-11-15.

## Files and identity

- `registry/shared`: one 4 KiB page, mapped shared. It holds the magic, the
  boot id it was last reset in, and one slot per hive with the published
  change sequence and a 32-bit change counter that serves as a futex word
  (the notification hook). Its OFD locks serialize the store: byte 0 for
  creation, and bytes 1 to 3 for the hives (an exclusive lock to write,
  check out or repair; a shared lock to catch up). The page is a cache of
  the journals, never the truth. On a new boot id it is reset, and a slot
  that is behind its journal is raised by whoever catches up.
- `registry/<hive>.hive` (the checkpoint) and `registry/<hive>.log` (the
  journal), for `machine`, `user` and `classes`. Each pair shares a random
  128-bit hive id, so a journal is never replayed over another hive's
  checkpoint.
- **Identity (user).** One Windows user per prefix: the prefix's user name
  (D97) with a SID `S-1-5-21-a-b-c-1001`. The three sub-authorities are
  random, drawn when the store is created, so two prefixes never share a
  machine SID, as two Windows installations do not. Each hive header stores
  the NT path the hive is mounted at: `\REGISTRY\MACHINE`,
  `\REGISTRY\USER\<SID>` and `\REGISTRY\USER\<SID>_Classes`. The SID is read
  from the user hive. The machine hive's `ProfileList` names it too, as on
  Windows.
- **HKCR.** `HKEY_CLASSES_ROOT` is a view, not a hive: the user's classes
  hive layered over the machine's `SOFTWARE\Classes`. The user's
  `Software\Classes` is a link key to the classes hive. The precedence rules
  (the user's key first, merged enumeration, which hive a write goes to) are
  Task 19's API semantics. This task stores both hives and the link.

## Keys and values

- A key has a stable 64-bit id, never reused within a hive. A deleted key's
  id stays unknown forever, which gives a handle that outlives its key a
  defined answer: Task 19 maps it to `STATUS_KEY_DELETED`. A name with the
  same spelling created later is a new key. A key with subkeys cannot be
  deleted. The root cannot be deleted.
- Names keep their spelling and compare case-insensitively through
  `RtlUpcaseUnicodeChar`'s table (`rtl::case::upcase`), unit by unit, so a
  lone surrogate is kept as it is. Subkeys are kept sorted by upcased name.
  Values are kept in creation order: setting an existing value keeps its
  place, and deleting one closes the gap. Both orders are what Task 19's
  native fixture must confirm. The unnamed (default) value is the empty name.
  A value has any 32-bit type and raw bytes. The storage neither checks nor
  rewrites the data of `REG_SZ` or any other type.
- A key also keeps its class name, its last write time (FILETIME, from the
  commit's record), its user flags, its volatile and link flags and an opaque
  security descriptor. The format holds everything Task 19's ledger can set,
  so that it needs no format change.
- **Limits** (Microsoft's "Registry element size limits" where they exist):
  a key name component of 1 to 255 UTF-16 units, without `\`; a value name
  of up to 16,383 units; a class name of up to 32,767 units; a depth of at
  most 512 keys below a hive's root; a security descriptor of up to 64 KiB.
  A value's data is at most 64 MiB, and one commit is at most 80 MiB.
  Windows bounds data only by available memory. Data above 64 MiB is refused
  `TooLarge`, a recorded difference.
- **Volatile keys (user): until the host reboots.** A volatile key is in the
  same tree and journal, tagged with the kernel's boot id
  (`/proc/sys/kernel/random/boot_id`), and only volatile keys can be created
  below it. A checkpoint keeps the volatile keys of the current boot. Loading
  drops every volatile key of another boot, and so does replay at each change
  of boot between records, so a name freed by a reboot can be created again.
  Every process of the prefix sees the same volatile keys, as every process
  of a Windows session does. They end when the "machine" restarts, as
  `HKEY_LOCAL_MACHINE`'s do at a full shutdown.

## Commits

A write runs in the process that makes it:

1. the in-process mutex of the hive, then the exclusive OFD lock on the
   hive's byte (blocking);
2. catch up: if `<hive>.log` is no longer the file this process has open
   (another process checked out), reload the checkpoint and journal;
   otherwise apply the records after this process's position. A torn record
   at the tail is cut off (see "Recovery");
3. run the change against that state. Every operation is validated before
   it changes the tree, and a change of several operations that fails
   halfway is rolled back by reloading;
4. append one record (sequence number, boot id, FILETIME, operations,
   CRC-32C) with one `pwrite`;
5. publish: raise the shared sequence to the record's, add one to the change
   counter and wake its futex waiters; unlock.

Its success is returned only after step 5. By then the record is in the
journal file, every other process sees it at its next access, and it
survives the death of the writer.

- **Durability (user): lazy, as on Windows.** A commit is not fsync'd. The
  journal is `fdatasync`'d on an explicit flush (`NtFlushKey`, through
  `Hive::flush`), at every checkpoint and when a process that wrote leaves.
  Between those, the kernel's write-back plays the part of Windows' lazy
  flusher. Microsoft documents that `RegFlushKey` is not needed for a change
  to be kept and that it is expensive. A flush also records the durable
  length in the journal header, which recovery uses to tell a lost tail from
  corruption.
- **Reads** take no lock: one atomic load compares the shared sequence with
  the process's own. Only when they differ does the reader take the shared
  OFD lock and catch up. A read never depends on a cache without that check,
  and a write never succeeds without its record in the journal.
- **Checkpoint.** When a commit leaves the journal larger than 1 MiB and
  larger than the checkpoint, the writer, still under the lock, does the
  following:
  1. writes `<hive>.hive.tmp`, `fsync`s it and renames it over
     `<hive>.hive`, then `fsync`s the directory;
  2. writes a new, empty journal `<hive>.log.tmp` whose base is the
     checkpoint's sequence, `fsync`s it and renames it over `<hive>.log`,
     then `fsync`s the directory.

  Other processes find the new journal at their next catch-up (step 2).

## Recovery and corruption

- Every crash point leaves a loadable state, and the next process to lock
  the hive repairs it as follows:
  - a leftover `*.tmp` is deleted;
  - if a crash came between the two renames, the new checkpoint is found
    with the old journal: its records up to the checkpoint's sequence are
    skipped, and the first record after the checkpoint must follow it
    without a gap;
  - a record not completely written is cut off.
- **Torn and corrupt.** Records are read in order. A record that is short,
  that runs past the end of the file, whose bytes up to the end of the file
  are all zero, or whose checksum fails is the end of the journal if it
  starts at or after the durable length. It and everything after it are cut
  off, and those changes are lost, as unflushed changes are lost on Windows.
  A bad record before the durable length, a gap or repeat in the sequence, a
  record that does not apply, a bad checkpoint (magic, version, length,
  checksum, structure) or a hive id that differs between the pair make the
  hive **corrupt**. The hive then refuses every operation (`Corrupt`; the NT
  layer logs it once, Task 19), and its files are left as they are. An unreadable hive is never
  replaced by an empty one. To start over, the user removes
  `<prefix>/registry/`, which is then created again from the seeds.
- **Creation.** Under the store lock (byte 0), if `machine.hive` is missing,
  the store is created in this order: draw the SID; write the classes hive,
  then the user hive, then the machine hive, each journal before its
  checkpoint. `machine.hive` exists only once all three do. A missing
  `machine.hive` therefore means a creation that never finished: the
  leftover files are removed and creation starts again. Any other missing
  file is corruption. `minwine run` creates the store with the prefix (D97)
  when it is missing. A failure there does not stop the run: the first
  registry access tries again and reports the error.

## Seeds (user: skeleton, version and user)

The seeds are the original data in `crates/registry/src/seed.rs`, with each
entry's source written next to it and in `docs/registry.md`:

- the root skeleton: `SOFTWARE`, `SOFTWARE\Classes`, `SYSTEM`,
  `SYSTEM\ControlSet001`, `SYSTEM\Select` and `SYSTEM\CurrentControlSet` as
  a link to `ControlSet001`; the user's `Software` and its
  `Software\Classes` link;
- `SOFTWARE\Microsoft\Windows NT\CurrentVersion` with the emulated version
  (10.0.19045, plan §4.4, D59);
- `ProfileList` with the user's SID and profile directory.

Seeds have a level, recorded in each hive. When a later task raises the
level, its new entries are added the next time a process opens the store.
They only add what is missing and never overwrite a value a program has set.
Fixtures and test data are never seeds.

## Notification and flush hooks for Task 19

- Each hive's change counter is a futex word in `registry/shared`. A waiter
  in any process sleeps on it (`sys::shm::futex_wait`) and, when woken,
  catches up. The catch-up reports which keys changed and how (name,
  attributes, last set, security), so a filter can be applied.
- `Hive::flush` is `NtFlushKey`'s durability.

## Rules out

- A registry server, an IPC request path or any process answering for
  another.
- Treating file notifications as the order of transactions.
- Wine's registry files or format.
- Silently re-creating a hive that is corrupt.
- Fsync'ing every commit (user, 2026-11-15).
- Volatile keys that end with a process or a prefix's last process.

**Tests that prove it:** `crates/registry` unit tests (round trip of every
value type and Unicode names, limits, volatile pruning across boots, the
torn-tail and corruption rules over hand-damaged files); integration tests
in `crates/registry/tests/` that re-execute the test binary as independent
processes (two writers without lost updates, a reader in another process,
`SIGKILL` and abort at each crash point of a commit and a checkpoint); and an
independent decoder in the tests that reads the documented bytes back from
disk.

Rests on D97, D223, D273, D272, D293, D295, D89, D92.
