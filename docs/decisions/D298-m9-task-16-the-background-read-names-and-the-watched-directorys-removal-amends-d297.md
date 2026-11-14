# D298. M9 Task 16: the background read, names and the watched directory's removal (amends D297)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D299
- **Superseded by:** —

**Decision.** A watch is read by the reactor in the background, not only
when a request looks: from the first call on, the executor polls the
watch's inotify instance and turns every event into records at once, so a
new subdirectory gets its watch within the reactor's reaction time and the
buffer's size applies between calls, as on Windows. A request that waits
then polls an eventfd of the watch, which the background read signals when
it leaves an outcome. This amends D297, whose records were made only "at
each call and, while a request waits, when the descriptor is readable".
Recorded while writing and testing the code, after the fixture
`m9_dirnotify` failed under `m9-check` (a child made `s`, `s\u`, a file in
it and renamed the file in under a millisecond, and minwine reported only
the names left at the end). It also corrects four points of D297 that the
code showed wrong or incomplete, listed below. Every rule here is a default
(minwine's choice, not observed on Windows) unless it says otherwise.

## The background read

- `pending::Executor` gains `watch(fd, target)` and `unwatch(key)`, with a
  default that refuses (`STATUS_NOT_SUPPORTED`); `pending::Readable` is what
  the executor calls. The reactor implements them as a one-shot readiness
  poll whose sink calls `readable` and arms the next poll unless the watch
  stopped; the stop and a re-arm are queued under one flag, so the poll the
  stop removes is always the armed one. A watch counts against the
  reactor's polls (1,024 per process); past that, or with no executor, the
  watch is read only when requests look (D297's behaviour), and a waiting
  request polls the inotify instance itself.
- `readable` runs on the reactor thread without the NT-layer lock, under the
  watch's own mutex (D95): it reads every queued event, makes the records
  (and any new subdirectory's watches and scan), and signals the eventfd when
  the buffer has records, an overflow or the removed directory. A request
  that takes an outcome (or finds none) resets the eventfd under the same
  mutex.
- The last close stops the background read (`unwatch`) before the waiting
  requests are cancelled; the watch and its descriptors go with the file
  object.

What remains of the race: a name created and then renamed or removed inside
a new subdirectory before the reactor has read the subdirectory's creation
is reported by the subdirectory's scan, that is by the names present then,
not by its history (Windows reports the history). The window is the
reactor's reaction time (the fixture's child waits 100 ms between its tree
steps; `runtime::io::tests` waits for the watch). The same holds for a
directory moved into the tree: names created inside it before the move is
read are not reported (they cannot be told from its earlier contents).

## Corrections and additions to D297

1. **Names that cannot be Windows names are not reported**, as directory
   listings do not list them (`vfs::windows_name`: valid UTF-8 and a valid
   component). D297 said such names were converted lossily; the listing rule
   is the one the code and this entry keep.
2. **The watched directory's own removal is seen in its parent.** Linux
   reports `IN_DELETE_SELF` only when the directory's last reference goes, and
   the watch holds a descriptor of it, so a removal while the handle is open
   gives no event on the directory's own watch. The watch therefore also
   watches the parent (`IN_DELETE | IN_MOVED_FROM`, through
   `/proc/self/fd/<n>/..`) for the directory's name, and checks the link
   count (0 once removed) on such an event and on every look. The outcome is
   D297's: `STATUS_DELETE_PENDING` for the waiting request and every later
   one. A parent that cannot be watched leaves only the check at each look.
3. **A new subdirectory's scan does not repeat names.** A name the scan
   reported is not reported again when inotify's own create event for it
   arrives (the set of scanned names is bounded at 4,096; past that the
   oldest are forgotten).
4. **A notify request never holds the per-inode I/O lock** (`IoOp::run`'s
   serial lock, which orders reads and writes of one inode): it moves no data
   and may wait for a change, and two handles of one directory wait
   independently.
5. **Changes found at the call complete it as an immediate request** (a
   request whose outcome is known under the lock is published by the
   blocking path, D255): the call returns `STATUS_SUCCESS` or
   `STATUS_NOTIFY_ENUM_DIR` with the `IO_STATUS_BLOCK` written; its event, APC
   or packet follow D255's immediate rules (no packet with
   `FILE_SKIP_COMPLETION_PORT_ON_SUCCESS`).
6. **Limits.** One inotify instance per watching file object, so the user's
   `fs.inotify.max_user_instances` bounds the directory handles watched at
   once (past it the first call fails `STATUS_INSUFFICIENT_RESOURCES`); a
   watch that cannot be added (`fs.inotify.max_user_watches`) is an overflow
   (D297). A root that cannot be watched fails the first call:
   `STATUS_ACCESS_DENIED` for `EACCES`/`EPERM`, `STATUS_DELETE_PENDING` for a
   directory already gone, `STATUS_INSUFFICIENT_RESOURCES` otherwise.

## Evidence

Host tests: `runtime::io::tests::the_reactor_reads_a_watch_between_requests_so_a_new_subdirectory_keeps_its_history`
(fails with the background read disabled), `nt_layer::tests::m9_dirnotify::a_watched_directory_removed_on_the_host_ends_with_delete_pending`,
`a_subtree_watch_covers_new_moved_and_deep_directories_and_releases_their_watches`.
No native run (none is approved for Task 16); the fixture prints the
defaults as `observe` lines.
