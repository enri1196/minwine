# D273. M9 Task 13: the namespace reach of a process family, descriptor custody, and independent roots

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D276, D284, D532, D537, D1257
- **Superseded by:** —

**Decision.** D223's boundary stays: a root launch and its descendants form one
family (D272); independent roots are separate live NT namespaces. Within a
family, named events, mutexes and semaphores are found by every member through
a name catalog in the family arena; every other named object stays in its
creating process's namespace until a task extends it. No process looks a name
up by asking another process.

## Named lookup within a family

- **Catalog.** The arena (D272) holds 4,096 name entries: the directory
  (`\BaseNamedObjects` or `\Sessions\1\BaseNamedObjects`, D75), up to 255 UTF-16
  units of the name, its upcased hash, and the object slot and generation it
  names. Entries change only under the arena lock.
- **Which names.** In a process that belongs to a family, creating a named event,
  mutex or semaphore creates it as a family object and enters its name;
  creating or opening a name looks in the catalog before the process's own
  table (case-insensitively when `OBJ_CASE_INSENSITIVE` is given). When a
  process creates its arena, it promotes its live named events, mutexes and
  semaphores into the catalog first, so a name created before the first child
  stays one object.
- **Lifetime.** An entry lives exactly as long as its object: it goes when the
  object's reference bitmap empties, including by a sweep after a member's death
  (D272). Opening by name takes a reference for the opening member under the
  arena lock, so an object cannot be freed between lookup and open.
  Generation-checked slots make a stale entry unusable.
- **Bounds.** A name longer than 255 units, or a full catalog, fails the
  create with `STATUS_INSUFFICIENT_RESOURCES` in a family member, instead of
  creating an object other members cannot find. **Confirm (user).**
- **Not yet family-wide.** Named sections (a section's backing is a descriptor,
  and no member may fetch another's descriptors: `pidfd_getfd` is subject to
  ptrace restrictions and would be a proxy in all but name), named completion
  ports (process-bound on Windows) and named waitable timers (D271) stay in the
  creating process's namespace. The proposed path for named sections is a
  path-backed backing in a per-family runtime directory that members open by
  name; it is not built in Task 13 and needs its own decision.

## Descriptor custody

Every member holds its own descriptors: its arena descriptor and private
liveness description (D272), and the files and section backings it imported or
opened. A parent holds descriptors for a child only between preparing a
bootstrap and the child's ack (D271). Nothing persists a descriptor number;
after a parent exits, its children's objects are reachable only through the
children's own descriptors and the arena, which is all they need.

## Independent roots

Two `minwine run` launches, even in the same prefix and at the same time, have
separate arenas (or none) and separate namespaces: a name created in one is not
found in the other. Persistent registry storage (Tasks 18, 19) and
file-sharing/byte-range state (Task 15) are wider than this and coordinate per
prefix; this entry does not change them. A test asserts the negative (a name in
one root is `STATUS_OBJECT_NAME_NOT_FOUND` in another), and `api/status.txt`
does not label named-object interoperability between roots as tested.

**Rules out:** a name broker or any process answering lookups for others; a
catalog entry that refers to a descriptor number; claiming cross-root
named-object interoperability from family tests.
