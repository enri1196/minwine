# D390. Opening an existing file reuses the probe and the open's own stat

- **Status:** active
- **Recorded:** 2026-11-20
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

`Vfs::open` makes at most one host open for an existing regular file that
is opened without write access and without truncation, and the NT layer
stats that descriptor once:

1. **The probe is the open.** `Vfs::open` opens an existing name
   `O_RDONLY | O_NONBLOCK` to learn what it is (a directory, a regular file,
   something else) without blocking on a FIFO or truncating anything. When
   the wanted access is `O_RDONLY` (read, execute or attribute-only access,
   and a disposition that does not truncate), that descriptor is returned
   as the open: the same flags on the same name, and the file the type
   check was made on. Writable and truncating opens close the probe and
   open again with their access, as before, and still check that the name
   did not become something else in between.
2. **The exact name is tried by the probe.** The probe is tried first with
   the name as given. When it opens, the name exists and the
   case-insensitive search (`find`) is skipped; `find`'s own exact-name
   check was an `O_PATH` open and close. Any failure (no such name, a
   case that differs, no permission, a symlink loop) goes to `find`, which
   answers as before, and the probe is then opened on the name `find`
   chose, so errors are reported by the same call as before.
   `FILE_CREATE` does not probe: it never opens an existing name.
3. **The open's stat is carried.** `Opened` now carries the metadata of
   its descriptor (`Opened::meta`), from the stat `Vfs::open` already
   makes (the probe's type check, or the re-check of a writable open) or,
   on the paths that made none (a created file or directory, a directory,
   the root), from one stat there. `NtCreateFile`, the delete path that
   opens by name, and `IoLocks` (now `IoLocks::for_key`) use it instead of
   statting the descriptor again. Its use is the inode's identity
   (device, inode) for the share catalog (D293), the per-inode I/O lock
   (D95) and the byte-range identity (D289), and the owner-write bit of an
   existing file. All of them are about the descriptor that is returned.
4. **The base directory is borrowed.** A path whose parent is one of the
   `Vfs`'s own base directories (`C:\`, the work directory, `System32`)
   no longer duplicates that directory's descriptor (`fcntl(F_DUPFD)`) for
   every open. A deeper parent is walked and owned as before.

The user asked for the change on 2026-11-20.

**Context.** Games load assets as many small files. One
`CreateFileA(OPEN_EXISTING, GENERIC_READ)` + `ReadFile` + `CloseHandle` of
a 4 KiB file made 14 host calls: a descriptor duplicate, an `O_PATH`
open and close for `find`, the probe's open, stat and close, the real
open and its stat, the duplicate's close, two more stats of the same
descriptor, two reads and the close. It now makes 5: one open, one stat,
the two reads and the close (`docs/m9-evidence/file-open-syscalls-arch-vm/syscall-sequence.txt`).

**Measured** (4-vCPU cloud VM, Arch container, Wine 11.22-1; 20 rounds,
variants rotated per round, pinned to one CPU; master 3224324 against this
change; `docs/m9-evidence/file-open-syscalls-arch-vm/`):

| workload | before: median (p10) | after: median (p10) | Wine 11.22 |
|---|---:|---:|---:|
| `file-open-read-close`, µs | 10.56 (8.37) | 6.78 (5.76) | 124.7 |
| `file-read-write` (control), ns | 1,595 (1,318) | 1,549 (1,309) | 1,371 |

The reference PC measured `file-open-read-close` at 3.74 µs before this
change (`bench-results`, rev 58093736ac58); it has not been measured there
after it.

**Left as it is.**

- *The read at the end of the file.* `ReadFile` of 4,097 bytes on a
  4,096-byte file reads 4,096 and then reads again, which returns 0. A
  short `pread` means the end of a regular file on local filesystems, but
  not on every host filesystem (NFS and FUSE may return short reads), and
  Windows returns fewer bytes than asked only at the end of the file, so
  the loop stays.
- *The case-insensitive search's own `O_PATH` open* when the probe failed:
  it is the uncommon path (a name in another case, a missing name) and
  keeps `find`'s behaviour exactly.

**Consequences.** Nothing a program sees changes: the same statuses, the
same `Information`, the same share, lock and delete-pending behaviour.
A read-only handle's descriptor is now the probe's, opened
`O_RDONLY | O_NONBLOCK` as the second open was; `O_NONBLOCK` has no effect
on a regular file. The window between the type check and the open closes
for read-only opens (they are the same descriptor); for writable opens it
is checked as before. A unit test (`vfs::tests::opened_carries_its_descriptors_metadata`)
checks that every way `open` succeeds returns the metadata of the
descriptor it returns, and that names in another case, missing names and
`FILE_CREATE` on an existing name answer as before. The 58 conformance
cases whose programs open files pass; `m9_actctx_probe` and
`m9_registry_hive_probe` stop at exports minwine does not implement
(`BeginUpdateResourceW`, `OpenProcessToken`) on master as well.

Rests on D95, D289, D293, D294, D312.
