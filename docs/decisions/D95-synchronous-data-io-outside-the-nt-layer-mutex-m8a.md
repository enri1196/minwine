# D95. Synchronous data I/O outside the NT-layer mutex (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** D255, D289, D312, D361
- **Superseded by:** —

Read/write/flush and file position/size updates resolve owned objects under
the NT-layer lock, then execute as blocking operations after releasing it.
Streams have separate locks; opens of the same host inode share an I/O mutex
so concurrent independent append handles cannot overwrite each other, while
duplicated handles retain their shared file position. Acquiring these I/O
locks also happens outside the NT-layer mutex. Range-lock state has its own
short-held mutex, never held during a host syscall. Guest diagnostic lines
are counted/sanitized under the NT lock and written outside it.

Outstanding I/O retains the resolved object, not a numeric handle that can be
reused. Last-handle close releases byte-range locks by counting live handles,
not Arc references from pending operations. Shutdown does not need to join or
cancel a blocking host read/write: threads in these operations count as in
host calls for parking, and the one-run CLI exits the entire host process.
The gateway rechecks whether a thread is still served before copying a late
I/O reply to the guest. This applies to the common adapter used by both
migration gateways. Namespace/metadata operations retain their existing
synchronous filesystem behavior; this checkpoint removes the indefinite
stdin/full-pipe and data-flush lock dependency, not all host filesystem
latency.
