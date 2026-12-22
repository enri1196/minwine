# D1061. M11: an unchanged CA bundle is imported once per prefix (amends D863)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** D863's import leaves a stamp in the prefix, naming the bundle
file it read, the file's state and the store it wrote. A `minwine run` that
finds its own bundle on the stamp reads neither the bundle nor the registry
store. Before, every run parsed the bundle and opened the store to find that
nothing had changed.

## The stamp

`<prefix>/registry/authroot.stamp`, a few lines of text, compared whole:
- the version of the import (`IMPORT_VERSION` in
  `crates/cli/src/host_roots.rs`), raised with every change that makes
  another store from the same bundle;
- the machine hive's id, the random one a store gets when it is created
  (`Store::machine_hive_id`, read from the first 32 bytes of
  `machine.hive`);
- the bundle's device, inode, size, and mtime and ctime in nanoseconds;
- its path, as `SSL_CERT_FILE` or D863's list gives it;
- an `end` line, so that a stamp cut short matches nothing.

So each of these means an import: no stamp, a damaged one or one of another
import version; a changed or replaced bundle; another `SSL_CERT_FILE`; a
prefix whose registry was deleted or created anew, whatever remains of its
directory.

**When it is written.** After the import committed and the machine hive was
flushed to stable storage, so a host crash cannot keep the stamp and lose
the commit. The stamp is emptied before the import and locked until it is
written: two runs with different bundles import one after the other, and the
stamp left is that of the last.

**When it is not.**
- The import failed.
- The bundle changed while it was read, or less than two seconds before: a
  second change within one tick of the file system's clock would not show in
  its times. The next run imports again.
- The bundle is not a regular file.
- The stamp cannot be written. The import has still happened; one line says
  so and the run goes on.

A missing bundle, or one without certificates, still leaves the store as it
is and logs its line at every run (D863).

## Consequences

- **A program's own change to `AuthRoot` now lasts** until the bundle
  changes. Before, the next `minwine run` undid it. Windows keeps such a
  change too, until its own root update rewrites the store.
- The registry store opens at the program's first registry use, no longer
  before the program starts. The seed upgrade (`Hive::upgrade_seeds`) runs
  there, as it is part of opening.
- The stamp is not part of the registry's format: any version of minwine
  may ignore or delete it.

## Measured

`minwine run` of `bench_startup.exe`, release builds, 200 interleaved runs
each on a Ryzen 7 9800X3D (a bundle of 172 KB): median 6.59 ms with D1060
alone, 4.98 ms with this change.

## Rules out

- Trusting the size and mtime alone: a file replaced by one of the same
  length can keep both; ctime cannot be set.
