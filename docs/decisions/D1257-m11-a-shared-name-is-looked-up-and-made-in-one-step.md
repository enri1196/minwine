# D1257. M11: a shared name is looked up and made in one step (amends D273, D532)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1301
- **Superseded by:** —

Creating a named event, mutex or semaphore looks the name up in the prefix's
catalog and, if it is not there, makes the object and enters the name, all under
one hold of the arena lock. The reference and this process's proxy are taken
under the same hold. Two processes that create one name at the same moment get
one object: one makes it, the other opens it.

A create with `OBJ_OPENIF`, which every Win32 `Create*` call passes, therefore
never answers `STATUS_OBJECT_NAME_COLLISION`. Without it the second create
collides, as before.

A named pagefile section makes its file without the NT layer's lock, so its name
can still be taken between its first lookup and its last step. The last step then
drops its own section and opens the other one with `STATUS_OBJECT_NAME_EXISTS`;
if that one is gone again, it enters its own after all. Without `OBJ_OPENIF` it
collides.

## Context

`create` took the arena lock twice: once for the lookup and once to make the
object. When the second look found a name that another process had just made, it
returned `STATUS_OBJECT_NAME_COLLISION` without regard to `OBJ_OPENIF`.
`CreateEventW` then returned NULL. Sections had the same fault in their last step,
with a wider window.

It was seen as `WaitForInputIdle` failing about once in 200 runs of
`m11_user_ansi` under load: the caller and the new process create the same event
there. In 1,400 traced runs, 7 failed, and each of the 7 had exactly one such
collision, of `minwine.input-idle.<pid>` with `OBJ_OPENIF`.

Every program that shares names between processes was open to this, through
`CreateEvent`, `CreateMutex`, `CreateSemaphore` and `CreateFileMapping`.

## Consequences

- An event, mutex or semaphore created or opened by the name of another process's
  section is `STATUS_OBJECT_TYPE_MISMATCH` (a collision for a create without
  `OBJ_OPENIF`), as it already was within one process. It had been a collision or
  "not found", and an attempt left a reference that kept the section and its
  file until the process ended.
- An object found by name can no longer be freed by another thread of the process
  before it is referenced for the new handle. This gap was found by reading, not
  seen in a run.

`m11_name_race` and `m11_wow64_name_race` create 1,600 names from two processes at
once. Without this change they fail for all four kinds of object.

**Rules out:** answering a create from a lookup made under an earlier hold of the
arena lock.
