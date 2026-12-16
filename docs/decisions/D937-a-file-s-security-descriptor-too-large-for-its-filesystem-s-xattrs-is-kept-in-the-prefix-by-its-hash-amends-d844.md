# D937. A file's security descriptor too large for its filesystem's xattrs is kept in the prefix, by its hash (amends D844)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A file's security descriptor is still written to its inode's `user.minwine.sd` xattr first (D844). When the filesystem refuses the value as too large, with `ENOSPC` or `E2BIG`, the descriptor is written to `<prefix>/security-descriptors/<sha256>`, a file named by the lowercase hex SHA-256 of its bytes, and the xattr holds a 40-byte reference instead: the 8 bytes `MWSDREF1` and the 32-byte digest. A read that finds a reference loads that file and uses it only if its bytes hash to the digest. The size limit is never queried or listed per filesystem: the refusal is the signal. The user asked for this on 2026-12-16 ("we cannot list every possible filesystem in existence"), after CI run 49839447094 failed D844's 5000-byte test on ext4.

## Why

- **No size to query.** Linux has no call that reports a filesystem's xattr limit: `pathconf` has no such name, and `statvfs` gave the same `f_bsize` (4096) on ext4 and btrfs, whose limits differ almost fourfold.
- **The limit is not one number per filesystem.** Measured on 2026-12-16 on fresh loop images with default options (no file filed; the method is a `setxattr` bisection on one directory):

  | | ext4 | btrfs |
  |---|---|---|
  | largest single value | 4040 bytes | 15667 bytes |
  | one byte more | `ENOSPC` | `ENOSPC` |
  | over 65536 (the kernel's `XATTR_SIZE_MAX`) | `E2BIG` | `E2BIG` |
  | two 3000-byte xattrs on one inode | the second `ENOSPC` | both fit |

  The limit moves with mkfs options (block size, btrfs node size, ext4's `ea_inode`), and on ext4 every xattr of the inode shares one block, so a limit measured on one file is wrong for a file that also holds `user.minwine.sparse`. Splitting a descriptor over several xattrs does not help on ext4.
- **The refusal is uniform.** Every filesystem minwine meets answers a value that does not fit with `ENOSPC`, and one over the kernel's cap with `E2BIG`.
- **A Windows descriptor can exceed every default limit.** An ACL may be up to 64 KiB, and D844's own test (5000 bytes) already fails on ext4.

## What it keeps from D844

- The reference stays in the inode's xattr, so a large descriptor still follows the file through renames and hard links. D844 ruled out a sidecar file or database because it "would not follow renames and hard links as the inode's xattr does". That holds here: the inode names its descriptor, and the prefix file is only its content. This entry amends that ruled-out item for this case.
- A filesystem without user xattrs (`ENOTSUP`, `ENOENT`) is still `STATUS_NOT_SUPPORTED`: the reference cannot be kept either, and nothing is claimed.
- Descriptors that fit are stored exactly as before; existing stored descriptors read unchanged.

## Details

- **Write.** The descriptor file is written to a temporary name in the same folder and renamed over `<sha256>`, so a reader never sees half a file; the folder is made on first use. Equal descriptors share one file. The reference is then set on the inode. A failure to write the file is the store's I/O status (`STATUS_DISK_FULL` for `ENOSPC`).
- **Read.** A reference whose file is missing, or whose bytes do not hash to the digest, reads as no stored descriptor: the file falls back to the inherited one, as a malformed xattr already does under D844. The same applies to an ancestor's reference during the inheritance walk.
- **Not collected.** A prefix file stays after the last inode naming it is deleted or re-set. Collecting them would need a scan of every inode; it is left out (`limit security-descriptor-store`), and the space is small.
- **Dependency.** nt-layer takes the workspace's existing `sha2` 0.11.3 (D617, D624; `docs/dependencies.md`), already used by cng, certs and cli. No new crate enters the lockfile.
- **Tests.** The `sys` test checks a small value, and that a large one either round-trips or is refused with `ENOSPC`/`E2BIG`, so it holds on any filesystem. nt-layer's file-security test stores a DACL larger than ext4's and btrfs's limits through `NtSetSecurityObject` and reads it back, and unit tests cover the reference path, a missing store file and a tampered one.

## Rules out

- Querying, guessing or tabulating xattr limits per filesystem.
- Splitting a descriptor across several xattrs.
- A success that stores nothing (D844 still holds).
