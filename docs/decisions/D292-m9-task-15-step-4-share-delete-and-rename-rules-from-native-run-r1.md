# D292. M9 Task 15 step 4: share, delete and rename rules from native run r1

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Share modes, delete-on-close, the delete disposition and rename
follow the rules below, within a process and across processes alike: the
probe saw no difference between a holder in another process and one in the
same process (`x-*` and `in-*` lines agree pair by pair). The state they act
on belongs to the file (its inode), not to a process; an open's part in it
belongs to its file object. D293 says how minwine keeps it across processes.

Native evidence: run `43574101400` (step 4 r1) of the manual workflow
`m9-inherit-windows`, built from `72f6a31`, on `windows-2025` (Windows Server
2025 Datacenter 24H2, build 10.0.26100.33674, runner image
`win25-vs2026 20261103.298.1`); `m9_share_probe.exe` sha256
`fa5c343b…49b9c81588`; exit 0; evidence
`docs/m9-evidence/task15-s4-r1-windows/` (line names are the probe's
`observe` names). Microsoft's CreateFileW, "Creating and Opening Files",
DeleteFileW, MoveFileExW, FILE_DISPOSITION_INFORMATION(_EX) and
FILE_RENAME_INFORMATION pages (read 2026-11-14) give the general contract. The
probe's `exists` lines are 0 both for a missing name and for a name with a
delete pending (`GetFileAttributesW` fails for both); the new-open lines tell
them apart.

## Share modes

1. **The check** is minwine's (D97) and is observed exactly: an open that
   reads or executes needs the others' `FILE_SHARE_READ`, one that writes or
   appends their `FILE_SHARE_WRITE`, one with `DELETE` their
   `FILE_SHARE_DELETE`, and the existing opens' needs must be in the new
   open's share; else `STATUS_SHARING_VIOLATION` (Win32 32) (observed: the
   `x-rw-shR-*`, `x-r-shRW-*`, `x-delete-shRW-*`, `x-rw-sh0-*` matrix).
2. **Attribute-only opens** take no part either way (observed:
   `x-attrs-sh0-*` all 0; `*-attrs-sh0` 0 against every holder).
3. **The share state lives as long as the file object**, in whichever process
   holds a handle to it: an inherited handle keeps the parent's open in force
   after the parent closes its own (`inherit-w-after-parent-close 32`), until
   the child exits (`inherit-w-after-child-exit 0`); a duplicate with less
   access keeps the original open's access (`dup-narrow-w-after 32`); a
   terminated holder's opens go with it (`kill-r-after 0`).
4. **Aliases**: a hard link is the same file (`link-r-through-link 32`); D97's
   C:/Z:/symlink rule stands.

## Delete

5. **A delete pending** makes every new open of the name fail with
   `STATUS_DELETE_PENDING` (Win32 5, `ERROR_ACCESS_DENIED`), whatever its
   access and share (observed: `doc-*-new-open-*`, `disp-new-open-pending`,
   `crash-held-new-open-after-kill`, all `5 st=0xc0000056`), and also a
   `CREATE_NEW` of that name (`posix-create-new-name 5 st=0xc0000056`).
   Handles already open keep working (`doc-child-read-after-exit 0`,
   `posix-read-old-handle 0`).
6. **`FILE_FLAG_DELETE_ON_CLOSE`** needs the others' `FILE_SHARE_DELETE`
   (rule 1: `doc-noshare-open 32`, `doc-child-r-shRW 32`). While its file
   object is open, nothing is pending (`doc-child-r-shRWD 0`). When it closes,
   the delete is pending for the file until the last open of the file, in any
   process, closes; then the name goes (observed: `doc-child-*`,
   `doc-parent-*`).
7. **The delete disposition** (`FileDispositionInformation`, no POSIX flag)
   is the file's, not the setter's: it makes the delete pending at once
   (`disp-new-open-pending 5`), any open with `DELETE` access can reset it
   (`disp-reset 0`, `disp-new-open-after-reset 0`), the setter's close leaves
   it pending (`disp-new-open-after-setter-close 5`), and the name goes when
   the last open of the file closes.
8. **The POSIX disposition** (`FILE_DISPOSITION_POSIX_SEMANTICS`): the delete
   is pending from the call (`posix-create-new-name 5`) and the name goes when
   the setter's handle closes, while other opens keep the file (the step 3
   probe's `del-name-after 2`: `DeleteFileW`, which sets it and closes, frees
   the name at once with another handle open).
9. **A process that dies with a delete pending**: the delete still happens.
   Alone, the file is gone after the termination
   (`crash-alone-exists-after 0`); with another process holding the file, the
   delete stays pending (`crash-held-new-open-after-kill 5`) until that
   process closes.
10. **`DeleteFileW`** against a holder without `FILE_SHARE_DELETE`: 32
    (`delfile-shRW 32`); with it: success (`delfile-shRWD 0`).

## Rename

11. **The source**: a rename opens it with `DELETE`, so a holder without
    `FILE_SHARE_DELETE` refuses it with 32 (`mv-src-shRW 32`); with it the
    rename succeeds and the holder keeps its handle (`mv-src-shRWD 0`).
12. **Replacing a target that any process holds open**, even attribute-only,
    is `STATUS_ACCESS_DENIED` (Win32 5) with `MOVEFILE_REPLACE_EXISTING`
    (observed: `mv-over-shRWD 5`, `mv-over-shRW 5`,
    `mv-over-attrs-sh0 5`, all `st=0xc0000022`; the step 3 probe's
    `rep-move 5`).
13. **A POSIX rename** (`FILE_RENAME_FLAG_POSIX_SEMANTICS` with
    `REPLACE_IF_EXISTS`) replaces a target another process holds with
    `FILE_SHARE_DELETE` (`posixmv 0`).
14. **A directory** that holds a file another process has open cannot be
    renamed: 32 (`dirmv 32 st=0xc0000043`).

## What minwine does today and what changes (D293 and the step's code)

Within one process minwine already follows rules 1 to 4 (D97). It does not
yet follow, even within a process: rule 5 (no delete-pending state: a
delete-on-close file object is unlinked when it is dropped), rules 6 and 7
(delete when the last open of the *file* closes), rule 8 (minwine unlinks at
the call), rule 9 across processes, rule 12 (minwine checks only sharing on the
target), and rule 14. Across processes it follows none of them. D293 decides
which of these step 4 implements and how; the rest are recorded differences
there.

Rests on D97, D288, D223, D273.
