# D299. M9 Task 16: native evidence of run r1, moves between directories and the extended class (amends D297 and D298)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A move of a name between two directories of one watch's tree
is reported as `FILE_ACTION_REMOVED` of the old path, then
`FILE_ACTION_ADDED` of the new path, as Windows reports it. Only a rename
within one directory is a pair (`FILE_ACTION_RENAMED_OLD_NAME`, then
`FILE_ACTION_RENAMED_NEW_NAME`). The user decided on 2026-11-14 that minwine
follows Windows here. `ReadDirectoryChangesExW` with
`ReadDirectoryNotifyExtendedInformation` stays refused
(`ERROR_NOT_SUPPORTED`, `STATUS_NOT_SUPPORTED` from
`NtNotifyChangeDirectoryFileEx` class 2): Windows accepts it, and this is a
recorded difference, not implemented in this step (the user's decision of
2026-11-14). Every other value D297 marked "default" is confirmed by the
same run.

This amends D297 (its rename rule, "A rename pairs `IN_MOVED_FROM` with the
`IN_MOVED_TO` of the same cookie", and its defaults) and D298 (it relied on
that rule for a directory moved within the tree) by header only.

## The run

Native run r1: run `43601710163` of the manual workflow
`m9-inherit-windows` (`programs=m9_dirnotify`), built from `a41a8c2`, on
`windows-2025` (Windows Server 2025 Datacenter 24H2, build
10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`);
`m9_dirnotify.exe` sha256 `0d7906ea17e06a4c16d8d1fc9d31bc2c4350a16f50d5044318b0612960d6428a`;
`m9 dirnotify: fail`, exit 3. Evidence: `docs/m9-evidence/task16-s1-r1-windows/`.

The three failures are all in the subtree family, and all come from one
fact. A child made `t\s`, `t\s\u`, a file `t\s\u\f`, then moved it to
`t\s\g` with `MoveFileW`, under a subtree watch of `t`. Windows reported:

```
1 s
1 s\u
1 s\u\f
2 s\u\f
1 s\g
```

so the move between `s\u` and `s` is `REMOVED s\u\f`, `ADDED s\g`. The
fixture expected a pair, and so did minwine (it paired any `IN_MOVED_FROM`
and `IN_MOVED_TO` of one cookie). A rename within one directory is a pair on
Windows: the child family's `MoveFileW(w\a, w\b)` gave `4 a`, `5 b`.

## The defaults D297 listed, as observed

| observe line | Windows (r1) | minwine | D297's default |
|---|---|---|---|
| `buf-overflow-result` | 0 (`GetOverlappedResult` TRUE) | 0 | confirmed |
| `buf-overflow-status` | 268, `STATUS_NOTIFY_ENUM_DIR` | 268 | confirmed |
| `close-status` | 267, `STATUS_NOTIFY_CLEANUP` | 267 | confirmed |
| `rmdir-signalled`, `rmdir-status` | 1, 0xC0000056 `STATUS_DELETE_PENDING` | 1, 0xC0000056 | confirmed |
| `zero-filter` | 87 | 87 | confirmed (`STATUS_INVALID_PARAMETER`) |
| `on-a-file` | 87 | 87 | confirmed |
| `no-list-access` | 5 | 5 | confirmed (`STATUS_ACCESS_DENIED`) |
| `later-filter-dir-reported` | 0 | 0 | confirmed: the first call's filter stays |
| `find-missing-error` | 2 | 2 | (no default; recorded) |
| `stress-cancelled` / `-cleaned` / `-changed` | 499 / 500 / 1 | 499 / 500 / 1 | (counts, not defaults) |
| `extended-class` | 0 (accepted) | 50 | **differs**: recorded difference above |

The child family (creates, a same-directory rename, a directory, deletes, a
move out of the watched directory reported `REMOVED`, a move into it
reported `ADDED`), the buffer family (overflow TRUE with 0 bytes, a short
call, FindFirst/Next/CloseChangeNotification), the endings (cancel, a
completion routine, a completion port, the last close, the removed
directory), the errors and the 1,000-round stress all passed natively.

## Consequences

- `dirnotify::Watch::event`: a cookie's `IN_MOVED_FROM` and `IN_MOVED_TO` on
  the same watch descriptor are a pair; on two watch descriptors of the
  tree they are a removal and an addition. A directory moved between two
  directories of the tree keeps its watches under the new path (its
  contents were not created, so no scan reports them), as before.
- The fixture's subtree family checks `REMOVED s\u\f` then `ADDED s\g`; the
  host tests' pair cases are within one directory.
- A second native run of the fixture is needed to close Task 16's first
  completion item.

## Rules out

Pairing a move across directories; reporting extended records with values
minwine cannot match (`FileId`, `ParentFileId` against
`FileInternalInformation`) to make the class succeed.
