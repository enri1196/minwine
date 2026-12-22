# D537. The prefix object region: joining, ids and recovery

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M10
- **Amended by:** D538, D1067
- **Superseded by:** —

**Decision.** D532's prefix region is built as follows:
- **The file.** It is `<prefix>/run/objects`, mode 0600, with the family
  arena's layout (version 2, D276, D277, D535) in a file instead of a memfd.
- **Joining.** Every root process joins it at startup (`minwine run`, through
  `runtime::nt_layer`), before any id is handed out. A child keeps receiving
  the region's descriptor from its parent and attaches as before (D271).
- **Ids.** Process and thread ids come from the region's allocator. The first
  process of a fresh prefix still gets 8 and its main thread 12 (D40); any
  later launch gets the next free ids.

The user approved going ahead with phase 3b on 2026-11-27, after reviewing
its guarantees and limits (`docs/launcher-plan.md`).

This amends:
- D40: 8 and 12 now only in a fresh prefix;
- D272: the arena's location and who may map it;
- D273: independent roots now share names, as D532 decided.

## Initialisation

The region is initialised as the share catalog is (D294):
- Under an OFD lock on an init byte, a process that finds the file empty
  sizes it, writes the header and initialises the robust mutex. It writes the
  magic value last.
- A reader that sees the magic sees a complete region.

A file whose magic or header is not this layout, which includes a damaged
one, is treated as follows:
- If no member slot's liveness byte (D272) is held, nobody is using it: it is
  cleared and initialised again.
- Otherwise the process refuses to start. It names the file, and the error is
  `STATUS_DEVICE_NOT_READY`, as for the catalog. A region is never repaired
  while it is in use (D532).

## Joining

A root takes a free member slot under the region lock, after sweeping dead
members. It records:
- its Windows process id and host pid;
- no parent (`NO_MEMBER`), since parent links only connect processes that
  created each other;
- the liveness lock on its own private description.

A process whose region cannot be joined does not start.

## Section files

The process that initialises the region, freshly or again, removes every
file in `<prefix>/run/sections/`. No process was alive, so none of them is
referenced. This closes the first leak D535 lists. While any member lives, a
leaked file can still stay until the next initialisation.

## Families after this entry

Parent and child links stay in the member table (`M_PARENT`), and
inheritance and lifetimes are unchanged (D271, D272). The family is no
longer a namespace boundary: one root's names are found by another.
`NtLayer::family()` still makes a private memfd arena for an NT layer that
never joined a region: unit tests, and any embedding without a prefix.

## Later steps of phase 3b

These are not built by this entry:
- a timed lock acquisition with a diagnostic naming the holder;
- validating every value read from the region before use;
- a test that kills members at random;
- the conformance runner's second independent launch, the inverted D273
  test and a cross-launch fixture.

## Rules out

- A region per launch, or a family's own memfd for a process that joined
  one.
- Starting with a region of another layout that is in use.
- Ids allocated outside the region by a process that joined it.
