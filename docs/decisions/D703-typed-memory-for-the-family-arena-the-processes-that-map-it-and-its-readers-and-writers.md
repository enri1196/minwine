# D703. Typed memory for the family arena: the processes that map it, and its readers and writers

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The family arena (D272, `MWFAMLY7`) is described by
`#[repr(C)]` structs in nt-layer `family.rs`. The arena is the prefix's
object region `run/objects` (D537), or a `minwine-family` memfd for a
process without one. The structs are:
- `Header` (4096 bytes, page 0) holds the magic, the version and
  capacities, the id allocator, the sweep's state, the 48-byte robust mutex
  at 64, the lock holder's ids, and the free lists' heads.
- `Member` (40) is one member's entry.
- `Object` (512) is one object's slot. `x0` and `x1` are a timer's
  generation and due time, a port's packet list and count, or a section's
  file id and size.
- `Waiter` (32), `Assoc` (16) and `Packet` (32) are a waiter slot, a
  thread-to-port association and a queued completion packet.
- `NameEntry` (32 + 600) is a catalog name.
- `WindowEntry` (32) and `TextEntry` (32 + 1024) are a window and a
  top-level window's class name and title.
- `Inbox` (24) and `PostRecord` (88) are a member's inbox and a posted or
  sent message.
- `ImageEntry` (8 + 2048) is a member's image path.
- `Arena` (18,825,216 bytes, `SIZE`) is the whole region: the tables at
  their offsets, the data pool's map at 0xBF1000, the data pool at
  0xBF2000 and the image paths at 0xFF2000.

This is the D entry that D688 rule 8 asks for the second of nt-layer's
regions shared between processes. It is written with the commit that types
the region (the step 7 audit's part 2 §H unit 11). Every offset is today's:
the structs assert the literals that the 128 `H_*`, `M_*`, `O_*`, `W_*`,
`A_*`, `P_*`, `N_*`, `WN_*`, `TX_*`, `IB_*`, `PR_*` and `IM_*` constants and
table bases held. Those constants are now the fields' `offset_of!` and the
entries' `size_of`. A printed table of all of them, taken before and after
the change, matches, so `VERSION` stays 7 (D688 rule 11).

**How the arena is reached.** No process forms a Rust value or reference
over the mapping. `sys::shm::SharedMap` hands out `AtomicU32` and
`AtomicU64` words at offsets, and runs the mutex functions at `H_LOCK`.
Every load, store, read-modify-write and futex call keeps its width and
ordering:
- The initialiser writes every header field and free list, then the magic
  (release).
- `header_ok` checks the magic (acquire), the version and every capacity.
- The lock holder's ids are released when the lock is.
- The waiter words and doorbells keep their `SeqCst` ring and sleep
  protocol (D600).

**Who maps it.**
- **Root processes** of a prefix join `<prefix>/run/objects`
  (`Family::join_prefix`, from the runtime's `nt_layer`). A root of another
  minwine build joins the same region when its magic, version, capacities
  and size match, and then reads the same words at the same offsets. A
  region of another layout is set up again only when no member is alive.
  Otherwise the join fails with `STATUS_DEVICE_NOT_READY` (D537).
- **Children** map the arena through the descriptor their bootstrap
  carries (runtime `children.rs`, `Family::attach`). The bootstrap carries
  `nt_layer::family::VERSION` too (runtime `launch.rs`), and a child of
  another version refuses it.
- **A process without a prefix region** makes a memfd on first use
  (`Family::create`, `NtLayer::family`). nt-layer's tests do the same.

**Readers and writers.** All of them are in nt-layer `family.rs` (`Family`
and its guards). The rest of nt-layer reaches the arena only through
`Family`'s methods: `sync`, `waits`, `timers`, `windows`, `messages`,
`process`, `inherit`, `sections` and `console`. The runtime uses only
`DATA_SLOT_SIZE` (as a limit), `MAX_SLEEP` and `VERSION`. No guest code and
no program sees the arena.

**What this rules out.** Moving an offset, resizing an entry, a table or
the arena, or changing a capacity, a store's order or an ordering without
bumping `VERSION`, every reader and this entry. A second definition of the
arena's layout is ruled out too.
