# D532. One shared object region for each prefix, instead of one for each family

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** D535, D1257
- **Superseded by:** —

**Decision.** Every process running in a prefix shares one object region. It
replaces the memfd arena each family has today (D272). The region holds:
- the named events, mutexes and semaphores, with their name catalog (D273);
- the member table and the process/thread id allocator;
- once cross-process windows are built (launcher plan phase 4), the window
  table.

Two `minwine run` launches in the same prefix therefore see the same names, as
all of one user's processes in one Windows session do. Named pipes (D284), the
registry (D304) and byte-range locks (D289) already work this way. The user
chose the prefix scope, over keeping families as namespaces, on 2026-11-26.

This amends:
- D272: the arena's location and lifetime, and who may map it;
- D273: its "Independent roots" section, and its "Not yet family-wide" item for
  named sections;
- D278: `OpenProcess` reaches only the process itself and its own children.

## Context

The launcher probe ran under minwine on 2026-11-26
(`docs/m9-evidence/launcher-probe-minwine-r1/`, `docs/launcher-plan.md` §6.1).
- Inside a family, named events, mutexes and semaphores work.
- Named sections, `OpenProcess` on the parent and every cross-process window
  operation are missing.
- The single-instance and store-client cases (launcher plan B5) cannot be met
  while each family is its own namespace, because the second copy is always a
  separate launch.

## Design

- **Location.** A file at `<prefix>/run/objects`, mapped `MAP_SHARED` by every
  process in the prefix and opened `O_CLOEXEC`. Its layout is D272's version 1
  layout behind a header carrying:
  - a magic value;
  - a layout version;
  - the capacity of each table.

  A process that does not understand the layout version refuses to start, with
  a capability diagnostic. It never reads a region it does not understand.
- **Lock and liveness.** The lock is the robust, process-shared mutex of D272.
  Each member slot records the host pid, the process start time and a
  generation. The start time is checked through a pidfd. A process that gets
  `EOWNERDEAD` when it takes the lock clears the dead members' references
  before it continues (D272's sweep).
- **Recovery.**
  - If the header fails its checks and the member table shows no live process,
    the region is recreated.
  - If live processes are present, the new process refuses to start and names
    the file.

  A region is never repaired while it is in use.
- **Named sections.**
  - A named section is backed by a file in `<prefix>/run/sections/`, named by
    its catalog slot and generation.
  - Any member opens that file by path. No member ever fetches another's
    descriptors, as D273 requires.
  - The file goes when the catalog entry goes.
  - This is the path D273 proposed, at prefix scope.
- **`OpenProcess`.**
  - It opens any live member by its Windows process id.
  - The opener gets its own pidfd with `pidfd_open` on the member's host pid,
    after checking the start time recorded in the member slot.
  - The access rights it grants are D278's for a child.
- **Families** keep their meaning for inheritance and lifetime (D223, D271).
  They stop being a namespace boundary.
- **Tests.** The D273 test that asserts a name is *not* found from another root
  is inverted when this is built. `api/status.txt` claims cross-root
  interoperability only from tests that start two roots, which needs a
  conformance runner change.

## Order of work

These follow the user's choice of 2026-11-26.
- **M9 follow-up:**
  - `OpenProcess` for every member;
  - named sections as files under `<prefix>/run/sections/`, reached through
    the family catalog until the region is per prefix.
- **First M10 work, before the M10 targets are chosen:** the region moves to
  the prefix, then the window table.

## Rules out

- A server process, or any process that answers lookups for others.
- A region that holds descriptor numbers or pointers.
- Reading a region whose layout version is not understood, or repairing one
  that is in use.
- A namespace for each launch, as D273 had for independent roots.
