# D271. M9 Task 13: the application-child bootstrap protocol and the handle transfer ABI

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D274, D275, D276, D282, D328
- **Superseded by:** —

**Decision.** An application child receives its whole start state from its
parent once, before its NT layer exists: one `AF_UNIX` `SOCK_SEQPACKET`
socketpair carries a fixed hello record with `SCM_RIGHTS` descriptors, the first
of which is a sealed metadata memfd in the versioned format below. The child
validates everything, then builds its handle table with the inherited handles
at their parent values, then acknowledges. No host descriptor number is a
Windows handle, and no descriptor number is stored anywhere a later process
could read it. This is application process startup (Task 14 launches the
child); it is not the retired ring/bootstrap transport of D62 to D68 (D89).
Shared object state is D272; named lookup and the family boundary are D273.

**Windows behaviour this follows** (Microsoft Learn, "Handle Inheritance" and
"Inheritance"): an inherited handle "refers to the same object in the child
process as it does in the parent process. It also has the same value and access
privileges", so a change one process makes to the object is seen by the other;
an inherited file handle shares the file object and therefore its file
pointer; the handle's inherit flag is inherited with it. "I/O Completion Ports":
a port "is associated with the process that created it and is not sharable
between processes".

## Transport

1. The parent creates a close-on-exec `SOCK_SEQPACKET` pair. The child's end is
   the only descriptor Task 14 leaves open across `exec` for the bootstrap; how
   its number reaches the private child entry is Task 14's (it is a private
   launcher option, never a user argument).
2. Parent to child, message 0 ("hello", 32 bytes): magic `MWBOOT\0\1`
   (8 bytes), protocol version `u32` (1), descriptor count `u32` (all
   messages), metadata length `u64`, reserved `u64` (0). Its `SCM_RIGHTS`
   carry descriptor 0 (the metadata memfd) and up to 252 more; further
   messages ("batch", 8 bytes: magic `MWFD`, `u32` count) carry the rest, at
   most 253 per message (the kernel's `SCM_MAX_FD`). Descriptors are numbered by
   their order of arrival; records name them by that index.
3. The metadata memfd is created with `MFD_ALLOW_SEALING`, written, then sealed
   with `F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE | F_SEAL_SEAL`. The child
   refuses a descriptor 0 that is not a memfd with all four seals, whose size
   is not the hello's length, or whose length exceeds 16 MiB.
4. Child to parent, after the import: "ack" (16 bytes): magic `MWBOOTOK`,
   `u32` NTSTATUS (0 success), `u32` reserved. A short read, a
   truncated message (`MSG_TRUNC`/`MSG_CTRUNC`), a descriptor count that
   differs from the hello, or EOF before the ack is a failed bootstrap.

## Metadata format, version 1

Little-endian. A 32-byte header: magic `MWBOOTMD` (8), version `u16` (1),
header size `u16` (32), flags `u32` (0), total length `u64` (equals the
memfd size), section count `u32`, reserved `u32` (0). Then sections, each a
`u16` tag, `u16` flags (bit 0: critical), `u32` payload length, the payload,
zero padding to 8 bytes. An unknown critical tag rejects the bootstrap; an
unknown non-critical tag is skipped. Each known tag appears at most once;
every one below is critical. Strings are counted UTF-16 code units copied
as units: unpaired surrogates and embedded NULs survive (lossless).

| tag | name | payload |
|---|---|---|
| 1 | process | process id `u32`, thread id `u32` (the child's, allocated by the parent from the family allocator, D272), parent process id `u32`, family member index `u32`, creation flags `u32`, initial-thread flags `u32` (bit 0: suspended) |
| 2 | image | the image path: `u32` count, units |
| 3 | command line | `u32` count, units (at most 32,767) |
| 4 | environment | `u32` count, units: the whole block, double-NUL terminated as Windows passes it |
| 5 | current directory | `u32` count, units (a DOS path) |
| 6 | prefix | `drive_c`, `system32` and `work` host paths, each `u32` length + raw bytes (`OsStr` bytes, lossless); length `u32::MAX` for an absent one |
| 7 | standard handles | three `u64` values: an inherited handle value, or 0 for "the child's host stream" (a `StdStream` entry the child creates at the lowest free value). Since D328 (version 2): per handle a kind `u32` (0 NULL, 1 a value, 2 a host stream), a reserved `u32` and the value `u64`; a value need not be inherited |
| 8 | family | the arena descriptor index `u32`, arena version `u32` (D272) |
| 9 | handles | `u32` count, then records |

A handle record: value `u64` (a multiple of 4, at least 4), granted access
`u32`, attributes `u32` (bit 0 inherit, bit 1 protect from close), kind `u16`,
reserved `u16`, payload length `u32`, payload. Kinds and payloads:

| kind | object | payload |
|---|---|---|
| 1 | file or directory | file descriptor index `u32`; opened access, share access, create options (`mode`) `u32` each; flags `u32` (bit 0 directory, bit 1 asynchronous); path (root `u8`: 0 `C:`, 1 `Z:`; trailing separator `u8`; `u16` component count; each component `u16` count + units); host-name descriptor index `u32` (`u32::MAX`: none) + `u32` length + name bytes; the asynchronous file object's own event as a family object (slot `u32`, generation `u32`; both 0 for a synchronous one) |
| 2 | `\Device\Null` | none |
| 3 | std stream | stream `u8` (0 stdin, 1 stdout, 2 stderr) |
| 4, 5, 6 | event, mutant, semaphore | family object slot `u32`, generation `u32`, name (`u32` count + units; count 0 for an unnamed one) |
| 7 | section | backing descriptor index `u32`, size `u64`, protection `u32`, flags `u32` (bit 0 file section), name as for kind 4 |

Kinds 8 (timer), 9 (process), 10 (thread) and 11 (I/O completion) are
reserved; version 1 refuses them on both sides (below). A record whose value
repeats another's, whose descriptor index is out of range or used by two
records, whose slot generation does not match the arena (D272), or whose
access has bits outside the type's valid mask, rejects the bootstrap.

## Per-type rules (classification)

The exporter walks the parent's handle table when Task 14 creates a child with
handle inheritance (all inheritable handles, or the attribute list's subset);
every inheritable entry is either transferred or ends the creation with an
explicit error. Nothing inheritable is dropped.

| object | rule | identity and state |
|---|---|---|
| synchronous file, directory | transferred | the descriptor itself crosses (`SCM_RIGHTS`), so parent and child hold one open file description; from the export on, the file object's position lives in that description's offset (`lseek`) in both processes, so a read or write in one moves the other's position. Access, share access, options and the path travel in the record. A directory scan's position is per process (recorded limitation). |
| asynchronous file | transferred | as above; its own event becomes a family object (D272). |
| file with a completion port | creation error `STATUS_NOT_SUPPORTED` | a port is not shareable between processes (Windows), and the association would post into the parent's port. **Confirm** (native observation planned). |
| file with delete-on-close pending | creation error `STATUS_NOT_SUPPORTED` | the last close across processes needs a family reference count for the name; not built yet (Task 15 owns cross-process file metadata). |
| `\Device\Null` | transferred | stateless. |
| std stream (console or redirected host stream) | transferred | the record names the stream; in the child it is the child's own stream of that kind. A parent stream handle inherited by a child whose host stream of that kind differs (Task 14's `STARTUPINFO` redirection) would name the child's stream: a recorded limitation until the console object (Task 40). |
| event, mutant, semaphore | transferred | promoted to a family object (D272): one authoritative state for every process. |
| waitable timer | creation error `STATUS_NOT_SUPPORTED` | its due time is driven by one process's scheduler (D253); a shared timer needs a family scheduler. **Confirm.** |
| section | transferred | the backing descriptor (memfd or the file duplicate) crosses; the child's section core maps the same pages. Views are never inherited (Windows). |
| I/O completion port | creation error `STATUS_NOT_SUPPORTED` | not shareable between processes (Windows). **Confirm** whether Windows instead omits it silently; a native fixture decides. |
| process, thread | creation error `STATUS_NOT_SUPPORTED` until Task 14 | the record kinds are reserved; Task 14 gives them family identities (D272's member table) and pidfd waits. |

**Confirm (user):** an inheritable object that cannot be transferred fails the
whole child creation rather than leaving a dead handle value in the child.

## Rollback

- Parent: the metadata, the hello and every descriptor are prepared before any
  send. If a send fails, or no ack arrives, the parent drops its descriptors,
  releases the references it reserved for the child in the family arena and
  frees the child's member slot (D272); nothing in the parent's handle table
  changed. Task 14 kills and reaps the child.
- Child: it receives every descriptor, checks the seals, decodes and validates
  the whole metadata, and checks every record against the arena before it
  creates any NT state. An error drops every received descriptor, sends the
  failure ack when it can, and exits. A failure while building objects drops
  the partly built table the same way; no handle is published before all are.

## Rules out

- A host descriptor number used as, or derived into, a Windows handle value.
- Persisting descriptor numbers in shared memory or in a file for another
  process to reuse.
- Proxying NT calls of the child through the parent, or any process running
  another's NT dispatch.
- Silently omitting an inheritable handle because its implementation is an
  `Arc`.

**Unverified:** Windows' exact result for an inheritable port or timer handle
when a child is created with inheritance, and whether a parent's console
handles reach a redirected child; a native fixture (Task 13 or Task 14) is to
observe them.
